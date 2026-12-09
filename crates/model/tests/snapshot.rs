//! Snapshots and revisions of the workspace.

mod common;

use common::{EX, parse};

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;

use camino::Utf8PathBuf;
use horned_owl::model::{Build, ClassExpression, DeclareClass, SubClassOf};
use model::{
    AxiomId, AxiomKey, Comp, Component, DocId, Editable, LoadOptions, ParsedOntology, Revision,
    Snapshot, Workspace, load,
};
use proptest::prelude::*;
use testkit::Group;

fn declare_class(name: &str) -> Comp {
    Component::from(DeclareClass(Build::new_arc().class(format!("{EX}{name}")))).into()
}

fn sub_class_of(sub: &str, sup: &str) -> Comp {
    let b = Build::new_arc();
    Component::from(SubClassOf {
        sub: ClassExpression::Class(b.class(format!("{EX}{sub}"))),
        sup: ClassExpression::Class(b.class(format!("{EX}{sup}"))),
    })
    .into()
}

/// An ontology `o<n>` declaring the classes `names`.
fn ontology(n: u32, names: &[&str]) -> ParsedOntology {
    let decls: String = names
        .iter()
        .map(|name| format!("Declaration(Class(:{name}))\n"))
        .collect();
    parse(&format!("Prefix(:=<{EX}>)\nOntology(<{EX}o{n}>\n{decls})"))
}

fn path(n: u32) -> Utf8PathBuf {
    Utf8PathBuf::from(format!("o{n}.ofn"))
}

/// A deep copy of what a snapshot shows: every document with its path and components.
type Content = BTreeMap<DocId, (Utf8PathBuf, BTreeMap<AxiomKey, Comp>)>;

fn content(snapshot: &Snapshot) -> Content {
    snapshot
        .documents()
        .map(|doc| {
            let comps = doc
                .store()
                .iter()
                .map(|(key, comp)| (key, comp.clone()))
                .collect();
            (doc.id(), (doc.path().to_owned(), comps))
        })
        .collect()
}

fn key_of(snapshot: &Snapshot, doc: DocId, comp: &Comp) -> AxiomKey {
    match snapshot.document(doc).and_then(|d| d.store().find(comp)) {
        Some(key) => key,
        None => panic!("{comp:?} not in {doc}"),
    }
}

fn ok<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(err) => panic!("{err}"),
    }
}

fn some<T>(value: Option<T>, what: &str) -> T {
    match value {
        Some(value) => value,
        None => panic!("no {what}"),
    }
}

/// A workspace with the documents `o1` (classes A, B) and `o2` (class C), committed.
fn two_documents() -> (Workspace, DocId, DocId) {
    let mut ws = Workspace::new();
    let mut change = ws.change();
    let a = change.add_document(path(1), Editable::default(), ontology(1, &["A", "B"]));
    let b = change.add_document(path(2), Editable::default(), ontology(2, &["C"]));
    change.commit();
    (ws, a, b)
}

#[test]
fn reader_sees_old_revision_unchanged() {
    let (mut ws, a, b) = two_documents();
    let old = ws.snapshot();
    let before = content(&old);
    let key_a = key_of(&old, a, &declare_class("A"));
    let key_b = key_of(&old, a, &declare_class("B"));

    let mut change = ws.change();
    let doc = some(change.document_mut(a), "document a");
    let added = ok(doc.store_mut().insert(sub_class_of("A", "B")));
    ok(doc.store_mut().replace(key_a, declare_class("A2")));
    let removed = ok(doc.store_mut().remove(key_b));
    ok(doc.store_mut().restore(key_b, removed));
    ok(doc.store_mut().remove(added));
    ok(doc.store_mut().insert(sub_class_of("B", "A")));
    some(change.remove_document(b), "document b");
    let c = change.add_document(path(3), Editable::default(), ontology(3, &["D"]));
    let new = change.commit();

    assert_eq!(content(&old), before, "the old snapshot is unchanged");
    assert!(new.revision() > old.revision());
    assert_eq!(ws.snapshot().revision(), new.revision());

    let doc_a = some(new.document(a), "document a");
    assert_eq!(doc_a.store().get(key_a), Some(&declare_class("A2")));
    assert_eq!(doc_a.store().get(key_b), Some(&declare_class("B")));
    assert_eq!(doc_a.store().get(added), None);
    assert!(doc_a.store().find(&sub_class_of("B", "A")).is_some());
    assert!(new.document(b).is_none());
    assert!(new.document(c).is_some());
    assert_eq!(
        new.component(AxiomId { doc: a, key: key_a }),
        Some(&declare_class("A2"))
    );
    assert_eq!(
        old.component(AxiomId { doc: a, key: key_a }),
        Some(&declare_class("A"))
    );
    for doc in new.documents() {
        ok(doc.store().check_invariants());
    }
    for doc in old.documents() {
        ok(doc.store().check_invariants());
    }
}

