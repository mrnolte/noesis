//! RDF/XML: model changes as edits of node elements at the level of property elements.
//!
//! The triples of removed components are deleted, unless a component that stays needs them; new triples go into
//! the first node element of their subject, or into new node elements placed by rubric as the OWL API orders them.
//! Inside a node element, untouched property elements, comments and white space keep their bytes. A removed
//! property element goes with its line; a new one with the predicate of a removed one takes its place, else it goes
//! where the OWL API would write it if the element is in OWL API order, else to the end. Element names whose
//! namespace the root element does not declare get a prefix made up as the OWL API does, declared on the root
//! element; the writer adds it to the document's prefix table.
//!
//! Only the node elements the change touches are evaluated (an `rdf:nodeID` connects them to others), so that a
//! command need not evaluate unrelated node elements in large files.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use model::Document;
use model::owlapi::{OrderKey, compare_iris, order_key};
use model::rdf::{self, Term, Triple};

use crate::OWL;
use crate::SyntaxTree;
use crate::source::SourceText;
use crate::spans::{RdfIndex, is_variable_declaration};
use crate::text::{Src, Text};
use crate::write::layout::{Asides, List, Piece, column, eol, spaces};
use crate::write::rdf_plan::{NewTriples, deleted_triples, losing_blocks, new_triples};
use crate::write::serialize::Graph;
use crate::write::serialize_xml::{
    IriStyle, Names, NodeIds, XmlStyle, XmlWriter, attribute, is_pretty_type,
};
use crate::write::{FreshLabels, NotWritable, Phase, PrefixChange, TextEdit};
use crate::xml::{
    Element, RDF, Scope, XmlBlockRef, XmlContext, XmlIndex, parse_element, parse_tag, unescape,
};
use model::vocab::{OWL_ANNOTATED_SOURCE, RDF_DESCRIPTION, RDF_TYPE, RDFS_DATATYPE};

const SWRL: &str = "http://www.w3.org/2003/11/swrl#";

/// A new property: predicate and object, with the order key of its component.
type Keyed = (OrderKey, Arc<str>, Term);

/// The edits of a change, and the prefixes they declare on the root element on their own.
#[derive(Debug, Default)]
pub(crate) struct Planned {
    /// The edits of the old text.
    pub(crate) edits: Vec<TextEdit>,
    /// `(prefix, namespace)` declared for new element names.
    pub(crate) prefixes: Vec<(String, String)>,
}

/// The XML index of `tree`, if it can be written: well-formed, with `rdf:RDF` as root.
fn writable_index(tree: &SyntaxTree) -> Result<&XmlIndex, NotWritable> {
    let Some(index) = tree.xml() else {
        return Err(NotWritable::Check("not an RDF/XML text".to_owned()));
    };
    if let Some(error) = tree.unreadable() {
        return Err(NotWritable::SyntaxError {
            line: error.start.line_number(),
        });
    }
    match &index.root {
        Some(root) if root.rdf && index.end.as_ref().is_some_and(|end| !end.is_empty()) => {
            Ok(index)
        }
        _ => Err(NotWritable::NoForm(
            "the document has no rdf:RDF element with content".to_owned(),
        )),
    }
}

