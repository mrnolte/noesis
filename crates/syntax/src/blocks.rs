//! Blocks of a source text: the units the span mapping assigns components to and the syntax layer rewrites; a
//! broken block costs only its own components.

use std::collections::{HashSet, VecDeque};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use tree_sitter::{Node, Tree};

use crate::segments::Segment;
use crate::shift::{Delta, EditShape};
use crate::xml::XmlIndex;
use crate::{SyntaxLanguage, SyntaxTree};

/// What a [`Block`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockKind {
    /// Turtle: a `@prefix`, `@base`, `PREFIX` or `BASE` directive.
    Directive,
    /// Turtle: one statement (`subject predicate object ; … .`).
    Statement,
    /// Manchester: a `Prefix:` declaration.
    Prefix,
    /// Manchester: the `Ontology:` header with ontology IRI, version IRI, imports and ontology annotations;
    /// Functional: `Ontology(` with the same parts. A Functional prefix declaration is a [`BlockKind::Prefix`].
    Header,
    /// Manchester: an entity frame (`Class:`, `ObjectProperty:`, …).
    Frame(FrameKind),
    /// Manchester: a misc axiom (`EquivalentClasses:`, `DisjointClasses:`, `SameIndividual:`, …).
    Misc,
    /// RDF/XML: the start tag of `rdf:RDF` with the namespace declarations.
    Namespaces,
    /// RDF/XML: a node element directly below `rdf:RDF`.
    Element,
    /// Functional: one axiom inside `Ontology(…)`.
    Axiom,
}

/// The kind of a Manchester entity frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameKind {
    /// `Class:`
    Class,
    /// `ObjectProperty:`
    ObjectProperty,
    /// `DataProperty:`
    DataProperty,
    /// `AnnotationProperty:`
    AnnotationProperty,
    /// `Individual:`
    Individual,
    /// `Datatype:`
    Datatype,
}

impl FrameKind {
    /// The keyword that opens the frame, with colon.
    pub fn keyword(self) -> &'static str {
        match self {
            FrameKind::Class => "Class:",
            FrameKind::ObjectProperty => "ObjectProperty:",
            FrameKind::DataProperty => "DataProperty:",
            FrameKind::AnnotationProperty => "AnnotationProperty:",
            FrameKind::Individual => "Individual:",
            FrameKind::Datatype => "Datatype:",
        }
    }

    fn of_node(kind: &str) -> Option<FrameKind> {
        Some(match kind {
            "class_frame" => FrameKind::Class,
            "object_property_frame" => FrameKind::ObjectProperty,
            "data_property_frame" => FrameKind::DataProperty,
            "annotation_property_frame" => FrameKind::AnnotationProperty,
            "individual_frame" => FrameKind::Individual,
            "datatype_frame" => FrameKind::Datatype,
            _ => return None,
        })
    }
}

/// A top-level unit of a source text: a Turtle directive or statement, a Manchester prefix declaration, header,
/// frame or misc axiom, the root start tag or a node element of RDF/XML, a Functional prefix declaration, header or
/// axiom. Blocks do not overlap and are in text
/// order; comments between them belong to none.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Block {
    /// What the block is.
    pub kind: BlockKind,
    /// The byte range in the text.
    pub range: Range<usize>,
    /// The byte range of the subject: the subject of a Turtle statement, the entity of a Manchester frame, the
    /// value of `rdf:about`, `rdf:ID` or `rdf:nodeID` of an RDF/XML node element. `None` for other blocks and for
    /// a Turtle statement whose subject is a blank node property list.
    pub subject: Option<Range<usize>>,
}

impl SyntaxTree {
    /// The blocks of the text, in text order. Text the grammar cannot place (an error node outside any block) is
    /// in no block. RDF/XML: the root start tag and the node elements below it; none if the document is not
    /// well-formed. Functional: found lexically, so that a syntax error costs only its block.
    pub fn blocks(&self) -> Vec<Block> {
        if self.language() == SyntaxLanguage::Functional {
            return crate::functional::blocks(self.text());
        }
        if let Some(index) = self.xml() {
            return xml_blocks(index);
        }
        self.segments()
            .iter()
            .flat_map(|s| s.blocks.iter().cloned())
            .collect()
    }
}

