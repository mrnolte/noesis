//! Merging a file changed on disk into its document with unsaved changes: three-way
//! on components with the version last read or written as the base; the document wins conflicts.

use std::collections::BTreeSet;
use std::sync::Arc;

use commands::merge::{External, MergeRejection, Merged, Plan, ReadText, ReplacedTwice};
use commands::save::SaveRecord;
use commands::{Command, Writer};
use model::{AxiomId, Comp, DocId, Document, FileState, Format, ParsedOntology};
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

/// The file of `doc` read again as `theirs`, a document without source text, compared with the writer's base.
fn external(writer: &Writer, doc: DocId, theirs: ParsedOntology) -> Arc<External> {
    compared(writer, doc, theirs, ReadText::Plain(String::new()))
}

fn compared(writer: &Writer, doc: DocId, theirs: ParsedOntology, text: ReadText) -> Arc<External> {
    let base = writer
        .saved_version(doc)
        .unwrap_or_else(|| panic!("no base"));
    Arc::new(External::new(base, theirs, text))
}

fn plan(writer: &Writer, external: &Arc<External>) -> Plan {
    external
        .plan(&writer.trial())
        .unwrap_or_else(|r| panic!("{r}"))
}

fn apply_plan(writer: &mut Writer, plan: &Plan) -> Merged {
    writer.apply_merge(plan).unwrap_or_else(|r| panic!("{r}"))
}

fn merge(writer: &mut Writer, doc: DocId, theirs: ParsedOntology) -> Merged {
    let external = external(writer, doc, theirs);
    let plan = plan(writer, &external);
    apply_plan(writer, &plan)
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

/// Saves `doc` and returns the state of its file.
fn save(writer: &mut Writer, doc: DocId) -> FileState {
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let options = commands::save::SaveOptions {
        allow_rewrite: true,
        ..Default::default()
    };
    let job = commands::save::prepare(&snapshot, &sources, doc, &options, &[])
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("nothing to save"));
    let written = FileState::of(&job.bytes);
    assert_eq!(
        writer.mark_saved(&job, written.clone()),
        SaveRecord::Recorded
    );
    written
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
    let theirs = text(" xmlns:was=\"rel#\" xmlns:new=\"onto#\"", &class);
    let merged = merge_text(&mut writer, doc, Format::RdfXml, &theirs);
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
fn the_base_of_a_merge_goes_and_comes_back_with_its_step() {
    let (mut writer, a, _, _) = writer();
    let component = declare_class("X");
    apply(
        &mut writer,
        vec![Command::AddComponent { doc: a, component }],
    );
    let base = version(&writer, a).file().clone();
    let file = file("Declaration(Class(:C))\n");
    let theirs = file.file.clone();
    assert_ne!(base, theirs);
    let saved = |writer: &Writer| {
        let saved = writer.saved_version(a).unwrap_or_else(|| panic!("no base"));
        saved.version().file().clone()
    };
    merge(&mut writer, a, file);
    for _ in 0..2 {
        assert_eq!(version(&writer, a).file(), &theirs);
        assert_eq!(saved(&writer), theirs);
        let undone = writer.undo().unwrap_or_else(|r| panic!("{r}"));
        let undone = undone.unwrap_or_else(|| panic!("nothing to undo"));
        assert_eq!(undone.changed.saved, BTreeSet::from([a]));
        assert_eq!(undone.revision, writer.revision());
        assert_eq!(version(&writer, a).file(), &base);
        assert_eq!(saved(&writer), base);
        writer.redo().unwrap_or_else(|r| panic!("{r}"));
    }
}

/// Undone and redone together, each merge has the file it took as its base again: nobody asks about it once more.
#[test]
fn the_bases_of_two_merges_come_back_with_their_steps() {
    let (mut writer, a, _, _) = writer();
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: declare_class("X"),
        }],
    );
    let base = version(&writer, a).file().clone();
    let first = file("Declaration(Class(:C))\n");
    let second = file("Declaration(Class(:C))\nDeclaration(Class(:E))\n");
    let files = [first.file.clone(), second.file.clone()];
    merge(&mut writer, a, first);
    merge(&mut writer, a, second);
    let saved = |writer: &Writer| {
        let saved = writer.saved_version(a).unwrap_or_else(|| panic!("no base"));
        saved.version().file().clone()
    };
    for round in 0..2 {
        for expected in [&files[0], &base] {
            writer.undo().unwrap_or_else(|r| panic!("{r}"));
            assert_eq!(&saved(&writer), expected, "undone, round {round}");
        }
        for expected in &files {
            writer.redo().unwrap_or_else(|r| panic!("{r}"));
            assert_eq!(&saved(&writer), expected, "redone, round {round}");
            assert_eq!(version(&writer, a).file(), expected, "round {round}");
        }
    }
    // Saved since the merges were undone: that file stays the base.
    for _ in 0..2 {
        writer.undo().unwrap_or_else(|r| panic!("{r}"));
    }
    let written = save(&mut writer, a);
    for _ in 0..2 {
        writer.redo().unwrap_or_else(|r| panic!("{r}"));
        assert_eq!(version(&writer, a).file(), &written);
    }
}

/// Once the document is saved, redoing a merge that would only bring its base back has nothing to do: the step goes, and
/// one key press takes the step it names.
#[test]
fn an_undone_merge_that_changed_nothing_is_no_step_any_more_once_saved() {
    let (mut writer, a, _, _) = writer();
    add_class(&mut writer, a, "X");
    let same = "Declaration(Class(:C))\nDeclaration(Class(:X))\n";
    merge(&mut writer, a, file(same));
    merge(
        &mut writer,
        a,
        file(&format!("{same}Declaration(Class(:X))\n")),
    );
    add_class(&mut writer, a, "Y");
    for _ in 0..2 {
        writer.undo().unwrap_or_else(|r| panic!("{r}"));
    }
    let named = |writer: &Writer| writer.undo_state().redo.map(|label| label.to_string());
    assert_eq!(named(&writer).as_deref(), Some(commands::merge::LABEL));
    let written = save(&mut writer, a);
    assert_eq!(writer.undo_state().redo_len, 1);
    assert_ne!(named(&writer).as_deref(), Some(commands::merge::LABEL));
    writer.redo().unwrap_or_else(|r| panic!("{r}"));
    assert!(has(&writer, a, &declare_class("Y")));
    assert_eq!(version(&writer, a).file(), &written);
}

