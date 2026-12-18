//! RDF triples of a Turtle syntax tree, with their block, top-level property and byte ranges.
//!
//! Terms use RDF 1.1 normal form ([`model::rdf::Literal`]); prefixes and the base IRI apply in text order.
//! Span mapping keeps the located triples. Loading drains each statement into Horned-OWL's triples for OWL
//! mapping; corpus tests compare the evaluation with oxttl.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use model::HornedTriples;
use model::rdf::{BlankSeed, Interner, Literal, Term, Triple};
use oxiri::Iri;
use tree_sitter::{Node, Tree};

use crate::SyntaxTree;
use crate::spans::RdfIndex;

use crate::blocks::{Block, BlockKind, BlockNodes, children, error_touches};
use crate::facts::NodeFacts;
use crate::segments::{Segment, SegmentSyntax};
use crate::text::Text;
use crate::triples::Pending;
pub(crate) use crate::triples::{Evaluated, LocatedTriple};
use model::vocab::{RDF, XSD};

/// Evaluates the directives and statements of a Turtle tree. Statements with syntax errors or problems yield no
/// triples; directives with syntax errors or problems declare nothing.
#[cfg(test)]
pub(crate) fn evaluate(tree: &SyntaxTree) -> Evaluated {
    evaluate_excluding(tree, &[])
}

/// Like [`evaluate`], as if the blocks `excluded` (directives and statements Horned-OWL rejects) were not there.
pub(crate) fn evaluate_excluding(tree: &SyntaxTree, excluded: &[usize]) -> Evaluated {
    evaluate_tree(
        tree,
        excluded,
        Purpose::Index,
        None::<&NodeVisit<'_, ()>>,
        crate::parallel::threads(),
    )
    .0
}

/// Like [`evaluate_excluding`], evaluating of the statements only those in `only` (the directives all), without
/// walking the other blocks: what an input changed, when the prefixes stay. `blocks` are the blocks of `tree` (from
/// the block table); the other statements are not evaluated at all (they record no subject either).
pub(crate) fn evaluate_blocks(
    tree: &SyntaxTree,
    blocks: &[Block],
    excluded: &[usize],
    only: &[usize],
) -> Evaluated {
    let mut which: Vec<usize> = blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| b.kind == BlockKind::Directive)
        .map(|(i, _)| i)
        .chain(only.iter().copied().filter(|&i| i < blocks.len()))
        .collect();
    which.sort_unstable();
    which.dedup();
    let mut eval = Evaluator::new(tree.text());
    let mut nodes = BlockNodes::new(tree);
    for i in which {
        if excluded.contains(&i) {
            continue;
        }
        let Some(node) = nodes.node(&blocks[i]) else {
            continue;
        };
        eval.block = i;
        match node.kind() {
            "directive" => eval.directive(node),
            _ => eval.statement(node),
        }
    }
    eval.out.label_blanks();
    eval.out
}

/// The triples Horned-OWL reads for a part of the text: the directives and the statements of `blocks` (from the
/// block table) that are not `excluded`, of the statements only those in `only` if given, in text order, each
/// triple of `inserts` before the first block that does not start before its place; in Horned-OWL's form, as for
/// loading. Blank node labels are those of loading the whole text if the statements read hold all that decide them
/// ([`crate::triples::BlankLabels`]).
///
/// A statement that `index` evaluated, with the same directives, is not evaluated again: its triples come from the
/// index, unless it has blank nodes without label, whose labels depend on the statements read.
pub(crate) fn evaluate_for_reading(
    tree: &SyntaxTree,
    blocks: &[Block],
    excluded: &[usize],
    only: Option<&[usize]>,
    inserts: &[(usize, Triple)],
    index: Option<&RdfIndex>,
) -> (Interner, HornedTriples) {
    let mut eval = Evaluator::new(tree.text());
    eval.out.loaded = Some(HornedTriples::default());
    eval.out.indexed = false;
    eval.out.interner = Interner::for_loading();
    let mut inserts: Vec<&(usize, Triple)> = inserts.iter().collect();
    inserts.sort_by_key(|(at, _)| *at);
    let mut inserts = inserts.into_iter().peekable();
    let mut wanted: Vec<bool> = blocks
        .iter()
        .map(|b| {
            b.kind == BlockKind::Directive || (b.kind == BlockKind::Statement && only.is_none())
        })
        .collect();
    for &i in only.unwrap_or_default() {
        if let Some(w) = wanted.get_mut(i) {
            *w |= blocks[i].kind == BlockKind::Statement;
        }
    }
    for &i in excluded {
        if let Some(w) = wanted.get_mut(i) {
            *w = false;
        }
    }
    let directives: Vec<usize> = (0..blocks.len())
        .filter(|&i| wanted[i] && blocks[i].kind == BlockKind::Directive)
        .collect();
    let index = index.filter(|index| index.has_directives(blocks, &directives));
    let mut nodes = BlockNodes::new(tree);
    let mut insert_up_to = |eval: &mut Evaluator<'_>, at: usize| {
        while let Some((_, triple)) = inserts.next_if(|(place, _)| *place <= at) {
            let out = &mut eval.out;
            // Its labels count as the text's: a proposal equal to one gives way.
            for term in [&triple.subject, &triple.object] {
                if let Term::Blank(label) | Term::Anonymous(label) = term {
                    out.labelled.insert(Arc::clone(label));
                }
            }
            if let Some(loaded) = &mut out.loaded {
                loaded.push(&mut out.interner, triple.clone());
            }
        }
    };
    for (i, block) in blocks.iter().enumerate() {
        if !wanted[i] {
            continue;
        }
        if block.kind == BlockKind::Statement
            && let Some(index) = index
            && let Some(known) = index.block_triples(i)
        {
            insert_up_to(&mut eval, block.range.start);
            let out = &mut eval.out;
            let start = out.loaded.as_ref().map(HornedTriples::len);
            for located in known.triples {
                let mut triple = located.triple.clone();
                for term in [&mut triple.subject, &mut triple.object] {
                    if let Term::Blank(label) | Term::Anonymous(label) = term {
                        // A node without label goes in under its proposal, and is labelled with the others read.
                        match known.proposal(label) {
                            Some(proposal) => *term = Term::Blank(Arc::clone(proposal)),
                            None => {
                                out.labelled.insert(Arc::clone(label));
                            }
                        }
                    }
                }
                if let Some(loaded) = &mut out.loaded {
                    loaded.push(&mut out.interner, triple);
                }
            }
            for (_, proposal) in known.proposals {
                out.proposed.propose(i, proposal);
            }
            if !known.proposals.is_empty()
                && let (Some(start), Some(loaded)) = (start, &out.loaded)
            {
                out.loaded_blocks.push((i, start..loaded.len()));
            }
            continue;
        }
        let Some(node) = nodes.node(block) else {
            continue;
        };
        insert_up_to(&mut eval, block.range.start);
        eval.block = i;
        match node.kind() {
            "directive" => eval.directive(node),
            _ => eval.statement(node),
        }
    }
    insert_up_to(&mut eval, usize::MAX);
    let mut out = eval.out;
    out.label_blanks();
    (out.interner, out.loaded.unwrap_or_default())
}

/// Like [`evaluate_excluding`] for loading: the triples of each statement go to Horned-OWL's
/// form as soon as it is evaluated ([`Evaluated::loaded`]), so that our own triples never pile up.
pub(crate) fn evaluate_for_loading(tree: &SyntaxTree, excluded: &[usize]) -> Evaluated {
    evaluate_tree(
        tree,
        excluded,
        Purpose::Load,
        None::<&NodeVisit<'_, ()>>,
        crate::parallel::threads(),
    )
    .0
}

