//! The RDF triples of a source text with the byte ranges they come from: what the Turtle and the RDF/XML
//! evaluation produce for the span mapping and, for RDF/XML, for loading.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use model::HornedTriples;
use model::rdf::{BlankSeed, Interner, Term, Triple};

/// A triple of the text and where it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LocatedTriple {
    /// The triple.
    pub triple: Triple,
    /// Index of the block in [`crate::SyntaxTree::blocks`].
    pub block: usize,
    /// Index of the top-level property within the block that holds the triple: Turtle `predicate objects`,
    /// RDF/XML property element.
    pub item: usize,
    /// The predicate, or the list element for the triples of an RDF collection. RDF/XML: the name of the property
    /// element (or of the typed node element, or the property attribute).
    pub predicate: Range<usize>,
    /// The object. RDF/XML: the whole property element (or the name, or the attribute).
    pub object: Range<usize>,
}

impl std::borrow::Borrow<Triple> for LocatedTriple {
    fn borrow(&self) -> &Triple {
        &self.triple
    }
}

/// The triples of a text and its prefix declarations.
#[derive(Debug, Default)]
pub(crate) struct Evaluated {
    /// All triples, in evaluation order: in Turtle, the triples of a nested blank node or collection come before
    /// the triple that refers to it.
    pub triples: Vec<LocatedTriple>,
    /// Prefix declarations as `(name, namespace)` in text order, namespaces resolved against the base.
    pub prefixes: Vec<(String, String)>,
    /// The block index of each entry of `prefixes`.
    pub prefix_blocks: Vec<usize>,
    /// The subject of each statement or node element without syntax errors, by block index.
    pub subjects: HashMap<usize, Term>,
    /// The blocks without syntax errors that do not evaluate: an undefined prefix, an IRI that is not absolute, an
    /// RDF/XML node element that is not valid RDF/XML. They yield no triples and count as broken like blocks with
    /// syntax errors; Horned-OWL rejects them in Turtle too, and does not see them in RDF/XML.
    pub problems: Vec<usize>,
    /// The blank node labels that are written in the text (`_:x`, `rdf:nodeID="x"`); every other label is given
    /// to a node without one ([`BlankLabels`]).
    pub labelled: HashSet<Arc<str>>,
    /// The labels the statements propose for their blank nodes without label, until [`Evaluated::label_blanks`]
    /// gives them their labels.
    pub proposed: BlankLabels,
    /// Whether it keeps what an index of the text takes: the located triples also when loading, the blocks
    /// evaluated, `proposals` and `renamed` (a reading takes statements from a Turtle index).
    pub indexed: bool,
    /// When loading, whether the located triples stay next to the loaded ones, for an index built from them
    /// alone; `indexed` keeps them too.
    pub keeps_triples: bool,
    /// The same proposals with their blocks, in the order they were made: what a reading that takes the triples of
    /// a statement from an index proposes again.
    pub proposals: Vec<(usize, Arc<str>)>,
    /// The proposal of each blank node without label that did not keep it, by the label it got instead.
    pub renamed: HashMap<Arc<str>, Arc<str>>,
    /// When loading, the triples of each block with proposed labels in `loaded`.
    pub loaded_blocks: Vec<(usize, Range<usize>)>,
    /// Turtle, if `indexed`: the blocks evaluated, directives and statements, in text order.
    pub evaluated: Vec<usize>,
    /// The strings of the triples, shared with the components loaded from them.
    pub interner: Interner,
    /// When loading, the triples in Horned-OWL's form: instead of `triples`, unless `indexed`.
    pub loaded: Option<HornedTriples>,
}

impl Evaluated {
    /// Gives the blank nodes without label their labels ([`BlankLabels::assign`]): those that do not keep their
    /// proposal are renamed in the triples, the subjects and the loaded triples.
    pub(crate) fn label_blanks(&mut self) {
        label_parts(std::slice::from_mut(self));
    }

