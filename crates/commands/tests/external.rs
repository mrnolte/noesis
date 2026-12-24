//! Changes of documents outside the writer: files changed, added, deleted or renamed on disk. One
//! revision without an undo step; the undo steps of changed documents go; a change planned on an older
//! version is refused as a whole.

use std::collections::BTreeSet;
use std::sync::Arc;

use camino::Utf8PathBuf;
use commands::save::{self, SaveJob, SaveOptions, SaveRecord};
use commands::{
    AddedDocument, Command, ConflictCause, ExternalChange, ExternalRejection, MovedDocument,
    Rejection, Reloaded, Touch, Unsaved, Writer,
};
use model::{DocId, Document, Editable, ParsedOntology};
use proptest::prelude::*;

mod common;

use common::*;

fn version(writer: &Writer, doc: DocId) -> Arc<Document> {
    writer
        .snapshot()
        .document(doc)
        .cloned()
        .unwrap_or_else(|| panic!("no {doc}"))
}

/// `doc` read again as `parsed`, diffed against its latest version.
fn reloaded(writer: &Writer, doc: DocId, parsed: ParsedOntology) -> Reloaded {
    Reloaded::new(version(writer, doc), parsed, false)
}

/// Reloads each document as its parsed version, in one external change; unsaved changes go.
fn reload(writer: &mut Writer, docs: Vec<(DocId, ParsedOntology)>) -> commands::ExternalApplied {
    let docs = docs
        .into_iter()
        .map(|(doc, parsed)| reloaded(writer, doc, parsed))
        .collect();
    let change = ExternalChange {
        reloaded: docs,
        unsaved: Unsaved::Discard,
        ..ExternalChange::default()
    };
    writer
        .apply_external(change)
        .unwrap_or_else(|r| panic!("{r}"))
}

fn add_to(writer: &mut Writer, doc: DocId, name: &str) {
    apply(
        writer,
        vec![Command::AddComponent {
            doc,
            component: declare_class(name),
        }],
    );
}

#[test]
fn external_change_applies_diffs_in_one_revision_without_undo_step() {
    let (mut writer, a, b, _) = writer();
    let kept = key_of(&writer.snapshot(), a, &declare_class("A"));
    let before = writer.revision();
    let undo = writer.undo_state();
    let applied = reload(
        &mut writer,
        vec![(a, ontology(0, &["A", "X"])), (b, ontology(1, &["C", "Y"]))],
    );
    assert_eq!(writer.revision().raw(), before.raw() + 1, "one revision");
    assert_eq!(writer.undo_state(), undo, "reloading is no undo step");
    let snapshot = writer.snapshot();
    assert_eq!(
        key_of(&snapshot, a, &declare_class("A")),
        kept,
        "unchanged components keep their keys"
    );
    let x = key_of(&snapshot, a, &declare_class("X"));
    let y = key_of(&snapshot, b, &declare_class("Y"));
    assert!(
        snapshot
            .document(a)
            .is_some_and(|d| d.store().find(&declare_class("B")).is_none())
    );
    let changed = &applied.changed;
    assert_eq!(changed.added, BTreeSet::from([x, y]));
    assert_eq!(changed.removed.len(), 1);
    assert!(changed.replaced.is_empty());
    assert_eq!(changed.documents(), BTreeSet::from([a, b]));
    assert!(
        changed.undo_forgotten.is_empty(),
        "there was nothing to forget"
    );
    assert_consistent(&snapshot);
}

#[test]
fn external_change_sets_file_prefixes_and_header() {
    let (mut writer, a, ..) = writer();
    let parsed = parse(&format!(
        "Prefix(:=<{EX}>)\nPrefix(ex:=<{EX}x#>)\nOntology(<{EX}renamed>\nDeclaration(Class(:A))\nDeclaration(Class(:B)))"
    ));
    let file = parsed.file.clone();
    let applied = reload(&mut writer, vec![(a, parsed)]);
    let doc = version(&writer, a);
    assert_eq!(doc.file(), &file);
    assert_eq!(doc.prefixes().get("ex"), Some(&*format!("{EX}x#")));
    assert!(applied.changed.headers.contains(&a));
    assert!(applied.changed.prefixes.contains(&(a, "ex".to_owned())));
}

