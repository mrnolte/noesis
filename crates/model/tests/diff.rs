//! Structural diff and id mapping.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::sync::Arc;

use camino::Utf8PathBuf;
use horned_owl::curie::PrefixMapping;
use horned_owl::io::ofn::writer::AsFunctional;
use horned_owl::model::{
    Annotation, AnnotationValue, Build, ClassExpression, DeclareClass, Literal, SubClassOf,
};
use model::{
    AxiomKey, Comp, Component, ComponentStore, DocDiff, DocId, Document, Editable, Kinded,
    LoadOptions, MatchStage, ParsedOntology, diff, diff_located, load,
};
use proptest::prelude::*;
use testkit::{Expect, Group};

use testkit::KNOWN_HORNED_GAPS;

const EX: &str = "http://example.org/";

fn declare_class(name: &str) -> Comp {
    Component::from(DeclareClass(Build::new_arc().class(format!("{EX}{name}")))).into()
}

fn sub_class_of(sub: &str, sup: &str) -> Component {
    let b = Build::new_arc();
    SubClassOf {
        sub: ClassExpression::Class(b.class(format!("{EX}{sub}"))),
        sup: ClassExpression::Class(b.class(format!("{EX}{sup}"))),
    }
    .into()
}

fn annotation(property: &str, text: &str) -> Annotation<model::ArcStr> {
    Annotation {
        ap: Build::new_arc().annotation_property(format!("{EX}{property}")),
        av: AnnotationValue::Literal(Literal::Simple {
            literal: text.to_owned(),
        }),
        ann: model::Annotations::new(),
    }
}

/// `component` with the annotations `(property, text)`.
fn annotated(component: Component, annotations: &[(&str, &str)]) -> Comp {
    Comp {
        component,
        ann: annotations.iter().map(|(p, t)| annotation(p, t)).collect(),
    }
}

fn plain(component: Component) -> Comp {
    component.into()
}

fn store_of(comps: &[Comp]) -> (ComponentStore, Vec<AxiomKey>) {
    let mut store = ComponentStore::new();
    let keys = comps
        .iter()
        .map(|c| store.insert(c.clone()).unwrap_or_else(|e| panic!("{e}")))
        .collect();
    (store, keys)
}

fn arcs(comps: &[Comp]) -> Vec<Arc<Comp>> {
    comps.iter().cloned().map(Arc::new).collect()
}

/// Components of `store` by key.
fn contents(store: &ComponentStore) -> BTreeMap<AxiomKey, Comp> {
    store.iter().map(|(k, c)| (k, c.clone())).collect()
}

fn apply(store: &mut ComponentStore, diff: &DocDiff) -> Vec<AxiomKey> {
    let added = diff.apply(store).unwrap_or_else(|e| panic!("{e}"));
    if let Err(err) = store.check_invariants() {
        panic!("{err}");
    }
    added
}

#[test]
fn structural_match_keeps_id() {
    let old = [declare_class("A"), plain(sub_class_of("A", "B"))];
    let (mut store, keys) = store_of(&old);
    let new = [
        plain(sub_class_of("A", "B")),
        declare_class("A"),
        declare_class("B"),
    ];
    let d = diff(&store, arcs(&new));
    assert_eq!(d.unchanged, 2);
    assert!(d.changed.is_empty());
    assert!(d.removed.is_empty());
    assert_eq!(d.added, vec![Arc::new(declare_class("B"))]);
    let added = apply(&mut store, &d);
    assert_eq!(store.find(&old[0]), Some(keys[0]));
    assert_eq!(store.find(&old[1]), Some(keys[1]));
    assert_eq!(store.find(&new[2]), Some(added[0]));
}

