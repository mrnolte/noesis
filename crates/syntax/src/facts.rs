//! Turtle: what each statement contributes to the view of the whole document that writing needs.
//! Where new triples go (the first statement of a subject, the last one of an entity type, statements that
//! share a blank node label) and the style of new text are document-wide questions; answered from facts kept per
//! block, an edit updates the facts of its blocks only instead of evaluating every statement.
//!
//! The style is the same as a pass over all statements would find: counts are sums over the blocks, and what the
//! first statement with a feature shows comes from the block with the smallest id that has it.

use std::sync::Arc;

use imbl::{OrdMap, OrdSet};
use model::rdf::Term;
use tree_sitter::Node;

use crate::OWL;
use crate::SyntaxTree;
use crate::block_table::{BlockId, BlockTable};
use crate::blocks::{Block, BlockKind, BlockNodes, children};
use crate::spans::RdfIndex;
use crate::text::Text;
use crate::triples::{Evaluated, LocatedTriple};
use crate::write::layout::{column, line_start};
use crate::write::serialize::{Indent, Style};
use model::vocab::{OWL_ANNOTATED_SOURCE, RDF_TYPE, RDFS_DATATYPE};

/// What one block contributes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BlockFacts {
    /// The IRI subject of the statement, if it evaluates.
    pub(crate) subject: Option<Arc<str>>,
    /// The entity types (`rdf:type` objects such as `owl:Class`) the statement gives its subject.
    pub(crate) types: Vec<Arc<str>>,
    /// The blank node labels (`_:x`) of the statement, as written.
    pub(crate) labels: Vec<Arc<str>>,
    /// The proposal keys of its blank nodes ([`model::rdf::proposal_keys`]): the statements that share one decide
    /// each other's labels of blank nodes without label.
    pub(crate) keys: Vec<u32>,
    /// The IRIs its triples use (subjects, predicates, objects).
    pub(crate) uses: Vec<Arc<str>>,
    /// The axioms it annotates: the IRI objects of its `owl:annotatedSource` triples.
    pub(crate) annotated: Vec<Arc<str>>,
    /// Whether its text mentions `Ontology` (it may declare the ontology).
    pub(crate) ontology: bool,
    /// Its layout.
    pub(crate) style: StyleFacts,
}

/// What one statement shows of the layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct StyleFacts {
    /// A statement without syntax errors: only these count.
    pub(crate) counted: bool,
    /// Whether the gap from the counted statement before has a blank line; `None` for the first one.
    pub(crate) blank_gap: Option<bool>,
    /// Whether the subject is an IRI.
    pub(crate) iri_subject: bool,
    /// Whether a `###  <IRI>` banner stands above it.
    pub(crate) banner: bool,
    /// Properties with the predicate `a`.
    pub(crate) a: u32,
    /// Properties with the predicate `rdf:type` written out.
    pub(crate) rdf_type: u32,
    /// From the first property with two objects: objects on lines of their own, and what ends an object.
    pub(crate) objects: Option<(bool, String)>,
    /// From a statement with an IRI or blank subject and two properties: the indentation and what ends a property.
    pub(crate) indent: Option<(Indent, Option<String>)>,
    /// What closes the statement after its properties.
    pub(crate) end: Option<String>,
}

/// The facts of all blocks of a Turtle text, with the indices the writer asks.
#[derive(Clone, Debug, Default)]
pub(crate) struct TurtleFacts {
    blocks: OrdMap<BlockId, Arc<BlockFacts>>,
    subjects: OrdMap<Arc<str>, OrdSet<BlockId>>,
    types: OrdMap<Arc<str>, OrdSet<BlockId>>,
    labels: OrdMap<Arc<str>, OrdSet<BlockId>>,
    keys: OrdMap<u32, OrdSet<BlockId>>,
    uses: OrdMap<Arc<str>, OrdSet<BlockId>>,
    annotated: OrdMap<Arc<str>, OrdSet<BlockId>>,
    ontology: OrdSet<BlockId>,
    objects: OrdSet<BlockId>,
    indents: OrdSet<BlockId>,
    ends: OrdSet<BlockId>,
    counts: Counts,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counts {
    a: u64,
    rdf_type: u64,
    iri_subjects: u64,
    banners: u64,
    gaps: u64,
    blank_gaps: u64,
}

impl Counts {
    fn add(&mut self, style: &StyleFacts) {
        self.change(style, |n, by| n + by);
    }

