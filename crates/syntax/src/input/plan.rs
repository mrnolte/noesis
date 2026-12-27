//! Planning an input: what an edit does to the blocks, and the model changes the changed text reads to.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use model::{
    AxiomKey, Comp, ComponentKind, ComponentStore, DocDiff, Document, Kinded, ParsedOntology,
    diff_scoped,
};

use crate::block_read::{self, Reader};
use crate::block_table::{BlockDiff, BlockTable};
use crate::blocks::{Block, BlockKind, blocks_with_errors, changed_errors};
use crate::shift::map_range;
use crate::source::{Broken, SourceText, Stale};
use crate::spans::RdfIndex;
use crate::write::{PrefixChange, TextEdit};
use crate::{EditError, SyntaxLanguage, SyntaxTree};

use super::broken::{broken_regions, overlapping};
use super::turtle::{
    GroupRead, TurtleRead, carried_rejections, reparse_turtle, reparse_turtle_group,
};
use super::{InputPlan, ReparseError, Reparsed};

/// Plans the input `edit` on `source`, the text of `doc`: reads the changed text and diffs it against the
/// components of `doc`. `imports` are the loaded ontologies of the import closure, as for loading
/// (the Turtle reader needs their declarations).
///
/// Takes time in proportion to the touched statements (Turtle, unless the directives change) or blocks
/// (Manchester); it runs off the writer thread on a snapshot, and the writer applies the result with
/// [`input_document`](super::input_document), which reuses the [`InputPlan`] if it fits the edit.
pub fn reparse(
    source: &SourceText,
    doc: &Document,
    edit: &TextEdit,
    imports: &[&ParsedOntology],
) -> Result<(Reparsed, InputPlan), ReparseError> {
    if source.tree().language() == SyntaxLanguage::RdfXml {
        return Err(ReparseError::Unsupported(SyntaxLanguage::RdfXml));
    }
    // Turtle: block by block first, unless the directives change; the whole document if that does not do.
    let mut grouped = None;
    let mut rejected: Vec<Range<usize>> = Vec::new();
    if source.tree().language() == SyntaxLanguage::Turtle {
        rejected = carried_rejections(source, edit);
        let mut retried: Vec<Range<usize>> = Vec::new();
        loop {
            let an = analyze(source, doc.store(), edit, &rejected)?;
            if an.prefixes_changed {
                break;
            }
            match reparse_turtle_group(source, doc, imports, &an, &retried)? {
                GroupRead::Diff(diff, group) => {
                    grouped = Some((an, diff, Some(group)));
                    break;
                }
                GroupRead::Rejected(more) => {
                    logging::debug!("Horned-OWL rejects blocks of the text", at = more);
                    rejected.extend(more);
                    rejected.sort_by_key(|r| r.start);
                    rejected.dedup();
                }
                GroupRead::Reread(ranges) => {
                    logging::debug!(
                        "rejected statements use changed entities: read again",
                        at = ranges
                    );
                    rejected.retain(|r| !ranges.contains(r));
                    retried.extend(ranges);
                }
                GroupRead::Whole => break,
            }
        }
        if grouped.is_none() {
            rejected.clear();
        }
    }
    let (an, mut diff, group) = loop {
        if let Some(found) = grouped.take() {
            break found;
        }
        let an = analyze(source, doc.store(), edit, &rejected)?;
        match an.tree.language() {
            SyntaxLanguage::Manchester | SyntaxLanguage::Functional => {
                let diff = reparse_blocks(source, doc, &an);
                break (an, diff, None);
            }
            SyntaxLanguage::RdfXml => {
                return Err(ReparseError::Unsupported(SyntaxLanguage::RdfXml));
            }
            SyntaxLanguage::Turtle => match reparse_turtle(source, doc, imports, &an)? {
                TurtleRead::Diff(diff) => break (an, diff, None),
                // Blanking the rejected blocks changes which components are stale: analyze again.
                TurtleRead::Rejected(more) => {
                    logging::debug!("Horned-OWL rejects blocks of the text", at = more);
                    rejected.extend(more);
                    rejected.sort_by_key(|r| r.start);
                }
            },
        }
    };
    one_ontology_id(doc, &an, &mut diff);
    // Only the rejected ranges that are statements of the new text: a carried range whose block the edit merged
    // with another is none any more.
    let rejected = match an.tree.language() {
        SyntaxLanguage::Turtle => an.rejected.clone(),
        SyntaxLanguage::Manchester | SyntaxLanguage::Functional | SyntaxLanguage::RdfXml => {
            rejected
        }
    };
    let reparsed = Reparsed {
        diff,
        prefixes: prefix_changes(source, doc, &an),
        rejected,
    };
    let plan = InputPlan {
        edit: edit.clone(),
        rejected: reparsed.rejected.clone(),
        analysis: an,
        group,
    };
    Ok((reparsed, plan))
}

