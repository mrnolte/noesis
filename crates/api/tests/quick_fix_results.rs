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

const LABELS: &str = "project.functional-annotation";

/// The titles of the fixes for the labels `values` of the class `name`.
fn label_fixes(name: &str, values: &[&str]) -> Vec<String> {
    let labels: String = values
        .iter()
        .map(|value| format!("AnnotationAssertion(rdfs:label :{name} \"{value}\"@en)\n"))
        .collect();
    let (_folder, core) = project(&[(
        "main.ofn",
        &format!("Ontology(<http://e/o>\nDeclaration(Class(:{name}))\n{labels})"),
    )]);
    let found = core.check().unwrap_or_else(|e| panic!("check: {e}"));
    let problem = found
        .diagnostics
        .iter()
        .find(|d| d.rule == LABELS)
        .unwrap_or_else(|| panic!("several labels"));
    problem.fixes.iter().map(|f| f.title.english()).collect()
}

#[test]
fn the_label_that_spells_the_name_is_kept_first() {
    for (name, values, first) in [
        (
            "hasProperty",
            &["belongs to", "property of", "has property"][..],
            "has property",
        ),
        (
            "Digital_File",
            &["Computer File", "Digital File"],
            "Digital File",
        ),
        (
            "SelfReflection",
            &["Reflection", "Self-reflection"],
            "Self-reflection",
        ),
        // Both spell it, or none does: as they are sorted.
        (
            "SelfInformation",
            &["About", "Self-information", "self information"],
            "About",
        ),
        ("Thing", &["B", "C"], "B"),
        // A name without words is spelled by no label.
        ("_", &["A", "~"], "A"),
    ] {
        let titles = label_fixes(name, values);
        assert_eq!(titles.len(), values.len(), "{titles:?}");
        assert_eq!(titles[0], format!("Keep “{first}”"), "{name}: {titles:?}");
    }
}

#[test]
fn a_long_label_offers_to_become_a_comment() {
    let offered = |name: &str, values: &[&str]| -> Vec<String> {
        label_fixes(name, values)
            .into_iter()
            .filter(|title| title.ends_with(" a Comment"))
            .collect()
    };
    let relates = "Relates an agent to its preference quality.";
    let titles = label_fixes("hasPreference", &[relates, "has preference"]);
    // First, as it loses nothing; then the label to keep.
    assert_eq!(
        titles,
        [
            format!("Make “{relates}” a Comment"),
            "Keep “has preference”".to_owned(),
            "Keep “Relates an agent to its preference quality.”".to_owned(),
        ]
    );
    // Several lines are no name, however short.
    assert_eq!(
        offered("Mill", &["Mill", "Cuts metal.\n\nTurns."]),
        ["Make “Cuts metal. Turns.” a Comment"]
    );
    // A title shows the beginning of a long text, on one line.
    let long = format!("The first words of it\n{}", "and more ".repeat(60));
    assert_eq!(
        offered("Mill", &["Mill", &long]),
        ["Make “The first words of it and more and more and more and more…” a Comment"]
    );
    for (name, values) in [
        // Forty characters are still a name, and so is one that is not twice as long as another.
        (
            "Mill",
            &["Mill", "is reference of information realized by."][..],
        ),
        ("Mill", &["the milling machine of the factory", relates]),
        // The name itself, spelled out.
        (
            "aVeryLongNameThatSaysAllThatThereIsToSayOfIt",
            &[
                "Short",
                "a very long name that says all that there is to say of it",
            ],
        ),
    ] {
        assert_eq!(offered(name, values), Vec::<String>::new(), "{values:?}");
    }
}

