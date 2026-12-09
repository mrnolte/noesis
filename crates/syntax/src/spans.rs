//! The span mapping: which blocks and byte ranges of a source text each component comes from.
//!
//! Turtle and RDF/XML: every component is mapped to RDF triples by Horned-OWL's writer ([`model::rdf::triples`]);
//! its root triples are looked up by structural key among the triples of the text. A component whose triples are
//! spread over several blocks (an axiom with annotations and its `owl:Axiom` reification, a labelled blank node)
//! gets a span in each. Manchester: every block is read on its own, its components belong to it.
//!
//! The mapping works on the components of a parse, before they have keys, so that it serves loading and the
//! reparse of a block alike.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use model::rdf::{self, Term, TripleKey};
use model::{Comp, Iri};
use tree_sitter::Node;

use crate::block_read::BlockReads;
use crate::blocks::{Block, BlockKind, blocks_with_errors};
use crate::facts::{BlockFacts, NodeFacts, block_facts_of, visited_facts};
use crate::parallel;
use crate::source::{ResidualTriple, residual_by_block, residual_context};
use crate::triples::{Evaluated, LocatedTriple};
use crate::xml_facts::{XmlBlockFacts, xml_block_facts_with};
use crate::{SyntaxLanguage, SyntaxTree, rdf_xml, turtle};
use model::vocab::RDF_TYPE;

/// How sure a [`Span`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpanQuality {
    /// Turtle, RDF/XML: all root triples of the component were found. Manchester: the block reads to the
    /// component.
    Exact,
    /// Turtle, RDF/XML: only some root triples were found, or none and the span is the block of the component's
    /// subject (spec step 3). Logged; Horned-OWL's semantics count.
    Approximate,
}

/// Where a component stands in one block.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    /// Index of the block in [`SpanMap::blocks`].
    pub block: usize,
    /// Absolute byte ranges in the source text, sorted and disjoint, within this block. Turtle: predicates and
    /// objects of the component's triples; RDF/XML: its property elements (and the element name of a type, a property attribute);
    /// Manchester and approximate spans: the whole block.
    pub ranges: Vec<Range<usize>>,
    /// How sure the span is.
    pub quality: SpanQuality,
}

/// A location for matching by source location (`model::diff_located`): the block and, in Turtle and RDF/XML, the
/// top-level property (property element) within it where the component starts. Manchester locations name the block
/// only (`item` is 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Location {
    /// Index of the block.
    pub block: usize,
    /// Index of the top-level property within the block.
    pub item: usize,
}

/// The spans of the components of one parse, by index into the component list given to [`map_spans`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpanMap {
    blocks: Vec<Block>,
    spans: Vec<Vec<Span>>,
    locations: Vec<Option<Location>>,
    unreadable: Vec<usize>,
    /// Turtle: the facts of every block, by block index.
    pub(crate) facts: Vec<(usize, BlockFacts)>,
    /// RDF/XML: the facts of every block, by block index.
    pub(crate) xml_facts: Vec<(usize, XmlBlockFacts)>,
    /// Turtle, RDF/XML: the triples no component owns, by block, with the signature of the context they were found
    /// in (see [`crate::source::residual_context`]).
    pub(crate) residual: Option<(u64, BTreeMap<usize, Vec<ResidualTriple>>)>,
}

impl SpanMap {
    /// The blocks of the text.
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The blocks that do not read although they parse: Turtle statements and directives that do not evaluate (an
    /// undefined prefix), RDF/XML node elements the evaluation does not know, Manchester blocks that Horned-OWL
    /// does not read. They count as broken.
    pub fn unreadable(&self) -> &[usize] {
        &self.unreadable
    }

    /// The spans of component `index`; empty if it was not found (or the index is out of range).
    pub fn spans(&self, index: usize) -> &[Span] {
        self.spans.get(index).map_or(&[], Vec::as_slice)
    }

    /// The location of component `index`, if it has spans.
    pub fn location(&self, index: usize) -> Option<Location> {
        self.locations.get(index).copied().flatten()
    }

    /// The number of components.
    pub fn len(&self) -> usize {
        self.spans.len()
    }

    /// Whether there are no components.
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }
}

/// Maps each of `components` (a parse of the text of `tree`) to its spans.
pub fn map_spans(tree: &SyntaxTree, components: &[Arc<Comp>]) -> SpanMap {
    map_spans_excluding(tree, tree.blocks(), components, &[], None)
}