/// A merge that changes nothing in the document changes its base all the same: that is a step of its own.
#[test]
fn the_base_of_a_merge_that_changes_nothing_goes_and_comes_back_with_a_step() {
    let (mut writer, a, _, _) = writer();
    let component = declare_class("X");
    apply(
        &mut writer,
        vec![Command::AddComponent { doc: a, component }],
    );
    let base = version(&writer, a).file().clone();
    let same = "Declaration(Class(:C))\nDeclaration(Class(:X))\n";
    // First the file gets what the document has; then a merge of a file that says it once more.
    merge(&mut writer, a, file(same));
    let first = version(&writer, a).file().clone();
    let steps = writer.undo_state().undo_len;
    let content = comps(&writer, a);
    let again = file(&format!("{same}Declaration(Class(:X))\n"));
    let theirs = again.file.clone();
    merge(&mut writer, a, again);
    assert_eq!(comps(&writer, a), content);
    assert_eq!(writer.undo_state().undo_len, steps + 1);
    for _ in 0..2 {
        writer.undo().unwrap_or_else(|r| panic!("{r}"));
        assert_eq!(version(&writer, a).file(), &first);
        writer.redo().unwrap_or_else(|r| panic!("{r}"));
        assert_eq!(version(&writer, a).file(), &theirs);
        assert_eq!(comps(&writer, a), content);
    }
    assert_ne!(first, base);
    // Another program's change to the file takes the step along like any other of the document.
    assert_eq!(writer.forget_undo(&BTreeSet::from([a])), steps + 1);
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
        old.plan(&writer.trial())
            .and_then(|p| writer.apply_merge(&p))
            .err(),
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
        old.plan(&writer.trial())
            .and_then(|p| writer.apply_merge(&p))
            .err(),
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
        old.plan(&writer.trial())
            .and_then(|p| writer.apply_merge(&p))
            .err(),
        Some(MergeRejection::Stale(doc))
    );
    assert_eq!(version(&writer, doc).file(), &saved);
    assert!(!version(&writer, doc).dirty());
}

#[test]
fn merge_without_base_change_still_applies() {
    let (mut writer, a, _, _) = writer();
    let planned = external(&writer, a, file("Declaration(Class(:A))\n"));
    let file_state = file("Declaration(Class(:A))\n").file;
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc: a,
            component: declare_class("X"),
        }],
    );
    let plan = plan(&writer, &planned);
    let merged = apply_plan(&mut writer, &plan);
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
    let merged = merge_text(&mut writer, doc, Format::Turtle, &file_text);
    assert_eq!(merged.conflicts, 0);
    let written = text_of(&writer, doc);
    assert!(written.contains(":X"), "{written}");
    assert!(written.contains(":C a owl:Class"), "{written}");
    assert!(!written.contains(":B a owl:Class"), "{written}");
    assert_model_follows_text(&writer, doc);
    assert!(version(&writer, doc).dirty());
}

/// A file in each format whose source text the writer keeps, in parts: the same ontology with :A and :B, and a class
/// :D another program adds.
struct Sample {
    format: Format,
    head: &'static str,
    a: &'static str,
    b: &'static str,
    d: &'static str,
    foot: &'static str,
}

const SAMPLES: [Sample; 5] = [
    Sample {
        format: Format::Turtle,
        head: "@prefix : <http://example.org/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n<http://example.org/o0> a owl:Ontology .\n",
        a: ":A a owl:Class .\n",
        b: ":B a owl:Class .\n",
        d: ":D a owl:Class .\n",
        foot: "",
    },
    Sample {
        format: Format::NTriples,
        head: "<http://example.org/o0> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://www.w3.org/2002/07/owl#Ontology> .\n",
        a: "<http://example.org/A> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://www.w3.org/2002/07/owl#Class> .\n",
        b: "<http://example.org/B> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://www.w3.org/2002/07/owl#Class> .\n",
        d: "<http://example.org/D> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://www.w3.org/2002/07/owl#Class> .\n",
        foot: "",
    },
    Sample {
        format: Format::Functional,
        head: "Prefix(:=<http://example.org/>)\nOntology(<http://example.org/o0>\n",
        a: "Declaration(Class(:A))\n",
        b: "Declaration(Class(:B))\n",
        d: "Declaration(Class(:D))\n",
        foot: ")\n",
    },
    Sample {
        format: Format::Manchester,
        head: "Prefix: : <http://example.org/>\nOntology: <http://example.org/o0>\n\n",
        a: "Class: :A\n\n",
        b: "Class: :B\n\n",
        d: "Class: :D\n\n",
        foot: "",
    },
    Sample {
        format: Format::RdfXml,
        head: "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns=\"http://example.org/\"\n     xmlns:owl=\"http://www.w3.org/2002/07/owl#\"\n     xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n    <owl:Ontology rdf:about=\"http://example.org/o0\"/>\n",
        a: "    <owl:Class rdf:about=\"http://example.org/A\"/>\n",
        b: "    <owl:Class rdf:about=\"http://example.org/B\"/>\n",
        d: "    <owl:Class rdf:about=\"http://example.org/D\"/>\n",
        foot: "</rdf:RDF>\n",
    },
];

