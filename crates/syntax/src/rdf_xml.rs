//! RDF/XML triples and their source byte ranges. Node elements are blocks; property elements are items.
//!
//! Evaluation serves both source mapping and Horned-OWL loading. A block that fails evaluation loses
//! all its triples and becomes a problem. Corpus tests compare successful evaluations with oxrdfxml.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use model::HornedTriples;
use model::rdf::{BlankSeed, Interner, Literal, Term, Triple};

use crate::text::Src;
use crate::triples::{Evaluated, LocatedTriple, Pending, label_parts};
use crate::xml::{
    Attr, Element, Item, RDF, Saved, XML, XmlContext, XmlIndex, char_data, normalize_line_ends,
    parse_element, unescape,
};
use crate::{SyntaxTree, parallel};
use model::vocab::{RDF_FIRST, RDF_NIL, RDF_REST, RDF_TYPE};

const RDF_XML_LITERAL: &str = model::rdf!("XMLLiteral");
const RDF_STATEMENT: &str = model::rdf!("Statement");
const RDF_SUBJECT: &str = model::rdf!("subject");
const RDF_PREDICATE: &str = model::rdf!("predicate");
const RDF_OBJECT: &str = model::rdf!("object");

/// The offset of the first node element among the blocks of `index`: 1 behind the root start tag of `rdf:RDF`.
pub(crate) fn first_element(index: &XmlIndex) -> usize {
    usize::from(index.root.as_ref().is_some_and(|root| root.rdf))
}

/// The blocks `blocks` and every node element that shares an `rdf:nodeID` with one of them, transitively: what
/// must be evaluated together for the blank nodes to be complete.
pub(crate) fn connected(tree: &SyntaxTree, blocks: &[usize]) -> Vec<usize> {
    let Some(index) = tree.xml() else {
        return blocks.to_vec();
    };
    let first = first_element(index);
    let inner: Vec<usize> = blocks
        .iter()
        .filter(|&&b| b >= first)
        .map(|b| b - first)
        .collect();
    index
        .node_id_closure(&inner)
        .into_iter()
        .map(|b| b + first)
        .collect()
}

/// The proposal keys ([`model::rdf::proposal_keys`]) of the node elements `blocks` (block indices): of their
/// `rdf:nodeID`s and of the labels they propose for their blank nodes without one, each sorted, once. Node elements
/// that share none do not decide each other's labels.
pub(crate) fn element_keys(tree: &SyntaxTree, blocks: &[usize]) -> HashMap<usize, Vec<u32>> {
    let mut out: HashMap<usize, Vec<u32>> = HashMap::new();
    let Some(index) = tree.xml() else {
        return out;
    };
    let first = first_element(index);
    let mut elements: Vec<usize> = blocks
        .iter()
        .copied()
        .filter(|&b| b >= first && b - first < index.blocks().len())
        .collect();
    elements.sort_unstable();
    elements.dedup();
    for &b in &elements {
        let keys = out.entry(b).or_default();
        let ids = index.blocks().get(b - first).map(|x| x.node_ids());
        for id in ids.unwrap_or_default() {
            keys.extend(model::rdf::proposal_keys(id));
        }
    }
    if index.error.is_none() {
        // A few node elements at a time, so that their triples do not pile up.
        for part in elements.chunks(256) {
            for t in evaluate_part(tree, index, first, part, false).triples {
                for term in [&t.triple.subject, &t.triple.object] {
                    if let Term::Blank(label) = term {
                        out.entry(t.block)
                            .or_default()
                            .extend(model::rdf::proposal_keys(label));
                    }
                }
            }
        }
    }
    for keys in out.values_mut() {
        keys.sort_unstable();
        keys.dedup();
    }
    out
}

/// The proposal keys of the node elements of `tree` that `index`, the evaluation of the text the mapping made, has
/// triples of, as [`element_keys`] gives them, instead of evaluating these node elements again. The keys of a label
/// do not depend on its number, so the labels of the whole text give the same keys as those of a part. A node element
/// without triples in the index (left out, broken, not valid RDF/XML, or without properties) is not in it, whatever
/// the reason: [`element_keys`] finds its keys.
pub(crate) fn index_keys(
    tree: &SyntaxTree,
    index: &crate::spans::RdfIndex,
) -> HashMap<usize, Vec<u32>> {
    let mut out: HashMap<usize, Vec<u32>> = HashMap::new();
    let Some(xml) = tree.xml() else {
        return out;
    };
    if xml.error.is_some() {
        return out;
    }
    let first = first_element(xml);
    for t in &index.located {
        let Some(element) = t.block.checked_sub(first).and_then(|i| xml.blocks().get(i)) else {
            continue;
        };
        let keys = out.entry(t.block).or_insert_with(|| {
            element
                .node_ids()
                .iter()
                .flat_map(|id| model::rdf::proposal_keys(id))
                .collect()
        });
        for term in [&t.triple.subject, &t.triple.object] {
            if let Term::Blank(label) | Term::Anonymous(label) = term {
                keys.extend(model::rdf::proposal_keys(label));
            }
        }
    }
    for keys in out.values_mut() {
        keys.sort_unstable();
        keys.dedup();
    }
    out
}

/// Evaluates the node elements of an RDF/XML tree, without the blocks `excluded`, and of the others only those in
/// `only` if given. Blocks that do not evaluate yield no triples and are problems.
pub(crate) fn evaluate(tree: &SyntaxTree, excluded: &[usize], only: Option<&[usize]>) -> Evaluated {
    evaluate_on(tree, excluded, only, None)
}

/// Like [`evaluate`], in `parts` parts if given ([`evaluate_parts`]).
fn evaluate_on(
    tree: &SyntaxTree,
    excluded: &[usize],
    only: Option<&[usize]>,
    parts: Option<usize>,
) -> Evaluated {
    let Some((mut out, parts)) = evaluate_parts(tree, excluded, only, false, parts) else {
        return Evaluated::default();
    };
    let mut parts = parts.into_iter();
    let mut part = parts.next().unwrap_or_default();
    // Room for all triples at once: growing step by step would hold the old and the new storage at the same time.
    part.triples
        .reserve_exact(parts.as_slice().iter().map(|p| p.triples.len()).sum());
    for next in parts {
        part.append(next);
    }
    part.label_blanks();
    out.triples = part.triples;
    out.subjects = part.subjects;
    out.problems = part.problems;
    out.labelled = part.labelled;
    out.interner = part.interner;
    out
}