/// What loading found that the span mapping takes, so that it does not go over the text again.
#[derive(Debug)]
pub(crate) enum FromLoading {
    /// Manchester and Functional: what loading read from each block.
    Reads(BlockReads),
    /// Turtle: the evaluation of the text, indexed, and the facts of the node of each block, of a text whose
    /// statements Horned-OWL read all.
    Turtle(Box<Evaluated>, Vec<(usize, NodeFacts)>),
    /// RDF/XML: the evaluation of the whole text with the triples' places.
    RdfXml(Box<Evaluated>),
}

/// Like [`map_spans`], without the Turtle statements `excluded` (by block index), which Horned-OWL rejects; with
/// what loading found already in `from_loading`. `blocks`: the blocks of `tree`.
pub(crate) fn map_spans_excluding(
    tree: &SyntaxTree,
    blocks: Vec<Block>,
    components: &[Arc<Comp>],
    excluded: &[usize],
    from_loading: Option<FromLoading>,
) -> SpanMap {
    let mut facts = Vec::new();
    let mut xml_facts = Vec::new();
    let mut residual = None;
    let mut keys = None;
    let (spans, locations, unreadable) = match tree.language() {
        SyntaxLanguage::Turtle => {
            // What the facts take from the nodes is taken while the evaluation holds each tree: one pass over
            // the trees, which may have to be parsed again.
            let text = tree.text();
            debug_assert_eq!(blocks.len(), tree.blocks().len(), "the blocks of the tree");
            let (index, visited) = match from_loading {
                // Loading evaluated the blocks without syntax errors, as the index does when Horned-OWL rejects none.
                Some(FromLoading::Turtle(evaluated, facts)) if excluded.is_empty() => {
                    (RdfIndex::from_evaluated(*evaluated), facts)
                }
                _ => {
                    let visit =
                        |b: usize, block: &Block, node: Node<'_>, out: &Evaluated, mark: usize| {
                            visited_facts(text, b, block, node, out, mark)
                        };
                    RdfIndex::excluding_visiting(tree, excluded, &visit)
                }
            };
            let individuals = rdf::anonymous_labels(components);
            let index = index.name_individuals(&|label| individuals.contains(label));
            let mut nodes: Vec<Option<NodeFacts>> = (0..blocks.len()).map(|_| None).collect();
            for (b, facts) in visited {
                if let Some(slot) = nodes.get_mut(b) {
                    *slot = Some(facts);
                }
            }
            facts = block_facts_of(text, &blocks, &index, nodes);
            let (mapped, found) = map_rdf(tree, &index, &blocks, components);
            residual = Some(found);
            mapped
        }
        SyntaxLanguage::RdfXml => {
            let individuals = rdf::anonymous_labels(components);
            let index = match from_loading {
                // Loading evaluated every node element but those with a repeated ID, which are the syntax errors
                // the index leaves out.
                Some(FromLoading::RdfXml(evaluated)) if excluded.is_empty() => {
                    tracing::info_span!("index_build")
                        .in_scope(|| RdfIndex::from_evaluated(*evaluated))
                }
                _ => RdfIndex::excluding(tree, excluded),
            };
            let index = index.name_individuals(&|label| individuals.contains(label));
            let (mapped, found) = map_rdf(tree, &index, &blocks, components);
            residual = Some(found);
            keys = Some(crate::rdf_xml::index_keys(tree, &index));
            mapped
        }
        SyntaxLanguage::Manchester | SyntaxLanguage::Functional => {
            let reads = match from_loading {
                Some(FromLoading::Reads(reads)) => Some(reads),
                _ => None,
            };
            map_by_blocks(tree, &blocks, components, reads)
        }
    };
    if tree.language() == SyntaxLanguage::RdfXml {
        // The rubrics after dropping the index, to limit peak memory; the proposal keys came from it.
        let all: Vec<usize> = (0..blocks.len()).collect();
        xml_facts = tracing::info_span!("xml_facts")
            .in_scope(|| xml_block_facts_with(tree, &all, keys.as_ref()));
    }
    let missing = spans.iter().filter(|s| s.is_empty()).count();
    let approximate = spans
        .iter()
        .filter(|s| {
            s.iter()
                .any(|span| span.quality == SpanQuality::Approximate)
        })
        .count();
    if missing > 0 || approximate > 0 {
        // The text and Horned-OWL's reading of it disagree, or the mapping misses a construct.
        tracing::warn!(
            language = %tree.language(),
            components = components.len(),
            missing,
            approximate,
            "span mapping incomplete"
        );
    }
    SpanMap {
        blocks,
        spans,
        locations,
        unreadable,
        facts,
        xml_facts,
        residual,
    }
}