/// The edits that write the change of `phase` into the RDF/XML text of `source`.
pub(crate) fn plan(
    source: &SourceText,
    after: &Document,
    phase: &Phase<'_>,
) -> Result<Planned, NotWritable> {
    let tree = source.tree();
    let text = tree.text();
    let xml = writable_index(tree)?;
    let blocks = source.blocks();
    let removed_keys: HashSet<_> = phase.removed.iter().map(|(key, _)| *key).collect();

    // 1. The triples of added components in the form the OWL API writes, blank node labels unique across
    // components; the root triples with the order key of their component.
    // The labels only name blank nodes within these triples; `rdf:nodeID`s are chosen against the document's when
    // written.
    let taken = |_: &str| false;
    let mut labels = FreshLabels::new(&taken);
    // A SWRL variable is declared once for all rules.
    let declared_variable = |t: &Triple| match &t.subject {
        Term::Iri(variable) => {
            is_variable_declaration(t)
                && xml
                    .blocks()
                    .iter()
                    .any(|b| b.subject_iri() == Some(variable.as_ref()))
        }
        _ => false,
    };
    let NewTriples {
        triples,
        subjects: subject_pairs,
        blank_roots,
        anonymous,
    } = new_triples(
        phase,
        &mut labels,
        |own| rdf::rule_form(&own).unwrap_or(own),
        order_key,
        |t| !declared_variable(t),
    )?;
    let graph = Graph::new(triples);

    // 2. The node elements to evaluate: those of the removed components and of the subjects of new triples.
    let first = usize::from(xml.root.as_ref().is_some_and(|r| r.rdf));
    let mut subject_blocks: HashMap<&str, Vec<usize>> = HashMap::new();
    let wanted_subjects: HashSet<&str> = subject_pairs.iter().map(|(s, _)| s.as_ref()).collect();
    for (i, b) in xml.blocks().iter().enumerate() {
        if let Some(iri) = b.subject_iri()
            && let Some(subject) = wanted_subjects.get(iri)
        {
            subject_blocks.entry(subject).or_default().push(first + i);
        }
    }
    let mut wanted: BTreeSet<usize> = subject_blocks.values().flatten().copied().collect();
    for (key, _) in &phase.removed {
        wanted.extend(source.spans(*key).iter().map(|s| s.block));
    }
    let wanted: Vec<usize> = wanted.into_iter().collect();
    let wanted = source
        .xml_facts()
        .connected(tree, source.block_table(), &[], &wanted);
    let index = RdfIndex::of_blocks(tree, source.blocks(), &[], &wanted)
        .name_individuals(&|label| phase.old.has_anonymous(label));

    // 3. The triples of removed components, minus those that components staying in the same blocks need.
    let (delete, touched) = deleted_triples(source, phase, &index)?;

    // 4. Where the new triples of each subject go: the node element that loses triples of the subject (replacing
    // in place), else its first one; else a new node element.
    let losing_block = losing_blocks(&index, &delete);
    let mut additions: BTreeMap<usize, Vec<Keyed>> = BTreeMap::new();
    let mut new_subjects: Vec<(Arc<str>, Vec<Keyed>)> = Vec::new();
    for (subject, pairs) in &subject_pairs {
        let target = losing_block.get(subject.as_ref()).copied().or_else(|| {
            subject_blocks
                .get(subject.as_ref())
                .and_then(|b| b.first().copied())
        });
        match target {
            Some(block) => additions
                .entry(block)
                .or_default()
                .extend(pairs.iter().cloned()),
            None => new_subjects.push((subject.clone(), pairs.clone())),
        }
    }
    let mut rewrite: BTreeSet<usize> = touched;
    rewrite.retain(|b| delete.iter().any(|&t| index.located[t].block == *b));
    rewrite.extend(additions.keys().copied());

    // 5. The order keys of the components in the blocks being rewritten, by triple.
    let mut owner: HashMap<usize, OrderKey> = HashMap::new();
    if !additions.is_empty() {
        for key in source.keys_in_blocks(additions.keys().copied()) {
            if removed_keys.contains(&key) {
                continue;
            }
            if let Some(comp) = phase.old.get(key) {
                let comp = Arc::new(comp.clone());
                let okey = order_key(&comp);
                for t in index.find(&comp, phase.ontology_old.as_ref()).triples {
                    owner
                        .entry(t)
                        .and_modify(|k| {
                            if okey < *k {
                                *k = okey.clone();
                            }
                        })
                        .or_insert_with(|| okey.clone());
                }
            }
        }
    }

    let layout = Layout::detect(text, eol(after), xml, blocks);
    let reserved: BTreeSet<String> = after
        .prefixes()
        .iter()
        .map(|(name, _)| name.to_owned())
        .collect();
    let mut names = Names::with_reserved(xml.namespaces.clone(), reserved);
    let root = XmlContext::of_root(xml);
    // Made-up `rdf:nodeID`s avoid the document's and those of the anonymous individuals written.
    let mut ids = NodeIds {
        taken: xml
            .blocks()
            .iter()
            .flat_map(|b| b.node_ids().iter().map(|id| id.to_string()))
            .chain(graph.anonymous_labels().map(str::to_owned))
            .collect(),
        ..NodeIds::default()
    };
    let mut by_block: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, t) in index.located.iter().enumerate() {
        by_block.entry(t.block).or_default().push(i);
    }

    // 6. Rewrite the node elements that lose or gain triples.
    let mut edits: Vec<TextEdit> = Vec::new();
    let mut deleted: HashSet<usize> = HashSet::new();
    let mut insertions: BTreeMap<usize, String> = BTreeMap::new();
    for &b in &rewrite {
        let block = &blocks[b];
        if index.problems.contains(&b) {
            return Err(NotWritable::SyntaxError {
                line: text.line_number(block.range.start),
            });
        }
        // The node element is read from its own part of the text.
        let window = text.window(block.range.clone());
        let element =
            parse_element(&window, block.range.clone()).map_err(|_| NotWritable::SyntaxError {
                line: text.line_number(block.range.start),
            })?;
        let Some(subject) = index.subjects.get(&b).cloned() else {
            return Err(NotWritable::Partial(format!(
                "node element in line {}",
                text.line_number(block.range.start)
            )));
        };
        // New text inside the node element is written for the namespaces, base and language its attributes put in
        // force.
        let mut ctx = root.clone();
        if ctx.enter(&window, &element.attrs, &xml.entities).is_none() {
            return Err(NotWritable::SyntaxError {
                line: text.line_number(block.range.start),
            });
        }
        let mut rewriter = Rewriter {
            text,
            element: &window,
            ctx: &ctx,
            index: &index,
            layout: &layout,
            names: &mut names,
            ids: &mut ids,
            graph: &graph,
            delete: &delete,
            owner: &owner,
        };
        let adds = additions.remove(&b).unwrap_or_default();
        let triples = by_block.get(&b).map_or(&[][..], Vec::as_slice);
        match rewriter.block(&element, &subject, triples, adds)? {
            Some(new) => edits.push(TextEdit {
                range: block.range.clone(),
                text: new,
            }),
            None => {
                deleted.insert(b);
                edits.push(TextEdit {
                    range: lead_start(text, xml, block.range.start, b, first)..block.range.end,
                    text: String::new(),
                });
            }
        }
        // Blank nodes the new property elements refer to by `rdf:nodeID`: node elements of their own after it.
        let deferred = std::mem::take(&mut ids.deferred);
        if !deferred.is_empty() {
            let mut out = String::new();
            for label in deferred {
                let mut writer = XmlWriter::new(&layout.xml, &root, &mut names, &graph, &mut ids);
                let node = writer.blank_node(&label, layout.indent)?;
                out.push_str(&layout.attach);
                out.push_str(&node);
            }
            let at = attached_end(text, xml, b, first, &deleted);
            insertions.entry(at).or_default().push_str(&out);
        }
    }

    // 7. New node elements: entities in their rubric, reifications after the node element of their axiom, general
    // axioms and rules at the end of their rubric.
    if !new_subjects.is_empty() || !blank_roots.is_empty() || !anonymous.is_empty() {
        let rubrics = Rubrics::of(source, xml, first, &deleted);
        let mut nodes: BTreeMap<usize, Vec<NewNode>> = BTreeMap::new();
        // Where in `nodes` the node element of a new subject is.
        let mut new_at: HashMap<Arc<str>, (usize, usize)> = HashMap::new();
        for (subject, mut pairs) in new_subjects {
            pairs.sort_by(|a, b| a.0.cmp(&b.0));
            let pairs: Vec<(Arc<str>, Term)> = pairs.into_iter().map(|(_, p, o)| (p, o)).collect();
            let rubric = Rubric::of_pairs(&pairs);
            let mut writer = XmlWriter::new(&layout.xml, &root, &mut names, &graph, &mut ids);
            let element = writer.node(&Term::Iri(subject.clone()), &pairs, layout.indent)?;
            let place = rubrics.place(text, xml, rubric, Some(&subject));
            let lead = if rubric == Rubric::Header {
                layout.attach.clone()
            } else {
                layout.entity_lead(&subject)
            };
            let there = nodes.entry(place.at).or_default();
            new_at.insert(subject.clone(), (place.at, there.len()));
            there.push(NewNode {
                rubric,
                iri: Some(subject),
                place,
                text: format!("{lead}{element}"),
            });
        }
        for label in &blank_roots {
            let properties = graph.properties(label);
            let source_subject = reified_subject(&graph, label);
            let is_rule = properties.iter().any(|(p, objects)| {
                **p == *RDF_TYPE && objects.iter().any(|o| o.is_iri(&format!("{SWRL}Imp")))
            });
            let mut writer = XmlWriter::new(&layout.xml, &root, &mut names, &graph, &mut ids);
            let element = writer.blank_node(label, layout.indent)?;
            let deferred = std::mem::take(&mut writer.ids.deferred);
            // The node a reification refers to by `rdf:nodeID` (an annotated general class axiom) comes first.
            let mut out = String::new();
            for other in deferred {
                let mut writer = XmlWriter::new(&layout.xml, &root, &mut names, &graph, &mut ids);
                out.push_str(&layout.attach);
                out.push_str(&writer.blank_node(&other, layout.indent)?);
            }
            out.push_str(&layout.attach);
            out.push_str(&element);
            // A reification goes right after the node element of its axiom's subject (and its reifications).
            let subject = match &source_subject {
                Some(Term::Iri(subject)) => Some(subject),
                _ => None,
            };
            let new = subject
                .and_then(|subject| new_at.get(subject))
                .and_then(|(at, i)| nodes.get_mut(at)?.get_mut(*i));
            if let Some(new) = new {
                new.text.push_str(&out);
                continue;
            }
            let old = subject.and_then(|subject| {
                xml.blocks()
                    .iter()
                    .position(|x| x.subject_iri() == Some(subject.as_ref()))
                    .map(|i| i + first)
                    .filter(|b| !deleted.contains(b))
            });
            if let Some(b) = old {
                let at = attached_end(text, xml, b, first, &deleted);
                insertions.entry(at).or_default().push_str(&out);
                continue;
            }
            let rubric = if is_rule {
                Rubric::Rules
            } else {
                Rubric::General
            };
            let place = rubrics.place(text, xml, rubric, None);
            nodes.entry(place.at).or_default().push(NewNode {
                rubric,
                iri: None,
                place,
                text: out,
            });
        }
        // An anonymous individual: a node element of its own under its `rdf:nodeID`, with the general axioms.
        for (label, mut pairs) in anonymous {
            pairs.sort_by(|a, b| a.0.cmp(&b.0));
            let pairs: Vec<(Arc<str>, Term)> = pairs.into_iter().map(|(_, p, o)| (p, o)).collect();
            let mut writer = XmlWriter::new(&layout.xml, &root, &mut names, &graph, &mut ids);
            let element = writer.node(&Term::Anonymous(label), &pairs, layout.indent)?;
            let deferred = std::mem::take(&mut writer.ids.deferred);
            let mut out = String::new();
            out.push_str(&layout.attach);
            out.push_str(&element);
            for other in deferred {
                let mut writer = XmlWriter::new(&layout.xml, &root, &mut names, &graph, &mut ids);
                out.push_str(&layout.attach);
                out.push_str(&writer.blank_node(&other, layout.indent)?);
            }
            let place = rubrics.place(text, xml, Rubric::General, None);
            nodes.entry(place.at).or_default().push(NewNode {
                rubric: Rubric::General,
                iri: None,
                place,
                text: out,
            });
        }
        for (at, nodes) in nodes {
            let out = insertions.entry(at).or_default();
            write_new_nodes(nodes, &layout, out);
        }
    }
    for (at, text) in insertions {
        edits.push(TextEdit {
            range: at..at,
            text,
        });
    }

    // 8. Namespaces of new element names, declared on the root element.
    let prefixes = std::mem::take(&mut names.added);
    if !prefixes.is_empty() {
        edits.push(declare(text, xml, &prefixes)?);
    }
    Ok(Planned { edits, prefixes })
}

