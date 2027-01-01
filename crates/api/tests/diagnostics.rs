//! Core diagnostics: token locations, undoable quick fixes, settings and change events.

use std::fs;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use api::dto::ErrorDto;
use api::{
    Core, Diagnostic, Event, OpenOptions, QuickFixKind, SettingChangeDto, SettingLayer,
    SettingValueDto, Severity, rules,
};
use camino::{Utf8Path, Utf8PathBuf};

const ONTOLOGY: &str = "@prefix : <http://e/o#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
@prefix dcterms: <http://purl.org/dc/terms/> .
@prefix prov: <http://www.w3.org/ns/prov#> .
@prefix ex: <http://e/o#> .

<http://e/o> rdf:type owl:Ontology ;
    owl:versionIRI <http://e/o/2.0.0> ;
    owl:versionInfo \"1.0\" ;
    rdfs:comment \"No language\" ;
    dcterms:license <https://creativecommons.org/licenses/by/4.0/> .

dcterms:isReplacedBy rdf:type owl:AnnotationProperty .
dcterms:license rdf:type owl:AnnotationProperty .

:A rdf:type owl:Class ;
    rdfs:label \"A\"@en ;
    rdfs:comment \"The class A.\"@en .

:B rdf:type owl:Class ;
    rdfs:subClassOf :A ;
    rdfs:comment \"The class B.\"@en .

:p rdf:type owl:ObjectProperty .

:C rdf:type owl:Class ;
    rdfs:label \"C\"@en ;
    rdfs:comment \"The class C.\"@en ;
    rdfs:subClassOf [ rdf:type owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :Undeclared ] .

:Old rdf:type owl:Class ;
    rdfs:label \"Old\"@en ;
    rdfs:comment \"The old class.\"@en ;
    owl:deprecated true ;
    dcterms:isReplacedBy :A .

:D rdf:type owl:Class ;
    rdfs:label \"D\"@en ;
    rdfs:comment \"The class D.\"@en ;
    rdfs:subClassOf [ rdf:type owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :Old ] .
";

/// Upper bound for every wait; reached only if a test hangs.
const GUARD: Duration = Duration::from_secs(20);

struct Fixture {
    _dir: tempfile::TempDir,
    project: Utf8PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let path = api::absolute_path(&path).unwrap_or_else(|e| panic!("{e}"));
    let project = path.join("project");
    fs::create_dir_all(&project).unwrap_or_else(|e| panic!("{e}"));
    fs::write(project.join("main.ttl"), ONTOLOGY).unwrap_or_else(|e| panic!("{e}"));
    Fixture { _dir: dir, project }
}

fn open(project: &Utf8Path) -> (Core, Receiver<Event>) {
    // Undo of a fix that writes a file deletes it into a trash: a folder next to the project, not the system's.
    let core = Core::with(api::CoreOptions {
        trash: Some(std::sync::Arc::new(api::trash::FolderTrash::new(
            project.with_file_name("trash"),
        ))),
        ..api::CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let events = core.subscribe();
    core.open_project(
        project,
        &OpenOptions {
            offline: true,
            cache: Some(project.with_file_name("cache")),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{project}: {e}"));
    // Places need the source texts, mapped after opening.
    let deadline = Instant::now() + GUARD;
    while core.check().is_ok_and(|c| c.partial) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    (core, events)
}

fn check(core: &Core) -> Vec<Diagnostic> {
    core.check()
        .unwrap_or_else(|e| panic!("check: {e}"))
        .diagnostics
}

fn find(core: &Core, rule: &str) -> Option<Diagnostic> {
    check(core).into_iter().find(|d| d.rule == rule)
}

fn revision(core: &Core) -> api::dto::RevisionDto {
    core.check()
        .unwrap_or_else(|e| panic!("check: {e}"))
        .revision
}

#[test]
fn an_ontology_without_an_iri_is_named_by_its_file() {
    let fixture = fixture();
    fs::write(
        fixture.project.join("nameless.ttl"),
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n[] a owl:Ontology .\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _events) = open(&fixture.project);
    let problem =
        find(&core, "project.missing-ontology-iri").unwrap_or_else(|| panic!("no problem"));
    let told = format!("{:?} {:?}", problem.message, problem.detail);
    assert!(
        told.contains("nameless"),
        "the problem does not name its file"
    );
}

/// The datatype of a literal is marked where it is written, not where the text of a literal spells it.
#[test]
fn the_undeclared_datatype_of_a_literal_is_marked_in_every_format() {
    let owl = "http://www.w3.org/2002/07/owl#";
    let turtle = format!(
        "@prefix : <http://e/> .\n@prefix owl: <{owl}> .\n<http://e/o> a owl:Ontology .\n\
         :d a owl:DatatypeProperty .\n:i a owl:NamedIndividual ;\n    :d \":celsius\"^^:celsius .\n"
    );
    let functional = "Prefix(:=<http://e/>)\nOntology(<http://e/o>\nDeclaration(DataProperty(:d))\n\
                      Declaration(NamedIndividual(:i))\nDataPropertyAssertion(:d :i \":celsius\"^^:celsius)\n)\n";
    let manchester = "Prefix: : <http://e/>\nOntology: <http://e/o>\nDataProperty: :d\nIndividual: :i\n    \
                      Facts: :d \":celsius\"^^:celsius\n";
    let rdf_xml = format!(
        "<rdf:RDF xmlns=\"http://e/\" xmlns:owl=\"{owl}\" \
         xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n<owl:Ontology rdf:about=\"http://e/o\"/>\n\
         <owl:DatatypeProperty rdf:about=\"http://e/d\"/>\n<owl:NamedIndividual rdf:about=\"http://e/i\">\n\
         <d rdf:datatype=\"http://e/celsius\">5</d>\n</owl:NamedIndividual>\n</rdf:RDF>\n"
    );
    for (name, text, before) in [
        ("main.ttl", turtle.as_str(), "\":celsius\"^^"),
        ("main.ofn", functional, "\":celsius\"^^"),
        ("main.omn", manchester, "\":celsius\"^^"),
        ("main.rdf", rdf_xml.as_str(), "rdf:datatype=\""),
    ] {
        let f = fixture();
        fs::remove_file(f.project.join("main.ttl")).unwrap_or_else(|e| panic!("{e}"));
        fs::write(f.project.join(name), text).unwrap_or_else(|e| panic!("{e}"));
        let (core, _) = open(&f.project);
        let undeclared = find(&core, rules::OWL_UNDECLARED_ENTITY)
            .unwrap_or_else(|| panic!("{name}: nothing undeclared"));
        let place = undeclared
            .location()
            .unwrap_or_else(|| panic!("{name}: no place"));
        let line = text
            .lines()
            .nth(place.line.unwrap_or_default() - 1)
            .unwrap_or_default();
        let column = place.column.unwrap_or_default() - 1;
        assert!(
            line[..column].ends_with(before),
            "{name}: {} at {column} of {line}",
            undeclared.rule
        );
    }
}

#[test]
fn location_is_the_token() {
    let f = fixture();
    let (core, _) = open(&f.project);
    let text = fs::read_to_string(f.project.join("main.ttl")).unwrap_or_else(|e| panic!("{e}"));
    let token_at = |d: &Diagnostic| -> String {
        let l = d.location().unwrap_or_else(|| panic!("no place"));
        let line = text
            .lines()
            .nth(l.line.unwrap_or_default() - 1)
            .unwrap_or_default();
        line.chars()
            .skip(l.column.unwrap_or_default() - 1)
            .collect()
    };
    let undeclared =
        find(&core, rules::OWL_UNDECLARED_ENTITY).unwrap_or_else(|| panic!("undeclared"));
    assert!(
        token_at(&undeclared).starts_with(":Undeclared"),
        "{undeclared:#?}"
    );
    let deprecated =
        find(&core, rules::OWL_DEPRECATED_USAGE).unwrap_or_else(|| panic!("deprecated"));
    assert!(
        token_at(&deprecated).starts_with(":Old ]"),
        "{deprecated:#?}"
    );
    let unused = find(&core, rules::PREFIX_UNUSED).unwrap_or_else(|| panic!("unused"));
    assert!(token_at(&unused).starts_with("prov:"), "{unused:#?}");
    let version = find(&core, rules::META_VERSION_MISMATCH).unwrap_or_else(|| panic!("version"));
    assert!(
        token_at(&version).starts_with("<http://e/o/2.0.0>"),
        "{version:#?}"
    );
    let literal = find(&core, rules::LITERAL_NO_LANGUAGE).unwrap_or_else(|| panic!("literal"));
    assert!(
        token_at(&literal).starts_with("No language"),
        "{literal:#?}"
    );
}

/// Applies the first quick fix that changes the model; the problem is gone, undo brings it back.
fn fix_and_undo(core: &Core, events: &Receiver<Event>, rule: &str) {
    let diagnostic = find(core, rule).unwrap_or_else(|| panic!("no {rule}: {:#?}", check(core)));
    let index = diagnostic
        .fixes
        .iter()
        .position(|f| matches!(f.kind, QuickFixKind::Change { .. }))
        .unwrap_or_else(|| {
            panic!("{rule} has no quick fix that changes the model: {diagnostic:#?}")
        });
    let preview = core
        .preview_quick_fix(&diagnostic.id, &diagnostic.fixes[index].key, None)
        .unwrap_or_else(|e| panic!("{rule}: preview: {e}"));
    assert!(
        !preview.added.is_empty() || !preview.removed.is_empty() || !preview.other.is_empty(),
        "{rule}: {preview:#?}"
    );
    while events.try_recv().is_ok() {}
    core.apply_quick_fix(
        &diagnostic.id,
        &diagnostic.fixes[index].key,
        None,
        &preview.key,
    )
    .unwrap_or_else(|e| panic!("{rule}: apply: {e}"));
    let deadline = Instant::now() + GUARD;
    let mut told = false;
    while Instant::now() < deadline && !told {
        if let Ok(Event::DiagnosticsChanged(changed)) =
            events.recv_timeout(Duration::from_millis(100))
        {
            told = changed.all
                || changed.removed.contains(&diagnostic.id)
                || changed.changed.contains(&diagnostic.id);
        }
    }
    assert!(told, "{rule}: no event about the fixed diagnostic");
    assert!(
        check(core).iter().all(|d| d.id != diagnostic.id),
        "{rule}: still there after the fix"
    );
    core.undo().unwrap_or_else(|e| panic!("{rule}: undo: {e}"));
    assert!(
        check(core).iter().any(|d| d.id == diagnostic.id),
        "{rule}: not back after undo"
    );
}

#[test]
fn quick_fixes_remove_their_problem_and_undo_restores_it() {
    let f = fixture();
    let (core, events) = open(&f.project);
    for rule in [
        rules::META_VERSION_MISMATCH,
        rules::LITERAL_NO_LANGUAGE,
        rules::PREFIX_UNUSED,
        rules::OWL_UNDECLARED_ENTITY,
        rules::OWL_DEPRECATED_USAGE,
        rules::ANNOTATION_MISSING_LABEL,
        rules::MODELING_MISSING_INVERSE,
    ] {
        fix_and_undo(&core, &events, rule);
    }
}

#[test]
fn every_diagnostic_has_a_quick_fix() {
    let f = fixture();
    let (core, _) = open(&f.project);
    for diagnostic in check(&core) {
        assert!(!diagnostic.fixes.is_empty(), "{diagnostic:#?}");
    }
}

#[test]
fn rules_switched_in_the_settings() {
    let f = fixture();
    let (core, _) = open(&f.project);
    assert!(find(&core, rules::PREFIX_UNUSED).is_some());
    core.set_diagnostic_rule(rules::PREFIX_UNUSED, false, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(find(&core, rules::PREFIX_UNUSED).is_none());
    core.set_diagnostic_rule(rules::LITERAL_NO_LANGUAGE, true, Some(Severity::Error))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        find(&core, rules::LITERAL_NO_LANGUAGE).map(|d| d.severity),
        Some(Severity::Error)
    );
    let off = Some(SettingValueDto::Bool(false));
    change(&core, vec![entry(GROUPS, "modeling", off)], &[]);
    assert!(
        check(&core)
            .iter()
            .all(|d| !d.rule.starts_with("modeling."))
    );
    // Back to the defaults: the settings file has no table left.
    core.set_diagnostic_rule(rules::PREFIX_UNUSED, true, None)
        .unwrap_or_else(|e| panic!("{e}"));
    core.set_diagnostic_rule(rules::LITERAL_NO_LANGUAGE, true, None)
        .unwrap_or_else(|e| panic!("{e}"));
    change(&core, vec![entry(GROUPS, "modeling", None)], &[]);
    let settings = fs::read_to_string(f.project.join(".noesis/settings.toml")).unwrap_or_default();
    assert!(!settings.contains("diagnostics"), "{settings}");
}

#[test]
fn unresolved_import_can_be_removed_and_undone() {
    let f = fixture();
    let path = f.project.join("main.ttl");
    fs::write(
        &path,
        ONTOLOGY.replace(
            "rdf:type owl:Ontology ;",
            "rdf:type owl:Ontology ; owl:imports <http://e/missing> ;",
        ),
    )
    .expect("write");
    let (core, events) = open(&f.project);
    fix_and_undo(&core, &events, rules::IMPORT_UNRESOLVED);
}

#[test]
fn text_problems_include_project_findings_at_each_catalog_entry() {
    let f = fixture();
    let path = "catalog-v001.xml";
    let text = "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\r\n<!-- 🦉 -->\r\n<uri name=\"http://e/O\" uri=\"main.ttl\"/>\r\n</catalog>";
    fs::write(f.project.join(path), text).expect("catalog");
    let (core, _) = open(&f.project);
    let mismatch = find(&core, rules::PROJECT_CATALOG_IRI_MISMATCH).expect("mismatch");
    let location = &mismatch.locations[0];
    let marks = core.text_problems(path).expect("text problems");
    let problem = marks
        .problems
        .iter()
        .find(|p| p.id == mismatch.id)
        .expect("project problem");
    assert_eq!(problem.line, Some(3));
    let range = problem.range.expect("marked entry");
    let bytes = location.range.clone().expect("catalog range");
    let editor: Vec<_> = text.replace("\r\n", "\n").encode_utf16().collect();
    assert_eq!(
        String::from_utf16(&editor[range.from..range.to]).expect("marked text"),
        text[bytes]
    );
    assert_eq!(marks.hash, Some(core.read_file(path).expect("file").hash));
    assert!(
        core.text_problems("other.txt")
            .expect("unrelated")
            .problems
            .is_empty()
    );
}

#[test]
fn an_edited_catalog_never_pairs_old_marks_with_a_new_hash() {
    let f = fixture();
    let path = "catalog-v001.xml";
    let text = r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog"><uri name="http://e/O" uri="main.ttl"/></catalog>"#;
    fs::write(f.project.join(path), text).unwrap();
    let (core, _) = open(&f.project);
    find(&core, rules::PROJECT_CATALOG_IRI_MISMATCH).expect("mismatch");
    fs::write(
        f.project.join(path),
        text.replace("<uri", "<!-- moved -->\n<uri"),
    )
    .unwrap();
    let marks = core.text_problems(path).unwrap();
    assert!(marks.problems.is_empty() || marks.hash != Some(core.read_file(path).unwrap().hash));
}

#[test]
fn a_catalog_iri_that_differs_only_in_case_says_so() {
    for (name, case_only) in [("O", true), ("wrong", false)] {
        let f = fixture();
        fs::write(f.project.join("catalog-v001.xml"), format!(
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<uri name=\"http://e/{name}\" uri=\"main.ttl\"/>\n</catalog>"
        )).expect("catalog");
        let (core, _) = open(&f.project);
        let mismatch = find(&core, rules::PROJECT_CATALOG_IRI_MISMATCH).expect("mismatch");
        assert_eq!(
            mismatch.message.english().contains("only in case"),
            case_only
        );
        assert_eq!(mismatch.locations[0].line, Some(2));
    }
}

#[test]
fn catalog_conflicts_mark_both_entries_and_header() {
    let f = fixture();
    fs::write(f.project.join("catalog-v001.xml"),
        "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<uri name=\"http://e/wrong\" uri=\"main.ttl\"/>\n<uri name=\"http://e/wrong\" uri=\"other.ttl\"/>\n</catalog>"
    ).expect("catalog");
    fs::write(
        f.project.join("other.ttl"),
        ONTOLOGY.replace("http://e/o", "http://e/other"),
    )
    .expect("ontology");
    fs::create_dir_all(f.project.join("sub")).expect("folder");
    fs::write(f.project.join("sub/catalog-v001.xml"),
        "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<uri name=\"http://e/wrong\" uri=\"../main.ttl\"/>\n</catalog>"
    ).expect("subcatalog");
    let (core, _) = open(&f.project);
    let duplicate = find(&core, rules::PROJECT_CATALOG_DUPLICATE).expect("duplicate");
    assert_eq!(duplicate.locations.len(), 2);
    assert!(duplicate.locations.iter().all(|l| l.range.is_some()));
    let conflict = find(&core, rules::PROJECT_CATALOG_CONFLICT).expect("conflict");
    assert_eq!(conflict.locations.len(), 2);
    assert_ne!(conflict.locations[0].file, conflict.locations[1].file);
    let titles: Vec<String> = conflict.fixes.iter().map(|f| f.title.english()).collect();
    assert_eq!(
        titles,
        [
            "Remove Entry in sub/catalog-v001.xml (Line 2)",
            "Remove Entry in catalog-v001.xml (Line 3)"
        ],
        "two entries of files with the same name"
    );
    let mismatch = find(&core, rules::PROJECT_CATALOG_IRI_MISMATCH).expect("mismatch");
    assert_eq!(mismatch.locations.len(), 2);
    assert!(mismatch.locations.iter().any(|l| l.doc.is_some()));
    let input = mismatch
        .fixes
        .iter()
        .position(|fix| matches!(fix.kind, QuickFixKind::Input { .. }))
        .expect("IRI input");
    let preview = core
        .preview_quick_fix(
            &mismatch.id,
            &mismatch.fixes[input].key,
            Some("http://e/wrong"),
        )
        .expect("preview");
    core.apply_quick_fix(
        &mismatch.id,
        &mismatch.fixes[input].key,
        Some("http://e/wrong"),
        &preview.key,
    )
    .expect("fix");
    assert!(check(&core).iter().all(|d| d.id != mismatch.id));
    core.undo().expect("undo");
    assert!(check(&core).iter().any(|d| d.id == mismatch.id));
}

#[test]
fn rejections_are_response_diagnostics_only() {
    use commands::{ConflictCause, Rejection, Touch, Violation, ViolationKind};
    let f = fixture();
    let (core, _) = open(&f.project);
    let snapshot = core.snapshots().latest();
    let doc = snapshot.documents().next().expect("document");
    let key = doc.store().iter().next().expect("component").0;
    let axiom = model::AxiomId { doc: doc.id(), key };
    let before = check(&core);
    let error = core.refuse(Rejection::Invalid(vec![Violation {
        command: 0,
        kind: ViolationKind::Duplicate { existing: axiom },
    }]));
    let response = ErrorDto::from(&error);
    let diagnostic = response.diagnostics.first().expect("diagnostic");
    assert_eq!(diagnostic.rule, rules::COMMAND_INVALID);
    assert_eq!(diagnostic.location().and_then(|l| l.axiom), Some(axiom));
    assert!(diagnostic.location().is_some_and(|l| l.range.is_some()));
    assert!(diagnostic.detail.is_some());
    let conflict = core.refuse(Rejection::Conflict {
        expected: snapshot.revision(),
        current: snapshot.revision(),
        cause: ConflictCause::Overlap(vec![Touch::Component(axiom)]),
    });
    assert_eq!(
        ErrorDto::from(&conflict).diagnostics[0].rule,
        rules::COMMAND_CONFLICT
    );
    let read_only = core.refuse(Rejection::ReadOnly(vec![model::ReadOnly {
        doc: doc.id(),
        reasons: vec![model::ReadOnlyReason::OutsideProject],
    }]));
    let response = ErrorDto::from(&read_only);
    assert_eq!(response.diagnostics[0].rule, rules::COMMAND_READ_ONLY);
    assert_eq!(
        response.diagnostics[0].location().and_then(|l| l.doc),
        Some(doc.id())
    );
    let pending = core.refuse(Rejection::SourcePending(doc.id()));
    assert_eq!(
        ErrorDto::from(&pending).diagnostics[0].rule,
        rules::COMMAND_INVALID
    );
    assert!(
        ErrorDto::from(&api::ApiError::Invalid(api::foreign("test")))
            .diagnostics
            .is_empty()
    );
    assert_eq!(check(&core), before);
}

#[test]
fn catalog_entry_fix_is_one_undoable_file_step() {
    let f = fixture();
    let catalog = f.project.join("catalog-v001.xml");
    fs::write(&catalog, "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<uri name=\"http://e/missing\" uri=\"missing.ttl\"/>\n</catalog>").expect("write");
    let original = fs::read(&catalog).expect("read");
    let (core, events) = open(&f.project);
    fix_and_undo(&core, &events, rules::CATALOG_TARGET_MISSING);
    assert_eq!(fs::read(&catalog).expect("read"), original);
}

#[test]
fn undeclared_iris_in_unmapped_rdf_are_located_and_fixable() {
    let f = fixture();
    fs::write(
        f.project.join("main.ttl"),
        format!("{ONTOLOGY}\n:Lost :unknownProperty :Missing .\n"),
    )
    .expect("write");
    let (core, _) = open(&f.project);
    let diagnostics = check(&core);
    assert!(
        diagnostics
            .iter()
            .any(|d| d.rule == rules::OWL_UNDECLARED_ENTITY
                && d.message.english().contains("unknownProperty")),
        "{diagnostics:#?}"
    );
    let diagnostic = diagnostics
        .iter()
        .find(|d| {
            d.rule == rules::OWL_UNDECLARED_ENTITY
                && d.message.english().contains("unknownProperty")
        })
        .expect("diagnostic");
    let preview = core
        .preview_quick_fix(&diagnostic.id, &diagnostic.fixes[0].key, None)
        .expect("preview");
    core.apply_quick_fix(&diagnostic.id, &diagnostic.fixes[0].key, None, &preview.key)
        .expect("declare");
    assert!(check(&core).iter().all(|d| d.id != diagnostic.id));
    core.undo().expect("undo");
    assert!(check(&core).iter().any(|d| d.id == diagnostic.id));
}

#[test]
fn exclude_duplicate_file_and_undo_restores_project() {
    let f = fixture();
    fs::write(f.project.join("copy.ttl"), ONTOLOGY).expect("write");
    let (core, _) = open(&f.project);
    let d = find(&core, rules::PROJECT_DUPLICATE_ONTOLOGY_IRI).expect("duplicate");
    let index = d
        .fixes
        .iter()
        .position(|f| f.title.english().starts_with("Exclude"))
        .expect("exclude fix");
    let p = core
        .preview_quick_fix(&d.id, &d.fixes[index].key, None)
        .expect("preview");
    core.apply_quick_fix(&d.id, &d.fixes[index].key, None, &p.key)
        .expect("exclude");
    assert!(find(&core, rules::PROJECT_DUPLICATE_ONTOLOGY_IRI).is_none());
    core.undo().expect("undo");
    assert!(find(&core, rules::PROJECT_DUPLICATE_ONTOLOGY_IRI).is_some());
}

/// An exclusion written with `.` and `..` excludes the file it names.
#[test]
fn excluded_file_with_dot_dot_is_excluded() {
    let f = fixture();
    fs::write(f.project.join("copy.ttl"), ONTOLOGY).expect("write");
    fs::create_dir_all(f.project.join(".noesis")).expect("folder");
    fs::write(
        f.project.join(".noesis/settings.toml"),
        "[project]\nexclude = [\"sub/../copy.ttl\"]\n",
    )
    .expect("settings");
    let (core, _) = open(&f.project);
    assert!(find(&core, rules::PROJECT_DUPLICATE_ONTOLOGY_IRI).is_none());
}

#[test]
fn web_rule_is_cached_and_respects_settings_and_offline() {
    let server = testkit::http::Server::start(|_| testkit::http::Reply::status(404));
    let f = fixture();
    fs::write(
        f.project.join("main.ttl"),
        ONTOLOGY.replace(
            "<http://e/o> rdf:type",
            &format!("<{}> rdf:type", server.url("/ontology")),
        ),
    )
    .expect("write");
    let core = Core::new().expect("core");
    core.open_project(
        &f.project,
        &OpenOptions {
            cache: Some(f.project.with_file_name("web-cache")),
            ..OpenOptions::default()
        },
    )
    .expect("open");
    core.wait_for_sources().expect("sources");
    assert!(find(&core, rules::MODELING_NOT_ON_WEB).is_some());
    assert!(find(&core, rules::MODELING_NOT_ON_WEB).is_some());
    assert_eq!(server.requests().len(), 1);
    core.set_diagnostic_rule(rules::MODELING_NOT_ON_WEB, false, None)
        .expect("disable");
    assert!(find(&core, rules::MODELING_NOT_ON_WEB).is_none());
    core.set_diagnostic_rule(rules::MODELING_NOT_ON_WEB, true, None)
        .expect("enable");
    let (offline, _) = open(&f.project);
    assert!(find(&offline, rules::MODELING_NOT_ON_WEB).is_none());
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn rejection_carries_diagnostics_without_error_dto() {
    use api::dto::{CommandDto, TransactionDto};
    let f = fixture();
    let (core, _) = open(&f.project);
    let snapshot = core.snapshots().latest();
    let doc = snapshot.documents().next().expect("document").id();
    let set = |namespace: &str, expected| TransactionDto {
        label: api::foreign("Set prefix"),
        expected,
        commands: vec![CommandDto::SetPrefix {
            doc: doc.into(),
            prefix: "p".into(),
            namespace: namespace.into(),
        }],
    };
    core.execute(set("http://e/one#", snapshot.revision().into()))
        .expect("first");
    let error = core
        .execute(set("http://e/two#", snapshot.revision().into()))
        .expect_err("stale");
    let response = ErrorDto::from(&error);
    assert_eq!(response.code, api::dto::ErrorCode::Rejected);
    assert_eq!(response.diagnostics[0].rule, rules::COMMAND_CONFLICT);
    assert_eq!(
        response.diagnostics[0].location().and_then(|l| l.doc),
        Some(doc)
    );
}

#[test]
fn rejected_payload_uses_its_command_document() {
    use api::dto::{CommandDto, TransactionDto};
    let f = fixture();
    fs::write(
        f.project.join("other.ttl"),
        ONTOLOGY.replace("http://e/o", "http://e/other"),
    )
    .expect("write");
    let (core, _) = open(&f.project);
    let snapshot = core.snapshots().latest();
    let target = snapshot
        .documents()
        .find(|d| d.path().ends_with("other.ttl"))
        .expect("target")
        .id();
    let error = core
        .execute(TransactionDto {
            label: api::foreign("Invalid namespace"),
            expected: snapshot.revision().into(),
            commands: vec![CommandDto::SetPrefix {
                doc: target.into(),
                prefix: "bad".into(),
                namespace: "relative".into(),
            }],
        })
        .expect_err("rejected");
    let response = ErrorDto::from(&error);
    assert_eq!(
        response.diagnostics[0].location().and_then(|l| l.doc),
        Some(target)
    );
}

#[test]
fn new_imports_are_resolved_before_check_and_undo() {
    use api::edit::{FieldEditDto, FieldTarget, FieldValueDto, OntologyGroup};
    let f = fixture();
    let (core, _) = open(&f.project);
    let snapshot = core.snapshots().latest();
    let doc = snapshot.documents().next().expect("document").id();
    core.edit_field(FieldEditDto {
        target: FieldTarget::AddToOntology {
            doc: doc.into(),
            group: OntologyGroup::Imports,
        },
        value: FieldValueDto::Text {
            text: "<http://e/new-missing>".into(),
        },
        expected: snapshot.revision().into(),
    })
    .expect("import");
    assert!(find(&core, rules::IMPORT_UNRESOLVED).is_some());
    core.undo().expect("undo");
    assert!(find(&core, rules::IMPORT_UNRESOLVED).is_none());
}

#[test]
fn every_occurrence_of_an_iri_is_marked() {
    let f = fixture();
    fs::write(f.project.join("main.ttl"), format!("{ONTOLOGY}\n:Twice a owl:Class ; rdfs:subClassOf [ a owl:Class ; owl:intersectionOf (:Repeated [ a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :Repeated ]) ] .")).expect("write");
    let (core, _) = open(&f.project);
    let diagnostic = check(&core)
        .into_iter()
        .find(|d| {
            d.rule == rules::OWL_UNDECLARED_ENTITY && d.message.english().contains("Repeated")
        })
        .expect("undeclared");
    assert!(diagnostic.locations.len() >= 2, "{diagnostic:#?}");
}

#[test]
fn catalog_conflicts_mapping_and_folder_fixes_roundtrip() {
    let catalog = |entries: &str| {
        format!(
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n{entries}</catalog>"
        )
    };
    for rule in [
        rules::PROJECT_CATALOG_DUPLICATE,
        rules::PROJECT_CATALOG_CONFLICT,
        rules::PROJECT_CATALOG_IRI_MISMATCH,
        rules::CATALOG_SHADOWED,
        rules::CATALOG_REWRITE_TARGET_MISSING,
    ] {
        let f = fixture();
        fs::write(
            f.project.join("other.ttl"),
            ONTOLOGY.replace("http://e/o", "http://e/other"),
        )
        .expect("other");
        let entries = match rule {
            rules::PROJECT_CATALOG_DUPLICATE => {
                "<uri name=\"http://e/o\" uri=\"main.ttl\"/>\n<uri name=\"http://e/o\" uri=\"other.ttl\"/>\n"
            }
            rules::PROJECT_CATALOG_IRI_MISMATCH => {
                "<uri name=\"http://e/wrong\" uri=\"main.ttl\"/>\n"
            }
            rules::CATALOG_REWRITE_TARGET_MISSING => {
                "<rewriteURI uriStartString=\"http://e/\" rewritePrefix=\"imports/obo/\"/>\n"
            }
            _ => {
                "<uri name=\"http://e/o\" uri=\"main.ttl\"/>\n<nextCatalog catalog=\"sub/catalog-v001.xml\"/>\n"
            }
        };
        fs::write(f.project.join("catalog-v001.xml"), catalog(entries)).expect("catalog");
        if matches!(
            rule,
            rules::PROJECT_CATALOG_CONFLICT | rules::CATALOG_SHADOWED
        ) {
            fs::create_dir_all(f.project.join("sub")).expect("sub");
            fs::write(
                f.project.join("sub/catalog-v001.xml"),
                catalog(&format!(
                    "<uri name=\"http://e/o\" uri=\"../{}\"/>\n",
                    if rule == rules::CATALOG_SHADOWED {
                        "main.ttl"
                    } else {
                        "other.ttl"
                    }
                )),
            )
            .expect("subcatalog");
        }
        let (core, events) = open(&f.project);
        fix_and_undo(&core, &events, rule);
    }
}

#[test]
fn map_local_file_and_copy_cached_import_roundtrip() {
    for local_copy in [false, true] {
        let f = fixture();
        fs::write(
            f.project.join("main.ttl"),
            ONTOLOGY.replace(
                "rdf:type owl:Ontology ;",
                "rdf:type owl:Ontology ; owl:imports <http://e/lib> ;",
            ),
        )
        .expect("write");
        let content = "@prefix owl: <http://www.w3.org/2002/07/owl#> . <http://e/lib> a owl:Ontology . <http://e/lib#C> a owl:Class .";
        if local_copy {
            let cache = resolver::Cache::new(f.project.with_file_name("cache"));
            cache
                .store(
                    &resolver::Response {
                        requested: "http://e/lib",
                        iri: "http://e/lib",
                        bytes: content.into(),
                        content_type: Some("text/turtle".into()),
                        ..resolver::Response::default()
                    },
                    std::time::SystemTime::now(),
                )
                .expect("cache");
        }
        let (core, events) = open(&f.project);
        if local_copy {
            fix_and_undo(&core, &events, rules::CATALOG_NO_LOCAL_COPY);
        } else {
            let local = f.project.with_file_name("library.ttl");
            fs::write(&local, content).expect("local file");
            let d = find(&core, rules::IMPORT_UNRESOLVED).expect("missing");
            let index = d
                .fixes
                .iter()
                .position(|f| matches!(f.kind, QuickFixKind::Input { .. }))
                .expect("mapping");
            let p = core
                .preview_quick_fix(&d.id, &d.fixes[index].key, Some(local.as_str()))
                .expect("preview");
            assert!(p.confirm && !p.files.is_empty());
            core.apply_quick_fix(&d.id, &d.fixes[index].key, Some(local.as_str()), &p.key)
                .expect("map");
            assert!(find(&core, rules::IMPORT_UNRESOLVED).is_none());
            core.undo().expect("undo");
            assert!(find(&core, rules::IMPORT_UNRESOLVED).is_some());
        }
    }
}

#[test]
fn catalog_fix_preserves_external_edits() {
    let f = fixture();
    let path = f.project.join("catalog-v001.xml");
    let text = "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<uri name=\"http://e/lib\" uri=\"missing.ttl\"/>\n</catalog>";
    fs::write(&path, text).expect("write");
    let (core, _) = open(&f.project);
    let d = find(&core, rules::CATALOG_TARGET_MISSING).expect("missing");
    let p = core
        .preview_quick_fix(&d.id, &d.fixes[0].key, None)
        .expect("preview");
    let external = format!("{text}\n<!-- external edit -->");
    fs::write(&path, &external).expect("external edit");
    assert!(
        core.apply_quick_fix(&d.id, &d.fixes[0].key, None, &p.key)
            .is_err()
    );
    assert_eq!(fs::read_to_string(&path).expect("read"), external);
}

#[test]
fn minified_catalog_fix_removes_the_selected_entry() {
    let f = fixture();
    let path = f.project.join("catalog-v001.xml");
    fs::write(
        f.project.join("other.ttl"),
        ONTOLOGY.replace("http://e/o", "http://e/other"),
    )
    .expect("other");
    let original = "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"><uri name=\"http://e/o\" uri=\"main.ttl\"/><uri name=\"http://e/o\" uri=\"other.ttl\"/></catalog>";
    fs::write(&path, original).expect("catalog");
    let (core, _) = open(&f.project);
    let d = find(&core, rules::PROJECT_CATALOG_DUPLICATE).expect("duplicate");
    assert_ne!(d.locations[0].range, d.locations[1].range);
    let preview = core
        .preview_quick_fix(&d.id, &d.fixes[0].key, None)
        .expect("preview");
    core.apply_quick_fix(&d.id, &d.fixes[0].key, None, &preview.key)
        .expect("fix");
    let after = fs::read_to_string(&path).expect("read");
    assert!(
        after.contains("main.ttl") && !after.contains("other.ttl"),
        "{after}"
    );
    core.undo().expect("undo");
    assert_eq!(fs::read_to_string(&path).expect("read"), original);
}

#[test]
fn repeated_catalog_entry_warns_and_its_fix_removes_the_repetition() {
    let f = fixture();
    let path = f.project.join("catalog-v001.xml");
    let original = "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">
<uri name=\"http://e/o\" uri=\"main.ttl\"/>
<uri name=\"http://e/o\" uri=\"main.ttl\"/>
</catalog>";
    fs::write(&path, original).expect("catalog");
    let (core, _) = open(&f.project);
    let d = find(&core, rules::PROJECT_CATALOG_REPEATED).expect("repeated");
    assert_eq!(d.severity, api::Severity::Warning);
    // Marked at the repetition; the first entry is named, not marked.
    assert_eq!(d.locations.len(), 1);
    assert_eq!(d.locations[0].line, Some(3));
    assert_eq!(d.related[0].line, Some(2));
    assert!(find(&core, rules::PROJECT_CATALOG_DUPLICATE).is_none());
    let titles: Vec<_> = d.fixes.iter().map(|f| f.title.english()).collect();
    assert_eq!(
        titles[0], "Remove Entry in catalog-v001.xml (Line 3)",
        "{titles:?}"
    );
    let preview = core
        .preview_quick_fix(&d.id, &d.fixes[0].key, None)
        .expect("preview");
    core.apply_quick_fix(&d.id, &d.fixes[0].key, None, &preview.key)
        .expect("fix");
    let after = fs::read_to_string(&path).expect("read");
    assert_eq!(after.matches("main.ttl").count(), 1, "{after}");
    assert!(find(&core, rules::PROJECT_CATALOG_REPEATED).is_none());
    core.undo().expect("undo");
    assert_eq!(fs::read_to_string(&path).expect("read"), original);
}

#[test]
fn keeping_a_value_keeps_it_also_in_a_read_only_import() {
    let f = fixture();
    let lib = f.project.with_file_name("library.ttl");
    fs::write(&lib, "@prefix owl: <http://www.w3.org/2002/07/owl#> . @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> . <http://e/lib> a owl:Ontology . <http://e/o#A> rdfs:label \"A\"@en .").expect("library");
    fs::write(
        f.project.join("main.ttl"),
        ONTOLOGY
            .replace(
                "rdf:type owl:Ontology ;",
                "rdf:type owl:Ontology ; owl:imports <http://e/lib> ;",
            )
            .replace("rdfs:label \"A\"@en", "rdfs:label \"A\"@en, \"Other\"@en"),
    )
    .expect("main");
    fs::write(f.project.join("catalog-v001.xml"), format!("<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"><uri name=\"http://e/lib\" uri=\"{}\"/></catalog>", resolver::file_iri(&lib))).expect("catalog");
    let (core, _) = open(&f.project);
    let d = find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).expect("conflict");
    assert!(d.message.english().contains("2 values"));
    let keep = fix_titled(&d, "Delete all English labels except “A”");
    let labels = |value: &str| {
        let snapshot = core.snapshots().latest();
        d.locations
            .iter()
            .filter_map(|l| l.axiom)
            .filter(|id| {
                snapshot.component(*id).is_some_and(|c| {
                    matches!(model::facts::shape(&c.component), model::facts::Shape::AnnotationAssertion { value: v, .. } if v.text() == Some(value))
                })
            })
            .count()
    };
    assert_eq!(labels("A"), 2);
    let p = core
        .preview_quick_fix(&d.id, &keep.key, None)
        .expect("preview");
    assert_eq!(p.removed.len(), 1);
    core.apply_quick_fix(&d.id, &keep.key, None, &p.key)
        .expect("keep A");
    assert_eq!((labels("A"), labels("Other")), (2, 0));
    assert!(find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).is_none());
}

#[test]
fn functional_annotation_fixes_respect_read_only_imports() {
    let f = fixture();
    let lib = f.project.with_file_name("library.ttl");
    fs::write(&lib, "@prefix owl: <http://www.w3.org/2002/07/owl#> . @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> . <http://e/lib> a owl:Ontology . <http://e/o#A> rdfs:label \"Imported\"@en .").expect("library");
    fs::write(
        f.project.join("main.ttl"),
        ONTOLOGY
            .replace(
                "rdf:type owl:Ontology ;",
                "rdf:type owl:Ontology ; owl:imports <http://e/lib> ;",
            )
            .replace("rdfs:label \"A\"@en", "rdfs:label \"Local\"@en"),
    )
    .expect("main");
    fs::write(f.project.join("catalog-v001.xml"), format!("<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"><uri name=\"http://e/lib\" uri=\"{}\"/></catalog>", resolver::file_iri(&lib))).expect("catalog");
    let (core, _) = open(&f.project);
    let d = find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).expect("conflict");
    let titles: Vec<_> = d.fixes.iter().map(|f| f.title.english()).collect();
    assert!(titles.iter().any(|t| t.contains("Imported")), "{titles:?}");
    assert!(titles.iter().all(|t| !t.contains("Local")), "{titles:?}");
    let p = core
        .preview_quick_fix(&d.id, &d.fixes[0].key, None)
        .expect("preview");
    core.apply_quick_fix(&d.id, &d.fixes[0].key, None, &p.key)
        .expect("keep imported value");
    assert!(find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).is_none());
    core.undo().expect("undo");
    assert!(find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).is_some());
}