/// The syntax nodes of blocks, one block at a time: it holds the tree of the segment of the last block asked
/// for, so that blocks in text order fetch each segment's tree once. Going on segment by segment through segments
/// whose trees the cache dropped, it parses the next ones ahead on several threads, more the longer it goes on, and
/// the batch after them in the background while the caller works on these. A jump past them parses the segment
/// asked for alone: a few blocks far apart do not parse the segments between them.
pub(crate) struct BlockNodes<'s> {
    tree: &'s SyntaxTree,
    /// The index of the segment whose tree is held, and the tree.
    held: Option<(usize, Tree)>,
    /// The same for a look back to a segment before it (the statement before a block), so that the held one stays.
    behind: Option<(usize, Tree)>,
    /// Trees of the segments after it, parsed ahead.
    ahead: VecDeque<(usize, Tree)>,
    /// How many segments the next segment without tree parses ahead.
    run: usize,
    /// The batch parsed in the background: the index of its first segment and the job.
    pending: Option<(usize, JoinHandle<Vec<Option<Tree>>>)>,
    /// Set when these nodes are no longer asked for: the background job stops parsing.
    done: Arc<AtomicBool>,
}

/// The most segments read ahead at once, per thread.
const READ_AHEAD_PER_THREAD: usize = 4;

impl<'s> BlockNodes<'s> {
    /// The nodes of the blocks of `tree`.
    pub(crate) fn new(tree: &'s SyntaxTree) -> BlockNodes<'s> {
        BlockNodes {
            tree,
            held: None,
            behind: None,
            ahead: VecDeque::new(),
            run: 1,
            pending: None,
            done: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The text whose blocks these are.
    pub(crate) fn tree(&self) -> &'s SyntaxTree {
        self.tree
    }

    /// The syntax node of the block `block`, found without walking the other blocks; `None` for RDF/XML or a range
    /// that is not a block.
    pub(crate) fn node(&mut self, block: &Block) -> Option<Node<'_>> {
        let syntax = self.tree.segment_syntax();
        if !syntax.has_trees() {
            return None;
        }
        let segments = self.tree.segments();
        let holder = segments
            .partition_point(|s| s.range.start <= block.range.start)
            .checked_sub(1)?;
        let back = self.held.as_ref().is_some_and(|(i, _)| holder < *i);
        if back {
            if self.behind.as_ref().is_none_or(|(i, _)| *i != holder) {
                let segment = segments.get(holder)?;
                let tree = segment
                    .kept_tree()
                    .or_else(|| self.tree.segment_tree(segment))?;
                self.behind = Some((holder, tree));
            }
        } else if self.held.as_ref().is_none_or(|(i, _)| *i != holder) {
            let previous = self.held.as_ref().map(|(i, _)| *i);
            self.held = Some((holder, self.fetch(segments, holder, previous)?));
        }
        let (_, tree) = if back {
            self.behind.as_ref()?
        } else {
            self.held.as_ref()?
        };
        syntax.block_node(tree.root_node(), block)
    }

    /// The tree of segment `index`, after the held one `previous` if any: parsed ahead, kept by the cache, or
    /// parsed.
    fn fetch(
        &mut self,
        segments: &[Segment],
        index: usize,
        previous: Option<usize>,
    ) -> Option<Tree> {
        let segment = segments.get(index)?;
        let Some(previous) = previous else {
            return segment
                .kept_tree()
                .or_else(|| self.tree.segment_tree(segment));
        };
        if let Some(tree) = self.take_ahead(index) {
            self.prefetch(segments, index);
            return Some(tree);
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|(first, _)| *first <= index)
            && let Some((first, job)) = self.pending.take()
        {
            // The pass caught up with the background: parse more at once.
            self.grow();
            let trees = job.join().unwrap_or_default();
            self.ahead = (first..)
                .zip(trees)
                .filter_map(|(i, tree)| Some((i, tree?)))
                .collect();
            if let Some(tree) = self.take_ahead(index) {
                self.prefetch(segments, index);
                return Some(tree);
            }
        }
        if let Some(tree) = segment.kept_tree() {
            return Some(tree);
        }
        // Segments without blocks between the held one and this one do not break a pass.
        let jumped = segments
            .get(previous + 1..index)
            .is_none_or(|between| between.iter().any(|s| !s.blocks.is_empty()));
        if jumped {
            self.run = 1;
            return self.tree.segment_tree(segment);
        }
        self.grow();
        let end = (index + self.run).min(segments.len());
        let mut trees = crate::segments::trees_of(
            self.tree.text(),
            &segments[index..end],
            &AtomicBool::new(false),
        )
        .into_iter()
        .zip(index..);
        let first = trees.next()?.0;
        self.ahead = trees.filter_map(|(tree, i)| Some((i, tree?))).collect();
        self.prefetch(segments, index);
        first
    }

    /// Parses twice as many segments ahead, up to a limit.
    fn grow(&mut self) {
        self.run = (self.run * 2).min(crate::parallel::threads() * READ_AHEAD_PER_THREAD);
    }

    /// The tree of segment `index` if it was parsed ahead; the ones before it are left.
    fn take_ahead(&mut self, index: usize) -> Option<Tree> {
        while self.ahead.front().is_some_and(|(i, _)| *i < index) {
            self.ahead.pop_front();
        }
        if self.ahead.front().is_some_and(|(i, _)| *i == index) {
            return self.ahead.pop_front().map(|(_, tree)| tree);
        }
        None
    }

    /// Starts parsing the batch after the trees parsed ahead of segment `index` in the background, if a pass goes
    /// on and none is under way.
    fn prefetch(&mut self, segments: &[Segment], index: usize) {
        if self.run < 2 || self.pending.is_some() {
            return;
        }
        let start = self.ahead.back().map_or(index, |(i, _)| *i) + 1;
        let end = (start + self.run).min(segments.len());
        if start >= end {
            return;
        }
        let text = self.tree.text().clone();
        let batch = segments[start..end].to_vec();
        let done = Arc::clone(&self.done);
        let job = std::thread::spawn(move || crate::segments::trees_of(&text, &batch, &done));
        self.pending = Some((start, job));
    }
}

impl Drop for BlockNodes<'_> {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
    }
}