/// The subject of the axiom the reification `label` is about: its `owl:annotatedSource`, followed through
/// annotations of annotations (`owl:Annotation` about an `owl:Axiom`). `None` if it is no reification, or the axiom
/// has a blank node subject (a general class axiom).
fn reified_subject(graph: &Graph, label: &str) -> Option<Term> {
    let mut current: Arc<str> = Arc::from(label);
    let mut seen: HashSet<Arc<str>> = HashSet::new();
    while seen.insert(current.clone()) {
        let source = graph
            .properties(&current)
            .into_iter()
            .filter(|(p, _)| **p == *OWL_ANNOTATED_SOURCE)
            .flat_map(|(_, objects)| objects)
            .next()?;
        match source {
            Term::Blank(next) => current = next,
            other => return Some(other),
        }
    }
    None
}

/// The edit that declares `prefixes` on the root element, after its last namespace declaration and in the same
/// layout.
fn declare(
    text: &Text,
    xml: &XmlIndex,
    prefixes: &[(String, String)],
) -> Result<TextEdit, NotWritable> {
    let Some(root) = &xml.root else {
        return Err(NotWritable::NoForm("no root element".to_owned()));
    };
    let text = &text.window(root.tag.clone());
    let attrs = &root.attrs;
    let last = attrs
        .iter()
        .rposition(|a| text[a.name.clone()].starts_with("xmlns"))
        .or(attrs.len().checked_sub(1));
    let (at, separator) = match last {
        Some(i) => {
            let separator = if i > 0 {
                text[attrs[i - 1].range.end..attrs[i].range.start].to_owned()
            } else {
                " ".to_owned()
            };
            (attrs[i].range.end, separator)
        }
        None => (root.name.end, " ".to_owned()),
    };
    let mut out = String::new();
    for (prefix, namespace) in prefixes {
        let name = if prefix.is_empty() {
            "xmlns".to_owned()
        } else {
            format!("xmlns:{prefix}")
        };
        out.push_str(&separator);
        out.push_str(&format!("{name}=\"{}\"", attribute(namespace)?));
    }
    Ok(TextEdit {
        range: at..at,
        text: out,
    })
}

/// Where the lead of node element `b` (at `start`) begins: after the item before it, so that removing from there
/// to the end of the element takes its `<!-- IRI -->` comment and the separator lines along.
fn lead_start(text: &Text, xml: &XmlIndex, start: usize, b: usize, first: usize) -> usize {
    let floor = xml.root.as_ref().map_or(0, |r| r.tag.end);
    // The comment of the element lies after the element before it.
    let previous_end = (b > first)
        .then(|| xml.blocks().get(b - first - 1).map(|x| x.range().end))
        .flatten()
        .map_or(floor, |end| end.max(floor));
    let mut at = text.trim_space_before(start);
    if let Some(iri) = xml.blocks().get(b - first).and_then(|x| x.subject_iri())
        && let Some(open) = comment_before(text, previous_end, at)
        && is_iri_comment(text, open..at, iri)
    {
        at = text.trim_space_before(open);
    }
    at.max(floor)
}

/// The `<!-- IRI -->` comment above the node element of `iri`, if XML lets the IRI stand in a comment as it is:
/// not with `--` or a final `-`. Comments do not resolve references, so the IRI is not escaped.
fn iri_comment(iri: &str) -> Option<String> {
    (!iri.contains("--") && !iri.ends_with('-')).then(|| format!("<!-- {iri} -->"))
}

/// Whether the comment at `comment` is the one the writer puts above the node element of `iri`.
fn is_iri_comment(text: &Text, comment: Range<usize>, iri: &str) -> bool {
    text.slice(comment.start + 4..comment.end - 3).trim() == iri
}

/// The start of the comment that ends at `end` (with `-->`), if one does and starts at or after `floor`.
fn comment_before(text: &Text, floor: usize, end: usize) -> Option<usize> {
    if end < floor + "<!---->".len() || text.slice(end - 3..end) != "-->" {
        return None;
    }
    text.rfind_in(floor..end - 3, "<!--")
}

/// The end of node element `b` and of the reification elements (`owl:Axiom`, `owl:Annotation`) right after it,
/// leaving out `deleted` ones.
fn attached_end(
    text: &Text,
    xml: &XmlIndex,
    b: usize,
    first: usize,
    deleted: &HashSet<usize>,
) -> usize {
    // A node element that is none ends where the root's content starts: nothing is attached to it.
    let mut end = xml.blocks().get(b - first).map_or_else(
        || xml.root.as_ref().map_or(0, |r| r.tag.end),
        |x| x.range().end,
    );
    let mut next = b + 1;
    while let Some(block) = xml.blocks().get(next - first) {
        if !is_reification(text, xml, block.range().start) {
            break;
        }
        if !deleted.contains(&next) {
            end = block.range().end;
        }
        next += 1;
    }
    end
}

/// The namespace IRI and local name of the element name of the node element at `start`.
fn element_iri(text: &Text, xml: &XmlIndex, start: usize) -> Option<String> {
    let end = text.find_in(start..text.len(), ">")? + 1;
    let text = &text.window(start..end);
    let tag = parse_tag(text, start..end).ok()?;
    let qname = &text[tag.name.clone()];
    let (prefix, local) = qname.split_once(':').unwrap_or(("", qname));
    // A declaration on the element itself, else the root's (without copying the scope: called for every node
    // element of large files).
    let own = tag.attrs.iter().rev().find(|a| {
        let name = &text[a.name.clone()];
        name.strip_prefix("xmlns").is_some_and(|rest| {
            rest.strip_prefix(':').unwrap_or(rest) == prefix
                && (rest.is_empty() == prefix.is_empty())
        })
    });
    let namespace = match own {
        Some(attr) => unescape(&text[attr.value.clone()], &xml.entities).ok()?,
        None => xml
            .namespaces
            .iter()
            .rev()
            .find(|(p, _)| p == prefix)
            .map(|(_, ns)| ns.clone())?,
    };
    Some(format!("{namespace}{local}"))
}

fn is_reification(text: &Text, xml: &XmlIndex, start: usize) -> bool {
    matches!(
        element_iri(text, xml, start).as_deref(),
        Some(iri) if iri == format!("{OWL}Axiom") || iri == format!("{OWL}Annotation")
    )
}

/// How many node elements the layout is taken from.
const LAYOUT_SAMPLE: usize = 4096;

/// The layout of the node elements of the document, from its node elements; OWL API RDF/XML where the text gives
/// no evidence.
struct Layout {
    xml: XmlStyle,
    /// The column of node elements.
    indent: usize,
    /// Node elements of entities have a `<!-- IRI -->` comment above them.
    comments: bool,
    /// Between the item before and a new entity node element (or its comment).
    lead: String,
    /// Between the comment and the node element.
    after_comment: String,
    /// Before a node element that follows another directly (reifications, the ontology header).
    attach: String,
    /// The document has banner comments for its rubrics (`// Classes`).
    banners: bool,
    /// Before a banner comment.
    banner_lead: String,
}

