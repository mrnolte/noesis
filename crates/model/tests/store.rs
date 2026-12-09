//! Component store: axiom ids and indexes.

mod common;

use common::{EX, parse};

use std::collections::{BTreeMap, BTreeSet};

use camino::Utf8PathBuf;
use horned_owl::model::{
    Annotation, AnnotationValue, Build, ClassExpression, DeclareClass, DeclareNamedIndividual,
    Literal, SubClassOf,
};
use model::{
    AxiomId, AxiomKey, Comp, Component, ComponentKind, ComponentStore, DocId, Document, Editable,
    EntityKind, Iri, Kinded, LoadOptions, ParsedOntology, StoreError, load,
};
use proptest::prelude::*;
use testkit::{Expect, Group};

use testkit::KNOWN_HORNED_GAPS;

fn iri(name: &str) -> Iri {
    Build::new_arc().iri(format!("{EX}{name}"))
}

fn declare_class(name: &str) -> Comp {
    Component::from(DeclareClass(Build::new_arc().class(format!("{EX}{name}")))).into()
}

fn declare_individual(name: &str) -> Comp {
    Component::from(DeclareNamedIndividual(
        Build::new_arc().named_individual(format!("{EX}{name}")),
    ))
    .into()
}

fn sub_class_of(sub: &str, sup: &str) -> Component {
    let b = Build::new_arc();
    SubClassOf {
        sub: ClassExpression::Class(b.class(format!("{EX}{sub}"))),
        sup: ClassExpression::Class(b.class(format!("{EX}{sup}"))),
    }
    .into()
}

/// `component` with one annotation `property "text"`.
fn annotated(component: Component, property: &str, text: &str) -> Comp {
    let b = Build::new_arc();
    Comp {
        component,
        ann: model::Annotations::from([Annotation {
            ap: b.annotation_property(format!("{EX}{property}")),
            av: AnnotationValue::Literal(Literal::Simple {
                literal: text.to_owned(),
            }),
            ann: model::Annotations::new(),
        }]),
    }
}

fn keys(iter: impl Iterator<Item = AxiomKey>) -> BTreeSet<AxiomKey> {
    iter.collect()
}

fn assert_consistent(store: &ComponentStore) {
    if let Err(err) = store.check_invariants() {
        panic!("{err}");
    }
}

const SMALL_ONTOLOGY: &str = r#"Prefix(:=<http://example.org/>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<http://example.org/o>
Declaration(Class(:A))
Declaration(Class(:B))
Declaration(NamedIndividual(:A))
SubClassOf(Annotation(rdfs:comment "why") :A :B)
SubClassOf(:A :B)
AnnotationAssertion(rdfs:label :A "A")
)"#;

fn document(id: u32, parsed: ParsedOntology) -> Document {
    Document::from_parsed(
        DocId::from_raw(id),
        Utf8PathBuf::from(format!("doc{id}.ofn")),
        Editable::default(),
        parsed,
    )
}

#[test]
fn every_component_has_an_id() {
    let parsed = parse(SMALL_ONTOLOGY);
    let components = parsed.components.clone();
    let doc = document(1, parsed);
    let store = doc.store();
    assert_eq!(store.len(), components.len());
    let mut seen = BTreeSet::new();
    for comp in &components {
        let Some(key) = store.find(comp) else {
            panic!("no id for {comp:?}");
        };
        assert_eq!(store.get(key), Some(&**comp));
        assert!(seen.insert(key), "{key:?} given twice");
    }
    let ids: Vec<(AxiomKey, &Comp)> = store.iter().collect();
    assert_eq!(ids.len(), components.len());
    assert!(
        ids.windows(2).all(|w| w[0].0 < w[1].0),
        "iteration in key order"
    );
    assert_eq!(store.ontology_ids().count(), 1);
    assert_consistent(store);
}

