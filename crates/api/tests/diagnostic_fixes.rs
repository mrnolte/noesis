//! The offered local fixes preview, apply and undo to exactly the original model, texts and files.

mod common;

use api::InputKind;
use api::{Core, OpenOptions, QuickFixKind};
use camino::{Utf8Path, Utf8PathBuf};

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

/// What undo must bring back: the model, the text of every document and the files and folders of the project in `root`.
fn state(core: &Core, root: &Utf8Path) -> Vec<String> {
    let mut all = model(core);
    for doc in core.snapshots().latest().documents() {
        let source = core
            .view_source(doc.id())
            .unwrap_or_else(|e| panic!("source: {e}"));
        all.push(format!("{} reads\n{}", doc.path(), source.text));
    }
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in folder
            .read_dir_utf8()
            .unwrap_or_else(|e| panic!("{folder}: {e}"))
        {
            let path = entry
                .unwrap_or_else(|e| panic!("{folder}: {e}"))
                .into_path();
            if path.is_dir() {
                all.push(format!("{path} is a folder"));
                folders.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
                all.push(format!("{path} holds\n{}", bytes.escape_ascii()));
            }
        }
    }
    all.sort();
    all
}

/// The entries of the project's catalog, and of the one in `sub/`, that make the problem of a catalog `rule`.
fn catalogs(rule: &str) -> Option<(&'static str, Option<&'static str>)> {
    const WITH_NEXT: &str = "<uri name=\"http://e/o\" uri=\"main.ofn\"/>\n<nextCatalog catalog=\"sub/catalog-v001.xml\"/>\n";
    Some(match rule {
        "catalog.target-missing" => ("<uri name=\"http://e/gone\" uri=\"gone.ofn\"/>\n", None),
        "catalog.rewrite-target-missing" => (
            "<rewriteURI uriStartString=\"http://e/\" rewritePrefix=\"imports/obo/\"/>\n",
            None,
        ),
        "catalog.shadowed" => (
            WITH_NEXT,
            Some("<uri name=\"http://e/o\" uri=\"../main.ofn\"/>\n"),
        ),
        "project.catalog-conflict" => (
            WITH_NEXT,
            Some("<uri name=\"http://e/o\" uri=\"../other.ofn\"/>\n"),
        ),
        "project.catalog-duplicate" => (
            "<uri name=\"http://e/o\" uri=\"main.ofn\"/>\n<uri name=\"http://e/o\" uri=\"other.ofn\"/>\n",
            None,
        ),
        "project.catalog-repeated" => (
            "<uri name=\"http://e/o\" uri=\"main.ofn\"/>\n<uri name=\"http://e/o\" uri=\"main.ofn\"/>\n",
            None,
        ),
        "project.catalog-iri-mismatch" => {
            ("<uri name=\"http://e/wrong\" uri=\"main.ofn\"/>\n", None)
        }
        _ => return None,
    })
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
        "project.functional-annotation",
        "Ontology(<http://e/o> Annotation(rdfs:label \"One\"@en) Annotation(Annotation(rdfs:comment \"note\") rdfs:label \"One text that is much too long for the name of an ontology\"@en))",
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
        "owl.deprecated-usage",
        "Ontology(<http://e/o> Declaration(NamedIndividual(:i)) Declaration(DataProperty(:d)) Declaration(Datatype(:new)) Declaration(Datatype(:old)) AnnotationAssertion(owl:deprecated :old \"true\"^^xsd:boolean) AnnotationAssertion(<http://purl.org/dc/terms/isReplacedBy> :old :new) DataPropertyAssertion(:d :i \"5\"^^:old))",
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
        "owl.undeclared-entity",
        "Ontology(<http://e/o> Declaration(NamedIndividual(:i)) Declaration(DataProperty(:d)) Declaration(Datatype(:celsius)) DataPropertyAssertion(:d :i \"5\"^^:celcius))",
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
    (
        "project.duplicate-ontology-iri",
        "Ontology(<http://e/o> Declaration(Class(:A)))",
    ),
    (
        "import.unresolved",
        "Ontology(<http://e/o> Import(<http://e/nowhere>))",
    ),
    ("catalog.target-missing", "Ontology(<http://e/o>)"),
    ("catalog.rewrite-target-missing", "Ontology(<http://e/o>)"),
    ("catalog.shadowed", "Ontology(<http://e/o>)"),
    ("project.catalog-duplicate", "Ontology(<http://e/o>)"),
    ("project.catalog-repeated", "Ontology(<http://e/o>)"),
    ("project.catalog-conflict", "Ontology(<http://e/o>)"),
    ("project.catalog-iri-mismatch", "Ontology(<http://e/o>)"),
    ("project.target-unusable", "Ontology(<http://e/o>)"),
];

