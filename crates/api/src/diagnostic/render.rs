//! Diagnostics from findings: places, message and detail in words.

use std::sync::Arc;

use analysis::{Finding, FindingKind, Target, ids};
use model::EntityKind;

use crate::diagnostic::fixes::FixContext;
use crate::diagnostic::locate::Locator;
use crate::diagnostic::{Diagnostic, Origin, RichText, Severity};

fn kind_word(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Class => "class",
        EntityKind::ObjectProperty => "object property",
        EntityKind::DataProperty => "data property",
        EntityKind::AnnotationProperty => "annotation property",
        EntityKind::NamedIndividual => "individual",
        EntityKind::Datatype => "datatype",
    }
}

fn entity_list(mut text: RichText, iris: &[model::Iri]) -> RichText {
    for (i, iri) in iris.iter().enumerate() {
        if i > 0 {
            text = text.text(if i + 1 == iris.len() { " and " } else { ", " });
        }
        text = text.entity(iri);
    }
    text
}

/// Message and detail of `finding`.
pub(crate) fn words(finding: &Finding, cx: &FixContext<'_>) -> (RichText, RichText) {
    let r = RichText::new;
    let ontology = |doc: model::DocId| {
        cx.snapshot
            .document(doc)
            .and_then(|d| {
                d.store()
                    .ontology_ids()
                    .next()
                    .and_then(|(_, id)| id.iri.clone())
            })
            .map(|iri| iri.to_string())
    };
    match &finding.kind {
        FindingKind::VersionMismatch { version, info, .. } => (
            r().code("owl:versionInfo").text(format!(
                " \u{201c}{info}\u{201d} does not match the version IRI ({version})"
            )),
            r(),
        ),
        FindingKind::NoLicense => (
            r().text("The ontology declares no license"),
            pitfall(finding.rule),
        ),
        FindingKind::NoLanguage { property, .. } => (
            r().text("Text without language tag in ").entity(property),
            r().text("Labels, comments and definitions are text in a language."),
        ),
        FindingKind::LabelMissingLanguage { iri, languages } => (
            r().entity(iri)
                .text(format!(" has no label in {}", languages.join(", "))),
            r(),
        ),
        FindingKind::UnusedImport { import, .. } if finding.rule == ids::PROJECT_IMPORT_CYCLE => (
            r().text("The import of ")
                .ontology(import.clone())
                .text(" closes an import cycle"),
            r().text("The cycle is loaded once."),
        ),
        FindingKind::UnusedImport { import, .. } => (
            r().text("No entity of ")
                .ontology(import.clone())
                .text(" is used"),
            r().text(
                "Neither the ontology nor its imports declare an entity this document refers to.",
            ),
        ),
        FindingKind::UnusedPrefix {
            name, namespace, ..
        } => (
            r().text("The prefix ")
                .code(format!("{name}:"))
                .text(" is never used"),
            r().text("No IRI of the document starts with ")
                .code(namespace.clone())
                .text("."),
        ),
        FindingKind::DuplicateNamespace {
            name,
            other,
            namespace,
        } => (
            r().text("The prefix ")
                .code(format!("{name}:"))
                .text(" has the same namespace as ")
                .code(format!("{other}:")),
            r().code(namespace.clone()),
        ),
        FindingKind::PrefixOfUnresolvedImport { name, import, .. } => (
            r().text("The prefix ")
                .code(format!("{name}:"))
                .text(" belongs to the unresolved import ")
                .ontology(import.clone()),
            r(),
        ),
        FindingKind::Undeclared {
            iri, kind, similar, ..
        } => {
            let mut detail = r().text(format!(
                "Used as {}, but declared nowhere in the import closure.",
                kind_word(*kind)
            ));
            if !similar.is_empty() {
                detail = entity_list(detail.text(" Similar: "), similar).text(".");
            }
            (r().entity(iri).text(" is not declared"), detail)
        }
        FindingKind::Deprecated { iri, replacement } => {
            let mut message = r().entity(iri).text(" is deprecated");
            if let Some(replacement) = replacement {
                message = message.text("; replaced by ").entity(replacement);
            }
            (message, r())
        }
        FindingKind::Punning { iri, kinds } => (
            r().entity(iri).text(format!(
                " is declared as {}",
                kinds
                    .iter()
                    .map(|(k, _)| kind_word(*k))
                    .collect::<Vec<_>>()
                    .join(" and ")
            )),
            r(),
        ),
        FindingKind::MissingAnnotation { iri, kind } => {
            let what = if finding.rule == ids::ANNOTATION_MISSING_LABEL {
                "label"
            } else {
                "comment or definition"
            };
            (
                r().text(format!("The {} ", kind_word(*kind)))
                    .entity(iri)
                    .text(format!(" has no {what}")),
                pitfall(finding.rule),
            )
        }
        FindingKind::Entity {
            iri, kind, missing, ..
        } => {
            let subject = r().text(format!("The {} ", kind_word(*kind))).entity(iri);
            let message = match finding.rule {
                ids::MODELING_IS_RELATIONSHIP => subject.text(
                    " stands for \u{201c}is\u{201d}: use SubClassOf, a class assertion or SameIndividual",
                ),
                ids::MODELING_UNCONNECTED => subject.text(" is not connected to anything"),
                ids::MODELING_MERGED_CONCEPTS => subject.text(" seems to merge several concepts"),
                ids::MODELING_MISCELLANEOUS_CLASS => subject.text(" seems to be a miscellaneous class"),
                ids::MODELING_MISSING_DOMAIN_RANGE => subject.text(format!(" has no {}", missing.join(" and no "))),
                ids::MODELING_MISSING_INVERSE => subject.text(" has no inverse"),
                ids::MODELING_RECURSIVE_DEFINITION => subject.text(" is used in its own definition"),
                ids::MODELING_SELF_INVERSE => subject.text(" is inverse to itself"),
                ids::MODELING_WRONG_SYMMETRIC => subject.text(" is symmetric, but its domain and range differ"),
                ids::MODELING_WRONG_TRANSITIVE => subject.text(" is transitive, but its domain and range differ"),
                ids::MODELING_SINGLE_PROPERTY_CHAIN => subject.text(" has a property chain of one property"),
                _ => subject,
            };
            (message, pitfall(finding.rule))
        }
        FindingKind::Entities { iris, .. }
            if matches!(
                finding.rule,
                ids::PROJECT_DUPLICATE_ONTOLOGY_IRI | ids::PROJECT_DUPLICATE_VERSION_IRI
            ) =>
        {
            let what = if finding.rule == ids::PROJECT_DUPLICATE_ONTOLOGY_IRI {
                "ontology IRI"
            } else {
                "version IRI"
            };
            (
                entity_list(r().text(format!("Another project file has the same {what} ")), iris),
                r().text("Imports of it resolve through the catalog, else to the file with the shortest path."),
            )
        }
        FindingKind::Entities { iris, .. } => {
            let message = match finding.rule {
                ids::MODELING_SYNONYM_CLASSES => {
                    entity_list(r(), iris).text(" are equivalent: synonyms of one concept?")
                }
                ids::MODELING_WRONG_INVERSE => entity_list(r(), iris)
                    .text(" are inverse, but their domains and ranges do not match"),
                ids::MODELING_INVERSE_OF_SYMMETRIC => {
                    entity_list(r(), iris).text(" are inverse, but the first is symmetric")
                }
                ids::MODELING_WRONG_EQUIVALENT_PROPERTIES => entity_list(r(), iris)
                    .text(" are equivalent, but their domains or ranges differ"),
                ids::MODELING_SAME_LABEL => entity_list(r(), iris).text(" have the same label"),
                ids::MODELING_EQUIVALENT_CLASSES_MISSING
                | ids::MODELING_EQUIVALENT_PROPERTIES_MISSING => entity_list(r(), iris)
                    .text(" have the same name or label, but are not declared equivalent"),
                ids::MODELING_NAMESPACE_HIJACKING => {
                    let owner = finding.related.first().and_then(|t| match t {
                        Target::Document(doc) => ontology(*doc),
                        _ => None,
                    });
                    let mut m = entity_list(r(), iris).text(" is in the namespace of ");
                    m = match owner {
                        Some(o) => m.ontology(o),
                        None => m.text("another ontology"),
                    };
                    m.text(", which does not define it")
                }
                _ => entity_list(r(), iris),
            };
            (message, pitfall(finding.rule))
        }
        FindingKind::MultipleDomains {
            property,
            domains,
            ranges,
            ..
        } => {
            let what = match (domains.len() > 1, ranges.len() > 1) {
                (true, true) => "several domains and ranges",
                (true, false) => "several domains",
                _ => "several ranges",
            };
            (
                r().entity(property).text(format!(" has {what}")),
                pitfall(finding.rule),
            )
        }
        FindingKind::Cycle { classes, .. } => (
            entity_list(r().text("Cycle in the class hierarchy: "), classes),
            pitfall(finding.rule),
        ),
        FindingKind::MisusedAnnotation { iri, .. } => (
            r().text("Label and comment of ")
                .entity(iri)
                .text(" look swapped or empty"),
            pitfall(finding.rule),
        ),
        FindingKind::NamingConvention { majority, iris } => (
            entity_list(r(), iris).text(format!(
                " {} not named in {majority} like the others",
                if iris.len() == 1 { "is" } else { "are" }
            )),
            pitfall(finding.rule),
        ),
        FindingKind::AnnotationValues {
            subject,
            property,
            lang,
            values,
        } => match lang {
            Some(lang) => (
                r().entity(subject)
                    .text(if lang.is_empty() {
                        format!(" has {} values without a language tag of ", values.len())
                    } else {
                        format!(" has {} values @{lang} of ", values.len())
                    })
                    .entity(property),
                r().text("A label is functional per language: keep one."),
            ),
            None => (
                r().text("The same annotation of ")
                    .entity(subject)
                    .text(format!(
                        " is in {} ontologies",
                        values
                            .iter()
                            .flatten()
                            .map(|id| id.doc)
                            .collect::<std::collections::BTreeSet<_>>()
                            .len()
                    )),
                r(),
            ),
        },
        FindingKind::MissingOntologyIri => (
            r().text("The document has no ontology IRI"),
            pitfall(finding.rule),
        ),
        FindingKind::Document => {
            let message = match finding.rule {
                ids::MODELING_MISSING_DISJOINTNESS => {
                    r().text("The ontology has no disjointness axioms")
                }
                ids::MODELING_IRI_FILE_EXTENSION => {
                    r().text("The ontology IRI ends with a file extension")
                }
                _ => r(),
            };
            (message, pitfall(finding.rule))
        }
    }
}