#[test]
fn replace_keeps_id_and_updates_indexes() {
    let mut store = ComponentStore::new();
    let old: Comp = sub_class_of("A", "B").into();
    let new: Comp = sub_class_of("A", "C").into();
    let Ok(key) = store.insert(old.clone()) else {
        panic!("insert failed");
    };
    let replaced = store.replace(key, new.clone());
    assert_eq!(replaced.as_deref(), Ok(&old));
    assert_eq!(store.get(key), Some(&new));
    assert_eq!(store.find(&new), Some(key));
    assert_eq!(store.find(&old), None);
    assert!(keys(store.by_iri(&iri("B"))).is_empty());
    assert_eq!(keys(store.by_iri(&iri("C"))), BTreeSet::from([key]));
    assert_eq!(keys(store.by_iri(&iri("A"))), BTreeSet::from([key]));
    assert_eq!(
        keys(store.by_kind(ComponentKind::SubClassOf)),
        BTreeSet::from([key])
    );
    assert!(keys(store.logically_equal(&old.component)).is_empty());
    assert_eq!(
        keys(store.logically_equal(&new.component)),
        BTreeSet::from([key])
    );
    // Replacing a component with itself changes nothing.
    assert_eq!(store.replace(key, new.clone()).as_deref(), Ok(&new));
    assert_eq!(store.len(), 1);
    assert_consistent(&store);
}

#[test]
fn store_clone_is_independent() {
    let mut original = ComponentStore::new();
    let Ok(a) = original.insert(declare_class("A")) else {
        panic!("insert failed");
    };
    let Ok(b) = original.insert(Comp::from(sub_class_of("A", "B"))) else {
        panic!("insert failed");
    };
    let mut copy = original.clone();

    assert!(copy.replace(a, declare_class("C")).is_ok());
    assert!(copy.remove(b).is_ok());
    let Ok(c) = copy.insert(declare_individual("A")) else {
        panic!("insert failed");
    };
    let Ok(d) = original.insert(Comp::from(sub_class_of("B", "A"))) else {
        panic!("insert failed");
    };
    // Each copy counts on its own: a dropped working copy never shows its keys (see `Change`).
    assert_eq!(c, d, "each copy issues its own keys");

    assert_eq!(original.get(a), Some(&declare_class("A")));
    assert_eq!(original.get(b), Some(&sub_class_of("A", "B").into()));
    assert_eq!(original.get(d), Some(&sub_class_of("B", "A").into()));
    assert_eq!(original.len(), 3);
    assert_eq!(keys(original.by_iri(&iri("C"))), BTreeSet::new());
    assert_eq!(copy.get(a), Some(&declare_class("C")));
    assert_eq!(copy.get(b), None);
    assert_eq!(copy.get(c), Some(&declare_individual("A")));
    assert_eq!(copy.len(), 2);
    assert_eq!(keys(copy.by_iri(&iri("B"))), BTreeSet::new());
    assert_consistent(&original);
    assert_consistent(&copy);
}

#[test]
fn removed_id_is_never_reissued() {
    let mut store = ComponentStore::new();
    let comp = declare_class("A");
    let Ok(first) = store.insert(comp.clone()) else {
        panic!("insert failed");
    };
    assert_eq!(store.remove(first).as_deref(), Ok(&comp));
    assert_eq!(store.get(first), None);
    assert_eq!(store.remove(first), Err(StoreError::UnknownKey(first)));
    let Ok(second) = store.insert(comp.clone()) else {
        panic!("insert failed");
    };
    assert_ne!(first, second);
    assert_eq!(store.find(&comp), Some(second));
    assert_consistent(&store);
}