impl Sample {
    /// A line with the comment `text`.
    fn comment(&self, text: &str) -> String {
        match self.format {
            Format::RdfXml => format!("    <!-- {text} -->\n"),
            _ => format!("# {text}\n"),
        }
    }

    /// The class `name` with the label `label` and `comment` inside the axioms, on a line of its own where the format has
    /// one there.
    fn labelled(&self, name: &str, label: &str, comment: &str) -> String {
        const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
        let class = self.a.replace("/A", &format!("/{name}"));
        let class = class.replace(":A", &format!(":{name}"));
        match self.format {
            Format::Turtle => {
                format!(":{name} a owl:Class ;\n    # {comment}\n    <{RDFS}label> \"{label}\" .\n")
            }
            // A statement is one line: the comment ends it.
            Format::NTriples => format!(
                "{class}<http://example.org/{name}> <{RDFS}label> \"{label}\" . # {comment}\n"
            ),
            Format::Functional => format!(
                "{class}AnnotationAssertion(<{RDFS}label>\n    # {comment}\n    :{name} \"{label}\")\n"
            ),
            Format::Manchester => format!(
                "Class: :{name}\n    Annotations:\n        # {comment}\n        <{RDFS}label> \"{label}\"\n\n"
            ),
            _ => format!(
                "    <owl:Class rdf:about=\"http://example.org/{name}\">\n        <!-- {comment} -->\n        \
                 <rdfs:label xmlns:rdfs=\"{RDFS}\">{label}</rdfs:label>\n    </owl:Class>\n"
            ),
        }
    }

    fn file(&self, parts: &[&str]) -> String {
        format!("{}{}{}", self.head, parts.concat(), self.foot)
    }
}

/// The label `label` of the class `name`, as [`Sample::labelled`] has it.
fn label_of(name: &str, label: &str) -> Arc<Comp> {
    let annotation = model::annotation::build(
        "http://www.w3.org/2000/01/rdf-schema#label",
        label,
        &model::annotation::ValueType::Plain,
    );
    let subject = format!("http://example.org/{name}");
    let assertion = model::annotation::assertion(&subject, annotation);
    Arc::new(model::annotation::annotated(
        assertion,
        model::Annotations::new(),
    ))
}

/// Replaces the label `old` of the class `name` by `new`.
fn relabel(writer: &mut Writer, doc: DocId, name: &str, old: &str, new: &str) {
    let id = key_of(&writer.snapshot(), doc, &label_of(name, old));
    let component = label_of(name, new);
    apply(writer, vec![Command::ReplaceComponent { id, component }]);
}

/// The components of `text` as Horned-OWL reads the file, without the source text layer.
fn read_alone(format: Format, text: &str) -> BTreeSet<String> {
    let options = model::LoadOptions {
        format: Some(format),
        ..Default::default()
    };
    model::load(text.as_bytes(), &options)
        .unwrap_or_else(|e| panic!("{e}\n{text}"))
        .components
        .iter()
        .map(|comp| format!("{comp:?}"))
        .collect()
}

/// The lines of `part` stand in `whole` in the same order, byte for byte.
fn assert_lines_kept(part: &str, whole: &str) {
    let mut lines = whole.split_inclusive('\n');
    for line in part.split_inclusive('\n') {
        assert!(lines.any(|l| l == line), "{line:?} of\n{part}\nin\n{whole}");
    }
}

