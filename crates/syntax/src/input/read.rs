//! Reading a whole text tolerantly: a syntax error or a statement Horned-OWL rejects costs only its block.

use std::collections::{BTreeSet, HashSet};
use std::ops::Range;
use std::sync::Arc;

use model::{Comp, FileState, Format, LoadError, ParsedOntology, Unmapped, load_triples, rdf};

use super::ReadError;
use super::broken::{broken_regions, overlapping};
use crate::block_read::{BlockReads, Reader, read_blocks};
use crate::blocks::{Block, BlockKind, blocks_with_errors};
use crate::facts::NodeFacts;
use crate::source::{Broken, LoadedSource, PendingSource};
use crate::spans::{FromLoading, RdfIndex};
use crate::text::Text;
use crate::triples::Evaluated;
use crate::{SyntaxLanguage, SyntaxTree, parse, rdf_xml, turtle};

/// Reads `text` like loading does, but a syntax error only costs its block: Horned-OWL maps the triples of the Turtle
/// statements outside the broken regions, Manchester reads block by block. RDF/XML: Horned-OWL maps the triples of the node elements that
/// evaluate, one that is not RDF/XML costs its block; ill-formed XML does not load. Returns the components and the
/// source text for [`commands::Writer::add_document_with_source`](../commands/struct.Writer.html).
pub fn read_tolerant(
    language: SyntaxLanguage,
    text: impl Into<String>,
    imports: &[&ParsedOntology],
) -> Result<(ParsedOntology, LoadedSource), ReadError> {
    read_tree(parse(language, text)?, imports)
}

/// Like [`read_tolerant`], for a text parsed already: the resolver parses first to learn the imports
/// ([`SyntaxTree::header`]), then reads with the loaded closure.
pub fn read_tree(
    tree: SyntaxTree,
    imports: &[&ParsedOntology],
) -> Result<(ParsedOntology, LoadedSource), ReadError> {
    let (parsed, tree, rejected, from_loading) = read_parts(tree, None, imports)?;
    let blocks = tree.blocks();
    let loaded = LoadedSource::build(tree, blocks, &parsed.components, &rejected, from_loading);
    Ok((parsed, loaded))
}

/// Like [`read_tree`], without the span mapping: the document is usable at once, and its source text follows from
/// [`PendingSource::into_source_text`] on a snapshot. Turtle and RDF/XML index their triples only then.
pub fn read_tree_pending(
    tree: SyntaxTree,
    imports: &[&ParsedOntology],
) -> Result<(ParsedOntology, PendingSource), ReadError> {
    let (parsed, tree, rejected, from_loading) = read_parts(tree, None, imports)?;
    Ok((parsed, PendingSource::new(tree, rejected, from_loading)))
}

/// A text parsed for loading ([`crate::parse_for_loading`]): its tree and, for Turtle, its evaluation for
/// Horned-OWL, indexed, with the facts of the node of each block, made while it was parsed and belonging to this tree
/// only.
#[derive(Debug)]
pub struct LoadingTree {
    tree: SyntaxTree,
    evaluated: Option<(Evaluated, Vec<(usize, NodeFacts)>)>,
}

impl LoadingTree {
    /// `tree` with, for Turtle, its evaluation, indexed, and the facts of the node of each block.
    pub(crate) fn new(
        tree: SyntaxTree,
        evaluated: Option<(Evaluated, Vec<(usize, NodeFacts)>)>,
    ) -> LoadingTree {
        LoadingTree { tree, evaluated }
    }

    /// The syntax tree.
    pub fn tree(&self) -> &SyntaxTree {
        &self.tree
    }
}

/// Like [`read_tree_pending`], for a text [`crate::parse_for_loading`] parsed: Turtle is not evaluated again, and its
/// mapping takes the index loading made while Horned-OWL rejects none of its statements.
pub fn read_loading_pending(
    loading: LoadingTree,
    imports: &[&ParsedOntology],
) -> Result<(ParsedOntology, PendingSource), ReadError> {
    let (parsed, tree, rejected, from_loading) =
        read_parts(loading.tree, loading.evaluated, imports)?;
    Ok((parsed, PendingSource::new(tree, rejected, from_loading)))
}

