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

/// A prefix of the file that no one could enter does not stop the rest of the merge: it is left out and counts as a
/// conflict.
#[test]
fn a_prefix_the_format_does_not_allow_does_not_stop_the_merge() {
    let text = |prefixes: &str, body: &str| {
        format!(
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
             xmlns:owl=\"http://www.w3.org/2002/07/owl#\"{prefixes}>\n  \
             <owl:Ontology rdf:about=\"{EX}o\"/>\n{body}</rdf:RDF>\n"
        )
    };
    let old = format!("{EX}old#");
    let class = format!("  <owl:Class rdf:about=\"{EX}C\"/>\n");
    let mut writer = Writer::new();
    let doc = read_document(
        &mut writer,
        Format::RdfXml,
        &text(&format!(" xmlns:was=\"{old}\""), ""),
    );
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: declare_class("X"),
        }],
    );
    let theirs = text_file(
        syntax::SyntaxLanguage::RdfXml,
        &text(" xmlns:was=\"rel#\" xmlns:new=\"onto#\"", &class),
    );
    let merged = merge(&mut writer, doc, theirs);
    assert_eq!(merged.conflicts, 2);
    assert!(has(&writer, doc, &declare_class("C")), "the file's class");
    assert!(has(&writer, doc, &declare_class("X")), "mine");
    let document = version(&writer, doc);
    assert_eq!(document.prefixes().get("was"), Some(old.as_str()));
    assert_eq!(document.prefixes().get("new"), None);
    assert_model_follows_text(&writer, doc);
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

/// The ontology IRI and version IRI of `doc`.
fn header(writer: &Writer, doc: DocId) -> (Option<String>, Option<String>) {
    let document = version(writer, doc);
    let mut ids = document.store().ontology_ids();
    let id = ids.next().map(|(_, id)| id.clone());
    assert!(ids.next().is_none(), "two headers");
    let name = |iri: Option<model::Iri>| iri.map(|iri| iri.replace(EX, ""));
    id.map_or((None, None), |id| (name(id.iri), name(id.viri)))
}

/// A file with the header `iri` and `version` and the classes :A and :C.
fn file_with_header(header: &str) -> ParsedOntology {
    parse(&format!(
        "Prefix(:=<{EX}>)\nOntology({header}\nDeclaration(Class(:A))\nDeclaration(Class(:C)))"
    ))
}

#[test]
fn a_header_changed_on_both_sides_keeps_mine_and_merges_the_rest() {
    let version_iri = |name: &str| Some(iri(name));
    let some = |name: &str| Some(name.to_owned());
    // Mine, the file, the result and its conflicts. The base is `o0` without a version.
    let cases = [
        // Both changed the same part.
        (
            None,
            version_iri("v1"),
            ":o0 :v2",
            (some("o0"), some("v1")),
            1,
        ),
        // Alike on both sides.
        (
            None,
            version_iri("v2"),
            ":o0 :v2",
            (some("o0"), some("v2")),
            0,
        ),
        // Different parts.
        (Some("mine"), None, ":o0 :v2", (some("mine"), some("v2")), 0),
        // Only on disk.
        (None, None, ":theirs :v2", (some("theirs"), some("v2")), 0),
        // Only in mine.
        (
            Some("mine"),
            version_iri("v1"),
            ":o0",
            (some("mine"), some("v1")),
            0,
        ),
        // The file has no header any more: a version alone is none.
        (None, version_iri("v1"), "", (some("o0"), some("v1")), 1),
        (None, None, "", (None, None), 0),
    ];
    for (mine, viri, theirs, expected, conflicts) in cases {
        let (mut writer, a, _, _) = writer();
        let mut commands = Vec::new();
        if let Some(name) = mine {
            commands.push(Command::SetOntologyIri {
                doc: a,
                iri: Some(iri(name)),
            });
        }
        if viri.is_some() {
            commands.push(Command::SetVersionIri { doc: a, iri: viri });
        }
        commands.push(Command::AddComponent {
            doc: a,
            component: declare_class("X"),
        });
        apply(&mut writer, commands);
        let merged = merge(&mut writer, a, file_with_header(theirs));
        assert_eq!(header(&writer, a), expected, "{theirs}");
        assert_eq!(merged.conflicts, conflicts, "{theirs}");
        assert!(has(&writer, a, &declare_class("C")), "{theirs}: the rest");
        assert!(!has(&writer, a, &declare_class("B")), "{theirs}: the rest");
        assert!(has(&writer, a, &declare_class("X")), "{theirs}: mine");
    }
}