#[test]
fn restore_reinstates_removed_id() {
    let mut store = ComponentStore::new();
    let a = declare_class("A");
    let b = declare_class("B");
    let (Ok(ka), Ok(kb)) = (store.insert(a.clone()), store.insert(b.clone())) else {
        panic!("insert failed");
    };
    let Ok(removed) = store.remove(ka) else {
        panic!("remove failed");
    };
    assert_eq!(store.restore(ka, removed), Ok(()));
    assert_eq!(store.get(ka), Some(&a));
    assert_eq!(store.find(&a), Some(ka));
    assert_eq!(
        store.declarations(&iri("A")).collect::<Vec<_>>(),
        vec![(EntityKind::Class, ka)]
    );
    // Order follows the keys, not the order of the changes.
    let order: Vec<AxiomKey> = store.iter().map(|(k, _)| k).collect();
    assert_eq!(order, vec![ka, kb]);
    assert_consistent(&store);
}

#[test]
fn restore_rejects_live_or_unissued_key() {
    let mut store = ComponentStore::new();
    let Ok(key) = store.insert(declare_class("A")) else {
        panic!("insert failed");
    };
    assert_eq!(
        store.restore(key, declare_class("B")),
        Err(StoreError::KeyInUse(key))
    );
    let unissued = AxiomKey::from_raw(key.raw() + 1000);
    assert_eq!(
        store.restore(unissued, declare_class("B")),
        Err(StoreError::KeyNotIssued(unissued))
    );
    assert_eq!(store.len(), 1);
    assert_consistent(&store);
}

#[test]
fn duplicate_is_rejected() {
    let mut store = ComponentStore::new();
    let a = declare_class("A");
    let b = declare_class("B");
    let (Ok(ka), Ok(kb)) = (store.insert(a.clone()), store.insert(b.clone())) else {
        panic!("insert failed");
    };
    assert_eq!(store.insert(a.clone()), Err(StoreError::Duplicate(ka)));
    assert_eq!(store.replace(kb, a.clone()), Err(StoreError::Duplicate(ka)));
    assert_eq!(store.get(kb), Some(&b));
    // A removed component may be restored only if no equal one was added meanwhile.
    let Ok(removed) = store.remove(ka) else {
        panic!("remove failed");
    };
    let Ok(ka2) = store.insert(a.clone()) else {
        panic!("insert failed");
    };
    assert_eq!(store.restore(ka, removed), Err(StoreError::Duplicate(ka2)));
    assert_eq!(store.len(), 2);
    assert_consistent(&store);
}

#[test]
fn same_component_in_two_documents() {
    let first = document(1, parse(SMALL_ONTOLOGY));
    let second = document(2, parse(SMALL_ONTOLOGY));
    let comp = declare_class("A");
    let (Some(k1), Some(k2)) = (first.store().find(&comp), second.store().find(&comp)) else {
        panic!("component missing");
    };
    let id1 = AxiomId {
        doc: first.id(),
        key: k1,
    };
    let id2 = AxiomId {
        doc: second.id(),
        key: k2,
    };
    assert_ne!(id1, id2);
    assert_eq!(first.store().len(), second.store().len());
}

#[test]
fn puns_survive_removal() {
    let mut store = ComponentStore::new();
    let (Ok(class), Ok(individual)) = (
        store.insert(declare_class("A")),
        store.insert(declare_individual("A")),
    ) else {
        panic!("insert failed");
    };
    assert_eq!(
        store.declarations(&iri("A")).collect::<BTreeSet<_>>(),
        BTreeSet::from([
            (EntityKind::Class, class),
            (EntityKind::NamedIndividual, individual)
        ])
    );
    assert!(store.remove(class).is_ok());
    assert_eq!(
        store.declarations(&iri("A")).collect::<Vec<_>>(),
        vec![(EntityKind::NamedIndividual, individual)]
    );
    assert_eq!(keys(store.by_iri(&iri("A"))), BTreeSet::from([individual]));
    assert_consistent(&store);
}