/// What [`read_parts`] gives: the components, the tree, the rejected statements and what loading found that the
/// span mapping takes.
type ReadParts = (
    ParsedOntology,
    SyntaxTree,
    Vec<Range<usize>>,
    Option<FromLoading>,
);

/// Reads the text of `tree` with Horned-OWL as [`read_tree`] does: the components, the tree, the rejected Turtle
/// statements and what loading found that the span mapping takes.
///
/// `evaluated` is the evaluation of a Turtle text for Horned-OWL made while it was parsed; without it, the text is
/// evaluated here.
fn read_parts(
    tree: SyntaxTree,
    evaluated: Option<(Evaluated, Vec<(usize, NodeFacts)>)>,
    imports: &[&ParsedOntology],
) -> Result<ReadParts, ReadError> {
    let language = tree.language();
    let blocks = tree.blocks();
    // The text is the file; Turtle is read without its broken regions, which must not count.
    let file = FileState::of_chunks(tree.text().chunks().map(str::as_bytes));
    let mut rejected = Vec::new();
    let mut from_loading = None;
    let parsed = match language {
        SyntaxLanguage::Turtle => {
            // Horned-OWL maps the triples of our evaluation to OWL; statements with syntax
            // errors or problems yield none.
            let mut excluded = blocks_with_errors(&tree, &blocks);
            let (mut evaluated, facts) = match evaluated {
                Some((evaluated, facts)) => (evaluated, Some(facts)),
                None => (
                    tracing::info_span!("evaluate")
                        .in_scope(|| turtle::evaluate_for_loading(&tree, &excluded)),
                    None,
                ),
            };
            let parts = vec![(
                std::mem::take(&mut evaluated.interner),
                evaluated.loaded.take().unwrap_or_default(),
            )];
            let loaded = tracing::info_span!("load_triples")
                .in_scope(|| load_triples(Format::Turtle, parts, imports, file.clone()));
            match loaded {
                Ok(parsed) => {
                    from_loading =
                        facts.map(|facts| FromLoading::Turtle(Box::new(evaluated), facts));
                    ParsedOntology { file, ..parsed }
                }
                // Horned-OWL rejects the triples as a whole: the text finds the statements without which it reads.
                // In rounds, as an input does: without a rejected directive, the statements using its prefix no
                // longer evaluate and are broken; the next round finds the statements Horned-OWL rejects.
                Err(_) => {
                    // The mapping evaluates the text anew without the statements rejected.
                    let mut problems = std::mem::take(&mut evaluated.problems);
                    drop(evaluated);
                    loop {
                        let mut unreadable = problems.clone();
                        unreadable.extend(&excluded);
                        let broken = broken_regions(&tree, &blocks, &unreadable);
                        let (parsed, more) =
                            read_turtle(&tree, &blocks, &broken, imports, &[], &[], None, None)?;
                        let directives: Vec<usize> = (0..blocks.len())
                            .filter(|&b| {
                                blocks[b].kind == BlockKind::Directive
                                    && more.contains(&blocks[b].range)
                            })
                            .collect();
                        rejected.extend(more);
                        if directives.is_empty() {
                            rejected.sort_by_key(|r| r.start);
                            break ParsedOntology { file, ..parsed };
                        }
                        excluded.extend(directives);
                        problems = tracing::info_span!("evaluate")
                            .in_scope(|| turtle::evaluate_for_loading(&tree, &excluded))
                            .problems;
                    }
                }
            }
        }
        SyntaxLanguage::Manchester | SyntaxLanguage::Functional => {
            let _span = tracing::info_span!("block_reads").entered();
            let broken = broken_regions(&tree, &blocks, &[]);
            let reader = Reader::new(&tree, &blocks);
            let reads = read_blocks(&reader, tree.text(), &blocks, &|i| {
                overlapping(&broken, &blocks[i].range).is_some()
            });
            let parsed = ParsedOntology {
                format: language.format(),
                components: union_of(&reads),
                prefixes: Some(tree.prefixes()),
                unmapped: Unmapped::default(),
                file,
            };
            // Kept for the span mapping, which reads the same blocks.
            return Ok((parsed, tree, rejected, Some(FromLoading::Reads(reads))));
        }
        SyntaxLanguage::RdfXml => {
            // XML is not error-tolerant: an ill-formed text does not load.
            if let Some(error) = tree.unreadable() {
                return Err(ReadError::Load(LoadError::Parse {
                    format: Format::RdfXml,
                    message: format!(
                        "the XML is not well-formed in line {}",
                        error.start.line_number()
                    ),
                    offset: Some(error.range.start as u64),
                }));
            }
            // Horned-OWL maps the triples of our evaluation to OWL instead of parsing the text again.
            let (parts, evaluated) =
                tracing::info_span!("evaluate").in_scope(|| rdf_xml::evaluate_for_loading(&tree));
            let parsed = tracing::info_span!("load_triples")
                .in_scope(|| load_triples(Format::RdfXml, parts, imports, file.clone()))?;
            // Horned-OWL does not report the namespaces of RDF/XML; the root element declares them.
            let parsed = ParsedOntology {
                prefixes: Some(tree.prefixes()),
                file,
                ..parsed
            };
            let from_loading = FromLoading::RdfXml(Box::new(evaluated));
            return Ok((parsed, tree, Vec::new(), Some(from_loading)));
        }
    };
    Ok((parsed, tree, rejected, from_loading))
}