#[test]
fn external_change_is_atomic_when_one_diff_is_stale() {
    let (mut writer, a, b, _) = writer();
    let change = ExternalChange {
        reloaded: vec![
            reloaded(&writer, a, ontology(0, &["A", "X"])),
            reloaded(&writer, b, ontology(1, &["Y"])),
        ],
        ..ExternalChange::default()
    };
    // A command between reading the files and applying them.
    add_to(&mut writer, b, "Z");
    let before = content(&writer.snapshot());
    let revision = writer.revision();
    assert_eq!(
        writer.apply_external(change).err(),
        Some(ExternalRejection::Stale(b))
    );
    assert_eq!(writer.revision(), revision);
    assert_eq!(
        content(&writer.snapshot()),
        before,
        "a is not changed either"
    );
}

#[test]
fn external_change_on_read_only_document() {
    let (mut writer, _, _, ro) = writer();
    reload(&mut writer, vec![(ro, ontology(2, &["E"]))]);
    let snapshot = writer.snapshot();
    key_of(&snapshot, ro, &declare_class("E"));
}

#[test]
fn external_change_forgets_undo_of_changed_documents_only() {
    let (mut writer, a, b, _) = writer();
    add_to(&mut writer, b, "X");
    add_to(&mut writer, a, "Y");
    add_to(&mut writer, a, "Z");
    assert_eq!(writer.undo_state().undo_len, 3);
    let applied = reload(&mut writer, vec![(a, ontology(0, &["A"]))]);
    assert_eq!(applied.changed.undo_forgotten, BTreeSet::from([a]));
    assert_eq!(writer.undo_state().undo_len, 1, "the step on b stays");
    let undone = writer.undo().unwrap_or_else(|r| panic!("{r}"));
    assert!(undone.is_some_and(|applied| applied.changed.documents() == BTreeSet::from([b])));
}

#[test]
fn external_change_resets_dirty_and_saved_base() {
    let (mut writer, a, ..) = writer();
    add_to(&mut writer, a, "Y");
    assert!(version(&writer, a).dirty());
    reload(&mut writer, vec![(a, ontology(0, &["A", "X"]))]);
    assert!(
        !version(&writer, a).dirty(),
        "the document is the file again"
    );
    // The new version is the base of the dirty flag: changing and changing back is clean.
    add_to(&mut writer, a, "W");
    assert!(version(&writer, a).dirty());
    writer.undo().unwrap_or_else(|r| panic!("{r}"));
    assert!(!version(&writer, a).dirty());
}

#[test]
fn file_as_known_changes_nothing() {
    let (mut writer, a, b, _) = writer();
    add_to(&mut writer, b, "Y");
    let revision = writer.revision();
    let undo = writer.undo_state();
    // The bytes are the file the document was read from: its own write, or a touch without change.
    let applied = reload(&mut writer, vec![(a, ontology(0, &["A", "B"]))]);
    assert!(applied.changed.is_empty());
    assert_eq!(writer.revision(), revision, "no revision");
    assert_eq!(writer.undo_state(), undo);
}

#[test]
fn command_planned_before_external_change_conflicts() {
    let (mut writer, a, ..) = writer();
    let b_class = key_of(&writer.snapshot(), a, &declare_class("B"));
    let planned = tx(&writer, vec![Command::RemoveComponent { id: b_class }]);
    reload(&mut writer, vec![(a, ontology(0, &["A"]))]);
    match writer.apply(planned) {
        Err(Rejection::Conflict {
            cause: ConflictCause::Overlap(overlap),
            ..
        }) => assert_eq!(overlap, vec![Touch::Component(b_class)]),
        other => panic!("expected a conflict, got {other:?}"),
    }
}