type Mapped = (Vec<Vec<Span>>, Vec<Option<Location>>, Vec<usize>);

fn map_by_blocks(
    tree: &SyntaxTree,
    blocks: &[Block],
    components: &[Arc<Comp>],
    reads: Option<BlockReads>,
) -> Mapped {
    let mut index: HashMap<&Comp, Vec<usize>> = HashMap::new();
    for (i, comp) in components.iter().enumerate() {
        index.entry(&**comp).or_default().push(i);
    }
    let mut spans = vec![Vec::new(); components.len()];
    let mut locations = vec![None; components.len()];
    let mut unreadable = Vec::new();
    let with_errors = blocks_with_errors(tree, blocks);
    for (block, comps) in crate::block_read::block_components(tree, blocks, reads)
        .into_iter()
        .enumerate()
    {
        if with_errors.contains(&block) {
            continue;
        }
        let Some(comps) = comps else {
            unreadable.push(block);
            continue;
        };
        for comp in comps {
            for &i in index.get(&*comp).into_iter().flatten() {
                spans[i].push(Span {
                    block,
                    ranges: vec![blocks[block].range.clone()],
                    quality: SpanQuality::Exact,
                });
                locations[i].get_or_insert(Location { block, item: 0 });
            }
        }
    }
    (spans, locations, unreadable)
}

/// The spans of `components` in `index`, the text of `tree`, and the triples no component owns by block, with the
/// signature of their context (the prefixes of the text and the ontology IRI of the components).
fn map_rdf(
    tree: &SyntaxTree,
    index: &RdfIndex,
    blocks: &[Block],
    components: &[Arc<Comp>],
) -> (Mapped, (u64, BTreeMap<usize, Vec<ResidualTriple>>)) {
    let _map = tracing::info_span!("map_rdf").entered();
    let ontology = rdf::ontology_iri(components);
    let ontology = ontology.as_ref();
    // Each lookup writes the component with Horned-OWL; parallelize this work for large documents.
    let found: Vec<(Vec<Span>, Option<Location>, Vec<usize>)> =
        parallel::map_chunks(components, |chunk| {
            chunk
                .iter()
                .map(|comp| index.spans_owning(comp, ontology, blocks))
                .collect()
        });
    let mut owned = vec![false; index.located.len()];
    let mut spans = Vec::with_capacity(found.len());
    let mut locations = Vec::with_capacity(found.len());
    for (comp_spans, location, triples) in found {
        for n in triples {
            if let Some(slot) = owned.get_mut(n) {
                *slot = true;
            }
        }
        spans.push(comp_spans);
        locations.push(location);
    }
    let residual = residual_by_block(index, blocks, &|n| owned.get(n).copied().unwrap_or(false));
    let prefixes = tree.prefixes();
    let context = residual_context(
        prefixes.iter().map(|(n, ns)| (n.as_str(), ns.as_str())),
        ontology,
    );
    let unreadable = index.problems.clone();
    ((spans, locations, unreadable), (context, residual))
}