impl Layout {
    fn detect(text: &Text, eol: &'static str, xml: &XmlIndex, blocks: &[crate::Block]) -> Layout {
        let owl_api_lead = format!("{eol}    {eol}{eol}{eol}    ");
        let mut layout = Layout {
            xml: XmlStyle {
                eol,
                unit: 4,
                iri: IriStyle::Absolute,
                entities: Vec::new(),
            },
            indent: 4,
            comments: true,
            lead: owl_api_lead.clone(),
            after_comment: format!("{eol}{eol}    "),
            attach: format!("{eol}    "),
            banners: true,
            banner_lead: owl_api_lead,
        };
        let mut entities: Vec<(String, String)> = xml
            .entities
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        entities.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
        layout.xml.entities = entities;
        let Some(first_block) = xml.blocks().get(0) else {
            return layout;
        };
        let floor = xml.root.as_ref().map_or(0, |r| r.tag.end);
        layout.indent = column(text, first_block.range().start);
        layout.attach = format!("{eol}{}", spaces(layout.indent));
        // IRI style and comments, by majority.
        let (mut entity, mut relative, mut absolute) = (0usize, 0usize, 0usize);
        let (mut with_comment, mut iri_subjects) = (0usize, 0usize);
        let mut lead_found = false;
        let mut gap: Option<String> = None;
        let mut previous_end: Option<usize> = None;
        // The style shows in the first node elements; large files (GO) are not read through for it.
        for block in xml.blocks().iter().take(LAYOUT_SAMPLE) {
            if let Some(subject) = block.subject() {
                let raw = text.slice(subject.clone());
                if raw.starts_with('&') {
                    entity += 1;
                } else if raw.starts_with('#') {
                    relative += 1;
                } else if raw.contains(':') {
                    absolute += 1;
                }
            }
            if let Some(iri) = block.subject_iri() {
                iri_subjects += 1;
                let before = text.trim_space_before(block.range().start);
                // The comment of the element lies after the element before it.
                let comment =
                    comment_before(text, previous_end.unwrap_or(floor).max(floor), before)
                        .filter(|open| is_iri_comment(text, *open..before, iri));
                if let Some(open) = comment {
                    with_comment += 1;
                    if !lead_found
                        && let Some(end) = previous_end
                        && text.slice(end..open).trim().is_empty()
                    {
                        layout.lead = text.slice(end..open).into_owned();
                        layout.after_comment = text.slice(before..block.range().start).into_owned();
                        lead_found = true;
                    }
                } else if gap.is_none()
                    && let Some(end) = previous_end
                    && text.slice(end..block.range().start).trim().is_empty()
                {
                    gap = Some(text.slice(end..block.range().start).into_owned());
                }
            }
            if block.subject_iri().is_none()
                && let Some(end) = previous_end
                && text.slice(end..block.range().start).trim().is_empty()
                && is_reification(text, xml, block.range().start)
            {
                layout.attach = text.slice(end..block.range().start).into_owned();
            }
            previous_end = Some(block.range().end);
        }
        layout.xml.iri = if entity > relative && entity > absolute {
            IriStyle::Entity
        } else if relative > absolute {
            IriStyle::Relative
        } else {
            IriStyle::Absolute
        };
        layout.comments = iri_subjects > 0 && with_comment * 2 > iri_subjects;
        if !layout.comments
            && let Some(gap) = gap
        {
            layout.lead = gap;
        }
        // The indentation step, from the first node element with a property element.
        if let Some((block, child)) = blocks.iter().find_map(|b| {
            let body = text.slice(b.range.clone());
            let open = body.find('>')?;
            let rest = &body[open + 1..];
            let child = rest.find('<')?;
            (rest[..child].contains('\n')).then_some((b, b.range.start + open + 1 + child))
        }) {
            let unit = column(text, child).saturating_sub(column(text, block.range.start));
            if unit > 0 {
                layout.xml.unit = unit;
            }
        }
        // Banners: comments with a line of slashes, as the OWL API writes them.
        let sampled = xml
            .blocks()
            .get(LAYOUT_SAMPLE)
            .map_or(text.len(), |b| b.range().start);
        match text.find_in(0..sampled, "//////////") {
            Some(at) => {
                layout.banners = true;
                if let Some(open) = text.rfind_in(0..at, "<!--") {
                    let before = text.trim_space_before(open);
                    if before >= floor {
                        layout.banner_lead = text.slice(before..open).into_owned();
                    }
                }
            }
            None => layout.banners = false,
        }
        layout
    }

    /// The text before a new entity node element of `iri`: separator, `<!-- IRI -->` comment where the IRI can
    /// stand in one.
    fn entity_lead(&self, iri: &str) -> String {
        match iri_comment(iri).filter(|_| self.comments) {
            Some(comment) => format!("{}{comment}{}", self.lead, self.after_comment),
            None => self.lead.clone(),
        }
    }

    /// The banner comment of `rubric`, with the separator before it.
    fn banner(&self, rubric: Rubric) -> String {
        let eol = self.xml.eol;
        let pad = spaces(self.indent);
        let slashes = "/".repeat(87);
        format!(
            "{}<!-- {eol}{pad}{slashes}{eol}{pad}//{eol}{pad}// {}{eol}{pad}//{eol}{pad}{slashes}{eol}{pad} -->",
            self.banner_lead,
            rubric.title()
        )
    }
}

/// The rubrics of an OWL API RDF/XML document, in the order it writes them (`RDFRendererBase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Rubric {
    Header,
    AnnotationProperties,
    Datatypes,
    ObjectProperties,
    DataProperties,
    Classes,
    Individuals,
    Annotations,
    General,
    Rules,
}

impl Rubric {
    const ALL: [Rubric; 10] = [
        Rubric::Header,
        Rubric::AnnotationProperties,
        Rubric::Datatypes,
        Rubric::ObjectProperties,
        Rubric::DataProperties,
        Rubric::Classes,
        Rubric::Individuals,
        Rubric::Annotations,
        Rubric::General,
        Rubric::Rules,
    ];

    fn title(self) -> &'static str {
        match self {
            Rubric::Header => "",
            Rubric::AnnotationProperties => "Annotation properties",
            Rubric::Datatypes => "Datatypes",
            Rubric::ObjectProperties => "Object Properties",
            Rubric::DataProperties => "Data properties",
            Rubric::Classes => "Classes",
            Rubric::Individuals => "Individuals",
            Rubric::Annotations => "Annotations",
            Rubric::General => "General axioms",
            Rubric::Rules => "Rules",
        }
    }

    /// The rubric whose banner ([`Layout::banner`]) `comment` is: its title alone between lines of slashes.
    fn of_banner(comment: &str) -> Option<Rubric> {
        let mut lines = comment
            .strip_prefix("<!--")?
            .strip_suffix("-->")?
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && *line != "//");
        let slashes = |line: &str| line.len() > 2 && line.bytes().all(|b| b == b'/');
        let (above, title, below) = (lines.next()?, lines.next()?, lines.next()?);
        if !slashes(above) || !slashes(below) || lines.next().is_some() {
            return None;
        }
        let title = title.strip_prefix("//")?.trim();
        Rubric::ALL.into_iter().find(|r| r.title() == title)
    }

    /// The rubric of an entity of type `iri`.
    fn of_type(iri: &str) -> Option<Rubric> {
        Some(match iri.strip_prefix(OWL) {
            Some("Ontology") => Rubric::Header,
            Some("AnnotationProperty") => Rubric::AnnotationProperties,
            Some(
                "ObjectProperty"
                | "FunctionalProperty"
                | "InverseFunctionalProperty"
                | "TransitiveProperty"
                | "SymmetricProperty"
                | "AsymmetricProperty"
                | "ReflexiveProperty"
                | "IrreflexiveProperty",
            ) => Rubric::ObjectProperties,
            Some("DatatypeProperty") => Rubric::DataProperties,
            Some("Class") => Rubric::Classes,
            Some("NamedIndividual" | "Thing") => Rubric::Individuals,
            _ if iri == RDFS_DATATYPE => Rubric::Datatypes,
            _ if iri == format!("{SWRL}Variable") || iri == format!("{SWRL}Imp") => Rubric::Rules,
            _ => return None,
        })
    }

    /// The rubric of a new node element with the properties `pairs`: the first rubric of its types; an
    /// individual if it only has class types, the annotations if it has no type.
    fn of_pairs(pairs: &[(Arc<str>, Term)]) -> Rubric {
        let types: Vec<&str> = pairs
            .iter()
            .filter(|(p, _)| **p == *RDF_TYPE)
            .filter_map(|(_, o)| match o {
                Term::Iri(iri) => Some(iri.as_ref()),
                _ => None,
            })
            .collect();
        types
            .iter()
            .filter_map(|t| Rubric::of_type(t))
            .min()
            .unwrap_or(if types.is_empty() {
                Rubric::Annotations
            } else {
                Rubric::Individuals
            })
    }
}