/// `text`, the file of `doc` as another program wrote it, read and compared as in the app.
fn compared_text(writer: &Writer, doc: DocId, format: Format, text: &str) -> Arc<External> {
    let Some(language) = syntax::SyntaxLanguage::for_format(format) else {
        panic!("no source text for {format}");
    };
    let tree = syntax::parse(language, text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let (parsed, source) =
        syntax::read_tree_pending(tree, &[]).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let file = FileState::of(text.as_bytes());
    let parsed = ParsedOntology {
        format,
        file,
        ..parsed
    };
    compared(writer, doc, parsed, ReadText::Source(source))
}

fn merge_text(writer: &mut Writer, doc: DocId, format: Format, text: &str) -> Merged {
    let plan = plan(writer, &compared_text(writer, doc, format, text));
    assert_eq!(plan.lost(), [] as [&str; 0], "{format}");
    apply_plan(writer, &plan)
}

fn add_class(writer: &mut Writer, doc: DocId, name: &str) {
    let component = declare_class(name);
    apply(writer, vec![Command::AddComponent { doc, component }]);
}

fn remove_class(writer: &mut Writer, doc: DocId, name: &str) {
    let declared = declare_class(name);
    let key = version(writer, doc)
        .store()
        .find(&declared)
        .unwrap_or_else(|| panic!("no {name}"));
    let id = AxiomId { doc, key };
    apply(writer, vec![Command::RemoveComponent { id }]);
}

#[test]
fn a_merge_keeps_every_line_of_the_file_and_undo_every_byte_of_mine() {
    for sample in &SAMPLES {
        for (eol, bom) in [("\n", ""), ("\r\n", ""), ("\r\n", "\u{feff}")] {
            let on_disk = |text: String| format!("{bom}{}", text.replace('\n', eol));
            let format = sample.format;
            let mut writer = Writer::new();
            let base = on_disk(sample.file(&[sample.a, sample.b]));
            let doc = read_document(&mut writer, format, &base);
            add_class(&mut writer, doc, "X");
            let mine = text_of(&writer, doc);
            // The other program orders the file anew, comments it and adds a class.
            let (first, second) = (
                sample.comment("reviewed 😀 – done"),
                sample.comment("not yet"),
            );
            let theirs = on_disk(sample.file(&[
                &first,
                sample.b,
                sample.d,
                &second,
                sample.a,
                &sample.comment("end"),
            ]));
            let merged = merge_text(&mut writer, doc, format, &theirs);
            assert_eq!(merged.conflicts, 0, "{format}");
            let written = text_of(&writer, doc);
            assert_lines_kept(&theirs, &written);
            assert_eq!(
                written.matches('\n').count(),
                written.matches(eol).count(),
                "{format}: line ends"
            );
            assert_model_follows_text(&writer, doc);
            let mut expected = read_alone(format, &theirs);
            expected.insert(format!("{:?}", declare_class("X")));
            assert_eq!(
                read_alone(format, &written),
                expected,
                "{format}\n{written}"
            );
            assert_eq!(comps(&writer, doc), expected, "{format}");
            assert!(
                version(&writer, doc).dirty(),
                "{format}: X is not in the file"
            );

            writer.undo().unwrap_or_else(|r| panic!("{format}: {r}"));
            assert_eq!(text_of(&writer, doc), mine, "{format}: undone");
            assert_model_follows_text(&writer, doc);
            writer.redo().unwrap_or_else(|r| panic!("{format}: {r}"));
            assert_eq!(text_of(&writer, doc), written, "{format}: redone");
            assert_model_follows_text(&writer, doc);
        }
    }
}

#[test]
fn a_merge_of_a_comment_alone_is_an_undo_step() {
    for sample in &SAMPLES {
        let format = sample.format;
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, &sample.file(&[sample.a, sample.b]));
        add_class(&mut writer, doc, "X");
        let mine = text_of(&writer, doc);
        let theirs = sample.file(&[sample.a, &sample.comment("checked"), sample.b]);
        let merged = merge_text(&mut writer, doc, format, &theirs);
        assert!(merged.applied.changed.texts.contains(&doc), "{format}");
        let written = text_of(&writer, doc);
        assert_lines_kept(&theirs, &written);
        assert!(has(&writer, doc, &declare_class("X")), "{format}");
        assert_eq!(
            writer.undo_state().undo.as_deref(),
            Some(commands::merge::LABEL),
            "{format}"
        );
        writer.undo().unwrap_or_else(|r| panic!("{format}: {r}"));
        assert_eq!(text_of(&writer, doc), mine, "{format}");
        writer.redo().unwrap_or_else(|r| panic!("{format}: {r}"));
        assert_eq!(text_of(&writer, doc), written, "{format}");
        // The step goes with the document's others when its file is taken.
        assert_eq!(writer.forget_undo(&BTreeSet::from([doc])), 2, "{format}");
    }
}

/// Plans the merge of `theirs` into `mine`, typed over `base` as input.
fn plan_typed(
    format: Format,
    base: &str,
    mine: &str,
    theirs: &str,
) -> Result<Plan, MergeRejection> {
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, format, base);
    common::input::input(&mut writer, doc, syntax::TextEdit::between(base, mine));
    compared_text(&writer, doc, format, theirs).plan(&writer.trial())
}

#[test]
fn a_merge_names_the_own_text_it_would_lose() {
    for sample in SAMPLES.iter().filter(|s| s.format != Format::RdfXml) {
        let format = sample.format;
        let (old, own) = (sample.comment("old"), sample.comment("my note 😀"));
        let base = sample.file(&[&old, sample.a, &old, sample.b]);
        let lost = |mine: &[&str], theirs: &[&str]| {
            let plan = plan_typed(format, &base, &sample.file(mine), &sample.file(theirs));
            plan.unwrap_or_else(|r| panic!("{format}: {r}"))
                .lost()
                .to_vec()
        };
        let mine = [&*old, sample.a, &own, &old, sample.b];
        assert_eq!(
            lost(&mine, &[&old, sample.a, &old, sample.b, sample.d]),
            ["# my note 😀"],
            "{format}"
        );
        // Both wrote it; another program took comments of the base out.
        assert!(
            lost(&mine, &[&own, sample.a, sample.b, sample.d]).is_empty(),
            "{format}"
        );
        // The same words as one that is there, written once more.
        let twice = [&*old, sample.a, &old, &old, sample.b];
        assert_eq!(
            lost(&twice, &[&old, sample.a, &old, sample.b, sample.d]),
            ["# old"],
            "{format}"
        );
        // Taken out here: the file still has it, so nothing goes.
        assert!(
            lost(
                &[sample.a, sample.b],
                &[&old, sample.a, &old, sample.b, sample.d]
            )
            .is_empty(),
            "{format}"
        );
    }
}

#[test]
fn a_merge_names_a_comment_of_both_that_goes_with_an_own_change() {
    for sample in &SAMPLES {
        let format = sample.format;
        let text = |label: &str, more: &str| {
            sample.file(&[&sample.labelled("A", label, "check with Graz"), more])
        };
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, &text("old", ""));
        relabel(&mut writer, doc, "A", "old", "new");
        // Typed in place, the comment is still there; written by a command it may have gone already.
        let mine = match format {
            Format::RdfXml => text_of(&writer, doc),
            _ => {
                writer.undo().unwrap_or_else(|r| panic!("{format}: {r}"));
                let edit = syntax::TextEdit::between(&text("old", ""), &text("new", ""));
                common::input::input(&mut writer, doc, edit);
                text("new", "")
            }
        };
        let theirs = compared_text(&writer, doc, format, &text("old", sample.d));
        let plan = plan(&writer, &theirs);
        apply_plan(&mut writer, &plan);
        let merged = text_of(&writer, doc);
        assert!(has(&writer, doc, &label_of("A", "new")), "{format}");
        if mine.contains("check with Graz") && !merged.contains("check with Graz") {
            let comment = sample.comment("check with Graz").trim().to_owned();
            assert_eq!(plan.lost(), [comment], "{format}\n{merged}");
        } else {
            assert!(plan.lost().is_empty(), "{format}: {:?}", plan.lost());
        }
    }
}

