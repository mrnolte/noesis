//! Merging a file changed on disk into its document with unsaved changes: three-way
//! on components with the version last read or written as the base; the document wins conflicts.

use std::collections::BTreeSet;
use std::sync::Arc;

use commands::merge::{External, MergeRejection, Merged};
use commands::save::SaveRecord;
use commands::{Command, Writer};
use model::{Comp, DocId, Document, FileState, Format, ParsedOntology};
use proptest::prelude::*;

mod common;

use common::input::{assert_model_follows_text, read_document, text_of};
use common::*;

fn version(writer: &Writer, doc: DocId) -> Arc<Document> {
    writer
        .snapshot()
        .document(doc)
        .cloned()
        .unwrap_or_else(|| panic!("no {doc}"))
}

/// The file of `doc` read again as `theirs`, compared with the writer's base.
fn external(writer: &Writer, doc: DocId, theirs: ParsedOntology) -> External {
    let base = writer
        .saved_version(doc)
        .unwrap_or_else(|| panic!("no base"));
    External::new(base, theirs)
}

fn merge(writer: &mut Writer, doc: DocId, theirs: ParsedOntology) -> Merged {
    let external = external(writer, doc, theirs);
    writer
        .merge_external(&external)
        .unwrap_or_else(|r| panic!("{r}"))
}

fn comps(writer: &Writer, doc: DocId) -> BTreeSet<String> {
    version(writer, doc)
        .store()
        .iter()
        .map(|(_, comp)| format!("{comp:?}"))
        .collect()
}

fn has(writer: &Writer, doc: DocId, comp: &Comp) -> bool {
    version(writer, doc).store().find(comp).is_some()
}

/// `o0` as a file: the given body after the default prefix.
fn file(body: &str) -> ParsedOntology {
    parse(&format!("Prefix(:=<{EX}>)\nOntology(<{EX}o0>\n{body})"))
}

#[test]
fn merge_takes_external_additions_and_removals() {
    let (mut writer, a, _, _) = writer();
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: declare_class("X"),
        }],
    );
    let merged = merge(
        &mut writer,
        a,
        file("Declaration(Class(:A))\nDeclaration(Class(:C))\n"),
    );
    assert_eq!(merged.conflicts, 0);
    assert!(has(&writer, a, &declare_class("A")));
    assert!(has(&writer, a, &declare_class("C")), "added in the file");
    assert!(!has(&writer, a, &declare_class("B")), "removed in the file");
    assert!(has(&writer, a, &declare_class("X")), "mine stays");
    assert_eq!(merged.applied.inverse.label, commands::merge::LABEL);
}

/// The file of `o0` with :A, :B and a declaration of :A with a comment.
fn with_commented_a() -> ParsedOntology {
    file(
        "Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Annotation(rdfs:comment \"why\") Class(:A))\n",
    )
}

/// The declaration of :A with the comment `comment`.
fn commented_a(comment: &str) -> Arc<Comp> {
    file(&format!(
        "Declaration(Annotation(rdfs:comment \"{comment}\") Class(:A))\n"
    ))
    .components
    .into_iter()
    .find(|comp| !matches!(comp.component, model::Component::OntologyID(_)))
    .unwrap_or_else(|| panic!("no declaration"))
}

#[test]
fn a_variant_added_on_disk_beside_an_unchanged_one_is_taken() {
    let (mut writer, a, _, _) = writer();
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: declare_class("X"),
        }],
    );
    // The file keeps the declaration of :A and adds one with a comment; mine left :A alone.
    let merged = merge(&mut writer, a, with_commented_a());
    assert_eq!(merged.conflicts, 0);
    assert!(has(&writer, a, &declare_class("A")));
    assert!(has(&writer, a, &commented_a("why")));
    assert!(has(&writer, a, &declare_class("X")), "mine stays");
}

#[test]
fn a_variant_added_on_both_sides_keeps_mine_and_counts_a_conflict() {
    let (mut writer, a, _, _) = writer();
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: commented_a("mine"),
        }],
    );
    let merged = merge(&mut writer, a, with_commented_a());
    assert_eq!(merged.conflicts, 1);
    assert!(has(&writer, a, &commented_a("mine")));
    assert!(!has(&writer, a, &commented_a("why")));
}

#[test]
fn merge_takes_external_annotation_change() {
    let (mut writer, a, _, _) = writer();
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: declare_class("X"),
        }],
    );
    let theirs =
        file("Declaration(Annotation(:comment \"theirs\") Class(:A))\nDeclaration(Class(:B))\n");
    let annotated = theirs
        .components
        .iter()
        .find(|comp| !comp.ann.is_empty())
        .cloned()
        .unwrap_or_else(|| panic!("no annotated declaration"));
    let merged = merge(&mut writer, a, theirs);
    assert_eq!(merged.conflicts, 0);
    assert!(has(&writer, a, &annotated));
    assert!(!has(&writer, a, &declare_class("A")));
}

