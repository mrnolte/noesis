//! Turtle model changes as edits of statement properties and objects.
//!
//! The triples of removed components are deleted, unless a component that stays needs them; new triples go into
//! the first statement of their subject, or into new statements placed by rubric. Inside a statement, untouched
//! properties, objects, gaps and comments keep their bytes.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use model::Document;
use model::rdf::Term;
use tree_sitter::Node;

use crate::blocks::{Block, BlockKind, BlockNodes, children};
use crate::facts::{connected_blocks, is_entity_type};
use crate::source::SourceText;
use crate::spans::RdfIndex;
use crate::text::Text;
use crate::write::layout::{Asides, List, Piece, column, deletion_range, end_column, eol};
use crate::write::rdf_plan::{NewTriples, deleted_triples, losing_blocks, new_triples};
use crate::write::serialize::{Graph, Indent, Prefixer, Properties, Serializer, Style, group};
use crate::write::{FreshLabels, NotWritable, Phase, TextEdit};
use model::vocab::{OWL_ANNOTATED_SOURCE, OWL_ONTOLOGY, RDF_TYPE};

/// The edits that write the change of `phase` into the Turtle text of `source`.
///
/// Only the statements the change needs are evaluated: those of the removed components, the first statement of each
/// subject that gains triples, and the statements that share blank node labels with them. Where new statements go
/// and the style of new text come from the cached block facts.
pub(crate) fn plan(
    source: &SourceText,
    after: &Document,
    phase: &Phase<'_>,
) -> Result<Vec<TextEdit>, NotWritable> {
    let text = source.text();
    let tree = source.tree();
    let blocks = source.blocks();
    let table = source.block_table();
    let facts = source.facts();
    let n_triples = after.format() == model::Format::NTriples;
    let style = if n_triples {
        Style::n_triples(eol(after))
    } else {
        facts.style(eol(after))
    };
    // The first statement of each IRI subject.
    let first_block = |iri: &str| -> Option<usize> {
        facts
            .subject_blocks(iri)
            .next()
            .and_then(|id| table.index(id))
    };

    // The triples of added components, with blank node labels unique across components and the document.
    let taken = |label: &str| facts.label_blocks(&format!("_:{label}")).next().is_some();
    let mut labels = FreshLabels::new(&taken);
    let NewTriples {
        triples,
        subjects: subject_props,
        mut blank_roots,
        anonymous,
    } = new_triples(phase, &mut labels, |own| own, |_| (), |_| true)?;
    let graph = Graph::new(triples);
    // A blank node that is an object more than once (the class expression of an annotated axiom is also its
    // `owl:annotatedTarget`) cannot be written in place: it gets a statement of its own under its label. In
    // N-Triples no blank node is written in place.
    for t in graph.triples() {
        if let Term::Blank(label) = &t.subject
            && graph.referenced(label)
            && (n_triples || !graph.nestable(label))
            && !blank_roots.contains(label)
        {
            blank_roots.push(label.clone());
        }
    }

    // The statements to evaluate.
    let mut wanted: BTreeSet<usize> = BTreeSet::new();
    for (key, _) in &phase.removed {
        wanted.extend(source.spans(*key).iter().map(|s| s.block));
    }
    wanted.extend(
        subject_props
            .iter()
            .filter_map(|(subject, _)| first_block(subject)),
    );
    connected_blocks(tree, table, facts, &[], &mut wanted, |_| true);
    let wanted: Vec<usize> = wanted.into_iter().collect();
    let index = RdfIndex::of_blocks(tree, blocks, &[], &wanted)
        .name_individuals(&|label| phase.old.has_anonymous(label));

    let mut by_block: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, t) in index.located.iter().enumerate() {
        by_block.entry(t.block).or_default().push(i);
    }

    // The triples of removed components, minus those that components staying in the same blocks need.
    let (delete, _) = deleted_triples(source, phase, &index)?;

    // A statement that loses triples of a subject takes its new ones (replacing in place), else the first one.
    let losing_block = losing_blocks(&index, &delete);
    let mut additions: BTreeMap<usize, Properties> = BTreeMap::new();
    let mut new_subjects: Vec<(Arc<str>, Properties)> = Vec::new();
    for (subject, pairs) in subject_props {
        let properties = group(pairs.into_iter().map(|(_, p, o)| (p, o)));
        // An N-Triples statement holds one triple: new triples are new statements.
        let target = losing_block
            .get(subject.as_ref())
            .copied()
            .or_else(|| first_block(&subject))
            .filter(|_| !n_triples);
        match target {
            Some(block) => {
                additions.insert(block, properties);
            }
            None => new_subjects.push((subject, properties)),
        }
    }

    // 4. Rewrite the statements that lose or gain triples.
    let mut delete_by_block: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for &t in &delete {
        delete_by_block
            .entry(index.located[t].block)
            .or_default()
            .insert(t);
    }
    let rewrite: BTreeSet<usize> = delete_by_block
        .keys()
        .chain(additions.keys())
        .copied()
        .collect();
    let mut edits: Vec<TextEdit> = Vec::new();
    let mut deleted: HashSet<usize> = HashSet::new();
    let empty = BTreeSet::new();
    let mut nodes = BlockNodes::new(tree);
    for &b in &rewrite {
        let block = &blocks[b];
        let Some(node) = nodes.node(block) else {
            return Err(NotWritable::Check(format!(
                "no statement at {}..{}",
                block.range.start, block.range.end
            )));
        };
        if node.has_error() {
            return Err(NotWritable::SyntaxError {
                line: crate::tree::start_line(node),
            });
        }
        let prefixer = prefixer_at(&index, blocks, block.range.start);
        let serializer = Serializer {
            style: &style,
            prefixer: &prefixer,
            graph: &graph,
        };
        let statement = Statement {
            text,
            node,
            triples: by_block.get(&b).map_or(&[][..], Vec::as_slice),
            index: &index,
        };
        let del = delete_by_block.get(&b).unwrap_or(&empty);
        match statement.rewrite(
            del,
            additions.get(&b).cloned().unwrap_or_default(),
            &serializer,
        )? {
            Some(new) => edits.push(TextEdit {
                range: block.range.clone(),
                text: new,
            }),
            None => {
                deleted.insert(b);
                let banner = match index.subjects.get(&b) {
                    Some(Term::Iri(iri)) => Some(format!("###  {iri}")),
                    _ => None,
                };
                edits.push(TextEdit {
                    range: deletion_range(text, block.range.clone(), banner.as_deref()),
                    text: String::new(),
                });
            }
        }
    }

    // 5. New statements: after the last statement of the same rubric (the entity type of the subject), the
    // ontology header after the directives, reifications after the statement of their axiom; else at the end.
    let eol = style.eol;
    let separator = if style.blank_line {
        format!("{eol}{eol}")
    } else {
        eol.to_owned()
    };
    let mut insertions: Vec<(usize, String)> = Vec::new();
    let mut anchors: HashMap<Arc<str>, usize> = HashMap::new();
    let last_block = (0..blocks.len()).rev().find(|b| !deleted.contains(b));
    let end_anchor = last_block.map(|b| blocks[b].range.end);
    for (subject, properties) in &new_subjects {
        let kind = properties
            .iter()
            .filter(|(p, _)| **p == *RDF_TYPE)
            .flat_map(|(_, objects)| objects)
            .find_map(|o| match o {
                Term::Iri(iri) if is_entity_type(iri) => Some(iri.clone()),
                _ => None,
            });
        let anchor = match kind.as_deref() {
            Some(OWL_ONTOLOGY) => (0..blocks.len())
                .rev()
                .find(|b| blocks[*b].kind == BlockKind::Directive && !deleted.contains(b)),
            Some(kind) => {
                let of_kind: Vec<usize> = facts
                    .type_blocks(kind)
                    .filter_map(|id| table.index(id))
                    .collect();
                of_kind.into_iter().rev().find(|b| !deleted.contains(b))
            }
            None => None,
        }
        .map(|b| blocks[b].range.end)
        .or(end_anchor);
        let at = anchor.unwrap_or(text.len());
        let prefixer = prefixer_at(&index, blocks, at);
        let serializer = Serializer {
            style: &style,
            prefixer: &prefixer,
            graph: &graph,
        };
        let statement = serializer.statement(&Term::Iri(subject.clone()), properties);
        let banner = if style.banner {
            format!("###  {subject}{eol}")
        } else {
            String::new()
        };
        anchors.insert(subject.clone(), at);
        insertions.push((at, format!("{banner}{statement}")));
    }
    for label in &blank_roots {
        let properties = graph.properties(label);
        let source_subject = properties
            .iter()
            .filter(|(p, _)| **p == *OWL_ANNOTATED_SOURCE)
            .flat_map(|(_, objects)| objects)
            .find_map(|o| match o {
                Term::Iri(iri) => Some(iri.clone()),
                _ => None,
            });
        let anchor = source_subject.and_then(|subject| {
            anchors.get(&subject).copied().or_else(|| {
                first_block(&subject)
                    .filter(|b| !deleted.contains(b))
                    .map(|b| blocks[b].range.end)
            })
        });
        let at = anchor.or(end_anchor).unwrap_or(text.len());
        let prefixer = prefixer_at(&index, blocks, at);
        let serializer = Serializer {
            style: &style,
            prefixer: &prefixer,
            graph: &graph,
        };
        insertions.push((
            at,
            serializer.statement(&Term::Blank(label.clone()), &properties),
        ));
    }
    // An anonymous individual: a statement of its own under its label, at the end.
    for (label, pairs) in anonymous {
        let properties = group(pairs.into_iter().map(|(_, p, o)| (p, o)));
        let at = end_anchor.unwrap_or(text.len());
        let prefixer = prefixer_at(&index, blocks, at);
        let serializer = Serializer {
            style: &style,
            prefixer: &prefixer,
            graph: &graph,
        };
        insertions.push((
            at,
            serializer.statement(&Term::Anonymous(label), &properties),
        ));
    }
    let mut grouped: BTreeMap<usize, String> = BTreeMap::new();
    for (at, statement) in insertions {
        let entry = grouped.entry(at).or_default();
        if at == 0 && end_anchor.is_none() && text.is_empty() && entry.is_empty() {
            entry.push_str(&statement);
            entry.push_str(eol);
        } else if at == 0 && end_anchor.is_none() {
            entry.push_str(&statement);
            entry.push_str(&separator);
        } else {
            entry.push_str(&separator);
            entry.push_str(&statement);
        }
    }
    for (at, text) in grouped {
        edits.push(TextEdit {
            range: at..at,
            text,
        });
    }
    Ok(edits)
}