    /// Takes back what [`Counts::add`] counted for `style`; a count below it is a bug of the caller.
    fn remove(&mut self, style: &StyleFacts) {
        self.change(style, |n, by| {
            debug_assert!(n >= by, "removes more than was added");
            n.saturating_sub(by)
        });
    }

    fn change(&mut self, style: &StyleFacts, op: impl Fn(u64, u64) -> u64) {
        let change = |n: &mut u64, by: u64| *n = op(*n, by);
        change(&mut self.a, style.a.into());
        change(&mut self.rdf_type, style.rdf_type.into());
        change(&mut self.iri_subjects, style.iri_subject.into());
        change(&mut self.banners, style.banner.into());
        change(&mut self.gaps, style.blank_gap.is_some().into());
        change(&mut self.blank_gaps, (style.blank_gap == Some(true)).into());
    }
}

impl TurtleFacts {
    /// Whether no block has facts (not a Turtle text).
    pub(crate) fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// The number of blocks with facts.
    pub(crate) fn len(&self) -> usize {
        self.blocks.len()
    }

    /// The same facts with the ids `id` gives; blocks without a new id are left out.
    pub(crate) fn renumbered(&self, id: impl Fn(BlockId) -> Option<BlockId>) -> TurtleFacts {
        let mut out = TurtleFacts::default();
        for (block, facts) in &self.blocks {
            if let Some(new) = id(*block) {
                out.set(new, (**facts).clone());
            }
        }
        out
    }

    /// The facts of `block`.
    pub(crate) fn get(&self, block: BlockId) -> Option<&BlockFacts> {
        self.blocks.get(&block).map(|f| &**f)
    }

    /// Sets the facts of `block`, replacing what it had.
    pub(crate) fn set(&mut self, block: BlockId, facts: BlockFacts) {
        self.remove(block);
        if let Some(subject) = &facts.subject {
            self.subjects
                .entry(Arc::clone(subject))
                .or_default()
                .insert(block);
        }
        for kind in &facts.types {
            self.types
                .entry(Arc::clone(kind))
                .or_default()
                .insert(block);
        }
        for label in &facts.labels {
            self.labels
                .entry(Arc::clone(label))
                .or_default()
                .insert(block);
        }
        for key in &facts.keys {
            self.keys.entry(*key).or_default().insert(block);
        }
        for iri in &facts.uses {
            self.uses.entry(Arc::clone(iri)).or_default().insert(block);
        }
        for iri in &facts.annotated {
            self.annotated
                .entry(Arc::clone(iri))
                .or_default()
                .insert(block);
        }
        if facts.ontology {
            self.ontology.insert(block);
        }
        let style = &facts.style;
        if style.objects.is_some() {
            self.objects.insert(block);
        }
        if style.indent.is_some() {
            self.indents.insert(block);
        }
        if style.end.is_some() {
            self.ends.insert(block);
        }
        self.counts.add(style);
        self.blocks.insert(block, Arc::new(facts));
    }

    /// Takes anew what the text before the statement `block` (index `b` of `blocks`, the blocks of `tree`) shows:
    /// the blank line, the banner and the indent (the column the statement starts at). They change with the text
    /// between it and the statement before it, which belongs to no block.
    pub(crate) fn refresh_lead(
        &mut self,
        block: BlockId,
        tree: &SyntaxTree,
        blocks: &[Block],
        b: usize,
    ) {
        let Some(facts) = self.get(block) else {
            return;
        };
        if !facts.style.counted {
            return;
        }
        let mut nodes = BlockNodes::new(tree);
        let blank_gap = blank_gap(&mut nodes, blocks, b);
        let banner = facts.style.iri_subject
            && facts
                .subject
                .as_deref()
                .is_some_and(|iri| has_banner(tree.text(), &blocks[b], iri));
        let indent = nodes.node(&blocks[b]).and_then(|node| {
            let parts = children(node);
            let list = parts.iter().find(|n| n.kind() == "property_list")?;
            let properties: Vec<Node<'_>> = children(*list)
                .into_iter()
                .filter(|n| n.kind() == "property")
                .collect();
            property_indent(tree.text(), &parts, &properties)
        });
        if facts.style.blank_gap == blank_gap
            && facts.style.banner == banner
            && facts.style.indent == indent
        {
            return;
        }
        let mut facts = facts.clone();
        facts.style.blank_gap = blank_gap;
        facts.style.banner = banner;
        facts.style.indent = indent;
        self.set(block, facts);
    }

