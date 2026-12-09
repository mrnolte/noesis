//! What RDF reads back from the triples of components loaded from RDF: the same components, so that a writer
//! checking new components this way rejects none that RDF can hold.

use std::collections::HashSet;
use std::sync::Arc;

use model::{Comp, LoadOptions, load, rdf};
use testkit::{Expect, Group, KNOWN_HORNED_GAPS};

#[test]
fn components_loaded_from_rdf_read_back_as_themselves() {
    let entries: Vec<_> = testkit::ontologies(Group::Small)
        .into_iter()
        .filter(|e| e.expect == Expect::Ok)
        .filter(|e| matches!(e.format.as_str(), "turtle" | "ntriples" | "rdfxml"))
        .filter(|e| !KNOWN_HORNED_GAPS.iter().any(|(path, _)| *path == e.path) && !e.is_copy())
        .collect();
    testkit::require_present(&entries);
    assert!(!entries.is_empty());
    let mut failures = Vec::new();
    for entry in &entries {
        let options = LoadOptions {
            extension: entry.extension(),
            ..LoadOptions::default()
        };
        let parsed = match load(&entry.read(), &options) {
            Ok(parsed) => parsed,
            Err(err) => panic!("{entry}: {err}"),
        };
        let ontology = rdf::ontology_iri(&parsed.components);
        let comps: Vec<Arc<Comp>> = parsed
            .components
            .iter()
            .filter(|c| rdf::has_own_triples(c))
            .cloned()
            .collect();
        match rdf::reads_differently(&comps, ontology.as_ref()) {
            Ok(None) => {}
            Ok(Some(read)) => {
                let expected: HashSet<&Arc<Comp>> = comps.iter().collect();
                let read: HashSet<&Arc<Comp>> = read.iter().collect();
                for comp in expected.symmetric_difference(&read) {
                    let side = if expected.contains(comp) {
                        "lost"
                    } else {
                        "extra"
                    };
                    failures.push(format!("{entry}: {side} {comp:?}"));
                }
            }
            Err(err) => failures.push(format!("{entry}: {err}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Read without a source text, the same text names its blank nodes the same way each time, labelled or not, and
/// each stays one individual.
#[test]
fn sourceless_load_names_blank_nodes_alike() {
    let text = "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                <http://e/o> a owl:Ontology .\n:A a owl:Class .\n:p a owl:ObjectProperty .\n\
                :i :p [ a :A ] .\n_:x a :A .\n:j :p _:x .\n";
    let options = LoadOptions {
        format: Some(model::Format::Turtle),
        ..LoadOptions::default()
    };
    let read = || -> HashSet<Arc<Comp>> {
        load(text.as_bytes(), &options)
            .unwrap_or_else(|e| panic!("{e}"))
            .components
            .into_iter()
            .collect()
    };
    let first = read();
    assert_eq!(first, read());
    let names: HashSet<_> = first.iter().flat_map(|c| rdf::anonymous_names(c)).collect();
    assert_eq!(names.len(), 2, "{first:?}");
}