#[test]
fn logically_equal_finds_all_variants() {
    let mut store = ComponentStore::new();
    let variants = [
        Comp::from(sub_class_of("A", "B")),
        annotated(sub_class_of("A", "B"), "comment", "one"),
        annotated(sub_class_of("A", "B"), "comment", "two"),
    ];
    let mut expected = BTreeSet::new();
    for comp in &variants {
        let Ok(key) = store.insert(comp.clone()) else {
            panic!("insert failed");
        };
        expected.insert(key);
    }
    let Ok(other) = store.insert(Comp::from(sub_class_of("A", "C"))) else {
        panic!("insert failed");
    };
    assert_eq!(
        keys(store.logically_equal(&sub_class_of("A", "B"))),
        expected
    );
    assert_eq!(
        keys(store.logically_equal(&sub_class_of("A", "C"))),
        BTreeSet::from([other])
    );
    // Annotation IRIs are indexed too.
    assert_eq!(
        keys(store.by_iri(&iri("comment"))).len(),
        2,
        "two annotated variants"
    );
    // Removing the first variant leaves the others findable.
    let first = store.find(&variants[0]);
    if let Some(first) = first {
        assert!(store.remove(first).is_ok());
        expected.remove(&first);
    }
    assert_eq!(
        keys(store.logically_equal(&sub_class_of("A", "B"))),
        expected
    );
    assert_consistent(&store);
}

#[test]
fn small_corpus_stores_are_consistent() {
    let entries = testkit::ontologies(Group::Small);
    testkit::require_present(&entries);
    let mut checked = 0;
    for (n, entry) in entries.iter().enumerate() {
        if entry.expect != Expect::Ok
            || entry.is_copy()
            || KNOWN_HORNED_GAPS
                .iter()
                .any(|(path, _)| *path == entry.path)
        {
            continue;
        }
        let parsed = match load(
            &entry.read(),
            &LoadOptions {
                extension: entry.extension(),
                ..LoadOptions::default()
            },
        ) {
            Ok(parsed) => parsed,
            Err(err) => panic!("{entry}: {err}"),
        };
        let components = parsed.components.clone();
        let doc = document(n as u32, parsed);
        let store = doc.store();
        assert_eq!(store.len(), components.len(), "{entry}");
        for comp in &components {
            assert!(store.find(comp).is_some(), "{entry}: no id for {comp:?}");
        }
        if let Err(err) = store.check_invariants() {
            panic!("{entry}: {err}");
        }
        checked += 1;
    }
    assert!(checked > 0, "no corpus file checked");
}

/// A change to a store, with indexes into a fixed pool of components and the issued keys.
#[derive(Clone, Debug)]
enum Op {
    Insert(usize),
    Remove(usize),
    Replace(usize, usize),
    Restore(usize, usize),
}

/// Components that share IRIs, puns and logically equal variants, so every index has collisions.
fn pool() -> Vec<Comp> {
    vec![
        declare_class("A"),
        declare_individual("A"),
        declare_class("B"),
        sub_class_of("A", "B").into(),
        annotated(sub_class_of("A", "B"), "comment", "x"),
        annotated(sub_class_of("A", "B"), "comment", "y"),
        sub_class_of("B", "A").into(),
        annotated(declare_class("A").component, "label", "A"),
    ]
}

fn op() -> impl Strategy<Value = Op> {
    let n = pool().len();
    prop_oneof![
        (0..n).prop_map(Op::Insert),
        (0..16usize).prop_map(Op::Remove),
        (0..16usize, 0..n).prop_map(|(k, c)| Op::Replace(k, c)),
        (0..16usize, 0..n).prop_map(|(k, c)| Op::Restore(k, c)),
    ]
}

/// The key a test op refers to: one of the issued keys, or one never issued.
fn pick(issued: &[AxiomKey], index: usize) -> AxiomKey {
    match issued.get(index) {
        Some(key) => *key,
        None => AxiomKey::from_raw(1_000_000 + index as u64),
    }
}