#[test]
fn added_removed_and_moved_documents_in_one_revision() {
    let (mut writer, a, b, ro) = writer();
    add_to(&mut writer, b, "X");
    apply(
        &mut writer,
        vec![Command::SetCurrentOntology { doc: Some(a) }],
    );
    let revision = writer.revision();
    let undo = writer.undo_state();
    let applied = writer
        .apply_external(ExternalChange {
            added: vec![AddedDocument {
                path: Utf8PathBuf::from("o3.ofn"),
                editable: Editable::default(),
                parsed: ontology(3, &["N"]),
                pending: false,
                replaces: None,
            }],
            removed: BTreeSet::from([a, ro]),
            moved: vec![commands::MovedDocument {
                doc: b,
                path: Utf8PathBuf::from("renamed.ofn"),
                editable: Editable::default(),
            }],
            ..ExternalChange::default()
        })
        .unwrap_or_else(|r| panic!("{r}"));
    assert_eq!(writer.revision().raw(), revision.raw() + 1);
    let [Some(new)] = applied.added[..] else {
        panic!("{:?}", applied.added)
    };
    let snapshot = writer.snapshot();
    let ids: BTreeSet<DocId> = snapshot.documents().map(|d| d.id()).collect();
    assert_eq!(ids, BTreeSet::from([b, new]));
    assert!(new.raw() > ro.raw(), "a new id");
    assert_eq!(
        snapshot.document(b).map(|d| d.path().as_str()),
        Some("renamed.ofn")
    );
    let changed = &applied.changed;
    assert_eq!(changed.documents_added, BTreeSet::from([new]));
    assert_eq!(changed.documents_removed, BTreeSet::from([a, ro]));
    assert_eq!(changed.moved, BTreeSet::from([b]));
    assert!(changed.current_ontology);
    assert_eq!(
        writer.undo_state(),
        undo,
        "a move keeps the undo steps of b"
    );
}

#[test]
fn unknown_document_is_stale() {
    let (mut writer, a, ..) = writer();
    let change = ExternalChange {
        reloaded: vec![reloaded(&writer, a, ontology(0, &["A"]))],
        ..ExternalChange::default()
    };
    writer.remove_documents(&BTreeSet::from([a]));
    assert_eq!(
        writer.apply_external(change).err(),
        Some(ExternalRejection::Stale(a))
    );
}

const TURTLE: &str =
    "@prefix : <http://example.org/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n";

fn turtle(classes: &[&str]) -> String {
    let mut text = TURTLE.to_owned();
    for class in classes {
        text.push_str(&format!(":{class} a owl:Class .\n"));
    }
    text
}

/// Reads `text` like opening does: the components, with the source text still to map.
fn pending(text: &str) -> (ParsedOntology, syntax::PendingSource) {
    let tree =
        syntax::parse(syntax::SyntaxLanguage::Turtle, text).unwrap_or_else(|e| panic!("{e}"));
    syntax::read_tree_pending(tree, &[]).unwrap_or_else(|e| panic!("{e}"))
}

/// Maps `source` on the latest version of `doc` and hands it to the writer.
fn attach(
    writer: &mut Writer,
    doc: DocId,
    source: syntax::PendingSource,
    components: &[Arc<model::Comp>],
) -> bool {
    let version = version(writer, doc);
    let store = version.store();
    let text = source
        .into_source_text(components, |c| store.find(c), &|| false)
        .unwrap_or_else(|| panic!("not mapped"));
    writer.attach_source(doc, &version, text).is_some()
}

#[test]
fn reloaded_text_is_pending_until_mapped() {
    let (parsed, source) = pending(&turtle(&["A"]));
    let components = parsed.components.clone();
    let mut writer = Writer::new();
    let doc = writer.add_document_pending("o.ttl".into(), Editable::default(), parsed, &source);
    assert!(attach(&mut writer, doc, source, &components));
    assert!(writer.sources().get(doc).is_some());

    let (mut parsed, source) = pending(&turtle(&["A", "B"]));
    parsed.prefixes = Some(source.prefixes());
    let components = parsed.components.clone();
    let applied = writer
        .apply_external(ExternalChange {
            reloaded: vec![Reloaded::new(version(&writer, doc), parsed, true)],
            ..ExternalChange::default()
        })
        .unwrap_or_else(|r| panic!("{r}"));
    assert!(applied.changed.texts.contains(&doc));
    assert!(writer.is_pending(doc), "the new text is mapped as a task");
    assert!(
        writer.sources().get(doc).is_none(),
        "the old text no longer fits"
    );
    assert!(attach(&mut writer, doc, source, &components));
    assert!(!writer.is_pending(doc));
    let text = writer.sources().get(doc).map(|s| s.text().to_string());
    assert_eq!(text.as_deref(), Some(&*turtle(&["A", "B"])));
    assert!(!version(&writer, doc).dirty());
}