    /// Appends `other`, the evaluation of the part of the text right after this one, before the blank nodes are
    /// labelled: what an evaluation of both parts in one gives. Loaded triples join `loaded` with the strings of
    /// this interner.
    pub(crate) fn append(&mut self, other: Evaluated) {
        let Evaluated {
            triples,
            prefixes,
            prefix_blocks,
            subjects,
            problems,
            labelled,
            proposed,
            indexed: _,
            keeps_triples: _,
            proposals,
            renamed,
            loaded_blocks,
            evaluated,
            interner,
            loaded,
        } = other;
        // Their IRIs take the strings of this interner, so that the parts share them.
        drop(interner);
        let interner = &mut self.interner;
        self.triples.extend(triples.into_iter().map(|mut located| {
            let triple = &mut located.triple;
            for term in [&mut triple.subject, &mut triple.object] {
                if let Term::Iri(iri) = term {
                    *iri = interner.intern(iri);
                }
            }
            triple.predicate = interner.intern(&triple.predicate);
            located
        }));
        self.prefixes.extend(prefixes);
        self.prefix_blocks.extend(prefix_blocks);
        self.subjects
            .extend(subjects.into_iter().map(|(block, mut subject)| {
                if let Term::Iri(iri) = &mut subject {
                    *iri = self.interner.intern(iri);
                }
                (block, subject)
            }));
        self.problems.extend(problems);
        self.labelled.extend(labelled);
        self.proposed.append(proposed);
        self.proposals.extend(proposals);
        self.renamed.extend(renamed);
        self.evaluated.extend(evaluated);
        let offset = self.loaded.as_ref().map_or(0, HornedTriples::len);
        self.loaded_blocks.extend(
            loaded_blocks
                .into_iter()
                .map(|(block, range)| (block, range.start + offset..range.end + offset)),
        );
        if let Some(loaded) = loaded {
            self.loaded
                .get_or_insert_with(HornedTriples::default)
                .append(&mut self.interner, loaded);
        }
    }

    /// Puts the triples of the statement `block` evaluated so far (from `mark` on) in `loaded`, if loading: moved,
    /// or copied if the evaluation keeps them ([`Evaluated::indexed`], [`Evaluated::keeps_triples`]).
    pub(crate) fn load_from(&mut self, block: usize, mark: usize, proposed: bool) {
        let Some(loaded) = &mut self.loaded else {
            return;
        };
        let start = loaded.len();
        if self.indexed || self.keeps_triples {
            for located in &self.triples[mark..] {
                loaded.push(&mut self.interner, located.triple.clone());
            }
        } else {
            for located in self.triples.drain(mark..) {
                loaded.push(&mut self.interner, located.triple);
            }
        }
        if proposed {
            self.loaded_blocks.push((block, start..loaded.len()));
        }
    }
}

/// The labels of one block to rename: from, to.
type Renames<'a> = Vec<(&'a Arc<str>, Arc<str>)>;

/// Like [`Evaluated::label_blanks`] for the evaluations `parts` of consecutive parts of one text, in text order:
/// the labels of one part depend on the others.
pub(crate) fn label_parts(parts: &mut [Evaluated]) {
    let mut text: HashSet<Arc<str>> = HashSet::new();
    let mut proposed = BlankLabels::default();
    for part in parts.iter_mut() {
        text.extend(part.labelled.iter().cloned());
        proposed.append(std::mem::take(&mut part.proposed));
    }
    let renames = proposed.assign(&text);
    if renames.is_empty() {
        return;
    }
    for part in parts.iter_mut().filter(|part| part.indexed) {
        part.renamed.extend(
            renames
                .iter()
                .map(|(_, from, to)| (Arc::clone(to), Arc::clone(from))),
        );
    }
    let mut by_block: HashMap<usize, Renames<'_>> = HashMap::new();
    for (block, from, to) in &renames {
        by_block
            .entry(*block)
            .or_default()
            .push((from, Arc::clone(to)));
    }
    for part in parts.iter_mut() {
        let Evaluated {
            triples,
            subjects,
            loaded,
            loaded_blocks,
            ..
        } = part;
        let rename = |term: &mut Term, renames: &Renames<'_>| {
            if let Term::Blank(label) = term
                && let Some((_, to)) = renames.iter().find(|(from, _)| **from == *label)
            {
                *label = Arc::clone(to);
            }
        };
        for located in triples.iter_mut() {
            if let Some(renames) = by_block.get(&located.block) {
                rename(&mut located.triple.subject, renames);
                rename(&mut located.triple.object, renames);
            }
        }
        for (block, subject) in subjects.iter_mut() {
            if let Some(renames) = by_block.get(block) {
                rename(subject, renames);
            }
        }
        if let Some(loaded) = loaded {
            for (block, range) in loaded_blocks.iter() {
                for (from, to) in by_block.get(block).into_iter().flatten() {
                    loaded.rename_blank(range.clone(), from, to);
                }
            }
        }
    }
}

