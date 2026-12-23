//! The offered local fixes preview, apply and undo to exactly the original model.

use api::InputKind;
use api::{Core, OpenOptions, QuickFixKind};
use camino::Utf8PathBuf;

const PREFIXES: &str = "Prefix(:=<http://e/>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nPrefix(owl:=<http://www.w3.org/2002/07/owl#>)\nPrefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n";

fn model(core: &Core) -> Vec<String> {
    let snapshot = core.snapshots().latest();
    let mut all: Vec<_> = snapshot
        .documents()
        .flat_map(|doc| {
            doc.store()
                .iter()
                .map(move |(_, c)| format!("{}:{:?}", doc.path(), model::annotated_key(c)))
        })
        .collect();
    all.extend(
        snapshot
            .documents()
            .map(|doc| format!("{}:{:?}", doc.path(), doc.prefixes())),
    );
    all.sort();
    all
}

/// Per local rule a document that has its problem: the rule and the text.
const CASES: &[(&str, &str)] = &[
    (
        "prefix.from-unresolved-import",
        "Prefix(qa:=<http://e/qa#>) Ontology(<http://e/o> Import(<http://e/qa>))",
    ),
    (
        "project.duplicate-version-iri",
        "Ontology(<http://e/o> <http://e/shared/1.0>)",
    ),
    (
        "project.functional-annotation",
        "Ontology(<http://e/o> Annotation(rdfs:label \"One\"@en) Annotation(rdfs:label \"Two\"@en))",
    ),
    (
        "project.functional-annotation",
        "Ontology(<http://e/o> Declaration(Class(:A)) AnnotationAssertion(rdfs:label :A \"One\") AnnotationAssertion(rdfs:label :A \"Two\"))",
    ),
    (
        "meta.version-mismatch",
        "Ontology(<http://e/o> <http://e/o/2.0> Annotation(owl:versionInfo \"1.0\"))",
    ),
    (
        "import.unused",
        "Ontology(<http://e/o> Import(<http://lib/o>) Declaration(Class(:A)))",
    ),
    (
        "prefix.duplicate-namespace",
        "Prefix(duplicate:=<http://e/>) Ontology(<http://e/o> Declaration(Class(:A)))",
    ),
    (
        "label.missing-language",
        "Ontology(<http://e/o> Declaration(Class(:A)) AnnotationAssertion(rdfs:label :A \"A\"@en))",
    ),
    (
        "owl.deprecated-usage",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(Class(:New)) Declaration(Class(:Old)) AnnotationAssertion(owl:deprecated :Old \"true\"^^xsd:boolean) AnnotationAssertion(<http://purl.org/dc/terms/isReplacedBy> :Old :New) SubClassOf(:A :Old))",
    ),
    (
        "project.duplicate-annotation",
        "Ontology(<http://e/o> Import(<http://lib/o>) Declaration(Class(:A)) AnnotationAssertion(rdfs:comment :A \"shared\"@en))",
    ),
    (
        "project.import-cycle",
        "Ontology(<http://e/o> Import(<http://lib/o>))",
    ),
    (
        "modeling.namespace-hijacking",
        "Ontology(<http://e/o> Import(<http://lib/o>) Declaration(Class(:A)) SubClassOf(:A <http://lib/o#Defind>))",
    ),
    ("meta.no-license", "Ontology(<http://e/o>)"),
    (
        "literal.no-language",
        "Ontology(<http://e/o> Annotation(rdfs:comment \"plain\"))",
    ),
    ("prefix.unused", "Ontology(<http://e/o>)"),
    (
        "owl.undeclared-entity",
        "Ontology(<http://e/o> Declaration(Class(:A)) SubClassOf(:A :Missing))",
    ),
    (
        "owl.punning",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(NamedIndividual(:A)))",
    ),
    (
        "annotation.missing-label",
        "Ontology(<http://e/o> Declaration(Class(:A)))",
    ),
    (
        "annotation.missing-comment",
        "Ontology(<http://e/o> Declaration(Class(:A)))",
    ),
    (
        "modeling.is-relationship",
        "Ontology(<http://e/o> Declaration(ObjectProperty(:is)))",
    ),
    (
        "modeling.is-relationship",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(Class(:B)) Declaration(ObjectProperty(:is)) SubClassOf(:A ObjectSomeValuesFrom(:is :B)))",
    ),
    (
        "modeling.unconnected",
        "Ontology(<http://e/o> Declaration(Class(:A)))",
    ),
    (
        "modeling.synonym-classes",
        "Ontology(<http://e/o> Declaration(Class(:Car)) Declaration(Class(:Automobile)) EquivalentClasses(:Car :Automobile))",
    ),
    (
        "modeling.missing-domain-range",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(ObjectProperty(:p)))",
    ),
    (
        "modeling.missing-inverse",
        "Ontology(<http://e/o> Declaration(ObjectProperty(:p)))",
    ),
    (
        "modeling.multiple-domains",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(Class(:B)) Declaration(ObjectProperty(:p)) ObjectPropertyDomain(:p :A) ObjectPropertyDomain(:p :B))",
    ),
    (
        "modeling.class-cycle",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(Class(:B)) SubClassOf(:A :B) SubClassOf(:B :A))",
    ),
    (
        "modeling.recursive-definition",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(ObjectProperty(:p)) EquivalentClasses(:A ObjectSomeValuesFrom(:p :A)))",
    ),
    (
        "modeling.self-inverse",
        "Ontology(<http://e/o> Declaration(ObjectProperty(:p)) InverseObjectProperties(:p :p))",
    ),
    (
        "modeling.inverse-of-symmetric",
        "Ontology(<http://e/o> Declaration(ObjectProperty(:p)) Declaration(ObjectProperty(:q)) SymmetricObjectProperty(:p) InverseObjectProperties(:p :q))",
    ),
    (
        "modeling.wrong-symmetric",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(Class(:B)) Declaration(ObjectProperty(:p)) SymmetricObjectProperty(:p) ObjectPropertyDomain(:p :A) ObjectPropertyRange(:p :B))",
    ),
    (
        "modeling.wrong-transitive",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(Class(:B)) Declaration(ObjectProperty(:p)) TransitiveObjectProperty(:p) ObjectPropertyDomain(:p :A) ObjectPropertyRange(:p :B))",
    ),
    (
        "modeling.wrong-inverse",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(Class(:B)) Declaration(ObjectProperty(:p)) Declaration(ObjectProperty(:q)) ObjectPropertyDomain(:p :A) ObjectPropertyRange(:p :B) ObjectPropertyDomain(:q :A) ObjectPropertyRange(:q :A) InverseObjectProperties(:p :q))",
    ),
    (
        "modeling.wrong-equivalent-properties",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(Class(:B)) Declaration(ObjectProperty(:p)) Declaration(ObjectProperty(:q)) ObjectPropertyDomain(:p :A) ObjectPropertyDomain(:q :B) EquivalentObjectProperties(:p :q))",
    ),
    (
        "modeling.single-property-chain",
        "Ontology(<http://e/o> Declaration(ObjectProperty(:p)) Declaration(ObjectProperty(:q)) SubObjectPropertyOf(ObjectPropertyChain(:p) :q))",
    ),
    (
        "modeling.same-label",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(Class(:B)) AnnotationAssertion(rdfs:label :A \"same\"@en) AnnotationAssertion(rdfs:label :B \"same\"@en))",
    ),
    (
        "modeling.equivalent-classes-missing",
        "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(Class(<http://lib/A>)) AnnotationAssertion(rdfs:label :A \"same\"@en) AnnotationAssertion(rdfs:label <http://lib/A> \"same\"@en))",
    ),
    (
        "modeling.equivalent-properties-missing",
        "Ontology(<http://e/o> Declaration(ObjectProperty(:p)) Declaration(ObjectProperty(<http://lib/p>)))",
    ),
    (
        "modeling.misused-annotation",
        "Ontology(<http://e/o> Declaration(Class(:A)) AnnotationAssertion(rdfs:label :A \"A very long description\"@en) AnnotationAssertion(rdfs:comment :A \"Short\"@en))",
    ),
    ("modeling.iri-file-extension", "Ontology(<http://e/o.owl>)"),
    (
        "project.functional-annotation",
        "Ontology(<http://e/o> Declaration(Class(:A)) AnnotationAssertion(rdfs:label :A \"One\"@en) AnnotationAssertion(rdfs:label :A \"Two\"@en))",
    ),
    (
        "project.missing-ontology-iri",
        "Ontology(Declaration(Class(:A)))",
    ),
];