#[test]
fn text_mapped_on_the_file_before_is_refused() {
    let (parsed, old) = pending(&turtle(&["A"]));
    let components = parsed.components.clone();
    let mut writer = Writer::new();
    let doc = writer.add_document_pending("o.ttl".into(), Editable::default(), parsed, &old);
    // The mapping from opening runs on this version.
    let opened = version(&writer, doc);
    // Only a comment changes: the components stay, the text does not.
    let changed = format!("# a comment\n{}", turtle(&["A"]));
    let (mut parsed, new) = pending(&changed);
    parsed.prefixes = Some(new.prefixes());
    writer
        .apply_external(ExternalChange {
            reloaded: vec![Reloaded::new(version(&writer, doc), parsed, true)],
            ..ExternalChange::default()
        })
        .unwrap_or_else(|r| panic!("{r}"));
    assert!(writer.is_pending(doc));
    let store = opened.store();
    let text = old
        .into_source_text(&components, |c| store.find(c), &|| false)
        .unwrap_or_else(|| panic!("not mapped"));
    assert_eq!(
        writer.attach_source(doc, &opened, text),
        None,
        "the mapping from opening belongs to the old file"
    );
    assert!(attach(&mut writer, doc, new, &components));
}

/// A Turtle document with its source text, and the file it was read from changed outside to `outside`.
fn typed_document(outside: &str) -> (Writer, DocId, ParsedOntology) {
    let mut writer = Writer::new();
    let text = turtle(&["A"]);
    let doc = common::input::read_document(&mut writer, model::Format::Turtle, &text);
    let (mut parsed, source) = syntax::read_tolerant(syntax::SyntaxLanguage::Turtle, outside, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    parsed.prefixes = Some(source.prefixes());
    parsed.file = model::FileState::of(outside.as_bytes());
    (writer, doc, parsed)
}

fn type_comment(writer: &mut Writer, doc: DocId, comment: &str) {
    let end = common::input::text_of(writer, doc).len();
    common::input::input(
        writer,
        doc,
        syntax::TextEdit {
            range: end..end,
            text: format!("# {comment}\n"),
        },
    );
}

/// Saves `doc` up to the record: the job as written to its file.
fn written(writer: &Writer, doc: DocId) -> SaveJob {
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    save::prepare(&snapshot, &sources, doc, &SaveOptions::default(), &[])
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("nothing to save"))
}

#[test]
fn a_save_written_before_the_file_was_read_again_is_not_recorded() {
    let outside = format!("{}# outside\n", turtle(&["A"]));
    let (mut writer, doc, parsed) = typed_document(&outside);
    type_comment(&mut writer, doc, "mine");
    let job = written(&writer, doc);
    let planned = reloaded(&writer, doc, parsed);
    writer
        .apply_external(ExternalChange {
            reloaded: vec![planned],
            unsaved: Unsaved::Discard,
            ..ExternalChange::default()
        })
        .unwrap_or_else(|r| panic!("{r}"));
    let (read, revision) = (version(&writer, doc), writer.revision());
    let record = writer.mark_saved(&job, model::FileState::of(&job.bytes));
    assert_eq!(record, SaveRecord::Superseded);
    assert_eq!(writer.revision(), revision);
    assert!(Arc::ptr_eq(&version(&writer, doc), &read));
    assert!(!read.dirty());
    assert_eq!(
        read.file().hash,
        model::FileState::of(outside.as_bytes()).hash
    );
    let base = writer
        .saved_version(doc)
        .unwrap_or_else(|| panic!("no base"));
    assert!(Arc::ptr_eq(base.version(), &read), "the base of a merge");
}

#[test]
fn a_save_counts_for_a_document_moved_meanwhile_and_not_for_a_removed_one() {
    for removed in [false, true] {
        let (mut writer, doc, _) = typed_document("");
        type_comment(&mut writer, doc, "mine");
        let job = written(&writer, doc);
        let known = version(&writer, doc);
        if removed {
            writer.remove_documents(&BTreeSet::from([doc]));
        } else {
            writer
                .apply_external(ExternalChange {
                    moved: vec![MovedDocument {
                        doc,
                        path: "moved.ttl".into(),
                        editable: known.editable(),
                    }],
                    ..ExternalChange::default()
                })
                .unwrap_or_else(|r| panic!("{r}"));
        }
        let state = model::FileState::of(&job.bytes);
        let record = writer.mark_saved(&job, state.clone());
        if removed {
            assert_eq!(record, SaveRecord::Removed);
            assert!(writer.snapshot().document(doc).is_none());
        } else {
            assert_eq!(record, SaveRecord::Recorded);
            let now = version(&writer, doc);
            assert_eq!((now.path().as_str(), now.dirty()), ("moved.ttl", false));
            assert_eq!(*now.file(), state);
        }
    }
}