/// A document has one ontology id. If the text brings a new one while the old one stays (stale, because the
/// header is broken, or out of the blocks read again), the new one replaces the old one under its key; an empty one
/// (no IRI, no version IRI: what the rest reads as while the header is broken) does not replace a stale one.
fn one_ontology_id(doc: &Document, an: &Analysis, diff: &mut DocDiff) {
    let is_id = |comp: &Comp| comp.kind() == ComponentKind::OntologyID;
    // A non-header matched by location to a new ontology id is removed before replacing the existing id.
    if let Some(i) = diff
        .changed
        .iter()
        .position(|c| is_id(&c.new) && !is_id(&c.old))
    {
        let turned = diff.changed.remove(i);
        diff.removed.push((turned.key, turned.old));
        diff.added.push(turned.new);
    }
    let Some(at) = diff.added.iter().position(|comp| is_id(comp)) else {
        return;
    };
    let gone: BTreeSet<AxiomKey> = diff
        .removed
        .iter()
        .map(|(key, _)| *key)
        .chain(diff.changed.iter().map(|c| c.key))
        .collect();
    let store = doc.store();
    let Some((key, old)) = store
        .ontology_ids()
        .map(|(key, _)| key)
        .find(|key| !gone.contains(key))
        .and_then(|key| store.get(key).map(|old| (key, Arc::new(old.clone()))))
    else {
        return;
    };
    let new = diff.added.remove(at);
    // A broken header reads as an ontology without IRI: the stale id with its IRI stays.
    let empty = model::is_empty_header(&new.component);
    if empty && an.candidates.contains_key(&key) {
        return;
    }
    diff.changed.push(model::Changed {
        key,
        old,
        new,
        stage: model::MatchStage::Location,
    });
    diff.changed.sort_by_key(|c| c.key);
}

/// What an edit does to the blocks of a text; the planner and the writer share it, so both agree on which blocks
/// are read again, which regions are broken and which components may be stale.
pub(crate) struct Analysis {
    /// The syntax tree after the edit.
    pub(crate) tree: SyntaxTree,
    /// Its blocks, with ids.
    pub(crate) table: BlockTable,
    /// Which blocks the edit left as they were.
    pub(crate) diff: BlockDiff,
    /// Its broken regions.
    pub(crate) broken: Vec<Broken>,
    /// For each new block, whether it is read again.
    pub(crate) affected: Vec<bool>,
    /// Whether the prefix declarations changed.
    pub(crate) prefixes_changed: bool,
    /// Turtle: the triples of the new text.
    index: Option<RdfIndex>,
    /// Manchester: the components of each affected block that reads.
    pub(crate) reads: Vec<Option<Vec<Arc<Comp>>>>,
    /// The old components whose text is in a broken region now: they stay in the model, stale unless the text
    /// still holds them elsewhere.
    pub(crate) candidates: BTreeMap<AxiomKey, Stale>,
    /// The rejected blocks of the new text that are statements, as byte ranges.
    pub(crate) rejected: Vec<Range<usize>>,
    /// Turtle: the blocks of the new text that do not evaluate, as byte ranges.
    pub(crate) problems: Vec<Range<usize>>,
    /// Turtle: the blocks whose triples do not count (rejected, not evaluating), for the full index.
    pub(super) excluded: Vec<usize>,
    /// The edit.
    pub(super) edit: TextEdit,
}