#[test]
fn merge_keeps_mine_on_conflict() {
    let (mut writer, a, _, _) = writer();
    let snapshot = writer.snapshot();
    let id = key_of(&snapshot, a, &declare_class("A"));
    apply(
        &mut writer,
        vec![Command::SetAxiomAnnotations {
            id,
            annotations: annotations(&["mine"]),
        }],
    );
    let mine = version(&writer, a)
        .store()
        .get(id.key)
        .cloned()
        .unwrap_or_else(|| panic!("gone"));
    // The file annotates A otherwise and removes B.
    let merged = merge(
        &mut writer,
        a,
        file("Declaration(Annotation(:comment \"theirs\") Class(:A))\n"),
    );
    assert_eq!(merged.conflicts, 1);
    assert!(has(&writer, a, &mine), "mine wins the conflict");
    assert!(!has(&writer, a, &declare_class("B")), "the rest is merged");
    let logical = version(&writer, a)
        .store()
        .logically_equal(&declare_class("A").component)
        .count();
    assert_eq!(logical, 1, "no second declaration of A");
}

#[test]
fn merge_prefixes() {
    let (mut writer, a, _, _) = writer();
    apply(
        &mut writer,
        vec![Command::SetPrefix {
            doc: a,
            prefix: "both".to_owned(),
            namespace: format!("{EX}mine#"),
        }],
    );
    let theirs = parse(&format!(
        "Prefix(:=<{EX}>)\nPrefix(new:=<{EX}new#>)\nPrefix(both:=<{EX}theirs#>)\n\
         Ontology(<{EX}o0>\nDeclaration(Class(:A))\nDeclaration(Class(:B))\n)"
    ));
    let merged = merge(&mut writer, a, theirs);
    assert_eq!(merged.conflicts, 1);
    let document = version(&writer, a);
    let expected = format!("{EX}new#");
    assert_eq!(document.prefixes().get("new"), Some(expected.as_str()));
    let mine = format!("{EX}mine#");
    assert_eq!(document.prefixes().get("both"), Some(mine.as_str()));
}

#[test]
fn merge_external_rebases_file_and_stays_dirty() {
    let (mut writer, a, _, _) = writer();
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: declare_class("X"),
        }],
    );
    let theirs = file("Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Class(:C))\n");
    let state = theirs.file.clone();
    merge(&mut writer, a, theirs);
    let document = version(&writer, a);
    assert_eq!(
        document.file(),
        &state,
        "the next save expects the file read"
    );
    assert!(document.dirty(), "X is not in the file");

    // The file is the base now: a second change of it merges against it.
    let merged = merge(
        &mut writer,
        a,
        file("Declaration(Class(:A))\nDeclaration(Class(:C))\n"),
    );
    assert_eq!(merged.conflicts, 0);
    assert!(!has(&writer, a, &declare_class("B")));
    assert!(has(&writer, a, &declare_class("X")));
}

#[test]
fn merge_without_own_changes_is_clean() {
    let (mut writer, a, _, _) = writer();
    merge(
        &mut writer,
        a,
        file("Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Class(:C))\n"),
    );
    assert!(!version(&writer, a).dirty(), "the document is the file");
}

#[test]
fn merge_is_one_undo_step() {
    let (mut writer, a, _, _) = writer();
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: declare_class("X"),
        }],
    );
    let before = comps(&writer, a);
    merge(&mut writer, a, file("Declaration(Class(:C))\n"));
    assert_eq!(
        writer.undo_state().undo.as_deref(),
        Some(commands::merge::LABEL)
    );
    writer.undo().unwrap_or_else(|r| panic!("{r}"));
    assert_eq!(comps(&writer, a), before, "undo takes the merge back");
    assert!(version(&writer, a).dirty());
    writer.undo().unwrap_or_else(|r| panic!("{r}"));
    assert!(
        !has(&writer, a, &declare_class("X")),
        "mine's own steps stay"
    );
}

#[test]
fn merge_on_a_changed_base_is_stale() {
    let (mut writer, a, _, _) = writer();
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: declare_class("X"),
        }],
    );
    let old = external(&writer, a, file("Declaration(Class(:C))\n"));
    merge(&mut writer, a, file("Declaration(Class(:A))\n"));
    let before = writer.revision();
    assert_eq!(
        writer.merge_external(&old).err(),
        Some(MergeRejection::Stale(a))
    );
    assert_eq!(writer.revision(), before);
}

/// `o0` as a file with the given comment: the same components, other bytes.
fn commented(comment: &str) -> ParsedOntology {
    let text = format!(
        "# {comment}\nPrefix(:=<{EX}>)\nOntology(<{EX}o0>\nDeclaration(Class(:A))\nDeclaration(Class(:B))\n)"
    );
    let mut parsed = parse(&text);
    parsed.file = FileState::of(text.as_bytes());
    parsed
}