const NO_CHANGE: &str = "offers no change, at most a jump to the place";

/// The rules without a case above, and why.
const WITHOUT_CASE: &[(&str, &str)] = &[
    ("syntax.parse-error", NO_CHANGE),
    ("syntax.duplicate-statement", NO_CHANGE),
    (
        "catalog.no-local-copy",
        "needs a filled web cache; `diagnostics.rs` applies and undoes it, without a look at the files",
    ),
    (
        "project.unreadable",
        "needs a file the system cannot read; its fix excludes a file like that of `project.duplicate-ontology-iri`",
    ),
    ("project.profile-exceeded", NO_CHANGE),
    ("project.language-check-failed", NO_CHANGE),
    ("settings.invalid", NO_CHANGE),
    ("settings.unknown", NO_CHANGE),
    ("owl.profile-violation", NO_CHANGE),
    (
        "command.invalid",
        "a refused change; `read_back.rs` applies and undoes what RDF reads instead",
    ),
    ("command.read-only", NO_CHANGE),
    ("command.conflict", NO_CHANGE),
    ("modeling.merged-concepts", NO_CHANGE),
    ("modeling.missing-disjointness", NO_CHANGE),
    ("modeling.miscellaneous-class", NO_CHANGE),
    ("modeling.naming-convention", NO_CHANGE),
    ("modeling.not-on-web", NO_CHANGE),
];

#[test]
fn every_rule_has_a_case_or_a_reason() {
    let known: Vec<&str> = analysis::RULES.iter().map(|rule| rule.id).collect();
    for rule in &known {
        let case = CASES.iter().any(|(id, _)| id == rule);
        let reason = WITHOUT_CASE.iter().any(|(id, _)| id == rule);
        assert!(
            case != reason,
            "{rule}: a case ({case}) or a reason for none ({reason})"
        );
    }
    for (rule, _) in CASES.iter().chain(WITHOUT_CASE) {
        assert!(known.contains(rule), "{rule} is no rule");
    }
}