fn pitfall(rule: &str) -> RichText {
    match analysis::rule_info(rule) {
        Some(info) => {
            // Why it is a problem; the rule's description where it has no reason.
            let mut text = RichText::new().text(info.why.unwrap_or(info.description));
            if let Some(p) = info.pitfall {
                text = text.text(format!(" OOPS! {p}."));
            }
            text
        }
        None => RichText::new(),
    }
}

/// The diagnostic of `finding` with severity `severity`.
pub(crate) fn diagnostic(
    finding: &Arc<Finding>,
    severity: Severity,
    locator: &Locator<'_>,
    cx: &FixContext<'_>,
) -> Diagnostic {
    let (message, detail) = words(finding, cx);
    let locations: Vec<_> = finding
        .targets
        .iter()
        .flat_map(|t| locator.all(t))
        .collect();
    Diagnostic {
        id: format!("{:016x}", finding.id().0),
        rule: finding.rule,
        severity,
        locations,
        message,
        detail,
        related: finding.related.iter().map(|t| locator.locate(t)).collect(),
        fixes: Vec::new(),
        suppressible: false,
        origin: Origin::Finding(Arc::clone(finding)),
    }
}

/// `true` for a finding that has a place: a finding without targets is not shown.
pub(crate) fn shown(finding: &Finding) -> bool {
    !finding.targets.is_empty()
}