    /// Removes the facts of `block`.
    pub(crate) fn remove(&mut self, block: BlockId) {
        let Some(old) = self.blocks.remove(&block) else {
            return;
        };
        let unlink = |map: &mut OrdMap<Arc<str>, OrdSet<BlockId>>, key: &Arc<str>| {
            if let Some(set) = map.get_mut(key) {
                set.remove(&block);
                if set.is_empty() {
                    map.remove(key);
                }
            }
        };
        if let Some(subject) = &old.subject {
            unlink(&mut self.subjects, subject);
        }
        for kind in &old.types {
            unlink(&mut self.types, kind);
        }
        for label in &old.labels {
            unlink(&mut self.labels, label);
        }
        for key in &old.keys {
            if let Some(set) = self.keys.get_mut(key) {
                set.remove(&block);
                if set.is_empty() {
                    self.keys.remove(key);
                }
            }
        }
        for iri in &old.uses {
            unlink(&mut self.uses, iri);
        }
        for iri in &old.annotated {
            unlink(&mut self.annotated, iri);
        }
        self.ontology.remove(&block);
        self.objects.remove(&block);
        self.indents.remove(&block);
        self.ends.remove(&block);
        self.counts.remove(&old.style);
    }

    /// The blocks whose statement has the IRI subject `iri`, in text order.
    pub(crate) fn subject_blocks(&self, iri: &str) -> impl Iterator<Item = BlockId> + '_ {
        self.subjects
            .get(iri)
            .into_iter()
            .flat_map(|set| set.iter().copied())
    }

    /// The blocks whose statement gives its subject the entity type `kind`, in text order.
    pub(crate) fn type_blocks(&self, kind: &str) -> impl Iterator<Item = BlockId> + '_ {
        self.types
            .get(kind)
            .into_iter()
            .flat_map(|set| set.iter().copied())
    }

    /// The blocks that use the blank node label `label`.
    pub(crate) fn label_blocks(&self, label: &str) -> impl Iterator<Item = BlockId> + '_ {
        self.labels
            .get(label)
            .into_iter()
            .flat_map(|set| set.iter().copied())
    }

    /// The blocks with the proposal key `key` ([`BlockFacts::keys`]).
    pub(crate) fn key_blocks(&self, key: u32) -> impl Iterator<Item = BlockId> + '_ {
        self.keys
            .get(&key)
            .into_iter()
            .flat_map(|set| set.iter().copied())
    }

    /// The blocks whose triples use the IRI `iri`.
    pub(crate) fn use_blocks(&self, iri: &str) -> impl Iterator<Item = BlockId> + '_ {
        self.uses
            .get(iri)
            .into_iter()
            .flat_map(|set| set.iter().copied())
    }

    /// The blocks that annotate an axiom about `iri` (`owl:annotatedSource`).
    pub(crate) fn annotating_blocks(&self, iri: &str) -> impl Iterator<Item = BlockId> + '_ {
        self.annotated
            .get(iri)
            .into_iter()
            .flat_map(|set| set.iter().copied())
    }

    /// The blocks whose text mentions `Ontology`.
    pub(crate) fn ontology_blocks(&self) -> impl Iterator<Item = BlockId> + '_ {
        self.ontology.iter().copied()
    }

    /// The style of the document with line end `eol`.
    pub(crate) fn style(&self, eol: &'static str) -> Style {
        let mut style = Style::owl_api(eol);
        let first = |set: &OrdSet<BlockId>| set.get_min().and_then(|b| self.get(*b));
        if let Some((on_lines, end)) = first(&self.objects).and_then(|f| f.style.objects.clone()) {
            style.objects_on_lines = on_lines;
            style.object_end = end;
        }
        if let Some((indent, end)) = first(&self.indents).and_then(|f| f.style.indent.clone()) {
            style.indent = indent;
            if let Some(end) = end {
                style.property_end = end;
            }
        }
        if let Some(end) = first(&self.ends).and_then(|f| f.style.end.clone()) {
            style.statement_end = end;
        }
        let c = &self.counts;
        style.type_keyword = c.a > c.rdf_type || (c.a == 0 && c.rdf_type == 0);
        style.banner = c.iri_subjects > 0 && c.banners * 2 > c.iri_subjects;
        style.blank_line = c.gaps == 0 || c.blank_gaps * 2 >= c.gaps;
        style
    }
}

