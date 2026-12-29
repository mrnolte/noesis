//! What the quick fixes write: the right place in an IRI, the annotations of the axioms they rewrite, the documents
//! the axioms came from, and a preview that lists every changed line.

mod common;

use api::{Core, OpenOptions};
use model::{ComponentKind, Snapshot};

const PREFIXES: &str = "Prefix(:=<http://e/>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nPrefix(owl:=<http://www.w3.org/2002/07/owl#>)\nPrefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n";

/// A core with the project of `files` (name, OFN body without prefixes) opened.
fn project(files: &[(&str, &str)]) -> (common::Folder, Core) {
    let folder = common::folder();
    for (name, body) in files {
        let text = if name.ends_with(".ofn") {
            format!("{PREFIXES}{body}")
        } else {
            (*body).to_owned()
        };
        std::fs::write(folder.path.join(name), text)
            .unwrap_or_else(|e| panic!("write {name}: {e}"));
    }
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e:?}"));
    core.open_project(
        &folder.path,
        &OpenOptions {
            offline: true,
            cache: Some(folder.path.join("cache")),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("open: {e:?}"));
    core.wait_for_sources()
        .unwrap_or_else(|e| panic!("sources: {e:?}"));
    (folder, core)
}

/// Applies the fix of the first problem of `rule` whose title contains `title`; `false` if there is none.
fn apply(core: &Core, rule: &str, title: &str) -> bool {
    let diagnostics = core.check().unwrap_or_else(|e| panic!("check: {e:?}"));
    let diagnostic = diagnostics
        .diagnostics
        .iter()
        .find(|d| d.rule == rule)
        .unwrap_or_else(|| panic!("no {rule}: {:#?}", diagnostics.diagnostics));
    let Some(index) = diagnostic
        .fixes
        .iter()
        .position(|f| f.title.english().contains(title))
    else {
        return false;
    };
    let preview = core
        .preview_quick_fix(&diagnostic.id, &diagnostic.fixes[index].key, None)
        .unwrap_or_else(|e| panic!("preview {title}: {e}"));
    core.apply_quick_fix(
        &diagnostic.id,
        &diagnostic.fixes[index].key,
        None,
        &preview.key,
    )
    .unwrap_or_else(|e| panic!("apply {title}: {e}"));
    true
}

/// The components of `kind` in the document `file`, with their annotations, as text.
fn axioms(snapshot: &Snapshot, file: &str, kind: ComponentKind) -> Vec<(String, Vec<String>)> {
    let document = snapshot
        .documents()
        .find(|d| d.path().file_name() == Some(file))
        .unwrap_or_else(|| panic!("no {file}"));
    let store = document.store();
    let mut out: Vec<(String, Vec<String>)> = store
        .by_kind(kind)
        .filter_map(|key| store.get(key))
        .map(|c| {
            (
                format!("{:?}", c.component),
                c.ann.iter().map(|a| format!("{a:?}")).collect(),
            )
        })
        .collect();
    out.sort();
    out
}

fn has_rule(core: &Core, rule: &str) -> bool {
    core.check()
        .unwrap_or_else(|e| panic!("check: {e:?}"))
        .diagnostics
        .iter()
        .any(|d| d.rule == rule)
}

#[test]
fn adding_a_license_declares_its_property() {
    let property = "Declaration(AnnotationProperty(<http://purl.org/dc/terms/license>))";
    for (imports, expected) in [("", 1), ("Import(<http://lib/o>)", 0)] {
        let (_folder, core) = project(&[
            ("main.ofn", &format!("Ontology(<http://e/o> {imports})")),
            ("lib.ofn", &format!("Ontology(<http://lib/o> {property})")),
        ]);
        let declarations = || {
            axioms(
                &core.snapshots().latest(),
                "main.ofn",
                ComponentKind::DeclareAnnotationProperty,
            )
        };
        let found = core.check().expect("check");
        let issue = found
            .diagnostics
            .iter()
            .find(|d| d.rule == "meta.no-license" && d.locations[0].file.ends_with("main.ofn"))
            .expect("missing license");
        let key = &issue.fixes[0].key;
        let input = Some("https://creativecommons.org/licenses/by/4.0/");
        let preview = core
            .preview_quick_fix(&issue.id, key, input)
            .expect("preview");
        assert_eq!(preview.added.len(), 1 + expected);
        core.apply_quick_fix(&issue.id, key, input, &preview.key)
            .expect("add license");
        assert_eq!(declarations().len(), expected);
        assert!(!has_rule(&core, "owl.undeclared-entity"));
        core.undo().expect("undo");
        assert!(declarations().is_empty());
        assert!(
            axioms(
                &core.snapshots().latest(),
                "main.ofn",
                ComponentKind::OntologyAnnotation
            )
            .is_empty()
        );
    }
}