/// [`evaluate_for_loading`] of a text whose blocks with syntax errors are left out, segments at a time while the
/// text is parsed: each segment's tree is evaluated while it is there ([`evaluate_in_parts`]), and the parts join
/// the evaluation so far. The evaluation is also indexed, and the facts of each block's node are taken, so that the
/// span mapping need not go over the trees again ([`crate::spans::FromLoading`]).
pub(crate) struct LoadingEvaluation<'t> {
    text: &'t Text,
    /// The directives in force after the segments visited.
    directives: Directives,
    /// The index of the next block in the text.
    block: usize,
    /// The evaluation of the segments visited.
    out: Evaluated,
    /// The facts of the nodes of the blocks visited, by block, in text order.
    facts: Vec<(usize, NodeFacts)>,
    /// The threads the segments are evaluated on.
    threads: usize,
}

/// What the directives before a place in a Turtle text declare.
#[derive(Clone, Default)]
struct Directives {
    base: Option<Iri<String>>,
    prefixes: HashMap<String, String>,
}

/// What an evaluation is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
    /// An index of the text: the located triples, the blocks evaluated, the proposals.
    Index,
    /// Loading: the triples in Horned-OWL's form ([`Evaluated::loaded`]), so that our own triples never pile up.
    Load,
    /// Both: the located triples stay besides their Horned-OWL form.
    LoadAndIndex,
}

impl<'t> LoadingEvaluation<'t> {
    /// An evaluation of `text`, before its first segment.
    pub(crate) fn new(text: &'t Text) -> LoadingEvaluation<'t> {
        LoadingEvaluation::on_threads(text, crate::parallel::threads())
    }

    /// Like [`LoadingEvaluation::new`], on up to `threads` threads.
    fn on_threads(text: &'t Text, threads: usize) -> LoadingEvaluation<'t> {
        LoadingEvaluation {
            text,
            directives: Directives::default(),
            block: 0,
            out: Evaluator::from(text, &Directives::default(), Purpose::LoadAndIndex).out,
            facts: Vec::new(),
            threads,
        }
    }

    /// Evaluates the blocks of `segments`, the next segments of the text, from their trees `trees`. A block a syntax
    /// error of its segment touches is left out (its node facts are taken): segments start at line starts, so no
    /// error of another segment touches it.
    pub(crate) fn visit(&mut self, segments: &[Segment], trees: &[Tree]) {
        let _eval = tracing::debug_span!("turtle_load_eval").entered();
        let first = self.block;
        self.block += segments.iter().map(|s| s.blocks.len()).sum::<usize>();
        let text = self.text;
        let visit = |b: usize, block: &Block, node: Node<'_>, out: &Evaluated, mark: usize| {
            crate::facts::visited_facts(text, b, block, node, out, mark)
        };
        let (parts, after) = evaluate_in_parts(
            text,
            segments,
            first,
            &self.directives,
            Purpose::LoadAndIndex,
            self.threads,
            &|eval: &mut Evaluator<'_>,
              i: usize,
              first: usize,
              noted: &mut Vec<(usize, NodeFacts)>| {
                let segment = &segments[i];
                let evaluates = |_: usize, block: &Block| {
                    !segment
                        .errors
                        .iter()
                        .any(|e| error_touches(&e.range, &block.range))
                };
                eval.segment(segment, &trees[i], first, &evaluates, Some(&visit), noted);
            },
        );
        self.directives = after;
        for (part, facts) in parts {
            self.out.append(part);
            self.facts.extend(facts);
        }
    }

    /// The evaluation, once every segment was visited, and the facts of the node of each block.
    pub(crate) fn finish(self) -> (Evaluated, Vec<(usize, NodeFacts)>) {
        let mut out = self.out;
        out.label_blanks();
        (out, self.facts)
    }
}

/// What [`evaluate_in_parts`] does with segment `i` of a part, whose first block is block `first` of the text, with
/// the evaluator of the part; it may note results of its own.
type SegmentEvaluation<'v, R> = dyn Fn(&mut Evaluator<'_>, usize, usize, &mut Vec<R>) + Sync + 'v;

/// Evaluates `segments`, consecutive segments of `text` whose first block is block `first` of the text, with
/// `each`, on up to `threads` threads in parts of consecutive segments, each part with an evaluator of its own for
/// `purpose`. A part starts with the directives in force before it, `directives` for the first: a segment with a
/// directive ends the parts evaluated together, so that the parts after it start from its directives. Returns the
/// evaluations of the parts, in text order, with what `each` noted, and the directives after the last segment. The
/// blank nodes are not labelled yet ([`Evaluated::append`], then [`Evaluated::label_blanks`]).
fn evaluate_in_parts<R: Send>(
    text: &Text,
    segments: &[Segment],
    first: usize,
    directives: &Directives,
    purpose: Purpose,
    threads: usize,
    each: &SegmentEvaluation<'_, R>,
) -> (Vec<(Evaluated, Vec<R>)>, Directives) {
    let mut firsts = Vec::with_capacity(segments.len());
    let mut block = first;
    for segment in segments {
        firsts.push(block);
        block += segment.blocks.len();
    }
    let threads = threads.max(1);
    let mut directives = directives.clone();
    let mut out = Vec::new();
    let mut start = 0;
    while start < segments.len() {
        let end = segments[start..]
            .iter()
            .position(|s| s.blocks.iter().any(|b| b.kind == BlockKind::Directive))
            .map_or(segments.len(), |i| start + i + 1);
        let run: Vec<usize> = (start..end).collect();
        let chunks: Vec<&[usize]> = run.chunks(run.len().div_ceil(threads).max(1)).collect();
        let before = &directives;
        let mut parts = crate::parallel::map_each(&chunks, threads, |chunk| {
            let mut eval = Evaluator::from(text, before, purpose);
            let mut noted = Vec::new();
            for &i in *chunk {
                each(&mut eval, i, firsts[i], &mut noted);
            }
            let after = eval.directives();
            (eval.out, noted, after)
        });
        if let Some((_, _, after)) = parts.last_mut() {
            directives = std::mem::take(after);
        }
        out.extend(parts.into_iter().map(|(part, noted, _)| (part, noted)));
        start = end;
    }
    (out, directives)
}

/// The prefix declarations of a Turtle tree, without evaluating the statements.
pub(crate) fn prefixes(tree: &SyntaxTree) -> Vec<(String, String)> {
    prefixes_excluding(tree, &[])
}

/// The prefix declarations of a Turtle tree without the blocks `excluded`: the directives alone, in text order.
pub(crate) fn prefixes_excluding(tree: &SyntaxTree, excluded: &[usize]) -> Vec<(String, String)> {
    let blocks = tree.blocks();
    let mut eval = Evaluator::new(tree.text());
    let mut nodes = BlockNodes::new(tree);
    for (index, block) in blocks.iter().enumerate() {
        if block.kind != BlockKind::Directive || excluded.contains(&index) {
            continue;
        }
        if let Some(node) = nodes.node(block) {
            eval.evaluate(index, node);
        }
    }
    eval.out.prefixes
}