/// It would stay a label in the library, and the problem with it.
#[test]
fn a_label_that_is_also_in_a_read_only_import_offers_to_become_no_comment() {
    let long = "A thing that stands for all the other things.";
    for (imported, offered) in [(long, false), ("A", true)] {
        let f = fixture();
        let lib = f.project.with_file_name("library.ttl");
        fs::write(&lib, format!("@prefix owl: <http://www.w3.org/2002/07/owl#> . @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> . <http://e/lib> a owl:Ontology . <http://e/o#A> rdfs:label \"{imported}\"@en .")).expect("library");
        fs::write(
            f.project.join("main.ttl"),
            ONTOLOGY
                .replace(
                    "rdf:type owl:Ontology ;",
                    "rdf:type owl:Ontology ; owl:imports <http://e/lib> ;",
                )
                .replace("\"A\"@en", &format!("\"A\"@en, \"{long}\"@en")),
        )
        .expect("main");
        fs::write(f.project.join("catalog-v001.xml"), format!("<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"><uri name=\"http://e/lib\" uri=\"{}\"/></catalog>", resolver::file_iri(&lib))).expect("catalog");
        let (core, _) = open(&f.project);
        let d = find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).expect("conflict");
        let titles: Vec<_> = d.fixes.iter().map(|f| f.title.english()).collect();
        assert_eq!(
            titles.iter().any(|t| t.ends_with(" a Comment")),
            offered,
            "{titles:?}"
        );
    }
}

#[test]
fn resolver_diagnostic_id_survives_a_source_shift() {
    use api::dto::{CommandDto, TransactionDto};
    let f = fixture();
    fs::write(
        f.project.join("main.ttl"),
        ONTOLOGY.replace(
            "rdf:type owl:Ontology ;",
            "rdf:type owl:Ontology ; owl:imports <http://e/missing> ;",
        ),
    )
    .expect("write");
    let (core, _) = open(&f.project);
    let before = find(&core, rules::IMPORT_UNRESOLVED).expect("import");
    let doc = before.location().and_then(|l| l.doc).expect("document");
    core.execute(TransactionDto {
        label: api::foreign("Add prefix"),
        expected: revision(&core),
        commands: vec![CommandDto::SetPrefix {
            doc: doc.into(),
            prefix: "added".into(),
            namespace: "http://added/".into(),
        }],
    })
    .expect("prefix");
    let after = find(&core, rules::IMPORT_UNRESOLVED).expect("import after edit");
    assert_eq!(after.id, before.id);
    assert_ne!(
        after.location().and_then(|l| l.line),
        before.location().and_then(|l| l.line)
    );
}

#[test]
fn problems_in_one_document_share_its_path() {
    let f = fixture();
    let ontology = f.project.join("main.ttl");
    fs::write(
        &ontology,
        format!(
            "{ONTOLOGY}
:first a .

:C a owl:Class .

:second a .
"
        ),
    )
    .expect("write ontology");
    let (core, _) = open(&f.project);
    let in_file: Vec<Diagnostic> = check(&core)
        .into_iter()
        .filter(|d| d.location().is_some_and(|l| *l.file == ontology))
        .collect();
    let syntax: Vec<&Diagnostic> = in_file
        .iter()
        .filter(|d| d.rule == rules::SYNTAX_PARSE_ERROR)
        .collect();
    assert!(!syntax.is_empty(), "{in_file:#?}");
    assert!(in_file.len() > 2, "{in_file:#?}");
    let first = syntax[0].location().map(|l| &l.file).expect("place");
    for d in &in_file {
        for l in &d.locations {
            assert!(
                std::sync::Arc::ptr_eq(&l.file, first),
                "{}: {}",
                d.rule,
                l.file
            );
        }
    }
}