/// A statement being rewritten.
struct Statement<'a, 't> {
    text: &'a Text,
    node: Node<'t>,
    /// Indices of the triples of the block in the index.
    triples: &'a [usize],
    index: &'a RdfIndex,
}

/// What happens to an old object.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    Keep,
    Drop,
}

impl Statement<'_, '_> {
    /// The new text of the statement without the triples `delete` and with `additions`; `None` if nothing stays.
    fn rewrite(
        &self,
        delete: &BTreeSet<usize>,
        mut additions: Properties,
        serializer: &Serializer<'_>,
    ) -> Result<Option<String>, NotWritable> {
        let text = self.text;
        let parts = children(self.node);
        let Some(first) = parts.first() else {
            return Err(self.partial());
        };
        if first.kind() == "blank_node_property_list" {
            // A blank node subject (a reification, `owl:AllDisjointClasses`): all or nothing.
            let gone = self.triples.iter().filter(|t| delete.contains(t)).count();
            return match gone {
                0 if additions.is_empty() => {
                    Ok(Some(text.slice(self.node.byte_range()).into_owned()))
                }
                n if n == self.triples.len() && additions.is_empty() => Ok(None),
                _ => Err(self.partial()),
            };
        }
        let Some(list) = parts.iter().find(|n| n.kind() == "property_list") else {
            return Err(self.partial());
        };
        let properties: Vec<Node<'_>> = children(*list)
            .into_iter()
            .filter(|n| n.kind() == "property")
            .collect();
        let property_slots: Vec<Range<usize>> = properties.iter().map(|p| p.byte_range()).collect();
        let (Some(first), Some(last)) = (property_slots.first(), property_slots.last()) else {
            return Err(self.partial());
        };
        let list = List::read(
            text,
            first.start..last.end,
            &property_slots,
            Asides::Hash,
            serializer.style.eol,
        );
        let property_gap = if properties.len() >= 2 {
            Asides::Hash.white(&text.slice(property_slots[0].end..property_slots[1].start))
        } else {
            serializer.property_gap(match serializer.style.indent {
                Indent::Aligned => column(text, property_slots[0].start),
                Indent::Fixed(n) => n,
            })
        };
        let mut pieces: Vec<Piece> = Vec::new();
        for (i, property) in properties.iter().enumerate() {
            let parts = children(*property);
            let (Some(predicate), Some(objects)) = (parts.first(), parts.get(1)) else {
                return Err(self.partial());
            };
            let objects = children(*objects);
            let mut fates = Vec::with_capacity(objects.len());
            let mut predicate_iri: Option<String> = None;
            for object in &objects {
                let (top, nested) =
                    self.object_triples(predicate.byte_range(), object.byte_range());
                if let Some(&t) = top.first() {
                    predicate_iri = Some(self.index.located[t].triple.predicate.to_string());
                }
                let all: Vec<usize> = top.iter().chain(&nested).copied().collect();
                let gone = all.iter().filter(|t| delete.contains(t)).count();
                let fate = if gone == 0 {
                    Fate::Keep
                } else if gone == all.len() && !top.is_empty() {
                    Fate::Drop
                } else {
                    return Err(self.partial());
                };
                fates.push(fate);
            }
            let mut new_objects: Vec<Term> = match &predicate_iri {
                Some(p) => match additions.iter().position(|(q, _)| **q == **p) {
                    Some(at) => additions.remove(at).1,
                    None => Vec::new(),
                },
                None => Vec::new(),
            };
            if fates.iter().all(|f| *f == Fate::Keep) && new_objects.is_empty() {
                pieces.push(Piece::Keep(i));
                continue;
            }
            let slots: Vec<Range<usize>> = objects.iter().map(|o| o.byte_range()).collect();
            let first_col = column(text, slots[0].start);
            let gap = if slots.len() >= 2 {
                Asides::Hash.white(&text.slice(slots[0].end..slots[1].start))
            } else {
                serializer.object_gap(first_col)
            };
            new_objects.reverse();
            let mut object_pieces: Vec<Piece> = Vec::new();
            for (j, fate) in fates.iter().enumerate() {
                match fate {
                    Fate::Keep => object_pieces.push(Piece::Keep(j)),
                    Fate::Drop => {
                        // Replacing in place: a new object of the same predicate takes the slot.
                        if let Some(term) = new_objects.pop() {
                            let col = column(text, slots[j].start);
                            object_pieces.push(Piece::Replace(j, serializer.term(&term, col)));
                        }
                    }
                }
            }
            let last_end = slots[slots.len() - 1].end;
            let col = if gap.contains('\n') {
                end_column(0, &gap)
            } else {
                column(text, last_end) + gap.chars().count()
            };
            while let Some(term) = new_objects.pop() {
                object_pieces.push(Piece::New(serializer.term(&term, col)));
            }
            let objects = List::read(
                text,
                predicate.end_byte()..last_end,
                &slots,
                Asides::Hash,
                serializer.style.eol,
            );
            if object_pieces.is_empty() {
                pieces.push(Piece::Drop(i, objects.asides(&gap)));
                continue;
            }
            let objects_text = objects.splice(&object_pieces, &gap);
            pieces.push(Piece::Replace(
                i,
                format!(
                    "{}{objects_text}{}",
                    text.slice(property.start_byte()..objects.range.start),
                    text.slice(last_end..property.end_byte())
                ),
            ));
        }
        let col = if property_gap.contains('\n') {
            end_column(0, &property_gap)
        } else {
            column(text, property_slots[property_slots.len() - 1].end)
                + property_gap.chars().count()
        };
        for (predicate, objects) in &additions {
            pieces.push(Piece::New(serializer.property(predicate, objects, col)));
        }
        if pieces.iter().all(|piece| matches!(piece, Piece::Drop(..))) {
            return Ok(None);
        }
        Ok(Some(format!(
            "{}{}{}",
            text.slice(self.node.start_byte()..first.start),
            list.splice(&pieces, &property_gap),
            text.slice(last.end..self.node.end_byte())
        )))
    }

