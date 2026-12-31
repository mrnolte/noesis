//! Incremental updates and context reconciliation must match a fresh analysis.

mod common;

use std::sync::Arc;

use analysis::Analysis;
use common::{all, fixture, parse};
use model::{AxiomId, Comp};
use proptest::prelude::*;

/// Components the test adds and removes in two documents.
const POOL: &str = "Ontology(<http://e/pool>\n\
Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Class(:C))\nDeclaration(NamedIndividual(:A))\n\
Declaration(ObjectProperty(:p))\nDeclaration(ObjectProperty(:q))\nDeclaration(ObjectProperty(:is))\n\
Declaration(DataProperty(:d))\nDeclaration(Class(:Other_Thing))\nDeclaration(Class(<http://lib/o#X>))\n\
SubClassOf(:A :B)\nSubClassOf(:B :C)\nSubClassOf(:C :A)\nSubClassOf(:A ObjectSomeValuesFrom(:p :Missing))\n\
EquivalentClasses(:A :B)\nEquivalentClasses(:B ObjectSomeValuesFrom(:q :B))\nDisjointClasses(:A :C)\n\
ObjectPropertyDomain(:p :A)\nObjectPropertyDomain(:p :B)\nObjectPropertyRange(:p :C)\n\
ObjectPropertyDomain(:q :C)\nObjectPropertyRange(:q :A)\nInverseObjectProperties(:p :q)\n\
SymmetricObjectProperty(:q)\nTransitiveObjectProperty(:p)\nInverseObjectProperties(:is :is)\n\
EquivalentObjectProperties(:p :is)\nDataPropertyDomain(:d :A)\n\
AnnotationAssertion(rdfs:label :A \"Thing\"@en)\nAnnotationAssertion(rdfs:label :B \"thing\"@en)\n\
AnnotationAssertion(rdfs:label :B \"other\"@en)\nAnnotationAssertion(rdfs:comment :A \"plain\")\n\
AnnotationAssertion(rdfs:comment :B \"A comment with words\"@en)\n\
AnnotationAssertion(owl:deprecated :C \"true\"^^xsd:boolean)\nAnnotationAssertion(dcterms:isReplacedBy :C :A)\n\
SubClassOf(<http://lib/o#Y> :A)\nSubAnnotationPropertyOf(:note rdfs:comment)\nDeclaration(AnnotationProperty(:note))\n\
AnnotationAssertion(:note :B \"untagged\")
Declaration(Class(:Cat))
SubClassOf(:A :Catt)
DataPropertyAssertion(:d :A \"5\"^^:Celcius)
Declaration(Datatype(:Celcius))
Declaration(Datatype(:Celsius))
AnnotationAssertion(owl:deprecated :Celcius \"true\"^^xsd:boolean))";

fn pool() -> Vec<Arc<Comp>> {
    let mut comps = parse(&format!("{}{POOL}", common::PREFIXES)).components;
    comps.retain(|c| !matches!(c.component, model::Component::OntologyID(_)));
    comps.sort_by_key(|c| model::annotated_key(c));
    comps
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn incremental_equals_rebuild(ops in prop::collection::vec((0usize..3, 0usize..64), 1..40)) {
        let pool = pool();
        let mut f = fixture(&[
            (true, "Ontology(<http://e/o> <http://e/o/1.0>\nImport(<http://lib/o>)\nAnnotation(owl:versionInfo \"0.9\"))"),
            (false, "Ontology(<http://lib/o>\nDeclaration(Class(<http://lib/o#Defined>)))"),
            (true, "Ontology(<http://e/other>\nImport(<http://e/o>))"),
        ]);
        let mut analysis = f.analysis();
        for (doc, index) in ops {
            let comp = pool[index % pool.len()].clone();
            let doc = f.docs[doc];
            common::edit(&mut f, &mut analysis, |change, _| {
                let Some(document) = change.document_mut(doc) else {
                    return (Vec::new(), Vec::new());
                };
                let store = document.store_mut();
                match store.find(&comp) {
                    Some(key) => {
                        let _ = store.remove(key);
                        (vec![AxiomId { doc, key }], Vec::new())
                    }
                    None => match store.insert(comp.clone()) {
                        Ok(key) => (Vec::new(), vec![AxiomId { doc, key }]),
                        Err(_) => (Vec::new(), Vec::new()),
                    },
                }
            });
            let rebuilt = Analysis::new(f.context(), &f.snapshot());
            prop_assert_eq!(all(&analysis), all(&rebuilt));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]
    #[test]
    fn context_changes_equal_rebuild(ops in prop::collection::vec((any::<bool>(), any::<bool>(), any::<bool>()), 1..15)) {
        let f = fixture(&[
            (true, "Ontology(<http://e/o> Import(<http://lib/o>) Declaration(Class(:A)) SubClassOf(:A <http://lib/o#B>) AnnotationAssertion(rdfs:label :A \"A\"@en))"),
            (true, "Ontology(<http://lib/o> Declaration(Class(<http://lib/o#B>)))"),
        ]);
        let snapshot = f.snapshot();
        let mut analysis = f.analysis();
        for (project, resolved, german) in ops {
            let mut context = f.context();
            if !project { context.project.remove(&f.docs[1]); }
            if !resolved { context.imports.get_mut(&f.docs[0]).expect("imports")[0].doc = None; }
            if german { context.languages = vec!["en".into(), "de".into()]; }
            analysis.reconcile(context.clone(), &snapshot, &snapshot);
            prop_assert_eq!(all(&analysis), all(&Analysis::new(context, &snapshot)));
        }
    }
}

/// The suggestions of the `undeclared` finding of `iri`.
fn similar_of(analysis: &Analysis, iri: &str) -> Vec<String> {
    common::of(analysis, analysis::ids::OWL_UNDECLARED_ENTITY)
        .iter()
        .filter_map(|f| match &f.kind {
            analysis::FindingKind::Undeclared {
                iri: i, similar, ..
            } if i.as_ref() == iri => {
                Some(similar.iter().map(ToString::to_string).collect::<Vec<_>>())
            }
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn new_declaration_updates_similar_names_of_undeclared() {
    let mut f = fixture(&[(
        true,
        "Ontology(<http://e/o> Declaration(Class(:Animal)) SubClassOf(:Animal :Catt))",
    )]);
    let mut analysis = f.analysis();
    assert!(similar_of(&analysis, "http://e/Catt").is_empty());
    let cat = parse(&format!(
        "{}Ontology(Declaration(Class(:Cat)))",
        common::PREFIXES
    ))
    .components
    .into_iter()
    .find(|c| matches!(c.component, model::Component::DeclareClass(_)))
    .unwrap_or_else(|| panic!("no declaration"));
    let mut added = None;
    common::edit(&mut f, &mut analysis, |change, docs| {
        let doc = docs[0];
        let key = change
            .document_mut(doc)
            .and_then(|d| d.store_mut().insert(cat).ok())
            .unwrap_or_else(|| panic!("inserts"));
        added = Some(AxiomId { doc, key });
        (vec![], vec![AxiomId { doc, key }])
    });
    assert_eq!(similar_of(&analysis, "http://e/Catt"), ["http://e/Cat"]);
    assert_eq!(
        all(&analysis),
        all(&Analysis::new(f.context(), &f.snapshot()))
    );
    // Removed again: the suggestion goes.
    let added = added.unwrap_or_else(|| panic!("added"));
    common::edit(&mut f, &mut analysis, |change, _| {
        change
            .document_mut(added.doc)
            .and_then(|d| d.store_mut().remove(added.key).ok())
            .unwrap_or_else(|| panic!("removes"));
        (vec![added], vec![])
    });
    assert!(similar_of(&analysis, "http://e/Catt").is_empty());
    assert_eq!(
        all(&analysis),
        all(&Analysis::new(f.context(), &f.snapshot()))
    );
}

/// Labels and declarations of the members of label groups, switched on and off one after the other.
const LABELLED: &str = "Ontology(<http://e/labels>\n\
Declaration(Class(:A))\nDeclaration(Class(:B))\nDeclaration(Class(:Thing))\nDeclaration(Class(:other))\n\
AnnotationAssertion(rdfs:label :A \"Thing\"@en)\nAnnotationAssertion(rdfs:label :B \"thing\"@en)\n\
AnnotationAssertion(rdfs:label :B \"Other\")\nAnnotationAssertion(skos:prefLabel :A \"other\")\n\
EquivalentClasses(:A :B)\nSubClassOf(:A :Thing))";

#[test]
fn label_groups_follow_changed_labels_and_declarations() {
    let text = format!(
        "{}Prefix(skos:=<http://www.w3.org/2004/02/skos/core#>)\n{LABELLED}",
        common::PREFIXES
    );
    let mut pool = parse(&text).components;
    pool.retain(|c| !matches!(c.component, model::Component::OntologyID(_)));
    pool.sort_by_key(|c| model::annotated_key(c));
    let mut f = fixture(&[(true, "Ontology(<http://e/o>)")]);
    let mut analysis = f.analysis();
    let doc = f.docs[0];
    let mut grouped = false;
    // Each component on, then off again in another order: every label and name joins and leaves its groups.
    let order: Vec<usize> = (0..pool.len())
        .chain((0..pool.len()).rev().step_by(2))
        .chain((0..pool.len()).step_by(3))
        .chain(0..pool.len())
        .collect();
    for index in order {
        let comp = pool[index].clone();
        common::edit(&mut f, &mut analysis, |change, _| {
            let Some(document) = change.document_mut(doc) else {
                return (Vec::new(), Vec::new());
            };
            let store = document.store_mut();
            match store.find(&comp) {
                Some(key) => {
                    let _ = store.remove(key);
                    (vec![AxiomId { doc, key }], Vec::new())
                }
                None => match store.insert(comp.clone()) {
                    Ok(key) => (Vec::new(), vec![AxiomId { doc, key }]),
                    Err(_) => (Vec::new(), Vec::new()),
                },
            }
        });
        grouped |= !common::of(&analysis, analysis::ids::MODELING_SAME_LABEL).is_empty();
        assert_eq!(
            all(&analysis),
            all(&Analysis::new(f.context(), &f.snapshot())),
            "after toggling {:?}",
            comp.component
        );
    }
    assert!(grouped, "no label group was ever found");
}

#[test]
fn overlapping_cycles_with_undeclared_neighbors_survive_a_declaration() {
    check_overlapping_cycles("");
}

#[test]
fn overlapping_cycles_survive_a_declaration() {
    check_overlapping_cycles("Declaration(Class(:B)) Declaration(Class(:C))");
}

fn check_overlapping_cycles(neighbors: &str) {
    let text = format!(
        "Ontology(<http://e/o> {neighbors} SubClassOf(:A :B) SubClassOf(:B :A) SubClassOf(:A :C) SubClassOf(:C :A))"
    );
    let mut f = fixture(&[(true, &text)]);
    let mut analysis = f.analysis();
    let cycles = |a: &Analysis| {
        common::of(a, analysis::ids::MODELING_CLASS_CYCLE)
            .into_iter()
            .map(|finding| finding.key.clone())
            .collect::<Vec<_>>()
    };
    let before = cycles(&analysis);
    assert_eq!(before.len(), 2);
    let declaration = parse(&format!(
        "{}Ontology(Declaration(Class(:A)))",
        common::PREFIXES
    ))
    .components
    .into_iter()
    .find(|c| matches!(c.component, model::Component::DeclareClass(_)))
    .unwrap_or_else(|| panic!("missing class"));
    common::edit(&mut f, &mut analysis, |change, docs| {
        let doc = docs[0];
        let key = change
            .document_mut(doc)
            .unwrap_or_else(|| panic!("missing document"))
            .store_mut()
            .insert(declaration)
            .unwrap_or_else(|e| panic!("insert: {e:?}"));
        (vec![], vec![AxiomId { doc, key }])
    });
    let rebuilt = f.analysis();
    assert_eq!(cycles(&rebuilt), before);
    assert_eq!(
        cycles(&analysis),
        before,
        "declaring the shared class lost a cycle"
    );
    assert_eq!(all(&analysis), all(&rebuilt));
}

#[test]
fn excluding_a_library_updates_similar_names() {
    let f = fixture(&[
        (
            true,
            "Ontology(<http://e/o> Import(<http://e/lib>) Declaration(Class(:Animal)) SubClassOf(:Animal :Catt))",
        ),
        (true, "Ontology(<http://e/lib> Declaration(Class(:Cat)))"),
    ]);
    let snapshot = f.snapshot();
    let mut analysis = f.analysis();
    let name = "http://e/Catt";
    assert_eq!(similar_of(&analysis, name), ["http://e/Cat"]);
    let mut context = f.context();
    context.project.remove(&f.docs[1]);
    let rebuilt = Analysis::new(context.clone(), &snapshot);
    assert!(similar_of(&rebuilt, name).is_empty());
    analysis.reconcile(context, &snapshot, &snapshot);
    assert_eq!(
        similar_of(&analysis, name),
        similar_of(&rebuilt, name),
        "suggestion still comes from an excluded document"
    );
    assert_eq!(all(&analysis), all(&rebuilt));
}

/// A label that describes is one problem of the first ontology of the project that declares its entity.
#[test]
fn a_describing_label_moves_to_the_next_ontology_that_declares_its_entity() {
    let f = fixture(&[
        (true, "Ontology(<http://e/a> Declaration(Class(:Agent)))"),
        (
            true,
            "Ontology(<http://e/b> Declaration(Class(:Agent)) AnnotationAssertion(rdfs:label :Agent \"Acts for somebody else on their behalf.\n\nOr not.\"@en))",
        ),
    ]);
    let snapshot = f.snapshot();
    let mut analysis = f.analysis();
    let keys = |a: &Analysis| -> Vec<String> {
        common::of(a, analysis::ids::MODELING_MISUSED_ANNOTATION)
            .into_iter()
            .map(|finding| finding.key.clone())
            .collect()
    };
    let before = keys(&analysis);
    assert_eq!(before.len(), 1);
    let mut context = f.context();
    context.project.remove(&f.docs[0]);
    let rebuilt = Analysis::new(context.clone(), &snapshot);
    analysis.reconcile(context, &snapshot, &snapshot);
    let after = keys(&analysis);
    assert_eq!(after.len(), 1);
    assert_ne!(before, after);
    assert_eq!(all(&analysis), all(&rebuilt));
}

#[test]
fn import_usage_follows_each_branch_of_a_diamond() {
    let f = fixture(&[
        (
            true,
            "Ontology(<http://e/a> Import(<http://e/b>) Import(<http://e/c>) Declaration(Class(:Animal)) SubClassOf(:Animal :Cat))",
        ),
        (false, "Ontology(<http://e/b> Import(<http://e/d>))"),
        (false, "Ontology(<http://e/c> Import(<http://e/d>))"),
        (false, "Ontology(<http://e/d> Declaration(Class(:Cat)))"),
    ]);
    let snapshot = f.snapshot();
    let resolved = f.context();
    let mut before = resolved.clone();
    before.imports.get_mut(&f.docs[1]).expect("imports")[0].doc = None;
    assert_eq!(before.closure(f.docs[0]), resolved.closure(f.docs[0]));
    let unused = |a: &Analysis| {
        common::of(a, analysis::ids::IMPORT_UNUSED)
            .into_iter()
            .map(|finding| finding.key.clone())
            .collect::<Vec<_>>()
    };
    let mut analysis = Analysis::new(before, &snapshot);
    assert_eq!(unused(&analysis).len(), 1);
    let rebuilt = f.analysis();
    assert!(unused(&rebuilt).is_empty());
    analysis.reconcile(resolved, &snapshot, &snapshot);
    assert_eq!(
        unused(&analysis),
        unused(&rebuilt),
        "newly used import still marked unused"
    );
    assert_eq!(all(&analysis), all(&rebuilt));
}

#[test]
fn a_prefix_becomes_unused_only_after_its_last_use() {
    let mut f = fixture(&[(
        true,
        "Prefix(go:=<http://purl.obolibrary.org/obo/GO_>) Ontology(<http://e/o> Declaration(Class(go:0008150)))",
    )]);
    let mut analysis = f.analysis();
    let unused = |a: &Analysis| {
        common::of(a, analysis::ids::PREFIX_UNUSED).iter().any(|finding|
        matches!(&finding.kind, analysis::FindingKind::UnusedPrefix { name, .. } if name == "go"))
    };
    let before = unused(&analysis);
    common::edit(&mut f, &mut analysis, |change, docs| {
        let doc = docs[0];
        let store = change.document_mut(doc).expect("document").store_mut();
        let key = store
            .by_kind(model::ComponentKind::DeclareClass)
            .next()
            .expect("class");
        store.remove(key).expect("remove");
        (vec![AxiomId { doc, key }], vec![])
    });
    assert!(unused(&analysis));
    assert_eq!(all(&analysis), all(&f.analysis()));
    assert!(
        !before,
        "binding was unused before its last use disappeared"
    );
}

#[test]
fn multiple_domains_follow_a_new_import_path() {
    let f = fixture(&[
        (
            true,
            "Ontology(<http://e/a> Import(<http://e/b>) Import(<http://e/c>))",
        ),
        (
            true,
            "Ontology(<http://e/b> Declaration(ObjectProperty(:p)) ObjectPropertyDomain(:p :Dog))",
        ),
        (true, "Ontology(<http://e/c> ObjectPropertyDomain(:p :Cat))"),
    ]);
    let snapshot = f.snapshot();
    let mut before = f.context();
    before
        .imports
        .get_mut(&f.docs[0])
        .expect("imports")
        .iter_mut()
        .find(|i| i.iri == "http://e/c")
        .expect("branch")
        .doc = None;
    let mut analysis = Analysis::new(before, &snapshot);
    let count = |a: &Analysis| common::of(a, analysis::ids::MODELING_MULTIPLE_DOMAINS).len();
    assert_eq!(count(&analysis), 0);
    let rebuilt = f.analysis();
    assert_eq!(count(&rebuilt), 1);
    analysis.reconcile(f.context(), &snapshot, &snapshot);
    assert_eq!(
        count(&analysis),
        1,
        "joining the two domains did not trigger a finding"
    );
    assert_eq!(all(&analysis), all(&rebuilt));
}

/// The subclass edges between five classes, switched on and off in any order, beside the declaration of one.
const EDGES: usize = 20;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    #[test]
    fn cycles_follow_changed_edges(ops in prop::collection::vec(0usize..=EDGES, 1..30)) {
        let mut axioms = Vec::new();
        for sub in 0..5 {
            axioms.extend((0..5).filter(|sup| *sup != sub).map(|sup| format!("SubClassOf(:C{sub} :C{sup})")));
        }
        axioms.push("Declaration(Class(:C0))".to_owned());
        let comps: Vec<Arc<Comp>> = axioms
            .iter()
            .map(|axiom| {
                parse(&format!("{}Ontology({axiom})", common::PREFIXES))
                    .components
                    .into_iter()
                    .find(|c| !matches!(c.component, model::Component::OntologyID(_)))
                    .unwrap_or_else(|| panic!("no axiom"))
            })
            .collect();
        let mut f = fixture(&[
            (true, "Ontology(<http://e/o> Declaration(Class(:C1)) Declaration(Class(:C2)) Declaration(Class(:C3)) Declaration(Class(:C4)))"),
        ]);
        let mut analysis = f.analysis();
        for op in ops {
            let comp = comps[op].clone();
            common::edit(&mut f, &mut analysis, |change, docs| {
                let doc = docs[0];
                let store = change.document_mut(doc).expect("document").store_mut();
                match store.find(&comp) {
                    Some(key) => {
                        store.remove(key).expect("remove");
                        (vec![AxiomId { doc, key }], vec![])
                    }
                    None => {
                        let key = store.insert(comp).expect("insert");
                        (vec![], vec![AxiomId { doc, key }])
                    }
                }
            });
            prop_assert_eq!(all(&analysis), all(&f.analysis()));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    /// Imports resolved or not and documents in the project or not, in a workspace with a diamond, an import cycle,
    /// domains in several documents and a suggestion from a library.
    #[test]
    fn import_paths_equal_rebuild(ops in prop::collection::vec((0u8..32, 0u8..16), 1..10)) {
        let f = fixture(&[
            (true, "Ontology(<http://e/a> Import(<http://e/b>) Import(<http://e/c>) Declaration(Class(:Animal)) SubClassOf(:Animal :Cat) SubClassOf(:Animal :Catt))"),
            (true, "Ontology(<http://e/b> Import(<http://e/d>) Declaration(ObjectProperty(:p)) ObjectPropertyDomain(:p :Dog))"),
            (true, "Ontology(<http://e/c> Import(<http://e/d>) ObjectPropertyDomain(:p :Cat) SubClassOf(:Cat :Dog))"),
            (true, "Ontology(<http://e/d> Import(<http://e/a>) Declaration(Class(:Cat)) SubClassOf(:Dog :Cat))"),
        ]);
        let snapshot = f.snapshot();
        let mut analysis = f.analysis();
        for (resolved, project) in ops {
            let mut context = f.context();
            let imports = context.imports.values_mut().flatten();
            for (n, import) in imports.enumerate() {
                if resolved & (1 << n) == 0 {
                    import.doc = None;
                }
            }
            for (n, doc) in f.docs.iter().enumerate() {
                if project & (1 << n) == 0 {
                    context.project.remove(doc);
                }
            }
            analysis.reconcile(context.clone(), &snapshot, &snapshot);
            prop_assert_eq!(all(&analysis), all(&Analysis::new(context, &snapshot)));
        }
    }
}