proptest! {
    #[test]
    fn indexes_match_rebuild(ops in prop::collection::vec(op(), 1..60)) {
        let pool = pool();
        let mut store = ComponentStore::new();
        // Reference model: live keys and their components.
        let mut model: BTreeMap<AxiomKey, Comp> = BTreeMap::new();
        let mut issued: Vec<AxiomKey> = Vec::new();
        for op in ops {
            match op {
                Op::Insert(c) => {
                    let comp = pool[c].clone();
                    let existing = model.iter().find(|(_, v)| **v == comp).map(|(k, _)| *k);
                    match store.insert(comp.clone()) {
                        Ok(key) => {
                            prop_assert_eq!(existing, None);
                            prop_assert!(!issued.contains(&key), "key reissued");
                            issued.push(key);
                            model.insert(key, comp);
                        }
                        Err(err) => prop_assert_eq!(Some(err), existing.map(StoreError::Duplicate)),
                    }
                }
                Op::Remove(k) => {
                    let key = pick(&issued, k);
                    let expected = model.remove(&key);
                    match store.remove(key) {
                        Ok(comp) => prop_assert_eq!(expected.as_ref(), Some(&*comp)),
                        Err(err) => {
                            prop_assert_eq!(expected, None);
                            prop_assert_eq!(err, StoreError::UnknownKey(key));
                        }
                    }
                }
                Op::Replace(k, c) => {
                    let key = pick(&issued, k);
                    let comp = pool[c].clone();
                    let clash = model.iter().find(|(kk, v)| **kk != key && **v == comp).map(|(k, _)| *k);
                    let result = store.replace(key, comp.clone());
                    match (model.contains_key(&key), clash) {
                        (false, _) => prop_assert_eq!(result, Err(StoreError::UnknownKey(key))),
                        (true, Some(other)) => prop_assert_eq!(result, Err(StoreError::Duplicate(other))),
                        (true, None) => {
                            prop_assert!(result.is_ok());
                            model.insert(key, comp);
                        }
                    }
                }
                Op::Restore(k, c) => {
                    let key = pick(&issued, k);
                    let comp = pool[c].clone();
                    let clash = model.iter().find(|(_, v)| **v == comp).map(|(k, _)| *k);
                    let result = store.restore(key, comp.clone());
                    let expected = if model.contains_key(&key) {
                        Err(StoreError::KeyInUse(key))
                    } else if !issued.contains(&key) {
                        Err(StoreError::KeyNotIssued(key))
                    } else if let Some(other) = clash {
                        Err(StoreError::Duplicate(other))
                    } else {
                        Ok(())
                    };
                    prop_assert_eq!(result, expected);
                    if result.is_ok() {
                        model.insert(key, comp);
                    }
                }
            }
            if let Err(err) = store.check_invariants() {
                return Err(TestCaseError::fail(err.to_string()));
            }
            let live: Vec<(AxiomKey, &Comp)> = store.iter().collect();
            let expected: Vec<(AxiomKey, &Comp)> = model.iter().map(|(k, v)| (*k, v)).collect();
            prop_assert_eq!(live, expected);
            for (key, comp) in &model {
                prop_assert_eq!(store.find(comp), Some(*key));
                prop_assert!(store.by_kind(comp.kind()).any(|k| k == *key));
            }
        }
    }
}

/// Many components with all index kinds: declarations, axioms with IRIs, logically equal variants.
fn bulk(n: usize) -> Vec<Comp> {
    (0..n)
        .map(|i| match i % 4 {
            0 => declare_class(&format!("C{i}")),
            1 => sub_class_of(&format!("C{}", i - 1), "Top").into(),
            2 => annotated(sub_class_of(&format!("C{}", i - 2), "Top"), "p", "x"),
            _ => declare_individual(&format!("C{}", i - 3)),
        })
        .collect()
}

fn same_contents(a: &ComponentStore, b: &ComponentStore) -> bool {
    a.iter().eq(b.iter())
}