#[test]
fn each_commit_creates_next_revision() {
    let mut ws = Workspace::new();
    assert_eq!(ws.revision(), Revision::from_raw(0));
    assert_eq!(ws.snapshot().revision(), Revision::from_raw(0));
    let mut previous = ws.revision();
    for n in 1..=3 {
        let mut change = ws.change();
        change.add_document(path(n), Editable::default(), ontology(n, &["A"]));
        let snapshot = change.commit();
        assert_eq!(snapshot.revision().raw(), previous.raw() + 1);
        assert_eq!(ws.revision(), snapshot.revision());
        previous = snapshot.revision();
    }
    // Even an empty commit advances the revision; the writer decides whether to commit.
    let snapshot = ws.change().commit();
    assert_eq!(snapshot.revision().raw(), previous.raw() + 1);
}

#[test]
fn dropped_change_is_discarded() {
    let (mut ws, a, b) = two_documents();
    let before = ws.snapshot();
    let content_before = content(&before);
    {
        let mut change = ws.change();
        let doc = some(change.document_mut(a), "document a");
        ok(doc.store_mut().insert(sub_class_of("A", "B")));
        change.remove_document(b);
        change.add_document(path(3), Editable::default(), ontology(3, &["D"]));
    }
    let after = ws.snapshot();
    assert_eq!(after.revision(), before.revision());
    assert_eq!(content(&after), content_before);
}

#[test]
fn change_reads_its_own_writes() {
    let (mut ws, a, b) = two_documents();
    let before = ws.snapshot();
    let mut change = ws.change();
    let doc = some(change.document_mut(a), "document a");
    let key = ok(doc.store_mut().insert(sub_class_of("A", "B")));
    change.remove_document(b);
    let c = change.add_document(path(3), Editable::default(), ontology(3, &["D"]));

    let doc_a = some(change.document(a), "document a");
    assert_eq!(doc_a.store().get(key), Some(&sub_class_of("A", "B")));
    assert!(change.document(b).is_none());
    assert!(change.document(c).is_some());
    let ids: Vec<DocId> = change.documents().map(|doc| doc.id()).collect();
    assert_eq!(ids, vec![a, c]);
    drop(change);

    assert_eq!(content(&ws.snapshot()), content(&before));
}

#[test]
fn untouched_documents_are_shared() {
    let (mut ws, a, b) = two_documents();
    let old = ws.snapshot();
    let mut change = ws.change();
    let doc = some(change.document_mut(a), "document a");
    ok(doc.store_mut().insert(sub_class_of("A", "B")));
    let new = change.commit();

    let old_b = some(old.document(b), "document b");
    let new_b = some(new.document(b), "document b");
    assert!(Arc::ptr_eq(old_b, new_b), "untouched document is shared");
    let old_a = some(old.document(a), "document a");
    let new_a = some(new.document(a), "document a");
    assert!(!Arc::ptr_eq(old_a, new_a), "changed document is copied");
}

#[test]
fn doc_ids_are_never_reissued() {
    let (mut ws, a, b) = two_documents();
    let mut change = ws.change();
    change.remove_document(b);
    change.commit();
    let mut change = ws.change();
    let c = change.add_document(path(3), Editable::default(), ontology(3, &["D"]));
    change.commit();
    assert!(c != a && c != b, "{c} reissued");
    let snapshot = ws.snapshot();
    let doc = some(snapshot.document(c), "document c");
    assert_eq!(doc.id(), c);
    assert_eq!(doc.path(), path(3));
}