/// The writer drops a comment inside the axiom it writes anew: the own text does not have it any more when it comes to
/// the merge.
#[test]
fn a_merge_names_a_comment_an_own_change_had_taken_out_already() {
    let mut dropped = 0;
    for sample in &SAMPLES {
        let format = sample.format;
        let comment = sample.comment("check with Graz").trim().to_owned();
        let text = |label: &str, more: &str| {
            sample.file(&[&sample.labelled("A", label, "check with Graz"), more])
        };
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, &text("old", ""));
        relabel(&mut writer, doc, "A", "old", "new");
        let plan = plan(
            &writer,
            &compared_text(&writer, doc, format, &text("old", sample.d)),
        );
        apply_plan(&mut writer, &plan);
        let merged = text_of(&writer, doc);
        assert!(has(&writer, doc, &label_of("A", "new")), "{format}");
        if merged.contains(&comment) {
            assert!(plan.lost().is_empty(), "{format}: {:?}", plan.lost());
        } else {
            assert_eq!(plan.lost(), [comment], "{format}\n{merged}");
            dropped += 1;
        }
    }
    assert!(dropped > 0, "no format drops the comment");
}

/// The same words elsewhere in the text do not stand for the comment that goes.
#[test]
fn a_merge_names_one_of_two_equal_comments_that_goes_with_an_own_change() {
    let mut dropped = 0;
    for sample in &SAMPLES {
        let format = sample.format;
        let line = sample.comment("check with Graz");
        let comment = line.trim().to_owned();
        let text = |label: &str, more: &str| {
            sample.file(&[
                &sample.labelled("A", label, "check with Graz"),
                &line,
                sample.b,
                more,
            ])
        };
        for theirs in [text("old", sample.d), text("other", "")] {
            let mut writer = Writer::new();
            let doc = read_document(&mut writer, format, &text("old", ""));
            relabel(&mut writer, doc, "A", "old", "new");
            let plan = plan(&writer, &compared_text(&writer, doc, format, &theirs));
            apply_plan(&mut writer, &plan);
            let merged = text_of(&writer, doc);
            if merged.matches(&comment).count() == 2 {
                assert!(plan.lost().is_empty(), "{format}: {:?}", plan.lost());
            } else {
                assert_eq!(plan.lost(), [&*comment], "{format}\n{merged}");
                dropped += 1;
            }
        }
    }
    assert!(dropped > 0, "no format drops the comment");
}

/// Removed and added again with another value, an axiom is changed as well as one replaced in place.
#[test]
fn a_merge_names_a_comment_of_an_axiom_removed_and_added_again() {
    let mut dropped = 0;
    for sample in &SAMPLES {
        let format = sample.format;
        let comment = sample.comment("check with Graz").trim().to_owned();
        let labelled = sample.labelled("A", "old", "check with Graz");
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, &sample.file(&[&labelled]));
        let id = key_of(&writer.snapshot(), doc, &label_of("A", "old"));
        apply(&mut writer, vec![Command::RemoveComponent { id }]);
        let component = label_of("A", "new");
        apply(&mut writer, vec![Command::AddComponent { doc, component }]);
        let theirs = sample.file(&[&labelled, sample.d]);
        let plan = plan(&writer, &compared_text(&writer, doc, format, &theirs));
        apply_plan(&mut writer, &plan);
        let merged = text_of(&writer, doc);
        assert!(has(&writer, doc, &label_of("A", "new")), "{format}");
        if merged.contains(&comment) {
            assert!(plan.lost().is_empty(), "{format}: {:?}", plan.lost());
        } else {
            assert_eq!(plan.lost(), [comment], "{format}\n{merged}");
            dropped += 1;
        }
    }
    assert!(dropped > 0, "no format drops the comment");
}

/// Also in another language, or as an axiom of the same kind about the same entity.
#[test]
fn a_merge_names_a_comment_of_an_axiom_whose_place_another_took() {
    let with_comment =
        |axiom: &str| format!("SubClassOf(\n    # check with Graz\n    :A :{axiom})\n");
    let label = |label: &str| {
        format!(
            "AnnotationAssertion(<http://www.w3.org/2000/01/rdf-schema#label>\n    # check with Graz\n    :A {label})\n"
        )
    };
    let classes: String = ["A", "B", "C", "D"]
        .map(|name| format!("Declaration(Class(:{name}))\n"))
        .concat();
    let file = |axiom: &str| format!("{}{classes}{axiom})\n", SAMPLES[2].head);
    let lost = |old: &str, new: Option<&str>| {
        let base = file(old);
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, Format::Functional, &base);
        let only = |text: &str| {
            let empty = read_alone(Format::Functional, &file(""));
            let options = model::LoadOptions {
                format: Some(Format::Functional),
                ..Default::default()
            };
            let read = model::load(file(text).as_bytes(), &options);
            let read = read.unwrap_or_else(|e| panic!("{e}"));
            let mut found = read.components.into_iter();
            found
                .find(|comp| !empty.contains(&format!("{comp:?}")))
                .unwrap_or_else(|| panic!("nothing in {text}"))
        };
        let id = key_of(&writer.snapshot(), doc, &only(old));
        apply(&mut writer, vec![Command::RemoveComponent { id }]);
        if let Some(new) = new {
            let component = only(new);
            apply(&mut writer, vec![Command::AddComponent { doc, component }]);
        }
        let theirs = file(&format!("{old}Declaration(Class(:E))\n"));
        let plan = plan(
            &writer,
            &compared_text(&writer, doc, Format::Functional, &theirs),
        );
        plan.lost().to_vec()
    };
    let named = ["# check with Graz"];
    assert_eq!(lost(&with_comment("B"), Some("SubClassOf(:A :C)\n")), named);
    assert_eq!(
        lost(&label("\"old\"@en"), Some(&label("\"alt\"@de"))),
        named
    );
    // About another entity or of another kind, it does not stand for the one that went.
    assert!(lost(&with_comment("B"), None).is_empty());
    assert!(lost(&with_comment("B"), Some("SubClassOf(:D :C)\n")).is_empty());
    assert!(lost(&with_comment("B"), Some("DisjointClasses(:A :C)\n")).is_empty());
}