/// The blocks of an RDF/XML text: the root start tag (if the root is `rdf:RDF`), then the node elements.
fn xml_blocks(index: &XmlIndex) -> Vec<Block> {
    if index.error.is_some() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(index.blocks().len() + 1);
    if let Some(root) = index.root.as_ref().filter(|root| root.rdf) {
        out.push(Block {
            kind: BlockKind::Namespaces,
            range: root.tag.clone(),
            subject: None,
        });
    }
    out.extend(index.blocks().iter().map(|b| Block {
        kind: BlockKind::Element,
        range: b.range(),
        subject: b.subject(),
    }));
    out
}

/// The blocks a syntax error touches. They do not read, also when the error is around them (the whole text is one
/// error node, and the blocks are inside it) rather than in them. None for Functional, where Horned-OWL decides
/// (see [`SyntaxLanguage::errors_break_blocks`]).
pub(crate) fn blocks_with_errors(tree: &SyntaxTree, blocks: &[Block]) -> Vec<usize> {
    if !tree.language().errors_break_blocks() {
        return Vec::new();
    }
    let errors = tree.errors();
    (0..blocks.len())
        .filter(|&i| {
            errors
                .iter()
                .any(|e| error_touches(&e.range, &blocks[i].range))
        })
        .collect()
}

/// The syntax errors that differ between `old` and `new`, its tree after `edits` (sorted, disjoint), as ranges in
/// the new text; old errors moved by the edits (a position inside an edit goes to the edge of its replacement).
/// Error recovery can put an error over text no edit touched (a lone `"` reaches back over the statements before
/// it), so a block whose text stayed can gain or lose one.
pub(crate) fn changed_errors(
    old: &SyntaxTree,
    new: &SyntaxTree,
    edits: &[EditShape],
) -> Vec<Range<usize>> {
    // An insertion at the position moves it, also the end of an error: such an error counts as changed, which
    // only costs a block evaluated again.
    let moved = |offset: usize, end: bool| {
        let mut delta = Delta::default();
        for edit in edits {
            if offset < edit.range.start {
                break;
            }
            if offset < edit.range.end {
                let edge = edit.range.start + if end { edit.len } else { 0 };
                return delta.apply(edge);
            }
            delta += edit.delta();
        }
        delta.apply(offset)
    };
    let old: HashSet<Range<usize>> = old
        .errors()
        .into_iter()
        .map(|e| moved(e.range.start, false)..moved(e.range.end, true))
        .collect();
    let new: HashSet<Range<usize>> = new.errors().into_iter().map(|e| e.range).collect();
    let mut out: Vec<Range<usize>> = old.symmetric_difference(&new).cloned().collect();
    out.sort_by_key(|r| (r.start, r.end));
    out
}

/// Whether the error at `error` touches the block at `block`: overlaps it, or, for a missing node, lies in it or on
/// its border (a missing `.` at the end of one statement is also at the start of the next).
pub(crate) fn error_touches(error: &Range<usize>, block: &Range<usize>) -> bool {
    if error.is_empty() {
        block.start <= error.start && error.start <= block.end
    } else {
        error.start < block.end && block.start < error.end
    }
}

/// The named children of `node` that are not comments.
pub(crate) fn children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|child| !child.is_extra())
        .collect()
}

