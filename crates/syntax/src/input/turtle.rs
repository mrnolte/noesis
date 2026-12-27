//! Turtle input: reading the touched statement groups, or the whole text, and the rejected statements.

use std::collections::{BTreeSet, HashSet};
use std::ops::Range;
use std::sync::Arc;

use model::rdf;
use model::{
    AxiomKey, Comp, ComponentKind, ComponentStore, DocDiff, Document, Kinded, ParsedOntology,
    diff_located, diff_scoped,
};

use crate::OWL;
use crate::block_table::BlockId;
use crate::blocks::{Block, BlockKind};
use crate::facts::{TurtleFacts, connected_blocks};
use crate::shift::{edit_changes, map_range};
use crate::source::SourceText;
use crate::spans::{RdfIndex, SpanQuality};
use crate::write::{TextEdit, ontology_iri};
use model::vocab::{OWL_ANNOTATED_SOURCE, OWL_ANNOTATED_TARGET, RDF_TYPE};

use super::broken::overlapping;
use super::plan::Analysis;
use super::read::read_turtle;
use super::{GroupPlan, ReparseError};

/// A component read from the new text, with its location for the last stage of the diff: block and item.
type Located = (Arc<Comp>, Option<(usize, usize)>);

/// What reading a group of Turtle statements gave: the diff, more blocks Horned-OWL rejects, rejected statements
/// to read again (they use an entity whose declarations changed), or a change that needs the whole document
/// (declarations or the ontology id changed, so other statements may read differently).
pub(super) enum GroupRead {
    Diff(DocDiff, GroupPlan),
    Rejected(Vec<Range<usize>>),
    Reread(Vec<Range<usize>>),
    Whole,
}

/// Turtle, block by block: reads only the statements the edit changed and those connected
/// to them, with the other statements blanked out and their declarations as context. `retried`: the rejected
/// statements this input read again already.
pub(super) fn reparse_turtle_group(
    source: &SourceText,
    doc: &Document,
    imports: &[&ParsedOntology],
    an: &Analysis,
    retried: &[Range<usize>],
) -> Result<GroupRead, ReparseError> {
    let store = doc.store();
    // A component without place in the text (imports without ontology IRI) belongs to no statement: only the whole
    // document tells whether it stays.
    let placeless = store.iter().any(|(key, comp)| {
        !matches!(
            comp.kind(),
            ComponentKind::DocIRI | ComponentKind::OntologyID
        ) && !source.has_spans(key)
            && !source.stale_map().contains_key(&key)
    });
    if placeless {
        return Ok(GroupRead::Whole);
    }
    let reader = GroupReader::new(source, store, an)?;
    let mut group = reader.initial_group(doc);
    let reread = reader.rejected_to_reread(retried);
    if !reread.is_empty() {
        return Ok(GroupRead::Reread(reread));
    }
    // Read, and while the declarations change, take in the statements that use the changed entities.
    let mut rounds = 0;
    let (parsed, part) = loop {
        rounds += 1;
        let part = reader.close(&mut group);
        let (inserts, injected) = reader.context(&group, &part);
        let prefer: Vec<usize> = group.iter().copied().filter(|&i| an.affected[i]).collect();
        let (parsed, more) = read_turtle(
            &an.tree,
            an.blocks(),
            &an.broken,
            imports,
            &prefer,
            &inserts,
            Some(&group),
            an.turtle_index().ok(),
        )
        .map_err(|err| {
            logging::debug!("Horned-OWL rejects the readable text", why = err);
            ReparseError::Unreadable(err.to_string())
        })?;
        if !more.is_empty() {
            return Ok(GroupRead::Rejected(more));
        }
        let changed = reader.changed_entities(&group, &part, &parsed, &injected);
        if changed.is_empty() {
            break (parsed, part);
        }
        let mut grew = false;
        let mut reread: Vec<Range<usize>> = Vec::new();
        for iri in &changed {
            // The statements that use it (the changed ones are in the group already).
            for i in reader.kept_statements(reader.facts.use_blocks(iri)) {
                if group.insert(i) {
                    grew = true;
                }
            }
            // A rejected statement that uses the entity may read now: it is read again, once per input.
            for range in &an.rejected {
                if !retried.contains(range) && !reread.contains(range) && reader.uses(range, iri) {
                    reread.push(range.clone());
                }
            }
        }
        if !reread.is_empty() {
            return Ok(GroupRead::Reread(reread));
        }
        if !grew {
            // Every statement that uses the changed entities is in the group: the reading stands.
            break (parsed, part);
        }
        if rounds > 4 {
            return Ok(GroupRead::Whole);
        }
    };
    reader.diff(group, parsed, &part)
}

