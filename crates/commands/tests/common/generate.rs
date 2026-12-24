//! Random transactions for property tests: specs with indexes into fixed pools, resolved against the latest
//! state of a writer.

use std::sync::Arc;

use commands::{Command, Writer};
use horned_owl::model::Build;
use model::{AxiomId, AxiomKey, Comp, Component, DocId, Iri, OntologyId, Revision};
use proptest::prelude::*;

use super::*;

/// One command with indexes into the pools below, resolved against the current state.
#[derive(Clone, Debug)]
pub enum Spec {
    Add(usize, usize),
    Restore(usize, u64, usize),
    Remove(usize),
    Replace(usize, usize),
    Annotate(usize, usize),
    OntologyIri(usize, Option<usize>),
    VersionIri(usize, Option<usize>),
    SetPrefix(usize, usize, usize),
    RemovePrefix(usize, usize),
    Move(Vec<usize>, usize),
    Copy(Vec<usize>, usize),
    Current(Option<usize>),
}

/// How the expected revision of a transaction relates to the latest one.
#[derive(Clone, Debug)]
pub enum Base {
    Latest,
    Older(u64),
    Future,
}

pub fn comps() -> Vec<Arc<Comp>> {
    let b = Build::new_arc();
    vec![
        declare_class("A"),
        declare_class("B"),
        declare_class("C"),
        declare_class("D"),
        sub_class_of("A", "B"),
        sub_class_of("B", "C"),
        sub_class_of("C", "A"),
        malformed(),
        Arc::new(
            Component::from(OntologyId {
                iri: Some(b.iri(format!("{EX}h"))),
                viri: None,
            })
            .into(),
        ),
    ]
}

pub fn annotation_sets() -> Vec<model::Annotations> {
    let mut relative = comment("bad");
    relative.ap = Build::new_arc().annotation_property("rel");
    vec![
        annotations(&[]),
        annotations(&["a"]),
        annotations(&["a", "b"]),
        [relative].into(),
    ]
}

pub fn iris() -> Vec<Iri> {
    vec![
        iri("p"),
        iri("q"),
        iri("p/1"),
        Build::new_arc().iri("relative"),
    ]
}

/// Number of document slots: mostly the two editable documents, sometimes the read-only one or an unknown id.
pub const DOCS: usize = 10;

/// The document slots for the editable documents `a` and `b`, the read-only `ro` and an unknown id.
pub fn doc_slots(a: DocId, b: DocId, ro: DocId) -> [DocId; DOCS] {
    [a, a, a, a, b, b, b, b, ro, DocId::from_raw(99)]
}

pub const PREFIXES: [&str; 4] = ["", "x", "y", "2x"];
pub const NAMESPACES: [&str; 3] = ["http://example.org/", "http://example.org/x#", "relative/"];

pub fn spec() -> impl Strategy<Value = Spec> {
    let comps = comps().len();
    let sets = annotation_sets().len();
    let iris = iris().len();
    let docs = DOCS;
    let id = 0..64usize;
    prop_oneof![
        3 => (0..docs, 0..comps).prop_map(|(d, c)| Spec::Add(d, c)),
        1 => (0..docs, 0..12u64, 0..comps).prop_map(|(d, k, c)| Spec::Restore(d, k, c)),
        3 => id.clone().prop_map(Spec::Remove),
        3 => (id.clone(), 0..comps).prop_map(|(i, c)| Spec::Replace(i, c)),
        2 => (id.clone(), 0..sets).prop_map(|(i, s)| Spec::Annotate(i, s)),
        1 => (0..docs, prop::option::of(0..iris)).prop_map(|(d, i)| Spec::OntologyIri(d, i)),
        1 => (0..docs, prop::option::of(0..iris)).prop_map(|(d, i)| Spec::VersionIri(d, i)),
        1 => (0..docs, 0..PREFIXES.len(), 0..NAMESPACES.len())
            .prop_map(|(d, p, n)| Spec::SetPrefix(d, p, n)),
        1 => (0..docs, 0..PREFIXES.len()).prop_map(|(d, p)| Spec::RemovePrefix(d, p)),
        2 => (prop::collection::vec(id.clone(), 1..3), 0..docs)
            .prop_map(|(i, d)| Spec::Move(i, d)),
        1 => (prop::collection::vec(id, 1..3), 0..docs).prop_map(|(i, d)| Spec::Copy(i, d)),
        1 => prop::option::of(0..docs).prop_map(Spec::Current),
    ]
}