#[test]
fn annotation_change_matched_logically() {
    let old = annotated(sub_class_of("A", "B"), &[("comment", "old")]);
    let (mut store, keys) = store_of(std::slice::from_ref(&old));
    let new = annotated(sub_class_of("A", "B"), &[("comment", "new")]);
    let d = diff(&store, arcs(std::slice::from_ref(&new)));
    assert_eq!(d.unchanged, 0);
    assert_eq!(d.changed.len(), 1);
    let changed = &d.changed[0];
    assert_eq!((changed.key, changed.stage), (keys[0], MatchStage::Logical));
    assert_eq!((&*changed.old, &*changed.new), (&old, &new));
    assert!(d.removed.is_empty() && d.added.is_empty());
    apply(&mut store, &d);
    assert_eq!(store.find(&new), Some(keys[0]));
}

#[test]
fn annotation_added_and_removed_matched_logically() {
    let bare = plain(sub_class_of("A", "B"));
    let with = annotated(sub_class_of("A", "B"), &[("comment", "why")]);
    let (store, keys) = store_of(std::slice::from_ref(&bare));
    let d = diff(&store, arcs(std::slice::from_ref(&with)));
    assert_eq!(d.changed.len(), 1);
    assert_eq!(d.changed[0].key, keys[0]);

    let (store, keys) = store_of(&[with]);
    let d = diff(&store, arcs(&[bare]));
    assert_eq!(d.changed.len(), 1);
    assert_eq!(d.changed[0].key, keys[0]);
}

#[test]
fn ambiguous_logical_prefers_shared_annotations() {
    let old = [
        annotated(sub_class_of("A", "B"), &[("p", "x")]),
        annotated(sub_class_of("A", "B"), &[("p", "y"), ("q", "z")]),
    ];
    let (store, keys) = store_of(&old);
    let new = annotated(sub_class_of("A", "B"), &[("p", "y"), ("q", "w")]);
    let d = diff(&store, arcs(&[new]));
    assert_eq!(d.changed.len(), 1);
    assert_eq!(
        d.changed[0].key, keys[1],
        "shares `p \"y\"` with the second"
    );
    assert_eq!(d.removed.len(), 1);
    assert_eq!(d.removed[0].0, keys[0]);
}

#[test]
fn ambiguous_logical_then_smallest_key() {
    let old = [
        annotated(sub_class_of("A", "B"), &[("p", "a")]),
        annotated(sub_class_of("A", "B"), &[("p", "b")]),
    ];
    let (store, keys) = store_of(&old);
    let new = annotated(sub_class_of("A", "B"), &[("p", "c")]);
    let d = diff(&store, arcs(&[new]));
    assert_eq!(d.changed.len(), 1);
    assert_eq!(d.changed[0].key, keys[0]);
    assert_eq!(d.removed.len(), 1);
    assert_eq!(d.removed[0].0, keys[1]);
}