/// Reading a group of Turtle statements: what the statements of the new text are and what they were.
struct GroupReader<'a> {
    source: &'a SourceText,
    /// The components before the input.
    store: &'a ComponentStore,
    an: &'a Analysis,
    /// The triples of the new text.
    index: &'a RdfIndex,
    /// The facts of the statements of the old text.
    facts: &'a TurtleFacts,
    /// The statements of the new text that are not broken, in order.
    statements: Vec<usize>,
    /// The changed statements of the new text; they were evaluated, the others are as they were, and their facts
    /// tell about them.
    changed: Vec<usize>,
    /// The blocks of the old text that changed.
    changed_old: Vec<usize>,
    /// The triples of `changed_old`, if there are any.
    old: Option<RdfIndex>,
    /// The new statements that stand unchanged in the old text.
    kept: HashSet<usize>,
}

impl<'a> GroupReader<'a> {
    fn new(
        source: &'a SourceText,
        store: &'a ComponentStore,
        an: &'a Analysis,
    ) -> Result<GroupReader<'a>, ReparseError> {
        let index = an.turtle_index().map_err(ReparseError::Unreadable)?;
        let statements: Vec<usize> = (0..an.blocks().len())
            .filter(|&i| {
                an.blocks()[i].kind == BlockKind::Statement
                    && overlapping(&an.broken, &an.blocks()[i].range).is_none()
            })
            .collect();
        let changed: Vec<usize> = statements
            .iter()
            .copied()
            .filter(|&i| an.affected[i])
            .collect();
        let changed_old: Vec<usize> = (0..source.blocks().len())
            .filter(|&b| an.diff.old_to_new.get(b).is_some_and(Option::is_none))
            .collect();
        let old = (!changed_old.is_empty()).then(|| {
            RdfIndex::of_blocks(source.tree(), source.blocks(), &[], &changed_old)
                .name_individuals(&|label| store.has_anonymous(label))
        });
        Ok(GroupReader {
            source,
            store,
            an,
            index,
            facts: source.facts(),
            statements,
            changed,
            changed_old,
            old,
            kept: an.diff.old_to_new.iter().flatten().copied().collect(),
        })
    }

    fn is_statement(&self, i: usize) -> bool {
        self.statements.binary_search(&i).is_ok()
    }

    /// Whether block `i` of the new text stands unchanged in the old text and is not read again.
    fn is_kept(&self, i: usize) -> bool {
        !self.an.affected[i] && self.an.diff.new_to_old[i].is_some()
    }

    /// The IRI subject of statement `i` of the new text.
    fn subject(&self, i: usize) -> Option<&'a str> {
        if self.an.affected[i] {
            match self.index.subjects.get(&i) {
                Some(rdf::Term::Iri(iri)) => Some(iri.as_ref()),
                _ => None,
            }
        } else {
            self.facts
                .get(self.an.table.id(i)?)
                .filter(|_| self.is_kept(i))
                .and_then(|f| f.subject.as_deref())
        }
    }

    /// The kept statements among the blocks `ids` (facts of the old text: an id may be a changed block's now).
    fn kept_statements(&self, ids: impl Iterator<Item = BlockId>) -> Vec<usize> {
        ids.filter_map(|id| self.an.table.index(id))
            .filter(|&i| self.is_kept(i) && self.is_statement(i))
            .collect()
    }

    /// The statements with the IRI subject `iri`.
    fn with_subject(&self, iri: &str) -> Vec<usize> {
        let mut out = self.kept_statements(self.facts.subject_blocks(iri));
        out.extend(
            self.changed
                .iter()
                .copied()
                .filter(|&i| self.subject(i) == Some(iri)),
        );
        out
    }

    /// Whether the text of `range` uses the entity `iri`: as the full IRI, or as `name:rest` for every prefix whose
    /// namespace starts it (where the namespace ends is the prefix's choice, not the IRI's: `rdfs:` may be
    /// `<…/rdf>`).
    fn uses(&self, range: &Range<usize>, iri: &str) -> bool {
        let text = self.an.tree.text().slice(range.clone());
        text.contains(&format!("<{iri}>"))
            || self.index.prefixes.iter().any(|(name, namespace)| {
                iri.strip_prefix(namespace.as_str())
                    .is_some_and(|rest| text.contains(&format!("{name}:{rest}")))
            })
    }

    /// Whether block `old` of the old text belongs to `group`: a changed block always does.
    fn in_group(&self, group: &BTreeSet<usize>, old: usize) -> bool {
        match self.an.diff.old_to_new.get(old) {
            Some(Some(new)) => group.contains(new),
            _ => true,
        }
    }

    /// The statements to read first: the changed ones, those where one of their old components also stands, those
    /// that annotate what a changed statement annotated, those that shared a blank node label or a proposal key with
    /// one, and the ontology header.
    fn initial_group(&self, doc: &Document) -> BTreeSet<usize> {
        let (source, an, facts) = (self.source, self.an, self.facts);
        let mut group: BTreeSet<usize> = self.changed.iter().copied().collect();
        let affected_old: Vec<usize> = (0..source.blocks().len())
            .filter(|&b| an.old_affected(b))
            .collect();
        for key in source.keys_in_blocks(affected_old) {
            for span in source.spans(key) {
                if let Some(Some(new)) = an.diff.old_to_new.get(span.block)
                    && self.is_statement(*new)
                {
                    group.insert(*new);
                }
            }
        }
        // What a changed statement annotated before (an `owl:Axiom` that no longer reads, or reads differently): the
        // statements of its source and target are read again too.
        if let Some(old) = &self.old {
            let mut sources: HashSet<&str> = HashSet::new();
            for t in &old.located {
                if matches!(
                    t.triple.predicate.as_ref(),
                    OWL_ANNOTATED_SOURCE | OWL_ANNOTATED_TARGET
                ) && let rdf::Term::Iri(iri) = &t.triple.object
                {
                    sources.insert(iri.as_ref());
                }
            }
            for source_iri in sources {
                group.extend(self.with_subject(source_iri));
            }
        }
        // What shared a blank node label with a changed statement before: its `_:x` triples went or changed with it,
        // so the statements that still use the label mean something else now (a second definition that read along
        // with the first). They are read again too.
        // Likewise what shared a proposal key: without the changed statement, its blank nodes without label may get
        // other labels (a copy after a deleted original takes the original's).
        for &b in &self.changed_old {
            if let Some(old_facts) = source.block_id(b).and_then(|id| facts.get(id)) {
                for label in &old_facts.labels {
                    group.extend(self.kept_statements(facts.label_blocks(label)));
                }
                for key in &old_facts.keys {
                    group.extend(self.kept_statements(facts.key_blocks(*key)));
                }
            }
        }
        // The ontology header: imports and ontology annotations need it. Every statement that may declare an ontology
        // comes along: with several, which one Horned-OWL takes depends on all of them.
        if let Some(ontology) = ontology_iri(doc) {
            group.extend(self.with_subject(&ontology));
        }
        group.extend(self.kept_statements(facts.ontology_blocks()));
        let text = an.tree.text();
        group.extend(self.changed.iter().copied().filter(|&i| {
            text.slice(an.blocks()[i].range.clone())
                .contains("Ontology")
        }));
        group
    }

    /// The rejected statements to read again first: those that share a blank node label with a changed statement,
    /// as it was or as it is, may read now, as their `_:x` triples changed with that statement (the definition of an
    /// annotated axiom broken). Each is read again once per input, as for changed entities.
    fn rejected_to_reread(&self, retried: &[Range<usize>]) -> Vec<Range<usize>> {
        let an = self.an;
        let mut changed_labels: BTreeSet<Arc<str>> = BTreeSet::new();
        for &b in &self.changed_old {
            if let Some(old_facts) = self.source.block_id(b).and_then(|id| self.facts.get(id)) {
                changed_labels.extend(old_facts.labels.iter().cloned());
            }
        }
        for &i in &self.changed {
            changed_labels.extend(crate::facts::block_labels(&an.tree, &an.blocks()[i]));
        }
        let text = an.tree.text();
        an.rejected
            .iter()
            .filter(|range| {
                !retried.contains(range)
                    && changed_labels
                        .iter()
                        .any(|label| text.slice((*range).clone()).contains(label.as_ref()))
            })
            .cloned()
            .collect()
    }

    /// Closes `group` over labelled blank nodes, proposal keys and reifications; returns the triples of the closed
    /// group.
    fn close(&self, group: &mut BTreeSet<usize>) -> RdfIndex {
        let an = self.an;
        loop {
            let before = group.len();
            connected_blocks(&an.tree, &an.table, self.facts, &self.changed, group, |i| {
                self.is_statement(i) && (an.affected[i] || self.is_kept(i))
            });
            let members: Vec<usize> = group.iter().copied().collect();
            let part = RdfIndex::of_blocks(&an.tree, an.blocks(), &an.excluded, &members);
            let mut targets: HashSet<&str> = HashSet::new();
            for t in &part.located {
                if group.contains(&t.block)
                    && matches!(
                        t.triple.predicate.as_ref(),
                        OWL_ANNOTATED_SOURCE | OWL_ANNOTATED_TARGET
                    )
                    && let rdf::Term::Iri(iri) = &t.triple.object
                {
                    targets.insert(iri.as_ref());
                }
            }
            for target in targets {
                group.extend(self.with_subject(target));
            }
            // The reifications of the axioms of the group's subjects (the changed ones are in the group).
            let subjects: BTreeSet<&str> = group.iter().filter_map(|&i| self.subject(i)).collect();
            for subject in subjects {
                group.extend(self.kept_statements(self.facts.annotating_blocks(subject)));
            }
            if group.len() == before {
                return part;
            }
        }
    }

    /// What Horned-OWL learns besides the group: the declarations from outside it and those of the stale
    /// components, as triples to insert where they stand, and the names of the declarations given.
    ///
    /// Written as declaration triples where they stand: through the import context Horned-OWL would ignore
    /// annotation properties, and its reading depends on the order of the triples. Declarations at the same place go
    /// in the order of the text (where the object of their declaration triple stands within the statement), stale
    /// ones without spans after them by kind and IRI: never in the order of the keys, which follows Horned-OWL's set
    /// and differs from load to load; with a punned entity the order decides what Horned-OWL reads.
    ///
    /// A declaration Horned-OWL takes from another OWL type (`:p a owl:TransitiveProperty` declares an object
    /// property) has no triple of its own and an approximate span on the whole statement. A declaration triple at
    /// the statement's start would read differently from the text, so the types it comes from are given instead,
    /// where they stand. Only the declarations of the entities the group uses matter to how Horned-OWL reads it, and
    /// those of the stale components.
    fn context(
        &self,
        group: &BTreeSet<usize>,
        part: &RdfIndex,
    ) -> (Vec<(usize, rdf::Triple)>, BTreeSet<String>) {
        let (source, an, store) = (self.source, self.an, self.store);
        let text = an.tree.text();
        let mut used: BTreeSet<&str> = BTreeSet::new();
        for t in part.located.iter().filter(|t| group.contains(&t.block)) {
            used.insert(&t.triple.predicate);
            for term in [&t.triple.subject, &t.triple.object] {
                if let rdf::Term::Iri(iri) = term {
                    used.insert(iri);
                }
            }
        }
        let mut declarations: BTreeSet<AxiomKey> = an.candidates.keys().copied().collect();
        for iri in used {
            declarations.extend(store.declarations(&model::iri(iri)).map(|(_, key)| key));
        }
        let mut context: Vec<(usize, usize, String, rdf::Triple)> = Vec::new();
        let mut implied: Vec<(usize, usize, String, rdf::Triple, String)> = Vec::new();
        for key in declarations {
            let Some(comp) = store.get(key) else {
                continue;
            };
            let Some((kind, iri)) = model::declared(&comp.component) else {
                continue;
            };
            let spans = source.spans(key);
            // A stale component whose region reads again is read from the text, not given as context.
            let resolved =
                source.stale_map().contains_key(&key) && !an.candidates.contains_key(&key);
            let first = spans
                .iter()
                .find_map(|s| an.diff.old_to_new.get(s.block).copied().flatten());
            let at = if let Some(stale) = an.candidates.get(&key) {
                an.broken.get(stale.region).map(|b| b.range.start)
            } else if !resolved
                && (spans.is_empty() || !spans.iter().all(|s| self.in_group(group, s.block)))
            {
                Some(first.map_or(text.len(), |b| an.blocks()[b].range.start))
            } else {
                None
            };
            let Some(at) = at else {
                continue;
            };
            let name = format!("{kind:?} {iri}");
            let triple = declaration_triple(kind, iri.as_ref());
            match first {
                Some(block) if spans.iter().any(|s| s.quality == SpanQuality::Approximate) => {
                    implied.push((at, block, name, triple, iri.to_string()));
                }
                _ => {
                    // Within the statement, which is unchanged: old and new offsets agree.
                    let place = spans
                        .iter()
                        .filter_map(|s| {
                            let start = source.blocks().get(s.block)?.range.start;
                            s.ranges.last()?.start.checked_sub(start)
                        })
                        .min()
                        .unwrap_or(usize::MAX);
                    context.push((at, place, name, triple));
                }
            }
        }
        // The statements of the implied declarations are not in the index of the changed blocks; there are few.
        if !implied.is_empty() {
            let blocks: Vec<usize> = implied
                .iter()
                .map(|(_, block, ..)| *block)
                .collect::<BTreeSet<usize>>()
                .into_iter()
                .collect();
            let types = RdfIndex::of_blocks(&an.tree, an.blocks(), &an.excluded, &blocks);
            for (at, block, name, triple, iri) in implied {
                let found = owl_types(&types, block, &iri);
                if found.is_empty() {
                    context.push((at, usize::MAX, name, triple));
                    continue;
                }
                let start = an.blocks()[block].range.start;
                for (object, class) in found {
                    context.push((
                        at,
                        object.saturating_sub(start),
                        name.clone(),
                        type_triple(&iri, &class),
                    ));
                }
            }
        }
        context.sort();
        let mut injected: BTreeSet<String> = BTreeSet::new();
        let mut inserts: Vec<(usize, rdf::Triple)> = Vec::new();
        let mut seen: HashSet<(usize, rdf::Triple)> = HashSet::new();
        for (at, _, name, triple) in context {
            injected.insert(name);
            // Two implied declarations may come from the same type.
            if seen.insert((at, triple.clone())) {
                inserts.push((at, triple));
            }
        }
        (inserts, injected)
    }

    /// The entities whose declarations or `rdf:type` triples the reading of the group changed: they change how other
    /// statements read that use them. `injected`: the declarations given as context.
    fn changed_entities(
        &self,
        group: &BTreeSet<usize>,
        part: &RdfIndex,
        parsed: &ParsedOntology,
        injected: &BTreeSet<String>,
    ) -> BTreeSet<String> {
        let (source, an) = (self.source, self.an);
        let declarations = |comps: &mut dyn Iterator<Item = &Comp>| -> BTreeSet<(String, String)> {
            comps
                .filter_map(|c| model::declared(&c.component))
                .map(|(kind, iri)| (format!("{kind:?}"), iri.to_string()))
                .collect()
        };
        let group_old: Vec<usize> = (0..source.blocks().len())
            .filter(|&b| self.in_group(group, b))
            .collect();
        let old_comps: Vec<&Comp> = source
            .keys_in_blocks(group_old)
            .into_iter()
            .filter(|key| !an.candidates.contains_key(key))
            // Stale components whose region reads again (or is gone) are read from the text again.
            .chain(
                source
                    .stale_map()
                    .keys()
                    .copied()
                    .filter(|key| !an.candidates.contains_key(key)),
            )
            .filter_map(|key| self.store.get(key))
            .collect();
        let mut new_declarations = declarations(&mut parsed.components.iter().map(|c| &**c));
        new_declarations.retain(|(kind, iri)| !injected.contains(&format!("{kind} {iri}")));
        let old_declarations = declarations(&mut old_comps.iter().copied());
        // The `rdf:type` triples of the group, before and after: Horned-OWL takes the kind of an entity from them
        // (a class assertion makes an individual, `owl:TransitiveProperty` an object property), not only from
        // declarations.
        // The unchanged statements of the group give the same triples before and after; the changed old ones count
        // unless they are broken now (their components are stale and keep their context).
        let types = |located: &mut dyn Iterator<Item = &crate::turtle::LocatedTriple>| -> BTreeSet<(String, String)> {
            located
                .filter(|t| *t.triple.predicate == *RDF_TYPE)
                .filter_map(|t| match (&t.triple.subject, &t.triple.object) {
                    (rdf::Term::Iri(s), rdf::Term::Iri(o)) => Some((s.to_string(), o.to_string())),
                    _ => None,
                })
                .collect()
        };
        let new_types = types(&mut part.located.iter().filter(|t| group.contains(&t.block)));
        let mut old_types = types(
            &mut part
                .located
                .iter()
                .filter(|t| group.contains(&t.block) && self.kept.contains(&t.block)),
        );
        if let Some(old) = &self.old {
            old_types.extend(types(&mut old.located.iter().filter(|t| {
                overlapping(
                    &an.broken,
                    &map_range(&source.blocks()[t.block].range, &an.edit),
                )
                .is_none()
            })));
        }
        old_declarations
            .symmetric_difference(&new_declarations)
            .map(|(_, iri)| iri.clone())
            .chain(
                old_types
                    .symmetric_difference(&new_types)
                    .map(|(s, _)| s.clone()),
            )
            .collect()
    }

    /// The diff of what the group read against the components it held, or the whole document if the ontology id
    /// changed (it is the subject of imports and ontology annotations everywhere).
    fn diff(
        &self,
        group: BTreeSet<usize>,
        parsed: ParsedOntology,
        part: &RdfIndex,
    ) -> Result<GroupRead, ReparseError> {
        let (source, an, store) = (self.source, self.an, self.store);
        let old_id: Vec<&Comp> = store
            .ontology_ids()
            .filter_map(|(key, _)| store.get(key))
            .collect();
        let new_id: Vec<&Comp> = parsed
            .components
            .iter()
            .filter(|c| c.kind() == ComponentKind::OntologyID)
            .map(|c| &**c)
            .collect();
        if old_id != new_id {
            return Ok(GroupRead::Whole);
        }
        let in_group = |old: usize| self.in_group(&group, old);
        let mut scope: BTreeSet<AxiomKey> = BTreeSet::new();
        let group_old: Vec<usize> = (0..source.blocks().len())
            .filter(|&b| in_group(b))
            .collect();
        for key in source.keys_in_blocks(group_old) {
            if !an.candidates.contains_key(&key)
                && source.spans(key).iter().all(|s| in_group(s.block))
            {
                scope.insert(key);
            }
        }
        for key in source.stale_map().keys() {
            if !an.candidates.contains_key(key) {
                scope.insert(*key);
            }
        }
        let ontology = rdf::ontology_iri(&parsed.components);
        // A candidate whose triples the statements read again hold exactly is no longer stale (the writer locates it
        // there by the same rule): what Horned-OWL reads decides whether it stays. A removed declaration leaves such
        // triples meaning nothing.
        for key in an.candidates.keys() {
            if let Some(comp) = store.get(*key)
                && held_exactly(part, comp, ontology.as_ref(), an.blocks(), in_group)
            {
                scope.insert(*key);
            }
        }
        let mut found: Vec<AxiomKey> = Vec::new();
        let new: Vec<Located> = parsed
            .components
            .into_iter()
            .map(|comp| {
                let location = match store.find(&comp) {
                    Some(key) => {
                        found.push(key);
                        None
                    }
                    None => part
                        .spans(&comp, ontology.as_ref(), an.blocks())
                        .1
                        .map(|l| (l.block, l.item)),
                };
                (comp, location)
            })
            .collect();
        let diff = diff_scoped(store, &scope, new, |key| an.old_location(source, key));
        Ok(GroupRead::Diff(
            diff,
            GroupPlan {
                blocks: group,
                found,
            },
        ))
    }
}