#[test]
fn reload_planned_before_a_comment_edit_is_stale() {
    let outside = format!("{}# outside\n", turtle(&["A"]));
    // Clean when planned, and dirty already when planned.
    for typed_before in [0, 1] {
        let (mut writer, doc, parsed) = typed_document(&outside);
        for n in 0..typed_before {
            type_comment(&mut writer, doc, &format!("before {n}"));
        }
        let planned = reloaded(&writer, doc, parsed);
        type_comment(&mut writer, doc, "mine");
        let text = common::input::text_of(&writer, doc);
        let undo = writer.undo_state();
        let result = writer.apply_external(ExternalChange {
            reloaded: vec![planned],
            unsaved: Unsaved::Discard,
            ..ExternalChange::default()
        });
        assert_eq!(result.err(), Some(ExternalRejection::Stale(doc)));
        assert_eq!(common::input::text_of(&writer, doc), text);
        assert!(version(&writer, doc).dirty());
        assert_eq!(writer.undo_state(), undo);
    }
}

#[test]
fn reload_built_on_a_dirty_version_keeps_it() {
    let (mut writer, doc, parsed) = typed_document(&format!("{}# outside\n", turtle(&["A"])));
    type_comment(&mut writer, doc, "mine");
    let text = common::input::text_of(&writer, doc);
    // Built on the latest version, as the last attempt of a reload is: not stale, but unsaved.
    let applied = writer
        .apply_external(ExternalChange {
            reloaded: vec![reloaded(&writer, doc, parsed)],
            ..ExternalChange::default()
        })
        .unwrap_or_else(|r| panic!("{r}"));
    assert_eq!(applied.kept, BTreeSet::from([doc]));
    assert_eq!(common::input::text_of(&writer, doc), text);
    assert!(version(&writer, doc).dirty());
    assert_eq!(writer.undo_state().undo_len, 1);
}

#[test]
fn discarding_unsaved_changes_still_reloads() {
    let outside = format!("{}# outside\n", turtle(&["A"]));
    let (mut writer, doc, parsed) = typed_document(&outside);
    type_comment(&mut writer, doc, "mine");
    let applied = writer
        .apply_external(ExternalChange {
            reloaded: vec![reloaded(&writer, doc, parsed)],
            unsaved: Unsaved::Discard,
            ..ExternalChange::default()
        })
        .unwrap_or_else(|r| panic!("{r}"));
    assert!(applied.kept.is_empty());
    assert!(!version(&writer, doc).dirty());
    assert_eq!(writer.undo_state().undo_len, 0);
    assert_eq!(
        version(&writer, doc).file().hash,
        model::FileState::of(outside.as_bytes()).hash
    );
}

#[test]
fn the_known_file_keeps_unsaved_changes_without_reporting_them() {
    let (mut writer, a, ..) = writer();
    add_to(&mut writer, a, "Y");
    let undo = writer.undo_state();
    // The bytes are the file the document was read from.
    let applied = writer
        .apply_external(ExternalChange {
            reloaded: vec![reloaded(&writer, a, ontology(0, &["A", "B"]))],
            ..ExternalChange::default()
        })
        .unwrap_or_else(|r| panic!("{r}"));
    assert!(applied.kept.is_empty());
    assert!(applied.changed.is_empty());
    assert!(version(&writer, a).dirty());
    assert_eq!(writer.undo_state(), undo);
}

#[test]
fn text_mapped_before_a_rename_is_taken() {
    let (parsed, source) = pending(&turtle(&["A"]));
    let components = parsed.components.clone();
    let mut writer = Writer::new();
    let doc = writer.add_document_pending("o.ttl".into(), Editable::default(), parsed, &source);
    let opened = version(&writer, doc);
    writer
        .apply_external(ExternalChange {
            moved: vec![commands::MovedDocument {
                doc,
                path: "renamed.ttl".into(),
                editable: Editable::default(),
            }],
            ..ExternalChange::default()
        })
        .unwrap_or_else(|r| panic!("{r}"));
    let store = opened.store();
    let text = source
        .into_source_text(&components, |c| store.find(c), &|| false)
        .unwrap_or_else(|| panic!("not mapped"));
    assert!(writer.attach_source(doc, &opened, text).is_some());
    assert!(!writer.is_pending(doc));
}