/// Whether `iri` is an entity type: a class whose `rdf:type` declares an entity, or `owl:Ontology`.
pub(crate) fn is_entity_type(iri: &str) -> bool {
    iri == RDFS_DATATYPE
        || iri.strip_prefix(OWL).is_some_and(|local| {
            matches!(
                local,
                "Class"
                    | "ObjectProperty"
                    | "DatatypeProperty"
                    | "AnnotationProperty"
                    | "NamedIndividual"
                    | "Ontology"
            )
        })
}

/// What the facts of a block take from its syntax node: the blank node labels written in it and, for a counted
/// statement (one without syntax errors), its style without the gap before it.
#[derive(Debug, Default)]
pub(crate) struct NodeFacts {
    labels: Vec<Arc<str>>,
    style: Option<StyleFacts>,
}

/// The node facts of `block` from its `node`: `subject` is the subject of its statement if an IRI,
/// `type_predicates` the predicates of its `rdf:type` triples.
pub(crate) fn node_facts(
    text: &Text,
    block: &Block,
    node: Node<'_>,
    subject: Option<&str>,
    type_predicates: &[std::ops::Range<usize>],
) -> NodeFacts {
    NodeFacts {
        labels: labels(node, text),
        style: (block.kind == BlockKind::Statement && !node.has_error())
            .then(|| statement_style(text, block, node, subject, type_predicates)),
    }
}

/// The node facts of block `b`, `block`, from its `node`, visited in an evaluation `out` right after the block,
/// whose triples start at `mark` in it.
pub(crate) fn visited_facts(
    text: &Text,
    b: usize,
    block: &Block,
    node: Node<'_>,
    out: &Evaluated,
    mark: usize,
) -> NodeFacts {
    let subject = iri_subject(&out.subjects, b);
    let type_predicates: Vec<std::ops::Range<usize>> = out.triples[mark..]
        .iter()
        .filter(|t| *t.triple.predicate == *RDF_TYPE)
        .map(|t| t.predicate.clone())
        .collect();
    node_facts(text, block, node, subject, &type_predicates)
}

/// The subject of the statement `b` in `subjects`, if an IRI.
pub(crate) fn iri_subject(
    subjects: &std::collections::HashMap<usize, Term>,
    b: usize,
) -> Option<&str> {
    match subjects.get(&b) {
        Some(Term::Iri(iri)) => Some(iri),
        _ => None,
    }
}

/// The `rdf:type` triples of `index`, by block.
fn type_triples(index: &RdfIndex) -> std::collections::HashMap<usize, Vec<&LocatedTriple>> {
    let mut by_block: std::collections::HashMap<usize, Vec<&LocatedTriple>> =
        std::collections::HashMap::new();
    for t in index
        .located
        .iter()
        .filter(|t| *t.triple.predicate == *RDF_TYPE)
    {
        by_block.entry(t.block).or_default().push(t);
    }
    by_block
}

/// The facts of the blocks `which` (indices into `blocks`, the blocks of `tree`), whose statements `index`
/// evaluated; their nodes are taken from `tree`.
pub(crate) fn block_facts(
    tree: &SyntaxTree,
    blocks: &[Block],
    index: &RdfIndex,
    which: &[usize],
) -> Vec<(usize, BlockFacts)> {
    let text = tree.text();
    let types = type_triples(index);
    let mut nodes = BlockNodes::new(tree);
    let mut parts = Vec::with_capacity(which.len());
    for &b in which {
        let Some(block) = blocks.get(b) else {
            continue;
        };
        // Before the node of the block is taken, as it looks at the statements before it.
        let gap = is_counted(&mut nodes, block)
            .then(|| blank_gap(&mut nodes, blocks, b))
            .flatten();
        let type_predicates: Vec<std::ops::Range<usize>> = types
            .get(&b)
            .into_iter()
            .flatten()
            .map(|t| t.predicate.clone())
            .collect();
        let node = nodes.node(block).map(|node| {
            node_facts(
                text,
                block,
                node,
                iri_subject(&index.subjects, b),
                &type_predicates,
            )
        });
        parts.push((b, node.unwrap_or_default(), gap));
    }
    facts_from(text, blocks, index, parts)
}