/// The declaration triples of the stale declarations of `an`, each at the start of its broken region.
/// Several at one place are ordered by kind and IRI, not by key: the keys follow Horned-OWL's set and differ from
/// load to load, and the order of the triples matters to Horned-OWL.
fn stale_declarations(store: &ComponentStore, an: &Analysis) -> Vec<(usize, rdf::Triple)> {
    let mut ordered: Vec<(usize, String, rdf::Triple)> = an
        .candidates
        .iter()
        .filter_map(|(key, stale)| {
            let (kind, iri) = model::declared(&store.get(*key)?.component)?;
            let at = an.broken.get(stale.region)?.range.start;
            Some((
                at,
                format!("{kind:?} {iri}"),
                declaration_triple(kind, iri.as_ref()),
            ))
        })
        .collect();
    ordered.sort();
    ordered
        .into_iter()
        .map(|(at, _, triple)| (at, triple))
        .collect()
}

/// The class whose `rdf:type` declares an entity of `kind`.
fn declaration_class(kind: model::EntityKind) -> &'static str {
    match kind {
        model::EntityKind::Class => model::owl!("Class"),
        model::EntityKind::ObjectProperty => model::owl!("ObjectProperty"),
        model::EntityKind::DataProperty => model::owl!("DatatypeProperty"),
        model::EntityKind::AnnotationProperty => model::owl!("AnnotationProperty"),
        model::EntityKind::NamedIndividual => model::owl!("NamedIndividual"),
        model::EntityKind::Datatype => model::rdfs!("Datatype"),
    }
}