#[test]
fn a_deleted_file_keeps_its_document_with_unsaved_changes() {
    let (mut writer, a, b, _) = writer();
    add_to(&mut writer, a, "Y");
    let gone = ExternalChange {
        removed: BTreeSet::from([a, b]),
        ..ExternalChange::default()
    };
    let applied = writer
        .apply_external(gone)
        .unwrap_or_else(|r| panic!("{r}"));
    assert_eq!(applied.kept, BTreeSet::from([a]));
    assert_eq!(applied.changed.documents_removed, BTreeSet::from([b]));
    assert!(version(&writer, a).dirty());
    let discarded = writer
        .apply_external(ExternalChange {
            removed: BTreeSet::from([a]),
            unsaved: Unsaved::Discard,
            ..ExternalChange::default()
        })
        .unwrap_or_else(|r| panic!("{r}"));
    assert_eq!(discarded.changed.documents_removed, BTreeSet::from([a]));
}

#[test]
fn a_document_changed_after_planning_keeps_its_place_against_another_format() {
    let (mut writer, a, b, ro) = writer();
    let path = version(&writer, a).path().to_owned();
    let replacement = |unsaved| ExternalChange {
        added: vec![AddedDocument {
            path: path.clone(),
            editable: Editable::default(),
            parsed: ontology(9, &["N"]),
            pending: false,
            replaces: Some(a),
        }],
        unsaved,
        ..ExternalChange::default()
    };
    let planned = replacement(Unsaved::Keep);
    // Changed after the change was planned, before the writer applies it.
    add_to(&mut writer, a, "Y");
    let revision = writer.revision();
    let applied = writer
        .apply_external(planned)
        .unwrap_or_else(|r| panic!("{r}"));
    assert_eq!(applied.kept, BTreeSet::from([a]));
    assert_eq!(applied.added, [None]);
    assert_eq!(writer.revision(), revision);
    let ids = |writer: &Writer| -> BTreeSet<DocId> {
        writer.snapshot().documents().map(|d| d.id()).collect()
    };
    assert_eq!(ids(&writer), BTreeSet::from([a, b, ro]));
    assert!(version(&writer, a).dirty());

    apply(
        &mut writer,
        vec![Command::SetCurrentOntology { doc: Some(a) }],
    );
    let applied = writer
        .apply_external(replacement(Unsaved::Discard))
        .unwrap_or_else(|r| panic!("{r}"));
    let [Some(new)] = applied.added[..] else {
        panic!("{:?}", applied.added)
    };
    assert_eq!(writer.snapshot().current_ontology(), Some(new));
    assert!(applied.changed.current_ontology);
    assert_eq!(applied.changed.documents_removed, BTreeSet::from([a]));
    assert_eq!(ids(&writer), BTreeSet::from([new, b, ro]));
    assert_eq!(version(&writer, new).path(), path);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn diff_then_apply_external_yields_new_version(
        old in prop::sample::subsequence(vec!["A", "B", "C", "D", "E", "F"], 0..6),
        new in prop::sample::subsequence(vec!["A", "B", "C", "D", "E", "F"], 0..6),
    ) {
        let mut writer = Writer::new();
        let doc = writer.add_document("o.ofn".into(), Editable::default(), ontology(0, &old));
        let before = writer.snapshot();
        let parsed = ontology(0, &new);
        let wanted: BTreeSet<model::Comp> = parsed.components.iter().map(|c| (**c).clone()).collect();
        reload(&mut writer, vec![(doc, parsed)]);
        let snapshot = writer.snapshot();
        let got: BTreeSet<model::Comp> = snapshot
            .document(doc)
            .map(|d| d.store().iter().map(|(_, c)| c.clone()).collect())
            .unwrap_or_default();
        prop_assert_eq!(got, wanted);
        // Components in both versions keep their keys.
        for name in old.iter().filter(|name| new.contains(name)) {
            let comp = declare_class(name);
            prop_assert_eq!(key_of(&before, doc, &comp), key_of(&snapshot, doc, &comp));
        }
        assert_consistent(&snapshot);
    }
}
