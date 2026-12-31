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
        let path = folder.path.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap_or_else(|e| panic!("folder of {name}: {e}"));
        }
        std::fs::write(path, text).unwrap_or_else(|e| panic!("write {name}: {e}"));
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
    let line = |row: &api::ChangeRow| -> String {
        row.tokens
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
        assert_eq!(
            titles[0],
            format!("Delete all English labels except “{first}”"),
            "{name}: {titles:?}"
        );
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
            "Delete all English labels except “has preference”".to_owned(),
            "Delete all English labels except “Relates an agent to its preference quality.”"
                .to_owned(),
        ]
    );
    // Several lines are no name, however short.
    assert_eq!(
        offered("Mill", &["Mill", "Cuts metal.\n\nTurns."]),
        ["Make “Cuts metal. Turns.” a Comment"]
    );
    // A line broken and indented as in a file is one line, and its space counts for nothing.
    assert_eq!(
        offered(
            "Mill",
            &["Mill", "the milling\n                          machine"]
        ),
        Vec::<String>::new()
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

/// Only what reads as a description comes before the labels to keep: the first fix is one key away.
#[test]
fn a_long_label_that_may_be_a_name_becomes_a_comment_only_after_the_labels_to_keep() {
    let treaty = "Convention on International Trade in Endangered Species of Wild Fauna and Flora";
    let kinds = |values: &[&str]| -> Vec<bool> {
        label_fixes("Treaty", values)
            .iter()
            .map(|title| title.ends_with(" a Comment"))
            .collect()
    };
    // An official name beside a short one: possible, but no more.
    assert_eq!(kinds(&["wildlife trade", treaty]), [false, false, true]);
    // An abbreviation says nothing of how long a name is.
    assert_eq!(kinds(&["CITES", treaty]), [false, false]);
    assert_eq!(
        kinds(&[
            "ICD-10",
            "International Statistical Classification of Diseases"
        ]),
        [false, false]
    );
    // A sentence or a paragraph describes, also beside an abbreviation.
    let sentence = "Regulates the trade in wild animals and plants (since 1975.)";
    assert_eq!(kinds(&["CITES", sentence]), [true, false, false]);
    let paragraphs = "Regulates trade in animals and plants\n  \nsince 1975, in most countries";
    assert_eq!(kinds(&["wildlife trade", paragraphs]), [true, false, false]);
}

/// Labels without a language may be of several: only a sentence is taken for a description there.
#[test]
fn the_length_of_labels_without_a_language_is_not_compared() {
    let fixes = |long: &str| -> Vec<String> {
        let (_folder, core) = project(&[(
            "main.ofn",
            &format!(
                "Ontology(<http://e/o>\nDeclaration(Class(:Mill))\nAnnotationAssertion(rdfs:label :Mill \"Mill\")\nAnnotationAssertion(rdfs:label :Mill \"{long}\")\n)"
            ),
        )]);
        let found = core.check().expect("check");
        let problem = found.diagnostics.iter().find(|d| d.rule == LABELS);
        let problem = problem.expect("several labels");
        problem.fixes.iter().map(|f| f.title.english()).collect()
    };
    let name = "Fräsmaschine mit senkrecht stehender Arbeitsspindel";
    assert_eq!(fixes(name).len(), 2, "{:?}", fixes(name));
    assert_eq!(
        fixes(&format!("{name}."))[0],
        format!("Make “{name}.” a Comment")
    );
}

/// Beside other labels a question describes too, and so does a sentence however it ends: made a comment it loses
/// nothing, so that comes before deleting it.
#[test]
fn a_description_beside_other_labels_is_offered_as_a_comment_first() {
    for description in [
        "Which of all the other agents does this agent prefer to have?",
        "代理人が他の全てのものよりも好むものは一体何であり、それは何故そうなのであろうか、誰が知っているのか？",
        "ما الذي يفضله الوكيل على جميع الوكلاء الآخرين في هذا؟",
        "Cuts metal with drills, saws, milling machines, lathes etc.",
        "Tells whether an agent has a preference at all, yes or no.",
        "Lists what an agent prefers by the number it has, the No.",
    ] {
        // An abbreviation says nothing of the length of names, so nothing else would offer it.
        for name in ["preference", "PRF"] {
            let titles = label_fixes("Mill", &[name, description]);
            assert_eq!(titles.len(), 3, "{name}: {titles:#?}");
            assert!(titles[0].ends_with(" a Comment"), "{name}: {titles:#?}");
        }
    }
}

/// Titles of long labels that begin alike show where they differ.
#[test]
fn fixes_for_long_labels_that_begin_alike_have_titles_of_their_own() {
    let start = "Relates an agent to the quality it prefers over all the others that there are, ";
    let (a, b) = (
        format!("{start}{}as seen by the agent.", "and so on, ".repeat(20)),
        format!("{start}{}as seen by others.", "and so on, ".repeat(20)),
    );
    let more = format!("{b} And more of it.");
    let titles = label_fixes("prefers", &["prefers", &a, &b, &more]);
    let own: std::collections::BTreeSet<_> = titles.iter().collect();
    assert_eq!(titles.len(), 7, "{titles:#?}");
    assert_eq!(own.len(), titles.len(), "{titles:#?}");
    assert!(
        titles.iter().all(|t| t.chars().count() < 100),
        "{titles:#?}"
    );
    assert!(
        titles.contains(
            &"Delete all English labels except “Relates an agent to the… the agent.”".to_owned()
        ),
        "{titles:#?}"
    );
    // One long word, as in an address, is cut within.
    let urls = [1, 2].map(|n| format!("http://example.org/{}/{n}", "long".repeat(30)));
    let titles = label_fixes("A", &[&urls[0], &urls[1]]);
    assert_ne!(titles[0], titles[1]);
}

/// A fix is the same one when another label or its own changes, though its title and what it does do not stay.
#[test]
fn a_fix_for_a_label_keeps_its_name_when_the_labels_change() {
    let long = "Relates an agent to the quality it prefers over all the others that there are, ";
    let (_folder, core) = project(&[(
        "main.ofn",
        &format!(
            "Ontology(<http://e/o>\nDeclaration(Class(:A))\nAnnotationAssertion(rdfs:label :A \"{long}one\"@en)\nAnnotationAssertion(rdfs:label :A \"{long}two\"@en)\n)"
        ),
    )]);
    let fixes = || {
        let found = core.check().expect("check");
        let problem = found.diagnostics.iter().find(|d| d.rule == LABELS);
        problem.expect("several labels").fixes.clone()
    };
    let before = fixes();
    assert_ne!(before[0].name, before[1].name);
    let snapshot = core.snapshots().latest();
    let document = snapshot.documents().next().expect("document");
    let two = document
        .store()
        .iter()
        .find(|(_, c)| format!("{c:?}").contains("are, two"))
        .map(|(key, _)| model::AxiomId {
            doc: document.id(),
            key,
        })
        .expect("two");
    core.edit_field(api::edit::FieldEditDto {
        target: api::edit::FieldTarget::Row {
            id: two.into(),
            annotation: None,
            subject: None,
        },
        value: api::edit::FieldValueDto::Annotation {
            property: Some("rdfs:label".to_owned()),
            value: Some("short".to_owned()),
            value_type: Some(api::view::ValueTypeDto::Language {
                tag: "en".to_owned(),
            }),
        },
        expected: snapshot.revision().into(),
    })
    .expect("edit");
    let after = fixes();
    let keeps = |fixes: &[api::QuickFix]| -> std::collections::BTreeSet<String> {
        fixes
            .iter()
            .filter(|f| f.title.id.starts_with("fix-keep"))
            .map(|f| f.name.clone())
            .collect()
    };
    assert_eq!(keeps(&before), keeps(&after));
    assert!(
        before
            .iter()
            .all(|b| after.iter().all(|a| a.title != b.title))
    );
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

/// It joins a comment of the same words only where the annotations of one are among those of the other: joined, two
/// sources and two years would no longer say which year is of which source.
#[test]
fn a_label_made_a_comment_keeps_which_annotations_belong_together() {
    let long = "A machine that cuts metal with a tool that turns.";
    let note = |name: &char| format!("rdfs:seeAlso <http://e/{name}>");
    let ofn = |notes: &str| -> String {
        notes
            .chars()
            .map(|name| format!("Annotation({}) ", note(&name)))
            .collect()
    };
    // The notes of the label, those of each comment of the same words, and of the comments after it.
    for (label, comments, after) in [
        ("", &[][..], &[""][..]),
        ("ab", &["a"], &["ab"]),
        ("a", &["ab"], &["ab"]),
        ("ab", &["cd"], &["ab", "cd"]),
        ("ab", &["bc"], &["ab", "bc"]),
        // One of them says all of it, though another is found before.
        ("b", &["a", "ab"], &["a", "ab"]),
        ("a", &["b", "a"], &["a", "b"]),
    ] {
        let turtle = |property: &str, notes: &str| -> String {
            let notes: String = notes
                .chars()
                .map(|name| format!(" ; {}", note(&name)))
                .collect();
            if notes.is_empty() {
                return String::new();
            }
            format!(
                "[] a owl:Axiom ; owl:annotatedSource :Mill ; owl:annotatedProperty {property} ; owl:annotatedTarget \"{long}\"@en{notes} .\n"
            )
        };
        let entity: String = comments
            .iter()
            .map(|notes| {
                format!(
                    "AnnotationAssertion({}rdfs:comment :Mill \"{long}\"@en)\n",
                    ofn(notes)
                )
            })
            .collect();
        let header: String = comments
            .iter()
            .map(|notes| format!("Annotation({}rdfs:comment \"{long}\"@en)\n", ofn(notes)))
            .collect();
        let reified: String = comments
            .iter()
            .map(|notes| turtle("rdfs:comment", notes))
            .collect();
        let plain = if comments.is_empty() {
            String::new()
        } else {
            format!(" ; rdfs:comment \"{long}\"@en")
        };
        for (file, text) in [
            (
                "main.ofn",
                format!(
                    "Ontology(<http://e/o>\nDeclaration(Class(:Mill))\nAnnotationAssertion(rdfs:label :Mill \"Mill\"@en)\n\
                     AnnotationAssertion({}rdfs:label :Mill \"{long}\"@en)\n{entity})",
                    ofn(label)
                ),
            ),
            (
                "header.ofn",
                format!(
                    "Ontology(<http://e/o>\nAnnotation(rdfs:label \"o\"@en)\nAnnotation({}rdfs:label \"{long}\"@en)\n{header})",
                    ofn(label)
                ),
            ),
            (
                "main.ttl",
                format!(
                    "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                     <http://e/o> a owl:Ontology .\n:Mill a owl:Class ; rdfs:label \"Mill\"@en , \"{long}\"@en{plain} .\n{}{reified}",
                    turtle("rdfs:label", label)
                ),
            ),
        ] {
            let of = format!("{file}: {label:?} beside {comments:?}");
            let (folder, core) = project(&[(file, &text)]);
            let bytes = std::fs::read(folder.path.join(file)).expect("read");
            assert!(apply(&core, LABELS, " a Comment"), "{of}: no fix");
            save_all(&core);
            let read = read_anew(&folder, file);
            let mut found: Vec<String> = read
                .iter()
                .map(|axiom| format!("{axiom:?}"))
                .filter(|axiom| axiom.contains(long))
                .map(|axiom| {
                    assert!(axiom.contains("rdf-schema#comment"), "{of}: {axiom}");
                    ('a'..='d')
                        .filter(|name| {
                            axiom.contains(&format!("http://e/{name}\""))
                                || axiom.contains(&format!("http://e/{name}\\\""))
                        })
                        .collect()
                })
                .collect();
            found.sort();
            assert_eq!(found, after, "{of}: {read:#?}");
            core.undo().expect("undo");
            save_all(&core);
            assert!(
                std::fs::read(folder.path.join(file)).expect("read") == bytes,
                "{of}: other bytes after undo"
            );
        }
    }
}

/// A fix that would write what the ontology says already removes what it was to change.
#[test]
fn a_fix_that_makes_an_axiom_the_ontology_has_leaves_that_one() {
    for (rule, title, body, left) in [
        (
            "literal.no-language",
            "Tag as @en",
            "Declaration(Class(:A)) AnnotationAssertion(rdfs:comment :A \"same\"@en) AnnotationAssertion(rdfs:comment :A \"same\")",
            ComponentKind::AnnotationAssertion,
        ),
        (
            "modeling.class-cycle",
            "Equivalent",
            "Declaration(Class(:A)) Declaration(Class(:B)) SubClassOf(:A :B) SubClassOf(:B :A) EquivalentClasses(:A :B)",
            ComponentKind::EquivalentClasses,
        ),
        (
            "modeling.self-inverse",
            "Symmetric",
            "Declaration(ObjectProperty(:p)) InverseObjectProperties(:p :p) SymmetricObjectProperty(:p)",
            ComponentKind::SymmetricObjectProperty,
        ),
    ] {
        let (_folder, core) =
            project(&[("main.ofn", &format!("Ontology(<http://e/o>\n{body}\n)"))]);
        let before = core.snapshots().latest();
        assert!(apply(&core, rule, title), "{rule}: no {title}");
        let after = core.snapshots().latest();
        assert_eq!(axioms(&after, "main.ofn", left).len(), 1, "{rule}");
        core.undo().expect("undo");
        assert_eq!(
            axioms(&core.snapshots().latest(), "main.ofn", left),
            axioms(&before, "main.ofn", left)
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

/// A label or a comment changed after the preview is not overwritten by what was previewed.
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
    let id_of = |property: &str| {
        let snapshot = core.snapshots().latest();
        let document = snapshot.documents().next().expect("document");
        let key = document
            .store()
            .iter()
            .find(|(_, c)| {
                let text = format!("{c:?}");
                text.contains(property) && text.contains(long)
            })
            .map(|(key, _)| key);
        model::AxiomId {
            doc: document.id(),
            key: key.expect("the annotation"),
        }
    };
    let (label, comment) = (id_of("rdf-schema#label"), id_of("rdf-schema#comment"));
    let left = || {
        let snapshot = core.snapshots().latest();
        axioms(&snapshot, "main.ofn", ComponentKind::AnnotationAssertion)
    };
    let refused = || {
        let before = left();
        let applied = core.apply_quick_fix(&problem.id, &fix.key, None, &preview.key);
        assert!(
            matches!(applied, Err(api::ApiError::PreviewChanged)),
            "{applied:?}"
        );
        assert_eq!(left(), before);
        core.undo().expect("undo");
    };
    let revision = || core.snapshots().latest().revision().into();
    core.execute(TransactionDto {
        label: api::foreign("Remove the comment"),
        expected: revision(),
        commands: vec![CommandDto::RemoveComponent { id: comment.into() }],
    })
    .expect("remove");
    refused();
    core.edit_field(api::edit::FieldEditDto {
        target: api::edit::FieldTarget::Row {
            id: label.into(),
            annotation: None,
            subject: None,
        },
        value: api::edit::FieldValueDto::Annotation {
            property: Some("rdfs:label".to_owned()),
            value: Some("A machine that cuts wood with a blade that turns fast.".to_owned()),
            value_type: Some(api::view::ValueTypeDto::Language {
                tag: "en".to_owned(),
            }),
        },
        expected: revision(),
    })
    .expect("edit");
    assert!(format!("{:?}", left()).contains("cuts wood"));
    refused();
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

/// The text of the file `file` of the project in `folder`.
fn text(folder: &common::Folder, file: &str) -> String {
    std::fs::read_to_string(folder.path.join(file)).unwrap_or_else(|e| panic!("read {file}: {e}"))
}

/// The problem of `rule` in `core`.
fn problem(core: &Core, rule: &str) -> api::Diagnostic {
    let found = core.check().unwrap_or_else(|e| panic!("check: {e}"));
    let problem = found.diagnostics.iter().find(|d| d.rule == rule);
    problem
        .unwrap_or_else(|| panic!("no {rule}: {:#?}", found.diagnostics))
        .clone()
}

/// The fix of `problem` whose title contains `title`, with what it would change.
fn previewed(
    core: &Core,
    problem: &api::Diagnostic,
    title: &str,
) -> (api::QuickFix, api::QuickFixPreview) {
    let fix = problem
        .fixes
        .iter()
        .find(|f| f.title.english().contains(title))
        .unwrap_or_else(|| panic!("no {title}: {:#?}", problem.fixes));
    let preview = core
        .preview_quick_fix(&problem.id, &fix.key, None)
        .unwrap_or_else(|e| panic!("preview {title}: {e}"));
    (fix.clone(), preview)
}

/// What a preview says of removed rows, as text.
fn removed_text(preview: &api::QuickFixPreview) -> String {
    serde_json::to_string(&preview.removed).unwrap_or_else(|e| panic!("{e}"))
}

const DUPLICATE: &str = "project.duplicate-annotation";

/// The same statement in two ontologies goes from one without a question only if the other one has all of its
/// annotations; else the question names those that are nowhere else.
#[test]
fn removing_a_duplicate_asks_before_annotations_are_lost() {
    let note = |name: char| format!("Annotation(rdfs:seeAlso \"note {name}\") ");
    let nested = "Annotation(Annotation(rdfs:comment \"page 7\"@en) rdfs:seeAlso \"note a\") ";
    let notes = |names: &str| -> String {
        names
            .chars()
            .map(|name| {
                if name == 'n' {
                    nested.to_owned()
                } else {
                    note(name)
                }
            })
            .collect()
    };
    // The annotations of the statement that stays, those of the one that goes, and what is lost.
    for (stays, goes, lost) in [
        ("", "", &[][..]),
        ("a", "a", &[]),
        ("ab", "b", &[]),
        ("", "b", &["note b"]),
        ("a", "b", &["note b"]),
        ("a", "ab", &["note b"]),
        // The same annotation, but only one of them says on which page.
        ("n", "n", &[]),
        ("a", "n", &["page 7"]),
    ] {
        let of = format!("{stays:?} stays, {goes:?} goes");
        let (folder, core) = project(&[
            (
                "main.ofn",
                &format!(
                    "Ontology(<http://e/o> Import(<http://e/lib>)\nDeclaration(Class(:Mill))\nAnnotationAssertion({}rdfs:comment :Mill \"Cuts metal\"@en)\n)",
                    notes(stays)
                ),
            ),
            (
                "lib.ofn",
                &format!(
                    "Ontology(<http://e/lib>\nAnnotationAssertion({}rdfs:comment :Mill \"Cuts metal\"@en)\n)",
                    notes(goes)
                ),
            ),
        ]);
        let bytes = std::fs::read(folder.path.join("lib.ofn")).expect("read");
        let duplicate = problem(&core, DUPLICATE);
        let (fix, preview) = previewed(&core, &duplicate, "lib.ofn");
        let warned: String = preview.warnings.iter().map(|w| w.english()).collect();
        assert_eq!(preview.confirm, !lost.is_empty(), "{of}: {warned}");
        assert_eq!(!warned.is_empty(), !lost.is_empty(), "{of}: {warned}");
        for lost in lost {
            assert!(warned.contains(lost), "{of}: {warned}");
        }
        assert!(
            !warned.contains("note a") || stays.is_empty(),
            "{of}: {warned}"
        );
        // The preview shows every annotation that goes with it, lost or not.
        let shown = removed_text(&preview);
        for (name, text) in [('a', "note a"), ('b', "note b"), ('n', "page 7")] {
            assert_eq!(
                goes.contains(name),
                shown.contains(text) && !(name == 'a' && goes == "n"),
                "{of}: {shown}"
            );
        }
        core.apply_quick_fix(&duplicate.id, &fix.key, None, &preview.key)
            .unwrap_or_else(|e| panic!("{of}: {e}"));
        save_all(&core);
        assert!(read_anew(&folder, "lib.ofn").is_empty(), "{of}");
        assert_eq!(read_anew(&folder, "main.ofn").len(), 1, "{of}");
        core.undo().expect("undo");
        save_all(&core);
        assert!(
            std::fs::read(folder.path.join("lib.ofn")).expect("read") == bytes,
            "{of}: other bytes after undo"
        );
    }
}

/// The statement that was to stay lost its annotations after the preview: they would be gone without a question.
#[test]
fn removing_a_duplicate_is_shown_again_when_the_other_one_changed() {
    let copy = "AnnotationAssertion(Annotation(rdfs:seeAlso \"note a\") rdfs:comment :Mill \"Cuts metal\"@en)";
    let (folder, core) = project(&[
        (
            "main.ofn",
            &format!(
                "Ontology(<http://e/o> Import(<http://e/lib>)\nDeclaration(Class(:Mill))\n{copy}\n)"
            ),
        ),
        ("lib.ofn", &format!("Ontology(<http://e/lib>\n{copy}\n)")),
    ]);
    let duplicate = problem(&core, DUPLICATE);
    let (fix, preview) = previewed(&core, &duplicate, "lib.ofn");
    assert!(!preview.confirm);
    let main = folder.path.join("main.ofn");
    let without = text(&folder, "main.ofn").replace("Annotation(rdfs:seeAlso \"note a\") ", "");
    std::fs::write(&main, without).expect("write");
    core.reload(&[main], &api::ReloadOptions::default())
        .expect("reload");
    let result = core.apply_quick_fix(&duplicate.id, &fix.key, None, &preview.key);
    assert!(
        matches!(result, Err(api::ApiError::PreviewChanged)),
        "{result:?}"
    );
    assert!(
        previewed(&core, &problem(&core, DUPLICATE), "lib.ofn")
            .1
            .confirm
    );
}

/// Every fix that removes statements shows their annotations and asks if they are lost; one that puts them into
/// another statement loses none.
#[test]
fn a_fix_that_removes_statements_shows_their_annotations() {
    let note = "Annotation(rdfs:seeAlso \"note a\") ";
    for (rule, title, body, lost) in [
        (
            LABELS,
            "Delete all English labels except “Mill”",
            format!(
                "Declaration(Class(:Mill)) AnnotationAssertion(rdfs:label :Mill \"Mill\"@en) AnnotationAssertion({note}rdfs:label :Mill \"Lathe\"@en)"
            ),
            true,
        ),
        (
            "owl.punning",
            "Class",
            format!("Declaration({note}Class(:A)) Declaration(Datatype(:A))"),
            true,
        ),
        (
            "modeling.class-cycle",
            "Remove",
            format!(
                "Declaration(Class(:A)) Declaration(Class(:B)) SubClassOf({note}:A :B) SubClassOf(:B :A)"
            ),
            true,
        ),
        (
            "modeling.unconnected",
            "Delete",
            format!(
                "Declaration({note}Class(:A)) Declaration(Class(:B)) Declaration(Class(:C)) SubClassOf(:B :C)"
            ),
            true,
        ),
        // Both become one statement with the annotations of both.
        (
            "modeling.class-cycle",
            "Equivalent",
            format!(
                "Declaration(Class(:A)) Declaration(Class(:B)) SubClassOf(:A :B) SubClassOf({note}:B :A)"
            ),
            false,
        ),
        // It becomes the one that is there.
        (
            "modeling.self-inverse",
            "Symmetric",
            format!(
                "Declaration(ObjectProperty(:p)) InverseObjectProperties({note}:p :p) SymmetricObjectProperty({note}:p)"
            ),
            false,
        ),
        // The comment there says all the label does.
        (
            LABELS,
            " a Comment",
            format!(
                "Declaration(Class(:Mill)) AnnotationAssertion(rdfs:label :Mill \"Mill\"@en) AnnotationAssertion({note}rdfs:label :Mill \"A machine that cuts metal with a tool that turns.\"@en) AnnotationAssertion({note}rdfs:comment :Mill \"A machine that cuts metal with a tool that turns.\"@en)"
            ),
            false,
        ),
    ] {
        let (folder, core) = project(&[("main.ofn", &format!("Ontology(<http://e/o>\n{body}\n)"))]);
        let before = text(&folder, "main.ofn");
        let found = problem(&core, rule);
        let (fix, preview) = previewed(&core, &found, title);
        let shown = removed_text(&preview);
        assert!(shown.contains("note a"), "{rule} {title}: {shown}");
        let warned: String = preview.warnings.iter().map(|w| w.english()).collect();
        assert_eq!(warned.contains("note a"), lost, "{rule} {title}: {warned}");
        assert!(preview.confirm || !lost, "{rule} {title}");
        core.apply_quick_fix(&found.id, &fix.key, None, &preview.key)
            .unwrap_or_else(|e| panic!("{rule} {title}: {e}"));
        save_all(&core);
        assert_eq!(
            text(&folder, "main.ofn").contains("note a"),
            !lost,
            "{rule} {title}"
        );
        core.undo().expect("undo");
        save_all(&core);
        assert_eq!(text(&folder, "main.ofn"), before, "{rule} {title}");
    }
}

/// Every copy of the statement in one file goes with one fix, and the files are told apart by their folders.
#[test]
fn removing_a_duplicate_names_one_file_each() {
    let copy = |note: &str| {
        format!(
            "AnnotationAssertion(Annotation(rdfs:seeAlso \"{note}\") rdfs:comment :Mill \"Cuts metal\"@en)\n"
        )
    };
    let (folder, core) = project(&[
        (
            "main.ofn",
            "Ontology(<http://e/o> Import(<http://e/a>) Import(<http://e/b>)\nDeclaration(Class(:Mill))\nAnnotationAssertion(rdfs:comment :Mill \"Cuts metal\"@en)\n)",
        ),
        (
            "a/terms.ofn",
            &format!("Ontology(<http://e/a>\n{})", copy("one")),
        ),
        (
            "b/terms.ofn",
            &format!("Ontology(<http://e/b>\n{}{})", copy("one"), copy("two")),
        ),
    ]);
    let found = problem(&core, DUPLICATE);
    let mut titles: Vec<String> = found.fixes.iter().map(|f| f.title.english()).collect();
    titles.sort();
    assert_eq!(
        titles,
        [
            "Remove Duplicate in a/terms.ofn",
            "Remove Duplicate in b/terms.ofn"
        ]
    );
    assert_ne!(found.fixes[0].name, found.fixes[1].name);
    let (fix, preview) = previewed(&core, &found, "b/terms.ofn");
    core.apply_quick_fix(&found.id, &fix.key, None, &preview.key)
        .expect("apply");
    save_all(&core);
    let left = |file: &str| text(&folder, file).matches("Cuts metal").count();
    assert_eq!(
        (left("main.ofn"), left("a/terms.ofn"), left("b/terms.ofn")),
        (1, 1, 0)
    );
}

/// A name may end with an abbreviation: its period is not the end of a sentence.
#[test]
fn a_long_name_that_ends_with_an_abbreviation_is_no_description() {
    for name in [
        "Verein zur Förderung der spanenden Fertigungstechnik e.V.",
        "Verein zur Förderung der spanenden Fertigungstechnik e. V.",
        "Consolidated Milling and Turning Machines of Ohio Inc.",
        "Gesellschaft für Fräs- und Drehmaschinen mbH & Co.",
        "Department of the Interior and of the Territories (U.S.)",
    ] {
        let kinds: Vec<bool> = label_fixes("Maker", &["the maker", name])
            .iter()
            .map(|title| title.ends_with(" a Comment"))
            .collect();
        assert_eq!(kinds, [false, false, true], "{name}");
    }
    for sentence in [
        "Regulates the trade in wild animals and plants of the U.S. since 1975.",
        "Makes the machines that cut metal for all of the co-operative.",
    ] {
        assert!(
            label_fixes("Maker", &["the maker", sentence])[0].ends_with(" a Comment"),
            "{sentence}"
        );
    }
}

/// Labels that read alike have titles of their own: by the datatype, or by the space in them.
#[test]
fn labels_that_differ_in_datatype_or_space_have_titles_of_their_own() {
    let long = "A machine that cuts metal with a tool that turns while the work stays where it is, in general";
    for labels in [
        vec!["\"Saw\"".to_owned(), "\"Saw\"^^:words".to_owned()],
        vec!["\"Saw\"^^:words".to_owned(), "\"Saw\"^^:terms".to_owned()],
        vec!["\"band saw\"@en".to_owned(), "\"band  saw\"@en".to_owned()],
        vec!["\"band saw\"@en".to_owned(), "\"band\nsaw\"@en".to_owned()],
        vec![
            "\"band  saw\"@en".to_owned(),
            "\"band\nsaw\"@en".to_owned(),
            "\"band\tsaw\"@en".to_owned(),
            "\"band\u{a0}saw\"@en".to_owned(),
        ],
        vec![format!("\"{long} one\"@en"), format!("\"{long}  one\"@en")],
    ] {
        let body: String = labels
            .iter()
            .map(|label| format!("AnnotationAssertion(rdfs:label :Thing {label})\n"))
            .collect();
        let (_folder, core) = project(&[(
            "main.ofn",
            &format!("Ontology(<http://e/o>\nDeclaration(Class(:Thing))\n{body})"),
        )]);
        let fixes = problem(&core, LABELS).fixes;
        let titles: std::collections::BTreeSet<String> =
            fixes.iter().map(|f| f.title.english()).collect();
        assert_eq!(titles.len(), fixes.len(), "{labels:?}: {titles:#?}");
        let names: std::collections::BTreeSet<_> = fixes.iter().map(|f| &f.name).collect();
        assert_eq!(names.len(), fixes.len(), "{labels:?}");
    }
}

/// Tagging the text of an annotation on a statement where the same statement with that text stands already leaves
/// that one.
#[test]
fn tagging_an_annotation_leaves_the_statement_that_is_there() {
    for (what, statement) in [
        (
            "an axiom",
            "SubClassOf(Annotation(rdfs:comment \"why\"TAG) :A :B)",
        ),
        (
            "an annotation",
            "AnnotationAssertion(Annotation(rdfs:comment \"why\"TAG) rdfs:seeAlso :A :B)",
        ),
        (
            "the ontology",
            "Annotation(Annotation(rdfs:comment \"why\"TAG) rdfs:seeAlso :B)",
        ),
    ] {
        let (tagged, plain) = (
            statement.replace("TAG", "@en"),
            statement.replace("TAG", ""),
        );
        let classes = "Declaration(Class(:A)) Declaration(Class(:B))";
        let body = if what == "the ontology" {
            format!("{tagged}\n{plain}\n{classes}")
        } else {
            format!("{classes}\n{tagged}\n{plain}")
        };
        let (folder, core) = project(&[("main.ofn", &format!("Ontology(<http://e/o>\n{body}\n)"))]);
        let before = text(&folder, "main.ofn");
        assert!(apply(&core, "literal.no-language", "Tag as @en"), "{what}");
        save_all(&core);
        let after = text(&folder, "main.ofn");
        assert_eq!(after.matches("\"why\"").count(), 1, "{what}: {after}");
        assert_eq!(after.matches("\"why\"@en").count(), 1, "{what}: {after}");
        assert!(!has_rule(&core, "literal.no-language"), "{what}");
        core.undo().expect("undo");
        save_all(&core);
        assert_eq!(text(&folder, "main.ofn"), before, "{what}");
    }
}

/// The name of a fix says which it is, not how its title words it: a count or a line in the title does not change it,
/// and neither does reading the file anew.
#[test]
fn a_fix_keeps_its_name_when_its_title_or_the_file_changes() {
    let names = |core: &Core, rule: &str| -> Vec<(String, String)> {
        problem(core, rule)
            .fixes
            .iter()
            .map(|f| (f.title.english(), f.name.clone()))
            .collect()
    };
    let with = |uses: &str| {
        format!(
            "{PREFIXES}Ontology(<http://e/o>\nDeclaration(Class(:A)) Declaration(Class(:B)) Declaration(Class(:Old)) Declaration(Class(:New))\n\
             AnnotationAssertion(owl:deprecated :Old \"true\"^^xsd:boolean)\n\
             AnnotationAssertion(<http://purl.org/dc/terms/isReplacedBy> :Old :New)\n\
             AnnotationAssertion(rdfs:label :A \"one\"@en)\nAnnotationAssertion(rdfs:label :A \"two\"@en)\n\
             SubClassOf(:A :Old)\nSubClassOf(:B :Old)\n{uses})"
        )
    };
    let entry = "<uri name=\"http://e/o\" uri=\"main.ofn\"/>";
    let catalog = |before: &str| {
        format!(
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n{before}{entry}\n{entry}\n</catalog>\n"
        )
    };
    let (folder, core) = project(&[
        ("main.ofn", "Ontology(<http://e/o>)"),
        ("catalog-v001.xml", &catalog("")),
    ]);
    let write = |file: &str, text: String| {
        let path = folder.path.join(file);
        std::fs::write(&path, text).expect("write");
        core.reload(&[path], &api::ReloadOptions::default())
            .unwrap_or_else(|e| panic!("reload: {e}"));
        core.wait_for_sources().expect("sources");
    };
    write("main.ofn", with(""));
    let rules = ["owl.deprecated-usage", LABELS, "project.catalog-repeated"];
    let before = rules.map(|rule| names(&core, rule));
    write("main.ofn", with("SubClassOf(:New :Old)\n"));
    write("catalog-v001.xml", catalog("<!-- ours -->\n"));
    let after = rules.map(|rule| names(&core, rule));
    let only = |fixes: &[Vec<(String, String)>; 3]| {
        fixes
            .each_ref()
            .map(|of| of.iter().map(|(_, name)| name.clone()).collect::<Vec<_>>())
    };
    assert_eq!(only(&before), only(&after), "{before:#?} {after:#?}");
    assert_ne!(before[0], after[0], "the count in the title");
    assert_ne!(before[2], after[2], "the line in the title");
}

const MISUSED: &str = "modeling.misused-annotation";

const DESCRIPTION: &str = "A program that infers statements from data by counting.";

const COMBINED: &str =
    "Make “A program that infers…” a Comment and Set Label “Statistical reasoner”@en";

/// The class `:StatisticalReasoner` with `annotations`.
fn reasoner(annotations: &str) -> (common::Folder, Core) {
    project(&[(
        "main.ofn",
        &format!(
            "Ontology(<http://e/o>\nDeclaration(Class(:StatisticalReasoner))\n{annotations}\n)"
        ),
    )])
}

#[test]
fn the_description_becomes_a_comment_and_the_name_a_label_in_one_undo_step() {
    let (folder, core) = reasoner(&format!(
        "AnnotationAssertion(rdfs:label :StatisticalReasoner \"{DESCRIPTION}\"@en)"
    ));
    let before = text(&folder, "main.ofn");
    let told = problem(&core, MISUSED);
    let both = |message: &api::Message| {
        [api::Language::English, api::Language::German]
            .map(|language| message.plain(language, |path| path.to_string()))
    };
    assert_eq!(
        both(&told.message),
        [
            format!("The only label “{DESCRIPTION}” reads like a description"),
            format!("Das einzige Label „{DESCRIPTION}“ liest sich wie eine Beschreibung"),
        ]
    );
    assert_eq!(told.fixes.len(), 1, "{:#?}", told.fixes);
    let (fix, preview) = previewed(&core, &told, COMBINED);
    assert_eq!(
        both(&fix.title),
        [
            COMBINED.to_owned(),
            "„A program that infers…“ zum Kommentar machen und „Statistical reasoner“@en als Label setzen"
                .to_owned(),
        ]
    );
    assert!(preview.confirm, "both changes are shown first");
    assert_eq!((preview.added.len(), preview.removed.len()), (2, 1));
    assert!(preview.warnings.is_empty(), "{:?}", preview.warnings);
    assert_eq!(text(&folder, "main.ofn"), before);
    core.apply_quick_fix(&told.id, &fix.key, None, &preview.key)
        .expect("apply");
    let after = [
        format!("AnnotationAssertion(rdfs:comment :StatisticalReasoner \"{DESCRIPTION}\"@en)"),
        "AnnotationAssertion(rdfs:label :StatisticalReasoner \"Statistical reasoner\"@en)"
            .to_owned(),
    ];
    let changed = || {
        save_all(&core);
        let text = text(&folder, "main.ofn");
        assert_eq!(text.matches("AnnotationAssertion").count(), 2, "{text}");
        assert!(after.iter().all(|line| text.contains(line)), "{text}");
        assert!(!has_rule(&core, MISUSED));
    };
    changed();
    core.undo().expect("undo");
    save_all(&core);
    assert_eq!(text(&folder, "main.ofn"), before, "one step undoes both");
    core.redo().expect("redo");
    changed();
}

#[test]
fn language_and_annotations_go_with_the_text() {
    use model::Format;
    let long = "Cuts \\\"metal\\\" & <wood>.\n\nFräst 𝔐etall, wie es im Handbuch steht.";
    let body = format!(
        "Prefix(dc:=<http://purl.org/dc/elements/1.1/>)\nOntology(<http://e/o>\n\
         Declaration(AnnotationProperty(dc:source))\nDeclaration(AnnotationProperty(dc:date))\n\
         Declaration(Class(:MillingMachine))\nDeclaration(ObjectProperty(:turnedBy))\nDeclaration(NamedIndividual(:oldSaw))\n\
         AnnotationAssertion(Annotation(Annotation(rdfs:comment \"nested\"@de) dc:source \"handbook\"@en) \
         Annotation(dc:date \"2026\"^^xsd:gYear) rdfs:label :MillingMachine \"{long}\"@en-GB)\n\
         AnnotationAssertion(rdfs:label :turnedBy \"{long}\")\n\
         AnnotationAssertion(Annotation(dc:source :turnedBy) rdfs:label :oldSaw \"{long}\"^^:words)\n)"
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
        assert_eq!(before.len(), 3, "{file}: {before:#?}");
        // The comments have all that the labels had; a new label has the language or datatype, and no annotations.
        let mut expected = with_comment(&before, "Handbuch");
        for (component, _) in &before {
            let name = ["MillingMachine", "turnedBy", "oldSaw"]
                .into_iter()
                .find(|name| component.contains(&format!("http://e/{name}")))
                .unwrap_or_else(|| panic!("{component}"));
            let label = match name {
                "MillingMachine" => "Milling machine",
                "turnedBy" => "turned by",
                _ => "old saw",
            };
            let start = component.find("literal: \"").expect("a literal") + "literal: \"".len();
            let end = start + component[start..].find("steht.").expect("its end") + "steht.".len();
            let label = format!("{}{label}{}", &component[..start], &component[end..]);
            expected.push((label, Vec::new()));
        }
        expected.sort();
        for _ in 0..3 {
            assert!(apply(&core, MISUSED, " a Comment and Set Label "), "{file}");
        }
        assert!(!has_rule(&core, MISUSED), "{file}");
        save_all(&core);
        assert_eq!(read_anew(&folder, file), expected, "{file}");
        for _ in 0..3 {
            core.undo().unwrap_or_else(|e| panic!("{file} undo: {e}"));
        }
        save_all(&core);
        assert_eq!(read_anew(&folder, file), before, "{file} after undo");
    }
}

/// The comment that says the same already gets the annotations of the label; one with others stays beside it.
#[test]
fn a_description_that_is_a_comment_already_becomes_one_with_it() {
    for (theirs, comments) in [
        ("", &[&["http://e/a"][..]][..]),
        ("Annotation(rdfs:seeAlso :a) ", &[&["http://e/a"]]),
        (
            "Annotation(rdfs:seeAlso :b) ",
            &[&["http://e/a"], &["http://e/b"]],
        ),
    ] {
        let (_folder, core) = reasoner(&format!(
            "AnnotationAssertion(Annotation(rdfs:seeAlso :a) rdfs:label :StatisticalReasoner \"{DESCRIPTION}\"@en)\n\
             AnnotationAssertion({theirs}rdfs:comment :StatisticalReasoner \"{DESCRIPTION}\"@en)"
        ));
        let all = || {
            let snapshot = core.snapshots().latest();
            axioms(&snapshot, "main.ofn", ComponentKind::AnnotationAssertion)
        };
        let before = all();
        assert!(apply(&core, MISUSED, COMBINED), "{theirs}");
        let after = all();
        let (labels, said): (Vec<_>, Vec<_>) = after
            .iter()
            .partition(|(axiom, _)| axiom.contains("rdf-schema#label"));
        assert_eq!(labels.len(), 1, "{after:#?}");
        assert!(labels[0].0.contains("Statistical reasoner") && labels[0].1.is_empty());
        assert_eq!(said.len(), comments.len(), "{theirs}: {after:#?}");
        for ((_, notes), expected) in said.iter().zip(comments) {
            assert_eq!(notes.len(), expected.len(), "{theirs}: {after:#?}");
            assert!(notes.iter().zip(*expected).all(|(a, b)| a.contains(b)));
        }
        core.undo().expect("undo");
        assert_eq!(all(), before);
    }
}

/// Without words in the name there is no label to set, and the description stays the only one.
#[test]
fn an_opaque_iri_offers_no_label() {
    for name in [
        "<http://e/GO_0008150>",
        "<http://e/P31>",
        "<http://e/o/>",
        "<urn:reasoner>",
    ] {
        let (_folder, core) = project(&[(
            "main.ofn",
            &format!(
                "Ontology(<http://e/o>\nDeclaration(Class({name}))\nAnnotationAssertion(rdfs:label {name} \"{DESCRIPTION}\"@en)\n)"
            ),
        )]);
        let fixes = problem(&core, MISUSED).fixes;
        assert_eq!(fixes.len(), 1, "{name}: {fixes:#?}");
        assert!(
            matches!(fixes[0].kind, api::QuickFixKind::Navigate { .. }),
            "{name}: {fixes:#?}"
        );
    }
}

/// With comments counted as labels, the comment would be a label like the one it was.
#[test]
fn a_description_stays_where_comments_count_as_labels() {
    let (folder, _) = reasoner(&format!(
        "AnnotationAssertion(rdfs:label :StatisticalReasoner \"{DESCRIPTION}\"@en)"
    ));
    std::fs::create_dir_all(folder.path.join(".noesis")).expect("folder");
    std::fs::write(
        folder.path.join(".noesis/settings.toml"),
        "[rendering]\nnames = [\"rdfs:label@*\", \"<http://www.w3.org/2000/01/rdf-schema#comment>@*\", \"fragment\"]\n",
    )
    .expect("settings");
    let core = Core::new().expect("core");
    let options = OpenOptions {
        offline: true,
        cache: Some(folder.path.join("cache")),
        ..OpenOptions::default()
    };
    core.open_project(&folder.path, &options).expect("open");
    let fixes = problem(&core, MISUSED).fixes;
    assert!(
        matches!(&fixes[..], [fix] if matches!(fix.kind, api::QuickFixKind::Navigate { .. })),
        "{fixes:#?}"
    );
}

/// The class `:StatisticalReasoner` with the annotations `ours`, and `theirs` in a library outside the project.
fn with_library(ours: &str, theirs: &str) -> (common::Folder, Core) {
    let folder = common::folder();
    let root = folder.path.join("project");
    std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("folder: {e}"));
    let class = "Declaration(Class(:StatisticalReasoner))";
    std::fs::write(
        folder.path.join("library.ofn"),
        format!("{PREFIXES}Ontology(<http://e/library>\n{class}\n{theirs}\n)"),
    )
    .unwrap_or_else(|e| panic!("library: {e}"));
    std::fs::write(
        root.join("main.ofn"),
        format!("{PREFIXES}Ontology(<http://e/o>\nImport(<http://e/library>)\n{class}\n{ours}\n)"),
    )
    .unwrap_or_else(|e| panic!("main: {e}"));
    std::fs::write(
        root.join("catalog-v001.xml"),
        "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<uri name=\"http://e/library\" uri=\"../library.ofn\"/>\n</catalog>",
    )
    .unwrap_or_else(|e| panic!("catalog: {e}"));
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(folder.path.join("cache")),
        ..OpenOptions::default()
    };
    core.open_project(&root, &options)
        .unwrap_or_else(|e| panic!("open: {e}"));
    core.wait_for_sources()
        .unwrap_or_else(|e| panic!("sources: {e}"));
    (folder, core)
}

#[test]
fn a_read_only_label_is_not_changed() {
    let label =
        format!("AnnotationAssertion(rdfs:label :StatisticalReasoner \"{DESCRIPTION}\"@en)");
    let (_folder, core) = with_library("", &label);
    let fixes = problem(&core, MISUSED).fixes;
    assert!(
        matches!(&fixes[..], [fix] if matches!(fix.kind, api::QuickFixKind::Navigate { .. })),
        "{fixes:#?}"
    );
}

#[test]
fn a_label_changed_after_the_preview_is_not_overwritten() {
    let (_folder, core) = reasoner(&format!(
        "AnnotationAssertion(rdfs:label :StatisticalReasoner \"{DESCRIPTION}\"@en)"
    ));
    let told = problem(&core, MISUSED);
    let (fix, preview) = previewed(&core, &told, COMBINED);
    let edit = |value: &str| {
        let snapshot = core.snapshots().latest();
        let document = snapshot.documents().next().expect("document");
        let key = document
            .store()
            .by_kind(ComponentKind::AnnotationAssertion)
            .next()
            .expect("the label");
        core.edit_field(api::edit::FieldEditDto {
            target: api::edit::FieldTarget::Row {
                id: model::AxiomId {
                    doc: document.id(),
                    key,
                }
                .into(),
                annotation: None,
                subject: None,
            },
            value: api::edit::FieldValueDto::Annotation {
                property: Some("rdfs:label".to_owned()),
                value: Some(value.to_owned()),
                value_type: Some(api::view::ValueTypeDto::Language {
                    tag: "en".to_owned(),
                }),
            },
            expected: snapshot.revision().into(),
        })
        .expect("edit");
    };
    // Another description, one that begins alike, and a name: then there is no such problem any more.
    for value in [
        "A program that infers statements from data by guessing.",
        "reasoner",
    ] {
        edit(value);
        let all = || {
            let snapshot = core.snapshots().latest();
            axioms(&snapshot, "main.ofn", ComponentKind::AnnotationAssertion)
        };
        let before = all();
        let applied = core.apply_quick_fix(&told.id, &fix.key, None, &preview.key);
        assert!(
            matches!(applied, Err(api::ApiError::PreviewChanged)),
            "{value}: {applied:?}"
        );
        assert_eq!(all(), before, "{value}");
        assert!(before.len() == 1 && before[0].0.contains(value));
    }
}

/// A comment that says something by now is not removed as the empty one it was in the preview.
#[test]
fn a_comment_filled_after_the_preview_stays() {
    for filled in [
        "reasoner",
        "What an analyst starts to have statements inferred from data.",
    ] {
        let (_folder, core) = reasoner(&format!(
            "AnnotationAssertion(rdfs:label :StatisticalReasoner \"{DESCRIPTION}\"@en)\n\
             AnnotationAssertion(rdfs:comment :StatisticalReasoner \"\"@en)"
        ));
        let told = problem(&core, MISUSED);
        let (fix, preview) = previewed(&core, &told, COMBINED);
        assert_eq!(preview.removed.len(), 2, "{preview:#?}");
        let snapshot = core.snapshots().latest();
        let document = snapshot.documents().next().expect("document");
        let (key, _) = (document.store().iter())
            .find(|(_, comp)| format!("{comp:?}").contains(&format!("{RDFS}comment")))
            .expect("the comment");
        core.edit_field(api::edit::FieldEditDto {
            target: api::edit::FieldTarget::Row {
                id: model::AxiomId {
                    doc: document.id(),
                    key,
                }
                .into(),
                annotation: None,
                subject: None,
            },
            value: api::edit::FieldValueDto::Annotation {
                property: Some("rdfs:comment".to_owned()),
                value: Some(filled.to_owned()),
                value_type: Some(api::view::ValueTypeDto::Language {
                    tag: "en".to_owned(),
                }),
            },
            expected: snapshot.revision().into(),
        })
        .expect("edit");
        let all = || {
            let snapshot = core.snapshots().latest();
            axioms(&snapshot, "main.ofn", ComponentKind::AnnotationAssertion)
        };
        let before = all();
        let applied = core.apply_quick_fix(&told.id, &fix.key, None, &preview.key);
        assert!(
            matches!(applied, Err(api::ApiError::PreviewChanged)),
            "{filled}: {applied:?}"
        );
        assert_eq!(all(), before, "{filled}");
        assert!(before.iter().any(|(axiom, _)| axiom.contains(filled)));
    }
}

const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";

/// The title in English of the fix that makes the only label of `<http://e/{name}>`, a description, a comment; `None`
/// without it.
fn renaming(core: &Core, name: &str) -> Option<String> {
    let found = core.check().unwrap_or_else(|e| panic!("check: {e}"));
    let snapshot = core.snapshots().latest();
    let of_name = |axiom: Option<model::AxiomId>| {
        axiom
            .and_then(|id| snapshot.component(id))
            .is_some_and(|c| format!("{:?}", c.component).contains(&format!("\"http://e/{name}\"")))
    };
    let told = (found.diagnostics.iter())
        .find(|d| d.rule == MISUSED && d.locations.iter().any(|l| of_name(l.axiom)))
        .unwrap_or_else(|| panic!("no problem of {name}: {:#?}", found.diagnostics));
    (told.fixes.iter())
        .map(|fix| fix.title.english())
        .find(|title| title.contains("a Comment and Set Label"))
}

/// A core with a class for each of `names`, whose only label describes, with `annotation` for the value's tag or type.
fn described(names: &[&str], tag: &str) -> (common::Folder, Core) {
    let body: String = (names.iter())
        .map(|name| {
            format!(
                "Declaration(Class(<http://e/{name}>))\n\
                 AnnotationAssertion(rdfs:label <http://e/{name}> \"{DESCRIPTION}\"{tag})\n"
            )
        })
        .collect();
    project(&[("main.ofn", &format!("Ontology(<http://e/o>\n{body})"))])
}

/// What identifies an entity in a database says nothing to a reader.
#[test]
fn an_identifier_in_an_iri_offers_no_label() {
    let names = [
        "CHEBI_15377",
        "CHEBI:15377",
        "CHEBI15377",
        "DOID_1234",
        "DOID_4",
        "NCIT_C12345",
        "MESH_D012345",
        "NCBITaxon_9606",
        "SNOMED-73211",
        "R8HzOPdGbRtDWfFqEmFjNjP",
        "RBGK9SqVtkMwHTLcrTHXm3h",
        "7f3a1c9e-aabb-4cde-8fab-cdefabcdefab",
        "OWLClass_7f3a1c9eaabb4cde8fabcdefabcdefab",
    ];
    let (_folder, core) = described(&names, "@en");
    for name in names {
        assert_eq!(renaming(&core, name), None, "{name}");
    }
}

#[test]
fn a_name_with_digits_offers_a_label() {
    let names = [
        ("Reactor4", "Reactor4"),
        ("Reactor_4", "Reactor 4"),
        ("Building_1204", "Building 1204"),
        ("Iso9001Process", "Iso9001 process"),
        ("ISO9001Process", "ISO9001 process"),
        ("Iso9001AndIso14001Audit", "Iso9001 and iso14001 audit"),
        ("H2O", "H2O"),
        ("H2OContent", "H2O content"),
        ("CO2", "CO2"),
        ("CO2Emission", "CO2 emission"),
        ("COVID-19", "COVID 19"),
        ("MP3Player", "MP3 player"),
        ("RS232ToUSBConverter2026", "RS232 to USB converter2026"),
        ("RDFToXMLAndJSONExporter", "RDF to XML and JSON exporter"),
        ("ReactorCoolantPumpSeal", "Reactor coolant pump seal"),
        ("accededFacade", "acceded facade"),
    ];
    let (_folder, core) = described(&names.map(|(name, _)| name), "@en");
    for (name, label) in names {
        let title = renaming(&core, name).unwrap_or_else(|| panic!("no label for {name}"));
        assert!(
            title.ends_with(&format!("Set Label “{label}”@en")),
            "{name}: {title}"
        );
    }
}

/// Escapes of an IRI are read as the characters they stand for, unless those are no text.
#[test]
fn a_label_made_of_an_iri_has_no_escapes() {
    let names = [
        ("Milling%20Machine", "Milling machine"),
        ("gro%C3%9Fe_Fr%c3%a4se", "große fräse"),
        ("Input%2FOutput", "Input/Output"),
        ("Half%25", "Half%"),
    ];
    let (_folder, core) = described(&names.map(|(name, _)| name), "@en");
    for (name, label) in names {
        let title = renaming(&core, name).unwrap_or_else(|| panic!("no label for {name}"));
        assert!(
            title.ends_with(&format!("Set Label “{label}”@en")),
            "{name}: {title}"
        );
    }
    let (_folder, core) = project(&[(
        "main.ofn",
        "Ontology(<http://e/o>\nDeclaration(Class(<http://e/Milling%20Machine>))\n)",
    )]);
    assert!(apply(
        &core,
        "annotation.missing-label",
        "Add Label “Milling machine”@en"
    ));
    let labels = axioms(
        &core.snapshots().latest(),
        "main.ofn",
        ComponentKind::AnnotationAssertion,
    );
    assert!(
        labels.len() == 1 && labels[0].0.contains("\"Milling machine\""),
        "{labels:#?}"
    );
}

/// Escapes that stand for no text, or are left after decoding, are nothing for a reader: no label is proposed.
#[test]
fn a_name_that_keeps_escapes_offers_no_label() {
    let names = [
        "Half%ffmade",
        "Bell%07sound",
        "Left%E2%80%AEright",
        "Left%E2%81%A6right",
        "Escaped%2520twice",
    ];
    let (_folder, core) = described(&names, "@en");
    for name in names {
        assert_eq!(renaming(&core, name), None, "{name}");
        let (_folder, core) = project(&[
            (
                "main.ofn",
                &format!(
                    "Ontology(<http://e/o>\nDeclaration(Class(<http://e/{name}>))\n\
                     Declaration(Class(:Mill))\nAnnotationAssertion(rdfs:label :Mill \"mill\"@en)\n\
                     AnnotationAssertion(rdfs:label <http://e/{name}> \"Mühle\"@de)\n)"
                ),
            ),
            (
                ".noesis/settings.toml",
                "[project]\nlanguages = [\"en\", \"de\"]\n",
            ),
        ]);
        let found = core.check().expect("check");
        let told = (found.diagnostics.iter())
            .find(|d| {
                d.rule == "label.missing-language" && d.message.english().contains(&name[..4])
            })
            .unwrap_or_else(|| panic!("{name}: {:#?}", found.diagnostics));
        // The value is asked for, without one to start from.
        assert!(
            told.fixes.iter().any(|fix| matches!(
                &fix.kind,
                api::QuickFixKind::Input { initial, .. } if initial.is_empty()
            )),
            "{name}: {:#?}",
            told.fixes
        );
        let (_folder, core) = project(&[(
            "main.ofn",
            &format!("Ontology(<http://e/o>\nDeclaration(Class(<http://e/{name}>))\n)"),
        )]);
        let fixes = problem(&core, "annotation.missing-label").fixes;
        assert!(
            (fixes.iter()).all(|fix| !fix.title.english().contains("Add Label")),
            "{name}: {fixes:#?}"
        );
    }
}

/// The title tells the language the label gets; German keeps its capitals.
#[test]
fn the_title_names_the_language_of_the_new_label() {
    for (tag, label) in [
        ("@en-GB", "“Alte säge”@en-GB"),
        ("@de", "“Alte Säge”@de"),
        ("@DE-at", "“Alte Säge”@DE-at"),
        ("", "“Alte säge”"),
        ("^^xsd:string", "“Alte säge”"),
    ] {
        let (_folder, core) = described(&["AlteSäge"], tag);
        let title = renaming(&core, "AlteSäge").expect("the fix");
        assert!(
            title.ends_with(&format!("Set Label {label}")),
            "{tag}: {title}"
        );
    }
}

/// An empty comment that cannot be changed does not keep the label from being fixed.
#[test]
fn an_empty_comment_of_a_library_stays() {
    let (_folder, core) = with_library(
        &format!("AnnotationAssertion(rdfs:label :StatisticalReasoner \"{DESCRIPTION}\"@en)"),
        "AnnotationAssertion(rdfs:comment :StatisticalReasoner \"\"@en)",
    );
    assert!(apply(&core, MISUSED, COMBINED));
    let snapshot = core.snapshots().latest();
    let theirs = axioms(&snapshot, "library.ofn", ComponentKind::AnnotationAssertion);
    assert_eq!(theirs.len(), 1, "{theirs:#?}");
    let ours = axioms(&snapshot, "main.ofn", ComponentKind::AnnotationAssertion);
    assert_eq!(ours.len(), 2, "{ours:#?}");
}

/// An empty comment goes with the fix, unless it has annotations.
#[test]
fn an_empty_comment_makes_way_for_the_description() {
    let said = |core: &Core| {
        axioms(
            &core.snapshots().latest(),
            "main.ofn",
            ComponentKind::AnnotationAssertion,
        )
    };
    for (comments, left) in [
        (
            "AnnotationAssertion(rdfs:comment :StatisticalReasoner \"\"@en)",
            0,
        ),
        (
            "AnnotationAssertion(rdfs:comment :StatisticalReasoner \"\"@en)\n\
             AnnotationAssertion(rdfs:comment :StatisticalReasoner \" \")",
            0,
        ),
        (
            "AnnotationAssertion(Annotation(rdfs:seeAlso :a) rdfs:comment :StatisticalReasoner \"\"@en)",
            1,
        ),
        // Of another language: nothing says that the description fills it.
        (
            "AnnotationAssertion(rdfs:comment :StatisticalReasoner \"\"@de)",
            1,
        ),
    ] {
        let (_folder, core) = reasoner(&format!(
            "AnnotationAssertion(Annotation(rdfs:seeAlso :b) rdfs:label :StatisticalReasoner \"{DESCRIPTION}\"@en)\n{comments}"
        ));
        let before = said(&core);
        let told = problem(&core, MISUSED);
        assert!(
            told.fixes
                .iter()
                .all(|f| !f.title.english().contains("Swap")),
            "{comments}: {:#?}",
            told.fixes
        );
        let (fix, preview) = previewed(&core, &told, COMBINED);
        assert!(preview.warnings.is_empty(), "{comments}: {preview:#?}");
        core.apply_quick_fix(&told.id, &fix.key, None, &preview.key)
            .expect("apply");
        let after = said(&core);
        assert_eq!(after.len(), 2 + left, "{comments}: {after:#?}");
        let described: Vec<_> = (after.iter())
            .filter(|(axiom, _)| axiom.contains(DESCRIPTION))
            .collect();
        assert_eq!(described.len(), 1, "{after:#?}");
        assert!(described[0].0.contains(&format!("{RDFS}comment")));
        assert!(described[0].1.len() == 1 && described[0].1[0].contains("http://e/b"));
        core.undo().expect("undo");
        assert_eq!(said(&core), before);
    }
}

/// Only an empty `rdfs:comment` goes that the description fills: one without a language or in that of the label, in the
/// file of the label.
#[test]
fn an_empty_value_that_the_description_does_not_fill_stays() {
    let skos = "<http://www.w3.org/2004/02/skos/core#definition>";
    for (tag, empty, goes) in [
        ("", "rdfs:comment :StatisticalReasoner \"\"", true),
        ("", "rdfs:comment :StatisticalReasoner \"\"@de", false),
        ("@en", "rdfs:comment :StatisticalReasoner \"\"@EN", true),
        ("@en", "rdfs:comment :StatisticalReasoner \"\"@en-GB", false),
        (
            "@en",
            &format!("{skos} :StatisticalReasoner \"\"@en"),
            false,
        ),
        ("@en", &format!("{skos} :StatisticalReasoner \"\""), false),
    ] {
        let label =
            format!("AnnotationAssertion(rdfs:label :StatisticalReasoner \"{DESCRIPTION}\"{tag})");
        let empty = format!("AnnotationAssertion({empty})");
        let class = "Declaration(Class(:StatisticalReasoner))";
        let one = format!("Ontology(<http://e/o>\n{class}\n{label}\n{empty}\n)");
        let mine = format!("Ontology(<http://e/o>\n{class}\n{label}\n)");
        let other = format!("Ontology(<http://e/p>\n{class}\n{empty}\n)");
        for (files, goes) in [
            (&[("main.ofn", one.as_str())][..], goes),
            (
                &[("main.ofn", mine.as_str()), ("other.ofn", other.as_str())],
                false,
            ),
        ] {
            let (_folder, core) = project(files);
            let count = || -> usize {
                let snapshot = core.snapshots().latest();
                (files.iter())
                    .map(|(file, _)| {
                        axioms(&snapshot, file, ComponentKind::AnnotationAssertion).len()
                    })
                    .sum()
            };
            assert_eq!(count(), 2);
            assert!(
                apply(&core, MISUSED, " a Comment and Set Label "),
                "{tag} {empty}"
            );
            // The comment and the label, and the empty value where it stays.
            let left = if goes { 2 } else { 3 };
            assert_eq!(count(), left, "{tag} {empty} in {} files", files.len());
        }
    }
}

/// Exchanging gives the comment the text of the label with its language, and the other way round; the annotations stay.
#[test]
fn a_label_and_a_comment_are_exchanged_with_their_languages() {
    let (_folder, core) = reasoner(&format!(
        "AnnotationAssertion(Annotation(rdfs:seeAlso :a) rdfs:label :StatisticalReasoner \"{DESCRIPTION}\"@en)\n\
         AnnotationAssertion(Annotation(rdfs:seeAlso :b) rdfs:comment :StatisticalReasoner \"reasoner\")\n\
         AnnotationAssertion(rdfs:comment :StatisticalReasoner \"\"@en)"
    ));
    let all = || {
        axioms(
            &core.snapshots().latest(),
            "main.ofn",
            ComponentKind::AnnotationAssertion,
        )
    };
    let before = all();
    assert!(apply(&core, MISUSED, "Swap Label and Comment"));
    let after = all();
    assert_eq!(after.len(), 3, "{after:#?}");
    let has = |property: &str, literal: &str, note: &str| {
        after.iter().any(|(axiom, notes)| {
            axiom.contains(&format!("{RDFS}{property}"))
                && axiom.contains(literal)
                && notes.len() == 1
                && notes[0].contains(note)
        })
    };
    assert!(
        has("label", "Simple { literal: \"reasoner\" }", "http://e/a"),
        "{after:#?}"
    );
    let text = format!("Language {{ literal: \"{DESCRIPTION}\", lang: \"en\" }}");
    assert!(has("comment", &text, "http://e/b"), "{after:#?}");
    core.undo().expect("undo");
    assert_eq!(all(), before);
}

#[test]
fn a_label_is_exchanged_with_no_empty_or_equal_comment() {
    for (label, comment) in [
        ("reasoner", ""),
        ("", "reasoner"),
        ("", ""),
        ("reasoner", "Reasoner"),
        ("reasoner", " reasoner "),
    ] {
        let (_folder, core) = reasoner(&format!(
            "AnnotationAssertion(rdfs:label :StatisticalReasoner \"{label}\"@en)\n\
             AnnotationAssertion(rdfs:comment :StatisticalReasoner \"{comment}\"@en)"
        ));
        let fixes = problem(&core, MISUSED).fixes;
        assert!(
            matches!(&fixes[..], [fix] if matches!(fix.kind, api::QuickFixKind::Navigate { .. })),
            "“{label}”, “{comment}”: {fixes:#?}"
        );
    }
}