#[test]
fn version_fix_replaces_the_detected_segment() {
    for (version_iri, info, expected) in [
        ("http://e/o/2.0", "1.0", "http://e/o/1.0"),
        ("http://e/2.0/o/2.0", "1.0", "http://e/2.0/o/1.0"),
        ("http://e/o/v2.0", "1.0", "http://e/o/v1.0"),
        ("http://e/o/v2.0", "v1.0", "http://e/o/v1.0"),
        ("http://e/2.0/o#2.0", "1.0", "http://e/2.0/o#1.0"),
        (
            "http://e/2.0/o/2.0/release",
            "1.0",
            "http://e/2.0/o/1.0/release",
        ),
    ] {
        let (_folder, core) = project(&[(
            "main.ofn",
            &format!(
                "Ontology(<http://e/o> <{version_iri}> Annotation(owl:versionInfo \"{info}\"))"
            ),
        )]);
        assert!(
            apply(&core, "meta.version-mismatch", "Set the version IRI"),
            "{version_iri}"
        );
        let snapshot = core.snapshots().latest();
        let actual = snapshot
            .documents()
            .flat_map(|d| d.store().ontology_ids())
            .find_map(|(_, id)| id.viri.as_ref().map(ToString::to_string));
        assert_eq!(actual.as_deref(), Some(expected), "{version_iri}");
        assert!(!has_rule(&core, "meta.version-mismatch"), "{version_iri}");
        core.undo().unwrap_or_else(|e| panic!("undo: {e}"));
        assert!(has_rule(&core, "meta.version-mismatch"), "{version_iri}");
    }
}

#[test]
fn combining_domains_keeps_axiom_annotations() {
    // The first axiom has a comment and a nested annotation, the second the same comment (one copy stays) and a
    // comment that differs only in its language (kept).
    let first = "Annotation(rdfs:comment \"provenance\") Annotation(Annotation(rdfs:label \"n\") rdfs:seeAlso \"x\")";
    let second =
        "Annotation(rdfs:comment \"provenance\") Annotation(rdfs:comment \"provenance\"@en)";
    let cases = [
        (
            ComponentKind::ObjectPropertyDomain,
            "Declaration(ObjectProperty(:p))",
            "ObjectPropertyDomain",
            ":p :A",
            ":p :B",
            "Domains",
        ),
        (
            ComponentKind::ObjectPropertyRange,
            "Declaration(ObjectProperty(:p))",
            "ObjectPropertyRange",
            ":p :A",
            ":p :B",
            "Ranges",
        ),
        (
            ComponentKind::DataPropertyDomain,
            "Declaration(DataProperty(:d))",
            "DataPropertyDomain",
            ":d :A",
            ":d :B",
            "Domains",
        ),
        (
            ComponentKind::DataPropertyRange,
            "Declaration(DataProperty(:d))",
            "DataPropertyRange",
            ":d xsd:string",
            ":d xsd:integer",
            "Ranges",
        ),
    ];
    for (kind, declaration, axiom, a, b, what) in cases {
        for how in ["Union", "Intersection"] {
            let (_folder, core) = project(&[(
                "main.ofn",
                &format!(
                    "Ontology(<http://e/o> Declaration(Class(:A)) Declaration(Class(:B)) {declaration} {axiom}({first} {a}) {axiom}({second} {b}))"
                ),
            )]);
            let before = axioms(&core.snapshots().latest(), "main.ofn", kind);
            assert_eq!(before.len(), 2, "{axiom}");
            assert!(
                apply(
                    &core,
                    "modeling.multiple-domains",
                    &format!("Combine {what} into {how}")
                ),
                "{axiom} {how}"
            );
            let after = axioms(&core.snapshots().latest(), "main.ofn", kind);
            assert_eq!(after.len(), 1, "{axiom} {how}: {after:#?}");
            let annotations = &after[0].1;
            assert_eq!(annotations.len(), 3, "{axiom} {how}: {annotations:#?}");
            assert!(
                annotations
                    .iter()
                    .any(|a| a.contains("seeAlso") && a.contains("\"n\"")),
                "{axiom} {how}: the nested annotation stays: {annotations:#?}"
            );
            core.undo().unwrap_or_else(|e| panic!("undo: {e}"));
            assert_eq!(axioms(&core.snapshots().latest(), "main.ofn", kind), before);
            core.redo().unwrap_or_else(|e| panic!("redo: {e}"));
            assert_eq!(axioms(&core.snapshots().latest(), "main.ofn", kind), after);
        }
    }
}