/// The facts of all `blocks` of `text`, whose statements `index` evaluated, from the node facts of every block
/// (by block index; none for a block without node), taken while the nodes were there.
pub(crate) fn block_facts_of(
    text: &Text,
    blocks: &[Block],
    index: &RdfIndex,
    nodes: Vec<Option<NodeFacts>>,
) -> Vec<(usize, BlockFacts)> {
    let _facts = tracing::info_span!("block_facts").entered();
    // The gap before a counted statement reaches back to the counted statement before it.
    let mut last_counted: Option<usize> = None;
    let parts = nodes
        .into_iter()
        .zip(blocks)
        .enumerate()
        .map(|(b, (node, block))| {
            let node = node.unwrap_or_default();
            let gap = node.style.as_ref().and_then(|_| {
                let end = last_counted?;
                Some(text.slice(end..block.range.start).matches('\n').count() >= 2)
            });
            if node.style.is_some() {
                last_counted = Some(block.range.end);
            }
            (b, node, gap)
        })
        .collect();
    facts_from(text, blocks, index, parts)
}

/// The facts of the blocks `parts` names (indices into `blocks`), from the facts of their nodes and the gap before
/// each counted statement, and the rest from `index`.
fn facts_from(
    text: &Text,
    blocks: &[Block],
    index: &RdfIndex,
    parts: Vec<(usize, NodeFacts, Option<bool>)>,
) -> Vec<(usize, BlockFacts)> {
    let types = type_triples(index);
    let no_types = Vec::new();
    // The triples by block, and one shared string per IRI.
    let mut by_block: std::collections::HashMap<usize, Vec<&LocatedTriple>> =
        std::collections::HashMap::new();
    for t in &index.located {
        by_block.entry(t.block).or_default().push(t);
    }
    let mut interned: std::collections::HashMap<String, Arc<str>> =
        std::collections::HashMap::new();
    let mut intern = |iri: &str| -> Arc<str> {
        if let Some(shared) = interned.get(iri) {
            return Arc::clone(shared);
        }
        let shared: Arc<str> = Arc::from(iri);
        interned.insert(iri.to_owned(), Arc::clone(&shared));
        shared
    };
    let mut out = Vec::with_capacity(parts.len());
    for (b, node, gap) in parts {
        let Some(block) = blocks.get(b) else {
            continue;
        };
        let mut facts = BlockFacts {
            labels: node.labels,
            ..BlockFacts::default()
        };
        if block.kind != BlockKind::Statement {
            out.push((b, facts));
            continue;
        }
        facts.ontology = text.slice(block.range.clone()).contains("Ontology");
        let mut uses: Vec<Arc<str>> = Vec::new();
        let mut annotated: Vec<Arc<str>> = Vec::new();
        let triples = by_block.get(&b).map(Vec::as_slice).unwrap_or_default();
        facts.keys = statement_keys(&facts.labels, triples.iter().copied());
        for t in triples {
            for term in [&t.triple.subject, &t.triple.object] {
                if let Term::Iri(iri) = term {
                    uses.push(intern(iri));
                }
            }
            uses.push(intern(&t.triple.predicate));
            if *t.triple.predicate == *OWL_ANNOTATED_SOURCE
                && let Term::Iri(iri) = &t.triple.object
            {
                annotated.push(intern(iri));
            }
        }
        uses.sort();
        uses.dedup();
        annotated.sort();
        annotated.dedup();
        facts.uses = uses;
        facts.annotated = annotated;
        let subject = iri_subject(&index.subjects, b).map(&mut intern);
        if let Some(subject) = &subject {
            let mut types: Vec<Arc<str>> = types
                .get(&b)
                .unwrap_or(&no_types)
                .iter()
                .filter(|t| matches!(&t.triple.subject, Term::Iri(s) if s.as_ref() == &**subject))
                .filter_map(|t| match &t.triple.object {
                    Term::Iri(object) if is_entity_type(object) => Some(Arc::from(object.as_ref())),
                    _ => None,
                })
                .collect();
            types.sort();
            types.dedup();
            facts.types = types;
        }
        facts.subject = subject;
        if let Some(mut style) = node.style {
            style.blank_gap = gap;
            facts.style = style;
        }
        out.push((b, facts));
    }
    out
}

/// Whether `block` is a counted statement: one without syntax errors, whose style counts.
fn is_counted(nodes: &mut BlockNodes<'_>, block: &Block) -> bool {
    block.kind == BlockKind::Statement && nodes.node(block).is_some_and(|node| !node.has_error())
}