#[test]
fn merge_planned_before_a_same_content_reload_is_stale() {
    let (mut writer, a, _, _) = writer();
    let old = external(&writer, a, commented("older"));
    let newer = commented("newer");
    let newer_file = newer.file.clone();
    let version = version(&writer, a);
    writer
        .apply_external(commands::ExternalChange {
            reloaded: vec![commands::Reloaded::new(version, newer, false)],
            ..commands::ExternalChange::default()
        })
        .unwrap_or_else(|r| panic!("{r}"));
    let before = writer.revision();
    assert_eq!(
        writer.merge_external(&old).err(),
        Some(MergeRejection::Stale(a))
    );
    assert_eq!(writer.revision(), before);
    assert_eq!(self::version(&writer, a).file(), &newer_file);
}

#[test]
fn merge_planned_before_a_save_is_stale() {
    let mut writer = Writer::new();
    let text = "@prefix : <http://example.org/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n:A a owl:Class .\n";
    let doc = read_document(&mut writer, Format::Turtle, text);
    let old = external(
        &writer,
        doc,
        parse(&format!("Prefix(:=<{EX}>)\nOntology()")),
    );
    common::input::input(
        &mut writer,
        doc,
        syntax::TextEdit {
            range: text.len()..text.len(),
            text: "# saved\n".into(),
        },
    );
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let job = commands::save::prepare(&snapshot, &sources, doc, &Default::default(), &[])
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("nothing to save"));
    let saved = FileState::of(&job.bytes);
    assert_eq!(writer.mark_saved(&job, saved.clone()), SaveRecord::Recorded);
    assert_eq!(
        writer.merge_external(&old).err(),
        Some(MergeRejection::Stale(doc))
    );
    assert_eq!(version(&writer, doc).file(), &saved);
    assert!(!version(&writer, doc).dirty());
}

#[test]
fn merge_without_base_change_still_applies() {
    let (mut writer, a, _, _) = writer();
    let planned = external(&writer, a, file("Declaration(Class(:A))\n"));
    let file_state = planned.file.clone();
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: declare_class("X"),
        }],
    );
    let merged = writer
        .merge_external(&planned)
        .unwrap_or_else(|r| panic!("{r}"));
    assert_eq!(merged.conflicts, 0);
    assert_eq!(version(&writer, a).file(), &file_state);
    assert!(version(&writer, a).dirty(), "X is not in the file");
    assert!(!has(&writer, a, &declare_class("B")));
}

#[test]
fn merge_into_turtle_text() {
    let text = "@prefix : <http://example.org/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n\
                :A a owl:Class .\n\n:B a owl:Class .\n";
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, text);
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: declare_class("X"),
        }],
    );
    let file_text = text.replace(":B a owl:Class .\n", ":C a owl:Class .\n");
    let (mut theirs, source) =
        syntax::read_tolerant(syntax::SyntaxLanguage::Turtle, &file_text, &[])
            .unwrap_or_else(|e| panic!("{e}"));
    theirs.prefixes = Some(source.prefixes());
    theirs.file = FileState::of(file_text.as_bytes());
    let merged = merge(&mut writer, doc, theirs);
    assert_eq!(merged.conflicts, 0);
    let written = text_of(&writer, doc);
    assert!(written.contains(":X"), "{written}");
    assert!(written.contains(":C a owl:Class"), "{written}");
    assert!(!written.contains(":B a owl:Class"), "{written}");
    assert_model_follows_text(&writer, doc);
    assert!(version(&writer, doc).dirty());
}

fn pool() -> Vec<Arc<Comp>> {
    // Not the malformed one: commands refuse it.
    common::generate::comps()
        .into_iter()
        .filter(|comp| model::wellformed::check(comp).is_empty())
        .collect()
}

fn subset(mask: u16) -> Vec<Arc<Comp>> {
    pool()
        .into_iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, comp)| comp)
        .collect()
}

proptest! {
    #[test]
    fn merge_without_own_changes_yields_theirs(base in 0u16..256, theirs in 0u16..256) {
        let mut parsed = ontology(0, &[]);
        parsed.components = subset(base);
        let mut writer = Writer::new();
        let doc = writer.add_document("o.ofn".into(), Default::default(), parsed.clone());
        parsed.components = subset(theirs);
        let expected: BTreeSet<String> =
            parsed.components.iter().map(|comp| format!("{comp:?}")).collect();
        let merged = merge(&mut writer, doc, parsed);
        prop_assert_eq!(merged.conflicts, 0);
        prop_assert_eq!(comps(&writer, doc), expected);
        prop_assert!(!version(&writer, doc).dirty());
    }
}