pub fn base() -> impl Strategy<Value = Base> {
    prop_oneof![
        6 => Just(Base::Latest),
        3 => (1..4u64).prop_map(Base::Older),
        1 => Just(Base::Future),
    ]
}

/// The expected revision `base` stands for when the latest one is `latest`.
pub fn expected(base: &Base, latest: Revision) -> Revision {
    match base {
        Base::Latest => latest,
        Base::Older(n) => Revision::from_raw(latest.raw().saturating_sub(*n)),
        Base::Future => Revision::from_raw(latest.raw() + 1),
    }
}

pub fn transaction() -> impl Strategy<Value = (Vec<Spec>, Base)> {
    (prop::collection::vec(spec(), 0..5), base())
}

/// Resolves `specs` against the latest state of `writer`; `seen` holds every id ever shown, so removed ones can
/// be picked again.
pub fn resolve(
    writer: &Writer,
    docs: &[DocId; DOCS],
    seen: &mut Vec<AxiomId>,
    specs: &[Spec],
) -> Vec<Command> {
    let snapshot = writer.snapshot();
    for doc in snapshot.documents() {
        for (key, _) in doc.store().iter() {
            let id = AxiomId { doc: doc.id(), key };
            if !seen.contains(&id) {
                seen.push(id);
            }
        }
    }
    let id = |index: usize| seen[index % seen.len()];
    let comps = comps();
    let sets = annotation_sets();
    let iris = iris();
    specs
        .iter()
        .map(|spec| match spec {
            Spec::Add(d, c) => Command::AddComponent {
                doc: docs[*d],
                component: Arc::clone(&comps[*c]),
            },
            Spec::Restore(d, k, c) => Command::RestoreComponent {
                id: AxiomId {
                    doc: docs[*d],
                    key: AxiomKey::from_raw(*k),
                },
                component: Arc::clone(&comps[*c]),
            },
            Spec::Remove(i) => Command::RemoveComponent { id: id(*i) },
            Spec::Replace(i, c) => Command::ReplaceComponent {
                id: id(*i),
                component: Arc::clone(&comps[*c]),
            },
            Spec::Annotate(i, s) => Command::SetAxiomAnnotations {
                id: id(*i),
                annotations: sets[*s].clone(),
            },
            Spec::OntologyIri(d, i) => Command::SetOntologyIri {
                doc: docs[*d],
                iri: i.map(|i| iris[i].clone()),
            },
            Spec::VersionIri(d, i) => Command::SetVersionIri {
                doc: docs[*d],
                iri: i.map(|i| iris[i].clone()),
            },
            Spec::SetPrefix(d, p, n) => Command::SetPrefix {
                doc: docs[*d],
                prefix: PREFIXES[*p].to_owned(),
                namespace: NAMESPACES[*n].to_owned(),
            },
            Spec::RemovePrefix(d, p) => Command::RemovePrefix {
                doc: docs[*d],
                prefix: PREFIXES[*p].to_owned(),
            },
            Spec::Move(ids, d) => Command::MoveComponents {
                ids: ids.iter().map(|i| id(*i)).collect(),
                to: docs[*d],
            },
            Spec::Copy(ids, d) => Command::CopyComponents {
                ids: ids.iter().map(|i| id(*i)).collect(),
                to: docs[*d],
            },
            Spec::Current(d) => Command::SetCurrentOntology {
                doc: d.map(|d| docs[d]),
            },
        })
        .collect()
}