#[test]
fn snapshot_is_send_sync() {
    fn assert_send_sync<T: Send + Sync + Clone>() {}
    assert_send_sync::<Snapshot>();
}

#[test]
fn reader_thread_keeps_its_snapshot() {
    let (mut ws, a, _) = two_documents();
    let snapshot = ws.snapshot();
    let expected = content(&snapshot);
    let (go, wait) = mpsc::channel::<()>();
    let reader = thread::spawn(move || {
        // Read once before and once after the writer's commits.
        let first = content(&snapshot);
        let _ = wait.recv();
        (first, content(&snapshot))
    });
    for n in 0..100 {
        let mut change = ws.change();
        let doc = some(change.document_mut(a), "document a");
        ok(doc.store_mut().insert(sub_class_of(&format!("X{n}"), "A")));
        change.commit();
    }
    let _ = go.send(());
    let (first, last) = match reader.join() {
        Ok(result) => result,
        Err(_) => panic!("reader panicked"),
    };
    assert_eq!(first, expected);
    assert_eq!(last, expected);
    let latest = ws.snapshot();
    assert_eq!(
        some(latest.document(a), "document a").store().len(),
        expected[&a].1.len() + 100
    );
}

/// A step of the random test, with indexes into a fixed pool of components and documents.
#[derive(Clone, Debug)]
enum Step {
    Insert(usize, usize),
    Remove(usize, usize),
    Replace(usize, usize, usize),
    Restore(usize, usize, usize),
    AddDocument,
    RemoveDocument(usize),
    Commit,
    Drop,
    Keep,
}

fn pool() -> Vec<Comp> {
    vec![
        declare_class("A"),
        declare_class("B"),
        declare_class("C"),
        sub_class_of("A", "B"),
        sub_class_of("B", "C"),
        sub_class_of("C", "A"),
    ]
}

fn step() -> impl Strategy<Value = Step> {
    let n = pool().len();
    prop_oneof![
        3 => (0..4usize, 0..n).prop_map(|(d, c)| Step::Insert(d, c)),
        2 => (0..4usize, 0..8usize).prop_map(|(d, k)| Step::Remove(d, k)),
        2 => (0..4usize, 0..8usize, 0..n).prop_map(|(d, k, c)| Step::Replace(d, k, c)),
        1 => (0..4usize, 0..8usize, 0..n).prop_map(|(d, k, c)| Step::Restore(d, k, c)),
        1 => Just(Step::AddDocument),
        1 => (0..4usize).prop_map(Step::RemoveDocument),
        2 => Just(Step::Commit),
        1 => Just(Step::Drop),
        2 => Just(Step::Keep),
    ]
}

/// The element of `items` at `index`, wrapping around; `None` if there is none.
fn nth<T: Copy>(items: impl Iterator<Item = T>, index: usize) -> Option<T> {
    let items: Vec<T> = items.collect();
    if items.is_empty() {
        None
    } else {
        Some(items[index % items.len()])
    }
}

/// How a change of the random test ends.
enum End {
    Commit,
    Drop,
    Keep,
}