/// The triples of the whole text in Horned-OWL's form for loading ([`model::load_triples`]), in parts with their
/// interners ([`evaluate_parts`]), and the same triples with their places, as [`evaluate`] of the whole text gives
/// them: the span mapping indexes these instead of evaluating the text again. Blocks that do not evaluate yield
/// nothing.
pub(crate) fn evaluate_for_loading(
    tree: &SyntaxTree,
) -> (Vec<(Interner, HornedTriples)>, Evaluated) {
    let Some((mut out, mut parts)) = evaluate_parts(tree, &[], None, true, None) else {
        return (Vec::new(), Evaluated::default());
    };
    label_parts(&mut parts);
    // Room for all triples at once: growing step by step would hold the old and the new storage at the same time.
    out.triples
        .reserve_exact(parts.iter().map(|p| p.triples.len()).sum());
    let mut loading = Vec::with_capacity(parts.len());
    for part in parts {
        // The strings stay those of the part's interner: the index compares them by value.
        let Evaluated {
            triples,
            subjects,
            problems,
            labelled,
            interner,
            loaded,
            ..
        } = part;
        out.triples.extend(triples);
        out.subjects.extend(subjects);
        out.problems.extend(problems);
        out.labelled.extend(labelled);
        loading.push((interner, loaded.unwrap_or_default()));
    }
    (loading, out)
}

/// What [`prepare`] gives, with the node elements evaluated in consecutive parts in text order, before their blank
/// nodes are labelled: `parts` of them if given, else one for a small text and up to one per core for a large one,
/// each on its own thread and with its own interner. A node element depends only on the root element (namespaces,
/// base, language), so the parts are independent. A blank node without `rdf:nodeID` gets the label its node element
/// proposes, unless a label of the text or an earlier node has it ([`crate::triples::BlankLabels`]): the parts are
/// matched afterwards ([`label_parts`]), and only the nodes that do not keep their proposal are renamed. `load`:
/// also in Horned-OWL's form, keeping the triples with their places.
fn evaluate_parts(
    tree: &SyntaxTree,
    excluded: &[usize],
    only: Option<&[usize]>,
    load: bool,
    parts: Option<usize>,
) -> Option<(Evaluated, Vec<Evaluated>)> {
    let (out, index, first, wanted) = prepare(tree, excluded, only)?;
    let parts = parts
        .unwrap_or_else(|| parallel::threads().min(wanted.len().div_ceil(parallel::PARALLEL_CHUNK)))
        .max(1);
    let chunks: Vec<&[usize]> = wanted.chunks(wanted.len().div_ceil(parts).max(1)).collect();
    let evaluated = parallel::map_each(&chunks, parts, |blocks| {
        evaluate_part(tree, index, first, blocks, load)
    });
    Some((out, evaluated))
}

/// What [`evaluate`] starts from: the result with the prefixes, the XML index, the offset of the first node element
/// and the node elements to evaluate. `None` without a well-formed XML index.
fn prepare<'a>(
    tree: &'a SyntaxTree,
    excluded: &[usize],
    only: Option<&[usize]>,
) -> Option<(Evaluated, &'a XmlIndex, usize, Vec<usize>)> {
    let index = tree.xml()?;
    if index.error.is_some() {
        return None;
    }
    let mut out = Evaluated::default();
    let first = first_element(index);
    if first == 1 {
        for (name, namespace) in &index.namespaces {
            out.prefixes.push((name.clone(), namespace.clone()));
            out.prefix_blocks.push(0);
        }
    }
    let mut wanted: Vec<usize> = match only {
        Some(only) => only.to_vec(),
        None => (first..first + index.blocks().len()).collect(),
    };
    wanted.sort_unstable();
    wanted.dedup();
    let repeated = index.blocks_with_repeated_ids();
    wanted.retain(|&b| {
        b >= first
            && b - first < index.blocks().len()
            && !excluded.contains(&b)
            && !repeated.contains(&(b - first))
    });
    Some((out, index, first, wanted))
}

/// The node elements evaluated so far on any thread, by the address of their tree's XML index and their block index:
/// a test counts those of its own tree while other tests evaluate theirs.
#[cfg(test)]
static EVALUATED: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());

/// Evaluates the node elements `blocks` (block indices, sorted); with `load`, converting their triples for loading.
fn evaluate_part(
    tree: &SyntaxTree,
    index: &XmlIndex,
    first: usize,
    blocks: &[usize],
    load: bool,
) -> Evaluated {
    #[cfg(test)]
    EVALUATED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .extend(
            blocks
                .iter()
                .map(|&b| (std::ptr::from_ref(index) as usize, b)),
        );
    // What the evaluation carries from block to block; each block is read from its own part of the text.
    let mut ctx = XmlContext::of_root(index);
    if first != 1 {
        ctx.scope.bindings.clear();
    }
    let mut out = Evaluated {
        keeps_triples: load,
        loaded: load.then(HornedTriples::default),
        interner: if load {
            Interner::for_loading()
        } else {
            Interner::default()
        },
        ..Evaluated::default()
    };
    for &b in blocks {
        let Some(block) = index.blocks().get(b - first) else {
            continue;
        };
        let window = tree.text().window(block.range());
        let mut eval = Evaluator {
            text: &window,
            entities: &index.entities,
            ctx,
            out,
            block: 0,
            item: 0,
            statement: 0..0,
            pending: Pending::default(),
            context_subject: None,
            context_predicate: None,
            problem: false,
        };
        eval.block(b, block.range());
        (ctx, out) = (eval.ctx, eval.out);
    }
    out
}

struct Evaluator<'t> {
    text: &'t Src<'t>,
    entities: &'t HashMap<String, String>,
    ctx: XmlContext,
    out: Evaluated,
    block: usize,
    item: usize,
    /// Where the node element being evaluated stands; the labels of its blank nodes without `rdf:nodeID` come
    /// from its text.
    statement: Range<usize>,
    /// Blank nodes without `rdf:nodeID` so far in the node element.
    pending: Pending,
    /// The IRI subject of the node element and the property being evaluated, for readable labels.
    context_subject: Option<String>,
    context_predicate: Option<String>,
    /// Whether the current block has a part that does not evaluate.
    problem: bool,
}

/// A name resolved against the namespaces in scope.
struct Name<'t> {
    namespace: Ns,
    local: &'t str,
    iri: String,
}

/// The namespaces the evaluation tells apart.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ns {
    Rdf,
    Xml,
    /// No namespace (an unprefixed attribute).
    None,
    Other,
}

impl Name<'_> {
    fn is_rdf(&self, local: &str) -> bool {
        self.namespace == Ns::Rdf && self.local == local
    }

    fn iri(&self) -> String {
        self.iri.clone()
    }
}

impl<'t> Evaluator<'t> {
    fn block(&mut self, b: usize, range: Range<usize>) {
        self.block = b;
        self.item = 0;
        self.problem = false;
        self.statement = range.clone();
        self.pending.clear();
        self.context_subject = None;
        self.context_predicate = None;
        let mark = self.out.triples.len();
        // A block that fails midway may leave its scope behind; the next block starts from the root's.
        let ctx = self.ctx.clone();
        let subject = match parse_element(self.text, range) {
            Ok(element) => self.node_element(&element, true),
            Err(_) => None,
        };
        self.ctx = ctx;
        let mut proposed = false;
        match subject {
            Some(subject) if !self.problem => {
                self.out.subjects.insert(b, subject);
                if !self.pending.is_empty() {
                    // The bindings of the root element hold for every node element alike, the others are in its text.
                    let seed = BlankSeed::of(&self.text[self.statement.clone()], &[]);
                    self.pending.propose(&seed, &mut self.out, b, mark);
                    proposed = true;
                }
            }
            _ => {
                self.out.triples.truncate(mark);
                self.out.problems.push(b);
            }
        }
        self.out.load_from(b, mark, proposed);
    }