/// The triples of a Turtle or RDF/XML text with lookups by structural key, blank node and IRI subject: finds the
/// triples of single components (span mapping, and the writer after an edit).
pub(crate) struct RdfIndex {
    /// The triples of the text with their places.
    pub(crate) located: Vec<LocatedTriple>,
    /// The subject of each statement, by block index.
    pub(crate) subjects: HashMap<usize, Term>,
    /// The prefix declarations in text order.
    pub(crate) prefixes: Vec<(String, String)>,
    /// The block of each prefix declaration.
    pub(crate) prefix_blocks: Vec<usize>,
    /// The blocks that do not evaluate (see [`turtle::Evaluated::problems`]).
    pub(crate) problems: Vec<usize>,
    /// The blank node labels written in the text (see [`turtle::Evaluated::labelled`]).
    pub(crate) labelled: HashSet<Arc<str>>,
    /// Turtle: the blocks evaluated, in text order; their triples are in `located`, in block order.
    evaluated: Vec<usize>,
    /// The labels the statements proposed for their blank nodes without label, by block in text order and in the
    /// order proposed (see [`turtle::Evaluated::proposals`]).
    proposals: Vec<(usize, Arc<str>)>,
    /// The proposal of each blank node without label that did not keep it, by the label it got instead: a numbered
    /// form, which is never a proposal itself, so the map tells both apart.
    renamed: HashMap<Arc<str>, Arc<str>>,
    by_key: KeyIndex,
    by_blank: HashMap<Arc<str>, Vec<usize>>,
    by_iri: HashMap<Arc<str>, Vec<usize>>,
}

/// The triples of a statement as an index has them, for a reading that takes them instead of evaluating the
/// statement.
pub(crate) struct KnownBlock<'i> {
    /// The triples, in evaluation order.
    pub(crate) triples: &'i [LocatedTriple],
    /// The labels the statement proposes for its blank nodes without label, in the order it proposes them.
    pub(crate) proposals: &'i [(usize, Arc<str>)],
    index: &'i RdfIndex,
}

impl KnownBlock<'_> {
    /// The label the statement proposed for the node that has `label` in the index, if it is a node without label
    /// in the text; `None` for a label of the text.
    pub(crate) fn proposal<'l>(&'l self, label: &'l Arc<str>) -> Option<&'l Arc<str>> {
        if self.index.labelled.contains(label) {
            return None;
        }
        Some(self.index.renamed.get(label).unwrap_or(label))
    }
}

/// The triples of the text that belong to one component.
pub(crate) struct Owned {
    /// Indices into [`RdfIndex::located`]: the matching root triples and everything below them, sorted.
    pub(crate) triples: Vec<usize>,
    /// Whether every root triple of the component was found.
    pub(crate) complete: bool,
}

impl RdfIndex {
    /// Evaluates the text of `tree` and indexes its triples.
    pub(crate) fn new(tree: &SyntaxTree) -> RdfIndex {
        RdfIndex::excluding(tree, &[])
    }

    /// Like [`RdfIndex::new`], without the triples of the blocks `excluded`: statements Horned-OWL rejects in
    /// context, which do not count for the model.
    pub(crate) fn excluding(tree: &SyntaxTree, excluded: &[usize]) -> RdfIndex {
        RdfIndex::build(tree, excluded)
    }

    /// Like [`RdfIndex::excluding`] for Turtle, calling `visit` after each block with a node (see
    /// [`turtle::evaluate_excluding_visiting`]); with what it returned per block, in text order.
    pub(crate) fn excluding_visiting<R: Send>(
        tree: &SyntaxTree,
        excluded: &[usize],
        visit: &turtle::NodeVisit<'_, R>,
    ) -> (RdfIndex, Vec<(usize, R)>) {
        let _eval = tracing::info_span!("turtle_index_eval").entered();
        let mut excluded = excluded.to_vec();
        excluded.extend(blocks_with_errors(tree, &tree.blocks()));
        let (evaluated, visited) = turtle::evaluate_excluding_visiting(tree, &excluded, visit);
        (RdfIndex::from_evaluated(evaluated), visited)
    }

    /// Like [`RdfIndex::excluding`], with the triples of the statements `only` alone (the directives all): for
    /// the blocks an input changed, when the prefixes stay. `blocks` are the blocks of the text (from the block
    /// table): Turtle evaluates the directives and the statements `only` and nothing else, so that it takes time in
    /// proportion to them; the other statements record no subject. RDF/XML: the node elements `only` and those that
    /// share an `rdf:nodeID` with them, so that their blank nodes are complete.
    pub(crate) fn of_blocks(
        tree: &SyntaxTree,
        blocks: &[Block],
        excluded: &[usize],
        only: &[usize],
    ) -> RdfIndex {
        let mut excluded = excluded.to_vec();
        excluded.extend(blocks_with_errors(tree, blocks));
        let evaluated = match tree.language() {
            SyntaxLanguage::RdfXml => {
                let connected = rdf_xml::connected(tree, only);
                rdf_xml::evaluate(tree, &excluded, Some(&connected))
            }
            _ => turtle::evaluate_blocks(tree, blocks, &excluded, only),
        };
        RdfIndex::from_evaluated(evaluated)
    }