proptest! {
    #[test]
    fn old_snapshots_survive_random_changes(steps in prop::collection::vec(step(), 1..80)) {
        let pool = pool();
        let mut ws = Workspace::new();
        let mut kept: Vec<(Snapshot, Content)> = Vec::new();
        let mut added = 0u32;
        let mut steps = steps.into_iter().peekable();
        while steps.peek().is_some() {
            let start = ws.revision();
            let mut change = ws.change();
            // Steps run until one ends the change; running out of steps drops it.
            let mut end = End::Drop;
            for step in steps.by_ref() {
                match step {
                    Step::Insert(d, c) => {
                        if let Some(doc) = nth(change.documents().map(|doc| doc.id()), d) {
                            let doc = some(change.document_mut(doc), "document");
                            let _ = doc.store_mut().insert(pool[c].clone());
                        }
                    }
                    Step::Remove(d, k) => {
                        if let Some(doc) = nth(change.documents().map(|doc| doc.id()), d) {
                            let doc = some(change.document_mut(doc), "document");
                            if let Some(key) = nth(doc.store().iter().map(|(key, _)| key), k) {
                                ok(doc.store_mut().remove(key));
                            }
                        }
                    }
                    Step::Replace(d, k, c) => {
                        if let Some(doc) = nth(change.documents().map(|doc| doc.id()), d) {
                            let doc = some(change.document_mut(doc), "document");
                            if let Some(key) = nth(doc.store().iter().map(|(key, _)| key), k) {
                                let _ = doc.store_mut().replace(key, pool[c].clone());
                            }
                        }
                    }
                    Step::Restore(d, k, c) => {
                        if let Some(doc) = nth(change.documents().map(|doc| doc.id()), d) {
                            let doc = some(change.document_mut(doc), "document");
                            let _ = doc.store_mut().restore(AxiomKey::from_raw(k as u64), pool[c].clone());
                        }
                    }
                    Step::AddDocument => {
                        added += 1;
                        change.add_document(path(added), Editable::default(), ontology(added, &["A"]));
                    }
                    Step::RemoveDocument(d) => {
                        if let Some(doc) = nth(change.documents().map(|doc| doc.id()), d) {
                            prop_assert!(change.remove_document(doc).is_some());
                        }
                    }
                    Step::Commit => {
                        end = End::Commit;
                        break;
                    }
                    Step::Drop => {
                        end = End::Drop;
                        break;
                    }
                    Step::Keep => {
                        end = End::Keep;
                        break;
                    }
                }
                for doc in change.documents() {
                    prop_assert!(doc.store().check_invariants().is_ok());
                }
            }
            let expected = match end {
                End::Commit => {
                    change.commit();
                    start.raw() + 1
                }
                End::Drop => {
                    drop(change);
                    start.raw()
                }
                End::Keep => {
                    let snapshot = change.commit();
                    let copy = content(&snapshot);
                    kept.push((snapshot, copy));
                    start.raw() + 1
                }
            };
            prop_assert_eq!(ws.revision().raw(), expected);
            for (snapshot, copy) in &kept {
                prop_assert_eq!(&content(snapshot), copy);
            }
        }
    }
}

/// Measures building go-base in a workspace and single-component commits while an old snapshot is held.
/// Memory is measured externally.
#[test]
#[ignore = "needs `just fetch-all` (GO, about 400 MB); nightly run"]
fn large_document_edit_with_held_snapshot() {
    let entries = testkit::ontologies(Group::Large);
    testkit::require_present(&entries);
    let test_start = std::time::Instant::now();
    for entry in &entries {
        let start = std::time::Instant::now();
        let parsed = ok(load(
            &entry.read(),
            &LoadOptions {
                extension: entry.extension(),
                ..LoadOptions::default()
            },
        ));
        let loading = start.elapsed();
        let mut ws = Workspace::new();
        let start = std::time::Instant::now();
        let mut change = ws.change();
        let doc = change.add_document(
            Utf8PathBuf::from(entry.path.as_str()),
            Editable::default(),
            parsed,
        );
        let held = change.commit();
        let build = start.elapsed();
        let len = some(held.document(doc), "document").store().len();

        let mut times = Vec::new();
        for n in 0..1000 {
            let start = std::time::Instant::now();
            let mut change = ws.change();
            let document = some(change.document_mut(doc), "document");
            ok(document
                .store_mut()
                .insert(sub_class_of(&format!("Measure{n}"), "Measure")));
            change.commit();
            times.push(start.elapsed());
        }
        times.sort();
        let median = times[times.len() / 2];
        let max = times[times.len() - 1];
        // The time since the test started lets an outside memory trace be matched to the phases.
        println!(
            "{entry}: {len} components, load {loading:?}, build {build:?}, commit median {median:?}, max {max:?}, done at {:?}",
            test_start.elapsed()
        );
        assert_eq!(some(held.document(doc), "document").store().len(), len);
        assert!(
            max < std::time::Duration::from_millis(50),
            "writer blocked for {max:?}, limit 50 ms"
        );
    }
}