/// Applies `edit` to the syntax tree of `source`, whose components are `store`, and works out what changed.
/// `rejected`: blocks of the new text Horned-OWL rejects (Turtle).
pub(crate) fn analyze(
    source: &SourceText,
    store: &ComponentStore,
    edit: &TextEdit,
    rejected: &[Range<usize>],
) -> Result<Analysis, EditError> {
    let tree = source.tree().edited(edit.range.clone(), &edit.text)?;
    let shapes = [edit.shape()];
    let errors = changed_errors(source.tree(), &tree, &shapes);
    let (table, diff) = source
        .block_table()
        .next(tree.blocks(), &shapes, &errors, tree.text());
    let blocks = table.blocks();
    let language = tree.language();
    let all =
        language == SyntaxLanguage::Turtle && directives_changed(source, &tree, blocks, rejected);
    let mut affected: Vec<bool> = diff
        .new_to_old
        .iter()
        .map(|hit| all || hit.is_none())
        .collect();
    // Turtle: a statement Horned-OWL rejected before and no longer does is read again (it has no facts: rejected
    // statements are not evaluated).
    if language == SyntaxLanguage::Turtle {
        for range in source.rejected() {
            if let Some(new) = same_block(source, &diff, range)
                && !rejected.contains(&blocks[new].range)
            {
                affected[new] = true;
            }
        }
    }
    let (prefixes_changed, all) = if language.reads_blocks() {
        block_context(source, &tree, blocks, &mut affected)
    } else {
        (all, all)
    };

    // Turtle: a rejected statement or directive does not read (the input names them; Horned-OWL rejects them
    // only in context, so Turtle finds them anew each time). Manchester and Functional: a block Horned-OWL does not
    // read is rejected too, and one that is unchanged, in an unchanged context, still does not read.
    let mut unreadable: Vec<usize> = blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| {
            matches!(b.kind, BlockKind::Statement | BlockKind::Directive)
                && rejected.contains(&b.range)
        })
        .map(|(i, _)| i)
        .collect();
    if language.reads_blocks() {
        for range in source.rejected() {
            if let Some(new) = same_block(source, &diff, range)
                && !affected[new]
            {
                unreadable.push(new);
            }
        }
    }
    let (index, problems) = if language == SyntaxLanguage::Turtle {
        let (index, problems) = turtle_index(
            source,
            store,
            &tree,
            blocks,
            &diff,
            &affected,
            &unreadable,
            all,
        );
        unreadable.extend(&problems);
        (Some(index), problems)
    } else {
        (None, Vec::new())
    };
    let problems: Vec<Range<usize>> = problems.iter().map(|&i| blocks[i].range.clone()).collect();
    let excluded = unreadable.clone();
    let mut broken = broken_regions(&tree, blocks, &unreadable);
    let mut reads = vec![None; blocks.len()];
    if language.reads_blocks() {
        let more = block_reads(&tree, blocks, &affected, &broken, &mut reads);
        if !more.is_empty() {
            unreadable.extend(more);
            broken = broken_regions(&tree, blocks, &unreadable);
        }
    }
    unreadable.sort_unstable();
    unreadable.dedup();
    let rejected: Vec<Range<usize>> = match language {
        SyntaxLanguage::Turtle => blocks
            .iter()
            .filter(|b| {
                matches!(b.kind, BlockKind::Statement | BlockKind::Directive)
                    && rejected.contains(&b.range)
            })
            .map(|b| b.range.clone())
            .collect(),
        SyntaxLanguage::Manchester | SyntaxLanguage::Functional | SyntaxLanguage::RdfXml => {
            unreadable
                .iter()
                .map(|&i| blocks[i].range.clone())
                .collect()
        }
    };
    for (i, block) in blocks.iter().enumerate() {
        if overlapping(&broken, &block.range).is_some() {
            affected[i] = true;
            reads[i] = None;
        }
    }
    let candidates = candidates(source, edit, &broken);
    Ok(Analysis {
        tree,
        table,
        diff,
        broken,
        affected,
        prefixes_changed,
        index,
        reads,
        candidates,
        rejected,
        problems,
        excluded,
        edit: edit.clone(),
    })
}