/// Whether the gap before the statement `b` from the counted statement (one without syntax errors) before it has a
/// blank line; `None` if there is none before it.
pub(crate) fn blank_gap(nodes: &mut BlockNodes<'_>, blocks: &[Block], b: usize) -> Option<bool> {
    let end = blocks[..b]
        .iter()
        .rev()
        .filter(|block| block.kind == BlockKind::Statement)
        .find(|block| is_counted(nodes, block))?
        .range
        .end;
    Some(
        nodes
            .tree()
            .text()
            .slice(end..blocks[b].range.start)
            .matches('\n')
            .count()
            >= 2,
    )
}

/// Adds to `blocks` every block that shares a blank node label (`_:x`) or a proposal key ([`BlockFacts::keys`]) with
/// one of them and that `allowed`, until none is left: a component's triples may be spread over statements that
/// share a label, and statements that share a key decide each other's labels of blank nodes without label. `facts`
/// has the facts of the blocks of `table` except the `changed` ones, which are read from `tree`.
pub(crate) fn connected_blocks(
    tree: &SyntaxTree,
    table: &BlockTable,
    facts: &TurtleFacts,
    changed: &[usize],
    blocks: &mut std::collections::BTreeSet<usize>,
    allowed: impl Fn(usize) -> bool,
) {
    let all = table.blocks();
    let evaluated =
        (!changed.is_empty()).then(|| crate::turtle::evaluate_blocks(tree, all, &[], changed));
    let mut by_block: std::collections::HashMap<usize, Vec<&LocatedTriple>> =
        std::collections::HashMap::new();
    for t in evaluated.iter().flat_map(|e| &e.triples) {
        by_block.entry(t.block).or_default().push(t);
    }
    let mut nodes = BlockNodes::new(tree);
    let changed_facts: Vec<(usize, Vec<Arc<str>>, Vec<u32>)> = changed
        .iter()
        .filter_map(|&i| {
            let node = nodes.node(all.get(i)?)?;
            let labels = labels(node, tree.text());
            let triples = by_block.get(&i).into_iter().flatten().copied();
            let keys = statement_keys(&labels, triples);
            Some((i, labels, keys))
        })
        .filter(|(_, labels, keys)| !labels.is_empty() || !keys.is_empty())
        .collect();
    let of = |i: usize| -> (Vec<Arc<str>>, Vec<u32>) {
        match changed_facts.iter().find(|(c, _, _)| *c == i) {
            Some((_, labels, keys)) => (labels.clone(), keys.clone()),
            None => table
                .id(i)
                .and_then(|id| facts.get(id))
                .map(|f| (f.labels.clone(), f.keys.clone()))
                .unwrap_or_default(),
        }
    };
    let mut seen: std::collections::BTreeSet<Arc<str>> = std::collections::BTreeSet::new();
    let mut seen_keys: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut todo: Vec<usize> = blocks.iter().copied().collect();
    while let Some(i) = todo.pop() {
        let (labels, keys) = of(i);
        let mut users: Vec<usize> = Vec::new();
        for label in labels {
            if !seen.insert(Arc::clone(&label)) {
                continue;
            }
            users.extend(facts.label_blocks(&label).filter_map(|id| table.index(id)));
            users.extend(
                changed_facts
                    .iter()
                    .filter(|(_, labels, _)| labels.contains(&label))
                    .map(|(c, _, _)| *c),
            );
        }
        for key in keys {
            if !seen_keys.insert(key) {
                continue;
            }
            users.extend(facts.key_blocks(key).filter_map(|id| table.index(id)));
            users.extend(
                changed_facts
                    .iter()
                    .filter(|(_, _, keys)| keys.contains(&key))
                    .map(|(c, _, _)| *c),
            );
        }
        for user in users {
            if allowed(user) && blocks.insert(user) {
                todo.push(user);
            }
        }
    }
}

/// Whether the line above `block` (blank lines skipped) is the banner `###  <iri>`.
fn has_banner(text: &Text, block: &Block, iri: &str) -> bool {
    // The end of the text above, without the line ends (and blank lines) before the block.
    let mut end = block.range.start;
    while end > 0 && matches!(text.byte(end - 1), Some(b'\n' | b'\r')) {
        end -= 1;
    }
    if end == 0 {
        return false;
    }
    let line = text.slice(line_start(text, end - 1)..end);
    line.trim_end() == format!("###  {iri}")
}