/// Every fix of the problem in each of `cases` applies, changes something, and undo restores it.
fn quick_fixes_roundtrip(cases: &[(&str, &str)]) {
    for (rule, text) in cases {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e:?}"));
        // What does not belong to the project: the cache, the target of a mapping, and the trash into which undo of
        // a fix that writes a file deletes it.
        let beside = tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e:?}"));
        let outside = Utf8PathBuf::from_path_buf(beside.path().to_owned())
            .unwrap_or_else(|e| panic!("UTF-8: {e:?}"));
        let library = outside.join("library.ofn");
        std::fs::write(&library, "Ontology(<http://e/nowhere>)")
            .unwrap_or_else(|e| panic!("library: {e:?}"));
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
        if *rule == "project.duplicate-ontology-iri" {
            std::fs::write(
                root.join("other.ofn"),
                "Ontology(<http://e/o> Declaration(Class(<http://e/Other>)))",
            )
            .unwrap_or_else(|e| panic!("other ontology: {e:?}"));
        }
        if let Some((main, sub)) = catalogs(rule) {
            std::fs::write(root.join("other.ofn"), "Ontology(<http://e/other>)")
                .unwrap_or_else(|e| panic!("other ontology: {e:?}"));
            for (folder, entries) in [("", Some(main)), ("sub", sub)] {
                let Some(entries) = entries else { continue };
                let folder = root.join(folder);
                std::fs::create_dir_all(&folder).unwrap_or_else(|e| panic!("{folder}: {e:?}"));
                std::fs::write(
                    folder.join("catalog-v001.xml"),
                    format!("<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n{entries}</catalog>"),
                )
                .unwrap_or_else(|e| panic!("catalog: {e:?}"));
            }
        }
        if text.contains("Import(<http://lib/o>)") {
            std::fs::write(root.join("lib.ofn"), format!("{PREFIXES}Ontology(<http://lib/o> Import(<http://e/o>) Declaration(Class(<http://lib/o#Defined>)) AnnotationAssertion(rdfs:comment :A \"shared\"@en))")).unwrap_or_else(|e| panic!("library: {e:?}"));
        }
        let settings = match *rule {
            "label.missing-language" => Some("[project]\nlanguages = [\"en\", \"de\"]\n"),
            "project.target-unusable" => {
                Some("[[language.target]]\nfile = \"main.ofn\"\nontology = \"ALX\"\n")
            }
            _ => None,
        };
        if let Some(settings) = settings {
            std::fs::create_dir_all(root.join(".noesis"))
                .unwrap_or_else(|e| panic!("settings: {e:?}"));
            std::fs::write(root.join(".noesis/settings.toml"), settings)
                .unwrap_or_else(|e| panic!("settings: {e:?}"));
        }
        let core = Core::with(api::CoreOptions {
            trash: Some(std::sync::Arc::new(api::trash::FolderTrash::new(
                outside.join("trash"),
            ))),
            ..api::CoreOptions::default()
        })
        .unwrap_or_else(|e| panic!("core: {e:?}"));
        core.open_project(
            &root,
            &OpenOptions {
                offline: true,
                cache: Some(outside.join("cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("open: {e:?}"));
        core.wait_for_sources()
            .unwrap_or_else(|e| panic!("sources: {e:?}"));
        let problem = || {
            let found = core.check().unwrap_or_else(|e| panic!("check: {e:?}"));
            common::assert_own_names(&found.diagnostics);
            let problem = found.diagnostics.iter().find(|d| d.rule == *rule);
            problem
                .cloned()
                .unwrap_or_else(|| panic!("{rule}: {:#?}", found.diagnostics))
        };
        let diagnostic = problem();
        if *rule == "modeling.is-relationship" && text.contains("ObjectSomeValuesFrom") {
            assert!(diagnostic.fixes[0].title.english().contains("SubClassOf"));
        }
        let before = state(&core, &root);
        let undeclared = || {
            core.check()
                .unwrap_or_else(|e| panic!("check: {e:?}"))
                .diagnostics
                .into_iter()
                .filter(|problem| problem.rule == "owl.undeclared-entity")
                .map(|problem| problem.message.english())
                .collect::<std::collections::BTreeSet<_>>()
        };
        let known_warnings = undeclared();
        let mut count = 0;
        for (index, fix) in diagnostic.fixes.iter().enumerate() {
            let input = match &fix.kind {
                QuickFixKind::Navigate { .. } | QuickFixKind::AcceptReadBack { .. } => continue,
                QuickFixKind::Change { .. } => None,
                QuickFixKind::Input { input, initial, .. } => {
                    Some(if *rule == "project.duplicate-version-iri" {
                        "http://e/other/2.0"
                    } else if *rule == "project.duplicate-ontology-iri" {
                        "http://e/renamed"
                    } else if *input == InputKind::FilePath {
                        library.as_str()
                    } else if !initial.is_empty() {
                        initial.as_str()
                    } else if *input == InputKind::Text {
                        "Useful description"
                    } else {
                        "http://e/A"
                    })
                }
            };
            // Undo of a fix may load a document again, which then has another id: the problem is looked up anew.
            let now = problem();
            let key = now
                .fixes
                .get(index)
                .filter(|f| f.title == fix.title)
                .map(|f| &f.key)
                .unwrap_or_else(|| panic!("{rule} fix {index} is not offered again: {now:#?}"));
            let preview = core
                .preview_quick_fix(&now.id, key, input)
                .unwrap_or_else(|e| panic!("{rule} fix {index} preview: {e}"));
            core.apply_quick_fix(&now.id, key, input, &preview.key)
                .unwrap_or_else(|e| panic!("{rule} fix {index} apply: {e}"));
            let after = undeclared();
            assert!(
                after.is_subset(&known_warnings),
                "{rule} fix {index} introduced {:?}",
                after.difference(&known_warnings)
            );
            assert_ne!(
                state(&core, &root),
                before,
                "{rule} fix {index} had no effect"
            );
            core.undo()
                .unwrap_or_else(|e| panic!("{rule} fix {index} undo: {e}"));
            assert_eq!(
                state(&core, &root),
                before,
                "{rule} fix {index} undo left something changed"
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
            .find(|f| f.title.english() == title)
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
        .find(|(_, f)| f.title.english().contains("Ontology IRI"))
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

/// A project with an ontology and `settings`, opened, and its settings file.
fn with_settings(settings: &str) -> (tempfile::TempDir, Core, Utf8PathBuf) {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e:?}"));
    let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|e| panic!("UTF-8: {e:?}"));
    let file = root.join(".noesis/settings.toml");
    std::fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("settings: {e:?}"));
    std::fs::write(&file, settings).unwrap_or_else(|e| panic!("settings: {e:?}"));
    std::fs::write(root.join("main.ofn"), "Ontology(<http://e/o>)")
        .unwrap_or_else(|e| panic!("write: {e:?}"));
    let core = Core::new().unwrap_or_else(|e| panic!("core: {e:?}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(root.join(".cache")),
        ..OpenOptions::default()
    };
    core.open_project(&root, &options)
        .unwrap_or_else(|e| panic!("open: {e:?}"));
    core.wait_for_sources()
        .unwrap_or_else(|e| panic!("sources: {e:?}"));
    (dir, core, file)
}

fn unusable_targets(core: &Core) -> Vec<api::Diagnostic> {
    let mut found = core
        .check()
        .unwrap_or_else(|e| panic!("check: {e:?}"))
        .diagnostics;
    found.retain(|d| d.rule == "project.target-unusable");
    found
}

/// The fix takes the entry of its problem alone, also of a file the project does not have and one with nothing but
/// values that are no targets.
#[test]
fn remove_target_removes_the_entry_and_undoes() {
    const KEPT: &str = "[[language.target]]\nfile = \"main.ofn\"\nontology = \"EL\" # ours\n";
    for gone in ["ontology = \"EL\"", "ontology = 5"] {
        let settings =
            format!("version = 1\n\n{KEPT}\n[[language.target]]\nfile = \"gone.ofn\"\n{gone}\n");
        let (_dir, core, file) = with_settings(&settings);
        let read = || std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}"));
        let found = unusable_targets(&core);
        assert_eq!(found.len(), 1, "{found:#?}");
        let fix = &found[0].fixes[0];
        assert_eq!(fix.title.english(), "Remove Target");
        let preview = core
            .preview_quick_fix(&found[0].id, &fix.key, None)
            .unwrap_or_else(|e| panic!("{e}"));
        core.apply_quick_fix(&found[0].id, &fix.key, None, &preview.key)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(read(), format!("version = 1\n\n{KEPT}"));
        assert!(unusable_targets(&core).is_empty());
        core.undo().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(read(), settings);
        assert_eq!(unusable_targets(&core).len(), 1);
    }
}

#[test]
fn the_preview_shows_the_side_that_was_valid() {
    let entry = [
        "[[language.target]]",
        "file = \"main.ofn\"",
        "ontology = \"ALX\"",
        "closure = \"EL\"",
    ];
    let (_dir, core, _file) = with_settings(&format!("version = 1\n{}\n", entry.join("\n")));
    let found = unusable_targets(&core);
    let preview = core
        .preview_quick_fix(&found[0].id, &found[0].fixes[0].key, None)
        .unwrap_or_else(|e| panic!("{e}"));
    let removed: Vec<&str> = preview
        .removed
        .iter()
        .flat_map(|row| &row.tokens)
        .filter_map(|token| match token {
            api::view::TokenDto::Keyword { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(removed, entry);
    assert!(preview.confirm && preview.added.is_empty());
}