/// The rubric of the node element `block` of the XML index `xml` of `text`: the rubric of its element name, else
/// of its `rdf:type` property elements; `None` for reifications (`owl:Axiom`, `owl:Annotation`) and elements whose
/// name does not resolve. Depends only on the element and the root context.
pub(crate) fn block_rubric(text: &Text, xml: &XmlIndex, block: XmlBlockRef<'_>) -> Option<Rubric> {
    let name = element_iri(text, xml, block.range().start)?;
    if name == format!("{OWL}Axiom") || name == format!("{OWL}Annotation") {
        return None;
    }
    let iri_subject = block.subject_iri().is_some();
    let mut rubric = Rubric::of_type(&name);
    if name == RDF_DESCRIPTION || rubric.is_none() {
        // The types among the property elements.
        let types = description_types(text, xml, block.range());
        rubric = types.iter().filter_map(|t| Rubric::of_type(t)).min();
        if rubric.is_none() {
            rubric = Some(
                match (iri_subject, types.is_empty() && name == RDF_DESCRIPTION) {
                    (true, true) => Rubric::Annotations,
                    (true, false) => Rubric::Individuals,
                    (false, _) => Rubric::General,
                },
            );
        }
    }
    let mut rubric = rubric.unwrap_or(Rubric::General);
    if !iri_subject && rubric != Rubric::Rules {
        rubric = Rubric::General;
    }
    Some(rubric)
}

/// Where a new node element of a rubric goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    at: usize,
    /// The document has neither a node element nor a banner of the rubric yet.
    new_rubric: bool,
    /// The entities of the rubric stand in the order of their IRIs.
    sorted: bool,
}

/// A new node element with its lead and the reifications of its axioms.
struct NewNode {
    rubric: Rubric,
    /// The IRI of an entity.
    iri: Option<Arc<str>>,
    place: Place,
    text: String,
}

/// Adds the node elements that go to one place of the text to `out`: by rubric, a new one with its banner, and in a
/// rubric as it is ordered.
fn write_new_nodes(mut nodes: Vec<NewNode>, layout: &Layout, out: &mut String) {
    nodes.sort_by_key(|node| node.rubric);
    for rubric in nodes.chunk_by_mut(|a, b| a.rubric == b.rubric) {
        if rubric.iter().all(|n| n.place.sorted && n.iri.is_some()) {
            rubric.sort_by(|a, b| match (&a.iri, &b.iri) {
                (Some(a), Some(b)) => compare_iris(a, b),
                _ => std::cmp::Ordering::Equal,
            });
        }
        if layout.banners
            && let Some(first) = rubric.first().filter(|n| n.place.new_rubric)
        {
            out.push_str(&layout.banner(first.rubric));
        }
        for node in rubric {
            out.push_str(&node.text);
        }
    }
}

/// The rubric of each node element of the document; reifications belong to the element before them.
struct Rubrics<'a> {
    /// `(block, rubric, subject IRI)` for the node elements that are not reifications, in text order.
    entries: Vec<(usize, Rubric, Option<&'a str>)>,
    first: usize,
    deleted: HashSet<usize>,
}

impl<'a> Rubrics<'a> {
    /// The rubrics from the facts of `source` (whose XML index is `xml`); without the blocks `deleted`.
    fn of(
        source: &SourceText,
        xml: &'a XmlIndex,
        first: usize,
        deleted: &HashSet<usize>,
    ) -> Rubrics<'a> {
        let facts = source.xml_facts();
        let subject = |b: usize| {
            b.checked_sub(first)
                .and_then(|i| xml.blocks().get(i))
                .and_then(|block| block.subject_iri())
        };
        let table = source.block_table();
        let entries = if facts.len() == table.blocks().len() {
            facts
                .iter()
                .enumerate()
                .filter_map(|(b, (_, facts))| Some((b, facts.rubric?, subject(b))))
                .collect()
        } else {
            // Not expected: every block has facts (see `XmlFacts`).
            tracing::warn!(
                facts = facts.len(),
                blocks = table.blocks().len(),
                "RDF/XML facts incomplete; rubrics read from the text"
            );
            let text = source.text();
            (first..first + xml.blocks().len())
                .filter_map(|b| {
                    let rubric = block_rubric(text, xml, xml.blocks().get(b - first)?)?;
                    Some((b, rubric, subject(b)))
                })
                .collect()
        };
        Rubrics {
            entries,
            first,
            deleted: deleted.clone(),
        }
    }

    /// The rubrics read from the text: the uncached oracle of the placement tests.
    #[cfg(test)]
    fn scan(text: &Text, xml: &'a XmlIndex, first: usize, deleted: &HashSet<usize>) -> Rubrics<'a> {
        let entries = xml
            .blocks()
            .iter()
            .enumerate()
            .filter_map(|(i, block)| {
                let rubric = block_rubric(text, xml, block)?;
                Some((first + i, rubric, block.subject_iri()))
            })
            .collect();
        Rubrics {
            entries,
            first,
            deleted: deleted.clone(),
        }
    }

    /// Where a new node element of `rubric` (with `iri` for an entity) goes: alphabetically by IRI if the rubric is
    /// sorted, else at its end.
    fn place(&self, text: &Text, xml: &XmlIndex, rubric: Rubric, iri: Option<&str>) -> Place {
        let root_end = xml.root.as_ref().map_or(0, |r| r.tag.end);
        if rubric == Rubric::Header {
            return Place {
                at: root_end,
                new_rubric: false,
                sorted: false,
            };
        }
        let own: Vec<&(usize, Rubric, Option<&str>)> = self
            .entries
            .iter()
            .filter(|(b, r, _)| *r == rubric && !self.deleted.contains(b))
            .collect();
        if let Some(last) = own.last() {
            let sorted = own.windows(2).all(|w| match (w[0].2, w[1].2) {
                (Some(a), Some(b)) => compare_iris(a, b) != std::cmp::Ordering::Greater,
                _ => true,
            });
            let next = iri.filter(|_| sorted).and_then(|iri| {
                let (b, _, _) = own.iter().find(|(_, _, other)| {
                    other.is_some_and(|o| compare_iris(o, iri) == std::cmp::Ordering::Greater)
                })?;
                let start = xml.blocks().get(*b - self.first)?.range().start;
                Some(lead_start(text, xml, start, *b, self.first))
            });
            return Place {
                at: next
                    .unwrap_or_else(|| attached_end(text, xml, last.0, self.first, &self.deleted)),
                new_rubric: false,
                sorted,
            };
        }
        // After the last node element of the rubrics before it, and below the banner that it or the last of them
        // without node elements left there.
        let before = self
            .entries
            .iter()
            .rev()
            .find(|(b, r, _)| *r < rubric && !self.deleted.contains(b));
        let start = match before {
            Some((b, _, _)) => attached_end(text, xml, *b, self.first, &self.deleted),
            None => root_end,
        };
        let above = self
            .empty_banners(text, xml, start)
            .into_iter()
            .filter(|(r, _)| *r <= rubric)
            .max_by_key(|(r, _)| *r);
        Place {
            at: above.map_or(start, |(_, end)| end),
            new_rubric: above.is_none_or(|(r, _)| r != rubric),
            sorted: true,
        }
    }

    /// The banner comments between `start`, the end of a node element, and the next one that stays, with the end of
    /// each: those of rubrics without node elements, and that of the next one.
    fn empty_banners(&self, text: &Text, xml: &XmlIndex, start: usize) -> Vec<(Rubric, usize)> {
        let mut found = Vec::new();
        let mut comments = |mut at: usize, end: usize| {
            while let Some(open) = text.find_in(at..end, "<!--")
                && let Some(close) = text.find_in(open..end, "-->")
            {
                at = close + "-->".len();
                if let Some(rubric) = Rubric::of_banner(&text.slice(open..at)) {
                    found.push((rubric, at));
                }
            }
        };
        let blocks = xml.blocks();
        let mut next = blocks.partition_point(|block| block.range().start < start);
        let mut at = start;
        while let Some(block) = blocks.get(next) {
            comments(at, block.range().start);
            at = block.range().end;
            if !self.deleted.contains(&(next + self.first)) {
                return found;
            }
            next += 1;
        }
        comments(at, text.len());
        found
    }
}