/// The block of the new text that the block of the old text at exactly `range` stays as, if it stays.
fn same_block(source: &SourceText, diff: &BlockDiff, range: &Range<usize>) -> Option<usize> {
    let old_blocks = source.blocks();
    let old = old_blocks
        .binary_search_by_key(&range.start, |b| b.range.start)
        .ok()?;
    (old_blocks[old].range == *range)
        .then(|| diff.old_to_new[old])
        .flatten()
}

/// Turtle: whether the prefixes and the base change, which they do if the directives that count change: their text,
/// or whether they count (a syntax error around them, as when the whole text was one error node, or a rejection).
fn directives_changed(
    source: &SourceText,
    tree: &SyntaxTree,
    blocks: &[Block],
    rejected: &[Range<usize>],
) -> bool {
    let old_text = source.text();
    let old: Vec<Cow<'_, str>> = source
        .blocks()
        .iter()
        .filter(|b| {
            b.kind == BlockKind::Directive && overlapping(source.broken(), &b.range).is_none()
        })
        .map(|b| old_text.slice(b.range.clone()))
        .collect();
    let with_errors = blocks_with_errors(tree, blocks);
    let new_text = tree.text();
    let new: Vec<Cow<'_, str>> = blocks
        .iter()
        .enumerate()
        .filter(|(i, b)| {
            b.kind == BlockKind::Directive
                && !with_errors.contains(i)
                && !rejected.contains(&b.range)
        })
        .map(|(_, b)| new_text.slice(b.range.clone()))
        .collect();
    old != new
}

/// Manchester and Functional: a changed prefix declaration (or Manchester `DataProperty:`/`Datatype:` frame) changes
/// how the blocks read that use the prefix or the entity; marks them `affected`. A prefix counts by its name and
/// namespaces as declared, not by the lines of its declaration. Returns whether the prefixes changed and whether
/// every block is read again (the default prefix is in nearly every block, and a declaration read differently
/// without a changed namespace leaves no name to follow).
fn block_context(
    source: &SourceText,
    tree: &SyntaxTree,
    blocks: &[Block],
    affected: &mut [bool],
) -> (bool, bool) {
    let (old_prefixes, old_stubs) = block_read::context_lines(source.tree(), source.blocks());
    let (new_prefixes, new_stubs) = block_read::context_lines(tree, blocks);
    let changed = |old: &[String], new: &[String]| -> Vec<String> {
        let mut lines: Vec<String> = old
            .iter()
            .filter(|l| !new.contains(l))
            .chain(new.iter().filter(|l| !old.contains(l)))
            .cloned()
            .collect();
        lines.sort();
        lines.dedup();
        lines
    };
    let mut prefixes_changed = false;
    let mut all = false;
    let mut tokens: Vec<String> = Vec::new();
    // The declarations Horned reads, apart from space: a declaration reformatted reads as before.
    let words = |lines: &[String]| -> Vec<String> {
        lines
            .iter()
            .flat_map(|line| line.split_whitespace())
            .map(str::to_owned)
            .collect()
    };
    if words(&old_prefixes) != words(&new_prefixes) {
        prefixes_changed = true;
        // The names whose namespaces changed, from the declarations as read, however many lines each spans.
        // Not from the whole text: a declaration left out of the reading still stands in its tree.
        let header = match tree.language() {
            SyntaxLanguage::Manchester => "\nOntology:\n",
            _ => "",
        };
        let by_name = |lines: &[String]| {
            let mut names: BTreeMap<String, Vec<String>> = BTreeMap::new();
            let declared = crate::parse(tree.language(), lines.join("\n") + header)
                .map(|read| read.prefixes())
                .unwrap_or_default();
            for (name, namespace) in declared {
                names.entry(name).or_default().push(namespace);
            }
            names
        };
        let (old, new) = (by_name(&old_prefixes), by_name(&new_prefixes));
        let names: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
        for name in names
            .into_iter()
            .filter(|name| old.get(*name) != new.get(*name))
        {
            if name.is_empty() {
                all = true;
            } else {
                tokens.push(format!("{name}:"));
            }
        }
        // The declarations read differently, but no name changed its namespace: unclear, every block reads again.
        if tokens.is_empty() {
            all = true;
        }
    }
    for line in changed(&old_stubs, &new_stubs) {
        let subject = line.split_whitespace().nth(1).unwrap_or_default();
        let local = subject
            .trim_end_matches('>')
            .rsplit([':', '#', '/'])
            .next()
            .unwrap_or_default();
        if local.is_empty() {
            all = true;
        } else {
            tokens.push(local.to_owned());
        }
    }
    let text = tree.text();
    for (i, block) in blocks.iter().enumerate() {
        let body = text.slice(block.range.clone());
        if all || tokens.iter().any(|t| body.contains(t.as_str())) {
            affected[i] = true;
        }
    }
    (prefixes_changed, all)
}