#[test]
fn combining_across_ontologies_rewrites_each_origin() {
    // Both ontologies know X and Y: each gets the combined axiom in place of its own, with its own annotations.
    let (_folder, core) = project(&[
        (
            "lib.ofn",
            "Ontology(<http://e/lib> Declaration(Class(:X)) Declaration(Class(:Y)) Declaration(ObjectProperty(:p)) ObjectPropertyDomain(Annotation(rdfs:comment \"lib\") :p :X))",
        ),
        (
            "main.ofn",
            "Ontology(<http://e/o> Import(<http://e/lib>) ObjectPropertyDomain(Annotation(rdfs:comment \"main\") :p :Y))",
        ),
    ]);
    let kind = ComponentKind::ObjectPropertyDomain;
    let snapshot = core.snapshots().latest();
    let before = (
        axioms(&snapshot, "lib.ofn", kind),
        axioms(&snapshot, "main.ofn", kind),
    );
    assert!(apply(
        &core,
        "modeling.multiple-domains",
        "Combine Domains into Intersection"
    ));
    let snapshot = core.snapshots().latest();
    let lib = axioms(&snapshot, "lib.ofn", kind);
    let main = axioms(&snapshot, "main.ofn", kind);
    assert_eq!(lib.len(), 1, "{lib:#?}");
    assert_eq!(main.len(), 1, "{main:#?}");
    assert_eq!(lib[0].0, main[0].0, "the same axiom in both");
    assert!(lib[0].0.contains("ObjectIntersectionOf"), "{lib:#?}");
    assert!(
        lib[0].1.len() == 1 && lib[0].1[0].contains("\"lib\""),
        "{lib:#?}"
    );
    assert!(
        main[0].1.len() == 1 && main[0].1[0].contains("\"main\""),
        "{main:#?}"
    );
    assert!(!has_rule(&core, "owl.undeclared-entity"));
    core.undo().unwrap_or_else(|e| panic!("undo: {e}"));
    let snapshot = core.snapshots().latest();
    assert_eq!(
        (
            axioms(&snapshot, "lib.ofn", kind),
            axioms(&snapshot, "main.ofn", kind)
        ),
        before
    );
}

#[test]
fn combining_is_not_offered_where_an_operand_is_unknown() {
    // The library does not know Y: writing the combined axiom there would use an undeclared class and narrow the
    // domain for every other importer of the library.
    let (_folder, core) = project(&[
        (
            "lib.ofn",
            "Ontology(<http://e/lib> Declaration(Class(:X)) Declaration(ObjectProperty(:p)) ObjectPropertyDomain(:p :X))",
        ),
        (
            "main.ofn",
            "Ontology(<http://e/o> Import(<http://e/lib>) Declaration(Class(:Y)) ObjectPropertyDomain(:p :Y))",
        ),
    ]);
    assert!(!apply(&core, "modeling.multiple-domains", "Combine"));
}

#[test]
fn rewriting_fixes_keep_axiom_annotations() {
    let cases = [
        (
            "modeling.class-cycle",
            "Make the Classes Equivalent",
            "Declaration(Class(:A)) Declaration(Class(:B)) SubClassOf(Annotation(rdfs:comment \"kept\") :A :B) SubClassOf(Annotation(rdfs:comment \"too\") :B :A)",
            ComponentKind::EquivalentClasses,
            2,
        ),
        (
            "modeling.self-inverse",
            "Make Symmetric",
            "Declaration(ObjectProperty(:p)) InverseObjectProperties(Annotation(rdfs:comment \"kept\") :p :p)",
            ComponentKind::SymmetricObjectProperty,
            1,
        ),
        (
            "modeling.single-property-chain",
            "Replace with SubPropertyOf",
            // Functional syntax has no chain of one property; Turtle with the annotation on the reified axiom.
            "@prefix : <http://e/> . @prefix owl: <http://www.w3.org/2002/07/owl#> . @prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> . @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://e/o> a owl:Ontology . :p a owl:ObjectProperty . :q a owl:ObjectProperty ; owl:propertyChainAxiom _:l . _:l rdf:first :p ; rdf:rest rdf:nil .
[] a owl:Axiom ; owl:annotatedSource :q ; owl:annotatedProperty owl:propertyChainAxiom ; owl:annotatedTarget _:l ; rdfs:comment \"kept\" .",
            ComponentKind::SubObjectPropertyOf,
            1,
        ),
    ];
    for (rule, title, body, kind, count) in cases {
        let (file, text) = if body.starts_with('@') {
            ("main.ttl", body.to_owned())
        } else {
            ("main.ofn", format!("Ontology(<http://e/o> {body})"))
        };
        let (_folder, core) = project(&[(file, &text)]);
        assert!(apply(&core, rule, title), "{rule}");
        let after = axioms(&core.snapshots().latest(), file, kind);
        assert_eq!(after.len(), 1, "{rule}: {after:#?}");
        assert_eq!(after[0].1.len(), count, "{rule}: {after:#?}");
        core.undo().unwrap_or_else(|e| panic!("undo: {e}"));
    }
}