    fn build(tree: &SyntaxTree, excluded: &[usize]) -> RdfIndex {
        // Blocks a syntax error touches do not count either.
        let mut excluded = excluded.to_vec();
        excluded.extend(blocks_with_errors(tree, &tree.blocks()));
        let evaluated = match tree.language() {
            SyntaxLanguage::RdfXml => rdf_xml::evaluate(tree, &excluded, None),
            _ => turtle::evaluate_excluding(tree, &excluded),
        };
        tracing::info_span!("index_build").in_scope(|| RdfIndex::from_evaluated(evaluated))
    }

    /// The index with each blank node for which `individual` holds as the anonymous individual of the document it
    /// is ([`Term::Anonymous`]): a name, like an IRI, whose triples belong to the components that state them.
    /// Unchanged if there is none.
    pub(crate) fn name_individuals(self, individual: &dyn Fn(&str) -> bool) -> RdfIndex {
        let is = |term: &Term| matches!(term, Term::Blank(label) if individual(label));
        if !self
            .located
            .iter()
            .any(|t| is(&t.triple.subject) || is(&t.triple.object))
        {
            return self;
        }
        let name = |term: Term| match term {
            Term::Blank(label) if individual(&label) => Term::Anonymous(label),
            other => other,
        };
        let RdfIndex {
            located,
            subjects,
            prefixes,
            prefix_blocks,
            problems,
            labelled,
            evaluated,
            proposals,
            renamed,
            ..
        } = self;
        let located = located
            .into_iter()
            .map(|mut t| {
                t.triple.subject = name(t.triple.subject);
                t.triple.object = name(t.triple.object);
                t
            })
            .collect();
        let subjects = subjects.into_iter().map(|(b, s)| (b, name(s))).collect();
        let mut index = RdfIndex::from_parts(
            located,
            subjects,
            prefixes,
            prefix_blocks,
            problems,
            labelled,
            evaluated,
        );
        index.proposals = proposals;
        index.renamed = renamed;
        index
    }

    fn from_evaluated(evaluated: turtle::Evaluated) -> RdfIndex {
        let mut index = RdfIndex::from_parts(
            evaluated.triples,
            evaluated.subjects,
            evaluated.prefixes,
            evaluated.prefix_blocks,
            evaluated.problems,
            evaluated.labelled,
            evaluated.evaluated,
        );
        index.proposals = evaluated.proposals;
        index.renamed = evaluated.renamed;
        index
    }

    fn from_parts(
        located: Vec<LocatedTriple>,
        subjects: HashMap<usize, Term>,
        prefixes: Vec<(String, String)>,
        prefix_blocks: Vec<usize>,
        problems: Vec<usize>,
        labelled: HashSet<Arc<str>>,
        evaluated: Vec<usize>,
    ) -> RdfIndex {
        let keys = rdf::triple_keys(&located);
        let by_key = KeyIndex::new(&keys);
        let mut by_blank: HashMap<Arc<str>, Vec<usize>> = HashMap::new();
        let mut by_iri: HashMap<Arc<str>, Vec<usize>> = HashMap::new();
        for (i, located_triple) in located.iter().enumerate() {
            match &located_triple.triple.subject {
                Term::Blank(label) => by_blank.entry(Arc::clone(label)).or_default().push(i),
                Term::Iri(iri) => by_iri
                    .entry(Arc::clone(iri))
                    .or_default()
                    .push(located[i].block),
                Term::Anonymous(_) | Term::Literal(_) => {}
            }
        }
        RdfIndex {
            located,
            subjects,
            prefixes,
            prefix_blocks,
            problems,
            labelled,
            evaluated,
            proposals: Vec::new(),
            renamed: HashMap::new(),
            by_key,
            by_blank,
            by_iri,
        }
    }