/// The labels proposed for the blank nodes without label of a text, in text order, and the labels they get: each
/// keeps its proposal unless a label of the text or an earlier node has it; then it gets the first numbered form
/// (`p-2`, `p-3`, …, [`model::rdf::numbered_label`]) that is no label of the text, no proposal and not given yet.
/// So the labels are unique among themselves and apart from those of the text by construction, and the same text
/// always gets the same labels.
///
/// Over a part of a text the labels are those of the whole text if the part holds every statement that shares a
/// proposal key ([`model::rdf::proposal_keys`]) with one of its labels: only those decide them.
#[derive(Debug, Default)]
pub(crate) struct BlankLabels {
    /// The block of the first node that proposed each label.
    first: HashMap<Arc<str>, usize>,
    /// The later nodes whose label an earlier one proposed: block and proposal, in text order.
    later: Vec<(usize, Arc<str>)>,
}

impl BlankLabels {
    /// Records that a node of the statement `block` proposes `label`; blocks come in text order.
    pub(crate) fn propose(&mut self, block: usize, label: &Arc<str>) {
        if self.first.contains_key(label) {
            self.later.push((block, Arc::clone(label)));
        } else {
            self.first.insert(Arc::clone(label), block);
        }
    }

    /// Records the proposals of `other`, which come after these in the text.
    pub(crate) fn append(&mut self, other: BlankLabels) {
        let mut later: Vec<(usize, Arc<str>)> = Vec::new();
        for (label, block) in other.first {
            match self.first.entry(label) {
                std::collections::hash_map::Entry::Occupied(taken) => {
                    later.push((block, Arc::clone(taken.key())));
                }
                std::collections::hash_map::Entry::Vacant(free) => {
                    free.insert(block);
                }
            }
        }
        later.extend(other.later);
        later.sort_by_key(|(block, _)| *block);
        self.later.extend(later);
    }

    /// The nodes that do not keep their proposal in a text whose labels are `text`: block, proposal and label, in
    /// text order.
    pub(crate) fn assign(&self, text: &HashSet<Arc<str>>) -> Vec<(usize, Arc<str>, Arc<str>)> {
        let mut moved: Vec<(usize, &Arc<str>)> = self
            .first
            .iter()
            .filter(|(label, _)| text.contains(*label))
            .map(|(label, block)| (*block, label))
            .chain(self.later.iter().map(|(block, label)| (*block, label)))
            .collect();
        moved.sort_by_key(|(block, _)| *block);
        let mut given: HashSet<String> = HashSet::new();
        let mut out = Vec::with_capacity(moved.len());
        for (block, proposal) in moved {
            let label = model::rdf::numbered_label(proposal, &|candidate: &str| {
                text.contains(candidate)
                    || self.first.contains_key(candidate)
                    || given.contains(candidate)
            });
            given.insert(label.clone());
            out.push((block, Arc::clone(proposal), Arc::from(label)));
        }
        out
    }
}

/// What the label of a blank node without label starts with until its statement is evaluated: no label of the
/// text has it.
const PENDING: char = '\u{1}';

/// The IRI subject of a statement and the predicate a blank node without label is the object of, for its label.
type LabelContext = (Option<Arc<str>>, Option<Arc<str>>);

/// The blank nodes without label of the statement being evaluated: placeholders until it is evaluated, then the
/// labels it proposes ([`BlankSeed::label`]).
#[derive(Debug, Default)]
pub(crate) struct Pending {
    contexts: Vec<LabelContext>,
}

impl Pending {
    /// Starts a statement.
    pub(crate) fn clear(&mut self) {
        self.contexts.clear();
    }

    /// Whether the statement has blank nodes without label so far.
    pub(crate) fn is_empty(&self) -> bool {
        self.contexts.is_empty()
    }