/// Taken out with the axiom around it, a comment is given up.
#[test]
fn a_merge_does_not_name_a_comment_that_went_with_its_axiom() {
    for sample in &SAMPLES {
        let format = sample.format;
        let labelled = sample.labelled("A", "old", "check with Graz");
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, &sample.file(&[&labelled]));
        let id = key_of(&writer.snapshot(), doc, &label_of("A", "old"));
        apply(&mut writer, vec![Command::RemoveComponent { id }]);
        let theirs = sample.file(&[&labelled, sample.d]);
        let plan = plan(&writer, &compared_text(&writer, doc, format, &theirs));
        assert!(!text_of(&writer, doc).contains("old"), "{format}");
        assert!(plan.lost().is_empty(), "{format}: {:?}", plan.lost());
    }
}

#[test]
fn a_merge_names_own_statements_that_state_no_axiom() {
    let base = format!("{OBJECTS}\n:B :unknown [ :p 1 ] .\n");
    let own = "[] <http://www.w3.org/1999/02/22-rdf-syntax-ns#first> 7 .";
    let mine = format!("{base}{own}\n");
    let theirs = format!("{base}:D a owl:Class .\n");
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, &mine);
    let source = writer
        .sources()
        .get(doc)
        .cloned()
        .unwrap_or_else(|| panic!("no text"));
    let residual = source.residual_triples(&version(&writer, doc));
    assert!(!residual.is_empty(), "the statement states an axiom");
    let plan = |mine: &str| {
        plan_typed(Format::Turtle, &base, mine, &theirs).unwrap_or_else(|r| panic!("{r}"))
    };
    assert_eq!(plan(&mine).lost(), [own]);
    assert!(plan(&format!("{base}:E a owl:Class .\n")).lost().is_empty());
}

#[test]
fn a_merge_names_a_label_both_replaced_and_keeps_both() {
    for sample in &SAMPLES {
        let format = sample.format;
        let text = |label: &str| sample.file(&[&sample.labelled("A", label, "note")]);
        let merge = |own: Option<&str>, theirs: &str| {
            let mut writer = Writer::new();
            let doc = read_document(&mut writer, format, &text("old"));
            match own {
                Some(own) => relabel(&mut writer, doc, "A", "old", own),
                None => {
                    let id = key_of(&writer.snapshot(), doc, &label_of("A", "old"));
                    apply(&mut writer, vec![Command::RemoveComponent { id }]);
                }
            }
            let plan = plan(&writer, &compared_text(&writer, doc, format, theirs));
            let merged = apply_plan(&mut writer, &plan);
            assert_eq!(merged.conflicts, 0, "{format}");
            assert_eq!(merged.both, plan.both(), "{format}");
            (writer, doc, merged.both)
        };
        let annotation = |label: &str| {
            let comp = label_of("A", label);
            let annotation = model::annotation::of_component(&comp.component);
            annotation.cloned().unwrap_or_else(|| panic!("no label"))
        };

        let (writer, doc, both) = merge(Some("mine"), &text("theirs"));
        assert!(has(&writer, doc, &label_of("A", "mine")), "{format}");
        assert!(has(&writer, doc, &label_of("A", "theirs")), "{format}");
        let replaced = ReplacedTwice {
            subject: Some("http://example.org/A".into()),
            mine: vec![annotation("mine")],
            theirs: vec![annotation("theirs")],
        };
        assert_eq!(both, [replaced], "{format}");

        // One side alone, both alike, or only taken out here: nothing stands twice for one.
        assert_eq!(merge(Some("mine"), &text("old")).2, [], "{format}");
        assert_eq!(merge(Some("same"), &text("same")).2, [], "{format}");
        assert_eq!(merge(None, &text("theirs")).2, [], "{format}");
    }
}

#[test]
fn a_statement_that_states_no_axiom_stays_beside_an_own_change_of_its_subject() {
    let label = "<http://www.w3.org/2000/01/rdf-schema#label>";
    let text = |value: &str, more: &str| {
        format!(
            "{OBJECTS}\n:Z a owl:Class ;\n    {label} \"{value}\" ;\n    :unknown [ :p 1 ] .\n{more}"
        )
    };
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, &text("old", ""));
    relabel(&mut writer, doc, "Z", "old", "new");
    let theirs = text("old", ":Z :unknown [ :p 2 ] .\n");
    let plan = plan(
        &writer,
        &compared_text(&writer, doc, Format::Turtle, &theirs),
    );
    apply_plan(&mut writer, &plan);
    let merged = text_of(&writer, doc);
    assert!(merged.contains("\"new\""), "{merged}");
    assert!(plan.lost().is_empty(), "{:?}", plan.lost());
    for statement in ["[ :p 1 ]", "[ :p 2 ]"] {
        assert!(merged.contains(statement), "{merged}");
    }
}

#[test]
fn a_merge_is_refused_while_the_own_text_does_not_read() {
    for sample in SAMPLES.iter().filter(|s| s.format != Format::RdfXml) {
        let format = sample.format;
        let broken = match format {
            Format::Manchester => "Class: :Half\n    SubClassOf: :A and\n\n",
            Format::Functional => "Declaration(Class(:Half\n",
            _ => ":Half a \n",
        };
        let base = sample.file(&[sample.a, sample.b]);
        let mine = sample.file(&[sample.a, broken, sample.b]);
        let refused = plan_typed(
            format,
            &base,
            &mine,
            &sample.file(&[sample.a, sample.b, sample.d]),
        );
        assert!(
            matches!(refused, Err(MergeRejection::Unread { .. })),
            "{format}: {refused:?}"
        );
    }
}

