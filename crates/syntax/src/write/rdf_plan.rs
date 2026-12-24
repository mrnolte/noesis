//! The RDF level of writing a change, the same for Turtle and RDF/XML: the triples of the added components, the
//! triples of the removed ones, and the statement or node element that takes a subject's new triples. How the
//! triples are laid out stays with each format.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use model::rdf::{self, Term, Triple};
use model::{Comp, ComponentKind, Kinded};

use crate::source::SourceText;
use crate::spans::RdfIndex;
use crate::write::{FreshLabels, NotWritable, Phase, describe};
use crate::write::{NoForm, NoPlace};

/// Predicate and object pairs of a subject, each with the order key of its component.
pub(crate) type Pairs<K> = Vec<(K, Arc<str>, Term)>;

/// The triples of the added components.
pub(crate) struct NewTriples<K> {
    /// All their triples, blank node labels unique across components.
    pub(crate) triples: Vec<Triple>,
    /// The predicate and object of each root triple with an IRI subject, by subject in the order they come. No two
    /// components share one: the writer rejects such a change before (`check_reads_back`).
    pub(crate) subjects: Vec<(Arc<str>, Pairs<K>)>,
    /// The blank node subjects of root triples.
    pub(crate) blank_roots: Vec<Arc<str>>,
    /// The predicate and object of each root triple with an anonymous individual as subject, by its label in the
    /// order they come; written as statements of their own under the label.
    pub(crate) anonymous: Vec<(Arc<str>, Pairs<K>)>,
}

/// The triples of the components `phase` adds. `form` brings a component's triples into the form the format writes,
/// `key` gives a component's order key, and `stands` whether a root triple is written for itself.
pub(crate) fn new_triples<K: Clone>(
    phase: &Phase<'_>,
    labels: &mut FreshLabels<'_>,
    form: impl Fn(Vec<Triple>) -> Vec<Triple>,
    key: impl Fn(&Comp) -> K,
    stands: impl Fn(&Triple) -> bool,
) -> Result<NewTriples<K>, NotWritable> {
    let mut triples: Vec<Triple> = Vec::new();
    let mut roots: Vec<(usize, K)> = Vec::new();
    let mut owns: Vec<(&Comp, Vec<Triple>)> = Vec::new();
    for (_, comp) in &phase.added {
        if comp.kind() == ComponentKind::DocIRI {
            continue;
        }
        let own = rdf::triples(comp, phase.ontology_new.as_ref())
            .map_err(|_| NotWritable::NoForm(NoForm::Component(describe(comp))))?;
        labels.reserve_anonymous(&own);
        owns.push((comp, own));
    }
    for (comp, own) in owns {
        let own = labels.relabel(form(own));
        let order = key(comp);
        let offset = triples.len();
        for r in rdf::roots(&own) {
            if stands(&own[r]) {
                roots.push((offset + r, order.clone()));
            }
        }
        triples.extend(own);
    }
    let mut subjects: Vec<(Arc<str>, Pairs<K>)> = Vec::new();
    let mut blank_roots: Vec<Arc<str>> = Vec::new();
    let mut anonymous: Vec<(Arc<str>, Pairs<K>)> = Vec::new();
    // Where in its list each subject is, and the labels in `blank_roots`.
    let mut places: HashMap<Term, usize> = HashMap::new();
    let mut seen: HashSet<Arc<str>> = HashSet::new();
    for (r, order) in roots {
        let t = &triples[r];
        match &t.subject {
            Term::Iri(subject) | Term::Anonymous(subject) => {
                let pair = (order, t.predicate.clone(), t.object.clone());
                let list = if matches!(t.subject, Term::Iri(_)) {
                    &mut subjects
                } else {
                    &mut anonymous
                };
                let place = *places.entry(t.subject.clone()).or_insert(list.len());
                match list.get_mut(place) {
                    Some((_, pairs)) => pairs.push(pair),
                    None => list.push((subject.clone(), vec![pair])),
                }
            }
            Term::Blank(label) => {
                if seen.insert(label.clone()) {
                    blank_roots.push(label.clone());
                }
            }
            Term::Literal(_) => {}
        }
    }
    Ok(NewTriples {
        triples,
        subjects,
        blank_roots,
        anonymous,
    })
}

/// The triples (indices in `index`) of the components `phase` removes, minus those that components staying in the
/// same blocks need, and the blocks they stand in. An error if a removed component is not found completely.
pub(crate) fn deleted_triples(
    source: &SourceText,
    phase: &Phase<'_>,
    index: &RdfIndex,
) -> Result<(BTreeSet<usize>, BTreeSet<usize>), NotWritable> {
    let removed: HashSet<_> = phase.removed.iter().map(|(key, _)| *key).collect();
    let added: HashSet<_> = phase.added.iter().map(|(key, _)| *key).collect();
    let mut delete: BTreeSet<usize> = BTreeSet::new();
    for (_, comp) in &phase.removed {
        if comp.kind() == ComponentKind::DocIRI {
            continue;
        }
        let owned = index.find(comp, phase.ontology_old.as_ref());
        if !owned.complete {
            return Err(NotWritable::NotLocated(NoPlace::Named(describe(comp))));
        }
        delete.extend(owned.triples);
    }
    let touched: BTreeSet<usize> = delete.iter().map(|&i| index.located[i].block).collect();
    for key in source.keys_in_blocks(touched.iter().copied()) {
        if removed.contains(&key) || added.contains(&key) {
            continue;
        }
        if let Some(comp) = phase.old.get(key) {
            let owned = index.find(&Arc::new(comp.clone()), phase.ontology_old.as_ref());
            for t in owned.triples {
                delete.remove(&t);
            }
        }
    }
    Ok((delete, touched))
}

/// For each IRI subject that loses triples in a block whose subject it is, the first such block: there its new
/// triples go, replacing in place.
pub(crate) fn losing_blocks<'i>(
    index: &'i RdfIndex,
    delete: &BTreeSet<usize>,
) -> HashMap<&'i str, usize> {
    let mut losing: HashMap<&str, usize> = HashMap::new();
    for &t in delete {
        let located = &index.located[t];
        if let Term::Iri(subject) = &located.triple.subject
            && index.subjects.get(&located.block) == Some(&located.triple.subject)
        {
            losing.entry(subject.as_ref()).or_insert(located.block);
        }
    }
    losing
}