#[test]
fn file_fix_preview_lists_a_removed_duplicate_line() {
    let folder = common::folder();
    let root = &folder.path;
    std::fs::write(root.join("main.ofn"), "Ontology(<http://e/o>)")
        .unwrap_or_else(|e| panic!("write: {e}"));
    let catalog = "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<uri name=\"http://e/o\" uri=\"main.ofn\"/>\n<uri name=\"http://e/o\" uri=\"main.ofn\"/>\n</catalog>\n";
    std::fs::write(root.join("catalog-v001.xml"), catalog).unwrap_or_else(|e| panic!("write: {e}"));
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e:?}"));
    core.open_project(
        root,
        &OpenOptions {
            offline: true,
            cache: Some(root.join("cache")),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("open: {e:?}"));
    core.wait_for_sources()
        .unwrap_or_else(|e| panic!("sources: {e:?}"));
    let diagnostic = core
        .check()
        .unwrap_or_else(|e| panic!("check: {e:?}"))
        .diagnostics
        .into_iter()
        .find(|d| d.rule == "project.catalog-repeated")
        .unwrap_or_else(|| panic!("no repeated catalog entry"));
    let preview = core
        .preview_quick_fix(&diagnostic.id, &diagnostic.fixes[0].key, None)
        .unwrap_or_else(|e| panic!("preview: {e}"));
    let line = |tokens: &Vec<api::view::TokenDto>| -> String {
        tokens
            .iter()
            .map(|t| match t {
                api::view::TokenDto::Keyword { text } => text.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    };
    let mut removed: Vec<String> = preview.removed.iter().map(line).collect();
    let mut added: Vec<String> = preview.added.iter().map(line).collect();
    removed.sort();
    added.sort();
    // What the file loses, and nothing it does not gain.
    let path = root.join("catalog-v001.xml");
    core.apply_quick_fix(&diagnostic.id, &diagnostic.fixes[0].key, None, &preview.key)
        .unwrap_or_else(|e| panic!("apply: {e}"));
    let after = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read: {e}"));
    let diff = changed_lines(catalog, &after);
    assert_eq!((removed, added), diff, "{preview:#?}");
    assert_eq!(after.matches("main.ofn").count(), 1);
    core.undo().unwrap_or_else(|e| panic!("undo: {e}"));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read: {e}")),
        catalog
    );
}

/// The removed and the added lines from `before` to `after`, by multiplicity: a line counts as often as it is
/// removed or added, independent of the preview's diff.
fn changed_lines(before: &str, after: &str) -> (Vec<String>, Vec<String>) {
    let count = |text: &str| {
        let mut map = std::collections::BTreeMap::<String, i64>::new();
        for line in text.lines() {
            *map.entry(line.to_owned()).or_default() += 1;
        }
        map
    };
    let (old, new) = (count(before), count(after));
    let mut removed = Vec::new();
    let mut added = Vec::new();
    for line in old
        .keys()
        .chain(new.keys())
        .collect::<std::collections::BTreeSet<_>>()
    {
        let d = new.get(line).copied().unwrap_or(0) - old.get(line).copied().unwrap_or(0);
        for _ in 0..d.unsigned_abs() {
            if d < 0 {
                removed.push(line.clone());
            } else {
                added.push(line.clone());
            }
        }
    }
    (removed, added)
}

#[test]
fn combining_domains_across_files_clears_the_warning() {
    let (_folder, core) = project(&[
        (
            "lib.ofn",
            "Ontology(<http://e/lib> Declaration(Class(:X)) Declaration(Class(:Y)) Declaration(ObjectProperty(:p)) ObjectPropertyDomain(:p :X))",
        ),
        (
            "main.ofn",
            "Ontology(<http://e/o> Import(<http://e/lib>) ObjectPropertyDomain(:p :Y))",
        ),
    ]);
    let rule = "modeling.multiple-domains";
    assert!(apply(&core, rule, "Combine Domains into Intersection"));
    let snapshot = core.snapshots().latest();
    let kind = ComponentKind::ObjectPropertyDomain;
    let lib = axioms(&snapshot, "lib.ofn", kind);
    let main = axioms(&snapshot, "main.ofn", kind);
    assert_eq!(lib.len(), 1);
    assert_eq!(lib, main);
    assert!(lib[0].0.contains("ObjectIntersectionOf"));
    let remains = has_rule(&core, rule);
    core.undo().expect("undo");
    assert!(has_rule(&core, rule));
    assert!(!remains, "the combined domain is one domain");
}