    /// A new blank node without label under the IRI `subject` of the statement, the object of `predicate`.
    pub(crate) fn fresh(&mut self, subject: Option<Arc<str>>, predicate: Option<Arc<str>>) -> Term {
        self.contexts.push((subject, predicate));
        Term::blank(format!("{PENDING}{}", self.contexts.len()))
    }

    /// Replaces the placeholders of the statement `block` in `out` (its triples from `mark` on and its subject) by
    /// the labels the statement proposes from `seed`, and records them in [`Evaluated::proposed`]. The proposals
    /// differ from each other and from the labels the statement writes.
    pub(crate) fn propose(&self, seed: &BlankSeed, out: &mut Evaluated, block: usize, mark: usize) {
        let mut taken: HashSet<Arc<str>> = HashSet::new();
        for located in &out.triples[mark..] {
            for term in [&located.triple.subject, &located.triple.object] {
                if let Term::Blank(label) = term
                    && !label.starts_with(PENDING)
                {
                    taken.insert(Arc::clone(label));
                }
            }
        }
        let mut labels: Vec<Arc<str>> = Vec::with_capacity(self.contexts.len());
        for (i, (subject, predicate)) in self.contexts.iter().enumerate() {
            let label = seed.label(i + 1, subject.as_deref(), predicate.as_deref(), &|l| {
                taken.contains(l)
            });
            let label: Arc<str> = Arc::from(label);
            taken.insert(Arc::clone(&label));
            out.proposed.propose(block, &label);
            if out.indexed {
                out.proposals.push((block, Arc::clone(&label)));
            }
            labels.push(label);
        }
        let label = |term: &mut Term| {
            if let Term::Blank(pending) = term
                && let Some(n) = pending.strip_prefix(PENDING)
                && let Ok(n) = n.parse::<usize>()
                && let Some(label) = n.checked_sub(1).and_then(|i| labels.get(i))
            {
                *term = Term::Blank(Arc::clone(label));
            }
        };
        for located in &mut out.triples[mark..] {
            label(&mut located.triple.subject);
            label(&mut located.triple.object);
        }
        if let Some(subject) = out.subjects.get_mut(&block) {
            label(subject);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(text: &[&str], nodes: &[(usize, &str)]) -> Vec<(usize, String, String)> {
        let text: HashSet<Arc<str>> = text.iter().map(|l| Arc::from(*l)).collect();
        let mut proposed = BlankLabels::default();
        for (block, label) in nodes {
            proposed.propose(*block, &Arc::from(*label));
        }
        proposed
            .assign(&text)
            .into_iter()
            .map(|(b, p, l)| (b, p.to_string(), l.to_string()))
            .collect()
    }

    /// The first node of a proposal keeps it, the later ones are numbered in text order.
    #[test]
    fn later_equal_proposals_are_numbered_in_text_order() {
        let renamed = labels(&[], &[(1, "p"), (2, "q"), (3, "p"), (5, "p")]);
        assert_eq!(
            renamed,
            [(3, "p".into(), "p-2".into()), (5, "p".into(), "p-3".into())]
        );
    }

    /// A label of the text wins over an equal proposal; numbering skips the labels of the text and the proposals.
    #[test]
    fn text_labels_and_proposals_are_skipped() {
        let renamed = labels(&["p", "p-2"], &[(1, "p"), (2, "p-3"), (3, "p")]);
        assert_eq!(
            renamed,
            [(1, "p".into(), "p-4".into()), (3, "p".into(), "p-5".into())]
        );
    }

    /// Parts recorded apart and appended in text order give the labels of one recording.
    #[test]
    fn appended_parts_label_like_one() {
        let nodes = [(1, "p"), (2, "q"), (3, "p"), (4, "q"), (5, "r")];
        let mut first = BlankLabels::default();
        let mut second = BlankLabels::default();
        for (block, label) in nodes {
            let part = if block < 3 { &mut first } else { &mut second };
            part.propose(block, &Arc::from(label));
        }
        first.append(second);
        let whole = labels(&[], &nodes);
        let parts: Vec<(usize, String, String)> = first
            .assign(&HashSet::new())
            .into_iter()
            .map(|(b, p, l)| (b, p.to_string(), l.to_string()))
            .collect();
        assert_eq!(parts, whole);
    }
}
