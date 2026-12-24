//! What the annotations of one subject give.

use std::collections::{BTreeMap, BTreeSet};

use model::facts::{self, Shape, Value};
use model::{AxiomId, DocId, Iri, Snapshot};

use super::finding;
use crate::engine::Analysis;
use crate::finding::{Finding, FindingKind, Target};
use crate::names;
use crate::rule::ids;

/// A subject annotated in a document of the project.
pub(super) struct Annotated<'a> {
    analysis: &'a Analysis,
    doc: DocId,
    iri: &'a Iri,
    /// Its annotations in the import closure of the document.
    assertions: Vec<(AxiomId, Iri, Value)>,
}

type Check = fn(&Annotated<'_>, &'static str, &mut Vec<Finding>);

const FUNCTIONAL_RULE: &str = ids::PROJECT_FUNCTIONAL_ANNOTATION;

/// The rules, each with its check.
pub(super) const RULES: &[(&str, Check)] = &[
    (ids::PROJECT_DUPLICATE_ANNOTATION, duplicate_annotation),
    (FUNCTIONAL_RULE, |a, _, out| {
        let labels = &a.analysis.context().labels;
        functional_values(a.doc, a.iri, &a.assertions, labels, out);
    }),
];

/// What the annotations of one subject give: the same annotation in several ontologies, several values of a
/// functional annotation.
pub(crate) fn subject(analysis: &Analysis, snapshot: &Snapshot, iri: &Iri) -> Vec<Finding> {
    let mut out = Vec::new();
    for doc in &analysis.context().project {
        let closure = analysis.closure(*doc);
        let mut assertions: Vec<(AxiomId, Iri, Value)> = Vec::new();
        for d in &closure {
            let Some(document) = snapshot.document(*d) else {
                continue;
            };
            let store = document.store();
            for key in store.by_iri(iri) {
                let Some(comp) = store.get(key) else {
                    continue;
                };
                if let Shape::AnnotationAssertion {
                    subject: Some(subject),
                    property,
                    value,
                } = facts::shape(&comp.component)
                    && &subject == iri
                {
                    assertions.push((AxiomId { doc: *d, key }, property, value));
                }
            }
        }
        if !assertions.iter().any(|(id, _, _)| id.doc == *doc) {
            continue;
        }
        let annotated = Annotated {
            analysis,
            doc: *doc,
            iri,
            assertions,
        };
        for (rule, check) in RULES {
            check(&annotated, rule, &mut out);
        }
    }
    out
}

/// The same annotation in several documents.
fn duplicate_annotation(a: &Annotated<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let mut same: BTreeMap<(Iri, String), Vec<AxiomId>> = BTreeMap::new();
    for (id, property, value) in &a.assertions {
        same.entry((property.clone(), format!("{value:?}")))
            .or_default()
            .push(*id);
    }
    for ((property, value), ids_) in same {
        let docs: BTreeSet<DocId> = ids_.iter().map(|i| i.doc).collect();
        if docs.len() > 1 && ids_.iter().any(|i| i.doc == a.doc) {
            out.push(finding(
                rule,
                format!(
                    "{}|{}|{property}|{:016x}",
                    a.doc.raw(),
                    a.iri,
                    crate::finding::FindingId::of("", &value).0
                ),
                ids_.iter()
                    .map(|id| Target::Component { id: *id, iri: None })
                    .collect(),
                FindingKind::AnnotationValues {
                    subject: a.iri.clone(),
                    property,
                    lang: None,
                    values: vec![ids_],
                },
            ));
        }
    }
}

/// Several values of a functional annotation of `iri`, a subject or an ontology, among `assertions`: labels per
/// language, those without one included.
pub(super) fn functional_values(
    doc: DocId,
    iri: &Iri,
    assertions: &[(AxiomId, Iri, Value)],
    labels: &names::LabelProperties,
    out: &mut Vec<Finding>,
) {
    let mut by_lang: BTreeMap<(Iri, String), BTreeMap<String, Vec<AxiomId>>> = BTreeMap::new();
    for (id, property, value) in assertions {
        if labels.contains(property) {
            let lang = value.lang().unwrap_or_default();
            // One value: the same text apart from surrounding space, of the same kind and datatype.
            let same = match value {
                Value::Literal { text, datatype, .. } => {
                    format!("{}\u{1f}{datatype:?}", text.trim())
                }
                Value::Iri(iri) => format!("<{iri}>"),
                Value::Anonymous => format!("_:{id:?}"),
            };
            by_lang
                .entry((property.clone(), lang.to_lowercase()))
                .or_default()
                .entry(same)
                .or_default()
                .push(*id);
        }
    }
    for ((property, lang), values) in by_lang {
        if values.len() > 1 {
            let values: Vec<Vec<AxiomId>> = values.into_values().collect();
            out.push(finding(
                FUNCTIONAL_RULE,
                format!("{}|{iri}|{property}|{lang}", doc.raw()),
                values
                    .iter()
                    .flatten()
                    .map(|id| Target::Component { id: *id, iri: None })
                    .collect(),
                FindingKind::AnnotationValues {
                    subject: iri.clone(),
                    property,
                    lang: Some(lang),
                    values,
                },
            ));
        }
    }
}