#[test]
fn bulk_build_matches_inserts() {
    for n in [0, 10, 40_000] {
        let comps = bulk(n);
        let (store, duplicates) = ComponentStore::from_components(comps.clone());
        assert!(duplicates.is_empty());
        assert_consistent(&store);
        let mut one_by_one = ComponentStore::new();
        for comp in comps {
            one_by_one.insert(comp).unwrap();
        }
        assert!(same_contents(&store, &one_by_one), "n = {n}");
        // Keys go on after the loaded ones.
        let mut store = store;
        let mut one_by_one = one_by_one;
        assert_eq!(
            store.insert(declare_class("Later")),
            one_by_one.insert(declare_class("Later"))
        );
    }
}

#[test]
fn bulk_build_drops_duplicates() {
    let mut comps = bulk(40_000);
    comps.push(comps[5].clone());
    comps.insert(3, comps[7].clone());
    let (store, duplicates) = ComponentStore::from_components(comps.clone());
    assert_consistent(&store);
    assert_eq!(duplicates.len(), 2);
    assert_eq!(store.len(), comps.len() - 2);
    let expected: BTreeSet<&Comp> = comps.iter().collect();
    assert_eq!(
        store.iter().map(|(_, c)| c).collect::<BTreeSet<_>>(),
        expected
    );
}

/// The IRI index includes annotations, deduplicates entries and follows removals.
#[test]
fn iris_from_the_index() {
    let mut store = ComponentStore::new();
    let a = store
        .insert(annotated(sub_class_of("A", "B"), "note", "x"))
        .unwrap_or_else(|e| panic!("{e}"));
    store
        .insert(declare_class("A"))
        .unwrap_or_else(|e| panic!("{e}"));
    let names = |store: &ComponentStore| -> BTreeSet<String> {
        store.iris().map(ToString::to_string).collect()
    };
    let all: BTreeSet<String> = ["A", "B", "note"]
        .iter()
        .map(|n| format!("{EX}{n}"))
        .collect();
    assert_eq!(names(&store), all);
    assert!(store.mentions(&iri("note")));
    store.remove(a).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(names(&store), BTreeSet::from([format!("{EX}A")]));
    assert!(!store.mentions(&iri("B")));
}

/// The store finds the components of an anonymous individual by the label of its blank node, and forgets the
/// label with its last component.
#[test]
fn anonymous_individuals_are_indexed_by_label() {
    let build = Build::new_arc();
    let assertion = |class: &str| -> Comp {
        Component::from(horned_owl::model::ClassAssertion {
            ce: ClassExpression::Class(build.class(format!("{EX}{class}"))),
            i: build.anon("_:x").into(),
        })
        .into()
    };
    let mut store = ComponentStore::new();
    let a = store.insert(assertion("A")).unwrap();
    let b = store.insert(assertion("B")).unwrap();
    assert!(store.has_anonymous("x"));
    assert_eq!(keys(store.by_anonymous("x")), BTreeSet::from([a, b]));
    store.remove(a).unwrap();
    assert_eq!(keys(store.by_anonymous("x")), BTreeSet::from([b]));
    store.remove(b).unwrap();
    assert!(!store.has_anonymous("x"));
    assert_consistent(&store);
}

#[test]
fn import_of_finds_the_import_axiom() {
    let doc = document(
        1,
        parse(
            "Prefix(:=<http://example.org/>)
Ontology(<http://example.org/o>
Import(<http://example.org/a>)
Import(<http://example.org/b>)
Declaration(Class(:A))
)",
        ),
    );
    let store = doc.store();
    let key = store
        .import_of("http://example.org/b")
        .unwrap_or_else(|| panic!("no import of b"));
    assert!(matches!(
        &store.get(key).map(|c| &c.component),
        Some(Component::Import(import)) if &*import.0 == "http://example.org/b"
    ));
    assert_eq!(store.import_of("http://example.org/A"), None);
    assert_eq!(store.import_of("http://example.org/c"), None);
}