/// The prefix bindings and the base each statement of `wanted` (block indices, ascending) resolves its IRIs with,
/// sorted, the base only for a relative IRI: what it means beyond its text. `None` for a statement that does not
/// evaluate, also one with a syntax error. Reads the directives before the last of them and those statements alone.
pub(crate) fn statement_bindings(
    tree: &SyntaxTree,
    wanted: &[usize],
) -> Vec<crate::duplicates::Bindings> {
    let blocks = tree.blocks();
    let mut eval = Evaluator::new(tree.text());
    let mut nodes = BlockNodes::new(tree);
    let mut out = Vec::with_capacity(wanted.len());
    let mut next = wanted.iter().peekable();
    for (index, block) in blocks.iter().enumerate() {
        let Some(&&want) = next.peek() else {
            break;
        };
        let asked = want == index;
        if asked {
            next.next();
        }
        if block.kind != BlockKind::Directive && !asked {
            continue;
        }
        let Some(node) = nodes.node(block) else {
            if asked {
                out.push(None);
            }
            continue;
        };
        if asked && node.has_error() {
            out.push(None);
            continue;
        }
        let problems = eval.out.problems.len();
        eval.evaluate(index, node);
        if asked {
            out.push((eval.out.problems.len() == problems).then(|| eval.bindings_used()));
        }
    }
    debug_assert_eq!(
        out.len(),
        wanted.len(),
        "blocks wanted not ascending or past the end"
    );
    out
}

/// What [`evaluate_excluding_visiting`] calls after each block with a node: its index, the block, its node, the
/// evaluation of its part so far and where the triples of the block start in it; what it returns is kept with the
/// index of the block.
pub(crate) type NodeVisit<'v, R> =
    dyn Fn(usize, &Block, Node<'_>, &Evaluated, usize) -> R + Sync + 'v;

/// Like [`evaluate_excluding`], calling `visit` after each block with a node, also the excluded ones (which yield
/// no triples), while its tree is there; with what it returned per block, in text order.
pub(crate) fn evaluate_excluding_visiting<R: Send>(
    tree: &SyntaxTree,
    excluded: &[usize],
    visit: &NodeVisit<'_, R>,
) -> (Evaluated, Vec<(usize, R)>) {
    evaluate_tree(
        tree,
        excluded,
        Purpose::Index,
        Some(visit),
        crate::parallel::threads(),
    )
}

/// The evaluation of the blocks of `tree` but `excluded` for `purpose`, on up to `threads` threads
/// ([`evaluate_in_parts`]); with `visit` called after each block with a node, also the excluded ones.
fn evaluate_tree<R: Send>(
    tree: &SyntaxTree,
    excluded: &[usize],
    purpose: Purpose,
    visit: Option<&NodeVisit<'_, R>>,
    threads: usize,
) -> (Evaluated, Vec<(usize, R)>) {
    let skip: HashSet<usize> = excluded.iter().copied().collect();
    let evaluates = |b: usize, _: &Block| !skip.contains(&b);
    let text = tree.text();
    let segments = tree.segments();
    let (parts, _) = evaluate_in_parts(
        text,
        segments,
        0,
        &Directives::default(),
        purpose,
        threads,
        &|eval: &mut Evaluator<'_>, i: usize, first: usize, noted: &mut Vec<(usize, R)>| {
            let segment = &segments[i];
            // A segment without a block to evaluate or visit needs no tree; one without blocks neither.
            if visit.is_none() && (first..first + segment.blocks.len()).all(|b| skip.contains(&b)) {
                return;
            }
            if let Some(tree) = segment.tree_unkept(text) {
                eval.segment(segment, &tree, first, &evaluates, visit, noted);
            }
        },
    );
    let mut parts = parts.into_iter();
    let (mut out, mut noted) = parts.next().unwrap_or_else(|| {
        (
            Evaluator::from(text, &Directives::default(), purpose).out,
            Vec::new(),
        )
    });
    for (part, more) in parts {
        out.append(part);
        noted.extend(more);
    }
    out.label_blanks();
    (out, noted)
}

struct Evaluator<'t> {
    text: &'t Text,
    base: Option<Iri<String>>,
    prefixes: HashMap<String, String>,
    /// The blank nodes without label in the statement so far.
    pending: Pending,
    /// The IRI subject of the statement and the predicate being evaluated, for readable labels.
    context_subject: Option<Arc<str>>,
    context_predicate: Option<Arc<str>>,
    /// The namespaces (`ex:`) of the prefixed names of the statement so far, as byte ranges.
    used_prefixes: RefCell<Vec<Range<usize>>>,
    /// Whether the statement so far resolved a relative IRI against the base.
    used_base: Cell<bool>,
    out: Evaluated,
    block: usize,
    item: usize,
    /// Whether the current block has a part that does not evaluate.
    problem: Cell<bool>,
}