/// Every fix of the problem in each of `cases` applies, changes the model, and undo restores it.
fn quick_fixes_roundtrip(cases: &[(&str, &str)]) {
    for (rule, text) in cases {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e:?}"));
        // Undo of a fix that writes a file deletes it into a trash: a folder of the test, not the system's.
        let trash = tempfile::tempdir().unwrap_or_else(|e| panic!("trash: {e:?}"));
        let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|e| panic!("UTF-8: {e:?}"));
        if *rule == "modeling.single-property-chain" {
            std::fs::write(root.join("main.ttl"), "@prefix : <http://e/> . @prefix owl: <http://www.w3.org/2002/07/owl#> . <http://e/o> a owl:Ontology . :p a owl:ObjectProperty . :q a owl:ObjectProperty ; owl:propertyChainAxiom (:p) .").unwrap_or_else(|e| panic!("write: {e:?}"));
        } else {
            std::fs::write(
                root.join("main.ofn"),
                format!("{PREFIXES}Prefix(unused:=<http://unused/>)\n{text}"),
            )
            .unwrap_or_else(|e| panic!("write: {e:?}"));
        }
        if *rule == "project.duplicate-version-iri" {
            std::fs::write(
                root.join("other.ofn"),
                "Ontology(<http://e/other> <http://e/shared/1.0>)",
            )
            .unwrap_or_else(|e| panic!("other version: {e:?}"));
        }
        if text.contains("Import(<http://lib/o>)") {
            std::fs::write(root.join("lib.ofn"), format!("{PREFIXES}Ontology(<http://lib/o> Import(<http://e/o>) Declaration(Class(<http://lib/o#Defined>)) AnnotationAssertion(rdfs:comment :A \"shared\"@en))")).unwrap_or_else(|e| panic!("library: {e:?}"));
        }
        if *rule == "label.missing-language" {
            std::fs::create_dir_all(root.join(".noesis"))
                .unwrap_or_else(|e| panic!("settings: {e:?}"));
            std::fs::write(
                root.join(".noesis/settings.toml"),
                "[project]\nlanguages = [\"en\", \"de\"]\n",
            )
            .unwrap_or_else(|e| panic!("settings: {e:?}"));
        }
        let core = Core::with(api::CoreOptions {
            trash: Some(std::sync::Arc::new(api::trash::FolderTrash::new(
                Utf8PathBuf::from_path_buf(trash.path().to_owned())
                    .unwrap_or_else(|e| panic!("UTF-8: {e:?}")),
            ))),
            ..api::CoreOptions::default()
        })
        .unwrap_or_else(|e| panic!("core: {e:?}"));
        core.open_project(
            &root,
            &OpenOptions {
                offline: true,
                cache: Some(root.join("cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("open: {e:?}"));
        core.wait_for_sources()
            .unwrap_or_else(|e| panic!("sources: {e:?}"));
        let diagnostics = core.check().unwrap_or_else(|e| panic!("check: {e:?}"));
        let diagnostic = diagnostics
            .diagnostics
            .iter()
            .find(|d| d.rule == *rule)
            .unwrap_or_else(|| panic!("{rule}: {:#?}", diagnostics.diagnostics));
        if *rule == "modeling.is-relationship" && text.contains("ObjectSomeValuesFrom") {
            assert!(
                diagnostic.fixes[0]
                    .title
                    .plain(|p| p.to_string())
                    .contains("SubClassOf")
            );
        }
        let before = model(&core);
        let mut count = 0;
        for (index, fix) in diagnostic.fixes.iter().enumerate() {
            let input = match &fix.kind {
                QuickFixKind::Navigate { .. } | QuickFixKind::AcceptReadBack { .. } => continue,
                QuickFixKind::Change { .. } => None,
                QuickFixKind::Input { input, initial, .. } => {
                    Some(if *rule == "project.duplicate-version-iri" {
                        "http://e/other/2.0"
                    } else if !initial.is_empty() {
                        initial.as_str()
                    } else if *input == InputKind::Text {
                        "Useful description"
                    } else {
                        "http://e/A"
                    })
                }
            };
            let preview = core
                .preview_quick_fix(&diagnostic.id, &diagnostic.fixes[index].key, input)
                .unwrap_or_else(|e| panic!("{rule} fix {index} preview: {e}"));
            core.apply_quick_fix(
                &diagnostic.id,
                &diagnostic.fixes[index].key,
                input,
                &preview.key,
            )
            .unwrap_or_else(|e| panic!("{rule} fix {index} apply: {e}"));
            assert_ne!(model(&core), before, "{rule} fix {index} had no effect");
            core.undo()
                .unwrap_or_else(|e| panic!("{rule} fix {index} undo: {e}"));
            assert_eq!(
                model(&core),
                before,
                "{rule} fix {index} undo changed the model"
            );
            count += 1;
        }
        assert!(
            count > 0
                || (*rule == "prefix.from-unresolved-import"
                    && diagnostic
                        .fixes
                        .iter()
                        .all(|f| matches!(f.kind, QuickFixKind::Navigate { .. }))),
            "{rule}: no applicable fix"
        );
    }
}

// The cases in three tests, so the test runner spreads them over its threads.
#[test]
fn each_local_rule_has_roundtripping_quick_fixes_part_1() {
    quick_fixes_roundtrip(&CASES[..CASES.len() / 3]);
}

#[test]
fn each_local_rule_has_roundtripping_quick_fixes_part_2() {
    quick_fixes_roundtrip(&CASES[CASES.len() / 3..CASES.len() * 2 / 3]);
}

#[test]
fn each_local_rule_has_roundtripping_quick_fixes_part_3() {
    quick_fixes_roundtrip(&CASES[CASES.len() * 2 / 3..]);
}

#[test]
fn a_fix_that_asks_for_an_iri_reads_it_like_a_field() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e:?}"));
    let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|e| panic!("UTF-8: {e:?}"));
    std::fs::write(
        root.join("main.ofn"),
        format!(
            "{PREFIXES}Ontology(<http://e/o> Declaration(Class(:B)) Declaration(DataProperty(:p)))"
        ),
    )
    .unwrap_or_else(|e| panic!("write: {e:?}"));
    let core = Core::with(api::CoreOptions::default()).unwrap_or_else(|e| panic!("core: {e:?}"));
    core.open_project(
        &root,
        &OpenOptions {
            offline: true,
            cache: Some(root.join("cache")),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("open: {e:?}"));
    let before = model(&core);
    for (title, input, written) in [
        (
            "Add Range…",
            "xsd:string",
            Some("http://www.w3.org/2001/XMLSchema#string"),
        ),
        ("Add Domain…", ":B", Some("http://e/B")),
        ("Add Domain…", "<http://e/B>", Some("http://e/B")),
        ("Add Domain…", "nope:B", None),
    ] {
        let found = core.check().unwrap_or_else(|e| panic!("check: {e:?}"));
        let problem = found
            .diagnostics
            .iter()
            .find(|d| d.rule == "modeling.missing-domain-range")
            .unwrap_or_else(|| panic!("{:#?}", found.diagnostics));
        let fix = problem
            .fixes
            .iter()
            .find(|f| f.title.plain(|p| p.to_string()) == title)
            .unwrap_or_else(|| panic!("no {title}: {:?}", problem.fixes));
        let preview = core.preview_quick_fix(&problem.id, &fix.key, Some(input));
        let Some(written) = written else {
            assert!(
                matches!(preview, Err(api::ApiError::Invalid(_))),
                "{input}: {preview:?}"
            );
            assert_eq!(model(&core), before);
            continue;
        };
        let preview = preview.unwrap_or_else(|e| panic!("{input}: {e}"));
        core.apply_quick_fix(&problem.id, &fix.key, Some(input), &preview.key)
            .unwrap_or_else(|e| panic!("{input}: {e}"));
        let snapshot = core.snapshots().latest();
        assert!(
            snapshot
                .documents()
                .flat_map(|doc| doc.store().iter())
                .filter(|(_, c)| {
                    use model::{ComponentKind, Kinded};
                    matches!(
                        c.kind(),
                        ComponentKind::DataPropertyRange | ComponentKind::DataPropertyDomain
                    )
                })
                .any(|(_, c)| format!("{c:?}").contains(&format!("\"{written}\""))),
            "{input}"
        );
        core.undo().unwrap_or_else(|e| panic!("undo: {e}"));
        assert_eq!(model(&core), before);
    }
}