pub(crate) fn turtle_blocks(root: Node<'_>) -> Vec<(Block, Node<'_>)> {
    children(root)
        .into_iter()
        .filter_map(|node| {
            let (kind, subject) = match node.kind() {
                "directive" => (BlockKind::Directive, None),
                "triple" => (
                    BlockKind::Statement,
                    children(node)
                        .into_iter()
                        .find(|child| child.kind() == "subject")
                        .map(|subject| subject.byte_range()),
                ),
                _ => return None,
            };
            Some((
                Block {
                    kind,
                    range: node.byte_range(),
                    subject,
                },
                node,
            ))
        })
        .collect()
}

pub(crate) fn manchester_blocks(root: Node<'_>) -> Vec<(Block, Node<'_>)> {
    let mut blocks = Vec::new();
    for node in children(root) {
        match node.kind() {
            "prefix_declaration" => blocks.push((
                Block {
                    kind: BlockKind::Prefix,
                    range: node.byte_range(),
                    subject: None,
                },
                node,
            )),
            "ontology" => ontology_blocks(node, &mut blocks),
            _ => {}
        }
    }
    blocks
}

/// The range of the Manchester header of the `ontology` node: the keyword, ontology and version IRI, imports and
/// annotations, everything before the first frame or misc axiom; `None` if it has none of these.
pub(crate) fn manchester_header(ontology: Node<'_>) -> Option<Range<usize>> {
    let mut cursor = ontology.walk();
    let end = ontology
        .children(&mut cursor)
        .filter(|child| !child.is_extra())
        .take_while(|child| FrameKind::of_node(child.kind()).is_none() && !is_misc(child.kind()))
        .filter(|child| !child.is_error())
        .last()?
        .end_byte();
    Some(ontology.start_byte()..end)
}

/// The header and the frames of the `ontology` node.
fn ontology_blocks<'t>(ontology: Node<'t>, blocks: &mut Vec<(Block, Node<'t>)>) {
    let mut frames = Vec::new();
    let mut cursor = ontology.walk();
    for child in ontology.children(&mut cursor) {
        if child.is_extra() {
            continue;
        }
        if let Some(kind) = FrameKind::of_node(child.kind()) {
            let subject = children(child)
                .into_iter()
                .find(|c| c.kind().ends_with("_iri") || c.kind() == "node_id")
                .map(|c| c.byte_range());
            frames.push((
                Block {
                    kind: BlockKind::Frame(kind),
                    range: child.byte_range(),
                    subject,
                },
                child,
            ));
        } else if is_misc(child.kind()) {
            frames.push((
                Block {
                    kind: BlockKind::Misc,
                    range: child.byte_range(),
                    subject: None,
                },
                child,
            ));
        }
    }
    if let Some(range) = manchester_header(ontology) {
        blocks.push((
            Block {
                kind: BlockKind::Header,
                range,
                subject: None,
            },
            ontology,
        ));
    }
    blocks.extend(frames);
}