/// The annotations of `file` in the folder of `project`, opened anew from the disk: component and annotations.
fn read_anew(folder: &common::Folder, file: &str) -> Vec<(String, Vec<String>)> {
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    core.open_project(
        &folder.path,
        &OpenOptions {
            offline: true,
            cache: Some(folder.path.join("cache")),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("open: {e}"));
    let snapshot = core.snapshots().latest();
    let mut all = axioms(&snapshot, file, ComponentKind::AnnotationAssertion);
    all.extend(axioms(&snapshot, file, ComponentKind::OntologyAnnotation));
    all
}

fn save_all(core: &Core) {
    let report = core
        .save_all(&api::SaveRequest {
            allow_rewrite: true,
        })
        .unwrap_or_else(|e| panic!("save: {e}"));
    assert!(report.failed.is_empty(), "{report:?}");
}

/// What `apply` does to the label with `text` in `before`: its property is that of a comment, all else is the same.
fn with_comment(before: &[(String, Vec<String>)], text: &str) -> Vec<(String, Vec<String>)> {
    let (label, comment) = ("rdf-schema#label", "rdf-schema#comment");
    let mut after: Vec<_> = before
        .iter()
        .map(|(component, annotations)| {
            let of_text = component.contains(text) && component.contains(label);
            let component = if of_text {
                component.replacen(label, comment, 1)
            } else {
                component.clone()
            };
            (component, annotations.clone())
        })
        .collect();
    after.sort();
    after
}

#[test]
fn a_label_made_a_comment_keeps_its_text_language_and_annotations_in_every_format() {
    use model::Format;
    // Quotes, a line break, a character outside of the BMP; a language with a region, a datatype, none.
    let text = "Cuts \\\"metal\\\" & <wood>.\n\nFräst 𝔐etall, wie es im Handbuch steht.";
    let body = format!(
        "Prefix(dc:=<http://purl.org/dc/elements/1.1/>)\nOntology(<http://e/o>\n\
         Declaration(AnnotationProperty(dc:source))\nDeclaration(AnnotationProperty(dc:date))\n\
         Declaration(Class(:Mill))\nDeclaration(Class(:Lathe))\nDeclaration(Class(:Saw))\n\
         AnnotationAssertion(rdfs:label :Mill \"Mill\"@en-GB)\n\
         AnnotationAssertion(Annotation(Annotation(rdfs:comment \"nested\"@de) dc:source \"handbook\"@en) \
         Annotation(dc:date \"2026\"^^xsd:gYear) rdfs:label :Mill \"{text}\"@en-GB)\n\
         AnnotationAssertion(rdfs:label :Lathe \"Lathe\")\n\
         AnnotationAssertion(rdfs:label :Lathe \"{text}\")\n\
         AnnotationAssertion(rdfs:label :Saw \"Saw\"^^:words)\n\
         AnnotationAssertion(Annotation(dc:source :Mill) rdfs:label :Saw \"{text}\"^^:words)\n)"
    );
    for (format, file) in [
        (Format::Functional, "main.ofn"),
        (Format::Turtle, "o.ttl"),
        (Format::RdfXml, "o.rdf"),
        (Format::OwlXml, "o.owx"),
        (Format::Manchester, "o.omn"),
        (Format::NTriples, "o.nt"),
    ] {
        let (folder, _) = project(&[("main.ofn", &body)]);
        if format != Format::Functional {
            let main = folder.path.join("main.ofn");
            let request = api::FormatRequest {
                to: Some(format),
                output: Some(folder.path.join(file)),
                missing_declarations: model::MissingDeclarations::Add,
                ..api::FormatRequest::default()
            };
            api::Project::open(&folder.path, &OpenOptions::default())
                .expect("project")
                .format(&main, &request)
                .unwrap_or_else(|e| panic!("{file}: {e}"));
            std::fs::remove_file(&main).expect("remove");
        }
        let core = Core::new().expect("core");
        let options = OpenOptions {
            offline: true,
            cache: Some(folder.path.join("cache")),
            ..OpenOptions::default()
        };
        core.open_project(&folder.path, &options).expect("open");
        core.wait_for_sources().expect("sources");
        let before = read_anew(&folder, file);
        assert_eq!(before.len(), 6, "{file}: {before:#?}");
        let bytes = std::fs::read(folder.path.join(file)).expect("read");
        for _ in 0..3 {
            assert!(apply(&core, LABELS, " a Comment"), "{file}: no fix");
        }
        assert!(!has_rule(&core, LABELS), "{file}");
        save_all(&core);
        assert_eq!(
            read_anew(&folder, file),
            with_comment(&before, "Handbuch"),
            "{file}"
        );
        for _ in 0..3 {
            core.undo().unwrap_or_else(|e| panic!("{file} undo: {e}"));
        }
        save_all(&core);
        assert_eq!(read_anew(&folder, file), before, "{file} after undo");
        if format == Format::Functional || format == Format::Turtle {
            assert!(
                std::fs::read(folder.path.join(file)).expect("read") == bytes,
                "{file} has other bytes after undo"
            );
        }
    }
}

#[test]
fn a_label_made_a_comment_joins_the_same_comment_with_the_annotations_of_both() {
    let long = "A machine that cuts metal with a tool that turns.";
    let (seen, told) = (
        "rdfs:seeAlso <http://e/seen>",
        "rdfs:isDefinedBy <http://e/told>",
    );
    let turtle_axiom = |property: &str, note: &str| {
        format!(
            "[] a owl:Axiom ; owl:annotatedSource :Mill ; owl:annotatedProperty {property} ; owl:annotatedTarget \"{long}\"@en ; {note} .\n"
        )
    };
    let entity = [
        (
            "main.ofn",
            format!(
                "Ontology(<http://e/o>\nDeclaration(Class(:Mill))\nAnnotationAssertion(rdfs:label :Mill \"Mill\"@en)\n\
                 AnnotationAssertion(Annotation({seen}) rdfs:label :Mill \"{long}\"@en)\n\
                 AnnotationAssertion(Annotation({told}) rdfs:comment :Mill \"{long}\"@en)\n)"
            ),
        ),
        (
            "main.ttl",
            format!(
                "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                 <http://e/o> a owl:Ontology .\n:Mill a owl:Class ; rdfs:label \"Mill\"@en , \"{long}\"@en ; rdfs:comment \"{long}\"@en .\n{}{}",
                turtle_axiom("rdfs:label", seen),
                turtle_axiom("rdfs:comment", told)
            ),
        ),
        (
            "header.ofn",
            format!(
                "Ontology(<http://e/o>\nAnnotation(rdfs:label \"o\"@en)\n\
                 Annotation(Annotation({seen}) rdfs:label \"{long}\"@en)\n\
                 Annotation(Annotation({told}) rdfs:comment \"{long}\"@en)\n)"
            ),
        ),
    ];
    for (file, text) in &entity {
        let (folder, core) = project(&[(file, text)]);
        let before = read_anew(&folder, file);
        assert_eq!(before.len(), 3, "{file}: {before:#?}");
        let bytes = std::fs::read(folder.path.join(file)).expect("read");
        assert!(apply(&core, LABELS, " a Comment"), "{file}: no fix");
        save_all(&core);
        let after = read_anew(&folder, file);
        assert_eq!(after.len(), 2, "{file}: {after:#?}");
        let comment = after
            .iter()
            .map(|axiom| format!("{axiom:?}"))
            .find(|axiom| axiom.contains(long))
            .unwrap_or_else(|| panic!("{file}: the text is gone: {after:#?}"));
        for part in [
            "rdf-schema#comment",
            "http://e/seen",
            "http://e/told",
            r#"lang: \"en\""#,
        ] {
            assert!(comment.contains(part), "{file}: no {part} in {comment}");
        }
        core.undo().expect("undo");
        save_all(&core);
        assert!(
            std::fs::read(folder.path.join(file)).expect("read") == bytes,
            "{file} has other bytes after undo"
        );
    }
}

#[test]
fn a_label_of_two_ontologies_becomes_a_comment_in_each() {
    let long = "A machine that cuts metal with a tool that turns.";
    let (_folder, core) = project(&[
        (
            "main.ofn",
            &format!(
                "Ontology(<http://e/o> Import(<http://e/lib>) Declaration(Class(:Mill)) AnnotationAssertion(rdfs:label :Mill \"Mill\"@en) AnnotationAssertion(rdfs:label :Mill \"{long}\"@en))"
            ),
        ),
        (
            "lib.ofn",
            &format!(
                "Ontology(<http://e/lib> AnnotationAssertion(rdfs:label :Mill \" {long}\"@en))"
            ),
        ),
    ]);
    assert!(apply(&core, LABELS, " a Comment"));
    let snapshot = core.snapshots().latest();
    for (file, text) in [
        ("main.ofn", format!("\"{long}\"")),
        ("lib.ofn", format!("\" {long}\"")),
    ] {
        let all = axioms(&snapshot, file, ComponentKind::AnnotationAssertion);
        let comments: Vec<_> = all
            .iter()
            .filter(|(axiom, _)| axiom.contains("rdf-schema#comment"))
            .collect();
        assert_eq!(comments.len(), 1, "{file}: {all:#?}");
        assert!(comments[0].0.contains(&text), "{file}: {comments:?}");
    }
    assert!(!has_rule(&core, LABELS));
}

/// A comment changed after the preview is not overwritten by what was previewed.
#[test]
fn a_label_is_no_comment_once_its_text_or_the_comment_changed_after_the_preview() {
    use api::dto::{CommandDto, TransactionDto};
    let long = "A machine that cuts metal with a tool that turns.";
    let (_folder, core) = project(&[(
        "main.ofn",
        &format!(
            "Ontology(<http://e/o>\nDeclaration(Class(:Mill))\nAnnotationAssertion(rdfs:label :Mill \"Mill\"@en)\n\
             AnnotationAssertion(Annotation(rdfs:seeAlso :a) rdfs:label :Mill \"{long}\"@en)\n\
             AnnotationAssertion(rdfs:comment :Mill \"{long}\"@en)\n)"
        ),
    )]);
    let found = core.check().expect("check");
    let problem = found
        .diagnostics
        .iter()
        .find(|d| d.rule == LABELS)
        .expect("labels");
    let fix = &problem.fixes[0];
    let preview = core
        .preview_quick_fix(&problem.id, &fix.key, None)
        .expect("preview");
    let snapshot = core.snapshots().latest();
    let document = snapshot.documents().next().expect("document");
    let comment = document
        .store()
        .iter()
        .find(|(_, c)| format!("{c:?}").contains("rdf-schema#comment"))
        .map(|(key, _)| model::AxiomId {
            doc: document.id(),
            key,
        })
        .expect("comment");
    core.execute(TransactionDto {
        label: api::foreign("Remove the comment"),
        expected: snapshot.revision().into(),
        commands: vec![CommandDto::RemoveComponent { id: comment.into() }],
    })
    .expect("remove");
    let applied = core.apply_quick_fix(&problem.id, &fix.key, None, &preview.key);
    assert!(
        matches!(applied, Err(api::ApiError::PreviewChanged)),
        "{applied:?}"
    );
    let left = axioms(
        &core.snapshots().latest(),
        "main.ofn",
        ComponentKind::AnnotationAssertion,
    );
    assert!(
        left.iter()
            .any(|(axiom, notes)| axiom.contains(long) && notes.len() == 1),
        "{left:#?}"
    );
}

/// With comments counted as labels, a long one is a comment already.
#[test]
fn a_comment_that_counts_as_a_label_is_not_made_a_comment() {
    let long = "A machine that cuts metal with a tool that turns.";
    let labels = format!(
        "Ontology(<http://e/o>\nDeclaration(Class(:Mill))\nAnnotationAssertion(rdfs:comment :Mill \"Mill\"@en)\n\
         AnnotationAssertion(rdfs:comment :Mill \"{long}\"@en)\n)"
    );
    let folder = common::folder();
    std::fs::create_dir_all(folder.path.join(".noesis")).expect("folder");
    std::fs::write(
        folder.path.join(".noesis/settings.toml"),
        "[rendering]\nnames = [\"<http://www.w3.org/2000/01/rdf-schema#comment>@*\", \"fragment\"]\n",
    )
    .expect("settings");
    std::fs::write(folder.path.join("main.ofn"), format!("{PREFIXES}{labels}")).expect("write");
    let core = Core::new().expect("core");
    let options = OpenOptions {
        offline: true,
        cache: Some(folder.path.join("cache")),
        ..OpenOptions::default()
    };
    core.open_project(&folder.path, &options).expect("open");
    assert!(has_rule(&core, LABELS));
    assert!(!apply(&core, LABELS, " a Comment"));
}