impl<'t> Evaluator<'t> {
    /// An evaluator for `purpose` from the place of `text` where `directives` are in force.
    fn from(text: &'t Text, directives: &Directives, purpose: Purpose) -> Evaluator<'t> {
        let mut eval = Evaluator::new(text);
        if purpose != Purpose::Index {
            eval.out.loaded = Some(HornedTriples::default());
            eval.out.indexed = purpose == Purpose::LoadAndIndex;
            eval.out.interner = Interner::for_loading();
        }
        eval.base = directives.base.clone();
        eval.prefixes = directives.prefixes.clone();
        eval
    }

    /// The directives in force after the blocks evaluated.
    fn directives(&self) -> Directives {
        Directives {
            base: self.base.clone(),
            prefixes: self.prefixes.clone(),
        }
    }

    /// Evaluates the blocks of `segment` from its tree `tree`, the first of them block `first` of the text: those for
    /// which `evaluates` holds; `visit`, if given, is called after each block with a node, its result noted.
    fn segment<R>(
        &mut self,
        segment: &Segment,
        tree: &Tree,
        first: usize,
        evaluates: &dyn Fn(usize, &Block) -> bool,
        visit: Option<&NodeVisit<'_, R>>,
        noted: &mut Vec<(usize, R)>,
    ) {
        let root = tree.root_node();
        for (b, block) in (first..).zip(&segment.blocks) {
            let evaluated = evaluates(b, block);
            if !evaluated && visit.is_none() {
                continue;
            }
            let Some(node) = SegmentSyntax::Turtle.block_node(root, block) else {
                continue;
            };
            let mark = self.out.triples.len();
            if evaluated {
                self.evaluate(b, node);
            }
            if let Some(visit) = visit {
                noted.push((b, visit(b, block, node, &self.out, mark)));
            }
        }
    }

    /// Evaluates the block `index` of the text, a directive or a statement, from its node.
    fn evaluate(&mut self, index: usize, node: Node<'_>) {
        self.block = index;
        match node.kind() {
            "directive" => self.directive(node),
            _ => self.statement(node),
        }
    }

    fn new(text: &'t Text) -> Evaluator<'t> {
        Evaluator {
            text,
            base: None,
            prefixes: HashMap::new(),
            pending: Pending::default(),
            context_subject: None,
            context_predicate: None,
            used_prefixes: RefCell::new(Vec::new()),
            used_base: Cell::new(false),
            out: Evaluated {
                indexed: true,
                ..Evaluated::default()
            },
            block: 0,
            item: 0,
            problem: Cell::new(false),
        }
    }

    /// Records the current block as evaluated, if the evaluation is indexed.
    fn record_evaluated(&mut self) {
        if self.out.indexed {
            self.out.evaluated.push(self.block);
        }
    }

    fn text(&self, node: Node<'_>) -> Cow<'t, str> {
        self.text.slice(node.byte_range())
    }

    fn directive(&mut self, node: Node<'_>) {
        self.record_evaluated();
        if node.has_error() {
            self.out.problems.push(self.block);
            return;
        }
        let Some(inner) = children(node).into_iter().next() else {
            return;
        };
        let parts = children(inner);
        self.problem.set(false);
        match inner.kind() {
            "base" | "sparql_base" => {
                match parts
                    .first()
                    .and_then(|n| self.iri_reference(*n))
                    .filter(|_| !self.problem.get())
                    .and_then(|iri| Iri::parse(iri).ok())
                {
                    Some(base) => self.base = Some(base),
                    None => self.out.problems.push(self.block),
                }
            }
            "prefix_id" | "sparql_prefix" => {
                let (Some(namespace), Some(iri)) = (parts.first(), parts.get(1)) else {
                    return;
                };
                let name = self.text(*namespace).trim_end_matches(':').to_owned();
                match self.iri_reference(*iri) {
                    Some(iri) if !self.problem.get() => {
                        self.prefixes.insert(name.clone(), iri.clone());
                        self.out.prefixes.push((name, iri));
                        self.out.prefix_blocks.push(self.block);
                    }
                    _ => self.out.problems.push(self.block),
                }
            }
            _ => {}
        }
    }

    fn statement(&mut self, node: Node<'_>) {
        self.record_evaluated();
        if node.has_error() {
            return;
        }
        self.item = 0;
        self.problem.set(false);
        self.pending.clear();
        self.context_subject = None;
        self.context_predicate = None;
        self.used_prefixes.borrow_mut().clear();
        self.used_base.set(false);
        let mark = self.out.triples.len();
        let mut proposed = false;
        if !self.statement_triples(node) || self.problem.get() {
            self.out.triples.truncate(mark);
            self.out.subjects.remove(&self.block);
            self.out.problems.push(self.block);
        } else if !self.pending.is_empty() {
            self.propose_labels(node, mark);
            proposed = true;
        }
        self.out.load_from(self.block, mark, proposed);
    }

    /// Evaluates a statement; `false` if its subject does not evaluate.
    fn statement_triples(&mut self, node: Node<'_>) -> bool {
        let parts = children(node);
        let Some(first) = parts.first() else {
            return false;
        };
        let subject = match first.kind() {
            "subject" => match children(*first).first().and_then(|n| self.node_term(*n)) {
                Some(subject) => subject,
                None => return false,
            },
            // A blank node property list as subject: its properties are items of the block.
            "blank_node_property_list" => match self.blank_property_list(*first, true) {
                Some(subject) => subject,
                None => return false,
            },
            _ => return false,
        };
        self.out.subjects.insert(self.block, subject.clone());
        if let Term::Iri(iri) = &subject {
            self.context_subject = Some(Arc::clone(iri));
        }
        if let Some(list) = parts.iter().find(|n| n.kind() == "property_list") {
            self.property_list(&subject, *list, true);
        }
        true
    }

    fn property_list(&mut self, subject: &Term, node: Node<'_>, top: bool) {
        for property in children(node) {
            if property.kind() != "property" {
                continue;
            }
            let parts = children(property);
            let (Some(predicate), Some(objects)) = (parts.first(), parts.get(1)) else {
                continue;
            };
            match self.predicate(*predicate) {
                Some(iri) => {
                    let iri = self.out.interner.intern(&iri);
                    for object in children(*objects) {
                        self.context_predicate = Some(Arc::clone(&iri));
                        match self.node_term(object) {
                            Some(term) => self.push(
                                subject.clone(),
                                Arc::clone(&iri),
                                term,
                                predicate.byte_range(),
                                object.byte_range(),
                            ),
                            None => self.problem.set(true),
                        }
                    }
                }
                None => self.problem.set(true),
            }
            if top {
                self.item += 1;
            }
        }
    }

    fn push(
        &mut self,
        subject: Term,
        predicate: Arc<str>,
        object: Term,
        predicate_range: Range<usize>,
        object_range: Range<usize>,
    ) {
        self.out.triples.push(LocatedTriple {
            triple: Triple {
                subject,
                predicate,
                object,
            },
            block: self.block,
            item: self.item,
            predicate: predicate_range,
            object: object_range,
        });
    }

    fn predicate(&mut self, node: Node<'_>) -> Option<String> {
        match children(node).first() {
            Some(iri) => self.iri(*iri),
            None if self.text(node) == "a" => Some(format!("{RDF}type")),
            None => None,
        }
    }

    /// The term of a subject or object node; blank node property lists and collections add their triples.
    fn node_term(&mut self, node: Node<'_>) -> Option<Term> {
        match node.kind() {
            "iri_reference" | "prefixed_name" => {
                let iri = self.iri(node)?;
                Some(Term::Iri(self.out.interner.intern(&iri)))
            }
            // A label of the text names its node in the whole document, as it is.
            "blank_node_label" => {
                let label = self
                    .out
                    .interner
                    .intern(self.text(node).trim_start_matches("_:"));
                self.out.labelled.insert(Arc::clone(&label));
                Some(Term::Blank(label))
            }
            "anon" => Some(self.fresh_blank()),
            "blank_node_property_list" => self.blank_property_list(node, false),
            "collection" => self.collection(node),
            "rdf_literal" => self.rdf_literal(node).map(Term::literal),
            "integer" => Some(self.typed(node, "integer")),
            "decimal" => Some(self.typed(node, "decimal")),
            "double" => Some(self.typed(node, "double")),
            "boolean_literal" => Some(self.typed(node, "boolean")),
            _ => None,
        }
    }

    fn typed(&self, node: Node<'_>, datatype: &str) -> Term {
        Term::literal(Literal::typed(self.text(node), format!("{XSD}{datatype}")))
    }

    /// A blank node without label in the text; it gets the label its statement proposes ([`Self::propose_labels`]).
    fn fresh_blank(&mut self) -> Term {
        self.pending
            .fresh(self.context_subject.clone(), self.context_predicate.clone())
    }

    /// Proposes labels for the blank nodes without label of the statement `node`, whose triples start at `mark`,
    /// from the statement alone ([`BlankSeed::label`]): its text and the bindings it uses, so that equal texts that
    /// mean different things propose different labels, and a prefix it does not use leaves them.
    fn propose_labels(&mut self, node: Node<'_>, mark: usize) {
        let seed = BlankSeed::of(&self.text(node), &self.bindings_used());
        self.pending.propose(&seed, &mut self.out, self.block, mark);
    }

    /// The prefix bindings and the base the statement so far resolved its IRIs with, sorted; the base only for a
    /// relative IRI.
    fn bindings_used(&self) -> Vec<(String, String)> {
        let mut used: Vec<(String, String)> = Vec::new();
        for range in self.used_prefixes.borrow().iter() {
            let prefix = self.text.slice(range.clone());
            let prefix = prefix.trim_end_matches(':');
            if let Some(iri) = self.prefixes.get(prefix) {
                used.push((prefix.to_owned(), iri.clone()));
            }
        }
        if self.used_base.get()
            && let Some(base) = &self.base
        {
            used.push(("@base".to_owned(), base.as_str().to_owned()));
        }
        used.sort_unstable();
        used.dedup();
        used
    }

    fn blank_property_list(&mut self, node: Node<'_>, top: bool) -> Option<Term> {
        let blank = self.fresh_blank();
        let list = children(node)
            .into_iter()
            .find(|n| n.kind() == "property_list")?;
        self.property_list(&blank, list, top);
        Some(blank)
    }

    fn collection(&mut self, node: Node<'_>) -> Option<Term> {
        let items: Vec<Node<'_>> = children(node)
            .into_iter()
            .find(|n| n.kind() == "object_collection")
            .map(children)
            .unwrap_or_default();
        let nil = Term::Iri(self.out.interner.intern(&format!("{RDF}nil")));
        let first = self.out.interner.intern(&format!("{RDF}first"));
        let rest_iri = self.out.interner.intern(&format!("{RDF}rest"));
        let predicate = self.context_predicate.clone();
        let mut terms = Vec::with_capacity(items.len());
        for item in &items {
            terms.push((self.node_term(*item)?, item.byte_range()));
        }
        self.context_predicate = predicate;
        let cells: Vec<Term> = terms.iter().map(|_| self.fresh_blank()).collect();
        for (i, (term, range)) in terms.into_iter().enumerate() {
            let rest = cells.get(i + 1).cloned().unwrap_or_else(|| nil.clone());
            self.push(
                cells[i].clone(),
                Arc::clone(&first),
                term,
                range.clone(),
                range.clone(),
            );
            self.push(
                cells[i].clone(),
                Arc::clone(&rest_iri),
                rest,
                range.clone(),
                range,
            );
        }
        Some(cells.into_iter().next().unwrap_or(nil))
    }

    fn rdf_literal(&mut self, node: Node<'_>) -> Option<Literal> {
        let value = self.unescaped(unescape_string(
            &self.text(node.child_by_field_name("value")?),
        ))?;
        let parts = children(node);
        if let Some(tag) = parts.iter().find(|n| n.kind() == "lang_tag") {
            let text = self.text(*tag);
            let language = text.trim_start_matches('@');
            if !model::annotation::is_language_tag(language) {
                self.problem.set(true);
                return None;
            }
            return Some(Literal::with_language(value, language));
        }
        match parts
            .iter()
            .find(|n| matches!(n.kind(), "iri_reference" | "prefixed_name"))
        {
            Some(datatype) => Some(Literal::typed(value, self.iri(*datatype)?)),
            None => Some(Literal::simple(value)),
        }
    }

    fn iri(&self, node: Node<'_>) -> Option<String> {
        match node.kind() {
            "iri_reference" => self.iri_reference(node),
            "prefixed_name" => {
                let parts = children(node);
                let namespace = parts.iter().find(|n| n.kind() == "namespace")?;
                self.used_prefixes.borrow_mut().push(namespace.byte_range());
                let namespace = self.text(*namespace);
                let prefix = namespace.trim_end_matches(':');
                let local = parts
                    .iter()
                    .find(|n| n.kind() == "pn_local")
                    .map_or(String::new(), |n| unescape_local(&self.text(*n)));
                match self.prefixes.get(prefix) {
                    Some(namespace) => Some(format!("{namespace}{local}")),
                    None => {
                        self.problem.set(true);
                        None
                    }
                }
            }
            _ => None,
        }
    }

    /// The unescaped text; an invalid escape is a problem of the block.
    fn unescaped(&self, text: Result<String, InvalidEscape>) -> Option<String> {
        text.inspect_err(|_| self.problem.set(true)).ok()
    }

    /// The absolute IRI of `<…>`, resolved against the base. A relative IRI without base, or one that does not
    /// resolve, is a problem of the block; the unresolved text is returned all the same.
    fn iri_reference(&self, node: Node<'_>) -> Option<String> {
        let raw = self.text(node);
        let inner = self.unescaped(unescape_uchar(raw.strip_prefix('<')?.strip_suffix('>')?))?;
        Some(match &self.base {
            Some(base) => match base.resolve(&inner) {
                Ok(iri) if !has_scheme(&inner) => {
                    self.used_base.set(true);
                    iri.into_inner()
                }
                Ok(iri) => iri.into_inner(),
                Err(_) => {
                    self.problem.set(true);
                    inner
                }
            },
            None => {
                if Iri::parse(inner.as_str()).is_err() {
                    self.problem.set(true);
                }
                inner
            }
        })
    }
}

/// Whether `iri` starts with a scheme (`http:`): an absolute IRI, which the base does not change.
fn has_scheme(iri: &str) -> bool {
    let Some(colon) = iri.find(':') else {
        return false;
    };
    let scheme = &iri[..colon];
    scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// A `\u` or `\U` escape that names no Unicode scalar value: a surrogate or a value above U+10FFFF.
struct InvalidEscape;

/// The value of a Turtle string token (any of the four quote styles), with `ECHAR` and `UCHAR` resolved.
fn unescape_string(token: &str) -> Result<String, InvalidEscape> {
    let inner = ["\"\"\"", "'''", "\"", "'"]
        .iter()
        .find_map(|quote| token.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(token);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('b') => out.push('\u{8}'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\u{c}'),
            Some(u @ ('u' | 'U')) => out.push(uchar(&mut chars, u)?),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    Ok(out)
}

/// `\uXXXX` and `\UXXXXXXXX` resolved; everything else unchanged (IRIs allow no other escapes).
fn unescape_uchar(text: &str) -> Result<String, InvalidEscape> {
    if !text.contains('\\') {
        return Ok(text.to_owned());
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(u @ ('u' | 'U')) => out.push(uchar(&mut chars, u)?),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    Ok(out)
}

/// The character of the escape whose `u` or `U` was just read from `chars`.
fn uchar(chars: &mut std::str::Chars<'_>, u: char) -> Result<char, InvalidEscape> {
    let len = if u == 'u' { 4 } else { 8 };
    let hex: String = chars.by_ref().take(len).collect();
    u32::from_str_radix(&hex, 16)
        .ok()
        .and_then(char::from_u32)
        .ok_or(InvalidEscape)
}

/// A local name with `PN_LOCAL_ESC` (`\-`, `\.`, …) resolved; percent encodings stay (as the Turtle grammar says).
pub(crate) fn unescape_local(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SyntaxLanguage, parse};

    /// The triples of `out` in Horned-OWL's form, in order, and its problems, sorted.
    fn loaded(out: &Evaluated) -> (Vec<String>, Vec<usize>) {
        let triples = out
            .loaded
            .as_ref()
            .map(HornedTriples::texts)
            .unwrap_or_default();
        let mut problems = out.problems.clone();
        problems.sort_unstable();
        (triples, problems)
    }

    /// What a block visited with its node shows of the evaluation: its index, its subject, its triples and the facts
    /// of its node.
    type Seen = (usize, Option<String>, Vec<String>, String);

    /// The evaluation of `tree` but `excluded` for `purpose`, one block after the other on this thread; with what
    /// each block with a node shows.
    fn serially(tree: &SyntaxTree, excluded: &[usize], purpose: Purpose) -> (Evaluated, Vec<Seen>) {
        let mut eval = Evaluator::from(tree.text(), &Directives::default(), purpose);
        let mut nodes = BlockNodes::new(tree);
        let mut seen = Vec::new();
        for (i, block) in tree.blocks().iter().enumerate() {
            let Some(node) = nodes.node(block) else {
                continue;
            };
            let mark = eval.out.triples.len();
            if !excluded.contains(&i) {
                eval.evaluate(i, node);
            }
            seen.push(shown(tree.text(), i, block, node, &eval.out, mark));
        }
        eval.out.label_blanks();
        (eval.out, seen)
    }

    fn shown(
        text: &Text,
        b: usize,
        block: &Block,
        node: Node<'_>,
        out: &Evaluated,
        mark: usize,
    ) -> Seen {
        (
            b,
            out.subjects.get(&b).map(|s| format!("{s:?}")),
            out.triples[mark..]
                .iter()
                .map(|t| format!("{t:?}"))
                .collect(),
            format!(
                "{:?}",
                crate::facts::visited_facts(text, b, block, node, out, mark)
            ),
        )
    }

    /// What an index takes from an evaluation, comparable.
    fn indexed(out: &Evaluated) -> Vec<String> {
        let mut subjects: Vec<String> = out.subjects.iter().map(|s| format!("{s:?}")).collect();
        subjects.sort();
        let mut renamed: Vec<String> = out.renamed.iter().map(|r| format!("{r:?}")).collect();
        renamed.sort();
        let mut problems = out.problems.clone();
        problems.sort_unstable();
        vec![
            format!("{:?}", out.triples),
            format!("{subjects:?}"),
            format!("{:?} {:?}", out.prefixes, out.prefix_blocks),
            format!("{problems:?}"),
            format!("{:?}", out.proposals),
            format!("{renamed:?}"),
            format!("{:?}", out.evaluated),
        ]
    }

    /// What loading gives (its triples in Horned-OWL's form, its index, the node facts of its blocks), what the index
    /// of the mapping gives and what its visit of each block shows.
    type Outcome = (
        (Vec<String>, Vec<usize>),
        Vec<String>,
        Vec<String>,
        Vec<String>,
        Vec<Seen>,
    );

    /// Threads for the parallel evaluation in the tests, also on a machine with fewer cores: parts must join.
    const THREADS: usize = 3;

    /// `text` evaluated for loading while it is parsed and for the index on several threads, and both evaluated
    /// from its tree one block after the other.
    fn parallel_and_serial(text: &str) -> (Outcome, Outcome) {
        let rope = Text::new(text);
        let mut loading = LoadingEvaluation::on_threads(&rope, THREADS);
        crate::segments::parse_visiting(
            crate::segments::SegmentSyntax::Turtle,
            &rope,
            &mut |segments, trees| loading.visit(segments, trees),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let (load, facts) = loading.finish();
        let tree = parse(SyntaxLanguage::Turtle, text).unwrap_or_else(|e| panic!("{e}"));
        let excluded = crate::blocks::blocks_with_errors(&tree, &tree.blocks());
        let text = tree.text();
        let visit = |b: usize, block: &Block, node: Node<'_>, out: &Evaluated, mark: usize| {
            shown(text, b, block, node, out, mark)
        };
        let (index, seen) = evaluate_tree(&tree, &excluded, Purpose::Index, Some(&visit), THREADS);
        let parallel = (
            loaded(&load),
            indexed(&load),
            facts.iter().map(|f| format!("{f:?}")).collect(),
            indexed(&index),
            seen.into_iter().map(|(_, seen)| seen).collect(),
        );
        let (index, seen) = serially(&tree, &excluded, Purpose::Index);
        let serial = (
            loaded(&serially(&tree, &excluded, Purpose::Load).0),
            indexed(&index),
            seen.iter()
                .map(|(b, _, _, f)| format!("({b}, {f})"))
                .collect(),
            indexed(&index),
            seen,
        );
        (parallel, serial)
    }

    /// Lines of Turtle, some of them directives, some broken.
    const LINES: &[&str] = &[
        "@prefix : <http://e/a#> .",
        "@prefix : <http://e/b#> .",
        "PREFIX p: <http://e/p/>",
        "@base <http://b/x/> .",
        "BASE <http://b/y/>",
        ":s :p :o .",
        "<rel> :p \"v\"@en .",
        ":s :p _:x .",
        "_:x :q [ :r :t ] .",
        ":s :p ( :a :b ) .",
        "p:a p:b \"😀 ä\" .",
        ":s :p :o ;\n  :q [] .",
        "[] :p [ :q [ :r :o ] ] .",
        ":s :p .",
        ":s :p [ .",
        "undefined:a :p :o .",
        ":t :p ( [ :q :r ] _:y ) .",
    ];

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(128))]

        #[test]
        fn parallel_turtle_evaluation_equals_serial(
            lines in proptest::collection::vec(proptest::sample::select(LINES), 1..40),
            crlf: bool,
            bom: bool,
            min in 0usize..200,
            every in 1u64..3,
            keep: bool,
        ) {
            crate::segments::set_segmenting(min, every);
            let before = crate::segments::set_tree_budget(if keep { usize::MAX } else { 0 });
            let end = if crlf { "\r\n" } else { "\n" };
            let mut text = String::from(if bom { "\u{feff}" } else { "" });
            for line in lines {
                text.push_str(&line.replace('\n', end));
                text.push_str(end);
            }
            let (parallel, serial) = parallel_and_serial(&text);
            crate::segments::set_tree_budget(before);
            crate::segments::set_segmenting(crate::segments::MIN, crate::segments::EVERY);
            proptest::prop_assert_eq!(parallel, serial);
        }
    }

    #[test]
    fn a_directive_after_the_first_segment_applies_to_the_segments_after_it() {
        crate::segments::set_segmenting(0, 1);
        let mut text = String::from("@prefix : <http://e/a#> .\n");
        for i in 0..20 {
            text.push_str(&format!(":s{i} :p :o .\n"));
        }
        text.push_str("@prefix : <http://e/b#> .\n");
        for i in 0..20 {
            text.push_str(&format!(":t{i} :p :o .\n"));
        }
        let (parallel, serial) = parallel_and_serial(&text);
        crate::segments::set_segmenting(crate::segments::MIN, crate::segments::EVERY);
        let (triples, problems) = &parallel.0;
        assert!(problems.is_empty());
        assert_eq!(triples.len(), 40);
        assert!(
            triples[..20].iter().all(|t| t.contains("http://e/a#s")),
            "{triples:?}"
        );
        assert!(
            triples[20..].iter().all(|t| t.contains("http://e/b#t")),
            "{triples:?}"
        );
        assert_eq!(parallel, serial);
    }

    fn triples(text: &str) -> Vec<Triple> {
        let tree = parse(SyntaxLanguage::Turtle, text).unwrap();
        evaluate(&tree)
            .triples
            .into_iter()
            .map(|t| t.triple)
            .collect()
    }

    const STATEMENT: &str = "@prefix : <http://e/> .\n:i :p [ a :A ] .\n";

    /// The labels of the blank nodes without label of the evaluation, in text order.
    fn generated_of(evaluated: &Evaluated) -> Vec<(usize, String)> {
        let mut out: Vec<(usize, String)> = Vec::new();
        for t in &evaluated.triples {
            for term in [&t.triple.subject, &t.triple.object] {
                if let Term::Blank(label) = term
                    && !evaluated.labelled.contains(label)
                    && !out.iter().any(|(_, l)| **l == **label)
                {
                    out.push((t.block, label.to_string()));
                }
            }
        }
        out.sort();
        out
    }

    fn generated(text: &str) -> Vec<String> {
        let tree = parse(SyntaxLanguage::Turtle, text).unwrap();
        generated_of(&evaluate(&tree))
            .into_iter()
            .map(|(_, l)| l)
            .collect()
    }

    /// Equal statements state what each states alone, as in RDF: the later one's blank nodes are numbered.
    #[test]
    fn statement_bindings_follow_each_statement_asked_for() {
        let text = "@prefix x: <http://a/> .\nx:a x:p 1 .\n@base <http://b/> .\n<c> x:p y:q .\n@prefix x: <http://c/> .\nx:a x:p ( .\n<http://d> <http://p> \"x:q\" .\n";
        let tree =
            crate::tree::parse(SyntaxLanguage::Turtle, text).unwrap_or_else(|e| panic!("{e}"));
        let pairs = |list: &[(&str, &str)]| {
            Some(
                list.iter()
                    .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            statement_bindings(&tree, &[1, 3, 5, 6]),
            vec![
                pairs(&[("x", "http://a/")]),
                // `y:` is bound nowhere: the statement does not evaluate.
                None,
                // A syntax error.
                None,
                // Absolute IRIs and a prefix spelled in a literal use no binding.
                pairs(&[]),
            ]
        );
        assert_eq!(
            statement_bindings(&tree, &[]),
            Vec::<crate::duplicates::Bindings>::new()
        );
    }

    #[test]
    fn equal_statements_name_their_blank_nodes_apart() {
        let alone = generated(STATEMENT);
        assert_eq!(alone.len(), 1);
        let p = &alone[0];
        let twice = generated(&format!("{STATEMENT}:i :p [ a :A ] .\n:i :p [ a :A ] .\n"));
        assert_eq!(twice, [p.clone(), format!("{p}-2"), format!("{p}-3")]);
    }

    /// A label of the text equal to a proposal keeps it; the node without label gets the numbered form.
    #[test]
    fn text_label_wins_over_an_equal_proposal() {
        let p = generated(STATEMENT).remove(0);
        assert_eq!(
            generated(&format!("{STATEMENT}_:{p} a :A .\n")),
            [format!("{p}-2")]
        );
    }

    /// Numbering skips the numbered forms the text uses as labels.
    #[test]
    fn numbering_skips_labels_the_text_uses() {
        let p = generated(STATEMENT).remove(0);
        let text = format!("{STATEMENT}_:{p}-2 a :A .\n:i :p [ a :A ] .\n");
        assert_eq!(generated(&text), [p.clone(), format!("{p}-3")]);
    }

    /// Evaluating some statements labels them as the whole text does if they hold all that share a proposal key;
    /// an index gives the triples of statements with blank nodes without label too, to be labelled again.
    #[test]
    fn partial_evaluation_labels_like_the_whole_text() {
        let text = format!("{STATEMENT}:j a :A .\n:i :p [ a :A ] .\n");
        let tree = parse(SyntaxLanguage::Turtle, text.clone()).unwrap();
        let blocks = tree.blocks();
        let whole = generated_of(&evaluate(&tree));
        let part = generated_of(&evaluate_blocks(&tree, &blocks, &[], &[1, 3]));
        assert_eq!(part, whole);
        let index = RdfIndex::new(&tree);
        assert!(index.block_triples(1).is_some());
        assert!(index.block_triples(2).is_some());
    }

    fn lit(text: &str) -> Term {
        triples(&format!("<http://e/s> <http://e/p> {text} ."))
            .pop()
            .unwrap()
            .object
    }

    #[test]
    fn literals_are_normalized() {
        assert_eq!(
            lit("\"a\\tb\\u00e4\""),
            Term::literal(Literal::simple("a\tbä"))
        );
        assert_eq!(lit("'''x'y'''"), Term::literal(Literal::simple("x'y")));
        assert_eq!(
            lit("\"\"\"l1\nl2\"\"\""),
            Term::literal(Literal::simple("l1\nl2"))
        );
        assert_eq!(
            lit("\"x\"@de-CH"),
            Term::literal(Literal::with_language("x", "de-CH"))
        );
        assert_eq!(
            lit("\"5\"^^<http://www.w3.org/2001/XMLSchema#int>"),
            Term::literal(Literal::typed("5", format!("{XSD}int")))
        );
        assert_eq!(
            lit("-5"),
            Term::literal(Literal::typed("-5", format!("{XSD}integer")))
        );
        assert_eq!(
            lit("1.5"),
            Term::literal(Literal::typed("1.5", format!("{XSD}decimal")))
        );
        assert_eq!(
            lit("1e3"),
            Term::literal(Literal::typed("1e3", format!("{XSD}double")))
        );
        assert_eq!(
            lit("true"),
            Term::literal(Literal::typed("true", format!("{XSD}boolean")))
        );
    }

    #[test]
    fn prefixes_and_base_apply_in_text_order() {
        let ts = triples(
            "@base <http://e/dir/> .\n@prefix p: <a#> .\n<s> a p:x .\nPREFIX p: <http://o/>\np:y p:z p:w\\-v .\n",
        );
        assert_eq!(
            ts[0],
            Triple {
                subject: Term::iri("http://e/dir/s".to_owned()),
                predicate: format!("{RDF}type").into(),
                object: Term::iri("http://e/dir/a#x".to_owned()),
            }
        );
        assert_eq!(ts[1].object, Term::iri("http://o/w-v".to_owned()));
    }

    #[test]
    fn collections_and_blank_nodes() {
        let ts = triples("<http://e/s> <http://e/p> ( <http://e/a> [ <http://e/q> 1 ] ) , () .");
        let preds: Vec<&str> = ts.iter().map(|t| t.predicate.as_ref()).collect();
        assert_eq!(
            preds,
            vec![
                "http://e/q",
                &format!("{RDF}first")[..],
                &format!("{RDF}rest")[..],
                &format!("{RDF}first")[..],
                &format!("{RDF}rest")[..],
                "http://e/p",
                "http://e/p",
            ]
        );
        assert_eq!(ts[6].object, Term::iri(format!("{RDF}nil")));
        let same = triples("_:x <http://e/p> _:y . _:x <http://e/q> _:x .");
        assert_eq!(same[0].subject, same[1].subject);
        assert_eq!(same[1].subject, same[1].object);
    }

    #[test]
    fn items_count_top_level_properties() {
        let text = "<http://e/s> <http://e/p> [ <http://e/q> <http://e/o> ] ; <http://e/r> 1, 2 .";
        let tree = parse(SyntaxLanguage::Turtle, text).unwrap();
        let items: Vec<(usize, &str)> = evaluate(&tree)
            .triples
            .iter()
            .map(|t| (t.item, &text[t.object.clone()]))
            .collect();
        assert_eq!(
            items,
            vec![
                (0, "<http://e/o>"),
                (0, "[ <http://e/q> <http://e/o> ]"),
                (1, "1"),
                (1, "2")
            ]
        );
    }

    /// The triples of oxttl as [`Triple`]s, blank nodes labelled by oxttl.
    fn reference(bytes: &[u8]) -> Vec<Triple> {
        let term = |t: oxrdf::Term| match t {
            oxrdf::Term::NamedNode(n) => Term::iri(n.into_string()),
            oxrdf::Term::BlankNode(b) => Term::blank(b.into_string()),
            oxrdf::Term::Literal(l) => {
                let (value, datatype, language) = l.destruct();
                Term::literal(match (language, datatype) {
                    (Some(language), _) => Literal::with_language(value, &language),
                    (None, Some(datatype)) => Literal::typed(value, datatype.into_string()),
                    (None, None) => Literal::simple(value),
                })
            }
        };
        oxttl::TurtleParser::new()
            .for_slice(bytes)
            .map(|t| {
                let t = t.unwrap();
                Triple {
                    subject: term(t.subject.into()),
                    predicate: t.predicate.into_string().into(),
                    object: term(t.object),
                }
            })
            .collect()
    }

    #[test]
    fn turtle_triples_match_reference_parser() {
        let entries: Vec<testkit::Entry> = testkit::manifest()
            .into_iter()
            .filter(|e| {
                e.format == "turtle"
                    && e.expect == testkit::Expect::Ok
                    && e.group == testkit::Group::Small
            })
            .collect();
        testkit::require_present(&entries);
        assert!(entries.len() > 10);
        for entry in entries {
            let bytes = entry.read();
            let body = bytes
                .strip_prefix(&[0xEF_u8, 0xBB, 0xBF][..])
                .unwrap_or(&bytes);
            let tree = parse(
                SyntaxLanguage::Turtle,
                String::from_utf8(bytes.clone()).unwrap(),
            )
            .unwrap();
            let ours: Vec<Triple> = evaluate(&tree)
                .triples
                .into_iter()
                .map(|t| t.triple)
                .collect();
            let theirs = reference(body);
            let mut a = model::rdf::triple_keys(&ours);
            let mut b = model::rdf::triple_keys(&theirs);
            a.sort_unstable();
            b.sort_unstable();
            assert_eq!(ours.len(), theirs.len(), "{entry}: number of triples");
            assert!(a == b, "{entry}: triples differ from oxttl");
        }
    }

    /// Statements of a small Turtle vocabulary: prefixes, the base, relative IRIs, blank nodes, collections,
    /// literals (one beyond U+FFFF), statements with errors and ones that do not evaluate.
    fn turtle_statement() -> impl proptest::strategy::Strategy<Value = &'static str> {
        proptest::sample::select(vec![
            "@prefix ex: <http://e/x#> .",
            "@prefix ex: <http://e/y#> .",
            "@base <http://e/b/> .",
            "@base <http://e/c/> .",
            "PREFIX q: <http://e/q#>",
            "ex:A a ex:C .",
            "ex:A ex:p [ ex:q ex:B ] .",
            "[ ex:p ex:A ] ex:q ( ex:B [ ex:r 1 ] ) .",
            "_:x ex:p _:y .",
            "<rel> ex:p \"v\u{1F600}\"@en .",
            "q:A ex:p \"\"\"long\nstring\"\"\"^^q:T .",
            "ex:A ex:p undefined:B .",
            "ex:A ex:p .",
            "ex:A ex:p [ ex:q ex:B ; ex:r ( 1 2 ) ] , ex:C .",
        ])
    }

    fn debug_triples(read: (Interner, HornedTriples)) -> String {
        format!("{:?}", read.1)
    }

    // A label of the text equal to a proposal makes the node give way; a copy of the statement gets a numbered
    // label. Reading the statements from an index labels them as evaluating them again, however much is read.
    #[test]
    fn index_reading_labels_like_evaluating_when_the_text_writes_a_proposal() {
        let first =
            parse(SyntaxLanguage::Turtle, STATEMENT.to_owned()).unwrap_or_else(|e| panic!("{e}"));
        let proposal = generated_of(&evaluate(&first))
            .pop()
            .map(|(_, label)| label)
            .unwrap_or_else(|| panic!("no proposal"));
        let text = format!("{STATEMENT}_:{proposal} :p :B .\n:i :p [ a :A ] .\n:i :p [ a :A ] .\n");
        let tree = parse(SyntaxLanguage::Turtle, text).unwrap_or_else(|e| panic!("{e}"));
        let blocks = tree.blocks();
        let index = RdfIndex::new(&tree);
        let all: Vec<usize> = (0..blocks.len()).collect();
        for only in [None, Some(&all[..]), Some(&all[1..3]), Some(&all[2..])] {
            let again = evaluate_for_reading(&tree, &blocks, &[], only, &[], None);
            let from_index = evaluate_for_reading(&tree, &blocks, &[], only, &[], Some(&index));
            assert_eq!(debug_triples(again), debug_triples(from_index), "{only:?}");
        }
    }

    #[test]
    fn index_serves_the_statements_it_evaluated() {
        let text = "@prefix ex: <http://e/x#> .\nex:A ex:p _:x , 1 .\nex:B a ex:C .\n";
        let tree = parse(SyntaxLanguage::Turtle, text).unwrap();
        let blocks = tree.blocks();
        let index = RdfIndex::new(&tree);
        assert!(index.has_directives(&blocks, &[0]));
        assert!(!index.has_directives(&blocks, &[]));
        assert_eq!(index.block_triples(1).map(|k| k.triples.len()), Some(2));
        assert_eq!(index.block_triples(2).map(|k| k.triples.len()), Some(1));
        let partial = RdfIndex::of_blocks(&tree, &blocks, &[], &[2]);
        assert!(partial.block_triples(1).is_none());
    }

    proptest::proptest! {
        #[test]
        fn turtle_reading_from_index_equals_evaluating_again(
            statements in proptest::collection::vec(turtle_statement(), 0..12),
            picks in proptest::collection::vec(proptest::bool::ANY, 12),
            drops in proptest::collection::vec(proptest::bool::ANY, 12),
            places in proptest::collection::vec(0usize..400, 0..3),
            partial in proptest::bool::ANY,
            named in proptest::bool::ANY,
            same in proptest::bool::ANY,
            crlf in proptest::bool::ANY,
            bom in proptest::bool::ANY,
        ) {
            let text = format!(
                "{}{}",
                if bom { "\u{feff}" } else { "" },
                statements.join(if crlf { "\r\n" } else { "\n" })
            );
            let tree = parse(SyntaxLanguage::Turtle, text).unwrap();
            let blocks = tree.blocks();
            let chosen = |flags: &[bool]| -> Vec<usize> {
                (0..blocks.len()).filter(|&i| flags.get(i).copied().unwrap_or(false)).collect()
            };
            let only = chosen(&picks);
            let excluded = chosen(&drops);
            let index = if partial {
                RdfIndex::of_blocks(&tree, &blocks, &excluded, &only)
            } else {
                RdfIndex::excluding(&tree, &excluded)
            };
            let index = if named { index.name_individuals(&|label| label == "x") } else { index };
            // Either the reading the index was made for, or one that excludes and wants other blocks.
            let (read_excluded, read_only) = if same {
                (excluded.clone(), partial.then_some(&only[..]))
            } else {
                (only.clone(), partial.then_some(&excluded[..]))
            };
            let inserts: Vec<(usize, Triple)> = places
                .iter()
                .map(|&at| {
                    let triple = Triple {
                        subject: Term::iri("http://e/i"),
                        predicate: Arc::from("http://e/p"),
                        object: Term::blank("x"),
                    };
                    (at, triple)
                })
                .collect();
            if same {
                let errors = crate::blocks::blocks_with_errors(&tree, &blocks);
                // Also a statement with blank nodes without label: its labels are given anew over what is read.
                let statements = (0..blocks.len()).filter(|&i| {
                    blocks[i].kind == BlockKind::Statement
                        && !read_excluded.contains(&i)
                        && !errors.contains(&i)
                        && read_only.is_none_or(|only| only.contains(&i))
                        && BlockNodes::new(&tree).node(&blocks[i]).is_some()
                });
                for i in statements {
                    proptest::prop_assert!(index.block_triples(i).is_some(), "block {i} from the index");
                }
            }
            let again =
                evaluate_for_reading(&tree, &blocks, &read_excluded, read_only, &inserts, None);
            let from_index = evaluate_for_reading(
                &tree,
                &blocks,
                &read_excluded,
                read_only,
                &inserts,
                Some(&index),
            );
            proptest::prop_assert_eq!(debug_triples(again), debug_triples(from_index));
        }
    }
}