/// Turtle: the triples of the new text and the blocks that do not evaluate. With the prefixes unchanged (not `all`),
/// only the `affected` blocks are evaluated; the others keep whether they evaluate. The writer builds the full
/// index when it needs it. The anonymous individuals are those of `store`, the components before the input, which
/// the index is checked against.
#[allow(clippy::too_many_arguments)]
fn turtle_index(
    source: &SourceText,
    store: &ComponentStore,
    tree: &SyntaxTree,
    blocks: &[Block],
    diff: &BlockDiff,
    affected: &[bool],
    unreadable: &[usize],
    all: bool,
) -> (RdfIndex, Vec<usize>) {
    let mut problems: Vec<usize> = Vec::new();
    let index = if all {
        RdfIndex::excluding(tree, unreadable)
    } else {
        for range in source.problems() {
            if let Some(new) = same_block(source, diff, range)
                && !affected[new]
            {
                problems.push(new);
            }
        }
        let only: Vec<usize> = (0..affected.len()).filter(|&i| affected[i]).collect();
        RdfIndex::of_blocks(tree, blocks, unreadable, &only)
    };
    let index = index.name_individuals(&|label| store.has_anonymous(label));
    problems.extend(&index.problems);
    problems.sort_unstable();
    problems.dedup();
    (index, problems)
}

/// Manchester and Functional: reads the `affected` blocks that are not `broken` into `reads`; returns those Horned-OWL does not read.
fn block_reads(
    tree: &SyntaxTree,
    blocks: &[Block],
    affected: &[bool],
    broken: &[Broken],
    reads: &mut [Option<Vec<Arc<Comp>>>],
) -> Vec<usize> {
    let reader = Reader::new(tree, blocks);
    let mut more = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        if !affected[i] || overlapping(broken, &block.range).is_some() {
            continue;
        }
        match reader.try_block(i) {
            Some(comps) => reads[i] = Some(comps),
            None => more.push(i),
        }
    }
    more
}

/// The old components whose text is in a `broken` region after `edit`, and the stale ones whose region is broken
/// still: they stay in the model, stale unless the text still holds them elsewhere.
fn candidates(
    source: &SourceText,
    edit: &TextEdit,
    broken: &[Broken],
) -> BTreeMap<AxiomKey, Stale> {
    let old_blocks = source.blocks();
    let mut candidates: BTreeMap<AxiomKey, Stale> = BTreeMap::new();
    if !broken.is_empty() {
        let held: Vec<usize> = (0..old_blocks.len())
            .filter(|&i| overlapping(broken, &map_range(&old_blocks[i].range, edit)).is_some())
            .collect();
        for key in source.keys_in_blocks(held) {
            let in_broken = source.spans(key).iter().find_map(|span| {
                overlapping(broken, &map_range(&old_blocks[span.block].range, edit))
            });
            if let Some(region) = in_broken {
                let item = source.location(key).map_or(0, |l| l.item);
                candidates.insert(key, Stale { region, item });
            }
        }
    }
    for (key, stale) in source.stale_map() {
        if let Some(old) = source.broken().get(stale.region)
            && let Some(region) = overlapping(broken, &map_range(&old.range, edit))
        {
            candidates.insert(
                *key,
                Stale {
                    region,
                    item: stale.item,
                },
            );
        }
    }
    candidates
}

impl Analysis {
    /// The blocks of the new text.
    pub(crate) fn blocks(&self) -> &[Block] {
        self.table.blocks()
    }

    pub(super) fn turtle_index(&self) -> Result<&RdfIndex, String> {
        self.index
            .as_ref()
            .ok_or_else(|| "no Turtle index for a Manchester text".to_owned())
    }