/// The triple that declares `iri` as an entity of `kind`.
fn declaration_triple(kind: model::EntityKind, iri: &str) -> rdf::Triple {
    type_triple(iri, declaration_class(kind))
}

/// `iri rdf:type class`.
fn type_triple(iri: &str, class: &str) -> rdf::Triple {
    rdf::Triple {
        subject: rdf::Term::iri(iri),
        predicate: RDF_TYPE.into(),
        object: rdf::Term::iri(class),
    }
}

/// The OWL types of `iri` in `block` other than declarations (`owl:TransitiveProperty`, `owl:FunctionalProperty`
/// …), from which Horned-OWL may take a declaration: the start of each object and the class, in text order.
fn owl_types(index: &RdfIndex, block: usize, iri: &str) -> Vec<(usize, String)> {
    let declarations = [
        model::EntityKind::Class,
        model::EntityKind::ObjectProperty,
        model::EntityKind::DataProperty,
        model::EntityKind::AnnotationProperty,
        model::EntityKind::NamedIndividual,
        model::EntityKind::Datatype,
    ]
    .map(declaration_class);
    index
        .located
        .iter()
        .filter(|t| {
            t.block == block
                && *t.triple.predicate == *RDF_TYPE
                && matches!(&t.triple.subject, rdf::Term::Iri(s) if s.as_ref() == iri)
        })
        .filter_map(|t| match &t.triple.object {
            rdf::Term::Iri(class)
                if class.starts_with(OWL) && !declarations.contains(&class.as_ref()) =>
            {
                Some((t.object.start, class.to_string()))
            }
            _ => None,
        })
        .collect()
}