#[test]
fn a_fix_that_asks_for_the_ontology_iri_reads_it_like_the_header() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e:?}"));
    let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|e| panic!("UTF-8: {e:?}"));
    std::fs::write(
        root.join("main.ofn"),
        format!("{PREFIXES}Ontology(Declaration(Class(:B)))"),
    )
    .unwrap_or_else(|e| panic!("write: {e:?}"));
    let core = Core::with(api::CoreOptions::default()).unwrap_or_else(|e| panic!("core: {e:?}"));
    core.open_project(
        &root,
        &OpenOptions {
            offline: true,
            cache: Some(root.join("cache")),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("open: {e:?}"));
    let found = core.check().unwrap_or_else(|e| panic!("check: {e:?}"));
    let (problem, fix) = found
        .diagnostics
        .iter()
        .flat_map(|d| d.fixes.iter().map(move |f| (d, f)))
        .find(|(_, f)| f.title.plain(|p| p.to_string()).contains("Ontology IRI"))
        .unwrap_or_else(|| panic!("{:#?}", found.diagnostics));
    let refused = core.preview_quick_fix(&problem.id, &fix.key, Some("not an iri"));
    assert!(refused.is_err(), "{refused:?}");
    let input = Some("<http://e/named>");
    let preview = core
        .preview_quick_fix(&problem.id, &fix.key, input)
        .unwrap_or_else(|e| panic!("preview: {e}"));
    core.apply_quick_fix(&problem.id, &fix.key, input, &preview.key)
        .unwrap_or_else(|e| panic!("apply: {e}"));
    let snapshot = core.snapshots().latest();
    let iris: Vec<String> = snapshot
        .documents()
        .flat_map(|doc| doc.store().ontology_ids())
        .filter_map(|(_, id)| id.iri.as_ref().map(ToString::to_string))
        .collect();
    assert_eq!(iris, ["http://e/named"]);
}