    /// The triples of the object `object` of the property with predicate `predicate`: the triple whose object it
    /// is, and the triples nested inside it.
    fn object_triples(
        &self,
        predicate: Range<usize>,
        object: Range<usize>,
    ) -> (Vec<usize>, Vec<usize>) {
        let mut top = Vec::new();
        let mut nested = Vec::new();
        for &t in self.triples {
            let located = &self.index.located[t];
            if located.predicate == predicate && located.object == object {
                top.push(t);
            } else if located.predicate.start >= object.start && located.predicate.end <= object.end
            {
                nested.push(t);
            }
        }
        (top, nested)
    }

    fn partial(&self) -> NotWritable {
        NotWritable::Partial(format!(
            "statement in line {}",
            crate::tree::start_line(self.node)
        ))
    }
}

/// The prefixes in force at byte `at`: the last declaration of each name before it.
fn prefixer_at(index: &RdfIndex, blocks: &[Block], at: usize) -> Prefixer {
    let mut map: Vec<(String, String)> = Vec::new();
    for ((name, namespace), &block) in index.prefixes.iter().zip(&index.prefix_blocks) {
        if blocks[block].range.end > at {
            continue;
        }
        map.retain(|(n, _)| n != name);
        map.push((name.clone(), namespace.clone()));
    }
    Prefixer::new(map)
}