/// `diff_located` with the old locations given per key.
fn diff_at(
    store: &ComponentStore,
    old_locations: &HashMap<AxiomKey, &'static str>,
    new: &[(Comp, Option<&'static str>)],
) -> DocDiff {
    diff_located(
        store,
        new.iter().map(|(c, l)| (Arc::new(c.clone()), *l)),
        |key| old_locations.get(&key).copied(),
    )
}

#[test]
fn location_match_keeps_id_of_edited_axiom() {
    let old = [plain(sub_class_of("A", "B")), plain(sub_class_of("C", "D"))];
    let (mut store, keys) = store_of(&old);
    let locations = HashMap::from([(keys[0], "A"), (keys[1], "C")]);
    let edited = plain(sub_class_of("A", "X"));
    let d = diff_at(
        &store,
        &locations,
        &[(edited.clone(), Some("A")), (old[1].clone(), Some("C"))],
    );
    assert_eq!(d.unchanged, 1);
    assert_eq!(d.changed.len(), 1);
    assert_eq!(
        (d.changed[0].key, d.changed[0].stage),
        (keys[0], MatchStage::Location)
    );
    assert!(d.removed.is_empty() && d.added.is_empty());
    apply(&mut store, &d);
    assert_eq!(store.find(&edited), Some(keys[0]));
}

#[test]
fn location_prefers_same_kind() {
    let old = [declare_class("X"), plain(sub_class_of("A", "B"))];
    let (store, keys) = store_of(&old);
    let locations = HashMap::from([(keys[0], "L"), (keys[1], "L")]);
    let d = diff_at(
        &store,
        &locations,
        &[(plain(sub_class_of("A", "C")), Some("L"))],
    );
    assert_eq!(d.changed.len(), 1);
    assert_eq!(d.changed[0].key, keys[1], "same kind wins over smaller key");
    assert_eq!(d.removed.len(), 1);
    assert_eq!(d.removed[0].0, keys[0]);

    let d = diff_at(
        &store,
        &locations,
        &[
            (plain(sub_class_of("A", "C")), Some("L")),
            (declare_class("Y"), Some("L")),
        ],
    );
    let matched: BTreeSet<_> = d.changed.iter().map(|c| (c.key, c.new.kind())).collect();
    assert_eq!(
        matched,
        BTreeSet::from([(keys[0], old[0].kind()), (keys[1], old[1].kind())])
    );
}

#[test]
fn location_without_same_kind_takes_smallest_key() {
    let old = [declare_class("X"), declare_class("Y")];
    let (store, keys) = store_of(&old);
    let locations = HashMap::from([(keys[0], "L"), (keys[1], "L")]);
    let d = diff_at(
        &store,
        &locations,
        &[(plain(sub_class_of("A", "C")), Some("L"))],
    );
    assert_eq!(d.changed.len(), 1);
    assert_eq!(d.changed[0].key, keys[0]);
}

#[test]
fn location_never_steals_earlier_match() {
    let old = [
        annotated(sub_class_of("A", "B"), &[("p", "x")]),
        plain(sub_class_of("C", "D")),
    ];
    let (store, keys) = store_of(&old);
    let locations = HashMap::from([(keys[0], "L1"), (keys[1], "L2")]);
    // The structural match and the logical match come first, whatever the locations say.
    let d = diff_at(
        &store,
        &locations,
        &[
            (plain(sub_class_of("C", "D")), Some("L1")),
            (annotated(sub_class_of("A", "B"), &[("p", "y")]), Some("L2")),
            (plain(sub_class_of("E", "F")), Some("L1")),
        ],
    );
    assert_eq!(d.unchanged, 1);
    assert_eq!(d.changed.len(), 1);
    assert_eq!(
        (d.changed[0].key, d.changed[0].stage),
        (keys[0], MatchStage::Logical)
    );
    assert_eq!(d.added, vec![Arc::new(plain(sub_class_of("E", "F")))]);
    assert!(d.removed.is_empty());
}

#[test]
fn no_location_no_location_match() {
    let old = [plain(sub_class_of("A", "B"))];
    let (store, keys) = store_of(&old);
    let locations = HashMap::from([(keys[0], "L")]);
    let d = diff_at(&store, &locations, &[(plain(sub_class_of("A", "X")), None)]);
    assert!(d.changed.is_empty());
    assert_eq!(d.removed.len(), 1);
    assert_eq!(d.added.len(), 1);
}

#[test]
fn unmatched_are_removed_and_added() {
    let old = [declare_class("A"), plain(sub_class_of("A", "B"))];
    let (mut store, keys) = store_of(&old);
    let new = [declare_class("A"), plain(sub_class_of("A", "C"))];
    let d = diff(&store, arcs(&new));
    assert_eq!(d.unchanged, 1);
    assert!(d.changed.is_empty());
    assert_eq!(d.removed, vec![(keys[1], Arc::new(old[1].clone()))]);
    assert_eq!(d.added, vec![Arc::new(new[1].clone())]);
    let added = apply(&mut store, &d);
    assert_eq!(store.find(&new[0]), Some(keys[0]));
    assert!(added[0] > keys[1], "a new id, never an old one");
    assert_eq!(store.get(keys[1]), None);
}

#[test]
fn scoped_diff_keeps_components_out_of_scope() {
    let old = [
        declare_class("A"),
        plain(sub_class_of("A", "B")),
        annotated(sub_class_of("C", "D"), &[("p", "x")]),
        plain(sub_class_of("E", "F")),
    ];
    let (mut store, keys) = store_of(&old);
    // Only the last two were read again: one with new annotations, one edited in place, one new.
    let scope = BTreeSet::from([keys[2], keys[3]]);
    let locations = HashMap::from([(keys[1], "L"), (keys[3], "L")]);
    let new = [
        (
            Arc::new(annotated(sub_class_of("C", "D"), &[("p", "y")])),
            None,
        ),
        (Arc::new(plain(sub_class_of("E", "G"))), Some("L")),
        // Equal to a stored component out of scope: unchanged, not added.
        (Arc::new(declare_class("A")), None),
    ];
    let d = model::diff_scoped(&store, &scope, new, |key| locations.get(&key).copied());
    assert_eq!(d.unchanged, 1);
    let changed: Vec<_> = d.changed.iter().map(|c| (c.key, c.stage)).collect();
    assert_eq!(
        changed,
        vec![
            (keys[2], MatchStage::Logical),
            (keys[3], MatchStage::Location)
        ],
        "the out-of-scope component at the same location is not taken"
    );
    assert!(d.removed.is_empty() && d.added.is_empty());
    apply(&mut store, &d);
    assert_eq!(store.get(keys[1]), Some(&old[1]), "out of scope stays");

    // A scoped component without a match goes; nothing out of scope does.
    let (store, keys) = store_of(&old);
    let d = model::diff_scoped(
        &store,
        &BTreeSet::from([keys[3]]),
        Vec::<(Arc<Comp>, Option<()>)>::new(),
        |_| None,
    );
    assert_eq!(d.removed, vec![(keys[3], Arc::new(old[3].clone()))]);
}

#[test]
fn duplicates_in_new_version_merged() {
    let old = [declare_class("A")];
    let (mut store, _) = store_of(&old);
    let new = [
        declare_class("A"),
        declare_class("A"),
        plain(sub_class_of("A", "C")),
        plain(sub_class_of("A", "C")),
    ];
    let d = diff(&store, arcs(&new));
    assert_eq!(d.unchanged, 1);
    assert_eq!(d.added, vec![Arc::new(new[2].clone())]);
    apply(&mut store, &d);
    assert_eq!(store.len(), 2);
}

#[test]
fn identical_or_empty_diff_is_empty() {
    let old = [declare_class("A"), plain(sub_class_of("A", "B"))];
    let (store, _) = store_of(&old);
    let d = diff(&store, arcs(&old));
    assert!(d.is_empty());
    assert_eq!(d.unchanged, 2);
    let d = diff(&ComponentStore::new(), Vec::new());
    assert!(d.is_empty());
}

#[test]
fn result_independent_of_input_order() {
    let old = [
        annotated(sub_class_of("A", "B"), &[("p", "1")]),
        annotated(sub_class_of("A", "B"), &[("p", "2")]),
        annotated(sub_class_of("A", "B"), &[("p", "3")]),
        declare_class("X"),
        plain(sub_class_of("C", "D")),
        plain(sub_class_of("E", "F")),
    ];
    let (store, keys) = store_of(&old);
    let locations = HashMap::from([(keys[4], "L"), (keys[5], "L")]);
    let new = vec![
        (annotated(sub_class_of("A", "B"), &[("p", "4")]), None),
        (annotated(sub_class_of("A", "B"), &[("p", "5")]), None),
        (declare_class("X"), None),
        (plain(sub_class_of("C", "G")), Some("L")),
        (plain(sub_class_of("E", "H")), Some("L")),
        (plain(sub_class_of("I", "J")), Some("L")),
    ];
    let expected = diff_at(&store, &locations, &new);
    let mut permuted = new.clone();
    for shift in 1..new.len() {
        permuted.rotate_left(1);
        assert_eq!(
            diff_at(&store, &locations, &permuted),
            expected,
            "rotation {shift}"
        );
        let mut reversed = permuted.clone();
        reversed.reverse();
        assert_eq!(
            diff_at(&store, &locations, &reversed),
            expected,
            "reversed {shift}"
        );
    }
}

/// Large inputs look components up on several threads; the result is the same as for small ones.
#[test]
fn large_input_matches_like_small() {
    let n = 40_000;
    let old: Vec<Comp> = (0..n)
        .map(|i| annotated(sub_class_of(&format!("C{i}"), "D"), &[("p", "1")]))
        .collect();
    let (mut store, keys) = store_of(&old);
    // Every 1000th changes its annotation, the one after it is removed, 10 are added at the end.
    let new: Vec<Comp> = (0..n + 10)
        .filter(|i| *i >= n || i % 1000 != 1)
        .map(|i| match i % 1000 {
            0 if i < n => annotated(sub_class_of(&format!("C{i}"), "D"), &[("p", "2")]),
            _ => annotated(sub_class_of(&format!("C{i}"), "D"), &[("p", "1")]),
        })
        .collect();
    let d = diff(&store, arcs(&new));
    let changed: Vec<_> = d.changed.iter().map(|c| c.key).collect();
    let removed: Vec<_> = d.removed.iter().map(|(k, _)| *k).collect();
    assert_eq!(
        changed,
        (0..n).step_by(1000).map(|i| keys[i]).collect::<Vec<_>>()
    );
    assert_eq!(
        removed,
        (1..n).step_by(1000).map(|i| keys[i]).collect::<Vec<_>>()
    );
    assert_eq!(d.added.len(), 10);
    assert_eq!(d.unchanged, n - changed.len() - removed.len());
    apply(&mut store, &d);
    assert_eq!(store.len(), new.len());
}

#[test]
fn apply_is_atomic() {
    let old = [declare_class("A"), plain(sub_class_of("A", "B"))];
    let (mut store, keys) = store_of(&old);
    let d = diff(&store, arcs(&[declare_class("A"), declare_class("C")]));
    // The store moved on since the diff: the component to remove is gone already.
    store.remove(keys[1]).unwrap();
    let before = contents(&store);
    assert!(d.apply(&mut store).is_err());
    assert_eq!(contents(&store), before);
    store.check_invariants().unwrap();
}

fn load_corpus(entry: &testkit::Entry) -> ParsedOntology {
    load(
        &entry.read(),
        &LoadOptions {
            extension: entry.extension(),
            ..LoadOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{entry}: {e}"))
}

fn document(entry: &testkit::Entry, parsed: ParsedOntology) -> Document {
    Document::from_parsed(
        DocId::from_raw(0),
        Utf8PathBuf::from(entry.path.as_str()),
        Editable::default(),
        parsed,
    )
}

#[test]
fn identical_versions_keep_all_ids() {
    let entries = testkit::ontologies(Group::Small);
    testkit::require_present(&entries);
    for entry in entries
        .iter()
        .filter(|e| e.expect == Expect::Ok && !KNOWN_HORNED_GAPS.iter().any(|(p, _)| *p == e.path))
        .filter(|e| !e.is_copy())
    {
        let doc = document(entry, load_corpus(entry));
        let again = load_corpus(entry);
        let d = diff(doc.store(), again.components);
        assert!(d.is_empty(), "{entry}: {d:?}");
        assert_eq!(d.unchanged, doc.store().len(), "{entry}");
    }
}

/// Renders a diff without keys (they depend on the loader's set order) in functional syntax.
fn render(d: &DocDiff, prefixes: &PrefixMapping) -> String {
    let ofn = |c: &Comp| c.as_functional_with_prefixes(prefixes).to_string();
    let mut changed: Vec<String> = d
        .changed
        .iter()
        .map(|c| format!("~ {:?}\n  - {}\n  + {}", c.stage, ofn(&c.old), ofn(&c.new)))
        .collect();
    changed.sort();
    let mut removed: Vec<String> = d
        .removed
        .iter()
        .map(|(_, c)| format!("- {}", ofn(c)))
        .collect();
    removed.sort();
    let mut out = format!("unchanged {}\n", d.unchanged);
    for line in changed.iter().chain(&removed) {
        let _ = writeln!(out, "{line}");
    }
    for c in &d.added {
        let _ = writeln!(out, "+ {}", ofn(c));
    }
    out
}

#[test]
fn diff_snapshot() {
    let entries = testkit::ontologies(Group::Small);
    let find = |path: &str| {
        entries
            .iter()
            .find(|e| e.path == path)
            .unwrap_or_else(|| panic!("{path} not in the manifest"))
    };
    let v1 = find("acme-mfg/ontologies/mfg.ttl");
    let v2 = find("diff/mfg-v2.ttl");
    testkit::require_present(&[v1.clone(), v2.clone()]);
    let doc = document(v1, load_corpus(v1));
    let d = diff(doc.store(), load_corpus(v2).components);
    let mut prefixes = PrefixMapping::default();
    for (name, ns) in [
        ("", "https://w3id.org/acme/mfg#"),
        ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
        ("dcterms", "http://purl.org/dc/terms/"),
        ("xsd", "http://www.w3.org/2001/XMLSchema#"),
        ("obo", "http://purl.obolibrary.org/obo/"),
    ] {
        prefixes.add_prefix(name, ns).unwrap();
    }
    insta::assert_snapshot!(render(&d, &prefixes));
}

// Property: diff plus apply turns the old version into the new one, and every component in both keeps its id.

fn universe() -> Vec<Comp> {
    let classes = ["A", "B", "C"];
    let mut all = Vec::new();
    for c in classes {
        all.push(declare_class(c));
    }
    for sub in classes {
        for sup in classes {
            all.push(plain(sub_class_of(sub, sup)));
            all.push(annotated(sub_class_of(sub, sup), &[("p", "1")]));
            all.push(annotated(sub_class_of(sub, sup), &[("p", "2")]));
            all.push(annotated(sub_class_of(sub, sup), &[("p", "1"), ("q", "1")]));
        }
    }
    all
}

fn version() -> impl Strategy<Value = Vec<(usize, Option<u8>)>> {
    let n = universe().len();
    proptest::collection::vec((0..n, proptest::option::of(0u8..3)), 0..20)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn apply_reaches_new_version(old in version(), new in version()) {
        let all = universe();
        let mut store = ComponentStore::new();
        let mut old_locations = HashMap::new();
        let mut old_keys = HashMap::new();
        for (i, location) in &old {
            if let Ok(key) = store.insert(all[*i].clone()) {
                old_keys.insert(*i, key);
                if let Some(l) = location {
                    old_locations.insert(key, *l);
                }
            }
        }
        let d = diff_located(
            &store,
            new.iter().map(|(i, l)| (Arc::new(all[*i].clone()), *l)),
            |key| old_locations.get(&key).copied(),
        );
        let added = d.apply(&mut store).unwrap();
        prop_assert!(store.check_invariants().is_ok());
        prop_assert_eq!(added.len(), d.added.len());

        let expected: BTreeSet<&Comp> = new.iter().map(|(i, _)| &all[*i]).collect();
        let actual: BTreeSet<&Comp> = store.iter().map(|(_, c)| c).collect();
        prop_assert_eq!(actual, expected);
        for (i, key) in &old_keys {
            if new.iter().any(|(j, _)| j == i) {
                prop_assert_eq!(store.find(&all[*i]), Some(*key), "unchanged component keeps its id");
            }
        }
        prop_assert_eq!(d.unchanged + d.changed.len() + d.added.len(), store.len());
    }
}