#[test]
fn a_merge_names_the_comments_of_a_file_whose_text_is_not_kept() {
    let mut parsed = file("Declaration(Class(:A))\n");
    parsed.format = Format::OwlXml;
    let mut writer = Writer::new();
    let doc = writer.add_document("o.owx".into(), Default::default(), parsed.clone());
    add_class(&mut writer, doc, "X");
    let text = "<Ontology><!-- checked --></Ontology>".to_owned();
    let compared = compared(&writer, doc, parsed, ReadText::Plain(text));
    assert_eq!(plan(&writer, &compared).lost(), ["<!-- checked -->"]);
}

#[test]
fn a_merge_planned_before_another_change_is_planned_again() {
    let sample = &SAMPLES[0];
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, sample.format, &sample.file(&[sample.a]));
    let theirs = sample.file(&[&sample.comment("checked"), sample.a, sample.d]);
    let external = compared_text(&writer, doc, sample.format, &theirs);
    let old = plan(&writer, &external);
    // A comment alone changes no axiom, and yet the text.
    let end = text_of(&writer, doc).len();
    let edit = syntax::TextEdit {
        range: end..end,
        text: "# mine\n".to_owned(),
    };
    common::input::input(&mut writer, doc, edit);
    let before = writer.revision();
    assert_eq!(
        writer.apply_merge(&old).err(),
        Some(MergeRejection::Changed(doc))
    );
    assert_eq!(writer.revision(), before);
    assert_eq!(plan(&writer, &external).lost(), ["# mine"]);
}

#[test]
fn a_document_that_is_the_file_after_the_merge_is_clean() {
    for sample in &SAMPLES {
        let format = sample.format;
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, &sample.file(&[sample.a]));
        add_class(&mut writer, doc, "B");
        let theirs = sample.file(&[sample.a, &sample.comment("mine too"), sample.b]);
        merge_text(&mut writer, doc, format, &theirs);
        assert_eq!(text_of(&writer, doc), theirs, "{format}");
        assert!(!version(&writer, doc).dirty(), "{format}");
        writer.undo().unwrap_or_else(|r| panic!("{format}: {r}"));
        assert!(
            version(&writer, doc).dirty(),
            "{format}: not the file any more"
        );
    }
}

#[test]
fn a_conflict_keeps_mine_in_the_text_of_the_file() {
    let head = format!(
        "Prefix(:=<{EX}>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<{EX}o0>\n"
    );
    let text = |a: &str, rest: &str| {
        format!("{head}Declaration(Annotation(rdfs:comment \"{a}\") Class(:A))\n{rest})\n")
    };
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Functional, &text("base", ""));
    common::input::type_over(&mut writer, doc, "\"base\"", "\"mine\"");
    let theirs = text("theirs", "# checked\nDeclaration(Class(:D))\n");
    let merged = merge_text(&mut writer, doc, Format::Functional, &theirs);
    assert_eq!(merged.conflicts, 1);
    assert_eq!(
        text_of(&writer, doc),
        theirs.replace("\"theirs\"", "\"mine\"")
    );
    assert_model_follows_text(&writer, doc);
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
    let merged = merge_text(
        &mut writer,
        doc,
        Format::Turtle,
        &format!("{OBJECTS}\n:C a owl:Class .\n"),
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
    let merged = merge_text(
        &mut writer,
        doc,
        Format::Turtle,
        &format!("{OBJECTS}{PROPERTY}{USE}\n:C a owl:Class .\n"),
    );
    assert_eq!(merged.conflicts, 1);
    assert!(has(&writer, doc, &uses_p()), "the file's axiom");
    assert!(has(&writer, doc, &declare_class("C")), "the rest");
    assert_model_follows_text(&writer, doc);
}

#[test]
fn a_frame_removed_on_one_side_stays_while_the_other_uses_it() {
    const HEAD: &str = "Prefix: : <http://example.org/>\nOntology: <http://example.org/o0>\n";
    let both = format!("{HEAD}Class: :A\n\nClass: :B\n");
    let sub = sub_class_of("A", "B");
    // The file removes the frame; mine has an entry for it.
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Manchester, &both);
    let component = Arc::clone(&sub);
    apply(&mut writer, vec![Command::AddComponent { doc, component }]);
    let merged = merge_text(
        &mut writer,
        doc,
        Format::Manchester,
        &format!("{HEAD}Class: :B\n\nClass: :C\n"),
    );
    assert_eq!(merged.conflicts, 1);
    assert!(has(&writer, doc, &sub), "mine");
    assert!(has(&writer, doc, &declare_class("C")), "the rest");
    assert_model_follows_text(&writer, doc);
    // The other way round.
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Manchester, &both);
    let id = key_of(&writer.snapshot(), doc, &declare_class("A"));
    apply(&mut writer, vec![Command::RemoveComponent { id }]);
    let merged = merge_text(
        &mut writer,
        doc,
        Format::Manchester,
        &format!("{HEAD}Class: :A\n    SubClassOf: :B\n\nClass: :B\n\nClass: :C\n"),
    );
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
    let merged = merge_text(
        &mut writer,
        doc,
        Format::Manchester,
        &format!("{HEAD}Class: :A\n    Annotations: :note :B\n\n{note}\nClass: :C\n"),
    );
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
    let theirs = format!("{OBJECTS}{PROPERTY}{USE}\n{annotated}");
    let expected = turtle_file(&theirs).components;
    let merged = merge_text(&mut writer, doc, Format::Turtle, &theirs);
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

const CLASSES: [&str; 5] = ["P", "Q", "R", "S", "T"];

