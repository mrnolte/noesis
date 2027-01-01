//! Rule examples, import boundaries, and prioritized builds.

mod common;

use analysis::{FindingKind, Target, ids};
use common::{fixture, of};

fn single(text: &str) -> analysis::Analysis {
    fixture(&[(true, text)]).analysis()
}

#[test]
fn meta_version_mismatch_and_no_language_on_identifiers() {
    let analysis = single(
        "Prefix(vann:=<http://purl.org/vocab/vann/>)\n\
         Ontology(<http://e/o> <http://e/o/2.3.0>\n\
         Annotation(owl:versionInfo \"2.2.1\")\n\
         Annotation(vann:preferredNamespacePrefix \"mfg\")\n\
         Annotation(rdfs:comment \"No language\")\n\
         Annotation(rdfs:label \"With language\"@en)\n\
         Annotation(dcterms:license <https://creativecommons.org/licenses/by/4.0/>))",
    );
    let mismatch = of(&analysis, ids::META_VERSION_MISMATCH);
    assert_eq!(mismatch.len(), 1);
    assert!(matches!(
        &mismatch[0].kind,
        FindingKind::VersionMismatch { version, info, .. } if version == "2.3.0" && info == "2.2.1"
    ));
    let no_language = of(&analysis, ids::LITERAL_NO_LANGUAGE);
    assert_eq!(no_language.len(), 1, "{no_language:#?}");
    assert!(
        matches!(&no_language[0].targets[0], Target::Literal { text, .. } if &**text == "No language")
    );
    assert!(of(&analysis, ids::META_NO_LICENSE).is_empty());

    let fine =
        single("Ontology(<http://e/o> <http://e/o/2.3.0>\nAnnotation(owl:versionInfo \"2.3.0\"))");
    assert!(of(&fine, ids::META_VERSION_MISMATCH).is_empty());
    assert_eq!(of(&fine, ids::META_NO_LICENSE).len(), 1);
}

#[test]
fn literal_no_language_follows_sub_properties() {
    let analysis = single(
        "Ontology(<http://e/o>\nDeclaration(AnnotationProperty(:myComment))\n\
         SubAnnotationPropertyOf(:myComment rdfs:comment)\n\
         Declaration(Class(:A))\nAnnotationAssertion(:myComment :A \"text\"))",
    );
    assert_eq!(of(&analysis, ids::LITERAL_NO_LANGUAGE).len(), 1);
}

#[test]
fn import_unused_and_used() {
    let f = fixture(&[
        (
            true,
            "Ontology(<http://e/o>\nImport(<http://e/lib>)\nImport(<http://e/other>)\n\
             Declaration(Class(:A))\nSubClassOf(:A <http://e/lib#B>))",
        ),
        (
            false,
            "Ontology(<http://e/lib>\nDeclaration(Class(<http://e/lib#B>)))",
        ),
        (
            false,
            "Ontology(<http://e/other>\nDeclaration(Class(<http://e/other#C>)))",
        ),
    ]);
    let analysis = f.analysis();
    let unused = of(&analysis, ids::IMPORT_UNUSED);
    assert_eq!(unused.len(), 1, "{unused:#?}");
    assert!(
        matches!(&unused[0].kind, FindingKind::UnusedImport { import, .. } if import == "http://e/other")
    );
}

#[test]
fn prefixes_unused_duplicate_and_unresolved() {
    let analysis = single(
        "Prefix(prov:=<http://www.w3.org/ns/prov#>)\nPrefix(schema:=<https://schema.org/>)\n\
         Prefix(sdo:=<https://schema.org/>)\nPrefix(qa:=<https://w3id.org/acme/qa#>)\n\
         Ontology(<http://e/o>\nImport(<https://w3id.org/acme/qa/1.4.0>)\n\
         Declaration(Class(:A))\nDeclaration(Class(qa:Q))\n\
         Declaration(AnnotationProperty(schema:manufacturer))\n\
         AnnotationAssertion(schema:manufacturer :A \"x\"@en))",
    );
    let unused: Vec<String> = of(&analysis, ids::PREFIX_UNUSED)
        .iter()
        .map(|f| match &f.kind {
            FindingKind::UnusedPrefix { name, .. } => name.clone(),
            _ => String::new(),
        })
        .collect();
    assert!(unused.contains(&"prov".to_owned()), "{unused:?}");
    assert!(!unused.contains(&"schema".to_owned()));
    assert!(
        !unused.contains(&"rdfs".to_owned()),
        "built-in prefixes are used by the syntax"
    );
    let duplicate = of(&analysis, ids::PREFIX_DUPLICATE_NAMESPACE);
    assert_eq!(duplicate.len(), 1);
    assert!(
        matches!(&duplicate[0].kind, FindingKind::DuplicateNamespace { name, other, .. } if name == "sdo" && other == "schema")
    );
    let unresolved = of(&analysis, ids::PREFIX_FROM_UNRESOLVED_IMPORT);
    assert_eq!(unresolved.len(), 1);
    assert!(
        matches!(&unresolved[0].kind, FindingKind::PrefixOfUnresolvedImport { name, .. } if name == "qa")
    );
}

/// The prefixes a fix removes at once are those reported, so an allowed empty prefix stays. Another prefix of its
/// namespace is reported all the same.
#[test]
fn an_allowed_empty_prefix_is_neither_reported_nor_removed() {
    let f = fixture(&[(
        true,
        "Prefix(same:=<http://e/>)\nPrefix(prov:=<http://www.w3.org/ns/prov#>)\nOntology(<http://other/o>)",
    )]);
    let mut analysis = f.analysis();
    for (allowed, expected) in [
        (false, &["", "dcterms", "prov", "same"][..]),
        (true, &["dcterms", "prov", "same"]),
        (false, &["", "dcterms", "prov", "same"]),
    ] {
        // As when the setting changes: only the context is another one.
        let mut context = f.context();
        context.unused_empty_prefix = allowed;
        analysis.reconcile(context, &f.snapshot(), &f.snapshot());
        let mut reported = Vec::new();
        for finding in of(&analysis, ids::PREFIX_UNUSED) {
            let FindingKind::UnusedPrefix { name, unused, .. } = &finding.kind else {
                panic!("{finding:?}")
            };
            assert_eq!(unused, expected, "allowed: {allowed}");
            reported.push(name.clone());
        }
        reported.sort();
        assert_eq!(reported, expected, "allowed: {allowed}");
    }
}

