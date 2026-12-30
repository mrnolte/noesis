//! Undeclared entities in RDF triples the OWL reader did not retain.

use std::collections::BTreeMap;

use analysis::{Finding, FindingKind, Target};
use model::{DocId, EntityKind, Iri, Snapshot, rdf::Term};
use syntax::Sources;

use super::{Location, locate::Locator, rules};
use crate::project::ProjectState;

/// What the key of each of these findings begins with.
pub(crate) const KEY: &str = "residual:";

/// Findings and exact token locations; only project documents are checked.
pub(crate) fn findings(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
) -> Vec<(Finding, Vec<Location>)> {
    let context = super::context::context(state, snapshot);
    let locator = Locator { snapshot, sources };
    let mut found: BTreeMap<(DocId, Iri, EntityKind), Vec<Location>> = BTreeMap::new();
    for doc in &context.project {
        let Some(document) = snapshot.document(*doc) else {
            continue;
        };
        let Some(source) = sources.get(*doc) else {
            continue;
        };
        let closure = context.closure(*doc);
        for residual in source.residual_triples(document) {
            let t = &residual.triple;
            let mut uses = Vec::new();
            let class = EntityKind::Class;
            let individual = EntityKind::NamedIndividual;
            let mut term = |term: &Term, kind| {
                if let Term::Iri(iri) = term {
                    uses.push((model::iri(iri.as_ref()), kind));
                }
            };
            match t.predicate.as_ref() {
                model::rdfs!("subClassOf")
                | model::owl!("equivalentClass")
                | model::owl!("disjointWith") => {
                    term(&t.subject, class);
                    term(&t.object, class);
                }
                model::owl!("someValuesFrom")
                | model::owl!("allValuesFrom")
                | model::owl!("onClass") => term(&t.object, class),
                model::owl!("onProperty") => term(&t.object, EntityKind::ObjectProperty),
                model::rdf!("type") => {
                    term(&t.subject, individual);
                    term(&t.object, class);
                }
                p if !analysis::names::is_built_in(p) => {
                    term(&t.subject, individual);
                    term(&t.object, individual);
                    uses.push((
                        model::iri(p),
                        if matches!(t.object, Term::Literal(_)) {
                            EntityKind::DataProperty
                        } else {
                            EntityKind::ObjectProperty
                        },
                    ));
                }
                _ => {}
            }
            for (iri, kind) in uses {
                if analysis::names::is_built_in(&iri)
                    || closure
                        .iter()
                        .filter_map(|d| snapshot.document(*d))
                        .any(|d| d.store().declarations(&iri).next().is_some())
                {
                    continue;
                }
                let locations = found.entry((*doc, iri.clone(), kind)).or_default();
                let location = locator.in_range(*doc, &iri, residual.statement.clone());
                if !locations.contains(&location) {
                    locations.push(location);
                }
            }
        }
    }
    found
        .into_iter()
        .map(|((doc, iri, kind), locations)| {
            let finding = Finding {
                rule: rules::OWL_UNDECLARED_ENTITY,
                key: format!("{KEY}{doc:?}:{iri}:{kind:?}"),
                targets: vec![Target::Entity {
                    doc,
                    iri: iri.clone(),
                }],
                related: Vec::new(),
                kind: FindingKind::Undeclared {
                    doc,
                    iri,
                    kind,
                    similar: Vec::new(),
                },
            };
            (finding, locations)
        })
        .collect()
}