/// The `rdf:type` resources of the property elements of the node element at `range`.
fn description_types(text: &Text, xml: &XmlIndex, range: Range<usize>) -> Vec<String> {
    let text = &text.window(range.clone());
    let Ok(element) = parse_element(text, range) else {
        return Vec::new();
    };
    let mut ctx = XmlContext::of_root(xml);
    if ctx.enter(text, &element.attrs, &xml.entities).is_none() {
        return Vec::new();
    }
    element
        .children()
        .filter_map(|child| {
            let (ns, local) = ctx.scope.resolve(text, child.name.clone(), true).ok()?;
            if ns != RDF || local != "type" {
                return None;
            }
            let attr = child
                .attrs
                .iter()
                .find(|a| text[a.name.clone()].ends_with(":resource"))?;
            let value = unescape(&text[attr.value.clone()], &xml.entities).ok()?;
            crate::xml::resolve_with(ctx.base.as_ref(), "about", &value)
        })
        .collect()
}

/// Rewrites one node element.
struct Rewriter<'a> {
    text: &'a Text,
    /// The text of the node element.
    element: &'a Src<'a>,
    /// What is in force inside the node element.
    ctx: &'a XmlContext,
    index: &'a RdfIndex,
    layout: &'a Layout,
    names: &'a mut Names,
    ids: &'a mut NodeIds,
    graph: &'a Graph,
    delete: &'a BTreeSet<usize>,
    owner: &'a HashMap<usize, OrderKey>,
}

/// What happens to a property element.
enum Fate {
    Keep,
    Drop,
    /// Written anew from the triples that stay (a nested blank node that loses some of its triples).
    Rewrite,
}