/// The rejected statements of `source` that `edit` does not touch, where they are after it: they stay rejected
/// unless they are read again.
pub(super) fn carried_rejections(source: &SourceText, edit: &TextEdit) -> Vec<Range<usize>> {
    source
        .rejected()
        .iter()
        .filter(|r| !edit_changes(&edit.range, r))
        .map(|r| map_range(r, edit))
        .collect()
}

/// What reading the Turtle text gave: the diff, or blocks Horned-OWL rejects in addition.
pub(super) enum TurtleRead {
    Diff(DocDiff),
    Rejected(Vec<Range<usize>>),
}

/// Whether `index` holds every triple of `comp` exactly, in blocks that `within`.
fn held_exactly(
    index: &RdfIndex,
    comp: &Comp,
    ontology: Option<&model::Iri>,
    blocks: &[Block],
    within: impl Fn(usize) -> bool,
) -> bool {
    let (found, _) = index.spans(&Arc::new(comp.clone()), ontology, blocks);
    !found.is_empty()
        && found
            .iter()
            .all(|s| s.quality == SpanQuality::Exact && within(s.block))
}

pub(super) fn reparse_turtle(
    source: &SourceText,
    doc: &Document,
    imports: &[&ParsedOntology],
    an: &Analysis,
) -> Result<TurtleRead, ReparseError> {
    let store = doc.store();
    let index = an.turtle_index().map_err(ReparseError::Unreadable)?;
    let stale: Vec<Arc<Comp>> = an
        .candidates
        .keys()
        .filter_map(|key| store.get(*key))
        .map(|comp| Arc::new(comp.clone()))
        .collect();
    // Horned-OWL learns the declarations of the stale components: they are still in the model, and the rest of the
    // text must read as before. As declaration triples where they stood, like the group reading does: through the
    // import context it would ignore annotation properties, and its reading depends on the
    // order of the triples.
    let inserts = stale_declarations(store, an);
    let prefer: Vec<usize> = (0..an.blocks().len()).filter(|&b| an.affected[b]).collect();
    let (parsed, more) = read_turtle(
        &an.tree,
        an.blocks(),
        &an.broken,
        imports,
        &prefer,
        &inserts,
        None,
        Some(index),
    )
    .map_err(|err| {
        logging::debug!("Horned-OWL rejects the readable text", why = err);
        ReparseError::Unreadable(err.to_string())
    })?;
    if !more.is_empty() {
        return Ok(TurtleRead::Rejected(more));
    }
    let ontology = rdf::ontology_iri(&parsed.components);
    // A stale component whose triples the readable text holds exactly is no longer stale: it stays only if the
    // reading has it (see `reparse_turtle_group`).
    let stale: Vec<Arc<Comp>> = stale
        .into_iter()
        .filter(|comp| !held_exactly(index, comp, ontology.as_ref(), an.blocks(), |_| true))
        .collect();
    let new: Vec<Located> = parsed
        .components
        .into_iter()
        .map(|comp| {
            let location = if store.find(&comp).is_none() {
                index
                    .spans(&comp, ontology.as_ref(), an.blocks())
                    .1
                    .map(|l| (l.block, l.item))
            } else {
                None
            };
            (comp, location)
        })
        .chain(stale.into_iter().map(|comp| (comp, None)))
        .collect();
    Ok(TurtleRead::Diff(diff_located(store, new, |key| {
        an.old_location(source, key)
    })))
}