/// The proposal keys ([`model::rdf::proposal_keys`]) of a statement: of its blank node labels as written (`_:x`)
/// and of the labels of its blank nodes in `triples`, sorted, each once. Statements that share none do not decide
/// each other's labels of blank nodes without label.
fn statement_keys<'a>(
    written: &[Arc<str>],
    triples: impl IntoIterator<Item = &'a LocatedTriple>,
) -> Vec<u32> {
    let mut keys: Vec<u32> = written
        .iter()
        .flat_map(|label| model::rdf::proposal_keys(label.trim_start_matches("_:")))
        .collect();
    for t in triples {
        for term in [&t.triple.subject, &t.triple.object] {
            if let Term::Blank(label) | Term::Anonymous(label) = term {
                keys.extend(model::rdf::proposal_keys(label));
            }
        }
    }
    keys.sort_unstable();
    keys.dedup();
    keys
}

/// The blank node labels in the statement `block` of `tree`, as written.
pub(crate) fn block_labels(tree: &SyntaxTree, block: &Block) -> Vec<Arc<str>> {
    BlockNodes::new(tree)
        .node(block)
        .map(|node| labels(node, tree.text()))
        .unwrap_or_default()
}

/// The blank node labels in `node`, as written.
fn labels(node: Node<'_>, text: &Text) -> Vec<Arc<str>> {
    if !text.slice(node.byte_range()).contains("_:") {
        return Vec::new();
    }
    let mut out: Vec<Arc<str>> = Vec::new();
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if node.kind() == "blank_node_label" {
            out.push(Arc::from(&*text.slice(node.byte_range())));
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
    out.sort();
    out.dedup();
    out
}

/// How the properties after the first are indented, and what ends the line of the first: `None` with fewer than two
/// properties or without a subject. The columns depend on where the statement starts in its line.
fn property_indent(
    text: &Text,
    parts: &[Node<'_>],
    properties: &[Node<'_>],
) -> Option<(Indent, Option<String>)> {
    if properties.len() < 2 || parts.first().map(|n| n.kind()) != Some("subject") {
        return None;
    }
    let first = column(text, properties[0].start_byte());
    let second = column(text, properties[1].start_byte());
    let indent = if first == second {
        Indent::Aligned
    } else {
        Indent::Fixed(second)
    };
    let gap = text.slice(properties[0].end_byte()..properties[1].start_byte());
    let end = gap
        .split_once('\n')
        .map(|(end, _)| end.trim_end_matches('\r').to_owned());
    Some((indent, end))
}

/// What the statement `node` shows of the layout; `subject` is its evaluated IRI subject.
fn statement_style(
    text: &Text,
    block: &Block,
    node: Node<'_>,
    subject: Option<&str>,
    type_predicates: &[std::ops::Range<usize>],
) -> StyleFacts {
    let mut style = StyleFacts {
        counted: true,
        ..StyleFacts::default()
    };
    let parts = children(node);
    if let Some(first) = parts.first()
        && first.kind() == "subject"
        && children(*first)
            .first()
            .is_some_and(|n| matches!(n.kind(), "iri_reference" | "prefixed_name"))
    {
        style.iri_subject = true;
        style.banner = subject.is_some_and(|iri| has_banner(text, block, iri));
    }
    let Some(list) = parts.iter().find(|n| n.kind() == "property_list") else {
        return style;
    };
    let properties: Vec<Node<'_>> = children(*list)
        .into_iter()
        .filter(|n| n.kind() == "property")
        .collect();
    for property in &properties {
        if let Some(predicate) = children(*property).first() {
            if text.slice(predicate.byte_range()) == "a" {
                style.a += 1;
            } else if type_predicates.contains(&predicate.byte_range()) {
                style.rdf_type += 1;
            }
        }
        if style.objects.is_none()
            && let Some(objects) = children(*property).get(1)
        {
            let objects = children(*objects);
            if objects.len() >= 2 {
                let gap = text.slice(objects[0].end_byte()..objects[1].start_byte());
                style.objects = Some(match gap.split_once('\n') {
                    Some((end, _)) => (true, end.trim_end_matches('\r').to_owned()),
                    None => (false, gap.trim_end().to_owned()),
                });
            }
        }
    }
    style.indent = property_indent(text, &parts, &properties);
    style.end = Some(text.slice(list.end_byte()..node.end_byte()).into_owned());
    style
}