    fn fail<T>(&mut self) -> Option<T> {
        self.problem = true;
        None
    }

    fn value(&self, attr: &Attr) -> Option<String> {
        unescape(&self.text[attr.value.clone()], self.entities).ok()
    }

    /// The value of `rdf:ID` or `rdf:nodeID`, which must be an XML name without colon.
    fn name_value(&mut self, attr: &Attr) -> Option<String> {
        match self.value(attr) {
            Some(value) if model::owlapi::is_ncname(&value) => Some(value),
            _ => self.fail(),
        }
    }

    /// Takes the namespace declarations, `xml:base` and `xml:lang` of `e` into the context.
    fn enter(&mut self, e: &Element) -> Option<Saved> {
        self.ctx
            .enter(self.text, &e.attrs, self.entities)
            .or_else(|| self.fail())
    }

    fn leave(&mut self, saved: Saved) {
        self.ctx.leave(saved);
    }

    /// The namespace and local name of `qname`; `element`: whether unprefixed names take the default namespace.
    fn name(&self, qname: &'t str, element: bool) -> Option<Name<'t>> {
        let (namespace, local) = match qname.split_once(':') {
            Some(("xml", local)) => (XML, local),
            Some((prefix, local)) => (self.ctx.scope.namespace(prefix)?, local),
            None if element => (self.ctx.scope.namespace("").unwrap_or_default(), qname),
            None => ("", qname),
        };
        let kind = match namespace {
            RDF => Ns::Rdf,
            XML => Ns::Xml,
            "" => Ns::None,
            _ => Ns::Other,
        };
        Some(Name {
            namespace: kind,
            local,
            iri: format!("{namespace}{local}"),
        })
    }

    fn resolve(&self, reference: &str) -> Option<String> {
        self.ctx.resolve(reference)
    }

    /// A blank node without `rdf:nodeID`; it gets the label its node element proposes ([`BlankSeed::label`]).
    fn fresh_blank(&mut self) -> Term {
        self.pending.fresh(
            self.context_subject.as_deref().map(Arc::from),
            self.context_predicate.as_deref().map(Arc::from),
        )
    }

    fn iri_term(&mut self, iri: &str) -> Term {
        Term::Iri(self.out.interner.intern(iri))
    }

    /// The blank node `rdf:nodeID="id"`: its label names it in the whole document, as it is.
    fn node_id(&mut self, id: &str) -> Term {
        let label = self.out.interner.intern(id);
        self.out.labelled.insert(Arc::clone(&label));
        Term::Blank(label)
    }

    fn push(
        &mut self,
        subject: Term,
        predicate: &str,
        object: Term,
        predicate_range: Range<usize>,
        object_range: Range<usize>,
    ) {
        let predicate = self.out.interner.intern(predicate);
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

    fn literal(&self, value: String, datatype: Option<String>) -> Literal {
        match (datatype, &self.ctx.lang) {
            (Some(datatype), _) => Literal::typed(value, datatype),
            (None, Some(lang)) => Literal::with_language(value, lang),
            (None, None) => Literal::simple(value),
        }
    }

    /// A node element: its subject, the triples of its type, property attributes and property elements.
    fn node_element(&mut self, e: &Element, top: bool) -> Option<Term> {
        let saved = self.enter(e)?;
        let subject = self.node_body(e, top);
        self.leave(saved);
        subject
    }

    fn node_body(&mut self, e: &Element, top: bool) -> Option<Term> {
        let text = self.text;
        let Some(name) = self.name(&text[e.name.clone()], true) else {
            return self.fail();
        };
        if name.namespace == Ns::Rdf
            && matches!(
                name.local,
                "RDF"
                    | "ID"
                    | "about"
                    | "bagID"
                    | "parseType"
                    | "resource"
                    | "nodeID"
                    | "li"
                    | "aboutEach"
                    | "aboutEachPrefix"
                    | "datatype"
            )
        {
            return self.fail();
        }
        let type_iri = (!name.is_rdf("Description")).then(|| name.iri());
        let mut subject = None;
        let mut properties: Vec<(String, &Attr, bool)> = Vec::new();
        for attr in &e.attrs {
            let qname = &text[attr.name.clone()];
            if qname == "xmlns" || qname.starts_with("xmlns:") {
                continue;
            }
            let Some(attr_name) = self.name(qname, false) else {
                return self.fail();
            };
            if attr_name.namespace == Ns::Xml {
                continue;
            }
            if attr_name.namespace == Ns::Rdf {
                // At most one of `rdf:about`, `rdf:ID` and `rdf:nodeID` names the subject.
                if matches!(attr_name.local, "about" | "ID" | "nodeID") && subject.is_some() {
                    return self.fail();
                }
                match attr_name.local {
                    "about" => {
                        let value = self.value(attr)?;
                        subject = Some(self.iri_term(&self.resolve(&value)?));
                        continue;
                    }
                    "ID" => {
                        let value = self.name_value(attr)?;
                        subject = Some(self.iri_term(&self.resolve(&format!("#{value}"))?));
                        continue;
                    }
                    "nodeID" => {
                        let value = self.name_value(attr)?;
                        subject = Some(self.node_id(&value));
                        continue;
                    }
                    "type" => {
                        properties.push((RDF_TYPE.to_owned(), attr, true));
                        continue;
                    }
                    "resource" | "parseType" | "datatype" | "li" | "bagID" | "aboutEach"
                    | "aboutEachPrefix" | "RDF" | "Description" => return self.fail(),
                    _ => {}
                }
            }
            if attr_name.namespace == Ns::None {
                // Unqualified attributes are not RDF/XML.
                return self.fail();
            }
            properties.push((attr_name.iri(), attr, false));
        }
        let subject = match subject {
            Some(subject) => subject,
            None => self.fresh_blank(),
        };
        if top {
            self.item = 0;
            if let Term::Iri(iri) = &subject {
                self.context_subject = Some(iri.to_string());
            }
        }
        if let Some(type_iri) = type_iri {
            let object = self.iri_term(&type_iri);
            self.push(
                subject.clone(),
                RDF_TYPE,
                object,
                e.name.clone(),
                e.name.clone(),
            );
        }
        self.property_attributes(&subject, &properties)?;
        if e.has_text(text) {
            return self.fail();
        }
        let mut li = 0;
        for (k, child) in e.children().enumerate() {
            if top {
                self.item = k;
            }
            self.property_element(&subject, child, &mut li)?;
        }
        Some(subject)
    }

    /// The triples of property attributes on `subject`: literals, or IRIs for `rdf:type`.
    fn property_attributes(
        &mut self,
        subject: &Term,
        properties: &[(String, &Attr, bool)],
    ) -> Option<()> {
        for (predicate, attr, is_type) in properties {
            let value = self.value(attr)?;
            let object = if *is_type {
                self.iri_term(&self.resolve(&value)?)
            } else {
                Term::literal(self.literal(value, None))
            };
            self.push(
                subject.clone(),
                predicate,
                object,
                attr.range.clone(),
                attr.range.clone(),
            );
        }
        Some(())
    }

    fn property_element(&mut self, subject: &Term, e: &Element, li: &mut usize) -> Option<()> {
        let saved = self.enter(e)?;
        let result = self.property_body(subject, e, li);
        self.leave(saved);
        result
    }

    fn property_body(&mut self, subject: &Term, e: &Element, li: &mut usize) -> Option<()> {
        let text = self.text;
        let Some(name) = self.name(&text[e.name.clone()], true) else {
            return self.fail();
        };
        let predicate = if name.is_rdf("li") {
            *li += 1;
            format!("{RDF}_{li}")
        } else {
            name.iri()
        };
        self.context_predicate = Some(predicate.clone());
        if name.namespace == Ns::Rdf
            && matches!(
                name.local,
                "Description"
                    | "RDF"
                    | "ID"
                    | "about"
                    | "bagID"
                    | "parseType"
                    | "resource"
                    | "nodeID"
                    | "aboutEach"
                    | "aboutEachPrefix"
                    | "datatype"
            )
        {
            return self.fail();
        }
        let mut parse_type = None;
        let mut resource = None;
        let mut node_id = None;
        let mut datatype = None;
        let mut id = None;
        let mut properties: Vec<(String, &Attr, bool)> = Vec::new();
        for attr in &e.attrs {
            let qname = &text[attr.name.clone()];
            if qname == "xmlns" || qname.starts_with("xmlns:") {
                continue;
            }
            let Some(attr_name) = self.name(qname, false) else {
                return self.fail();
            };
            if attr_name.namespace == Ns::Xml {
                continue;
            }
            if attr_name.namespace == Ns::Rdf {
                match attr_name.local {
                    "parseType" => {
                        parse_type = Some(self.value(attr)?);
                        continue;
                    }
                    "resource" => {
                        resource = Some(self.value(attr)?);
                        continue;
                    }
                    "nodeID" => {
                        node_id = Some(self.name_value(attr)?);
                        continue;
                    }
                    "datatype" => {
                        datatype = Some(self.value(attr)?);
                        continue;
                    }
                    "type" => {
                        properties.push((RDF_TYPE.to_owned(), attr, true));
                        continue;
                    }
                    "ID" => {
                        id = Some(self.name_value(attr)?);
                        continue;
                    }
                    "about" | "li" | "bagID" | "aboutEach" | "aboutEachPrefix" | "RDF"
                    | "Description" => return self.fail(),
                    _ => {}
                }
            }
            if attr_name.namespace == Ns::None {
                return self.fail();
            }
            properties.push((attr_name.iri(), attr, false));
        }
        let name_range = e.name.clone();
        let range = e.range.clone();
        let object = match parse_type.as_deref() {
            Some("Resource") => {
                if resource.is_some()
                    || node_id.is_some()
                    || datatype.is_some()
                    || !properties.is_empty()
                {
                    return self.fail();
                }
                let object = self.fresh_blank();
                if e.has_text(text) {
                    return self.fail();
                }
                let mut inner = 0;
                for child in e.children() {
                    self.property_element(&object, child, &mut inner)?;
                }
                object
            }
            Some("Collection") => {
                if resource.is_some()
                    || node_id.is_some()
                    || datatype.is_some()
                    || !properties.is_empty()
                {
                    return self.fail();
                }
                if e.has_text(text) {
                    return self.fail();
                }
                let mut items = Vec::new();
                for child in e.children() {
                    let term = self.node_element(child, false)?;
                    items.push((term, child.range.clone()));
                }
                self.context_predicate = Some(predicate.clone());
                let cells: Vec<Term> = items.iter().map(|_| self.fresh_blank()).collect();
                let nil = self.iri_term(RDF_NIL);
                for (i, (term, item_range)) in items.into_iter().enumerate() {
                    let rest = cells.get(i + 1).cloned().unwrap_or_else(|| nil.clone());
                    self.push(
                        cells[i].clone(),
                        RDF_FIRST,
                        term,
                        item_range.clone(),
                        item_range.clone(),
                    );
                    self.push(
                        cells[i].clone(),
                        RDF_REST,
                        rest,
                        item_range.clone(),
                        item_range,
                    );
                }
                cells.into_iter().next().unwrap_or(nil)
            }
            Some(_) => {
                // `Literal`, and every other value, as RDF/XML says.
                if resource.is_some()
                    || node_id.is_some()
                    || datatype.is_some()
                    || !properties.is_empty()
                {
                    return self.fail();
                }
                let value = self.xml_literal(e)?;
                Term::literal(Literal::typed(value, RDF_XML_LITERAL))
            }
            None => {
                let children: Vec<&Element> = e.children().collect();
                match children.as_slice() {
                    [child] => {
                        if resource.is_some()
                            || node_id.is_some()
                            || datatype.is_some()
                            || !properties.is_empty()
                            || e.has_text(text)
                        {
                            return self.fail();
                        }
                        self.node_element(child, false)?
                    }
                    [] if resource.is_some() || node_id.is_some() || !properties.is_empty() => {
                        if datatype.is_some() || e.has_text(text) {
                            return self.fail();
                        }
                        let object = match (resource, node_id) {
                            (Some(_), Some(_)) => return self.fail(),
                            (Some(resource), None) => self.iri_term(&self.resolve(&resource)?),
                            (None, Some(id)) => self.node_id(&id),
                            (None, None) => self.fresh_blank(),
                        };
                        self.property_attributes(&object, &properties)?;
                        object
                    }
                    [] => {
                        let value = match e.text_value(text, self.entities) {
                            Ok(value) => value,
                            Err(_) => return self.fail(),
                        };
                        let datatype = match datatype {
                            Some(datatype) => Some(self.resolve(&datatype)?),
                            None => None,
                        };
                        Term::literal(self.literal(value, datatype))
                    }
                    _ => return self.fail(),
                }
            }
        };
        let Some(id) = id else {
            self.push(subject.clone(), &predicate, object, name_range, range);
            return Some(());
        };
        // `rdf:ID` reifies the statement (RDF/XML, section 7.3).
        let statement = self.iri_term(&self.resolve(&format!("#{id}"))?);
        let reified = [
            (RDF_TYPE, self.iri_term(RDF_STATEMENT)),
            (RDF_SUBJECT, subject.clone()),
            (RDF_PREDICATE, self.iri_term(&predicate)),
            (RDF_OBJECT, object.clone()),
        ];
        self.push(
            subject.clone(),
            &predicate,
            object,
            name_range.clone(),
            range.clone(),
        );
        for (property, value) in reified {
            self.push(
                statement.clone(),
                property,
                value,
                name_range.clone(),
                range.clone(),
            );
        }
        Some(())
    }

    /// The value of an XML literal, as oxrdfxml writes it: the content with its markup, the namespaces in scope
    /// declared on its top-level elements, text escaped again, comments dropped.
    fn xml_literal(&mut self, e: &Element) -> Option<String> {
        let mut out = String::new();
        for item in &e.items {
            self.xml_item(item, true, &mut out)?;
        }
        Some(out)
    }

    fn xml_item(&mut self, item: &Item, top: bool, out: &mut String) -> Option<()> {
        let text = self.text;
        match item {
            Item::Text(r) => {
                let value = char_data(&text[r.clone()], self.entities).ok()?;
                out.push_str(&quick_xml::escape::escape(&value));
            }
            Item::CData(r) => out.push_str(&quick_xml::escape::escape(
                normalize_line_ends(&text[r.clone()]).as_ref(),
            )),
            Item::Other(_) => {}
            Item::Element(child) => {
                let mark = self.ctx.scope.bindings.len();
                if self
                    .ctx
                    .scope
                    .push(text, &child.attrs, self.entities)
                    .is_err()
                {
                    return self.fail();
                }
                let name = &text[child.name.clone()];
                out.push('<');
                out.push_str(name);
                // Values are written anew, escaped for the double quotes they get.
                for attr in &child.attrs {
                    let Ok(value) = unescape(&text[attr.value.clone()], self.entities) else {
                        return self.fail();
                    };
                    push_attribute(out, &text[attr.name.clone()], &value);
                }
                if top {
                    // The namespaces in scope, unless the element declares them itself.
                    let bindings = &self.ctx.scope.bindings;
                    for (i, (prefix, namespace)) in bindings.iter().enumerate() {
                        let key = if prefix.is_empty() {
                            "xmlns".to_owned()
                        } else {
                            format!("xmlns:{prefix}")
                        };
                        if bindings[i + 1..].iter().any(|(p, _)| p == prefix)
                            || namespace.is_empty()
                            || child.attrs.iter().any(|a| text[a.name.clone()] == *key)
                        {
                            continue;
                        }
                        push_attribute(out, &key, namespace);
                    }
                }
                out.push('>');
                for inner in &child.items {
                    self.xml_item(inner, false, out)?;
                }
                out.push_str("</");
                out.push_str(name);
                out.push('>');
                self.ctx.scope.bindings.truncate(mark);
            }
        }
        Some(())
    }
}

/// Writes ` key="value"`, `value` escaped as the strict reader escapes the attributes of an XML literal.
fn push_attribute(out: &mut String, key: &str, value: &str) {
    out.push(' ');
    out.push_str(key);
    out.push_str("=\"");
    out.push_str(&quick_xml::escape::escape(value));
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SyntaxLanguage, parse};

    const HEAD: &str = "<rdf:RDF xmlns=\"http://e/o#\" xml:base=\"http://e/o\" \
        xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
        xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\" xmlns:owl=\"http://www.w3.org/2002/07/owl#\" \
        xmlns:ex=\"http://e/x#\">\n";

    fn triples(body: &str) -> Vec<Triple> {
        let text = format!("{HEAD}{body}\n</rdf:RDF>\n");
        let tree = parse(SyntaxLanguage::RdfXml, text).unwrap();
        assert!(tree.errors().is_empty());
        let evaluated = evaluate(&tree, &[], None);
        assert!(evaluated.problems.is_empty(), "{body}");
        evaluated.triples.into_iter().map(|t| t.triple).collect()
    }

    fn iri(s: &str) -> Term {
        Term::iri(s.to_owned())
    }

    #[test]
    fn base_lang_and_entities() {
        let ts = triples(
            "<owl:Class rdf:about=\"#A\" xml:lang=\"de\"><rdfs:label>a</rdfs:label>\
             <rdfs:label xml:lang=\"\">b</rdfs:label><rdfs:seeAlso rdf:resource=\"B\" xml:base=\"http://f/\"/>\
             </owl:Class>",
        );
        assert_eq!(ts[0].subject, iri("http://e/o#A"));
        assert_eq!(ts[0].object, iri("http://www.w3.org/2002/07/owl#Class"));
        assert_eq!(
            ts[1].object,
            Term::literal(Literal::with_language("a", "de"))
        );
        assert_eq!(ts[2].object, Term::literal(Literal::simple("b")));
        assert_eq!(ts[3].object, iri("http://f/B"));
    }

    #[test]
    fn parse_types_li_and_property_attributes() {
        let ts = triples(
            "<rdf:Description rdf:ID=\"s\" ex:p=\"v\">\
             <ex:r rdf:parseType=\"Resource\"><ex:q>1</ex:q></ex:r>\
             <ex:c rdf:parseType=\"Collection\"><rdf:Description rdf:about=\"#a\"/></ex:c>\
             <ex:e rdf:parseType=\"Collection\"/>\
             <rdf:li>x</rdf:li><rdf:li>y</rdf:li>\
             <ex:n ex:k=\"w\"/>\
             <ex:l rdf:parseType=\"Literal\"><b>t&amp;</b></ex:l>\
             </rdf:Description>",
        );
        let preds: Vec<&str> = ts.iter().map(|t| t.predicate.as_ref()).collect();
        assert_eq!(
            preds,
            vec![
                "http://e/x#p",
                "http://e/x#q",
                "http://e/x#r",
                RDF_FIRST,
                RDF_REST,
                "http://e/x#c",
                "http://e/x#e",
                &format!("{RDF}_1"),
                &format!("{RDF}_2"),
                "http://e/x#k",
                "http://e/x#n",
                "http://e/x#l",
            ]
        );
        assert_eq!(ts[0].subject, iri("http://e/o#s"));
        assert_eq!(ts[6].object, iri(RDF_NIL));
        assert_eq!(
            ts[11].object,
            Term::literal(Literal::typed(
                "<b xmlns=\"http://e/o#\" xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
                 xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\" \
                 xmlns:owl=\"http://www.w3.org/2002/07/owl#\" xmlns:ex=\"http://e/x#\">t&amp;</b>",
                RDF_XML_LITERAL
            ))
        );
    }

    #[test]
    fn items_are_property_elements() {
        let text = format!(
            "{HEAD}<owl:Class rdf:about=\"#A\"><rdfs:subClassOf><owl:Restriction>\
             <owl:onProperty rdf:resource=\"#p\"/></owl:Restriction></rdfs:subClassOf>\
             <rdfs:label>a</rdfs:label></owl:Class>\n</rdf:RDF>"
        );
        let tree = parse(SyntaxLanguage::RdfXml, text.clone()).unwrap();
        let items: Vec<(usize, usize, &str)> = evaluate(&tree, &[], None)
            .triples
            .iter()
            .map(|t| (t.block, t.item, &text[t.predicate.clone()]))
            .collect();
        assert_eq!(
            items,
            vec![
                (1, 0, "owl:Class"),
                (1, 0, "owl:Restriction"),
                (1, 0, "owl:onProperty"),
                (1, 0, "rdfs:subClassOf"),
                (1, 1, "rdfs:label"),
            ]
        );
    }

    #[test]
    fn unknown_constructs_make_the_block_a_problem() {
        let text = format!(
            "{HEAD}<owl:Class rdf:about=\"#A\"><rdfs:label rdf:aboutEach=\"r\">a</rdfs:label></owl:Class>\n\
             <owl:Class rdf:about=\"#B\" undeclared=\"x\"/>\n<owl:Class rdf:about=\"#C\"/>\n</rdf:RDF>"
        );
        let tree = parse(SyntaxLanguage::RdfXml, text).unwrap();
        let evaluated = evaluate(&tree, &[], None);
        assert_eq!(evaluated.problems, vec![1, 2]);
        assert_eq!(evaluated.triples.len(), 1);
    }

    #[test]
    fn rdf_xml_li_and_reification_match_reference_parser() {
        let text = format!(
            "{HEAD}<rdf:Bag rdf:about=\"#bag\"><rdf:li>x</rdf:li><rdf:li rdf:resource=\"#y\"/>\
             <rdf:li rdf:parseType=\"Resource\"><rdf:li>z</rdf:li></rdf:li></rdf:Bag>\n\
             <owl:Class rdf:about=\"#A\"><rdfs:label rdf:ID=\"r1\">a</rdfs:label>\
             <rdfs:subClassOf rdf:ID=\"r2\" rdf:resource=\"#B\"/>\
             <rdfs:subClassOf rdf:ID=\"r3\"><owl:Restriction><owl:onProperty rdf:resource=\"#p\"/>\
             <owl:someValuesFrom rdf:resource=\"#B\"/></owl:Restriction></rdfs:subClassOf>\
             <ex:c rdf:ID=\"r4\" rdf:parseType=\"Collection\"><rdf:Description rdf:about=\"#a\"/></ex:c>\
             <ex:l rdf:ID=\"r5\" rdf:parseType=\"Literal\"><b>t</b></ex:l>\
             <ex:n rdf:ID=\"r6\" ex:k=\"w\"/>\
             <ex:d rdf:ID=\"r7\" rdf:parseType=\"Resource\">\
             <ex:q xml:base=\"http://f/\" rdf:ID=\"r8\">1</ex:q></ex:d>\
             </owl:Class>\n</rdf:RDF>\n"
        );
        let tree = parse(SyntaxLanguage::RdfXml, text.clone()).unwrap();
        let evaluated = evaluate(&tree, &[], None);
        assert!(evaluated.problems.is_empty(), "{:?}", evaluated.problems);
        let ours: Vec<Triple> = evaluated.triples.into_iter().map(|t| t.triple).collect();
        let theirs = reference(text.as_bytes());
        assert_eq!(ours.len(), theirs.len());
        let mut a = model::rdf::triple_keys(&ours);
        let mut b = model::rdf::triple_keys(&theirs);
        a.sort_unstable();
        b.sort_unstable();
        assert!(a == b, "{ours:#?}\n{theirs:#?}");
        // The statement IRI is resolved against the base of the property element.
        assert!(ours.iter().any(|t| t.subject == iri("http://f/#r8")));
    }

    /// The triples of oxrdfxml as [`Triple`]s, blank nodes labelled by oxrdfxml.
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
        oxrdfxml::RdfXmlParser::new()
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

    fn matches_reference(entry: &testkit::Entry) {
        let bytes = entry.read();
        let tree = parse(
            SyntaxLanguage::RdfXml,
            String::from_utf8(bytes.clone()).unwrap(),
        )
        .unwrap();
        assert!(tree.errors().is_empty(), "{entry}: {:?}", tree.errors());
        let evaluated = evaluate(&tree, &[], None);
        assert!(
            evaluated.problems.is_empty(),
            "{entry}: {:?}",
            evaluated.problems
        );
        let ours: Vec<Triple> = evaluated.triples.into_iter().map(|t| t.triple).collect();
        let theirs = reference(&bytes);
        let mut a = model::rdf::triple_keys(&ours);
        let mut b = model::rdf::triple_keys(&theirs);
        a.sort_unstable();
        b.sort_unstable();
        assert_eq!(ours.len(), theirs.len(), "{entry}: number of triples");
        assert!(a == b, "{entry}: triples differ from oxrdfxml");
    }

    #[test]
    fn rdf_xml_triples_match_reference_parser() {
        let entries: Vec<testkit::Entry> = testkit::manifest()
            .into_iter()
            .filter(|e| {
                e.format == "rdfxml"
                    && e.expect == testkit::Expect::Ok
                    && e.group == testkit::Group::Small
                    && !e.is_copy()
            })
            .collect();
        testkit::require_present(&entries);
        assert!(entries.len() >= 8);
        for entry in entries {
            matches_reference(&entry);
        }
    }

    /// The same on the large files (GO, about 160 MB); slow, run with `--ignored`.
    #[test]
    #[ignore = "large corpus (GO), slow; nightly"]
    fn rdf_xml_triples_match_reference_parser_large() {
        let entries: Vec<testkit::Entry> = testkit::manifest()
            .into_iter()
            .filter(|e| e.format == "rdfxml" && e.group == testkit::Group::Large)
            .collect();
        testkit::require_present(&entries);
        for entry in entries {
            matches_reference(&entry);
        }
    }

    /// Two `owl:Axiom` elements of different statements whose proposals are equal (`anon-1fc41221`).
    const COLLIDING: [&str; 2] = [
        "<owl:Axiom>
        <owl:annotatedSource rdf:resource=\"http://purl.obolibrary.org/obo/GO_0072069\"/>
        <owl:annotatedProperty rdf:resource=\"http://www.geneontology.org/formats/oboInOwl#hasExactSynonym\"/>
        <owl:annotatedTarget>distal convoluted tubule cell differentiation</owl:annotatedTarget>
        <oboInOwl:hasDbXref>GOC:mtg_kidney_jan10</oboInOwl:hasDbXref>
    </owl:Axiom>",
        "<owl:Axiom>
        <owl:annotatedSource rdf:resource=\"http://purl.obolibrary.org/obo/GO_1905909\"/>
        <owl:annotatedProperty rdf:resource=\"http://www.geneontology.org/formats/oboInOwl#hasExactSynonym\"/>
        <owl:annotatedTarget>regulation of nematode entry into dormancy</owl:annotatedTarget>
        <oboInOwl:hasDbXref>GOC:TermGenie</oboInOwl:hasDbXref>
    </owl:Axiom>",
    ];

    /// The statements the two axioms of [`COLLIDING`] annotate, with the declarations they need.
    const ANNOTATED: &str = "<owl:AnnotationProperty rdf:about=\"http://www.geneontology.org/formats/oboInOwl#hasExactSynonym\"/>
<owl:AnnotationProperty rdf:about=\"http://www.geneontology.org/formats/oboInOwl#hasDbXref\"/>
<owl:Class rdf:about=\"http://purl.obolibrary.org/obo/GO_0072069\">
    <oboInOwl:hasExactSynonym>distal convoluted tubule cell differentiation</oboInOwl:hasExactSynonym>
</owl:Class>
<owl:Class rdf:about=\"http://purl.obolibrary.org/obo/GO_1905909\">
    <oboInOwl:hasExactSynonym>regulation of nematode entry into dormancy</oboInOwl:hasExactSynonym>
</owl:Class>
";

    /// A node element with an anonymous individual, and the declarations it needs.
    const WITH_INDIVIDUAL: &str = "<rdf:Description rdf:about=\"http://e/i\"><p><rdf:Description>\
                                   <rdf:type rdf:resource=\"http://e/A\"/></rdf:Description></p></rdf:Description>";
    const DECLARED: &str =
        "<owl:ObjectProperty rdf:about=\"http://e/o#p\"/>\n<owl:Class rdf:about=\"http://e/A\"/>\n";

    fn document(body: &str) -> String {
        let head = HEAD.replacen(
            "xmlns:ex=",
            "xmlns:oboInOwl=\"http://www.geneontology.org/formats/oboInOwl#\" xmlns:ex=",
            1,
        );
        format!("{head}{ANNOTATED}{DECLARED}{body}\n</rdf:RDF>\n")
    }

    /// The labels of the blank nodes without `rdf:nodeID`, with their node element, in text order.
    fn generated(text: &str) -> Vec<(usize, String)> {
        let tree = parse(SyntaxLanguage::RdfXml, text).unwrap();
        let evaluated = evaluate(&tree, &[], None);
        assert!(evaluated.problems.is_empty(), "{:?}", evaluated.problems);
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

    /// The triples of `text` are those of oxrdfxml, and loading from them gives the components Horned-OWL reads from
    /// the text.
    fn reads_like_the_reference(text: &str) {
        let tree = parse(SyntaxLanguage::RdfXml, text).unwrap();
        let ours: Vec<Triple> = evaluate(&tree, &[], None)
            .triples
            .into_iter()
            .map(|t| t.triple)
            .collect();
        let theirs = reference(text.as_bytes());
        let mut a = model::rdf::triple_keys(&ours);
        let mut b = model::rdf::triple_keys(&theirs);
        a.sort_unstable();
        b.sort_unstable();
        assert!(a == b, "triples differ from oxrdfxml");
        let loaded = model::load_triples(
            model::Format::RdfXml,
            evaluate_for_loading(&tree).0,
            &[],
            model::FileState::of(text.as_bytes()),
        )
        .unwrap();
        let reference = model::load(
            text.as_bytes(),
            &model::LoadOptions {
                format: Some(model::Format::RdfXml),
                ..model::LoadOptions::default()
            },
        )
        .unwrap();
        let normalized = |components: &[Arc<model::Comp>]| {
            let mut out: Vec<String> =
                model::rdf::with_canonical_anonymous_names(components.iter().map(|c| &**c))
                    .iter()
                    .map(|c| format!("{c:?}"))
                    .collect();
            out.sort_unstable();
            out
        };
        assert_eq!(
            normalized(&loaded.components),
            normalized(&reference.components)
        );
    }

    /// Two node elements whose statements differ but propose the same label keep their blank nodes apart: the later
    /// one gets the label numbered.
    #[test]
    fn colliding_generated_labels_stay_apart() {
        let text = document(&format!("{}\n{}", COLLIDING[0], COLLIDING[1]));
        let labels: Vec<String> = generated(&text).into_iter().map(|(_, l)| l).collect();
        assert_eq!(labels, ["anon-1fc41221", "anon-1fc41221-2"]);
        reads_like_the_reference(&text);
    }

    /// Equal node elements state what each states alone, as in RDF: two anonymous individuals.
    #[test]
    fn equal_statements_name_their_blank_nodes_apart() {
        let text = document(&format!("{WITH_INDIVIDUAL}\n{WITH_INDIVIDUAL}"));
        let labels = generated(&text);
        assert_eq!(labels.len(), 2, "{labels:?}");
        assert_eq!(labels[1].1, format!("{}-2", labels[0].1));
        reads_like_the_reference(&text);
    }

    /// An `rdf:nodeID` equal to a proposal keeps its label; the node without one gets the numbered form.
    #[test]
    fn text_label_wins_over_an_equal_proposal() {
        let proposal = generated(&document(WITH_INDIVIDUAL)).remove(0).1;
        let labelled = format!(
            "<rdf:Description rdf:nodeID=\"{proposal}\"><rdf:type rdf:resource=\"http://e/A\"/></rdf:Description>"
        );
        let text = document(&format!("{WITH_INDIVIDUAL}\n{labelled}"));
        let labels: Vec<String> = generated(&text).into_iter().map(|(_, l)| l).collect();
        assert_eq!(labels, [format!("{proposal}-2")]);
        reads_like_the_reference(&text);
    }

    /// Numbering skips the numbered forms the text uses as `rdf:nodeID`.
    #[test]
    fn numbering_skips_labels_the_text_uses() {
        let proposal = generated(&document(WITH_INDIVIDUAL)).remove(0).1;
        let labelled = format!(
            "<rdf:Description rdf:nodeID=\"{proposal}-2\"><rdf:type rdf:resource=\"http://e/A\"/></rdf:Description>"
        );
        let text = document(&format!("{labelled}\n{WITH_INDIVIDUAL}\n{WITH_INDIVIDUAL}"));
        let labels: Vec<String> = generated(&text).into_iter().map(|(_, l)| l).collect();
        assert_eq!(labels, [proposal.clone(), format!("{proposal}-3")]);
        reads_like_the_reference(&text);
    }

    /// Loading in parts on several threads matches the parts afterwards: equal and colliding node elements in
    /// different parts keep their blank nodes apart, as in one part.
    #[test]
    fn loading_in_parts_names_equal_node_elements_apart() {
        let filler: String = (0..2 * crate::parallel::PARALLEL_CHUNK + 10)
            .map(|i| format!("<owl:Class rdf:about=\"http://e/C{i}\"/>\n"))
            .collect();
        let text = document(&format!(
            "{}\n{WITH_INDIVIDUAL}\n{filler}{}\n{WITH_INDIVIDUAL}",
            COLLIDING[0], COLLIDING[1]
        ));
        let tree = parse(SyntaxLanguage::RdfXml, text.clone()).unwrap();
        if std::thread::available_parallelism().map_or(1, |n| n.get()) > 1 {
            assert!(evaluate_for_loading(&tree).0.len() > 1, "one part");
        }
        reads_like_the_reference(&text);
    }

    /// Opening evaluates each node element with triples once, in parts on several threads, for loading, the span
    /// mapping and the facts together; only the node elements the mapping has no triples of are evaluated again for
    /// their facts.
    #[test]
    fn opening_rdf_xml_evaluates_each_node_element_once() {
        let filler: String = (0..2 * crate::parallel::PARALLEL_CHUNK + 10)
            .map(|i| format!("<owl:Class rdf:about=\"http://e/C{i}\"/>\n"))
            .collect();
        let body = format!(
            "{}\n{WITH_INDIVIDUAL}\n{filler}{}\n<rdf:Description rdf:nodeID=\"anon-1fc41221-2\"/>\n\
             <owl:Class rdf:ID=\"Dup\"/>\n\
             <owl:Class rdf:ID=\"Dup\"><rdfs:subClassOf><owl:Restriction/></rdfs:subClassOf></owl:Class>",
            COLLIDING[0], COLLIDING[1]
        );
        // Only what comes after: a tree freed earlier may have had the same address.
        let before = EVALUATED.lock().unwrap().len();
        let (parsed, source) =
            crate::read_tolerant(SyntaxLanguage::RdfXml, document(&body), &[]).unwrap();
        let tree = source.tree();
        let xml = tree.xml().unwrap();
        let this = std::ptr::from_ref(xml) as usize;
        let evaluated: Vec<usize> = EVALUATED.lock().unwrap()[before..]
            .iter()
            .filter(|(index, _)| *index == this)
            .map(|&(_, b)| b)
            .collect();
        let first = first_element(xml);
        let with_triples: std::collections::HashSet<usize> = evaluate(tree, &[], None)
            .triples
            .iter()
            .map(|t| t.block)
            .collect();
        let mut times: HashMap<usize, usize> = HashMap::new();
        for b in evaluated {
            *times.entry(b).or_default() += 1;
        }
        for b in first..first + xml.blocks().len() {
            let n = times.get(&b).copied().unwrap_or(0);
            if with_triples.contains(&b) {
                assert_eq!(n, 1, "node element {b}");
            } else {
                assert!((1..=2).contains(&n), "node element {b}: {n} times");
            }
        }
        assert_eq!(source.broken().len(), 1);
        let fresh = crate::LoadedSource::new(tree.clone(), &parsed.components);
        assert!(
            fresh.map() == source.map(),
            "the mapping differs from a fresh one"
        );
        source
            .into_source_text(&parsed.components, |_| None)
            .check_facts()
            .unwrap();
    }

    /// Evaluating for the index in parts on several threads gives what one part gives: triples with their blank
    /// node labels, subjects, problems and labels; for the whole text and for some node elements.
    #[test]
    fn evaluating_in_parts_equals_evaluating_in_one() {
        let shared = "<rdf:Description rdf:nodeID=\"n\"><ex:p rdf:resource=\"#C\"/></rdf:Description>\n\
            <owl:NamedIndividual rdf:about=\"#i\"><ex:q rdf:nodeID=\"n\"/></owl:NamedIndividual>\n";
        let broken = "<owl:Class rdf:about=\"undefined:x\" rdf:resource=\"#y\"/>\n";
        let mut body = String::new();
        for i in 0..12 {
            body.push_str(COLLIDING[i % 2]);
            body.push('\n');
            body.push_str(WITH_INDIVIDUAL);
            body.push('\n');
            body.push_str(&format!("<owl:Class rdf:about=\"http://e/é😀{i}\"/>\n"));
            if i % 5 == 0 {
                body.push_str(shared);
                body.push_str(broken);
            }
        }
        let text = document(&body).replace('\n', "\r\n");
        let tree = parse(SyntaxLanguage::RdfXml, text).unwrap();
        let blocks = tree.xml().unwrap().blocks().len();
        let some: Vec<usize> = (1..=blocks).step_by(3).collect();
        for only in [None, Some(some.as_slice())] {
            let one = evaluate_on(&tree, &[], only, Some(1));
            assert!(!one.triples.is_empty());
            for parts in [2, 5, blocks] {
                let many = evaluate_on(&tree, &[], only, Some(parts));
                assert_eq!(many.triples, one.triples, "{parts} parts");
                assert_eq!(many.subjects, one.subjects, "{parts} parts");
                assert_eq!(many.problems, one.problems, "{parts} parts");
                assert_eq!(many.labelled, one.labelled, "{parts} parts");
            }
        }
    }

    /// The proposal keys from the index of the mapping are those found by evaluating each node element again, for
    /// texts with copies of node elements (numbered labels), `rdf:nodeID`s and an element that does not evaluate.
    #[test]
    fn keys_from_the_mapping_index_equal_evaluating_again() {
        let element = "<owl:Class rdf:about=\"#A\"><rdfs:subClassOf><owl:Restriction>\
            <owl:onProperty rdf:resource=\"#p\"/><owl:someValuesFrom rdf:resource=\"#B\"/>\
            </owl:Restriction></rdfs:subClassOf></owl:Class>\n";
        let shared = "<rdf:Description rdf:nodeID=\"n\"><ex:p rdf:resource=\"#C\"/></rdf:Description>\n\
            <owl:NamedIndividual rdf:about=\"#i\"><ex:q rdf:nodeID=\"n\"/></owl:NamedIndividual>\n";
        let broken = "<owl:Class rdf:about=\"undefined:x\" rdf:resource=\"#y\"/>\n";
        // A repeated `rdf:ID` is a syntax error of the second element: the index leaves it out.
        let repeated = "<owl:Class rdf:ID=\"R\"><rdfs:subClassOf><owl:Restriction>\
            <owl:onProperty rdf:resource=\"#p\"/><owl:someValuesFrom rdf:resource=\"#B\"/>\
            </owl:Restriction></rdfs:subClassOf></owl:Class>\n";
        for body in [
            element.to_owned(),
            format!("{element}{element}{shared}"),
            format!("{shared}{element}{broken}{element}"),
            format!("{repeated}{element}{repeated}"),
        ] {
            let text = format!("{HEAD}{body}</rdf:RDF>\n");
            let tree = parse(SyntaxLanguage::RdfXml, text).unwrap_or_else(|e| panic!("{e}"));
            let all: Vec<usize> = (0..tree.blocks().len()).collect();
            let anonymous = body.len() % 2 == 0;
            let index = crate::spans::RdfIndex::excluding(&tree, &all[..1])
                .name_individuals(&|_| anonymous);
            let mut keys = index_keys(&tree, &index);
            let missing: Vec<usize> = all
                .iter()
                .copied()
                .filter(|b| !keys.contains_key(b))
                .collect();
            keys.extend(element_keys(&tree, &missing));
            keys.retain(|_, k| !k.is_empty());
            let mut again = element_keys(&tree, &all);
            again.retain(|_, k| !k.is_empty());
            assert_eq!(keys, again, "{body}");
        }
    }
}