impl Rewriter<'_> {
    fn partial(&self, element: &Element) -> NotWritable {
        NotWritable::Partial(format!(
            "node element in line {}",
            self.text.line_number(element.range.start)
        ))
    }

    /// The new text of node element `b` without the triples to delete and with `adds`; `None` if nothing of it
    /// stays.
    fn block(
        &mut self,
        element: &Element,
        subject: &Term,
        triples: &[usize],
        mut adds: Vec<Keyed>,
    ) -> Result<Option<String>, NotWritable> {
        let (text, own) = (self.text, self.element);
        let (index, delete, owner) = (self.index, self.delete, self.owner);
        let children: Vec<&Element> = element.children().collect();
        // The triples of the element name, of each property attribute, of each property element.
        let mut name_triple: Option<usize> = None;
        let mut attr_triples: Vec<Vec<usize>> = vec![Vec::new(); element.attrs.len()];
        let mut child_triples: Vec<Vec<usize>> = vec![Vec::new(); children.len()];
        for &t in triples {
            let located = &index.located[t];
            if located.predicate == element.name && located.object == element.name {
                name_triple = Some(t);
            } else if let Some(i) = element
                .attrs
                .iter()
                .position(|a| a.range == located.predicate)
            {
                attr_triples[i].push(t);
            } else if let Some(k) = children.iter().position(|c| {
                c.range.start <= located.object.start && located.object.end <= c.range.end
            }) {
                child_triples[k].push(t);
            } else {
                return Err(self.partial(element));
            }
        }
        let gone = |ts: &[usize]| ts.iter().filter(|t| delete.contains(t)).count();
        if matches!(subject, Term::Blank(_)) {
            // A blank node subject (a reification, a general axiom): all or nothing.
            let all = triples.len();
            return match gone(triples) {
                0 if adds.is_empty() => Ok(Some(own[element.range.clone()].to_owned())),
                n if n == all && adds.is_empty() => Ok(None),
                _ => Err(self.partial(element)),
            };
        }
        let mut fates: Vec<Fate> = Vec::with_capacity(children.len());
        for (k, child) in children.iter().enumerate() {
            let ts = &child_triples[k];
            let top: Vec<usize> = ts
                .iter()
                .copied()
                .filter(|&t| {
                    let located = &index.located[t];
                    located.predicate == child.name && &located.triple.subject == subject
                })
                .collect();
            let fate = match gone(ts) {
                0 => Fate::Keep,
                n if n == ts.len() && !top.is_empty() => Fate::Drop,
                _ if gone(&top) == 0 && !top.is_empty() => {
                    // Shared through `rdf:nodeID`: not written partly.
                    let shared = ts.iter().any(|&t| {
                        matches!(&index.located[t].triple.subject, Term::Blank(l) if index.labelled.contains(l))
                    });
                    if shared {
                        return Err(self.partial(element));
                    }
                    Fate::Rewrite
                }
                _ => return Err(self.partial(element)),
            };
            fates.push(fate);
        }

        // The element name: a declaration that goes renames it, one that comes types an `rdf:Description`.
        let name_deleted = name_triple.is_some_and(|t| delete.contains(&t));
        let typed = name_triple.is_some();
        let mut rename: Option<Arc<str>> = None;
        if name_deleted || !typed {
            let pretty = |o: &Term| matches!(o, Term::Iri(iri) if is_pretty_type(iri));
            if let Some(i) = adds
                .iter()
                .rposition(|(_, p, o)| **p == *RDF_TYPE && pretty(o))
            {
                let (_, _, object) = adds.remove(i);
                if let Term::Iri(iri) = object {
                    rename = Some(iri);
                }
            } else if name_deleted {
                // The last remaining `rdf:type` element of a type the OWL API prints as name becomes the name.
                let promoted = (0..children.len()).rev().find(|&k| {
                    matches!(fates[k], Fate::Keep) && child_triples[k].len() == 1 && {
                        let t = &index.located[child_triples[k][0]].triple;
                        *t.predicate == *RDF_TYPE && pretty(&t.object)
                    }
                });
                match promoted {
                    Some(k) => {
                        if let Term::Iri(iri) = &index.located[child_triples[k][0]].triple.object {
                            rename = Some(iri.clone());
                        }
                        fates[k] = Fate::Drop;
                    }
                    None => rename = Some(Arc::from(RDF_DESCRIPTION)),
                }
            }
        }

        // Property elements.
        let child_col = children.first().map_or(
            column(text, element.range.start) + self.layout.xml.unit,
            |c| column(text, c.range.start),
        );
        let eol = self.layout.xml.eol;
        let new_gap = if children.len() >= 2 {
            own[children[0].range.end..children[1].range.start].to_owned()
        } else {
            format!("{eol}{}", spaces(child_col))
        };
        let child_key = |k: usize| -> Option<OrderKey> {
            child_triples[k]
                .iter()
                .filter_map(|t| owner.get(t))
                .min()
                .cloned()
        };
        let mut pieces_at: Vec<Option<Piece>> = Vec::with_capacity(children.len());
        let mut keys: Vec<Option<OrderKey>> = Vec::with_capacity(children.len());
        for (k, fate) in fates.iter().enumerate() {
            match fate {
                Fate::Keep => {
                    pieces_at.push(Some(Piece::Keep(k)));
                    keys.push(child_key(k));
                }
                Fate::Rewrite => {
                    let remaining: Vec<Triple> = child_triples[k]
                        .iter()
                        .filter(|t| !delete.contains(t))
                        .map(|&t| index.located[t].triple.clone())
                        .collect();
                    let local = Graph::new(remaining);
                    let top = child_triples[k]
                        .iter()
                        .map(|&t| &index.located[t])
                        .find(|l| l.predicate == children[k].name && &l.triple.subject == subject)
                        .map(|l| (l.triple.predicate.clone(), l.triple.object.clone()));
                    let Some((predicate, object)) = top else {
                        return Err(self.partial(element));
                    };
                    let mut writer = XmlWriter::new(
                        &self.layout.xml,
                        self.ctx,
                        &mut *self.names,
                        &local,
                        &mut *self.ids,
                    );
                    let new = writer.property(
                        &predicate,
                        &object,
                        column(text, children[k].range.start),
                    )?;
                    pieces_at.push(Some(Piece::Replace(k, new)));
                    keys.push(child_key(k));
                }
                Fate::Drop => {
                    // Replacing in place: a new object of the same predicate takes the slot.
                    let predicate = child_triples[k]
                        .iter()
                        .map(|&t| &index.located[t])
                        .find(|l| l.predicate == children[k].name)
                        .map(|l| l.triple.predicate.clone());
                    let at = predicate.and_then(|p| adds.iter().position(|(_, q, _)| *q == p));
                    match at {
                        Some(at) => {
                            let (key, p, o) = adds.remove(at);
                            let mut writer = XmlWriter::new(
                                &self.layout.xml,
                                self.ctx,
                                &mut *self.names,
                                self.graph,
                                &mut *self.ids,
                            );
                            let new =
                                writer.property(&p, &o, column(text, children[k].range.start))?;
                            pieces_at.push(Some(Piece::Replace(k, new)));
                            keys.push(Some(key));
                        }
                        None => {
                            pieces_at.push(None);
                            keys.push(None);
                        }
                    }
                }
            }
        }
        // New property elements where the OWL API would write them, if the element is in its order.
        let present: Vec<&OrderKey> = keys.iter().flatten().collect();
        let sorted = present.windows(2).all(|w| w[0] <= w[1]);
        adds.sort_by(|a, b| a.0.cmp(&b.0));
        let mut new_at: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for (key, predicate, object) in adds {
            let at = if sorted {
                (0..children.len())
                    .find(|&k| keys[k].as_ref().is_some_and(|other| *other > key))
                    .unwrap_or(children.len())
            } else {
                children.len()
            };
            let mut writer = XmlWriter::new(
                &self.layout.xml,
                self.ctx,
                &mut *self.names,
                self.graph,
                &mut *self.ids,
            );
            new_at
                .entry(at)
                .or_default()
                .push(writer.property(&predicate, &object, child_col)?);
        }
        let mut pieces: Vec<Piece> = Vec::new();
        for k in 0..=children.len() {
            for new in new_at.remove(&k).unwrap_or_default() {
                pieces.push(Piece::New(new));
            }
            if let Some(Some(piece)) = pieces_at.get_mut(k).map(Option::take) {
                pieces.push(piece);
            }
        }

        // The start tag without deleted property attributes, with the new name.
        let mut cuts: Vec<(Range<usize>, String)> = Vec::new();
        let name = match &rename {
            Some(iri) => {
                let name = self.names.element(iri, &self.ctx.scope)?;
                cuts.push((element.name.clone(), name.clone()));
                name
            }
            None => own[element.name.clone()].to_owned(),
        };
        let mut attrs_left = 0;
        for (i, attr) in element.attrs.iter().enumerate() {
            let ts = &attr_triples[i];
            if !ts.is_empty() && gone(ts) == ts.len() {
                let start = text.trim_space_before(attr.range.start);
                cuts.push((start..attr.range.end, String::new()));
            } else if !ts.is_empty() {
                attrs_left += 1;
            }
        }
        let tag = rebuild(own, element.tag.clone(), &cuts);
        let subject_left =
            (typed && !name_deleted) || rename.as_deref().is_some_and(|r| r != RDF_DESCRIPTION);
        if pieces.is_empty() && !subject_left && attrs_left == 0 {
            return Ok(None);
        }
        let content = element.tag.end
            ..element
                .end_tag
                .as_ref()
                .map_or(element.range.end, |end| end.start);
        let close = match &element.end_tag {
            Some(end_tag) if rename.is_none() => own[end_tag.clone()].to_owned(),
            _ => format!("</{name}>"),
        };
        let open = tag.trim_end_matches('>').trim_end_matches('/').trim_end();
        if children.is_empty() && !pieces.is_empty() {
            let new = List::read(text, content.clone(), &[], Asides::Xml, eol);
            return Ok(Some(format!(
                "{open}>{}{eol}{}{}{eol}{}{close}",
                own[content].trim_end(),
                spaces(child_col),
                new.splice(&pieces, &new_gap),
                spaces(column(text, element.range.start))
            )));
        }
        let slots: Vec<Range<usize>> = children.iter().map(|c| c.range.clone()).collect();
        let list = List::read(text, content.clone(), &slots, Asides::Xml, eol);
        let inner = format!(
            "{}{}{}",
            &own[content.start..list.range.start],
            list.splice(&pieces, &new_gap),
            &own[list.range.end..content.end]
        );
        Ok(Some(if !pieces.is_empty() {
            format!("{tag}{inner}{close}")
        } else if children.is_empty() && !own[content.clone()].trim().is_empty() {
            format!("{tag}{}{close}", &own[content])
        } else if !children.is_empty() && !inner.trim().is_empty() {
            format!("{tag}{inner}{close}")
        } else if element.end_tag.is_none() {
            tag
        } else {
            // Without property elements the OWL API writes an empty-element tag.
            format!("{open}/>")
        }))
    }
}

/// The text of `range` with the cuts (ranges within it and their replacements, not overlapping) applied.
fn rebuild(text: &Src<'_>, range: Range<usize>, cuts: &[(Range<usize>, String)]) -> String {
    let mut cuts: Vec<&(Range<usize>, String)> = cuts.iter().collect();
    cuts.sort_by_key(|(r, _)| r.start);
    let mut out = String::new();
    let mut at = range.start;
    for (r, new) in cuts {
        out.push_str(&text[at..r.start]);
        out.push_str(new);
        at = r.end;
    }
    out.push_str(&text[at..range.end]);
    out
}