fn is_misc(kind: &str) -> bool {
    matches!(
        kind,
        "equivalent_classes"
            | "disjoint_classes"
            | "equivalent_object_properties"
            | "disjoint_object_properties"
            | "equivalent_data_properties"
            | "disjoint_data_properties"
            | "same_individual"
            | "different_individuals"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    fn kinds_and_texts(language: SyntaxLanguage, text: &str) -> Vec<(BlockKind, String)> {
        let tree = parse(language, text).unwrap();
        tree.blocks()
            .into_iter()
            .map(|b| (b.kind, text[b.range].to_owned()))
            .collect()
    }

    #[test]
    fn turtle_blocks_are_directives_and_statements() {
        let text = "@prefix : <http://e/> .\n# comment\n:A a :C ;\n  :p :B .\n[ a :D ] .\n";
        assert_eq!(
            kinds_and_texts(SyntaxLanguage::Turtle, text),
            vec![
                (BlockKind::Directive, "@prefix : <http://e/> .".to_owned()),
                (BlockKind::Statement, ":A a :C ;\n  :p :B .".to_owned()),
                (BlockKind::Statement, "[ a :D ] .".to_owned()),
            ]
        );
        let tree = parse(SyntaxLanguage::Turtle, text).unwrap();
        let blocks = tree.blocks();
        assert_eq!(blocks[1].subject.clone().map(|r| &text[r]), Some(":A"));
        assert_eq!(blocks[2].subject, None);
    }

    #[test]
    fn manchester_blocks_are_prefixes_header_and_frames() {
        let text = "Prefix: : <http://e/>\nOntology: <http://e/o>\n  Import: <http://e/i>\n\n\
                    Class: :A\n  SubClassOf: :B\n\nDisjointClasses: :A, :B\n";
        assert_eq!(
            kinds_and_texts(SyntaxLanguage::Manchester, text),
            vec![
                (BlockKind::Prefix, "Prefix: : <http://e/>".to_owned()),
                (
                    BlockKind::Header,
                    "Ontology: <http://e/o>\n  Import: <http://e/i>".to_owned()
                ),
                (
                    BlockKind::Frame(FrameKind::Class),
                    "Class: :A\n  SubClassOf: :B".to_owned()
                ),
                (BlockKind::Misc, "DisjointClasses: :A, :B".to_owned()),
            ]
        );
    }
}

#[cfg(test)]
mod pass_tests {
    use std::time::{Duration, Instant};

    use proptest::prelude::*;

    use super::*;

    /// What a node is, for comparing: its kind, range and tree.
    fn shape(node: Option<Node<'_>>) -> Option<(String, Range<usize>, String)> {
        node.map(|n| (n.kind().to_owned(), n.byte_range(), n.to_sexp()))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        // Whatever order the blocks are asked for in (passes forward, look backs, jumps), the nodes are those of
        // the trees all kept.
        #[test]
        fn block_nodes_without_kept_trees_equal_the_kept_ones(
            path in prop::sample::select(vec![
                "acme-mfg/ontologies/mfg.ttl",
                "edge-cases/ttl/broken-blocks.ttl",
                "edge-cases/ttl/blank-node-lists.ttl",
            ]),
            moves in prop::collection::vec((any::<usize>(), 0usize..40, any::<bool>()), 1..12),
        ) {
            let text = String::from_utf8(testkit::entry(path).read()).unwrap_or_else(|e| panic!("{e}"));
            crate::segments::set_segmenting(64, 1);
            let before = crate::segments::set_tree_budget(usize::MAX);
            let kept = crate::parse(SyntaxLanguage::Turtle, text.clone()).unwrap_or_else(|e| panic!("{e}"));
            crate::segments::set_tree_budget(0);
            let dropping = crate::parse(SyntaxLanguage::Turtle, text).unwrap_or_else(|e| panic!("{e}"));
            crate::segments::set_tree_budget(before);
            let blocks = kept.blocks();
            prop_assert_eq!(&dropping.blocks(), &blocks);
            prop_assume!(!blocks.is_empty());
            let mut from_kept = BlockNodes::new(&kept);
            let mut from_dropping = BlockNodes::new(&dropping);
            for (at, run, back) in moves {
                let start = at % blocks.len();
                let order: Vec<usize> = if back {
                    (start.saturating_sub(run)..=start).rev().collect()
                } else {
                    (start..(start + run + 1).min(blocks.len())).collect()
                };
                for i in order {
                    prop_assert_eq!(
                        shape(from_dropping.node(&blocks[i])),
                        shape(from_kept.node(&blocks[i])),
                        "block {}", i
                    );
                }
            }
        }
    }

    /// The shortest of three runs of `f`.
    fn fastest(mut f: impl FnMut()) -> Duration {
        (0..3)
            .map(|_| {
                let start = Instant::now();
                f();
                start.elapsed()
            })
            .min()
            .unwrap_or_default()
    }

    /// Prints how long go-base in Turtle takes to parse, and a pass over the nodes of all its blocks, with the
    /// trees kept and with the default budget of the tree cache.
    #[test]
    #[ignore = "needs `just go-formats` and a release build"]
    fn turtle_parse_and_pass_times() {
        let path = testkit::corpus_dir().join("fetched/go-ofn/go-base.ttl");
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for (name, budget) in [
            ("all trees kept", usize::MAX),
            ("default budget", 64 * 1024 * 1024),
        ] {
            crate::segments::set_tree_budget(budget);
            let mut tree = None;
            let parse = fastest(|| {
                tree = Some(
                    crate::parse(SyntaxLanguage::Turtle, text.clone())
                        .unwrap_or_else(|e| panic!("{e}")),
                );
            });
            let Some(tree) = tree else {
                return;
            };
            let blocks = tree.blocks();
            let mut found = 0;
            let pass = fastest(|| {
                let mut nodes = BlockNodes::new(&tree);
                found = blocks.iter().filter(|b| nodes.node(b).is_some()).count();
            });
            println!(
                "{name}: parse {parse:?}, pass over {found} of {} blocks {pass:?}",
                blocks.len()
            );
        }
    }
}