#[test]
fn syntax_and_catalog_diagnostic_ids_survive_a_source_shift() {
    use api::ReloadOptions;
    use api::dto::{CommandDto, TransactionDto};

    let f = fixture();
    let ontology = f.project.join("main.ttl");
    let broken = "\n:broken a .\n";
    fs::write(&ontology, format!("{ONTOLOGY}{broken}")).expect("write ontology");
    let catalog = f.project.join("catalog-v001.xml");
    let entry = "<uri name=\"http://e/missing\" uri=\"missing.ttl\"/>";
    fs::write(
        &catalog,
        format!("<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">{entry}</catalog>"),
    )
    .expect("write catalog");
    let (core, _) = open(&f.project);
    let syntax_before = check(&core)
        .into_iter()
        .find(|d| {
            d.rule == rules::SYNTAX_PARSE_ERROR && d.location().is_some_and(|l| *l.file == ontology)
        })
        .expect("syntax diagnostic");
    let catalog_before = find(&core, rules::CATALOG_TARGET_MISSING).expect("catalog diagnostic");

    let doc = syntax_before
        .location()
        .and_then(|l| l.doc)
        .expect("document");
    core.execute(TransactionDto {
        label: api::foreign("Add prefix before the syntax error"),
        expected: revision(&core),
        commands: vec![CommandDto::SetPrefix {
            doc: doc.into(),
            prefix: "shift".into(),
            namespace: "http://shift/".into(),
        }],
    })
    .expect("shift syntax error");
    let syntax_after = check(&core)
        .into_iter()
        .find(|d| {
            d.rule == rules::SYNTAX_PARSE_ERROR && d.location().is_some_and(|l| *l.file == ontology)
        })
        .expect("syntax diagnostic after shift");
    assert_eq!(syntax_after.id, syntax_before.id);
    assert_ne!(
        syntax_after.location().and_then(|l| l.line),
        syntax_before.location().and_then(|l| l.line)
    );

    fs::write(
        &catalog,
        format!("<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<!-- shifted -->\n{entry}</catalog>"),
    )
    .expect("shift catalog");
    core.reload(std::slice::from_ref(&catalog), &ReloadOptions::default())
        .expect("reload catalog");
    let catalog_after = find(&core, rules::CATALOG_TARGET_MISSING).expect("catalog after shift");
    assert_eq!(catalog_after.id, catalog_before.id);
    assert_ne!(
        catalog_after.location().and_then(|l| l.line),
        catalog_before.location().and_then(|l| l.line)
    );
}

fn doc_of(core: &Core) -> api::DocId {
    check(core)
        .iter()
        .find_map(|d| d.location().and_then(|l| l.doc))
        .unwrap_or_else(|| panic!("a document"))
}

fn problems(core: &Core, view: &api::view::ViewRef) -> Vec<api::ViewProblem> {
    // While the findings are built the core answers with what it has (`partial`); the tests ask for the whole.
    let deadline = Instant::now() + GUARD;
    loop {
        let answer = core
            .view_problems(view)
            .unwrap_or_else(|e| panic!("view problems: {e}"));
        if !answer.partial || Instant::now() > deadline {
            return answer.problems;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn location_anchor_is_the_token() {
    use api::view::ViewRef;
    let f = fixture();
    let (core, _) = open(&f.project);
    let undeclared =
        find(&core, rules::OWL_UNDECLARED_ENTITY).unwrap_or_else(|| panic!("undeclared"));
    let place = undeclared.location().unwrap_or_else(|| panic!("no place"));
    assert!(
        matches!(&place.anchor, Some(api::Anchor::Row { iri: Some(iri), literal: None, .. })
            if iri == "http://e/o#Undeclared"),
        "{place:#?}"
    );
    // The axiom is edited in the view of its owner `:C`.
    assert_eq!(
        place.view,
        Some(ViewRef::Entity {
            iri: "http://e/o#C".into()
        })
    );
}

#[test]
fn language_fix_previews_the_changed_annotation() {
    let f = fixture();
    fs::write(
        f.project.join("other.ofn"),
        r#"Prefix(:=<http://example.org/more#>)
        Ontology(<http://example.org/more>
        Annotation(Annotation(<http://www.w3.org/2000/01/rdf-schema#comment> "nested")
            <http://www.w3.org/2000/01/rdf-schema#comment> "outer")
        SubClassOf(Annotation(<http://www.w3.org/2000/01/rdf-schema#comment> "axiom") :A :B))"#,
    )
    .unwrap();
    let (core, _) = open(&f.project);
    let diagnostics = check(&core);
    for word in ["nested", "axiom"] {
        let issue = diagnostics.iter().find(|d| d.rule == rules::LITERAL_NO_LANGUAGE
            && matches!(&d.locations[0].anchor, Some(api::Anchor::Row { literal: Some(text), .. }) if text == word)).unwrap();
        let preview = core
            .preview_quick_fix(&issue.id, &issue.fixes[0].key, None)
            .unwrap();
        for (rows, suffix) in [(&preview.removed, ""), (&preview.added, "@en")] {
            let expected = format!("\"{word}\"{suffix}");
            assert!(rows.iter().flat_map(|row| &row.tokens).any(|token| matches!(token, api::view::TokenDto::Literal { text, .. } if text == &expected)), "{rows:?}");
        }
    }
}

#[test]
fn text_without_a_language_is_marked_at_its_type() {
    let f = fixture();
    fs::write(
        f.project.join("other.ofn"),
        r#"Ontology(<http://example.org/more>
        Annotation(Annotation(<http://www.w3.org/2000/01/rdf-schema#comment> "nested")
            <http://www.w3.org/2000/01/rdf-schema#comment> "outer"))"#,
    )
    .unwrap();
    let (core, _) = open(&f.project);
    let diagnostics = check(&core);
    let issue = diagnostics
        .iter()
        .find(|d| {
            d.rule == rules::LITERAL_NO_LANGUAGE && d.locations[0].file.ends_with("other.ofn")
        })
        .unwrap();
    let view = issue.locations[0].view.as_ref().unwrap();
    let mut paths: Vec<_> = problems(&core, view)
        .into_iter()
        .filter(|p| p.rule == rules::LITERAL_NO_LANGUAGE)
        .map(|p| serde_json::to_value(p).unwrap()["value_type_path"].clone())
        .collect();
    paths.sort_by_key(|path| path.as_array().map(Vec::len));
    assert_eq!(paths, [serde_json::json!([]), serde_json::json!([0])]);
    let nested = diagnostics.iter().find(|d| d.rule == rules::LITERAL_NO_LANGUAGE
        && matches!(&d.locations[0].anchor, Some(api::Anchor::Row { literal: Some(text), .. }) if text == "nested")).unwrap();
    let key = &nested.fixes[0].key;
    let preview = core.preview_quick_fix(&nested.id, key, None).unwrap();
    core.apply_quick_fix(&nested.id, key, None, &preview.key)
        .unwrap();
    let left = problems(&core, view)
        .into_iter()
        .filter(|p| p.rule == rules::LITERAL_NO_LANGUAGE)
        .collect::<Vec<_>>();
    assert_eq!(left.len(), 1);
    assert_eq!(
        serde_json::to_value(&left[0]).unwrap()["value_type_path"],
        serde_json::json!([])
    );
    core.undo().unwrap();
    assert!(check(&core).iter().any(|d| d.id == nested.id));
}

#[test]
fn location_anchor_is_the_literal() {
    let f = fixture();
    let (core, _) = open(&f.project);
    let no_language = find(&core, rules::LITERAL_NO_LANGUAGE).unwrap_or_else(|| panic!("literal"));
    let place = no_language.location().unwrap_or_else(|| panic!("no place"));
    assert!(
        matches!(&place.anchor, Some(api::Anchor::Row { literal: Some(text), .. })
            if text == "No language"),
        "{place:#?}"
    );
    assert!(matches!(
        place.view,
        Some(api::view::ViewRef::Ontology { .. })
    ));
}

#[test]
fn location_anchor_is_prefix_and_header() {
    let f = fixture();
    let (core, _) = open(&f.project);
    let unused = find(&core, rules::PREFIX_UNUSED).unwrap_or_else(|| panic!("unused"));
    let place = unused.location().unwrap_or_else(|| panic!("no place"));
    assert!(
        matches!(&place.anchor, Some(api::Anchor::Prefix { name, .. }) if !name.is_empty()),
        "{place:#?}"
    );
    assert!(
        check(&core).iter().any(|d| d
            .locations
            .iter()
            .any(|l| matches!(l.anchor, Some(api::Anchor::Header { .. })))),
        "a diagnostic of the header"
    );
}

#[test]
fn diagnostics_by_id_skips_unknown_ids() {
    let f = fixture();
    let (core, _) = open(&f.project);
    wait_positioned(&core);
    let all = check(&core);
    let ids = vec![
        all[1].id.clone(),
        "ffffffffffffffff".to_owned(),
        all[0].id.clone(),
    ];
    let found = core
        .diagnostics_by_id(&ids)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        found.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
        [all[1].id.as_str(), all[0].id.as_str()]
    );
}

#[test]
fn view_problems_of_ontology_view_leave_out_classes() {
    use api::view::ViewRef;
    let f = fixture();
    let (core, _) = open(&f.project);
    let view = ViewRef::Ontology {
        doc: doc_of(&core).into(),
    };
    let found = problems(&core, &view);
    assert!(
        found.iter().any(|p| p.rule == rules::PREFIX_UNUSED),
        "{found:#?}"
    );
    assert!(
        found.iter().all(
            |p| p.rule != rules::OWL_UNDECLARED_ENTITY && p.rule != rules::OWL_DEPRECATED_USAGE
        ),
        "{found:#?}"
    );
}

#[test]
fn view_problems_follow_the_view_order() {
    use api::view::ViewRef;
    let f = fixture();
    let (core, _) = open(&f.project);
    let doc = doc_of(&core);
    let names: Vec<String> = core
        .view_ontology(doc)
        .unwrap_or_else(|e| panic!("{e}"))
        .prefixes
        .into_iter()
        .map(|p| p.name)
        .collect();
    let found = problems(&core, &ViewRef::Ontology { doc: doc.into() });
    let positions: Vec<usize> = found
        .iter()
        .filter_map(|p| match &p.anchor {
            api::Anchor::Prefix { name, .. } => names.iter().position(|n| n == name),
            _ => None,
        })
        .collect();
    assert!(positions.len() > 1, "{found:#?}");
    assert!(positions.is_sorted(), "{positions:?}");
}

#[test]
fn view_problems_of_entity_view_do_not_count_usages() {
    use api::view::ViewRef;
    let f = fixture();
    let (core, _) = open(&f.project);
    let own = problems(
        &core,
        &ViewRef::Entity {
            iri: "http://e/o#C".into(),
        },
    );
    let undeclared = own
        .iter()
        .find(|p| p.rule == rules::OWL_UNDECLARED_ENTITY)
        .unwrap_or_else(|| panic!("{own:#?}"));
    assert!(undeclared.counted);
    // In the view of the undeclared entity the axiom is a usage.
    let used = problems(
        &core,
        &ViewRef::Entity {
            iri: "http://e/o#Undeclared".into(),
        },
    );
    let undeclared = used
        .iter()
        .find(|p| p.rule == rules::OWL_UNDECLARED_ENTITY)
        .unwrap_or_else(|| panic!("{used:#?}"));
    assert!(!undeclared.counted);
}

#[test]
fn information_counts_like_any_problem_in_views_and_texts() {
    use api::view::ViewRef;
    let f = fixture();
    fs::create_dir_all(f.project.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        f.project.join(".noesis/settings.toml"),
        format!(
            "version = 1\n[diagnostics.rules]\n\"{}\" = \"Info\"\n\"{}\" = \"Info\"\n",
            rules::OWL_UNDECLARED_ENTITY,
            rules::PROJECT_CATALOG_IRI_MISMATCH
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let catalog = "catalog-v001.xml";
    fs::write(
        f.project.join(catalog),
        "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<uri name=\"http://e/wrong\" uri=\"main.ttl\"/>\n</catalog>",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    // In the usages it does not count, as no problem does there.
    for (name, counted) in [("C", true), ("Undeclared", false)] {
        let view = ViewRef::Entity {
            iri: format!("http://e/o#{name}").into(),
        };
        let found = problems(&core, &view);
        let undeclared = found
            .iter()
            .find(|p| p.rule == rules::OWL_UNDECLARED_ENTITY)
            .unwrap_or_else(|| panic!("{found:#?}"));
        assert_eq!(
            (undeclared.severity, undeclared.counted),
            (Severity::Info, counted),
            "{name}"
        );
    }
    let text = core
        .text_problems(catalog)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        text.problems
            .iter()
            .any(|p| p.rule == rules::PROJECT_CATALOG_IRI_MISMATCH && p.severity == Severity::Info),
        "{text:#?}"
    );
}

#[test]
fn response_diagnostics_have_anchors_and_no_change_fixes() {
    use commands::{Rejection, Violation, ViolationKind};
    let f = fixture();
    let (core, _) = open(&f.project);
    let snapshot = core.snapshots().latest();
    let doc = snapshot.documents().next().expect("document");
    let key = doc.store().iter().next().expect("component").0;
    let axiom = model::AxiomId { doc: doc.id(), key };
    let error = core.refuse(Rejection::Invalid(vec![Violation {
        command: 0,
        kind: ViolationKind::Duplicate { existing: axiom },
    }]));
    for d in ErrorDto::from(&error).diagnostics {
        assert!(d.locations.iter().all(|l| l.anchor.is_some()), "{d:#?}");
        assert!(
            d.fixes
                .iter()
                .all(|fix| matches!(fix.kind, QuickFixKind::Navigate { .. })),
            "{d:#?}"
        );
    }
}

fn catalog_project(f: &Fixture) {
    fs::write(f.project.join("catalog-v001.xml"),
        "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<uri name=\"http://e/wrong\" uri=\"main.ttl\"/>\n<uri name=\"http://e/wrong\" uri=\"other.ttl\"/>\n</catalog>"
    ).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        f.project.join("other.ttl"),
        ONTOLOGY.replace("http://e/o", "http://e/other"),
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn problem_summary_groups_project_and_files() {
    use api::{ProblemFilter, ProblemGroupKey};
    let f = fixture();
    catalog_project(&f);
    let (core, _) = open(&f.project);
    let summary = summary_of(&core, &ProblemFilter::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(summary.groups[0].key, ProblemGroupKey::Project);
    assert_eq!(summary.groups[0].title, "");
    let titles: Vec<&str> = summary.groups[1..]
        .iter()
        .map(|g| g.title.as_str())
        .collect();
    assert!(titles.contains(&"main.ttl"), "{titles:?}");
    assert!(titles.is_sorted(), "{titles:?}");
    // The groups hold every diagnostic.
    let sum: usize = summary
        .groups
        .iter()
        .map(|g| {
            let c = g.counts;
            c.error + c.warning + c.weak_warning + c.info
        })
        .sum();
    assert_eq!(sum, check(&core).len());
    // The project group has the `project.*` rules and only them.
    let page = core
        .problem_page(&ProblemGroupKey::Project, &ProblemFilter::default(), 0, 100)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!page.items.is_empty());
    assert!(page.items.iter().all(|d| d.rule.starts_with("project.")));
}

#[test]
fn problem_page_is_paged_and_sorted() {
    use api::{ProblemFilter, ProblemGroupKey};
    let f = fixture();
    let (core, _) = open(&f.project);
    let summary = summary_of(&core, &ProblemFilter::default()).unwrap_or_else(|e| panic!("{e}"));
    let group = summary
        .groups
        .iter()
        .max_by_key(|g| g.counts.weak_warning + g.counts.warning + g.counts.error)
        .unwrap_or_else(|| panic!("a group"));
    let key: &ProblemGroupKey = &group.key;
    // Two pages join only if they come from one stand of the lists; the places in the texts may still follow.
    let deadline = Instant::now() + GUARD;
    let (all, second) = loop {
        let all = core
            .problem_page(key, &ProblemFilter::default(), 0, 1000)
            .unwrap_or_else(|e| panic!("{e}"));
        let second = core
            .problem_page(key, &ProblemFilter::default(), 2, 2)
            .unwrap_or_else(|e| panic!("{e}"));
        if all.stand == second.stand || Instant::now() > deadline {
            break (all, second);
        }
    };
    assert!(all.total >= 4, "{}", all.total);
    assert_eq!(all.items.len(), all.total);
    let order: Vec<_> = all
        .items
        .iter()
        .map(|d| {
            let l = d.location().unwrap_or_else(|| panic!("place"));
            (d.severity, l.line, l.column)
        })
        .collect();
    assert!(order.is_sorted(), "{order:?}");
    assert_eq!(second.stand, all.stand);
    assert_eq!(second.total, all.total);
    assert_eq!(
        second.items.iter().map(|d| &d.id).collect::<Vec<_>>(),
        all.items[2..4].iter().map(|d| &d.id).collect::<Vec<_>>()
    );
}

/// The groups of `sources` in `order`, once the whole check stands and names are told apart.
fn problem_groups(
    core: &Core,
    sources: &[api::ProblemSource],
    order: api::ProblemOrder,
) -> Vec<api::ListedGroup> {
    summary_of(core, &api::ProblemFilter::default()).unwrap_or_else(|e| panic!("{e}"));
    core.entity_kinds_in(&api::view::EntityScope::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let groups = core
        .problem_groups(&api::ProblemFilter::default(), sources, order, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!groups.partial);
    let known = core
        .problem_groups(
            &api::ProblemFilter::default(),
            sources,
            order,
            Some(groups.made),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((known.made, known.groups), (groups.made, None));
    groups.groups.unwrap_or_else(|| panic!("no groups"))
}

/// By severity, each problem stands once, in the order of the files; a file and a list of ids are asked for alike, and
/// ids that are gone are left out.
#[test]
fn problem_groups_list_every_id_once() {
    use api::{ListedGroupKey, ProblemFilter, ProblemGroupKey, ProblemOrder, ProblemSource};
    let f = fixture();
    catalog_project(&f);
    let (core, _) = open(&f.project);
    let groups = problem_groups(
        &core,
        &[api::ProblemSource::All, api::ProblemSource::All],
        ProblemOrder::Severity,
    );
    let mut ids: Vec<String> = groups.iter().flat_map(|g| g.ids.clone()).collect();
    let all = check(&core);
    let severity = |id: &str| {
        all.iter()
            .find(|d| d.id == id)
            .unwrap_or_else(|| panic!("{id}"))
            .severity
    };
    let mut last = None;
    for group in &groups {
        let ListedGroupKey::Severity { severity: of } = &group.key else {
            panic!("{:?}", group.key);
        };
        assert!(last < Some(*of), "the most severe first");
        last = Some(*of);
        assert!(group.ids.iter().all(|id| severity(id) == *of));
        let c = group.counts;
        assert_eq!(
            c.error + c.warning + c.weak_warning + c.info,
            group.ids.len()
        );
    }
    ids.sort();
    let mut expected: Vec<String> = all.iter().map(|d| d.id.clone()).collect();
    expected.sort();
    assert_eq!(ids, expected);

    // A file, as its group of the window has it.
    let filter = ProblemFilter::default();
    let key = summary_of(&core, &filter)
        .unwrap_or_else(|e| panic!("{e}"))
        .groups
        .into_iter()
        .map(|group| group.key)
        .find(|key| matches!(key, ProblemGroupKey::File { path, .. } if path.ends_with("main.ttl")))
        .unwrap_or_else(|| panic!("no main.ttl"));
    let page: Vec<String> = core
        .problem_page(&key, &filter, 0, 1000)
        .unwrap_or_else(|e| panic!("{e}"))
        .items
        .into_iter()
        .map(|d| d.id)
        .collect();
    let ProblemGroupKey::File { doc: Some(doc), .. } = key else {
        panic!("{key:?}");
    };
    let given = |source| problem_groups(&core, &[source], ProblemOrder::Given);
    for source in [
        ProblemSource::File { doc },
        ProblemSource::Group { key: key.clone() },
    ] {
        let groups = given(source);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].key, ListedGroupKey::All);
        assert_eq!(groups[0].ids, page);
    }
    let two = vec![page[1].clone(), page[0].clone()];
    let asked = vec![
        two[0].clone(),
        "gone".to_owned(),
        two[1].clone(),
        two[0].clone(),
    ];
    assert_eq!(given(ProblemSource::Ids { ids: asked })[0].ids, two);
    let gone = vec!["gone".to_owned()];
    assert_eq!(given(ProblemSource::Ids { ids: gone }), Vec::new());
}

const NAMED: &str = "@prefix a: <http://e/a#> .
@prefix b: <http://e/b#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://e/main> a owl:Ontology .
a:X1 a owl:Class ; rdfs:label \"State\" .
b:X1 a owl:Class ; rdfs:label \"State\" .
a:X2 a owl:Class ; rdfs:label \"apple\" .
a:X3 a owl:Class ; rdfs:subClassOf a:Gone .
";

/// By entity, the groups have the names the rest of the app shows, told apart, and stand in their order.
#[test]
fn groups_by_entity_are_named_and_sorted_as_the_settings_say() {
    use api::{ListedGroupKey, ProblemOrder};
    let f = fixture();
    fs::write(f.project.join("main.ttl"), NAMED).unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    let named = || -> Vec<(String, String)> {
        problem_groups(&core, &[api::ProblemSource::All], ProblemOrder::Entity)
            .into_iter()
            .filter_map(|group| match group.key {
                ListedGroupKey::Entity { iri: Some(iri) } => {
                    Some((iri.to_string(), group.entity.unwrap_or_default()))
                }
                _ => None,
            })
            .collect()
    };
    let pair = |iri: &str, text: &str| (iri.to_owned(), text.to_owned());
    assert_eq!(
        named(),
        vec![
            pair("http://e/a#X1", "a:X1 (State)"),
            pair("http://e/a#X2", "apple"),
            pair("http://e/b#X1", "b:X1 (State)"),
            pair("http://e/a#X3", "X3"),
        ]
    );
    let known = |known| {
        core.problem_groups(
            &api::ProblemFilter::default(),
            &[api::ProblemSource::All],
            ProblemOrder::Entity,
            known,
        )
        .unwrap_or_else(|e| panic!("{e}"))
    };
    let before = known(None).made;
    core.set_setting(
        api::Layer::Project,
        "rendering.names",
        Some(SettingValueDto::List(vec!["prefixed".to_owned()])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(known(Some(before)).groups.is_some(), "other names");
    let names: Vec<String> = named().into_iter().map(|(_, name)| name).collect();
    assert_eq!(names, ["a:X1", "a:X2", "a:X3", "b:X1"]);
}

/// The search finds an entity by the name it shows, by its short form and by its IRI. Another name is found from then on,
/// and the lists say that they are others.
#[test]
fn problems_are_found_by_the_name_shown_and_by_the_short_name() {
    use api::{Layer, ProblemFilter};
    let f = fixture();
    fs::write(f.project.join("main.ttl"), NAMED).unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    let found = |text: &str| {
        let filter = ProblemFilter {
            text: Some(text.to_owned()),
            ..ProblemFilter::default()
        };
        let summary = summary_of(&core, &filter).unwrap_or_else(|e| panic!("{e}"));
        let mut ids = Vec::new();
        for group in summary.groups {
            let page = core
                .problem_page(&group.key, &filter, 0, 100)
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(page.stand, summary.stand);
            ids.extend(page.items.into_iter().map(|d| d.id));
        }
        (summary.stand, ids)
    };
    let (stand, by_name) = found("APPLE");
    assert!(!by_name.is_empty());
    for text in ["a:X2", "http://e/a#X2"] {
        assert_eq!(found(text).1, by_name, "{text}");
    }
    core.set_setting(
        Layer::Project,
        "rendering.names",
        Some(SettingValueDto::List(vec!["prefixed".to_owned()])),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (other, none) = found("apple");
    assert_eq!(none, Vec::<String>::new());
    assert_ne!(other, stand);
    assert_eq!(found("a:x2").1, by_name);
    // The groups are of the same lists.
    let filter = ProblemFilter {
        text: Some("a:x2".to_owned()),
        ..ProblemFilter::default()
    };
    for source in [
        api::ProblemSource::All,
        api::ProblemSource::Ids {
            ids: by_name.clone(),
        },
    ] {
        let groups = core
            .problem_groups(&filter, &[source], api::ProblemOrder::Given, None)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(groups.stand, found("a:x2").0);
        assert_eq!(groups.groups.unwrap_or_default()[0].ids, by_name);
    }
}

#[test]
fn problems_without_an_entity_come_last() {
    use api::{ListedGroupKey, ProblemOrder};
    let f = fixture();
    let (core, _) = open(&f.project);
    let groups = problem_groups(&core, &[api::ProblemSource::All], ProblemOrder::Entity);
    let last = groups.last().unwrap_or_else(|| panic!("no groups"));
    assert_eq!(last.key, ListedGroupKey::Entity { iri: None });
    assert_eq!(last.entity, None);
    let others = &groups[..groups.len() - 1];
    assert!(!others.is_empty());
    assert!(
        others
            .iter()
            .all(|g| matches!(g.key, ListedGroupKey::Entity { iri: Some(_) }) && g.entity.is_some())
    );
}

#[test]
fn pages_of_one_stand_of_the_problems_agree_while_the_texts_are_mapped() {
    use api::{ProblemFilter, ProblemGroupKey};
    let f = fixture();
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let hold = core.hold_source_mapping();
    core.open_project(
        &f.project,
        &OpenOptions {
            offline: true,
            cache: Some(f.project.with_file_name("cache")),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{}: {e}", f.project));
    // The whole check, with the texts not yet mapped; then the texts come, which is a new revision.
    let summary = summary_of(&core, &ProblemFilter::default()).unwrap_or_else(|e| panic!("{e}"));
    let key: ProblemGroupKey = summary
        .groups
        .iter()
        .max_by_key(|g| g.counts.weak_warning + g.counts.warning + g.counts.error)
        .map(|g| g.key.clone())
        .unwrap_or_else(|| panic!("a group"));
    drop(hold);
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    let page = || {
        core.problem_page(&key, &ProblemFilter::default(), 0, 1000)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let first = page();
    let deadline = Instant::now() + GUARD;
    let last = loop {
        let now = page();
        if now.items != first.items || Instant::now() > deadline {
            break now;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_ne!(
        first.items, last.items,
        "the places in the texts reorder the problems"
    );
    // Pages that came from two stands of the problems say so, so that a client does not join them.
    assert!(
        last.items == first.items || (last.revision, last.stand) != (first.revision, first.stand),
        "two orders under one stand: {:?} and {:?}",
        first.items.iter().map(|d| &d.id).collect::<Vec<_>>(),
        last.items.iter().map(|d| &d.id).collect::<Vec<_>>()
    );
}

#[test]
fn problem_filter_by_severity() {
    use api::{ProblemFilter, ProblemGroupKey};
    let f = fixture();
    let (core, _) = open(&f.project);
    let filter = ProblemFilter {
        severities: vec![Severity::Warning],
        ..ProblemFilter::default()
    };
    let summary = summary_of(&core, &filter).unwrap_or_else(|e| panic!("{e}"));
    assert!(!summary.groups.is_empty());
    for group in &summary.groups {
        assert_eq!(
            group.counts.error + group.counts.weak_warning + group.counts.info,
            0
        );
        let page = core
            .problem_page(&group.key, &filter, 0, 1000)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(page.total, group.counts.warning);
        assert!(page.items.iter().all(|d| d.severity == Severity::Warning));
    }
    let none = ProblemFilter {
        severities: vec![Severity::Error],
        ..ProblemFilter::default()
    };
    let key = ProblemGroupKey::Project;
    assert_eq!(
        core.problem_page(&key, &none, 0, 10)
            .unwrap_or_else(|e| panic!("{e}"))
            .total,
        0
    );
}

#[test]
fn problem_search_finds_message_rule_and_place() {
    use api::ProblemFilter;
    let f = fixture();
    let (core, _) = open(&f.project);
    let all = summary_of(&core, &ProblemFilter::default()).unwrap_or_else(|e| panic!("{e}"));
    let count = |s: &api::ProblemSummary| -> usize {
        s.groups
            .iter()
            .map(|g| g.counts.error + g.counts.warning + g.counts.weak_warning + g.counts.info)
            .sum()
    };
    let total = count(&all);
    // A rule id, in another case: only its problems, counted and paged alike.
    let some = check(&core)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("a problem"));
    let filter = ProblemFilter {
        text: Some(format!("  {}  ", some.rule.to_uppercase())),
        ..ProblemFilter::default()
    };
    let found = summary_of(&core, &filter).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        count(&found) >= 1 && count(&found) <= total,
        "{} of {total}",
        count(&found)
    );
    for group in &found.groups {
        let page = core
            .problem_page(&group.key, &filter, 0, 1000)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            page.total,
            group.counts.error
                + group.counts.warning
                + group.counts.weak_warning
                + group.counts.info
        );
        assert!(page.items.iter().all(|d| {
            d.rule == some.rule || d.message.english().to_lowercase().contains(some.rule)
        }));
    }
    // Nothing matches: no groups; blank text: everything.
    let nothing = ProblemFilter {
        text: Some("no problem says this".to_owned()),
        ..ProblemFilter::default()
    };
    assert!(
        summary_of(&core, &nothing)
            .unwrap_or_else(|e| panic!("{e}"))
            .groups
            .is_empty()
    );
    let blank = ProblemFilter {
        text: Some("   ".to_owned()),
        ..ProblemFilter::default()
    };
    assert_eq!(
        count(&summary_of(&core, &blank).unwrap_or_else(|e| panic!("{e}"))),
        total
    );
}

/// The search looks in the words the window shows: the same problem is found by its German words in a German window
/// and by its English ones in an English one, and not the other way round.
#[test]
fn the_search_looks_in_the_words_of_the_language_shown() {
    let f = fixture();
    let (core, _) = open(&f.project);
    wait_positioned(&core);
    let found = |text: &str, language| {
        let filter = api::ProblemFilter {
            text: Some(text.to_owned()),
            language,
            ..api::ProblemFilter::default()
        };
        !summary_of(&core, &filter)
            .unwrap_or_else(|e| panic!("{e}"))
            .groups
            .is_empty()
    };
    let (english, german) = ("is never used", "wird nie verwendet");
    assert!(found(english, api::Language::English) && !found(english, api::Language::German));
    assert!(found(german, api::Language::German) && !found(german, api::Language::English));
}

/// Two windows of the same project, one in English and one in German: the same problems with the same fixes in the same
/// order, told by the same messages, while the words differ.
#[test]
fn problem_ids_do_not_depend_on_the_language() {
    let f = fixture();
    let listed = |choice: &str, language| {
        let user = f.project.with_file_name("user.toml");
        fs::write(&user, format!("[appearance]\nlanguage = \"{choice}\"\n")).expect("settings");
        let core = Core::with(api::CoreOptions {
            user_settings: api::UserSettings::at(user),
            ..api::CoreOptions::default()
        })
        .unwrap_or_else(|e| panic!("core: {e}"));
        let options = OpenOptions {
            offline: true,
            cache: Some(f.project.with_file_name("cache")),
            ..OpenOptions::default()
        };
        core.open_project(&f.project, &options)
            .unwrap_or_else(|e| panic!("open: {e}"));
        wait_positioned(&core);
        let found = check(&core);
        let words: Vec<String> = found
            .iter()
            .flat_map(|d| std::iter::once(&d.message).chain(d.fixes.iter().map(|fix| &fix.title)))
            .map(|message| message.plain(language, ToString::to_string))
            .collect();
        let same: Vec<_> = found
            .into_iter()
            .map(|d| {
                let titles: Vec<api::Message> = d.fixes.into_iter().map(|fix| fix.title).collect();
                // An axiom gets its number anew each time a project opens, and the id has it.
                let id = d.locations[0].axiom.is_none().then_some(d.id);
                (id, d.message.id, titles)
            })
            .collect();
        (same, words)
    };
    let (english, english_words) = listed("en", api::Language::English);
    let (german, german_words) = listed("de", api::Language::German);
    assert!(english.iter().any(|(id, ..)| id.is_some()));
    assert_eq!(english, german);
    for (a, b) in english_words.iter().zip(&german_words) {
        assert_ne!(a, b, "the same words in both languages");
    }
}

fn utf16_slice(text: &str, from: usize, to: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&units[from..to])
}

#[test]
fn source_decorations_carry_problem_marks_in_utf16() {
    let f = fixture();
    let text = format!("# Straße über Ärger 😀\n{ONTOLOGY}");
    fs::write(f.project.join("main.ttl"), &text).expect("write");
    let (core, _) = open(&f.project);
    wait_positioned(&core);
    let doc = doc_of(&core);
    let decorations = core
        .source_decorations(doc, 0, 100_000)
        .unwrap_or_else(|e| panic!("{e}"));
    let unused = find(&core, rules::PREFIX_UNUSED).unwrap_or_else(|| panic!("unused"));
    let mark = decorations
        .problems
        .iter()
        .find(|m| m.ids.contains(&unused.id))
        .unwrap_or_else(|| panic!("{:#?}", decorations.problems));
    let name = utf16_slice(&text, mark.from, mark.to);
    assert!(name.ends_with(':'), "{name:?}");
    assert!(
        decorations
            .problems
            .iter()
            .all(|m| m.severity != Severity::Info)
    );
}

#[test]
fn source_next_problem_wraps() {
    let f = fixture();
    let (core, _) = open(&f.project);
    wait_positioned(&core);
    let doc = doc_of(&core);
    let marks = core
        .source_decorations(doc, 0, 100_000)
        .unwrap_or_else(|e| panic!("{e}"))
        .problems;
    assert!(marks.len() > 2);
    let first = core
        .source_next_problem(doc, 0, true)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(first.as_ref(), marks.first());
    let after_last = marks.last().map_or(0, |m| m.from);
    let wrapped = core
        .source_next_problem(doc, after_last, true)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(wrapped.as_ref(), marks.first());
    let back = core
        .source_next_problem(doc, marks[0].from, false)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.as_ref(), marks.last());
    let second = core
        .source_next_problem(doc, marks[0].from, true)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(second.as_ref(), marks.get(1));
}

/// The text of `core`'s only document from `place`, as its source editor holds it.
fn text_at(core: &Core, place: &api::SourcePlace) -> String {
    let api::SourcePlace::At { version, from, to } = place else {
        panic!("no place: {place:?}")
    };
    let opened = core
        .open_source(doc_of(core), "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(opened.view.version, *version);
    // The editor holds every line break as one line feed.
    let held = opened.view.text.replace("\r\n", "\n");
    utf16_slice(&held, *from, *to)
}

const REPEATED: &str = ":r :p [ rdf:type :A ] .";

#[test]
fn the_place_of_a_broken_statement_is_its_range_in_the_editor() {
    let broken = ":Broken rdf:type rdf:type rdf:type ; .";
    let text = format!(
        "# Straße 😀\n{ONTOLOGY}\n:r rdf:type owl:NamedIndividual .\n{REPEATED}\n# 😀\n{REPEATED}\n{broken}\n"
    );
    for (what, text) in [
        ("line feeds", text.clone()),
        ("both line breaks", text.replace('\n', "\r\n")),
        ("a byte order mark", format!("\u{feff}{text}")),
    ] {
        let f = fixture();
        fs::write(f.project.join("main.ttl"), &text).unwrap_or_else(|e| panic!("{e}"));
        let (core, _) = open(&f.project);
        wait_positioned(&core);
        let doc = doc_of(&core);
        let place = |id: &str, related| {
            core.source_place(doc, id, related)
                .unwrap_or_else(|e| panic!("{e}"))
        };
        let error = find(&core, rules::SYNTAX_PARSE_ERROR).unwrap_or_else(|| panic!("{what}"));
        let range = error.locations[0].range.clone().unwrap_or_default();
        let shown = text_at(&core, &place(&error.id, None));
        assert_eq!(shown, text[range], "{what}");
        assert!(!shown.is_empty() && broken.contains(&shown), "{shown:?}");

        let twice =
            find(&core, rules::SYNTAX_DUPLICATE_STATEMENT).unwrap_or_else(|| panic!("{what}"));
        let (second, first) = (place(&twice.id, None), place(&twice.id, Some(0)));
        for at in [&second, &first] {
            assert!(
                REPEATED.starts_with(text_at(&core, at).trim_end()),
                "{what}"
            );
        }
        assert_ne!(second, first, "{what}");
        assert_eq!(place(&twice.id, Some(1)), api::SourcePlace::Gone, "{what}");
    }
}

#[test]
fn a_place_that_is_gone_has_no_range() {
    let f = fixture();
    let (core, _) = open(&f.project);
    wait_positioned(&core);
    let doc = doc_of(&core);
    let place = |id: &str| {
        core.source_place(doc, id, None)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let unused = unused_prefix(&core);
    assert!(text_at(&core, &place(&unused.id)).ends_with(':'));
    assert_eq!(place("ffffffffffffffff"), api::SourcePlace::Gone);
    // Text above it: the place moves along, and is never told for a text the problems were not found in.
    let opened = core
        .open_source(doc, "main", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let taken = core
        .input_text(
            api::source::InputDto {
                editor: opened.editor,
                seq: 1,
                base: opened.view.version,
                edits: vec![api::source::TextEditDto {
                    from: 0,
                    to: 0,
                    text: "# 😀 above\n".to_owned(),
                }],
            },
            "main",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(taken.applied, "{taken:?}");
    let deadline = Instant::now() + GUARD;
    let mut moved = place(&unused.id);
    while moved == api::SourcePlace::Later && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        moved = place(&unused.id);
    }
    assert!(text_at(&core, &moved).ends_with(':'), "{moved:?}");
}

#[test]
fn source_stripe_has_at_most_400_marks() {
    let f = fixture();
    let mut text = ONTOLOGY.to_owned();
    for i in 0..450 {
        text.push_str(&format!(
            "\n:Many{i} rdf:type owl:Class ;\n    rdfs:subClassOf :Missing{i} .\n"
        ));
    }
    fs::write(f.project.join("main.ttl"), &text).expect("write");
    let (core, _) = open(&f.project);
    wait_positioned(&core);
    let doc = doc_of(&core);
    let stripe = core
        .source_problem_marks(doc)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(stripe.len() > 50 && stripe.len() <= 400, "{}", stripe.len());
    assert!(stripe.iter().all(|m| (0.0..1.0).contains(&m.at)));
    assert!(stripe.iter().all(|m| m.severity != Severity::Info));
    assert!(stripe.windows(2).all(|w| w[0].at < w[1].at));
}

fn two_unused_prefixes(f: &Fixture) {
    let text = ONTOLOGY.replace("@prefix ex:", "@prefix zzz: <http://e/zzz#> .\n@prefix ex:");
    fs::write(f.project.join("main.ttl"), text).unwrap_or_else(|e| panic!("{e}"));
}

fn unused_prefix(core: &Core) -> Diagnostic {
    find(core, rules::PREFIX_UNUSED).unwrap_or_else(|| panic!("unused prefix"))
}

fn suppressions_file(f: &Fixture) -> Utf8PathBuf {
    f.project.join(".noesis/suppressions.toml")
}

#[test]
fn suppress_here_hides_the_diagnostic_and_undo_restores_it() {
    use api::SuppressScope;
    let f = fixture();
    two_unused_prefixes(&f);
    let (core, _) = open(&f.project);
    let unused = unused_prefix(&core);
    assert!(unused.suppressible);
    core.suppress_diagnostic(&unused.id, SuppressScope::Here)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(check(&core).iter().all(|d| d.id != unused.id));
    let text = fs::read_to_string(suppressions_file(&f)).unwrap_or_default();
    assert!(
        text.contains("prefix.unused") && text.contains("main.ttl"),
        "{text}"
    );
    assert!(text.contains("at = \"prefix:"), "{text}");
    // Other unused prefixes stay.
    assert!(find(&core, rules::PREFIX_UNUSED).is_some());
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(check(&core).iter().any(|d| d.id == unused.id));
    assert!(!suppressions_file(&f).exists());
    core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(check(&core).iter().all(|d| d.id != unused.id));
}

#[test]
fn suppress_in_file() {
    use api::SuppressScope;
    let f = fixture();
    two_unused_prefixes(&f);
    let (core, _) = open(&f.project);
    assert!(
        check(&core)
            .iter()
            .filter(|d| d.rule == rules::PREFIX_UNUSED)
            .count()
            > 1
    );
    let unused = unused_prefix(&core);
    core.suppress_diagnostic(&unused.id, SuppressScope::File)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(find(&core, rules::PREFIX_UNUSED).is_none());
    let text = fs::read_to_string(suppressions_file(&f)).unwrap_or_default();
    assert!(!text.contains("at ="), "{text}");
}

#[test]
fn suppressions_survive_reopening() {
    use api::SuppressScope;
    let f = fixture();
    let (core, _) = open(&f.project);
    let undeclared =
        find(&core, rules::OWL_UNDECLARED_ENTITY).unwrap_or_else(|| panic!("undeclared"));
    core.suppress_diagnostic(&undeclared.id, SuppressScope::Here)
        .unwrap_or_else(|e| panic!("{e}"));
    drop(core);
    let (again, _) = open(&f.project);
    assert!(find(&again, rules::OWL_UNDECLARED_ENTITY).is_none());
    // A text change above the place does not move the name.
    assert!(find(&again, rules::OWL_DEPRECATED_USAGE).is_some());
}

#[test]
fn disabling_a_rule_is_undoable() {
    let f = fixture();
    two_unused_prefixes(&f);
    let (core, _) = open(&f.project);
    let shown = |core: &Core| find(core, rules::PREFIX_UNUSED).is_some();
    assert!(shown(&core));
    let applied = core
        .set_diagnostic_rule(rules::PREFIX_UNUSED, false, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(applied.effect);
    assert!(!shown(&core));
    // Already off: no second step.
    let again = core
        .set_diagnostic_rule(rules::PREFIX_UNUSED, false, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!again.effect);
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(shown(&core));
    assert!(!f.project.join(".noesis/settings.toml").exists());
    core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!shown(&core));
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    // A group the same way.
    let group = api::rule_catalog()
        .into_iter()
        .find(|group| group.rules.iter().any(|r| r.id == rules::PREFIX_UNUSED))
        .map(|group| group.id)
        .unwrap_or_else(|| panic!("the rule's group"));
    change(
        &core,
        vec![entry(GROUPS, &group, Some(SettingValueDto::Bool(false)))],
        &[],
    );
    assert!(!shown(&core));
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(shown(&core));
    core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!shown(&core));
}

#[test]
fn a_rule_enabled_with_the_severity_of_its_problem_has_its_settings_back() {
    let f = fixture();
    two_unused_prefixes(&f);
    let (core, _) = open(&f.project);
    let set = |enabled, severity| {
        core.set_diagnostic_rule(rules::PREFIX_UNUSED, enabled, severity)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    set(true, Some(Severity::Error));
    let file = f.project.join(".noesis/settings.toml");
    let read = || fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}"));
    let before = read();
    let problem = find(&core, rules::PREFIX_UNUSED).unwrap_or_else(|| panic!("no problem"));
    assert_eq!(problem.severity, Severity::Error);
    set(false, None);
    assert_ne!(read(), before);
    set(true, Some(problem.severity));
    assert_eq!(read(), before);
}

#[test]
fn suppress_here_works_with_hash_in_file_name() {
    use api::SuppressScope;
    for name in ["main#part.ttl", "a#b#c.ttl"] {
        let f = fixture();
        fs::rename(f.project.join("main.ttl"), f.project.join(name))
            .unwrap_or_else(|e| panic!("{e}"));
        let (core, _) = open(&f.project);
        let undeclared =
            find(&core, rules::OWL_UNDECLARED_ENTITY).unwrap_or_else(|| panic!("undeclared"));
        core.suppress_diagnostic(&undeclared.id, SuppressScope::Here)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            find(&core, rules::OWL_UNDECLARED_ENTITY).is_none(),
            "{name}: still shown"
        );
        drop(core);
        let (again, _) = open(&f.project);
        assert!(
            find(&again, rules::OWL_UNDECLARED_ENTITY).is_none(),
            "{name}: shown after reopening"
        );
    }
}

#[test]
fn a_suppressed_axiom_stays_suppressed_when_its_file_moves() {
    use api::SuppressScope;
    for (from, to) in [
        ("main.ttl", "sub/renamed.ttl"),
        ("a#b.ttl", "c#d#e.ttl"),
        ("a <b#.ttl", "a.ttl"),
    ] {
        // Windows allows no `<` in a name.
        if cfg!(windows) && from.contains('<') {
            continue;
        }
        let f = fixture();
        let (old, new) = (f.project.join(from), f.project.join(to));
        fs::create_dir_all(f.project.join("sub")).unwrap_or_else(|e| panic!("{e}"));
        fs::rename(f.project.join("main.ttl"), &old).unwrap_or_else(|e| panic!("{e}"));
        let (core, _) = open(&f.project);
        let shown = |core: &Core| find(core, rules::OWL_UNDECLARED_ENTITY);
        let undeclared = shown(&core).unwrap_or_else(|| panic!("undeclared"));
        core.suppress_diagnostic(&undeclared.id, SuppressScope::Here)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(shown(&core).is_none());
        let before = fs::read_to_string(suppressions_file(&f)).unwrap_or_default();
        assert!(before.contains(&format!("axiom:{from}#")), "{before}");
        let reload = |paths: [&Utf8PathBuf; 2]| {
            core.reload(&paths.map(Clone::clone), &api::ReloadOptions::default())
                .unwrap_or_else(|e| panic!("{e}"));
        };
        fs::rename(&old, &new).unwrap_or_else(|e| panic!("{e}"));
        reload([&old, &new]);
        assert!(shown(&core).is_none(), "{from} to {to}: shown again");
        let after = fs::read_to_string(suppressions_file(&f)).unwrap_or_default();
        assert_eq!(after, before.replace(from, to));
        // Taken back, the entry names the old place again, and counts once the file is back there.
        let token = core.followed().and_then(|followed| followed.token);
        core.undo_followed(token.unwrap_or_else(|| panic!("a token")))
            .unwrap_or_else(|e| panic!("{e}"));
        let undone = fs::read_to_string(suppressions_file(&f)).unwrap_or_default();
        assert_eq!(undone, before);
        assert!(shown(&core).is_some());
        fs::rename(&new, &old).unwrap_or_else(|e| panic!("{e}"));
        reload([&new, &old]);
        assert!(shown(&core).is_none());
    }
}

/// A folder renamed takes the entries of its files along, and a name that differs in case alone is another name.
#[test]
fn a_suppressed_axiom_stays_suppressed_when_its_folder_or_case_changes() {
    use api::SuppressScope;
    for (from, to, file, moved) in [
        ("sub", "other/deep", "sub/main.ttl", "other/deep/main.ttl"),
        ("sub", "Sub", "sub/main.ttl", "Sub/main.ttl"),
        (
            "sub/main.ttl",
            "sub/Main.ttl",
            "sub/main.ttl",
            "sub/Main.ttl",
        ),
    ] {
        let f = fixture();
        for folder in ["sub", "other"] {
            fs::create_dir_all(f.project.join(folder)).unwrap_or_else(|e| panic!("{e}"));
        }
        fs::rename(f.project.join("main.ttl"), f.project.join(file))
            .unwrap_or_else(|e| panic!("{e}"));
        let (core, _) = open(&f.project);
        let shown = |core: &Core| find(core, rules::OWL_UNDECLARED_ENTITY);
        let undeclared = shown(&core).unwrap_or_else(|| panic!("undeclared"));
        core.suppress_diagnostic(&undeclared.id, SuppressScope::Here)
            .unwrap_or_else(|e| panic!("{e}"));
        let before = fs::read_to_string(suppressions_file(&f)).unwrap_or_default();
        assert!(before.contains(&format!("axiom:{file}#")), "{before}");
        let (old, new) = (f.project.join(from), f.project.join(to));
        fs::rename(&old, &new).unwrap_or_else(|e| panic!("{e}"));
        core.reload(&[old, new], &api::ReloadOptions::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let after = fs::read_to_string(suppressions_file(&f)).unwrap_or_default();
        assert_eq!(after, before.replace(file, moved), "{from} to {to}");
        assert!(shown(&core).is_none(), "{from} to {to}: shown again");
        assert_eq!(suppressed(&core)[0].stale, None, "{from} to {to}");
    }
}

#[test]
fn the_file_of_a_suppressed_axiom_is_the_one_its_entry_names() {
    use api::SuppressScope;
    let f = fixture();
    let (core, _) = open(&f.project);
    let undeclared =
        find(&core, rules::OWL_UNDECLARED_ENTITY).unwrap_or_else(|| panic!("undeclared"));
    core.suppress_diagnostic(&undeclared.id, SuppressScope::Here)
        .unwrap_or_else(|e| panic!("{e}"));
    drop(core);
    // An entry whose file was moved while its place still says the old one.
    let text = fs::read_to_string(suppressions_file(&f)).unwrap_or_default();
    let stale = text.replace("axiom:main.ttl#", "axiom:old#place.ttl#");
    assert_ne!(stale, text);
    fs::write(suppressions_file(&f), stale).unwrap_or_else(|e| panic!("{e}"));
    let (again, _) = open(&f.project);
    assert!(find(&again, rules::OWL_UNDECLARED_ENTITY).is_none());
}

const RULES: &str = "diagnostics.rules";
const GROUPS: &str = "diagnostics.groups";

/// A change of the entry `name` of the project's table `key`.
fn entry(key: &str, name: &str, value: Option<SettingValueDto>) -> SettingChangeDto {
    SettingChangeDto {
        layer: SettingLayer::Project,
        key: key.to_owned(),
        entry: Some(name.to_owned()),
        value,
    }
}

fn severity(name: &str) -> Option<SettingValueDto> {
    Some(SettingValueDto::Text(name.to_owned()))
}

/// Makes `changes` and lifts `unsuppress` in the settings of the open project.
fn change(
    core: &Core,
    changes: Vec<SettingChangeDto>,
    unsuppress: &[api::SuppressionDto],
) -> api::dto::AppliedDto {
    let project = core.settings_state().project.unwrap_or_default();
    core.change_settings(Some(Utf8Path::new(&project)), changes, unsuppress)
        .unwrap_or_else(|e| panic!("{e}"))
}

fn suppressed(core: &Core) -> Vec<api::SuppressionDto> {
    core.suppressions().unwrap_or_else(|e| panic!("{e}"))
}

fn label(applied: &api::dto::AppliedDto) -> Option<&str> {
    applied.label.as_ref().map(|label| label.id.as_ref())
}

#[test]
fn an_unsuppressed_problem_shows_again() {
    use api::SuppressScope;
    let f = fixture();
    let (core, _) = open(&f.project);
    let unused = unused_prefix(&core);
    core.suppress_diagnostic(&unused.id, SuppressScope::Here)
        .unwrap_or_else(|e| panic!("{e}"));
    let listed = suppressed(&core);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].rule, rules::PREFIX_UNUSED);
    assert_eq!(listed[0].file, "main.ttl");
    let applied = change(&core, Vec::new(), &listed);
    assert_eq!(label(&applied), Some("undo-unsuppress"));
    assert!(check(&core).iter().any(|d| d.id == unused.id));
    assert!(suppressed(&core).is_empty());
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(suppressed(&core), listed);
    assert!(check(&core).iter().all(|d| d.id != unused.id));
}

#[test]
fn a_suppression_already_gone_is_no_error() {
    use api::SuppressScope;
    let f = fixture();
    let (core, _) = open(&f.project);
    let unused = unused_prefix(&core);
    core.suppress_diagnostic(&unused.id, SuppressScope::Here)
        .unwrap_or_else(|e| panic!("{e}"));
    let listed = suppressed(&core);
    fs::write(suppressions_file(&f), "version = 1\n").unwrap_or_else(|e| panic!("{e}"));
    assert!(!change(&core, Vec::new(), &listed).effect);
    // What is changed with it still is.
    let off = Some(SettingValueDto::Bool(false));
    let applied = change(
        &core,
        vec![entry(RULES, rules::PREFIX_UNUSED, off)],
        &listed,
    );
    assert!(applied.effect);
    assert!(find(&core, rules::PREFIX_UNUSED).is_none());
}

#[test]
fn rules_groups_and_suppressions_change_in_one_undo_step() {
    use api::SuppressScope;
    let f = fixture();
    let settings = f.project.join(".noesis/settings.toml");
    let local = f.project.join(".noesis/settings.local.toml");
    fs::create_dir_all(f.project.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        &settings,
        "version = 1\r\n[diagnostics.rules] # ours\r\n# 🦉\r\n\"no.such-rule\" = false\r\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        &local,
        "[diagnostics.rules]\n\"import.unused\" = \"Error\"\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    let unused = unused_prefix(&core);
    core.suppress_diagnostic(&unused.id, SuppressScope::Here)
        .unwrap_or_else(|e| panic!("{e}"));
    let files = [settings.clone(), local, suppressions_file(&f)];
    let read = || files.each_ref().map(|file| fs::read(file).ok());
    let steps = || core.undo_state().unwrap_or_else(|e| panic!("{e}")).undo_len;
    let (before, count) = (read(), steps());
    let reset = SettingChangeDto {
        layer: SettingLayer::ProjectLocal,
        ..entry(RULES, "import.unused", None)
    };
    let applied = change(
        &core,
        vec![
            entry(RULES, rules::LITERAL_NO_LANGUAGE, severity("Error")),
            entry(GROUPS, "modeling", Some(SettingValueDto::Bool(false))),
            reset,
        ],
        &suppressed(&core),
    );
    assert_eq!(label(&applied), Some("undo-change-settings"));
    assert_eq!(steps(), count + 1);
    let after = read();
    assert!(
        before
            .iter()
            .zip(&after)
            .all(|(before, after)| before != after)
    );
    let text = fs::read_to_string(&settings).unwrap_or_default();
    assert!(
        text.contains("[diagnostics.rules] # ours\r\n# 🦉\r\n\"no.such-rule\" = false\r\n"),
        "{text}"
    );
    assert_eq!(
        find(&core, rules::LITERAL_NO_LANGUAGE).map(|d| d.severity),
        Some(Severity::Error)
    );
    assert!(find(&core, rules::PREFIX_UNUSED).is_some());
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(read(), before);
    assert!(find(&core, rules::PREFIX_UNUSED).is_none());
    core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(read(), after);
}

#[test]
fn a_broken_suppressions_file_leaves_the_settings_alone() {
    use api::SuppressScope;
    let f = fixture();
    let (core, _) = open(&f.project);
    let unused = unused_prefix(&core);
    core.suppress_diagnostic(&unused.id, SuppressScope::Here)
        .unwrap_or_else(|e| panic!("{e}"));
    let listed = suppressed(&core);
    let off = || {
        let off = Some(SettingValueDto::Bool(false));
        vec![entry(RULES, rules::PREFIX_UNUSED, off)]
    };
    for broken in ["[[suppress\n", "version = 99\n"] {
        fs::write(suppressions_file(&f), broken).unwrap_or_else(|e| panic!("{e}"));
        let refused = core.change_settings(Some(&f.project), off(), &listed);
        assert!(refused.is_err(), "{broken}: {refused:?}");
        assert!(!f.project.join(".noesis/settings.toml").exists());
        let left = fs::read_to_string(suppressions_file(&f)).unwrap_or_default();
        assert_eq!(left, broken);
    }
    // Without that file to change, the rule does.
    assert!(change(&core, off(), &[]).effect);
}

/// A core over `project` whose user has the settings `user`.
fn open_as(project: &Utf8Path, user: &api::UserSettings) -> (Core, Receiver<Event>) {
    let core = Core::with(api::CoreOptions {
        user_settings: user.clone(),
        ..api::CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("core: {e}"));
    let events = core.subscribe();
    let options = OpenOptions {
        offline: true,
        cache: Some(project.with_file_name("cache")),
        ..OpenOptions::default()
    };
    core.open_project(project, &options)
        .unwrap_or_else(|e| panic!("{project}: {e}"));
    (core, events)
}

/// The settings of a user who turned a rule and a group off, beside the project of `f`, and their file.
fn picky_user(f: &Fixture) -> (api::UserSettings, Utf8PathBuf) {
    let file = f.project.with_file_name("user.toml");
    let text = "version = 1\n[diagnostics.rules]\n\"prefix.unused\" = false\n\"import.unused\" = \"Error\"\n[diagnostics.groups]\nmodeling = false\n";
    fs::write(&file, text).unwrap_or_else(|e| panic!("{e}"));
    (api::UserSettings::at(file.clone()), file)
}

fn of_the_user(change: SettingChangeDto) -> SettingChangeDto {
    SettingChangeDto {
        layer: SettingLayer::User,
        ..change
    }
}

fn modeling(core: &Core) -> bool {
    check(core).iter().any(|d| d.rule.starts_with("modeling."))
}

#[test]
fn the_default_severity_removes_the_entry() {
    let f = fixture();
    let (user, file) = picky_user(&f);
    let (core, _) = open_as(&f.project, &user);
    let on = || Some(SettingValueDto::Bool(true));
    let applied = change(
        &core,
        vec![
            of_the_user(entry(
                RULES,
                "import.unused",
                severity(default("import.unused")),
            )),
            of_the_user(entry(RULES, "prefix.unused", on())),
            of_the_user(entry(GROUPS, "modeling", on())),
        ],
        &[],
    );
    // The user's file has no undo.
    assert!(!applied.effect);
    assert_eq!(
        fs::read_to_string(&file).unwrap_or_default(),
        "version = 1\n"
    );
    assert!(find(&core, rules::PREFIX_UNUSED).is_some() && modeling(&core));
    assert!(!f.project.join(".noesis").exists());
}

#[test]
fn the_project_keeps_the_default_against_its_user() {
    let f = fixture();
    let settings = f.project.join(".noesis/settings.toml");
    let (user, _) = picky_user(&f);
    let (core, _) = open_as(&f.project, &user);
    assert!(find(&core, rules::PREFIX_UNUSED).is_none() && !modeling(&core));
    let severity_now = || find(&core, rules::PREFIX_UNUSED).map(|d| d.severity.name());
    let by_itself = Some(default("prefix.unused"));
    change(
        &core,
        vec![
            entry(RULES, "prefix.unused", severity(default("prefix.unused"))),
            entry(GROUPS, "modeling", Some(SettingValueDto::Bool(true))),
        ],
        &[],
    );
    assert_eq!(severity_now(), by_itself);
    assert!(modeling(&core));
    let text = fs::read_to_string(&settings).unwrap_or_default();
    assert!(text.contains("modeling = true"), "{text}");
    // Only without the entries the user decides again.
    let reset = [(RULES, "prefix.unused"), (GROUPS, "modeling")];
    change(
        &core,
        reset.map(|(key, name)| entry(key, name, None)).to_vec(),
        &[],
    );
    assert!(severity_now().is_none() && !modeling(&core));
    // Turned off and on again as the menu of a problem does it.
    let switch = |on| {
        core.set_diagnostic_rule("prefix.unused", on, None)
            .unwrap_or_else(|e| panic!("{e}"));
    };
    switch(true);
    assert_eq!(severity_now(), by_itself);
    switch(false);
    assert!(severity_now().is_none());
    // Where the user says nothing of it, no entry is left.
    change(&core, vec![entry(RULES, "prefix.unused", None)], &[]);
    change(
        &core,
        vec![of_the_user(entry(RULES, "prefix.unused", None))],
        &[],
    );
    switch(false);
    switch(true);
    let text = fs::read_to_string(&settings).unwrap_or_default();
    assert!(!text.contains("prefix.unused"), "{text}");
}

#[test]
fn a_project_can_leave_out_what_its_user_says_of_rules() {
    let f = fixture();
    let (user, _) = picky_user(&f);
    let (core, _) = open_as(&f.project, &user);
    assert!(find(&core, rules::PREFIX_UNUSED).is_none());
    let use_them = |on| SettingChangeDto {
        layer: SettingLayer::Project,
        key: "diagnostics.user_rules".to_owned(),
        entry: None,
        value: Some(SettingValueDto::Bool(on)),
    };
    change(&core, vec![use_them(false)], &[]);
    assert!(find(&core, rules::PREFIX_UNUSED).is_some() && modeling(&core));
    // What the user says is still told.
    let state = core.settings_state();
    let told = state
        .options
        .iter()
        .filter(|option| [RULES, GROUPS].contains(&option.key.as_str()))
        .flat_map(|option| &option.entries)
        .filter(|entry| entry.layer == SettingLayer::User)
        .count();
    assert_eq!(told, 3);
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(find(&core, rules::PREFIX_UNUSED).is_none() && !modeling(&core));
}

/// What is wrong with rules of the user that the project leaves out is no problem of the project: its problems are the
/// same on every computer.
#[test]
fn rules_of_the_user_left_out_have_no_problems_in_the_project() {
    let f = fixture();
    let file = f.project.with_file_name("user.toml");
    fs::write(
        &file,
        "[diagnostics.rules]\n\"prefix.unused\" = \"Nope\"\n[diagnostics.groups]\nmodeling = 5\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let invalid = |core: &Core| {
        let all = check(core);
        all.iter().filter(|d| d.rule == "settings.invalid").count()
    };
    let (core, _) = open_as(&f.project, &api::UserSettings::at(file));
    assert_eq!(invalid(&core), 2);
    let leave_out = SettingChangeDto {
        layer: SettingLayer::Project,
        key: "diagnostics.user_rules".to_owned(),
        entry: None,
        value: Some(SettingValueDto::Bool(false)),
    };
    change(&core, vec![leave_out], &[]);
    assert_eq!(invalid(&core), 0);
}

/// The settings of this computer count over those of the project: a change there would seem to work and do nothing.
#[test]
fn a_rule_set_on_this_computer_is_not_switched_in_the_project() {
    let f = fixture();
    let local = f.project.join(".noesis/settings.local.toml");
    fs::create_dir_all(f.project.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        &local,
        "[diagnostics.rules]\n\"prefix.unused\" = \"Error\"\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    let refused = core
        .set_diagnostic_rule("prefix.unused", false, None)
        .err()
        .map(|err| err.message().id.to_string());
    assert_eq!(refused.as_deref(), Some("error-rule-set-here"));
    assert!(!f.project.join(".noesis/settings.toml").exists());
    core.set_diagnostic_rule("import.unused", false, None)
        .unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_rule_of_the_user_counts_in_every_open_project_at_once() {
    let (one, two) = (fixture(), fixture());
    let user = api::UserSettings::at(one.project.with_file_name("user.toml"));
    let (first, _) = open_as(&one.project, &user);
    let (second, events) = open_as(&two.project, &user);
    for core in [&first, &second] {
        assert!(find(core, rules::PREFIX_UNUSED).is_some());
    }
    while events.try_recv().is_ok() {}
    let off = Some(SettingValueDto::Bool(false));
    change(
        &first,
        vec![of_the_user(entry(RULES, "prefix.unused", off))],
        &[],
    );
    let deadline = Instant::now() + GUARD;
    let mut told = false;
    while !told && Instant::now() < deadline {
        told = matches!(
            events.recv_timeout(Duration::from_millis(50)),
            Ok(Event::DiagnosticsChanged(changed)) if changed.all
        );
    }
    assert!(told, "the other window was not told");
    for core in [&first, &second] {
        assert!(find(core, rules::PREFIX_UNUSED).is_none());
    }
}

/// The severity `rule` has by itself.
fn default(rule: &str) -> &'static str {
    analysis::rule_info(rule).map_or("", |rule| rule.severity.name())
}

#[test]
fn a_local_value_is_listed_and_can_be_reset() {
    let f = fixture();
    let local = f.project.join(".noesis/settings.local.toml");
    fs::create_dir_all(f.project.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        &local,
        "version = 1\n[diagnostics.rules]\n\"prefix.unused\" = false\n\"no.such\" = \"Info\"\n\"import.unused\" = \"Nope\"\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        f.project.join(".noesis/settings.toml"),
        "[diagnostics.rules]\n\"prefix.unused\" = \"Error\"\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    let state = || {
        let state = core.settings_state();
        let found = state.options.into_iter().find(|option| option.key == RULES);
        found.unwrap_or_else(|| panic!("the rules"))
    };
    let listed = |layer: SettingLayer, name: &str, value| api::SettingEntryDto {
        layer,
        name: name.to_owned(),
        value,
        outside: false,
    };
    let text = |text: &str| SettingValueDto::Text(text.to_owned());
    let (project, here) = (SettingLayer::Project, SettingLayer::ProjectLocal);
    let now = state();
    assert_eq!(
        now.entries,
        [
            listed(project, "prefix.unused", text("Error")),
            listed(here, "no.such", text("Info")),
            listed(here, "prefix.unused", SettingValueDto::Bool(false)),
        ]
    );
    let mut problems: Vec<_> = now
        .problems
        .iter()
        .map(|problem| {
            let id = problem.message.id.to_string();
            (problem.layer, problem.entry.as_deref(), id)
        })
        .collect();
    problems.sort_by_key(|(_, entry, _)| *entry);
    assert_eq!(
        problems,
        [
            (here, Some("import.unused"), "setting-entry".to_owned()),
            (here, Some("no.such"), "setting-no-rule".to_owned()),
        ]
    );
    assert!(find(&core, rules::PREFIX_UNUSED).is_none());
    // Where the project says otherwise, the default is a value to write.
    let local_entry = |name, value| SettingChangeDto {
        layer: SettingLayer::ProjectLocal,
        ..entry(RULES, name, value)
    };
    let by_itself = local_entry("prefix.unused", severity(default("prefix.unused")));
    change(&core, vec![by_itself], &[]);
    assert_eq!(
        find(&core, rules::PREFIX_UNUSED).map(|d| d.severity.name()),
        Some(default("prefix.unused"))
    );
    let all = ["prefix.unused", "no.such", "import.unused"].map(|name| local_entry(name, None));
    change(&core, all.to_vec(), &[]);
    assert_eq!(
        find(&core, rules::PREFIX_UNUSED).map(|d| d.severity),
        Some(Severity::Error)
    );
    assert_eq!(
        fs::read_to_string(&local).unwrap_or_default(),
        "version = 1\n"
    );
    let now = state();
    assert_eq!((now.entries.len(), now.problems.len()), (1, 0));
}

#[test]
fn an_entry_that_does_not_fit_is_refused() {
    let f = fixture();
    let (core, _) = open(&f.project);
    let off = || Some(SettingValueDto::Bool(false));
    let of_a_document = SettingChangeDto {
        layer: SettingLayer::Document,
        ..entry(GROUPS, "modeling", off())
    };
    for (change, why) in [
        (entry(RULES, "no.such", off()), "setting-no-rule"),
        (entry(RULES, "", off()), "setting-no-rule"),
        (
            entry(RULES, "import.unused", severity("Nope")),
            "error-setting-value",
        ),
        (entry(GROUPS, "nothing", off()), "setting-no-group"),
        (
            entry(GROUPS, "modeling", severity("Error")),
            "error-setting-value",
        ),
        (entry("write.read_back", "x", off()), "error-setting-value"),
        (of_a_document, "error-setting-layer"),
    ] {
        let refused = core.change_settings(Some(&f.project), vec![change.clone()], &[]);
        assert_eq!(
            refused.map_err(|e| e.message().id.to_string()).err(),
            Some(why.to_owned()),
            "{change:?}"
        );
    }
    assert!(!f.project.join(".noesis").exists());
}

/// Writes `entries` to the suppressions, each a rule, a file and a place in it; without one it is the whole file.
fn write_suppressions(f: &Fixture, entries: &[(&str, &str, Option<&str>)]) {
    let mut text = "version = 1\n".to_owned();
    for (rule, file, at) in entries {
        text += &format!("\n[[suppress]]\nrule = '{rule}'\nfile = '{file}'\n");
        if let Some(at) = at {
            text += &format!("at = '{at}'\n");
        }
    }
    fs::create_dir_all(f.project.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(suppressions_file(f), text).unwrap_or_else(|e| panic!("{e}"));
}

/// The place of each suppression in English, and why it is orphaned.
fn places(core: &Core) -> Vec<(String, Option<String>)> {
    suppressed(core)
        .iter()
        .map(|shown| {
            let stale = shown.stale.as_ref().map(|why| why.id.to_string());
            (shown.place.english(), stale)
        })
        .collect()
}

const PLACED: &str = "@prefix : <http://e/o#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix prov: <http://www.w3.org/ns/prov#> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n<http://e/o> a owl:Ontology ; owl:versionIRI <http://e/o/1> ; owl:imports <http://e/other> .\n:Pump a owl:Class ; rdfs:subClassOf :𝔐achine .\n";

#[test]
fn suppressions_name_their_place() {
    use api::SuppressScope;
    let f = fixture();
    fs::write(f.project.join("main.ttl"), PLACED).unwrap_or_else(|e| panic!("{e}"));
    let rule = rules::PREFIX_UNUSED;
    let in_main = |at| (rule, "main.ttl", at);
    write_suppressions(
        &f,
        &[
            None,
            Some("prefix:prov"),
            Some("prefix:"),
            Some("import:http://e/other"),
            Some("header:ontology-iri"),
            Some("header:version-iri"),
            Some("entity:http://e/o#Pump"),
            Some("document"),
            Some("later:kind"),
        ]
        .map(in_main),
    );
    let (core, _) = open(&f.project);
    let undeclared =
        find(&core, rules::OWL_UNDECLARED_ENTITY).unwrap_or_else(|| panic!("undeclared"));
    core.suppress_diagnostic(&undeclared.id, SuppressScope::Here)
        .unwrap_or_else(|e| panic!("{e}"));
    let expected = [
        "Whole file",
        "Prefix `prov`",
        "Default prefix",
        "Import <http://e/other>",
        "Ontology IRI",
        "Version IRI",
        "<http://e/o#Pump>",
        "Ontology",
        "`later:kind`",
        "<http://e/o#𝔐achine> in <http://e/o#Pump> SubClassOf <http://e/o#𝔐achine>",
    ];
    assert_eq!(
        places(&core),
        expected.map(|place| (place.to_owned(), None))
    );
}

#[test]
fn a_suppression_without_its_place_is_orphaned() {
    let f = fixture();
    let bare = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n[] a owl:Ontology .\n";
    fs::write(f.project.join("main.ttl"), bare).unwrap_or_else(|e| panic!("{e}"));
    let rule = rules::PREFIX_UNUSED;
    let axiom = format!("axiom:main.ttl#{}", "0".repeat(64));
    let about = format!("{axiom}~2 <http://e/o#x>");
    let gone = "suppression-stale-place";
    let cases = [
        ("no.such-rule", "main.ttl", None, "suppression-stale-rule"),
        (rule, "gone.ttl", None, "suppression-stale-file"),
        (rule, "gone.ttl", Some("prefix:a"), "suppression-stale-file"),
        (rule, "main.ttl", Some("prefix:prov"), gone),
        (rule, "main.ttl", Some("import:http://e/other"), gone),
        (rule, "main.ttl", Some("header:ontology-iri"), gone),
        (rule, "main.ttl", Some("header:version-iri"), gone),
        (rule, "main.ttl", Some("entity:http://e/o#Pump"), gone),
        (rule, "main.ttl", Some(axiom.as_str()), gone),
        (rule, "main.ttl", Some(about.as_str()), gone),
        (rule, "main.ttl", Some("axiom:"), gone),
    ];
    write_suppressions(&f, &cases.map(|(rule, file, at, _)| (rule, file, at)));
    let (core, _) = open(&f.project);
    let found: Vec<_> = places(&core).into_iter().map(|(_, stale)| stale).collect();
    assert_eq!(found, cases.map(|(.., why)| Some(why.to_owned())));
}

#[test]
fn a_suppression_of_a_disabled_rule_is_not_orphaned() {
    use api::SuppressScope;
    let f = fixture();
    let (core, _) = open(&f.project);
    core.suppress_diagnostic(&unused_prefix(&core).id, SuppressScope::Here)
        .unwrap_or_else(|e| panic!("{e}"));
    let off = Some(SettingValueDto::Bool(false));
    change(&core, vec![entry(RULES, rules::PREFIX_UNUSED, off)], &[]);
    assert_eq!(suppressed(&core)[0].stale, None);
}

#[test]
fn a_file_not_loaded_is_not_judged() {
    let f = fixture();
    fs::write(f.project.join("apart.ttl"), PLACED).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        f.project.join("broken.ttl"),
        "@prefix : <http://e/b#> .\n:a :b",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let rule = rules::PREFIX_UNUSED;
    let at = format!("axiom:apart.ttl#{}", "0".repeat(64));
    write_suppressions(
        &f,
        &[
            (rule, "apart.ttl", Some("prefix:nothing")),
            (rule, "apart.ttl", Some(at.as_str())),
            (rule, "broken.ttl", Some("prefix:nothing")),
            (rule, "broken.ttl", None),
        ],
    );
    fs::write(
        f.project.join(".noesis/settings.toml"),
        "[project]\nexclude = [\"apart.ttl\"]\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    let expected = [
        "Prefix `nothing`",
        "An axiom",
        "Prefix `nothing`",
        "Whole file",
    ];
    assert_eq!(
        places(&core),
        expected.map(|place| (place.to_owned(), None))
    );
}

/// The text of a locked file is mapped only when it is shown; until then nobody knows whether parts of it do not read.
#[test]
fn a_locked_file_not_mapped_yet_is_not_judged() {
    let f = fixture();
    let broken = format!("{PLACED}\n@prefix late: <http://e/late#> .\nlate:a late:b ;;; [ .\n");
    fs::write(f.project.join("locked.ttl"), broken).unwrap_or_else(|e| panic!("{e}"));
    let rule = rules::PREFIX_UNUSED;
    let at = format!("axiom:locked.ttl#{}", "0".repeat(64));
    write_suppressions(
        &f,
        &[
            (rule, "locked.ttl", Some("entity:http://e/late#a")),
            (rule, "locked.ttl", Some(at.as_str())),
        ],
    );
    fs::write(
        f.project.join(".noesis/settings.toml"),
        "[project]\nlocked = [\"locked.ttl\"]\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    let stale: Vec<_> = suppressed(&core).into_iter().map(|of| of.stale).collect();
    assert_eq!(stale, [None, None]);
}

#[test]
fn suppress_here_needs_a_key() {
    use api::SuppressScope;
    let f = fixture();
    fs::write(
        f.project.join("broken.ttl"),
        "@prefix : <http://e/b#> .\n:A a a a a ;;; .\n",
    )
    .expect("write");
    let (core, _) = open(&f.project);
    let broken = find(&core, rules::SYNTAX_PARSE_ERROR).unwrap_or_else(|| panic!("syntax error"));
    assert!(!broken.suppressible);
    assert!(
        core.suppress_diagnostic(&broken.id, SuppressScope::Here)
            .is_err()
    );
    core.suppress_diagnostic(&broken.id, SuppressScope::File)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(find(&core, rules::SYNTAX_PARSE_ERROR).is_none());
}

#[test]
fn external_change_of_suppressions_rechecks() {
    let f = fixture();
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    core.open_project(
        &f.project,
        &OpenOptions {
            offline: true,
            watch: true,
            cache: Some(f.project.with_file_name("cache")),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let events = core.subscribe();
    assert!(find(&core, rules::PREFIX_UNUSED).is_some());
    fs::create_dir_all(f.project.join(".noesis")).expect("folder");
    fs::write(
        suppressions_file(&f),
        "[[suppress]]\nrule = \"prefix.unused\"\nfile = \"main.ttl\"\n",
    )
    .expect("write");
    let deadline = Instant::now() + GUARD;
    let mut hidden = false;
    while !hidden && Instant::now() < deadline {
        // One may still tell of what came before.
        if let Ok(Event::DiagnosticsChanged(e)) = events.recv_timeout(Duration::from_millis(100)) {
            hidden = e.all && find(&core, rules::PREFIX_UNUSED).is_none();
        }
    }
    assert!(
        hidden,
        "DiagnosticsChanged with all, and the problem is hidden"
    );
}

#[test]
fn unresolved_import_anchor_is_its_row() {
    let f = fixture();
    fs::write(
        f.project.join("main.ttl"),
        ONTOLOGY.replace(
            "rdf:type owl:Ontology ;",
            "rdf:type owl:Ontology ; owl:imports <http://e/missing> ;",
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    let unresolved = find(&core, rules::IMPORT_UNRESOLVED).unwrap_or_else(|| panic!("unresolved"));
    let place = unresolved.location().unwrap_or_else(|| panic!("no place"));
    assert!(
        matches!(
            &place.anchor,
            Some(api::Anchor::Row {
                iri: None,
                literal: None,
                ..
            })
        ),
        "{place:#?}"
    );
    assert!(matches!(
        place.view,
        Some(api::view::ViewRef::Ontology { .. })
    ));
}

/// The summary once the findings are built: while they are, the core answers with what it has (`partial`).
fn summary_of(
    core: &Core,
    filter: &api::ProblemFilter,
) -> Result<api::ProblemSummary, api::ApiError> {
    let deadline = Instant::now() + GUARD;
    loop {
        let summary = core.problem_summary(filter)?;
        if !summary.partial || Instant::now() > deadline {
            return Ok(summary);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn problem_filter_by_ontology() {
    use api::view::{EntityScope, ScopeMode};
    use api::{ProblemFilter, ProblemGroupKey};
    let f = fixture();
    catalog_project(&f);
    let (core, _) = open(&f.project);
    let all = summary_of(&core, &ProblemFilter::default()).unwrap_or_else(|e| panic!("{e}"));
    let files: Vec<_> = all
        .groups
        .iter()
        .filter_map(|g| match &g.key {
            ProblemGroupKey::File { doc: Some(doc), .. } => Some(*doc),
            _ => None,
        })
        .collect();
    assert!(files.len() >= 2, "{:?}", all.groups);
    let only = ProblemFilter {
        scope: Some(EntityScope {
            mode: ScopeMode::Chosen,
            current: None,
            chosen: vec![files[0]],
        }),
        ..ProblemFilter::default()
    };
    let some = summary_of(&core, &only).unwrap_or_else(|e| panic!("{e}"));
    let kept: Vec<_> = some
        .groups
        .iter()
        .filter(|g| matches!(g.key, ProblemGroupKey::File { .. }))
        .collect();
    assert_eq!(kept.len(), 1, "{:?}", some.groups);
    // The project's own problems stay.
    assert_eq!(some.groups[0].key, ProblemGroupKey::Project);
    // A page of a group the filter leaves out is empty.
    let left_out = all
        .groups
        .iter()
        .find(|g| matches!(&g.key, ProblemGroupKey::File { doc: Some(d), .. } if *d == files[1]))
        .unwrap_or_else(|| panic!("second file"));
    let page = core
        .problem_page(&left_out.key, &only, 0, 10)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(page.total, 0);
}

/// Waits until the core has the problems whole and with their places in the texts: it answers at once with what it has
/// while the rest is built.
fn wait_positioned(core: &Core) {
    let deadline = Instant::now() + GUARD;
    while Instant::now() < deadline {
        if let Ok(summary) = core.problem_summary(&api::ProblemFilter::default())
            && !summary.partial
            && summary.positioned
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// After a change the problems come before their places in the text. Until then they keep the places known, and those
/// found in the text alone stay: the list goes from the old order to the new one, not over a third.
#[test]
fn a_moved_prefix_leaves_the_list_of_problems_in_place() {
    let f = fixture();
    let text = format!("{ONTOLOGY}\n:i a :A .\n:i a :A .\n:Lost :unknown :Missing .\n");
    fs::write(f.project.join("main.ttl"), text).unwrap_or_else(|e| panic!("{e}"));
    // Rows move only in the order of the documents.
    let file = f.project.with_file_name("user.toml");
    fs::write(&file, "[editor]\nrow_order = \"document\"\n").unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open_as(&f.project, &api::UserSettings::at(file));
    wait_positioned(&core);
    let doc = doc_of(&core);
    let list = || {
        let filter = api::ProblemFilter::default();
        let summary = core
            .problem_summary(&filter)
            .unwrap_or_else(|e| panic!("{e}"));
        let page = core
            .problem_page(&summary.groups[0].key, &filter, 0, 100)
            .unwrap_or_else(|e| panic!("{e}"));
        let rows: Vec<_> = page
            .items
            .iter()
            .map(|d| (d.rule, d.locations[0].line))
            .collect();
        (summary.positioned && !summary.partial, rows)
    };
    let (_, before) = list();
    assert!(
        before
            .iter()
            .any(|(rule, _)| *rule == rules::SYNTAX_DUPLICATE_STATEMENT),
        "{before:?}"
    );
    // Of statements that are no axiom, too.
    assert!(
        before
            .iter()
            .filter(|(rule, _)| *rule == rules::OWL_UNDECLARED_ENTITY)
            .count()
            > 1,
        "{before:?}"
    );
    let prefix = |name: &str| api::edit::TextItemDto::Prefix {
        name: name.to_owned(),
    };
    let now = revision(&core);
    let hold = tasks::pause::hold("diagnostic_index.unplaced");
    core.move_in_text(doc, &prefix("prov"), Some(&prefix("rdfs")), now)
        .unwrap_or_else(|e| panic!("{e}"));
    // Between the problems and their places.
    assert!(list().1 == before && hold.reached(GUARD));
    let (settled, rows) = list();
    assert!(!settled);
    assert_eq!(rows, before);
    hold.release();
    wait_positioned(&core);
    let (_, after) = list();
    assert_ne!(after, before);
    assert_eq!(after.len(), before.len());
}

#[test]
fn a_problem_of_the_text_suppressed_meanwhile_does_not_come_back() {
    use api::SuppressScope;
    let f = fixture();
    let text = format!("{ONTOLOGY}\n:i a :A .\n:i a :A .\n");
    fs::write(f.project.join("main.ttl"), text).unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    wait_positioned(&core);
    let duplicate =
        find(&core, rules::SYNTAX_DUPLICATE_STATEMENT).unwrap_or_else(|| panic!("duplicate"));
    let hold = tasks::pause::hold("diagnostic_index.unplaced");
    core.suppress_diagnostic(&duplicate.id, SuppressScope::File)
        .unwrap_or_else(|e| panic!("{e}"));
    let found = || {
        core.diagnostics_by_id(std::slice::from_ref(&duplicate.id))
            .unwrap_or_else(|e| panic!("{e}"))
    };
    found();
    assert!(hold.reached(GUARD));
    assert!(found().is_empty());
}

/// The ids of the problems the Problems window lists under `filter` over all its groups.
fn listed_in_project(core: &Core, filter: &api::ProblemFilter) -> Vec<String> {
    let summary = summary_of(core, filter).unwrap_or_else(|e| panic!("{e}"));
    summary
        .groups
        .iter()
        .flat_map(|g| {
            core.problem_page(&g.key, filter, 0, 10_000)
                .unwrap_or_else(|e| panic!("{e}"))
                .items
        })
        .map(|d| d.id)
        .collect()
}

#[test]
fn a_tab_group_and_the_project_groups_find_a_problem_by_the_same_search() {
    use api::view::ViewRef;
    use api::{Anchor, ProblemFilter};
    let f = fixture();
    let (core, _) = open(&f.project);
    summary_of(&core, &ProblemFilter::default()).unwrap_or_else(|e| panic!("{e}"));
    let doc = core
        .project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .documents[0]
        .id;
    let mut views = vec![ViewRef::Ontology { doc: doc.into() }];
    views.extend(["A", "B", "C", "D", "Old"].map(|name| ViewRef::Entity {
        iri: format!("http://e/o#{name}").into(),
    }));
    let mut row_iris = 0;
    for view in &views {
        let all = core
            .view_problem_group(view, &ProblemFilter::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let total =
            all.counts.error + all.counts.warning + all.counts.weak_warning + all.counts.info;
        assert_eq!(total, all.items.len(), "{view:?}");
        for d in &all.items {
            // What the search looks in: the file of each place, the IRI of a row and of the entity it is shown in.
            let mut needles: Vec<String> = Vec::new();
            for l in &d.locations {
                needles.extend(l.file.file_name().map(str::to_owned));
                if let Some(Anchor::Row { iri: Some(iri), .. }) = &l.anchor {
                    row_iris += 1;
                    needles.push(iri.to_uppercase());
                }
            }
            for needle in needles {
                let filter = ProblemFilter {
                    text: Some(needle.clone()),
                    ..ProblemFilter::default()
                };
                let tab = core
                    .view_problem_group(view, &filter)
                    .unwrap_or_else(|e| panic!("{e}"));
                assert!(
                    tab.items.iter().any(|t| t.id == d.id),
                    "{needle} in {view:?}"
                );
                assert!(
                    listed_in_project(&core, &filter).contains(&d.id),
                    "{needle} in the project"
                );
            }
        }
        // A text found nowhere: an empty group, in both.
        let nothing = ProblemFilter {
            text: Some("no problem says this".to_owned()),
            ..ProblemFilter::default()
        };
        let none = core
            .view_problem_group(view, &nothing)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(none.items.is_empty());
        assert_eq!(none.counts, api::SeverityCounts::default());
    }
    assert!(
        row_iris > 0,
        "the fixture has a problem on a row with an IRI"
    );
}

#[test]
fn a_tab_group_lists_each_counted_problem_once_under_the_severity_filter() {
    use api::ProblemFilter;
    use api::view::ViewRef;
    let f = fixture();
    let (core, _) = open(&f.project);
    summary_of(&core, &ProblemFilter::default()).unwrap_or_else(|e| panic!("{e}"));
    let view = ViewRef::Entity {
        iri: "http://e/o#C".into(),
    };
    let marks = core.view_problems(&view).unwrap_or_else(|e| panic!("{e}"));
    let all = core
        .view_problem_group(&view, &ProblemFilter::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let mut counted: Vec<&str> = Vec::new();
    for p in marks.problems.iter().filter(|p| p.counted) {
        if !counted.contains(&p.id.as_str()) {
            counted.push(&p.id);
        }
    }
    assert!(!counted.is_empty());
    assert_eq!(
        all.items.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
        counted
    );
    let warnings = ProblemFilter {
        severities: vec![Severity::Warning],
        ..ProblemFilter::default()
    };
    let only = core
        .view_problem_group(&view, &warnings)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(only.items.iter().all(|d| d.severity == Severity::Warning));
    assert_eq!(only.counts.warning, only.items.len());
}

/// The second of two equal statements is warned about, pointing back at the first; the rule can be turned off.
#[test]
fn duplicate_statement_is_warned_at_the_second_and_can_be_turned_off() {
    let f = fixture();
    let text = format!("{ONTOLOGY}\n:x :p [ rdf:type :A ] .\n\n:x :p [ rdf:type :A ] .\n");
    fs::write(f.project.join("main.ttl"), &text).unwrap_or_else(|e| panic!("{e}"));
    let line_of = |needle: &str, nth: usize| {
        text.lines()
            .enumerate()
            .filter(|(_, l)| l.contains(needle))
            .nth(nth)
            .map(|(i, _)| i + 1)
            .unwrap_or_else(|| panic!("no {needle}"))
    };
    let (first, second) = (line_of(":x :p", 0), line_of(":x :p", 1));
    let (core, _) = open(&f.project);
    let duplicate = find(&core, rules::SYNTAX_DUPLICATE_STATEMENT)
        .unwrap_or_else(|| panic!("no warning about the duplicate statement"));
    assert_eq!(duplicate.severity, Severity::Warning);
    assert_eq!(
        duplicate.message.english(),
        format!("This statement is the same as the one in line {first}")
    );
    assert_eq!(duplicate.location().and_then(|l| l.line), Some(second));
    assert_eq!(duplicate.related.first().and_then(|l| l.line), Some(first));
    let fix = duplicate
        .fixes
        .first()
        .unwrap_or_else(|| panic!("no quick fix"));
    assert_eq!(fix.title.english(), "Go to First Statement");
    match &fix.kind {
        QuickFixKind::Navigate { location } => assert_eq!(location.line, Some(first)),
        other => panic!("{other:?}"),
    }
    drop(core);

    fs::create_dir_all(f.project.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        f.project.join(".noesis/settings.toml"),
        "[diagnostics.rules]\n\"syntax.duplicate-statement\" = false\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    assert!(find(&core, rules::SYNTAX_DUPLICATE_STATEMENT).is_none());
}

fn version_after_fix(iri: &str) -> String {
    let f = fixture();
    let text = ONTOLOGY
        .replace("http://e/o/2.0.0", iri)
        .replace("owl:versionInfo \"1.0\"", "owl:versionInfo \"2.0\"");
    fs::write(f.project.join("main.ttl"), text).unwrap_or_else(|e| panic!("ontology: {e:?}"));
    let (core, _) = open(&f.project);
    let version = || {
        core.view_ontology(doc_of(&core))
            .unwrap_or_else(|e| panic!("view: {e:?}"))
            .header
            .version_iri
            .unwrap_or_else(|| panic!("missing version"))
    };
    assert_eq!(version(), iri);
    let Some(d) = find(&core, rules::META_VERSION_MISMATCH) else {
        return version();
    };
    let index = d
        .fixes
        .iter()
        .position(|fix| fix.title.english().starts_with("Set the version IRI"))
        .unwrap_or_else(|| panic!("missing IRI fix"));
    let preview = core
        .preview_quick_fix(&d.id, &d.fixes[index].key, None)
        .unwrap_or_else(|e| panic!("preview: {e:?}"));
    core.apply_quick_fix(&d.id, &d.fixes[index].key, None, &preview.key)
        .unwrap_or_else(|e| panic!("apply: {e:?}"));
    let changed = version();
    core.undo().unwrap_or_else(|e| panic!("undo: {e:?}"));
    assert_eq!(version(), iri);
    changed
}

#[test]
fn version_fix_leaves_a_numeric_host_alone() {
    let iri = "http://192.168.1.10/releases/current";
    assert_eq!(version_after_fix(iri), iri, "version fix rewrote the host");
}

#[test]
fn version_fix_replaces_only_the_path_version() {
    assert_eq!(
        version_after_fix("http://192.168.1.10/releases/v1.2"),
        "http://192.168.1.10/releases/v2.0"
    );
}

#[test]
fn removing_unused_prefixes_keeps_obo_and_urn_bindings() {
    let f = fixture();
    let text = format!(
        "@prefix go: <http://purl.obolibrary.org/obo/GO_> .\n@prefix lib: <urn:example:> .\n@prefix spare: <http://spare.example/> .\n{ONTOLOGY}\ngo:0008150 a owl:Class .\nlib:Tool a owl:Class .\n"
    );
    fs::write(f.project.join("main.ttl"), text).expect("ontology");
    let (core, _) = open(&f.project);
    let prefixes = || {
        core.view_ontology(doc_of(&core))
            .expect("view")
            .prefixes
            .into_iter()
            .map(|p| p.name)
            .collect::<std::collections::BTreeSet<_>>()
    };
    let before = prefixes();
    assert!(
        ["go", "lib", "spare", "prov"]
            .iter()
            .all(|p| before.contains(*p))
    );
    let d = unused_prefix(&core);
    let index = d
        .fixes
        .iter()
        .position(|fix| fix.title.english().starts_with("Remove All"))
        .expect("bulk fix");
    let preview = core
        .preview_quick_fix(&d.id, &d.fixes[index].key, None)
        .expect("preview");
    core.apply_quick_fix(&d.id, &d.fixes[index].key, None, &preview.key)
        .expect("apply");
    let after = prefixes();
    core.undo().expect("undo");
    assert_eq!(prefixes(), before);
    assert!(!after.contains("spare") && !after.contains("prov"));
    assert_eq!(
        (after.contains("go"), after.contains("lib")),
        (true, true),
        "bulk fix removed a used prefix"
    );
}

/// The setting reaches the check and the fix that removes all unused prefixes at once.
#[test]
fn an_allowed_empty_prefix_stays_when_all_unused_ones_go() {
    let f = fixture();
    let text = "@prefix : <http://e/unused#> .\n@prefix a: <http://e/a#> .\n@prefix b: <http://e/b#> .\n\
        @prefix owl: <http://www.w3.org/2002/07/owl#> .\n<http://e/o> a owl:Ontology .\n";
    fs::write(f.project.join("main.ttl"), text).expect("ontology");
    let (core, _) = open(&f.project);
    let unused = || {
        let found = check(&core);
        found
            .iter()
            .filter(|d| d.rule == rules::PREFIX_UNUSED)
            .count()
    };
    let allow = |on: bool| {
        let option = SettingChangeDto {
            layer: SettingLayer::Project,
            key: "diagnostics.allow_unused_empty_prefix".to_owned(),
            entry: None,
            value: Some(SettingValueDto::Bool(on)),
        };
        change(&core, vec![option], &[]);
    };
    assert_eq!(unused(), 3);
    allow(true);
    assert_eq!(unused(), 2);
    let doc = doc_of(&core);
    let d = unused_prefix(&core);
    let fix = d
        .fixes
        .iter()
        .find(|fix| fix.title.english().starts_with("Remove All"))
        .expect("bulk fix");
    let preview = core
        .preview_quick_fix(&d.id, &fix.key, None)
        .expect("preview");
    core.apply_quick_fix(&d.id, &fix.key, None, &preview.key)
        .expect("apply");
    let left: Vec<String> = core
        .view_ontology(doc)
        .expect("view")
        .prefixes
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(left, ["", "owl"]);
    allow(false);
    assert_eq!(unused(), 1);
}

fn repeated_nodes(text: &str, expected: usize) -> Diagnostic {
    let f = fixture();
    fs::write(f.project.join("main.ttl"), text).unwrap_or_else(|e| panic!("ontology: {e:?}"));
    let (core, _) = open(&f.project);
    core.wait_for_sources()
        .unwrap_or_else(|e| panic!("sources: {e:?}"));
    let snapshot = core.snapshots().latest();
    let names: std::collections::HashSet<_> = snapshot
        .documents()
        .flat_map(|doc| doc.store().iter())
        .flat_map(|(_, comp)| model::rdf::anonymous_names(comp))
        .collect();
    assert_eq!(names.len(), expected, "{names:?}");
    let d = find(&core, rules::SYNTAX_DUPLICATE_STATEMENT)
        .unwrap_or_else(|| panic!("missing duplicate"));
    assert!(d.related[0].line < d.locations[0].line);
    d
}

#[test]
fn duplicate_detail_distinguishes_fresh_blank_nodes() {
    let d = repeated_nodes(
        &format!("{ONTOLOGY}\n:i :p [ a :A ] .\n:i :p [ a :A ] .\n"),
        2,
    );
    let detail = d
        .detail
        .as_ref()
        .map(api::Message::english)
        .unwrap_or_default();
    assert!(
        !detail.contains("one anonymous individual, not two"),
        "detail merges the two anonymous individuals: {detail}"
    );
    assert!(detail.contains("fresh one in each"), "{detail}");
}

#[test]
fn repeated_blank_node_label_still_identifies_one_individual() {
    repeated_nodes(
        &format!("{ONTOLOGY}\n_:shared a :A .\n:i :p _:shared .\n:i :p _:shared .\n"),
        1,
    );
}

#[test]
fn prefix_location_skips_commented_declarations() {
    let f = fixture();
    let text = format!("# 😀 @prefix prov: <http://old.example/> .\r\n{ONTOLOGY}");
    fs::write(f.project.join("main.ttl"), &text).expect("ontology");
    let (core, _) = open(&f.project);
    let d = unused_prefix(&core);
    let range = d.locations[0].range.clone().expect("range");
    assert_eq!(&text[range.clone()], "prov:");
    assert_eq!(
        range.start,
        text.find("prov: <http://www.w3.org/ns/prov#>")
            .expect("declaration"),
        "prefix diagnostic points into the comment"
    );
}

#[test]
fn repeated_catalog_entries_on_one_line_have_distinct_ids() {
    let f = fixture();
    let entry = r#"<uri name="http://e/o" uri="main.ttl"/>"#;
    let catalog = format!(
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">{entry}{entry}{entry}</catalog>"#
    );
    fs::write(f.project.join("catalog-v001.xml"), catalog).expect("catalog");
    let (core, _) = open(&f.project);
    let repeats: Vec<_> = check(&core)
        .into_iter()
        .filter(|d| d.rule == rules::PROJECT_CATALOG_REPEATED)
        .collect();
    assert_eq!(repeats.len(), 2);
    assert_ne!(repeats[0].locations[0].range, repeats[1].locations[0].range);
    wait_positioned(&core);
    let ids = [repeats[0].id.clone(), repeats[1].id.clone()];
    let found = core.diagnostics_by_id(&ids).expect("lookup");
    assert_eq!(found.len(), 2);
    let ranges = |items: &[Diagnostic]| {
        items
            .iter()
            .map(|d| d.locations[0].range.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ranges(&found),
        ranges(&repeats),
        "repeated catalog entries share a diagnostic id: {ids:?}"
    );
    assert_ne!(
        repeats[0].id, repeats[1].id,
        "repeated catalog entries share a diagnostic id"
    );
}

#[test]
fn duplicate_rule_help_allows_distinct_blank_nodes() {
    let rule = api::rule_catalog()
        .into_iter()
        .flat_map(|group| group.rules)
        .find(|r| r.id == rules::SYNTAX_DUPLICATE_STATEMENT)
        .expect("rule");
    assert!(
        !rule
            .description
            .english()
            .contains("one anonymous individual, not two"),
        "rule help merges fresh blank nodes: {}",
        rule.description
    );
    assert!(rule.description.english().contains("fresh one in each"));
}

#[test]
fn prior_problems_are_marked_while_rebuilding() {
    let f = fixture();
    let (core, _) = open(&f.project);
    wait_positioned(&core);
    let d = unused_prefix(&core);
    let p = core
        .preview_quick_fix(&d.id, &d.fixes[0].key, None)
        .expect("preview");
    let hold = tasks::pause::hold("diagnostic_index.building");
    core.apply_quick_fix(&d.id, &d.fixes[0].key, None, &p.key)
        .expect("apply");
    let fresh = core.check().expect("check");
    assert!(fresh.diagnostics.iter().all(|item| item.id != d.id));
    let summary = core
        .problem_summary(&api::ProblemFilter::default())
        .expect("summary");
    assert!(hold.reached(GUARD));
    let old = core
        .diagnostics_by_id(std::slice::from_ref(&d.id))
        .expect("lookup");
    hold.release();
    assert!(
        old.is_empty() || summary.partial || summary.revision != fresh.revision,
        "obsolete problem reported as current: {:?}, positioned={}",
        summary.revision,
        summary.positioned
    );
}

#[test]
fn catalog_fix_removes_the_selected_repetition() {
    let f = fixture();
    let path = f.project.join("catalog-v001.xml");
    let entry = r#"<uri name="http://e/o" uri="main.ttl"/>"#;
    let catalog = format!(
        r#"<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">{entry}<!--second-->{entry}<!--third-->{entry}</catalog>"#
    );
    fs::write(&path, &catalog).expect("catalog");
    let (core, _) = open(&f.project);
    let repeats: Vec<_> = check(&core)
        .into_iter()
        .filter(|d| d.rule == rules::PROJECT_CATALOG_REPEATED)
        .collect();
    assert_eq!(repeats.len(), 2);
    let third = catalog.rfind(entry).expect("third entry");
    assert!(repeats[1].locations[0].range.as_ref().expect("range").start >= third);
    let d = &repeats[1];
    let p = core
        .preview_quick_fix(&d.id, &d.fixes[0].key, None)
        .expect("preview");
    // A line comes in above the entries after the preview: the problem keeps its id, the change is another one.
    let shifted = catalog.replacen("<catalog ", "<!-- new line -->\n<catalog ", 1);
    fs::write(&path, &shifted).expect("catalog");
    core.reload(std::slice::from_ref(&path), &api::ReloadOptions::default())
        .expect("reload");
    let moved: Vec<_> = check(&core)
        .into_iter()
        .filter(|d| d.rule == rules::PROJECT_CATALOG_REPEATED)
        .collect();
    assert_eq!(moved[1].id, d.id);
    let stale = core.apply_quick_fix(&d.id, &d.fixes[0].key, None, &p.key);
    assert!(
        matches!(stale, Err(api::ApiError::PreviewChanged)),
        "{stale:?}"
    );
    assert_eq!(fs::read_to_string(&path).expect("read"), shifted);
    let d = &moved[1];
    let p = core
        .preview_quick_fix(&d.id, &d.fixes[0].key, None)
        .expect("preview");
    core.apply_quick_fix(&d.id, &d.fixes[0].key, None, &p.key)
        .expect("apply");
    let after = fs::read_to_string(&path).expect("read");
    core.undo().expect("undo");
    assert_eq!(fs::read_to_string(&path).expect("read"), shifted);
    assert!(
        after.contains(&format!("<!--second-->{entry}"))
            && !after.contains(&format!("<!--third-->{entry}")),
        "quick fix removed another catalog entry: {after}"
    );
}

#[test]
fn unsuppress_preserves_other_rules_after_external_reordering() {
    let f = fixture();
    let path = suppressions_file(&f);
    fs::create_dir_all(f.project.join(".noesis")).expect("settings");
    let entry = |rule: &str| format!("[[suppress]]\nrule = \"{rule}\"\nfile = \"main.ttl\"\n");
    let a = entry(rules::PREFIX_UNUSED);
    let b = entry(rules::PROJECT_CATALOG_REPEATED);
    fs::write(&path, format!("{a}{b}")).expect("initial");
    let (core, _) = open(&f.project);
    let shown = core.suppressions().expect("read");
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0].rule, rules::PREFIX_UNUSED);
    fs::write(&path, format!("{b}{a}")).expect("reorder");
    change(&core, Vec::new(), &shown[..1]);
    let remaining = core.suppressions().expect("reread");
    assert!(
        remaining
            .iter()
            .any(|s| s.rule == rules::PROJECT_CATALOG_REPEATED),
        "unsuppress removed the other rule: {:?}",
        remaining.iter().map(|s| &s.rule).collect::<Vec<_>>()
    );
    assert_eq!(remaining.len(), 1);
}

#[test]
fn functional_annotation_counts_distinct_values() {
    let f = fixture();
    imported_labels(&f);
    let (core, _) = open(&f.project);
    let d = find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).expect("conflict");
    let message = d.message.english();
    assert_eq!(d.locations.len(), 3);
    assert!(
        message.contains("2 values"),
        "a value is counted once however often it is stated: {message}"
    );
}

fn imported_labels(f: &Fixture) {
    for (name, label) in [("lib", "A"), ("other", "Other")] {
        fs::write(f.project.join(format!("{name}.ttl")),format!(r#"<http://e/{name}> a <http://www.w3.org/2002/07/owl#Ontology> . <http://e/o#A> <http://www.w3.org/2000/01/rdf-schema#label> "{label}"@en ."#)).unwrap_or_else(|e| panic!("library: {e:?}"));
    }
    fs::write(
        f.project.join("main.ttl"),
        ONTOLOGY.replace(
            "rdf:type owl:Ontology ;",
            "rdf:type owl:Ontology ; owl:imports <http://e/lib>, <http://e/other> ;",
        ),
    )
    .unwrap_or_else(|e| panic!("main: {e:?}"));
}

#[test]
fn keeping_a_label_preserves_matching_imported_assertions() {
    let f = fixture();
    imported_labels(&f);
    let (core, _) = open(&f.project);
    let d = find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).expect("conflict");
    let keep = d
        .fixes
        .iter()
        .position(|fix| fix.title.english() == "Delete all English labels except “A”")
        .expect("keep A");
    let ids: Vec<_> = d
        .locations
        .iter()
        .filter(|l| l.file.file_name() != Some("other.ttl"))
        .map(|l| l.axiom.expect("label"))
        .collect();
    assert_eq!(ids.len(), 2);
    let preview = core
        .preview_quick_fix(&d.id, &d.fixes[keep].key, None)
        .expect("preview");
    core.apply_quick_fix(&d.id, &d.fixes[keep].key, None, &preview.key)
        .expect("apply");
    assert!(find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).is_none());
    let after = core.snapshots().latest();
    let remaining = ids
        .iter()
        .filter(|id| after.component(**id).is_some())
        .count();
    core.undo().expect("undo");
    assert!(find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).is_some());
    assert_eq!(
        remaining, 2,
        "keeping a value keeps every assertion of it: {:?}",
        preview.files
    );
}

/// Main.ttl with the English labels A, B and C of one class, and the conflict of its values.
fn three_labels() -> (Fixture, Core, Diagnostic) {
    let f = fixture();
    fs::write(
        f.project.join("main.ttl"),
        ONTOLOGY.replace("\"A\"@en", "\"A\"@en, \"B\"@en, \"C\"@en"),
    )
    .unwrap_or_else(|e| panic!("write: {e}"));
    let (core, _) = open(&f.project);
    let d =
        find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).unwrap_or_else(|| panic!("no conflict"));
    assert_eq!(d.locations.len(), 3);
    (f, core, d)
}

/// The fix of `d` titled `title`.
fn fix_titled<'a>(d: &'a Diagnostic, title: &str) -> &'a api::QuickFix {
    d.fixes
        .iter()
        .find(|fix| fix.title.english() == title)
        .unwrap_or_else(|| panic!("no {title}: {:?}", d.fixes))
}

/// The label axiom of `d` with the value `value`.
fn label_axiom(core: &Core, d: &Diagnostic, value: &str) -> model::AxiomId {
    let snapshot = core.snapshots().latest();
    d.locations
        .iter()
        .filter_map(|l| l.axiom)
        .find(|id| {
            snapshot.component(*id).is_some_and(|component| {
                matches!(
                    model::facts::shape(&component.component),
                    model::facts::Shape::AnnotationAssertion { value: v, .. } if v.text() == Some(value)
                )
            })
        })
        .unwrap_or_else(|| panic!("no label {value}"))
}

#[test]
fn keep_does_not_change_value_after_an_intervening_removal() {
    use api::dto::{CommandDto, TransactionDto};
    let (_f, core, d) = three_labels();
    let keep = fix_titled(&d, "Delete all English labels except “B”");
    let preview = core
        .preview_quick_fix(&d.id, &keep.key, None)
        .expect("preview");
    assert_eq!(preview.removed.len(), 2);
    let (a, b, c) = (
        label_axiom(&core, &d, "A"),
        label_axiom(&core, &d, "B"),
        label_axiom(&core, &d, "C"),
    );
    core.execute(TransactionDto {
        label: api::foreign("Remove A"),
        expected: revision(&core),
        commands: vec![CommandDto::RemoveComponent { id: a.into() }],
    })
    .expect("remove");
    let doc = d.locations[0].doc.expect("document");
    let before = core.view_source(doc).expect("source").text;
    let result = core.apply_quick_fix(&d.id, &keep.key, None, &preview.key);
    assert!(
        matches!(result, Err(api::ApiError::PreviewChanged)),
        "keep deleted the previewed value: {result:?}"
    );
    let snapshot = core.snapshots().latest();
    assert!(snapshot.component(b).is_some() && snapshot.component(c).is_some());
    // The fix offered before the change is not offered any more, not even for a preview.
    assert!(matches!(
        core.preview_quick_fix(&d.id, &keep.key, None),
        Err(api::ApiError::PreviewChanged)
    ));
    // Keep B as it is now: C goes, B stays, undo gives back the bytes.
    let now = find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).expect("remaining conflict");
    assert_eq!(now.id, d.id);
    let keep = fix_titled(&now, "Delete all English labels except “B”");
    let preview = core
        .preview_quick_fix(&now.id, &keep.key, None)
        .expect("preview");
    assert_eq!(preview.removed.len(), 1);
    core.apply_quick_fix(&now.id, &keep.key, None, &preview.key)
        .expect("apply");
    let snapshot = core.snapshots().latest();
    assert!(snapshot.component(b).is_some() && snapshot.component(c).is_none());
    core.undo().expect("undo");
    assert_eq!(core.view_source(doc).expect("source").text, before);
}

#[test]
fn a_fix_does_not_remove_a_component_that_changed_after_its_preview() {
    use api::edit::{FieldEditDto, FieldTarget, FieldValueDto};
    use api::view::ValueTypeDto;
    let (_f, core, d) = three_labels();
    let keep = fix_titled(&d, "Delete all English labels except “B”");
    let preview = core
        .preview_quick_fix(&d.id, &keep.key, None)
        .expect("preview");
    let a = label_axiom(&core, &d, "A");
    core.edit_field(FieldEditDto {
        target: FieldTarget::Row {
            id: a.into(),
            annotation: None,
            subject: None,
        },
        value: FieldValueDto::Annotation {
            property: Some("rdfs:label".to_owned()),
            // Sorted where it was.
            value: Some("AA".to_owned()),
            value_type: Some(ValueTypeDto::Language {
                tag: "en".to_owned(),
            }),
        },
        expected: revision(&core),
    })
    .expect("edit");
    let result = core.apply_quick_fix(&d.id, &keep.key, None, &preview.key);
    assert!(
        matches!(result, Err(api::ApiError::PreviewChanged)),
        "removed a label nobody was shown: {result:?}"
    );
    assert!(core.snapshots().latest().component(a).is_some());
}

#[test]
fn a_change_elsewhere_between_planning_and_the_writer_lets_the_fix_apply() {
    use api::dto::{CommandDto, TransactionDto};
    let (_f, core, d) = three_labels();
    let keep = fix_titled(&d, "Delete all English labels except “B”").clone();
    let preview = core
        .preview_quick_fix(&d.id, &keep.key, None)
        .expect("preview");
    let doc = d.locations[0].doc.expect("document");
    let hold = tasks::pause::hold("quick_fix.planned");
    let result = std::thread::scope(|scope| {
        let applying = scope.spawn(|| core.apply_quick_fix(&d.id, &keep.key, None, &preview.key));
        assert!(hold.reached(GUARD));
        core.execute(TransactionDto {
            label: api::foreign("Prefix x"),
            expected: revision(&core),
            commands: vec![CommandDto::SetPrefix {
                doc: doc.into(),
                prefix: "x".to_owned(),
                namespace: "http://example.org/x#".to_owned(),
            }],
        })
        .expect("prefix");
        hold.release();
        applying.join().expect("thread")
    });
    result.expect("apply");
    let snapshot = core.snapshots().latest();
    assert!(snapshot.component(label_axiom(&core, &d, "B")).is_some());
    assert_eq!(
        find(&core, rules::PROJECT_FUNCTIONAL_ANNOTATION).map(|d| d.id),
        None
    );
}

#[test]
fn a_fix_of_a_file_never_reaches_a_project_opened_meanwhile() {
    let (f, other) = (fixture(), fixture());
    fs::write(f.project.join("again.ttl"), ONTOLOGY).expect("write");
    let (core, _) = open(&f.project);
    let (d, fix) = check(&core)
        .into_iter()
        .find_map(|d| {
            let fix = d
                .fixes
                .iter()
                .find(|fix| fix.title.id.starts_with("fix-exclude"))?
                .clone();
            Some((d, fix))
        })
        .expect("a fix that excludes a file");
    let preview = core
        .preview_quick_fix(&d.id, &fix.key, None)
        .expect("preview");
    let hold = tasks::pause::hold("quick_fix.planned");
    let refused = std::thread::scope(|scope| {
        let applying = scope.spawn(|| core.apply_quick_fix(&d.id, &fix.key, None, &preview.key));
        assert!(hold.reached(GUARD));
        core.close_project(&api::CloseOptions {
            discard_unsaved: true,
        })
        .expect("close");
        core.open_project(&other.project, &OpenOptions::default())
            .expect("open");
        hold.release();
        applying.join().expect("thread")
    });
    assert_eq!(
        refused.map_err(|e| e.message().id.to_string()).err(),
        Some("error-other-project".to_owned())
    );
    for project in [&f.project, &other.project] {
        assert!(!project.join(".noesis/settings.toml").exists());
    }
}

#[test]
fn the_same_fixes_planned_again_have_the_same_keys() {
    let f = fixture();
    let keys = |core: &Core| {
        let mut keys: Vec<(String, String)> = check(core)
            .into_iter()
            .flat_map(|d| d.fixes.into_iter().map(move |fix| (d.id.clone(), fix.key)))
            .collect();
        keys.sort();
        keys
    };
    // Keys hold document ids, which belong to one core: a preview and its apply share it.
    let (core, _) = open(&f.project);
    let shown = keys(&core);
    assert!(shown.len() > 3, "{shown:?}");
    assert_eq!(shown, keys(&core));
}

#[test]
fn a_change_between_planning_and_the_writer_is_not_taken_as_previewed() {
    use api::dto::{CommandDto, TransactionDto};
    let (_f, core, d) = three_labels();
    let keep = fix_titled(&d, "Delete all English labels except “B”").clone();
    let preview = core
        .preview_quick_fix(&d.id, &keep.key, None)
        .expect("preview");
    let (a, b, c) = (
        label_axiom(&core, &d, "A"),
        label_axiom(&core, &d, "B"),
        label_axiom(&core, &d, "C"),
    );
    let hold = tasks::pause::hold("quick_fix.planned");
    let result = std::thread::scope(|scope| {
        let applying = scope.spawn(|| core.apply_quick_fix(&d.id, &keep.key, None, &preview.key));
        assert!(hold.reached(GUARD));
        // C goes while the fix, planned to remove A and C, is on its way to the writer.
        core.execute(TransactionDto {
            label: api::foreign("Remove C"),
            expected: revision(&core),
            commands: vec![CommandDto::RemoveComponent { id: c.into() }],
        })
        .expect("remove");
        hold.release();
        applying.join().expect("thread")
    });
    assert!(
        matches!(result, Err(api::ApiError::PreviewChanged)),
        "{result:?}"
    );
    let snapshot = core.snapshots().latest();
    assert!(snapshot.component(a).is_some() && snapshot.component(b).is_some());
}

#[test]
fn suppress_here_keeps_other_undeclared_names_in_the_same_axiom() {
    let f = fixture();
    fs::write(
        f.project.join("more.ofn"),
        "Prefix(:=<http://e/more#>)\nOntology(<http://e/more> SubClassOf(:Left :Right))",
    )
    .expect("write");
    let (core, _) = open(&f.project);
    let names = || {
        check(&core)
            .into_iter()
            .filter(|d| {
                d.rule == rules::OWL_UNDECLARED_ENTITY
                    && d.locations[0].file.file_name() == Some("more.ofn")
            })
            .collect::<Vec<_>>()
    };
    let before = names();
    assert_eq!(before.len(), 2);
    assert_ne!(before[0].id, before[1].id);
    assert!(before[0].locations[0].axiom.is_some());
    assert_eq!(before[0].locations[0].axiom, before[1].locations[0].axiom);
    core.suppress_diagnostic(&before[0].id, api::SuppressScope::Here)
        .expect("hide");
    let after = names();
    core.undo().expect("undo");
    assert_eq!(names().len(), 2);
    assert!(
        after.iter().any(|d| d.id == before[1].id),
        "suppression hid another undeclared name: {} left",
        after.len()
    );
    assert!(after.iter().all(|d| d.id != before[0].id));
}

/// An entry that names an axiom without one of its IRIs hides the rule at the whole axiom.
#[test]
fn a_suppression_of_a_whole_axiom_hides_every_name_in_it() {
    let f = fixture();
    fs::write(
        f.project.join("more.ofn"),
        "Prefix(:=<http://e/more#>)\nOntology(<http://e/more> SubClassOf(:Left :Right))",
    )
    .expect("write");
    let (core, _) = open(&f.project);
    let names = || {
        check(&core)
            .into_iter()
            .filter(|d| {
                d.rule == rules::OWL_UNDECLARED_ENTITY
                    && d.locations[0].file.file_name() == Some("more.ofn")
            })
            .collect::<Vec<_>>()
    };
    core.suppress_diagnostic(&names()[0].id, api::SuppressScope::Here)
        .expect("hide");
    let file = f.project.join(".noesis/suppressions.toml");
    let text = fs::read_to_string(&file).expect("read");
    let (start, rest) = text.split_once(" <http://e/more#").expect("the IRI");
    let (_, end) = rest.split_once('>').expect("its end");
    fs::write(&file, format!("{start}{end}")).expect("write");
    core.reload(std::slice::from_ref(&file), &api::ReloadOptions::default())
        .expect("reload");
    assert_eq!(names().len(), 0);
}

/// A conflict at the header of which the transaction sets both IRIs is at the ontology, not at one of them.
#[test]
fn a_header_conflict_of_both_iris_points_at_the_ontology() {
    use api::dto::{CommandDto, TransactionDto};
    let f = fixture();
    let (core, _) = open(&f.project);
    let doc = doc_of(&core);
    let expected = revision(&core);
    let set = |s: &str| TransactionDto {
        label: api::foreign("Header"),
        expected,
        commands: vec![
            CommandDto::SetOntologyIri {
                doc: doc.into(),
                iri: Some(format!("http://e/{s}")),
            },
            CommandDto::SetVersionIri {
                doc: doc.into(),
                iri: Some(format!("http://e/{s}/1")),
            },
        ],
    };
    core.execute(set("x")).expect("change");
    let err = core.execute(set("y")).expect_err("conflict");
    let d = &ErrorDto::from(&err).diagnostics[0];
    let file = f.project.join("main.ttl");
    assert_eq!(
        d.message.english(),
        format!(
            "“Header” was not applied: newer changes conflict with it (the header of {file} now has the ontology IRI \
             <http://e/x> and the version IRI <http://e/x/1>)"
        )
    );
    assert_eq!(
        d.message.plain(api::Language::German, |path| path
            .file_name()
            .unwrap_or_default()
            .to_owned()),
        "„Header“ wurde nicht ausgeführt: Neuere Änderungen stehen im Konflikt damit (der Kopf von main.ttl hat jetzt \
         die Ontologie-IRI <http://e/x> und die Versions-IRI <http://e/x/1>)"
    );
    assert_eq!(d.locations.len(), 1, "{:?}", d.locations);
    assert!(
        matches!(d.locations[0].anchor, Some(api::Anchor::Document { .. })),
        "{:?}",
        d.locations[0].anchor
    );
}

#[test]
fn residual_object_location_skips_a_literal_in_the_same_statement() {
    let f = fixture();
    let text =
        format!("{ONTOLOGY}\n:Lost :unknownProperty \":Missing\" ; :otherProperty :Missing .\n");
    fs::write(f.project.join("main.ttl"), &text).expect("write");
    let (core, _) = open(&f.project);
    let d = check(&core)
        .into_iter()
        .find(|d| {
            d.rule == rules::OWL_UNDECLARED_ENTITY && d.message.english().contains("#Missing")
        })
        .expect("missing");
    let range = d.locations[0].range.clone().expect("range");
    assert_eq!(
        range.start,
        text.rfind(":Missing").expect("object"),
        "residual points to the literal: {}",
        &text[range.clone()]
    );
}

#[test]
fn version_conflict_points_at_the_version_iri() {
    use api::dto::{CommandDto, TransactionDto};
    let f = fixture();
    let (core, _) = open(&f.project);
    let doc = doc_of(&core);
    let expected = revision(&core);
    let set = |s: &str| TransactionDto {
        label: api::foreign("Version"),
        expected,
        commands: vec![CommandDto::SetVersionIri {
            doc: doc.into(),
            iri: Some(format!("http://e/o/{s}")),
        }],
    };
    core.execute(set("v2")).expect("change");
    let err = core.execute(set("v3")).expect_err("conflict");
    let response = ErrorDto::from(&err);
    let d = &response.diagnostics[0];
    assert_eq!(d.rule, rules::COMMAND_CONFLICT);
    assert_eq!(d.locations[0].doc, Some(doc));
    let anchor = &d.locations[0].anchor;
    assert!(
        matches!(
            anchor,
            Some(api::Anchor::Header {
                field: api::edit::HeaderField::VersionIri,
                ..
            })
        ),
        "version conflict points at the wrong header field: {anchor:?}"
    );
}

/// A conflict names what the user wanted, what it is about and how that is now: no revision and no id of the core.
#[test]
fn a_conflict_names_the_command_its_target_and_how_it_is_now() {
    use api::dto::{CommandDto, TransactionDto};
    let f = fixture();
    let text = format!(
        "{ONTOLOGY}\n:A a owl:Class .\n:B a owl:Class .\n:C a owl:Class .\n:B rdfs:subClassOf :A .\n"
    );
    fs::write(f.project.join("main.ttl"), text).expect("write");
    let (core, _) = open(&f.project);
    let doc = doc_of(&core);
    let run = |label: &str, expected, commands| {
        core.execute(TransactionDto {
            label: api::foreign(label.to_owned()),
            expected,
            commands,
        })
    };
    let axiom = |wanted: &str| {
        let snapshot = core.snapshots().latest();
        let document = snapshot.document(doc).expect("document");
        document
            .store()
            .iter()
            .find(|(_, c)| {
                let tokens = model::tokens::component(c, document.prefixes());
                model::tokens::plain(&tokens) == wanted
            })
            .map(|(key, _)| model::AxiomId { doc, key })
            .unwrap_or_else(|| panic!("no {wanted}"))
    };
    let said = |label: &str, expected, commands| {
        let error = ErrorDto::from(&run(label, expected, commands).expect_err("conflict"));
        let message = &error.diagnostics[0].message;
        // What a window says after words of its own does not name the command again.
        assert!(
            !error.message.english().contains(label),
            "{}",
            error.message
        );
        api::Language::ALL.map(|language| {
            message.plain(language, |path| {
                path.file_name().unwrap_or_default().to_owned()
            })
        })
    };
    let prefix = |namespace: &str| CommandDto::SetPrefix {
        doc: doc.into(),
        prefix: "ex".to_owned(),
        namespace: namespace.to_owned(),
    };

    let old = revision(&core);
    run("Prefix", old, vec![prefix("http://e/one#")]).expect("prefix");
    assert_eq!(
        said("Add Prefix", old, vec![prefix("http://e/two#")]),
        [
            "“Add Prefix” was not applied: newer changes conflict with it (the prefix `ex:` in main.ttl now stands for \
             <http://e/one#>)",
            "„Add Prefix“ wurde nicht ausgeführt: Neuere Änderungen stehen im Konflikt damit (das Präfix `ex:` in \
             main.ttl steht jetzt für <http://e/one#>)",
        ]
    );
    let old = revision(&core);
    let remove = CommandDto::RemovePrefix {
        doc: doc.into(),
        prefix: "ex".to_owned(),
    };
    run("Remove", old, vec![remove]).expect("remove");
    let gone = said("Edit Prefix", old, vec![prefix("http://e/two#")]);
    assert!(
        gone[0].contains("the prefix `ex:` was removed from main.ttl"),
        "{gone:?}"
    );
    assert!(
        gone[1].contains("das Präfix `ex:` wurde aus main.ttl entfernt"),
        "{gone:?}"
    );

    // An axiom somebody else changed, then one that is gone.
    let id = axiom("B SubClassOf A");
    let old = revision(&core);
    core.edit_field(api::edit::FieldEditDto {
        target: api::edit::FieldTarget::Row {
            id: id.into(),
            annotation: None,
            subject: Some("http://e/o#B".to_owned()),
        },
        value: api::edit::FieldValueDto::Text {
            text: "C".to_owned(),
        },
        expected: old,
    })
    .expect("edit");
    let delete = || vec![CommandDto::RemoveComponent { id: id.into() }];
    let changed = said("Delete Axiom", old, delete());
    assert!(
        changed[0]
            .contains("the entry in main.ttl now reads “<http://e/o#B> SubClassOf <http://e/o#C>”"),
        "{changed:?}"
    );
    assert!(
        changed[1].contains(
            "der Eintrag in main.ttl lautet jetzt „<http://e/o#B> SubClassOf <http://e/o#C>“"
        ),
        "{changed:?}"
    );
    let old = revision(&core);
    run("Delete", old, delete()).expect("delete");
    let gone = said("Delete Axiom", old, delete());
    assert!(
        gone[0].contains("the entry was removed from main.ttl"),
        "{gone:?}"
    );
    assert!(
        gone[1].contains("der Eintrag wurde aus main.ttl entfernt"),
        "{gone:?}"
    );
}

/// So far back that nobody can tell what collides: the message names the command and where it goes.
#[test]
fn a_conflict_beyond_the_history_names_the_command_and_its_file() {
    use api::dto::{CommandDto, TransactionDto};
    let f = fixture();
    let (core, _) = open(&f.project);
    let doc = doc_of(&core);
    let prefix = |label: &str, expected, namespace: String| {
        core.execute(TransactionDto {
            label: api::foreign(label.to_owned()),
            expected,
            commands: vec![CommandDto::SetPrefix {
                doc: doc.into(),
                prefix: "far".to_owned(),
                namespace,
            }],
        })
    };
    let old = revision(&core);
    for at in 0..=commands::HISTORY {
        let now = core.snapshots().latest().revision().into();
        prefix("Prefix", now, format!("http://e/{at}#")).expect("prefix");
    }
    let refused = prefix("Add Prefix", old, "http://e/late#".to_owned()).expect_err("conflict");
    let message = &ErrorDto::from(&refused).diagnostics[0].message;
    assert_eq!(
        api::Language::ALL.map(|language| {
            message.plain(language, |path| {
                path.file_name().unwrap_or_default().to_owned()
            })
        }),
        [
            "“Add Prefix” was not applied: there are too many newer changes to rule out a conflict in main.ttl",
            "„Add Prefix“ wurde nicht ausgeführt: Es gibt zu viele neuere Änderungen, um einen Konflikt in main.ttl \
             auszuschließen",
        ]
    );
}

#[test]
fn unknown_revision_keeps_the_command_document() {
    use api::dto::{CommandDto, RevisionDto, TransactionDto};
    let f = fixture();
    fs::write(
        f.project.join("other.ttl"),
        ONTOLOGY.replace("http://e/o", "http://e/other"),
    )
    .expect("write");
    let (core, _) = open(&f.project);
    let snapshot = core.snapshots().latest();
    let selected = snapshot
        .current_ontology()
        .unwrap_or_else(|| snapshot.documents().next().expect("document").id());
    let target = snapshot
        .documents()
        .find(|d| d.id() != selected)
        .expect("other")
        .id();
    let err = core
        .execute(TransactionDto {
            label: api::foreign("Prefix"),
            expected: RevisionDto(revision(&core).0 + 100),
            commands: vec![CommandDto::SetPrefix {
                doc: target.into(),
                prefix: "new".into(),
                namespace: "http://e/new/".into(),
            }],
        })
        .expect_err("future revision");
    let response = ErrorDto::from(&err);
    let d = &response.diagnostics[0];
    assert_eq!(d.rule, rules::COMMAND_CONFLICT);
    assert_eq!(
        d.locations[0].doc,
        Some(target),
        "revision rejection points at an unrelated document: {:?}",
        d.detail
    );
}

#[test]
fn each_second_mapping_of_an_iri_is_a_problem_of_its_own() {
    let f = fixture();
    let entry = |to: &str| format!("<uri name=\"http://e/wrong\" uri=\"{to}\"/>\n");
    fs::write(
        f.project.join("catalog-v001.xml"),
        format!(
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n{}{}{}</catalog>",
            entry("main.ttl"),
            entry("other.ttl"),
            entry("other.ttl")
        ),
    )
    .expect("catalog");
    let (core, _) = open(&f.project);
    let all = check(&core);
    let found: Vec<_> = all
        .iter()
        .filter(|d| d.rule == rules::PROJECT_CATALOG_DUPLICATE)
        .collect();
    assert_eq!(found.len(), 2, "{all:#?}");
    assert_ne!(found[0].id, found[1].id);
    for problem in found {
        let fix = problem.fixes.first().expect("a fix");
        core.preview_quick_fix(&problem.id, &fix.key, None)
            .unwrap_or_else(|e| panic!("{e}"));
    }
}

/// What stands in the settings of this computer in vain can be removed there, though it cannot be set there.
#[test]
fn an_option_that_does_not_belong_in_a_file_of_the_project_can_be_removed_from_it() {
    let f = fixture();
    let (shared, local) = (
        f.project.join(".noesis/settings.toml"),
        f.project.join(".noesis/settings.local.toml"),
    );
    fs::create_dir_all(f.project.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        &local,
        "version = 1\n[project]\nname = \"P\"\nexclude = [\"b.ttl\"]\n[[language.target]]\nfile = \"a.ttl\"\nontology = \"EL\"\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    let of_local = |key: &str, value| SettingChangeDto {
        layer: SettingLayer::ProjectLocal,
        key: key.to_owned(),
        entry: None,
        value,
    };
    let set = of_local(
        "project.exclude",
        Some(SettingValueDto::List(vec!["b.ttl".to_owned()])),
    );
    let refused = core.change_settings(Some(&f.project), vec![set], &[]);
    assert!(refused.is_err(), "{refused:?}");
    let keys = ["project.name", "project.exclude", "language.target"];
    let left = || {
        let state = core.settings_state();
        let of_them = |option: &&api::SettingStateDto| keys.contains(&option.key.as_str());
        let found = state.options.iter().filter(of_them);
        found.map(|option| option.problems.len()).sum::<usize>()
    };
    assert_eq!(left(), 3);
    let removals = keys.map(|key| of_local(key, None)).to_vec();
    assert!(change(&core, removals, &[]).effect);
    assert_eq!(left(), 0);
    assert!(!shared.exists());
}

/// The targets of a file outside the project folder cannot be set, only removed, and are told apart.
#[test]
fn targets_outside_the_project_can_only_be_removed() {
    let f = fixture();
    let far = f.project.with_file_name("far.ttl").to_string();
    fs::create_dir_all(f.project.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(
        f.project.join(".noesis/settings.toml"),
        format!(
            "[[language.target]]\nfile = \"a.ttl\"\nontology = \"EL\"\n\n[[language.target]]\nfile = '{far}'\nontology = 5\n"
        ),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let (core, _) = open(&f.project);
    let entries = || {
        let state = core.settings_state();
        let found = state
            .options
            .into_iter()
            .find(|o| o.key == "language.target");
        let entries = found.map(|option| option.entries).unwrap_or_default();
        let told = entries.into_iter().map(|entry| (entry.name, entry.outside));
        told.collect::<Vec<_>>()
    };
    let key = far.replace('\\', "/");
    assert_eq!(
        entries(),
        [("a.ttl".to_owned(), false), (key.clone(), true)]
    );
    let to = SettingValueDto::Targets {
        ontology: Some(vec!["QL".to_owned()]),
        closure: None,
    };
    let set = vec![entry("language.target", &key, Some(to))];
    let refused = core.change_settings(Some(&f.project), set, &[]);
    assert!(refused.is_err(), "{refused:?}");
    change(&core, vec![entry("language.target", &key, None)], &[]);
    assert_eq!(entries(), [("a.ttl".to_owned(), false)]);
}

#[test]
fn a_problem_is_found_where_the_pages_list_it_or_with_what_hides_it() {
    use api::view::{EntityScope, ScopeMode};
    use api::{ProblemFilter, ProblemFilterPart, ProblemSpot};
    let f = fixture();
    let (core, _) = open(&f.project);
    wait_positioned(&core);
    let spot = |ids: &[String], filter: &ProblemFilter| {
        core.problem_spot(ids, filter)
            .unwrap_or_else(|e| panic!("{e}"))
            .spot
    };
    let warnings = ProblemFilter {
        severities: vec![Severity::Warning],
        ..ProblemFilter::default()
    };
    // Under every filter each problem listed is at the index its page has it.
    let mut listed = 0;
    for filter in [ProblemFilter::default(), warnings.clone()] {
        let summary = summary_of(&core, &filter).unwrap_or_else(|e| panic!("{e}"));
        for group in summary.groups {
            let page = core
                .problem_page(&group.key, &filter, 0, 1000)
                .unwrap_or_else(|e| panic!("{e}"));
            for (index, d) in page.items.iter().enumerate() {
                listed += 1;
                let expected = ProblemSpot::Listed {
                    id: d.id.clone(),
                    group: group.key.clone(),
                    index,
                };
                assert_eq!(spot(std::slice::from_ref(&d.id), &filter), expected);
            }
        }
    }
    assert!(listed > 3);

    let all = check(&core);
    let of = |severity: Severity| {
        all.iter()
            .find(|d| d.severity == severity && d.location().is_some_and(|l| l.doc.is_some()))
            .unwrap_or_else(|| panic!("no {severity:?}"))
            .id
            .clone()
    };
    let (weak, warning) = (of(Severity::WeakWarning), of(Severity::Warning));
    // The first one the filter lets through is taken, though another comes before it.
    assert!(matches!(
        spot(&[weak.clone(), warning.clone()], &warnings),
        ProblemSpot::Listed { id, .. } if id == warning
    ));
    // What hides it is told, all of it.
    let hidden = |by: Vec<ProblemFilterPart>| ProblemSpot::Hidden { by };
    assert_eq!(
        spot(std::slice::from_ref(&weak), &warnings),
        hidden(vec![ProblemFilterPart::Severities])
    );
    let nothing = ProblemFilter {
        severities: vec![Severity::Warning],
        scope: Some(EntityScope {
            mode: ScopeMode::Chosen,
            current: None,
            chosen: Vec::new(),
        }),
        text: Some("no problem says this".to_owned()),
        ..ProblemFilter::default()
    };
    assert_eq!(
        spot(&["gone".to_owned(), weak], &nothing),
        hidden(vec![
            ProblemFilterPart::Severities,
            ProblemFilterPart::Scope,
            ProblemFilterPart::Text
        ])
    );
    assert_eq!(
        spot(&["gone".to_owned()], &ProblemFilter::default()),
        ProblemSpot::Gone
    );
}