/// A text of `sample` from `parts`: below 5 the declaration of a class (once), from 9 on a class with one of two labels
/// and a comment inside (once), else a comment.
fn text_of_parts(sample: &Sample, parts: &[usize]) -> String {
    let mut classes = BTreeSet::new();
    let parts: Vec<String> = parts
        .iter()
        .filter_map(|&part| match part {
            0..5 if classes.insert(part) => {
                let name = CLASSES[part];
                let block = sample.a.replace("/A", &format!("/{name}"));
                Some(block.replace(":A", &format!(":{name}")))
            }
            9.. if classes.insert((part - 9) / 2) => {
                let name = CLASSES[(part - 9) / 2];
                Some(sample.labelled(name, LABELS[(part - 9) % 2], &format!("inside {name}")))
            }
            0..5 | 9.. => None,
            _ => Some(sample.comment(&format!("note {part}"))),
        })
        .collect();
    sample.file(&parts.iter().map(String::as_str).collect::<Vec<_>>())
}

const LABELS: [&str; 2] = ["one", "two"];

proptest! {
    #[test]
    fn no_text_goes_with_a_merge_unsaid(
        format in 0usize..5,
        texts in prop::array::uniform3(prop::collection::vec(0usize..19, 0..12)),
    ) {
        let sample = &SAMPLES[format];
        let format = sample.format;
        let mut texts = texts;
        if format == Format::RdfXml {
            // No one types into this text: it has the comments of the base.
            let notes: Vec<usize> = texts[0].iter().copied().filter(|&part| part >= 5).collect();
            texts[1].retain(|&part| part < 5);
            texts[1].extend(notes);
        }
        // A class with a label in one of them is in all: a frame stays for what is said in it, which counts as a
        // conflict and is not the subject here.
        for class in 0..CLASSES.len() {
            let labelled = |parts: &Vec<usize>| parts.iter().any(|&part| part >= 9 && (part - 9) / 2 == class);
            if texts.iter().any(labelled) {
                for parts in &mut texts {
                    parts.push(class);
                }
            }
        }
        let [base, mine, theirs] = texts.map(|parts| text_of_parts(sample, &parts));
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, &base);
        if format == Format::RdfXml {
            let (now, then) = (read_alone(format, &base), read_alone(format, &mine));
            for name in CLASSES {
                let declares = |comps: &BTreeSet<String>| {
                    comps.iter().any(|comp| comp.contains(&format!("example.org/{name}\"")))
                };
                match (declares(&now), declares(&then)) {
                    (false, true) => add_class(&mut writer, doc, name),
                    (true, false) => remove_class(&mut writer, doc, name),
                    _ => {}
                }
                let label = |comps: &BTreeSet<String>| {
                    LABELS.into_iter().find(|label| comps.contains(&format!("{:?}", label_of(name, label))))
                };
                match (label(&now), label(&then)) {
                    (Some(old), Some(new)) if old != new => relabel(&mut writer, doc, name, old, new),
                    (Some(old), None) => {
                        let id = key_of(&writer.snapshot(), doc, &label_of(name, old));
                        apply(&mut writer, vec![Command::RemoveComponent { id }]);
                    }
                    (None, Some(new)) => {
                        apply(&mut writer, vec![Command::AddComponent { doc, component: label_of(name, new) }]);
                    }
                    _ => {}
                }
            }
        } else if base != mine {
            common::input::input(&mut writer, doc, syntax::TextEdit::between(&base, &mine));
        }
        let mine = text_of(&writer, doc);
        let plan = plan(&writer, &compared_text(&writer, doc, format, &theirs));
        apply_plan(&mut writer, &plan);
        let merged = text_of(&writer, doc);

        let [in_base, in_mine, in_theirs, in_merged] =
            [&base, &mine, &theirs, &merged].map(|text| read_alone(format, text));
        let expected: BTreeSet<String> = in_base
            .iter()
            .chain(&in_mine)
            .chain(&in_theirs)
            .filter(|comp| {
                let [base, mine, theirs] =
                    [&in_base, &in_mine, &in_theirs].map(|comps| comps.contains(*comp));
                if theirs == base { mine } else { theirs }
            })
            .cloned()
            .collect();
        prop_assert_eq!(in_merged, expected);
        let notes = (5..9).map(|note| format!("note {note}"));
        for note in notes.chain(CLASSES.map(|name| format!("inside {name}"))) {
            let note = sample.comment(&note).trim().to_owned();
            let [base, mine, theirs, merged] =
                [&base, &mine, &theirs, &merged].map(|text| text.matches(&note).count());
            // Written on one side since the base, or left alone on both.
            let written = mine.max(theirs);
            let due = if written > base { written } else { mine.min(theirs) };
            prop_assert!(
                merged >= due || plan.lost().contains(&note),
                "{} went from {}:\n{}", note, format, merged
            );
        }
        if merged != mine {
            writer.undo().unwrap_or_else(|e| panic!("{e}"));
            prop_assert_eq!(text_of(&writer, doc), mine);
            writer.redo().unwrap_or_else(|e| panic!("{e}"));
            prop_assert_eq!(text_of(&writer, doc), merged);
        }
    }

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

#[test]
fn a_merge_names_a_label_both_replaced_of_an_individual_without_iri() {
    let text = |label: &str| {
        format!(
            "{OBJECTS}\n_:x a :A ; <http://www.w3.org/2000/01/rdf-schema#label> \"{label}\" .\n"
        )
    };
    let plan = plan_typed(Format::Turtle, &text("old"), &text("mine"), &text("theirs"));
    let plan = plan.unwrap_or_else(|r| panic!("{r}"));
    let subjects: Vec<_> = plan
        .both()
        .iter()
        .map(|both| both.subject.as_deref())
        .collect();
    assert_eq!(subjects, [Some("_:x")]);
}