/// The edits for prefix changes in an RDF/XML text: namespace declarations on the root element are added,
/// changed or removed; element and attribute names that need the old namespace get a prefix for it, as the OWL
/// API makes one up, and are renamed. Entities of the DTD stay.
pub(crate) fn plan_prefixes(
    source: &SourceText,
    after: &Document,
    changes: &[PrefixChange],
) -> Result<Planned, NotWritable> {
    let tree = source.tree();
    let text = tree.text();
    let xml = writable_index(tree)?;
    let Some(root) = &xml.root else {
        return Err(NotWritable::NoForm("no root element".to_owned()));
    };
    let root_tag = text.window(root.tag.clone());
    let declarations: Vec<(String, usize)> = root
        .attrs
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            let name = &root_tag[a.name.clone()];
            match name.strip_prefix("xmlns") {
                Some("") => Some((String::new(), i)),
                Some(rest) => rest.strip_prefix(':').map(|p| (p.to_owned(), i)),
                None => None,
            }
        })
        .collect();
    // A made-up prefix takes neither a name of the prefix table nor one the change gives up.
    let mut reserved: BTreeSet<String> = after
        .prefixes()
        .iter()
        .map(|(name, _)| name.to_owned())
        .collect();
    reserved.extend(changes.iter().map(|c| c.name.clone()));
    // The declarations after the change, to find or make up prefixes for renamed names.
    let mut bindings: Vec<(String, String)> = xml.namespaces.clone();
    for change in changes {
        bindings.retain(|(p, _)| *p != change.name);
        if let Some(namespace) = &change.new {
            bindings.push((change.name.clone(), namespace.clone()));
        }
    }
    let mut names = Names::with_reserved(bindings.clone(), reserved);
    let local = local_bindings(text, xml)?;
    let mut edits: Vec<TextEdit> = Vec::new();
    let mut new_declarations: Vec<(String, String)> = Vec::new();
    for change in changes {
        let own: Vec<&(String, usize)> = declarations
            .iter()
            .filter(|(p, _)| *p == change.name)
            .collect();
        if own.len() > 1 {
            return Err(NotWritable::AmbiguousPrefix(change.name.clone()));
        }
        match (own.first(), &change.new) {
            (None, None) => {}
            (None, Some(namespace)) => {
                new_declarations.push((change.name.clone(), namespace.clone()));
            }
            (Some((_, i)), new) => {
                let attr = &root.attrs[*i];
                let old =
                    unescape(&root_tag[attr.value.clone()], &xml.entities).unwrap_or_default();
                if new.as_deref() == Some(old.as_str()) {
                    continue;
                }
                match new {
                    // The whole attribute, so that the quote is the one `attribute` escapes for.
                    Some(namespace) => edits.push(TextEdit {
                        range: attr.range.clone(),
                        text: format!(
                            "{}=\"{}\"",
                            &root_tag[attr.name.clone()],
                            attribute(namespace)?
                        ),
                    }),
                    None => {
                        let start = text.trim_space_before(attr.range.start);
                        edits.push(TextEdit {
                            range: start..attr.range.end,
                            text: String::new(),
                        });
                    }
                }
                let written = names_with(text, xml, &change.name)?;
                if written.is_empty() {
                    continue;
                }
                // They need the old namespace, under a prefix that means it everywhere.
                let replacement = match bindings.iter().find(|(p, ns)| {
                    *ns == old
                        && (!p.is_empty() || change.name.is_empty())
                        && local.namespace(p).is_none()
                }) {
                    Some((p, _)) if !p.is_empty() => p.clone(),
                    _ => names.make_up(&old, &local),
                };
                edits.extend(written.into_iter().map(|(range, local)| TextEdit {
                    range,
                    text: format!("{replacement}:{local}"),
                }));
            }
        }
    }
    let mut prefixes = std::mem::take(&mut names.added);
    new_declarations.extend(prefixes.iter().cloned());
    if !new_declarations.is_empty() {
        edits.push(declare(text, xml, &new_declarations)?);
    }
    prefixes.retain(|(p, _)| !changes.iter().any(|c| c.name == *p));
    Ok(Planned { edits, prefixes })
}

/// The namespace declarations of the elements below the root element.
fn local_bindings(text: &Text, xml: &XmlIndex) -> Result<Scope, NotWritable> {
    let mut scope = Scope::default();
    for block in xml.blocks().with(text, "xmlns") {
        let window = text.window(block.range());
        let element =
            parse_element(&window, block.range()).map_err(|_| NotWritable::SyntaxError {
                line: text.line_number(block.range().start),
            })?;
        let mut elements = vec![&element];
        while let Some(element) = elements.pop() {
            scope
                .push(&window, &element.attrs, &xml.entities)
                .map_err(|_| NotWritable::SyntaxError {
                    line: text.line_number(block.range().start),
                })?;
            elements.extend(element.children());
        }
    }
    Ok(scope)
}

/// Every element and attribute name written with `prefix` (unprefixed element names for the default prefix `""`),
/// with its local name, except where an inner element declares the prefix again.
fn names_with(
    text: &Text,
    xml: &XmlIndex,
    prefix: &str,
) -> Result<Vec<(Range<usize>, String)>, NotWritable> {
    let mut out = Vec::new();
    let Some(root) = &xml.root else {
        return Ok(out);
    };
    let root_tag = text.window(root.tag.clone());
    name_with(
        prefix,
        root.name.clone(),
        &root_tag[root.name.clone()],
        true,
        &mut out,
    );
    for attr in &root.attrs {
        let name = &root_tag[attr.name.clone()];
        if !name.starts_with("xmlns") && !name.starts_with("xml:") {
            name_with(prefix, attr.name.clone(), name, false, &mut out);
        }
    }
    let blocks = xml.blocks();
    let writing: Box<dyn Iterator<Item = XmlBlockRef<'_>>> = if prefix.is_empty() {
        Box::new(blocks.iter())
    } else {
        Box::new(blocks.with(text, &format!("{prefix}:")))
    };
    for block in writing {
        let window = text.window(block.range());
        let element =
            parse_element(&window, block.range()).map_err(|_| NotWritable::SyntaxError {
                line: text.line_number(block.range().start),
            })?;
        element_names_with(&window, &element, prefix, &mut out);
    }
    if let Some(end) = &xml.end {
        let name = text.slice(end.start + 2..end.end - 1);
        let name = name.trim_end();
        name_with(
            prefix,
            end.start + 2..end.start + 2 + name.len(),
            name,
            true,
            &mut out,
        );
    }
    Ok(out)
}

/// Adds the local name of `name`, at `range`, if it is written with `prefix`; `element`: it names an element.
fn name_with(
    prefix: &str,
    range: Range<usize>,
    name: &str,
    element: bool,
    out: &mut Vec<(Range<usize>, String)>,
) {
    let local = match name.split_once(':') {
        Some((p, local)) if p == prefix => local,
        None if element && prefix.is_empty() => name,
        _ => return,
    };
    out.push((range, local.to_owned()));
}

fn element_names_with(
    text: &Src<'_>,
    element: &Element,
    prefix: &str,
    out: &mut Vec<(Range<usize>, String)>,
) {
    let declared = element.attrs.iter().any(|a| {
        let name = &text[a.name.clone()];
        (prefix.is_empty() && name == "xmlns") || name.strip_prefix("xmlns:") == Some(prefix)
    });
    if declared {
        return;
    }
    name_with(
        prefix,
        element.name.clone(),
        &text[element.name.clone()],
        true,
        out,
    );
    for attr in &element.attrs {
        let name = &text[attr.name.clone()];
        if !name.starts_with("xmlns") && !name.starts_with("xml:") {
            name_with(prefix, attr.name.clone(), name, false, out);
        }
    }
    for child in element.children() {
        element_names_with(text, child, prefix, out);
    }
    if let Some(end) = &element.end_tag {
        let name = text[end.start + 2..end.end - 1].trim_end();
        name_with(
            prefix,
            end.start + 2..end.start + 2 + name.len(),
            name,
            true,
            out,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LoadedSource, SyntaxLanguage};

    /// The rubrics from the facts are those read from the text, and new node elements of every
    /// rubric go to the same place, with and without deleted blocks.
    #[test]
    fn rdf_xml_placement_matches_full_scan() {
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
        for entry in entries {
            let tree = crate::parse(
                SyntaxLanguage::RdfXml,
                String::from_utf8(entry.read()).unwrap(),
            )
            .unwrap();
            let source = LoadedSource::new(tree, &[]).into_source_text(&[], |_| None);
            let tree = source.tree();
            let text = tree.text();
            let xml = writable_index(tree).unwrap();
            let first = usize::from(xml.root.as_ref().is_some_and(|r| r.rdf));
            let mut iris: Vec<Option<&str>> = vec![None, Some("http://"), Some("http://zzz")];
            iris.extend(xml.blocks().iter().step_by(7).map(|b| b.subject_iri()));
            let every_third: HashSet<usize> =
                (first..first + xml.blocks().len()).step_by(3).collect();
            for deleted in [HashSet::new(), every_third] {
                let kept = Rubrics::of(&source, xml, first, &deleted);
                let scanned = Rubrics::scan(text, xml, first, &deleted);
                assert_eq!(kept.entries, scanned.entries, "{entry}");
                assert!(!kept.entries.is_empty(), "{entry}");
                for rubric in Rubric::ALL {
                    for iri in &iris {
                        assert_eq!(
                            kept.place(text, xml, rubric, *iri),
                            scanned.place(text, xml, rubric, *iri),
                            "{entry}: {rubric:?} {iri:?}"
                        );
                    }
                }
            }
        }
    }
}