/// The components of `reads`, each once, in block order.
fn union_of(reads: &BlockReads) -> Vec<Arc<Comp>> {
    let mut seen: HashSet<&Arc<Comp>> = HashSet::new();
    reads
        .iter()
        .flatten()
        .flatten()
        .flatten()
        .filter(|comp| seen.insert(*comp))
        .map(Arc::clone)
        .collect()
}

/// Reads a Functional Syntax text block by block, on several threads, without a syntax tree: the document is usable
/// at once, its tree is parsed when its source text is mapped ([`PendingSource::into_source_text`]), which takes the
/// reads of the blocks along. Horned-OWL never parses the whole text: its reader of a whole document needs more
/// memory than tree and model together. A block Horned-OWL does not read costs only itself.
pub fn read_functional_pending(text: &str) -> (ParsedOntology, PendingSource) {
    let file = FileState::of(text.as_bytes());
    let text = Text::new(text);
    let blocks = crate::functional::blocks(&text);
    let reads = {
        let _span = tracing::info_span!("block_reads").entered();
        let reader =
            crate::block_read::Reader::Functional(crate::functional::Reader::new(&text, &blocks));
        read_blocks(&reader, &text, &blocks, &|_| false)
    };
    let prefixes = crate::functional::prefixes_of(&text, &blocks);
    let parsed = ParsedOntology {
        format: Format::Functional,
        components: union_of(&reads),
        prefixes: Some(prefixes.clone()),
        unmapped: Unmapped::default(),
        file,
    };
    (
        parsed,
        PendingSource::unparsed(text, SyntaxLanguage::Functional, prefixes, reads),
    )
}