#[test]
fn owl_undeclared_entity_with_similar_name() {
    let analysis = single(
        "Ontology(<http://e/o>\nDeclaration(Class(:Machine))\nDeclaration(Class(:ToolCondition))\n\
         Declaration(ObjectProperty(:hasCondition))\n\
         SubClassOf(ObjectIntersectionOf(:Machine ObjectSomeValuesFrom(:hasCondition :ToolWear)) :Machine))",
    );
    let undeclared = of(&analysis, ids::OWL_UNDECLARED_ENTITY);
    assert_eq!(undeclared.len(), 1, "{undeclared:#?}");
    match &undeclared[0].kind {
        FindingKind::Undeclared { iri, similar, .. } => {
            assert_eq!(&**iri, "http://e/ToolWear");
            assert_eq!(
                similar.first().map(|i| &**i),
                Some("http://e/ToolCondition")
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(
        matches!(&undeclared[0].targets[0], Target::Component { iri: Some(i), .. } if &**i == "http://e/ToolWear")
    );
    // Declared in an import: no finding.
    let f = fixture(&[
        (
            true,
            "Ontology(<http://e/o>\nImport(<http://e/lib>)\nSubClassOf(:A :B)\nDeclaration(Class(:A)))",
        ),
        (false, "Ontology(<http://e/lib>\nDeclaration(Class(:B)))"),
    ]);
    assert!(of(&f.analysis(), ids::OWL_UNDECLARED_ENTITY).is_empty());
}

#[test]
fn owl_deprecated_usage_with_replacement() {
    let analysis = single(
        "Ontology(<http://e/o>\nDeclaration(Class(:Old))\nDeclaration(Class(:New))\nDeclaration(Class(:C))\n\
         AnnotationAssertion(owl:deprecated :Old \"true\"^^xsd:boolean)\n\
         AnnotationAssertion(dcterms:isReplacedBy :Old :New)\n\
         SubClassOf(:Old :C)\nSubClassOf(:C ObjectSomeValuesFrom(:p :Old))\nDeclaration(ObjectProperty(:p)))",
    );
    let deprecated = of(&analysis, ids::OWL_DEPRECATED_USAGE);
    assert_eq!(deprecated.len(), 1);
    assert_eq!(
        deprecated[0].targets.len(),
        1,
        "only the axiom that uses it, not the one that describes it"
    );
    assert!(
        matches!(&deprecated[0].kind, FindingKind::Deprecated { replacement: Some(r), .. } if &**r == "http://e/New")
    );
}

#[test]
fn owl_undeclared_datatype_of_a_literal() {
    let body = "Declaration(NamedIndividual(:i))\nDeclaration(DataProperty(:d))\n\
                Declaration(Datatype(:celsius))\n\
                DataPropertyAssertion(:d :i \"5\"^^:celcius)\n\
                DataPropertyAssertion(:d :i \"6\"^^:celsius)\n\
                DataPropertyAssertion(:d :i \"7\"^^xsd:integer)\n\
                AnnotationAssertion(Annotation(rdfs:comment \"x\"^^:celcius) rdfs:label :i \"i\"@en)";
    let analysis = single(&format!("Ontology(<http://e/o>\n{body})"));
    let undeclared = of(&analysis, ids::OWL_UNDECLARED_ENTITY);
    assert_eq!(undeclared.len(), 1, "{undeclared:#?}");
    assert_eq!(undeclared[0].targets.len(), 2, "{undeclared:#?}");
    assert!(
        matches!(
            &undeclared[0].kind,
            FindingKind::Undeclared { iri, kind: model::EntityKind::Datatype, similar, .. }
                if &**iri == "http://e/celcius"
                    && similar.first().map(|i| &**i) == Some("http://e/celsius")
        ),
        "{undeclared:#?}"
    );
    // Declared in an import: no finding.
    let f = fixture(&[
        (
            true,
            &format!("Ontology(<http://e/o>\nImport(<http://e/lib>)\n{body})"),
        ),
        (
            false,
            "Ontology(<http://e/lib>\nDeclaration(Datatype(:celcius)))",
        ),
    ]);
    assert!(of(&f.analysis(), ids::OWL_UNDECLARED_ENTITY).is_empty());
}

#[test]
fn owl_deprecated_datatype_of_a_literal() {
    let analysis = single(
        "Ontology(<http://e/o>\nDeclaration(Datatype(:old))\nDeclaration(DataProperty(:d))\n\
         Declaration(NamedIndividual(:i))\n\
         AnnotationAssertion(owl:deprecated :old \"true\"^^xsd:boolean)\n\
         DataPropertyAssertion(:d :i \"5\"^^:old))",
    );
    let deprecated = of(&analysis, ids::OWL_DEPRECATED_USAGE);
    assert_eq!(deprecated.len(), 1, "{deprecated:#?}");
    assert_eq!(deprecated[0].targets.len(), 1, "{deprecated:#?}");
}

#[test]
fn owl_punning() {
    let analysis = single(
        "Ontology(<http://e/o>\nDeclaration(Class(:A))\nDeclaration(NamedIndividual(:A))\nDeclaration(Class(:B)))",
    );
    assert_eq!(of(&analysis, ids::OWL_PUNNING).len(), 1);
}

#[test]
fn project_missing_ontology_iri() {
    assert_eq!(
        of(
            &single("Ontology(\nDeclaration(Class(:A)))"),
            ids::PROJECT_MISSING_ONTOLOGY_IRI
        )
        .len(),
        1
    );
    assert!(
        of(
            &single("Ontology(<http://e/o>)"),
            ids::PROJECT_MISSING_ONTOLOGY_IRI
        )
        .is_empty()
    );
}

#[test]
fn project_duplicate_and_functional_annotation() {
    let f = fixture(&[
        (
            true,
            "Ontology(<http://e/o>\nImport(<http://e/de>)\nDeclaration(Class(:A))\n\
             AnnotationAssertion(rdfs:label :A \"Machine\"@en)\nAnnotationAssertion(rdfs:label :A \"Engine\"@en)\n\
             AnnotationAssertion(rdfs:comment :A \"same\"@en))",
        ),
        (
            true,
            "Ontology(<http://e/de>\nAnnotationAssertion(rdfs:comment :A \"same\"@en))",
        ),
    ]);
    let analysis = f.analysis();
    assert_eq!(of(&analysis, ids::PROJECT_FUNCTIONAL_ANNOTATION).len(), 1);
    let duplicate = of(&analysis, ids::PROJECT_DUPLICATE_ANNOTATION);
    assert_eq!(duplicate.len(), 1, "{duplicate:#?}");
    assert_eq!(duplicate[0].targets.len(), 2, "shown at both places");
}

#[test]
fn modeling_entity_pitfalls() {
    let analysis = single(
        "Ontology(<http://e/o>\n\
         Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Class(:OtherThings))\n\
         Declaration(Class(:ProcessAndProduct))\nDeclaration(Class(:Lonely))\n\
         Declaration(ObjectProperty(:is))\nDeclaration(ObjectProperty(:p))\nDeclaration(ObjectProperty(:q))\n\
         Declaration(ObjectProperty(:sym))\nDeclaration(ObjectProperty(:self))\n\
         SubClassOf(:A :B)\nSubClassOf(:OtherThings :B)\nSubClassOf(:ProcessAndProduct :B)\n\
         ObjectPropertyDomain(:p :A)\nObjectPropertyDomain(:p :B)\nObjectPropertyRange(:p :B)\n\
         InverseObjectProperties(:p :q)\nObjectPropertyDomain(:q :A)\nObjectPropertyRange(:q :A)\n\
         SymmetricObjectProperty(:sym)\nObjectPropertyDomain(:sym :A)\nObjectPropertyRange(:sym :B)\n\
         InverseObjectProperties(:sym :q)\n\
         InverseObjectProperties(:self :self)\nObjectPropertyDomain(:is :A)\nObjectPropertyRange(:is :B)\n\
         SubClassOf(:A ObjectSomeValuesFrom(:self :A)))",
    );
    let entities = |rule: &str| -> Vec<String> {
        of(&analysis, rule)
            .iter()
            .flat_map(|f| match &f.kind {
                FindingKind::Entity { iri, .. } | FindingKind::MissingAnnotation { iri, .. } => {
                    vec![analysis::names::local_name(iri).to_owned()]
                }
                FindingKind::Entities { iris, .. } => iris
                    .iter()
                    .take(1)
                    .map(|i| analysis::names::local_name(i).to_owned())
                    .collect(),
                FindingKind::MultipleDomains { property, .. } => {
                    vec![analysis::names::local_name(property).to_owned()]
                }
                _ => Vec::new(),
            })
            .collect()
    };
    assert_eq!(entities(ids::MODELING_IS_RELATIONSHIP), vec!["is"]);
    assert_eq!(entities(ids::MODELING_UNCONNECTED), vec!["Lonely"]);
    assert_eq!(
        entities(ids::MODELING_MERGED_CONCEPTS),
        vec!["ProcessAndProduct"]
    );
    assert_eq!(
        entities(ids::MODELING_MISCELLANEOUS_CLASS),
        vec!["OtherThings"]
    );
    assert_eq!(entities(ids::MODELING_MULTIPLE_DOMAINS), vec!["p"]);
    assert!(entities(ids::MODELING_MISSING_DOMAIN_RANGE).contains(&"self".to_owned()));
    assert!(!entities(ids::MODELING_MISSING_DOMAIN_RANGE).contains(&"p".to_owned()));
    assert!(entities(ids::MODELING_MISSING_INVERSE).contains(&"is".to_owned()));
    assert!(!entities(ids::MODELING_MISSING_INVERSE).contains(&"p".to_owned()));
    assert!(!entities(ids::MODELING_MISSING_INVERSE).contains(&"sym".to_owned()));
    assert!(entities(ids::MODELING_WRONG_INVERSE).contains(&"p".to_owned()));
    assert_eq!(entities(ids::MODELING_INVERSE_OF_SYMMETRIC), vec!["sym"]);
    assert_eq!(entities(ids::MODELING_WRONG_SYMMETRIC), vec!["sym"]);
    assert_eq!(entities(ids::MODELING_SELF_INVERSE), vec!["self"]);
    assert!(entities(ids::ANNOTATION_MISSING_LABEL).contains(&"A".to_owned()));
    assert_eq!(of(&analysis, ids::MODELING_MISSING_DISJOINTNESS).len(), 1);
}

#[test]
fn modeling_cycle_recursion_synonyms_labels() {
    let analysis = single(
        "Ontology(<http://e/o>\n\
         Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Class(:C))\nDeclaration(Class(:Car))\n\
         Declaration(Class(:Automobile))\nDeclaration(ObjectProperty(:p))\n\
         SubClassOf(:A :B)\nSubClassOf(:B :C)\nSubClassOf(:C :A)\n\
         EquivalentClasses(:Car :Automobile)\n\
         EquivalentClasses(:A ObjectSomeValuesFrom(:p :A))\n\
         AnnotationAssertion(rdfs:label :B \"thing\"@en)\nAnnotationAssertion(rdfs:label :C \"Thing\"@en)\n\
         DisjointClasses(:Car :A))",
    );
    let cycles = of(&analysis, ids::MODELING_CLASS_CYCLE);
    assert_eq!(cycles.len(), 1, "{cycles:#?}");
    assert_eq!(cycles[0].targets.len(), 3, "every edge is a place");
    assert_eq!(of(&analysis, ids::MODELING_RECURSIVE_DEFINITION).len(), 1);
    assert_eq!(of(&analysis, ids::MODELING_SYNONYM_CLASSES).len(), 1);
    let same = of(&analysis, ids::MODELING_SAME_LABEL);
    assert_eq!(same.len(), 1);
    assert_eq!(same[0].targets.len(), 2, "shown at both classes");
    assert!(of(&analysis, ids::MODELING_MISSING_DISJOINTNESS).is_empty());
}

#[test]
fn modeling_naming_convention_hijacking_file_extension() {
    let f = fixture(&[
        (
            true,
            "Ontology(<http://e/o.owl>\nImport(<http://lib/o>)\n\
             Declaration(Class(:MachineTool))\nDeclaration(Class(:SensorUnit))\nDeclaration(Class(:Test_Rig))\n\
             SubClassOf(:MachineTool <http://lib/o#Undefined>))",
        ),
        (
            false,
            "Ontology(<http://lib/o>\nDeclaration(Class(<http://lib/o#Defined>)))",
        ),
    ]);
    let analysis = f.analysis();
    let naming = of(&analysis, ids::MODELING_NAMING_CONVENTION);
    assert_eq!(naming.len(), 1);
    assert!(
        matches!(&naming[0].kind, FindingKind::NamingConvention { majority: "CamelCase", iris } if iris.len() == 1)
    );
    assert_eq!(of(&analysis, ids::MODELING_NAMESPACE_HIJACKING).len(), 1);
    assert_eq!(of(&analysis, ids::MODELING_IRI_FILE_EXTENSION).len(), 1);
}

/// The IRI of an ontology may lie in its own namespace or in that of another: it is no term of theirs.
#[test]
fn importing_an_ontology_hijacks_no_namespace() {
    for import in ["http://lib/o/", "http://lib/o/1.0", "http://lib/o/part"] {
        let f = fixture(&[
            (
                true,
                &format!(
                    "Ontology(<http://e/o>\nImport(<{import}>)\nImport(<http://lib/o/>)\n\
                     Declaration(Class(:A))\nSubClassOf(:A <http://lib/o/Defined>))"
                ),
            ),
            (
                false,
                "Ontology(<http://lib/o/> <http://lib/o/1.0>\nDeclaration(Class(<http://lib/o/Defined>)))",
            ),
        ]);
        let analysis = f.analysis();
        assert!(
            of(&analysis, ids::MODELING_NAMESPACE_HIJACKING).is_empty(),
            "{import}"
        );
    }
}

/// Declared or used as a term as well, the IRI of an ontology is reported as any term.
#[test]
fn a_term_with_the_iri_of_an_ontology_hijacks_the_namespace() {
    for (body, count) in [
        ("Declaration(Class(<http://lib/o/Robot>))", 1),
        (
            "Declaration(Class(:A))\nSubClassOf(:A <http://lib/o/Robot>)",
            1,
        ),
        (
            "AnnotationAssertion(rdfs:label <http://lib/o/Robot> \"Robots\")",
            0,
        ),
    ] {
        let f = fixture(&[
            (
                true,
                &format!("Ontology(<http://lib/o/Robot>\nImport(<http://lib/o/>)\n{body})"),
            ),
            (
                false,
                "Ontology(<http://lib/o/>\nDeclaration(Class(<http://lib/o/Defined>)))",
            ),
        ]);
        let analysis = f.analysis();
        assert_eq!(
            of(&analysis, ids::MODELING_NAMESPACE_HIJACKING).len(),
            count,
            "{body}"
        );
    }
}

#[test]
fn imports_outside_the_project_are_not_checked() {
    let f = fixture(&[
        (
            true,
            "Ontology(<http://e/o>\nImport(<http://e/lib>)\nDeclaration(Class(:A))\nSubClassOf(:A :B))",
        ),
        (
            false,
            "Ontology(<http://e/lib>\nDeclaration(Class(:B))\nSubClassOf(:B :Undeclared))",
        ),
    ]);
    let analysis = f.analysis();
    assert!(of(&analysis, ids::OWL_UNDECLARED_ENTITY).is_empty());
    assert!(
        analysis
            .findings()
            .all(|f| f.targets.iter().all(|t| t.doc() == f_doc(&f.targets))),
        "targets stay in one document"
    );
}

fn f_doc(targets: &[Target]) -> model::DocId {
    targets[0].doc()
}

#[test]
fn import_cycle_and_self_import() {
    let f = fixture(&[
        (
            true,
            "Ontology(<http://e/a>\nImport(<http://e/b>)\nImport(<http://e/a>))",
        ),
        (true, "Ontology(<http://e/b>\nImport(<http://e/a>))"),
        (true, "Ontology(<http://e/c>\nImport(<http://e/a>))"),
    ]);
    let analysis = f.analysis();
    let cycles = of(&analysis, ids::PROJECT_IMPORT_CYCLE);
    // a → b → a (both edges) and a → a; c imports a but is not in a cycle.
    assert_eq!(cycles.len(), 3, "{cycles:#?}");
}

#[test]
fn duplicate_ontology_and_version_iri() {
    let f = fixture(&[
        (true, "Ontology(<http://e/a> <http://e/a/1.0>)"),
        (true, "Ontology(<http://e/a> <http://e/a/1.0>)"),
        (true, "Ontology(<http://e/b> <http://e/b/1.0>)"),
    ]);
    let analysis = f.analysis();
    assert_eq!(
        of(&analysis, ids::PROJECT_DUPLICATE_ONTOLOGY_IRI).len(),
        2,
        "one per file"
    );
    assert_eq!(of(&analysis, ids::PROJECT_DUPLICATE_VERSION_IRI).len(), 2);
}

#[test]
fn misused_annotation_is_independent_of_component_order() {
    for labels in [["A", "A much longer label"], ["A much longer label", "A"]] {
        let mut f = fixture(&[(true, "Ontology(<http://e/o> Declaration(Class(:A)))")]);
        let mut change = f.ws.change();
        let store = change
            .document_mut(f.docs[0])
            .expect("document")
            .store_mut();
        for (property, value) in labels
            .into_iter()
            .map(|s| ("http://www.w3.org/2000/01/rdf-schema#label", s))
            .chain([("http://www.w3.org/2000/01/rdf-schema#comment", "Note")])
        {
            let annotation = model::annotation::build(
                property,
                value,
                &model::annotation::ValueType::Language("en".into()),
            );
            let comp = model::annotation::assertion(&model::iri("http://e/A"), annotation);
            store
                .insert(std::sync::Arc::new(model::annotation::annotated(
                    comp,
                    model::Annotations::new(),
                )))
                .expect("insert");
        }
        change.commit();
        assert_eq!(of(&f.analysis(), ids::MODELING_MISUSED_ANNOTATION).len(), 1);
    }
}

/// How often the misuse of the annotations `annotations` of `:RelatedAgent`, declared as `kind`, is reported.
fn misused(kind: &str, annotations: &str) -> usize {
    let text =
        format!("Ontology(<http://e/o> Declaration({kind}(:RelatedAgent))\n{annotations}\n)");
    of(&single(&text), ids::MODELING_MISUSED_ANNOTATION).len()
}

const DESCRIPTION: &str = "Relates an agent to its preference quality.";

#[test]
fn a_single_label_that_describes_is_found() {
    let label = format!("AnnotationAssertion(rdfs:label :RelatedAgent \"{DESCRIPTION}\"@en)");
    for kind in [
        "Class",
        "ObjectProperty",
        "DataProperty",
        "AnnotationProperty",
        "Datatype",
        "NamedIndividual",
    ] {
        assert_eq!(misused(kind, &label), 1, "{kind}");
    }
    for label in [
        format!("AnnotationAssertion(rdfs:label :RelatedAgent \"  {DESCRIPTION}\n\")"),
        // Paragraphs are no name, however short.
        "AnnotationAssertion(rdfs:label :RelatedAgent \"Cuts metal.\n\nTurns.\"@en)".to_owned(),
        // Beside a longer comment, the same one, and a shorter one that describes too: exchanging would not help.
        format!(
            "{label} AnnotationAssertion(rdfs:comment :RelatedAgent \"It relates an agent to all that it prefers.\"@en)"
        ),
        format!("{label} AnnotationAssertion(rdfs:comment :RelatedAgent \"{DESCRIPTION}\"@en)"),
        format!(
            "{label} AnnotationAssertion(rdfs:comment :RelatedAgent \"Preference qualities.\n\nOf agents.\"@en)"
        ),
    ] {
        let text = format!("Ontology(<http://e/o> Declaration(Class(:RelatedAgent)) {label})");
        let analysis = single(&text);
        let found = of(&analysis, ids::MODELING_MISUSED_ANNOTATION);
        assert_eq!(found.len(), 1, "{label}");
        assert_eq!(found[0].targets.len(), 1, "only the label: {label}");
    }
    // Once for an entity of several kinds, and once where several ontologies of the project declare it.
    let text = format!(
        "Declaration(NamedIndividual(:RelatedAgent)) Declaration(Class(:RelatedAgent)) {label}"
    );
    let f = fixture(&[
        (true, &format!("Ontology(<http://e/a> {text})")),
        (
            true,
            "Ontology(<http://e/b> Import(<http://e/a>) Declaration(Class(:RelatedAgent)))",
        ),
    ]);
    assert_eq!(of(&f.analysis(), ids::MODELING_MISUSED_ANNOTATION).len(), 1);
    // Exchanged with a shorter comment it is told as before, and only so.
    let text = format!("{text} AnnotationAssertion(rdfs:comment :RelatedAgent \"related\"@en)");
    let analysis = single(&format!("Ontology(<http://e/a> {text})"));
    let found = of(&analysis, ids::MODELING_MISUSED_ANNOTATION);
    assert_eq!(found.len(), 1);
    assert!(matches!(
        found[0].kind,
        FindingKind::MisusedAnnotation { .. }
    ));
}

#[test]
fn a_long_name_is_no_description() {
    for name in [
        "Convention on International Trade in Endangered Species of Wild Fauna and Flora",
        "Consolidated Milling and Turning Machines of Ohio Inc.",
        "Related agent.",
        "the milling\n                                        machine\n\n",
    ] {
        let label = format!("AnnotationAssertion(rdfs:label :RelatedAgent \"{name}\"@en)");
        assert_eq!(misused("Class", &label), 0, "{name}");
    }
    // The name itself, spelled out, however it ends.
    let text = "Ontology(<http://e/o> Declaration(Class(:ThisClassIsForAllThatIsLeftOverInTheEnd))\n\
        AnnotationAssertion(rdfs:label :ThisClassIsForAllThatIsLeftOverInTheEnd \"This class is for all that is left over in the end.\"@en))";
    assert!(of(&single(text), ids::MODELING_MISUSED_ANNOTATION).is_empty());
}

#[test]
fn another_label_leaves_the_description_alone() {
    let label = format!("AnnotationAssertion(rdfs:label :RelatedAgent \"{DESCRIPTION}\"@en)");
    for other in [
        "rdfs:label :RelatedAgent \"related agent\"@en",
        "rdfs:label :RelatedAgent \"Agent mit Bezug\"@de",
        "rdfs:label :RelatedAgent \"RA\"",
        "<http://www.w3.org/2004/02/skos/core#prefLabel> :RelatedAgent \"related agent\"@en",
    ] {
        let both = format!("{label} AnnotationAssertion({other})");
        assert_eq!(misused("Class", &both), 0, "{other}");
    }
}

/// A question may be a title, and a short form at the end of one has its period too.
#[test]
fn a_question_or_a_short_form_at_the_end_is_no_description() {
    for name in [
        "What does an agent prefer to all of the others?",
        "代理人が他の全てのものよりも好むものは一体何であり、それは何故そうなのであろうか、誰が知っているのか？",
        "ما الذي يفضله الوكيل على جميع الوكلاء الآخرين في هذا؟",
        "Milling machines, turning machines, saws etc.",
        "Classification of living things by Woese et al.",
        "Unidentified plants of the genus Taraxacum sp.",
        "Unidentified plants of the genus Taraxacum spp.",
        "Taraxacum officinale, the plants of any other subsp.",
        "Taraxacum officinale, the plants of any other var.",
        "Fräsmaschinen, Drehmaschinen, Sägen, Bohrer usw.",
        "Fräsmaschinen und Drehmaschinen, Bohrmaschinen bzw.",
        "Handbook of all the milling machines of Ohio, vol.",
        "Handbook of all the milling machines of Ohio, No.",
        "Handbuch aller Fräsmaschinen der Stadt Ohio, Nr.",
    ] {
        let label = format!("AnnotationAssertion(rdfs:label :RelatedAgent \"{name}\"@en)");
        assert_eq!(misused("Class", &label), 0, "{name}");
    }
    for description in [
        "代理人が他の全てのものよりも好むものを表す性質であり、それは常に一つの代理人に関係しているものである！",
        "यह एक ऐसा गुण है जो किसी अभिकर्ता को उसकी पसंद से जोड़ता है।",
        // The word, not the short form of a number.
        "It tells whether an agent prefers anything, yes or no.",
        // The question comes with its answer, or in paragraphs.
        "What does an agent prefer? What it chooses first.",
        "What does an agent prefer?\n\nWhat does it choose?",
    ] {
        let label = format!("AnnotationAssertion(rdfs:label :RelatedAgent \"{description}\"@en)");
        assert_eq!(misused("Class", &label), 1, "{description}");
    }
}

/// Of the pairs of a label and a comment, the one whose exchange helps is told.
#[test]
fn the_pair_that_can_be_exchanged_is_told() {
    let text = |comments: &[&str]| {
        let comments: String = (comments.iter())
            .map(|c| format!("AnnotationAssertion(rdfs:comment :RelatedAgent \"{c}\"@en)\n"))
            .collect();
        format!(
            "Ontology(<http://e/o> Declaration(Class(:RelatedAgent))\n\
             AnnotationAssertion(rdfs:label :RelatedAgent \"{DESCRIPTION}\"@en)\n{comments})"
        )
    };
    let told = |comments: &[&str]| -> Vec<String> {
        let analysis = single(&text(comments));
        let found = of(&analysis, ids::MODELING_MISUSED_ANNOTATION);
        assert_eq!(found.len(), 1, "{comments:?}");
        (found[0].targets.iter())
            .map(|target| match target {
                analysis::Target::Literal { text, .. } => text.to_string(),
                other => panic!("{other:?}"),
            })
            .collect()
    };
    for others in [
        &["", "related"][..],
        &[DESCRIPTION, "related"],
        // Before the name, and it describes as well.
        &["An agent.\n\nIt prefers.", "related"],
    ] {
        assert_eq!(told(others), [DESCRIPTION, "related"], "{others:?}");
    }
    // Exchanged with nothing, nothing would name the entity.
    assert_eq!(told(&[""]), [DESCRIPTION]);
}

/// The settings may leave out a property that usually labels: with a value of it, the description is not the only label.
#[test]
fn a_label_of_a_property_that_names_nothing_is_another_label() {
    const LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";
    const PREF_LABEL: &str = "http://www.w3.org/2004/02/skos/core#prefLabel";
    for (counted, other) in [(LABEL, PREF_LABEL), (PREF_LABEL, LABEL)] {
        let mut f = fixture(&[(
            true,
            &format!(
                "Ontology(<http://e/o> Declaration(Class(:RelatedAgent))\n\
                 AnnotationAssertion(<{counted}> :RelatedAgent \"{DESCRIPTION}\"@en))"
            ),
        )]);
        let mut context = f.context();
        context.labels = analysis::names::LabelProperties::new(vec![counted.to_owned()]);
        let mut analysis = analysis::Analysis::new(context.clone(), &f.snapshot());
        let count = |a: &analysis::Analysis| of(a, ids::MODELING_MISUSED_ANNOTATION).len();
        assert_eq!(count(&analysis), 1, "{counted}");
        let named = || {
            let named = model::annotation::build(
                other,
                "related agent",
                &model::annotation::ValueType::Plain,
            );
            std::sync::Arc::new(model::annotation::annotated(
                model::annotation::assertion(&model::iri("http://e/RelatedAgent"), named),
                model::Annotations::new(),
            ))
        };
        let mut added = None;
        common::edit(&mut f, &mut analysis, |change, docs| {
            let store = change.document_mut(docs[0]).expect("document").store_mut();
            let key = store.insert(named()).expect("insert");
            let id = model::AxiomId { doc: docs[0], key };
            added = Some(id);
            (Vec::new(), vec![id])
        });
        assert_eq!(count(&analysis), 0, "{counted} beside {other}");
        let rebuilt = analysis::Analysis::new(context.clone(), &f.snapshot());
        assert_eq!(common::all(&analysis), common::all(&rebuilt));
        common::edit(&mut f, &mut analysis, |change, docs| {
            let id = added.expect("added");
            let store = change.document_mut(docs[0]).expect("document").store_mut();
            store.remove(id.key).expect("remove");
            (vec![id], Vec::new())
        });
        assert_eq!(count(&analysis), 1, "{counted} alone again");
    }
}

/// `%20` in an IRI is a space of the name.
#[test]
fn a_label_that_spells_an_escaped_name_is_no_description() {
    for (name, label) in [
        (
            "This%20class%20is%20for%20all%20that%20is%20left%20over%20here",
            "This class is for all that is left over here.",
        ),
        (
            "Ger%C3%A4te_die_%C3%BCbrig_bleiben_wenn_alles_andere_fertig_ist",
            "Geräte, die übrig bleiben, wenn alles andere fertig ist.",
        ),
    ] {
        let text = format!(
            "Ontology(<http://e/o> Declaration(Class(<http://e/{name}>))\n\
             AnnotationAssertion(rdfs:label <http://e/{name}> \"{label}\"@en))"
        );
        assert!(
            of(&single(&text), ids::MODELING_MISUSED_ANNOTATION).is_empty(),
            "{name}"
        );
        // Of another entity the same text describes.
        let label = format!("AnnotationAssertion(rdfs:label :RelatedAgent \"{label}\"@en)");
        assert_eq!(misused("Class", &label), 1, "{name}");
    }
}

#[test]
fn functional_labels_cover_untagged_values_and_ontology_headers() {
    for text in [
        "Ontology(<http://e/o> Declaration(Class(:A)) AnnotationAssertion(rdfs:label :A \"One\") AnnotationAssertion(rdfs:label :A \"Two\"))",
        "Ontology(<http://e/o> Annotation(rdfs:label \"One\"@en) Annotation(rdfs:label \"Two\"@en))",
    ] {
        assert_eq!(
            of(&single(text), ids::PROJECT_FUNCTIONAL_ANNOTATION).len(),
            1
        );
    }
    assert!(of(&single("Ontology(<http://e/o> Annotation(rdfs:label \"One\"@en) Annotation(rdfs:label \"Two\"@de))"), ids::PROJECT_FUNCTIONAL_ANNOTATION).is_empty());
}

#[test]
fn wanted_scopes_are_checked_first_and_announced_once() {
    use analysis::{Analysis, Hooks, Wanted};
    let f = fixture(&[(
        true,
        "Ontology(<http://e/o>\nDeclaration(Class(:A))\nDeclaration(Class(:B))\n\
         SubClassOf(:A <http://e/o#Missing1>)\nSubClassOf(:B <http://e/o#Missing2>))",
    )]);
    let snapshot = f.snapshot();
    let all_findings = Analysis::new(f.context(), &snapshot).findings().count();
    assert!(all_findings >= 2, "{all_findings}");
    let mut wanted = Wanted::default();
    wanted.iris.insert(model::iri("http://e/o#Missing1"));
    let mut told = Vec::new();
    let mut first = Some(wanted);
    let mut hooks = Hooks {
        progress: &mut |_, _, _| {},
        wanted: &mut || first.take(),
        early: &mut |found: &Analysis| {
            told.push(found.findings().count());
            std::time::Duration::MAX
        },
        stop: &mut || false,
    };
    let built = Analysis::with_progress(f.context(), &snapshot, &mut hooks);
    // Once, with the findings of what was wanted, before the rest were checked.
    assert_eq!(told.len(), 1);
    assert!(
        told[0] >= 1 && told[0] < built.findings().count(),
        "{told:?}"
    );
}

#[test]
fn a_tab_opened_during_the_check_goes_first() {
    use analysis::{Analysis, Hooks, Wanted};
    let mut text = String::from(
        "Ontology(<http://e/o>
",
    );
    for n in 0..40 {
        text.push_str(&format!(
            "Declaration(Class(:C{n}))
SubClassOf(:C{n} <http://e/o#Missing{n}>)
"
        ));
    }
    text.push(')');
    let f = fixture(&[(true, &text)]);
    let snapshot = f.snapshot();
    // Nothing is wanted at the start; after a few scopes a tab with the last class opens.
    let mut calls = 0;
    let mut told: Vec<(usize, bool)> = Vec::new();
    let mut hooks = Hooks {
        progress: &mut |_, _, _| {},
        wanted: &mut || {
            calls += 1;
            match calls {
                1 => Some(Wanted::default()),
                4 => {
                    let mut wanted = Wanted::default();
                    wanted.iris.insert(model::iri("http://e/o#Missing39"));
                    Some(wanted)
                }
                _ => None,
            }
        },
        early: &mut |found: &Analysis| {
            let has = found.findings().any(|f| f.key.contains("Missing39"));
            told.push((found.findings().count(), has));
            std::time::Duration::MAX
        },
        stop: &mut || false,
    };
    let built = Analysis::with_progress(f.context(), &snapshot, &mut hooks);
    // Told right after the newly wanted scope, with its finding, long before the rest.
    let (count, has) = told
        .iter()
        .copied()
        .find(|(_, has)| *has)
        .unwrap_or_else(|| panic!("never told with the wanted finding: {told:?}"));
    assert!(has);
    assert!(count < built.findings().count() / 2, "{told:?}");
}

#[test]
fn a_build_stops_when_told() {
    use analysis::{Analysis, Hooks, Phase};
    let mut text = String::from(
        "Ontology(<http://e/o>
",
    );
    for n in 0..400 {
        text.push_str(&format!(
            "Declaration(Class(:C{n}))
SubClassOf(:C{n} <http://e/o#Missing{n}>)
"
        ));
    }
    text.push(')');
    let f = fixture(&[(true, &text)]);
    let snapshot = f.snapshot();
    // The project is closed during the index: the build ends there, nothing is checked.
    let mut asked = 0;
    let mut checked = false;
    let mut hooks = Hooks {
        progress: &mut |phase, _, _| checked |= phase == Phase::Check,
        wanted: &mut || None,
        early: &mut |_| std::time::Duration::MAX,
        stop: &mut || {
            asked += 1;
            asked > 3
        },
    };
    let built = Analysis::with_progress(f.context(), &snapshot, &mut hooks);
    assert!(!checked);
    assert_eq!(asked, 4);
    assert_eq!(built.findings().count(), 0);
}

#[test]
fn same_domain_in_two_documents_is_not_several_domains() {
    let same = "Ontology(<http://e/%N>\nDeclaration(ObjectProperty(:p))\nDeclaration(Class(:A))\n\
                ObjectPropertyDomain(:p :A)\nObjectPropertyRange(:p :A))";
    let f = fixture(&[
        (true, &same.replace("%N", "one")),
        (true, &same.replace("%N", "two")),
    ]);
    assert!(of(&f.analysis(), ids::MODELING_MULTIPLE_DOMAINS).is_empty());
    let other = "Ontology(<http://e/three>
Declaration(ObjectProperty(:p))
Declaration(Class(:B))
                 ObjectPropertyDomain(:p :B))";
    // Documents that do not import each other are no conflict.
    let apart = fixture(&[(true, &same.replace("%N", "one")), (true, other)]);
    assert!(of(&apart.analysis(), ids::MODELING_MULTIPLE_DOMAINS).is_empty());
    // One that imports the other sees both: several domains.
    let importing = same.replace("%N", "one").replace(
        "Ontology(<http://e/one>",
        "Ontology(<http://e/one>
Import(<http://e/three>)",
    );
    let together = fixture(&[(true, &importing), (true, other)]);
    assert!(!of(&together.analysis(), ids::MODELING_MULTIPLE_DOMAINS).is_empty());
}

#[test]
fn every_oops_rule_says_why_it_is_a_problem() {
    for rule in analysis::RULES {
        if rule.pitfall.is_some() {
            assert!(rule.reason, "{} has no reason", rule.id);
        }
    }
}

#[test]
fn external_copy_of_a_cycle_keeps_the_project_finding() {
    let cycle = "Declaration(Class(:A)) Declaration(Class(:B)) SubClassOf(:A :B) SubClassOf(:B :A)";
    let library = format!("Ontology(<http://e/lib> {cycle})");
    let project = format!("Ontology(<http://e/p> Import(<http://e/lib>) {cycle})");
    for documents in [
        [(false, library.as_str()), (true, project.as_str())],
        [(true, project.as_str()), (false, library.as_str())],
    ] {
        let fixture = fixture(&documents);
        let analysis = fixture.analysis();
        let cycles = of(&analysis, ids::MODELING_CLASS_CYCLE);
        assert_eq!(cycles.len(), 1, "{documents:?}");
        let FindingKind::Cycle { axioms, .. } = &cycles[0].kind else {
            panic!("{:?}", cycles[0].kind)
        };
        // Shown where the project has it.
        assert!(
            axioms.iter().all(|id| fixture.project.contains(&id.doc)),
            "{axioms:?}"
        );
    }
}

#[test]
fn external_namesake_keeps_the_project_class_in_equivalent_classes_missing() {
    let project = "Ontology(<http://e/p> Import(<http://e/lib>) Declaration(Class(<http://a/#Z>)) AnnotationAssertion(rdfs:label <http://a/#Z> \"Shared\"@en))";
    for external in [
        "Ontology(<http://e/lib> Declaration(Class(<http://b/#B>)) AnnotationAssertion(rdfs:label <http://b/#B> \"Shared\"@en))",
        "Ontology(<http://e/lib> Declaration(Class(<http://a/#A>)) AnnotationAssertion(rdfs:label <http://a/#A> \"Shared\"@en) Declaration(Class(<http://b/#B>)) AnnotationAssertion(rdfs:label <http://b/#B> \"Shared\"@en))",
    ] {
        let analysis = fixture(&[(true, project), (false, external)]).analysis();
        let found = of(&analysis, ids::MODELING_EQUIVALENT_CLASSES_MISSING);
        assert_eq!(found.len(), 1, "{external}");
        assert!(
            found[0]
                .targets
                .iter()
                .any(|t| matches!(t, Target::Entity { iri, .. } if iri.as_ref() == "http://a/#Z")),
            "{:?}",
            found[0].targets
        );
    }
}

#[test]
fn shared_labels_across_namespaces_survive_matching_opaque_identifiers() {
    let analysis = single(
        r#"Ontology(<http://e/o>
        Declaration(Class(<http://a/#C12345>))
        Declaration(Class(<http://b/#C12345>))
        AnnotationAssertion(rdfs:label <http://a/#C12345> "Machine"@en)
        AnnotationAssertion(rdfs:label <http://b/#C12345> "Machine"@en))"#,
    );
    assert_eq!(
        of(&analysis, ids::MODELING_EQUIVALENT_CLASSES_MISSING).len(),
        1,
        "shared label lost because opaque names match"
    );
}

#[test]
fn repeated_anonymous_domain_in_an_import_is_one_domain() {
    let domain = "ObjectPropertyDomain(:p ObjectUnionOf(:Cat :Dog))";
    let main = format!(
        "Ontology(<http://e/a> Import(<http://e/b>) Declaration(ObjectProperty(:p)) {domain})"
    );
    let lib = format!("Ontology(<http://e/b> {domain})");
    let f = fixture(&[(true, &main), (false, &lib)]);
    assert_eq!(
        of(&f.analysis(), ids::MODELING_MULTIPLE_DOMAINS).len(),
        0,
        "the same expression in two documents is one domain"
    );
}

/// Different complex domains or ranges in one closure are several; the same one twice is one.
#[test]
fn different_anonymous_domains_and_ranges_count_apart() {
    let declared = "Declaration(ObjectProperty(:p)) Declaration(Class(:Cat)) Declaration(Class(:Dog)) Declaration(Class(:Bird))";
    let count = |axioms: &str| {
        of(
            &single(&format!("Ontology(<http://e/a> {declared} {axioms})")),
            ids::MODELING_MULTIPLE_DOMAINS,
        )
        .len()
    };
    let union = |a: &str, b: &str| format!("ObjectUnionOf(:{a} :{b})");
    assert_eq!(
        count(&format!(
            "ObjectPropertyDomain(:p {}) ObjectPropertyDomain(:p {})",
            union("Cat", "Dog"),
            union("Cat", "Bird")
        )),
        1
    );
    assert_eq!(
        count(&format!(
            "ObjectPropertyRange(:p {}) ObjectPropertyRange(:p {})",
            union("Cat", "Dog"),
            union("Cat", "Bird")
        )),
        1
    );
    assert_eq!(
        count(&format!(
            "ObjectPropertyRange(:p {}) ObjectPropertyRange(:p {})",
            union("Cat", "Dog"),
            union("Cat", "Dog")
        )),
        0
    );
}

/// Equivalent properties with different complex domains are told apart, not only by their named classes.
#[test]
fn equivalent_properties_with_other_anonymous_domains_are_reported() {
    let text = |second: &str| {
        format!(
            "Ontology(<http://e/a> Declaration(ObjectProperty(:p)) Declaration(ObjectProperty(:q)) \
             Declaration(Class(:Cat)) Declaration(Class(:Dog)) Declaration(Class(:Bird)) \
             EquivalentObjectProperties(:p :q) ObjectPropertyDomain(:p ObjectUnionOf(:Cat :Dog)) \
             ObjectPropertyDomain(:q ObjectUnionOf(:Cat {second})))"
        )
    };
    assert!(
        !of(
            &single(&text(":Bird")),
            ids::MODELING_WRONG_EQUIVALENT_PROPERTIES
        )
        .is_empty()
    );
    assert!(
        of(
            &single(&text(":Dog")),
            ids::MODELING_WRONG_EQUIVALENT_PROPERTIES
        )
        .is_empty()
    );
}

/// Labels that differ only in surrounding space are one value; a typed literal with the same text is another.
#[test]
fn label_values_are_compared_apart_from_space_and_by_datatype() {
    let groups = |labels: &str| -> Vec<usize> {
        of(
            &single(&format!(
                "Ontology(<http://e/o> Declaration(Class(:A)) {labels})"
            )),
            ids::PROJECT_FUNCTIONAL_ANNOTATION,
        )
        .iter()
        .flat_map(|f| match &f.kind {
            analysis::FindingKind::AnnotationValues { values, .. } => {
                values.iter().map(Vec::len).collect::<Vec<_>>()
            }
            _ => Vec::new(),
        })
        .collect()
    };
    assert_eq!(
        groups(
            "AnnotationAssertion(rdfs:label :A \"A\"@en) AnnotationAssertion(rdfs:label :A \" A \"@en)"
        ),
        Vec::<usize>::new()
    );
    assert_eq!(
        groups(
            "AnnotationAssertion(rdfs:label :A \"5\") AnnotationAssertion(rdfs:label :A \"5\"^^xsd:integer) AnnotationAssertion(rdfs:label :A \" 5\")"
        ),
        vec![2, 1]
    );
}