/// `text` as the file of a document read tolerantly in Turtle.
fn turtle_file(text: &str) -> ParsedOntology {
    text_file(syntax::SyntaxLanguage::Turtle, text)
}

fn text_file(language: syntax::SyntaxLanguage, text: &str) -> ParsedOntology {
    let (mut parsed, source) =
        syntax::read_tolerant(language, text, &[]).unwrap_or_else(|e| panic!("{e}"));
    parsed.prefixes = Some(source.prefixes());
    parsed.file = FileState::of(text.as_bytes());
    parsed
}

const OBJECTS: &str = "@prefix : <http://example.org/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                       @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\n:A a owl:Class .\n\n:B a owl:Class .\n";
const PROPERTY: &str = "\n:p a owl:ObjectProperty .\n";
const USE: &str =
    "\n:A rdfs:subClassOf [ a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :B ] .\n";

/// The axiom [`USE`] states.
fn uses_p() -> Arc<Comp> {
    turtle_file(&format!("{OBJECTS}{PROPERTY}{USE}"))
        .components
        .into_iter()
        .find(|comp| matches!(comp.component, model::Component::SubClassOf(_)))
        .unwrap_or_else(|| panic!("no axiom"))
}

#[test]
fn a_declaration_removed_on_disk_stays_while_mine_uses_it() {
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, &format!("{OBJECTS}{PROPERTY}"));
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: uses_p(),
        }],
    );
    let merged = merge(
        &mut writer,
        doc,
        turtle_file(&format!("{OBJECTS}\n:C a owl:Class .\n")),
    );
    assert_eq!(merged.conflicts, 1);
    assert!(has(&writer, doc, &uses_p()), "mine");
    assert!(has(&writer, doc, &declare_class("C")), "the rest");
    let written = text_of(&writer, doc);
    assert!(written.contains(":p a owl:ObjectProperty"), "{written}");
    assert_model_follows_text(&writer, doc);
}

#[test]
fn a_declaration_removed_in_mine_comes_back_with_what_the_file_adds() {
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, &format!("{OBJECTS}{PROPERTY}"));
    let document = version(&writer, doc);
    let key = document
        .store()
        .declarations(&iri("p"))
        .next()
        .map(|(_, key)| key)
        .unwrap_or_else(|| panic!("no declaration"));
    apply(
        &mut writer,
        vec![Command::RemoveComponent {
            id: model::AxiomId { doc, key },
        }],
    );
    let merged = merge(
        &mut writer,
        doc,
        turtle_file(&format!("{OBJECTS}{PROPERTY}{USE}\n:C a owl:Class .\n")),
    );
    assert_eq!(merged.conflicts, 1);
    assert!(has(&writer, doc, &uses_p()), "the file's axiom");
    assert!(has(&writer, doc, &declare_class("C")), "the rest");
    assert_model_follows_text(&writer, doc);
}

#[test]
fn a_frame_removed_on_one_side_stays_while_the_other_uses_it() {
    const HEAD: &str = "Prefix: : <http://example.org/>\nOntology: <http://example.org/o0>\n";
    let read = |text: &str| text_file(syntax::SyntaxLanguage::Manchester, text);
    let both = format!("{HEAD}Class: :A\n\nClass: :B\n");
    let sub = sub_class_of("A", "B");
    // The file removes the frame; mine has an entry for it.
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Manchester, &both);
    let component = Arc::clone(&sub);
    apply(&mut writer, vec![Command::AddComponent { doc, component }]);
    let theirs = read(&format!("{HEAD}Class: :B\n\nClass: :C\n"));
    let merged = merge(&mut writer, doc, theirs);
    assert_eq!(merged.conflicts, 1);
    assert!(has(&writer, doc, &sub), "mine");
    assert!(has(&writer, doc, &declare_class("C")), "the rest");
    assert_model_follows_text(&writer, doc);
    // The other way round.
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Manchester, &both);
    let id = key_of(&writer.snapshot(), doc, &declare_class("A"));
    apply(&mut writer, vec![Command::RemoveComponent { id }]);
    let theirs = read(&format!(
        "{HEAD}Class: :A\n    SubClassOf: :B\n\nClass: :B\n\nClass: :C\n"
    ));
    let merged = merge(&mut writer, doc, theirs);
    assert_eq!(merged.conflicts, 1);
    assert!(has(&writer, doc, &sub), "the file's axiom");
    assert!(has(&writer, doc, &declare_class("C")), "the rest");
    assert_model_follows_text(&writer, doc);
    // Only with an annotation on it; the other frame the file removes goes, though something mentions it.
    let mut writer = Writer::new();
    let note = "AnnotationProperty: :note\n";
    let doc = read_document(&mut writer, Format::Manchester, &format!("{both}\n{note}"));
    let id = key_of(&writer.snapshot(), doc, &declare_class("A"));
    apply(&mut writer, vec![Command::RemoveComponent { id }]);
    let theirs = read(&format!(
        "{HEAD}Class: :A\n    Annotations: :note :B\n\n{note}\nClass: :C\n"
    ));
    let merged = merge(&mut writer, doc, theirs);
    assert_eq!(merged.conflicts, 1);
    assert!(has(&writer, doc, &declare_class("A")), "the frame");
    assert!(!has(&writer, doc, &declare_class("B")), "only mentioned");
    assert!(has(&writer, doc, &declare_class("C")), "the rest");
    assert_model_follows_text(&writer, doc);
}