    /// Turtle: the triples of block `block` in evaluation order, or `None` if the index did not evaluate it, with
    /// the labels it proposes for its blank nodes without label. They hold for a reading that evaluates the same
    /// directives (see [`RdfIndex::has_directives`]); the labels of these nodes depend on the statements evaluated
    /// with it, so the reading gives them again from the proposals ([`KnownBlock::proposal`]).
    pub(crate) fn block_triples(&self, block: usize) -> Option<KnownBlock<'_>> {
        self.evaluated.binary_search(&block).ok()?;
        let start = self.located.partition_point(|t| t.block < block);
        let end = start + self.located[start..].partition_point(|t| t.block == block);
        let first = self.proposals.partition_point(|(b, _)| *b < block);
        let last = first + self.proposals[first..].partition_point(|(b, _)| *b == block);
        Some(KnownBlock {
            triples: &self.located[start..end],
            proposals: &self.proposals[first..last],
            index: self,
        })
    }

    /// Turtle: whether the directives the index evaluated are `directives` (sorted) of `blocks`, the blocks of the
    /// text: then a statement means what it meant to the index.
    pub(crate) fn has_directives(&self, blocks: &[Block], directives: &[usize]) -> bool {
        self.evaluated
            .iter()
            .copied()
            .filter(|&b| {
                blocks
                    .get(b)
                    .is_some_and(|b| b.kind == BlockKind::Directive)
            })
            .eq(directives.iter().copied())
    }

    /// The triples of the text that `comp` maps to. `ontology` is the ontology IRI of the document (the subject
    /// of imports and ontology annotations).
    pub(crate) fn find(&self, comp: &Arc<Comp>, ontology: Option<&Iri>) -> Owned {
        let own = own_triples(comp, ontology);
        let found = self.lookup_with_list_form(&own);
        Owned {
            triples: reachable(&found.hits, &self.located, &self.by_blank),
            complete: found.complete,
        }
    }

    /// The spans of `comp` in the blocks `blocks` of the text, and where it starts.
    pub(crate) fn spans(
        &self,
        comp: &Arc<Comp>,
        ontology: Option<&Iri>,
        blocks: &[Block],
    ) -> (Vec<Span>, Option<Location>) {
        let (spans, location, _) = self.spans_owning(comp, ontology, blocks);
        (spans, location)
    }

    /// Like [`RdfIndex::spans`], with the triples the component owns (by position in the index), as
    /// [`RdfIndex::find`] gives them.
    pub(crate) fn spans_owning(
        &self,
        comp: &Arc<Comp>,
        ontology: Option<&Iri>,
        blocks: &[Block],
    ) -> (Vec<Span>, Option<Location>, Vec<usize>) {
        let own = own_triples(comp, ontology);
        let Found {
            hits,
            complete,
            roots,
        } = self.lookup_with_list_form(&own);
        let mut reached = Vec::new();
        let (comp_spans, location) = if hits.is_empty() {
            subject_fallback(&own, &roots, &self.by_iri, blocks)
        } else {
            let quality = if complete {
                SpanQuality::Exact
            } else {
                SpanQuality::Approximate
            };
            let location = hits
                .iter()
                .map(|&i| Location {
                    block: self.located[i].block,
                    item: self.located[i].item,
                })
                .min();
            reached = reachable(&hits, &self.located, &self.by_blank);
            (triple_spans(&reached, &self.located, quality), location)
        };
        if comp_spans.is_empty() {
            tracing::debug!(?comp, "no span");
        } else if comp_spans
            .iter()
            .any(|s| s.quality == SpanQuality::Approximate)
        {
            tracing::debug!(?comp, "approximate span");
        }
        (comp_spans, location, reached)
    }

    /// The triples of the text for `own`, or for its other form that is in the text: the list form of a binary
    /// disjointness, the OWL API form of a SWRL rule.
    fn lookup_with_list_form(&self, own: &[rdf::Triple]) -> Found {
        let found = lookup(own, &self.by_key);
        if found.complete {
            return found;
        }
        for other in [rdf::list_form(own), rdf::rule_form(own)]
            .into_iter()
            .flatten()
        {
            let alternative = lookup(&other, &self.by_key);
            if alternative.complete {
                return alternative;
            }
        }
        found
    }
}

fn own_triples(comp: &Arc<Comp>, ontology: Option<&Iri>) -> Vec<rdf::Triple> {
    match rdf::triples(comp, ontology) {
        Ok(own) => own,
        Err(err) => {
            tracing::debug!(%err, ?comp, "no RDF triples");
            Vec::new()
        }
    }
}