    /// Whether the old block `old` is read again.
    pub(super) fn old_affected(&self, old: usize) -> bool {
        match self.diff.old_to_new.get(old) {
            Some(Some(new)) => self.affected[*new],
            _ => true,
        }
    }

    /// The new block where the old block `old` is now: the same block if unchanged, else the first block in the
    /// region of the text the edit made of it.
    fn new_block(&self, source: &SourceText, old: usize) -> Option<usize> {
        match self.diff.old_to_new.get(old) {
            Some(Some(new)) => Some(*new),
            Some(None) => self.first_block_in(&map_range(&source.blocks()[old].range, &self.edit)),
            None => None,
        }
    }

    fn first_block_in(&self, range: &Range<usize>) -> Option<usize> {
        self.blocks().iter().position(|b| {
            if range.is_empty() {
                b.range.start <= range.start && range.start < b.range.end
            } else {
                b.range.start < range.end && range.start < b.range.end
            }
        })
    }

    /// The location of the stored component `key` for the last stage of the diff (by source location), in blocks of
    /// the new text.
    pub(super) fn old_location(
        &self,
        source: &SourceText,
        key: AxiomKey,
    ) -> Option<(usize, usize)> {
        if let Some(stale) = source.stale_map().get(&key) {
            if self.candidates.contains_key(&key) {
                return None;
            }
            let region = source.broken().get(stale.region)?;
            let block = self.first_block_in(&map_range(&region.range, &self.edit))?;
            return Some((block, stale.item));
        }
        let location = source.location(key)?;
        Some((self.new_block(source, location.block)?, location.item))
    }
}

fn reparse_blocks(source: &SourceText, doc: &Document, an: &Analysis) -> DocDiff {
    let store = doc.store();
    let mut scope: BTreeSet<AxiomKey> = BTreeSet::new();
    let affected_old: Vec<usize> = (0..source.blocks().len())
        .filter(|&b| an.old_affected(b))
        .collect();
    for key in source.keys_in_blocks(affected_old) {
        if !an.candidates.contains_key(&key)
            && source.spans(key).iter().all(|s| an.old_affected(s.block))
        {
            scope.insert(key);
        }
    }
    for key in source.stale_map().keys() {
        if !an.candidates.contains_key(key) {
            scope.insert(*key);
        }
    }
    let new = an
        .reads
        .iter()
        .enumerate()
        .filter_map(|(block, comps)| comps.as_ref().map(|comps| (block, comps)))
        .flat_map(|(block, comps)| {
            comps
                .iter()
                .map(move |comp| (Arc::clone(comp), Some((block, 0))))
        });
    diff_scoped(store, &scope, new, |key| an.old_location(source, key))
}

/// The prefixes the edit declares, changes or removes, against the prefix table of `doc`.
fn prefix_changes(source: &SourceText, doc: &Document, an: &Analysis) -> Vec<PrefixChange> {
    if !an.prefixes_changed {
        return Vec::new();
    }
    // A later declaration of the same name wins; rejected directives declare nothing.
    let declared = |tree: &SyntaxTree, rejected: &[Range<usize>]| -> BTreeMap<String, String> {
        match tree.language() {
            SyntaxLanguage::Turtle => {
                let excluded: Vec<usize> = tree
                    .blocks()
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| rejected.contains(&b.range))
                    .map(|(i, _)| i)
                    .collect();
                crate::turtle::prefixes_excluding(tree, &excluded)
                    .into_iter()
                    .collect()
            }
            SyntaxLanguage::Manchester | SyntaxLanguage::Functional | SyntaxLanguage::RdfXml => {
                tree.prefixes().into_iter().collect()
            }
        }
    };
    let old = declared(source.tree(), source.rejected());
    let new = declared(&an.tree, &an.rejected);
    let names: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    names
        .into_iter()
        .filter(|name| old.get(*name) != new.get(*name))
        .filter_map(|name| {
            let current = doc.prefixes().get(name).map(str::to_owned);
            let target = new.get(name).cloned();
            (current != target).then(|| PrefixChange {
                name: name.clone(),
                old: current,
                new: target,
            })
        })
        .collect()
}