#[test]
fn a_declaration_annotated_on_disk_comes_back_as_the_file_has_it() {
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, &format!("{OBJECTS}{PROPERTY}"));
    let document = version(&writer, doc);
    let (_, key) = document
        .store()
        .declarations(&iri("p"))
        .next()
        .unwrap_or_else(|| panic!("no declaration"));
    let id = model::AxiomId { doc, key };
    apply(&mut writer, vec![Command::RemoveComponent { id }]);
    let annotated = "[] a owl:Axiom ; owl:annotatedSource :p ;\n    \
        owl:annotatedProperty <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> ;\n    \
        owl:annotatedTarget owl:ObjectProperty ;\n    \
        <http://www.w3.org/2000/01/rdf-schema#comment> \"c\" .\n";
    let theirs = turtle_file(&format!("{OBJECTS}{PROPERTY}{USE}\n{annotated}"));
    let expected = theirs.components.clone();
    let merged = merge(&mut writer, doc, theirs);
    assert_eq!(merged.conflicts, 1);
    for comp in &expected {
        assert!(has(&writer, doc, comp), "{comp:?}");
    }
    assert_model_follows_text(&writer, doc);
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

    #[test]
    fn a_merge_of_two_valid_versions_is_never_refused(
        base in 0u16..128, mine in 0u16..128, theirs in 0u16..128,
        headers in prop::array::uniform3(0usize..5),
    ) {
        let headers = headers.map(|n| {
            let (name, viri) = [(None, None), (Some("h"), None), (Some("i"), None), (Some("h"), Some("v")), (Some("i"), Some("w"))][n];
            let id = model::OntologyId { iri: name.map(iri), viri: viri.map(iri) };
            (n > 0).then(|| Arc::new(Comp::from(model::Component::from(id))))
        });
        let [in_base, in_mine, in_theirs] = [(base, &headers[0]), (mine, &headers[1]), (theirs, &headers[2])]
            .map(|(mask, header)| {
                let mut comps = subset(mask);
                comps.extend(header.clone());
                comps
            });
        let mut parsed = ontology(0, &[]);
        parsed.components = in_base.clone();
        let mut writer = Writer::new();
        let doc = writer.add_document("o.ofn".into(), Default::default(), parsed.clone());
        let snapshot = writer.snapshot();
        let mut commands: Vec<Command> = in_base.iter().filter(|c| !in_mine.contains(c))
            .map(|c| Command::RemoveComponent { id: key_of(&snapshot, doc, c) })
            .collect();
        commands.extend(in_mine.iter().filter(|c| !in_base.contains(c))
            .map(|c| Command::AddComponent { doc, component: Arc::clone(c) }));
        apply(&mut writer, commands);
        parsed.components = in_theirs.clone();
        merge(&mut writer, doc, parsed);
        header(&writer, doc);
        // What both sides say of a component, or one side changed, is what the merge has.
        for comp in subset(127) {
            let [b, m, t] = [&in_base, &in_mine, &in_theirs].map(|side| side.contains(&comp));
            prop_assert_eq!(has(&writer, doc, &comp), if m == b { t } else { m }, "{:?}", comp);
        }
    }
}