/// The triples of the text that match the root triples of a component.
struct Found {
    /// Indices of the matching triples of the text.
    hits: Vec<usize>,
    /// Whether every root triple matched.
    complete: bool,
    /// The root triples of the component.
    roots: Vec<usize>,
}

const SWRL_VARIABLE: &str = "http://www.w3.org/2003/11/swrl#Variable";

/// Whether `triple` declares a SWRL variable (`?x rdf:type swrl:Variable`). Horned-OWL writes the declaration of
/// each variable as a root triple of every rule that uses it; files declare each variable once for all rules, or
/// not at all. It is found if it is there, but not needed for an exact span.
pub(crate) fn is_variable_declaration(triple: &rdf::Triple) -> bool {
    *triple.predicate == *RDF_TYPE
        && triple.object.is_iri(SWRL_VARIABLE)
        && matches!(triple.subject, Term::Iri(_))
}

/// Sorted structural-key/index pairs avoid a separate vector allocation for each key in large texts.
pub(crate) struct KeyIndex(Vec<(TripleKey, u32)>);

impl KeyIndex {
    fn new(keys: &[TripleKey]) -> KeyIndex {
        let mut entries: Vec<(TripleKey, u32)> = keys
            .iter()
            .enumerate()
            .map(|(i, key)| (*key, u32::try_from(i).unwrap_or(u32::MAX)))
            .collect();
        entries.sort_unstable();
        KeyIndex(entries)
    }

    /// The indices of the triples with `key`, in text order; `None` if there are none.
    fn get(&self, key: &TripleKey) -> Option<impl Iterator<Item = usize> + '_> {
        let start = self.0.partition_point(|(k, _)| k < key);
        let end = start + self.0[start..].partition_point(|(k, _)| k == key);
        (start < end).then(|| self.0[start..end].iter().map(|(_, i)| *i as usize))
    }
}

fn lookup(own: &[rdf::Triple], by_key: &KeyIndex) -> Found {
    let keys = rdf::triple_keys(own);
    let roots = rdf::roots(own);
    let mut hits = Vec::new();
    let mut complete = roots.iter().any(|&r| !is_variable_declaration(&own[r]));
    for &root in &roots {
        match by_key.get(&keys[root]) {
            Some(found) => hits.extend(found),
            None if is_variable_declaration(&own[root]) => {}
            None => complete = false,
        }
    }
    Found {
        hits,
        complete,
        roots,
    }
}

/// The blocks whose subject is an IRI subject of a root triple, as whole-block approximate spans (spec step 3).
fn subject_fallback(
    own: &[rdf::Triple],
    roots: &[usize],
    by_iri: &HashMap<Arc<str>, Vec<usize>>,
    blocks: &[Block],
) -> (Vec<Span>, Option<Location>) {
    let mut found: Vec<usize> = roots
        .iter()
        .filter_map(|&r| match &own[r].subject {
            Term::Iri(iri) => by_iri.get(iri.as_ref()),
            _ => None,
        })
        .flatten()
        .copied()
        .collect();
    found.sort_unstable();
    found.dedup();
    let location = found.first().map(|&block| Location { block, item: 0 });
    let spans = found
        .into_iter()
        .map(|block| Span {
            block,
            ranges: vec![blocks[block].range.clone()],
            quality: SpanQuality::Approximate,
        })
        .collect();
    (spans, location)
}

/// `hits` and every triple below them through blank node objects.
fn reachable(
    hits: &[usize],
    triples: &[LocatedTriple],
    by_blank: &HashMap<Arc<str>, Vec<usize>>,
) -> Vec<usize> {
    let mut seen: HashSet<usize> = hits.iter().copied().collect();
    let mut todo: Vec<usize> = hits.to_vec();
    while let Some(i) = todo.pop() {
        if let Term::Blank(label) = &triples[i].triple.object {
            for &next in by_blank.get(label.as_ref()).into_iter().flatten() {
                if seen.insert(next) {
                    todo.push(next);
                }
            }
        }
    }
    let mut all: Vec<usize> = seen.into_iter().collect();
    all.sort_unstable();
    all
}