/// Reads the Turtle text of `tree` with Horned-OWL, without the `broken` regions. If Horned-OWL rejects it as a
/// whole, finds statements without which it reads, by bisection: first among `prefer` (the blocks an edit
/// touched), then among all. Returns the components and the ranges of the rejected blocks.
///
/// With `only`, Horned-OWL reads just the directives and the statements `only`, with the triples `inserts` (at
/// their places) between them, in text order: in proportion to them rather than to the document. The statements
/// `index` evaluated are not evaluated again.
#[allow(clippy::too_many_arguments)]
pub(super) fn read_turtle(
    tree: &SyntaxTree,
    blocks: &[Block],
    broken: &[Broken],
    imports: &[&ParsedOntology],
    prefer: &[usize],
    inserts: &[(usize, rdf::Triple)],
    only: Option<&BTreeSet<usize>>,
    index: Option<&RdfIndex>,
) -> Result<(ParsedOntology, Vec<Range<usize>>), LoadError> {
    let only_list: Option<Vec<usize>> = only.map(|only| only.iter().copied().collect());
    // The triples of our evaluation, as loading reads them: the names of anonymous individuals are those of loading.
    let read = |blank: &[usize]| {
        let excluded: Vec<usize> = (0..blocks.len())
            .filter(|&b| overlapping(broken, &blocks[b].range).is_some())
            .chain(blank.iter().copied())
            .collect();
        let part = tracing::info_span!("evaluate").in_scope(|| {
            turtle::evaluate_for_reading(
                tree,
                blocks,
                &excluded,
                only_list.as_deref(),
                inserts,
                index,
            )
        });
        tracing::info_span!("load_triples").in_scope(|| {
            load_triples(
                Format::Turtle,
                vec![part],
                imports,
                FileState::of_chunks(std::iter::empty()),
            )
        })
    };
    let mut err = match read(&[]) {
        Ok(parsed) => return Ok((parsed, Vec::new())),
        Err(err) => err,
    };
    let pool: Vec<usize> = (0..blocks.len())
        .filter(|&b| {
            matches!(blocks[b].kind, BlockKind::Statement | BlockKind::Directive)
                && overlapping(broken, &blocks[b].range).is_none()
                && only
                    .is_none_or(|only| only.contains(&b) || blocks[b].kind == BlockKind::Directive)
        })
        .collect();
    let mut rejected: Vec<usize> = Vec::new();
    loop {
        let open = |set: &[usize]| -> Vec<usize> {
            set.iter()
                .copied()
                .filter(|b| pool.contains(b) && !rejected.contains(b))
                .collect()
        };
        let with =
            |extra: &[usize]| -> Vec<usize> { rejected.iter().chain(extra).copied().collect() };
        // The set to search: blanking all of it must make the text read.
        let preferred = open(prefer);
        let set = if !preferred.is_empty() && read(&with(&preferred)).is_ok() {
            preferred
        } else {
            let all = open(&pool);
            if all.is_empty() || read(&with(&all)).is_err() {
                return Err(err);
            }
            all
        };
        // The smallest prefix of `set` that, kept while the rest is blanked, does not read ends with a culprit.
        let (mut ok, mut fails) = (0, set.len());
        while fails - ok > 1 {
            let mid = (ok + fails) / 2;
            if read(&with(&set[mid..])).is_ok() {
                ok = mid;
            } else {
                fails = mid;
            }
        }
        rejected.push(set[fails - 1]);
        match read(&rejected) {
            Ok(parsed) => {
                rejected.sort_unstable();
                return Ok((parsed, rejected_ranges(blocks, rejected)));
            }
            Err(next) => err = next,
        }
    }
}

/// The ranges of the rejected `blocks`. If a directive is among them, only the directives: blanked, a prefix
/// declaration takes the statements that use it along, and those count as broken, not as statements Horned-OWL
/// rejects. Other statements it rejects come back on the next read.
fn rejected_ranges(blocks: &[Block], rejected: Vec<usize>) -> Vec<Range<usize>> {
    let directive = |&b: &usize| blocks[b].kind == BlockKind::Directive;
    let keep: Vec<usize> = if rejected.iter().any(directive) {
        rejected.into_iter().filter(directive).collect()
    } else {
        rejected
    };
    keep.into_iter().map(|b| blocks[b].range.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SyntaxLanguage, parse};

    #[test]
    fn rejected_directive_comes_back_alone() {
        let text = "@prefix : <http://e/> .\n:A a :C .\n@prefix ex: <http://e/x#> .\nex:B a :C .\n";
        let tree = parse(SyntaxLanguage::Turtle, text).unwrap();
        let blocks = tree.blocks();
        let kinds: Vec<BlockKind> = blocks.iter().map(|b| b.kind).collect();
        assert_eq!(
            kinds,
            [
                BlockKind::Directive,
                BlockKind::Statement,
                BlockKind::Directive,
                BlockKind::Statement
            ]
        );
        let range = |b: usize| blocks[b].range.clone();
        assert_eq!(rejected_ranges(&blocks, vec![1, 2, 3]), [range(2)]);
        assert_eq!(rejected_ranges(&blocks, vec![1, 3]), [range(1), range(3)]);
        assert_eq!(
            rejected_ranges(&blocks, Vec::new()),
            Vec::<Range<usize>>::new()
        );
    }
}