/// One span per block of `triples`, with the predicate and object ranges merged.
fn triple_spans(triples: &[usize], located: &[LocatedTriple], quality: SpanQuality) -> Vec<Span> {
    let mut by_block: BTreeMap<usize, Vec<Range<usize>>> = BTreeMap::new();
    for &i in triples {
        let t = &located[i];
        let ranges = by_block.entry(t.block).or_default();
        ranges.push(t.predicate.clone());
        ranges.push(t.object.clone());
    }
    by_block
        .into_iter()
        .map(|(block, ranges)| Span {
            block,
            ranges: merge(ranges),
            quality,
        })
        .collect()
}

/// Sorted, disjoint ranges covering `ranges`.
fn merge(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match out.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::block_facts;

    /// Turtle texts with what the facts look at: blank node properties with `a`, lists, labels, blank lines between
    /// statements, a statement with a syntax error and one with an undefined prefix.
    const FACT_TEXTS: &[&str] = &[
        "@prefix : <http://e/> .\n\n:a a :C ;\n    :p [ a :T ; :q :r ] .\n\n\n:b :l ( :x :y ) .\n_:n :s :t .\n:c :p _:n .\n",
        "@prefix : <http://e/> .\n:a a :C .\n:d :e [ :f \"x .\n\n:g a :C ;\n  :h :i .\nex:j :k :l .\n\n:m :n :o .\n",
    ];

    #[test]
    fn facts_of_one_pass_equal_facts_from_nodes() {
        let mut texts: Vec<String> = FACT_TEXTS.iter().map(|t| (*t).to_owned()).collect();
        for path in [
            "edge-cases/ttl/broken-blocks.ttl",
            "edge-cases/ttl/blank-node-lists.ttl",
            "acme-mfg/ontologies/mfg.ttl",
        ] {
            texts.push(String::from_utf8(testkit::entry(path).read()).unwrap_or_default());
        }
        for budget in [0, usize::MAX] {
            crate::segments::set_segmenting(0, 1);
            let before = crate::segments::set_tree_budget(budget);
            for text in &texts {
                let tree = crate::parse(SyntaxLanguage::Turtle, text.clone())
                    .unwrap_or_else(|e| panic!("{e}"));
                let blocks = tree.blocks();
                let all: Vec<usize> = (0..blocks.len()).collect();
                // The second block as if Horned-OWL rejected it.
                for excluded in [Vec::new(), vec![1]] {
                    let map = map_spans_excluding(&tree, blocks.clone(), &[], &excluded, None);
                    let index = RdfIndex::excluding(&tree, &excluded);
                    let fresh = block_facts(&tree, &blocks, &index, &all);
                    assert_eq!(map.facts, fresh, "{text:?} without {excluded:?}");
                }
            }
            crate::segments::set_tree_budget(before);
        }
    }

    #[test]
    fn merge_drops_contained_and_joins_overlapping_ranges() {
        assert_eq!(
            merge(vec![5..9, 0..3, 6..7, 8..12, 20..21]),
            vec![0..3, 5..12, 20..21]
        );
    }

    /// Equal IRIs and predicates share one allocation in both RDF languages.
    #[test]
    fn rdf_index_interns_terms() {
        let entries: Vec<testkit::Entry> = testkit::manifest()
            .into_iter()
            .filter(|e| {
                matches!(e.format.as_str(), "turtle" | "rdfxml")
                    && e.expect == testkit::Expect::Ok
                    && e.group == testkit::Group::Small
                    && !e.is_copy()
            })
            .collect();
        testkit::require_present(&entries);
        let mut shared = 0;
        for entry in entries {
            let language = match entry.format.as_str() {
                "turtle" => SyntaxLanguage::Turtle,
                _ => SyntaxLanguage::RdfXml,
            };
            let text = String::from_utf8(entry.read()).unwrap();
            let tree = crate::parse(language, text).unwrap();
            let index = RdfIndex::new(&tree);
            let mut first: HashMap<&str, &Arc<str>> = HashMap::new();
            for t in &index.located {
                let iris = [&t.triple.subject, &t.triple.object]
                    .into_iter()
                    .filter_map(|term| match term {
                        Term::Iri(iri) => Some(iri),
                        _ => None,
                    });
                for iri in iris.chain([&t.triple.predicate]) {
                    let seen = *first.entry(iri).or_insert(iri);
                    assert!(Arc::ptr_eq(seen, iri), "{entry}: {iri} not shared");
                    shared += usize::from(!std::ptr::eq(seen, iri));
                }
            }
        }
        assert!(shared > 1000, "only {shared} shared IRIs");
    }
}
