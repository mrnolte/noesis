//! What one document of the project gives: header, prefixes, imports and document-wide pitfalls.

use std::collections::HashMap;

use model::facts::{self, Shape, Value};
use model::{AxiomId, ComponentKind, DocId, Document, Iri, OntologyId, Snapshot};

use super::{finding, subject};
use crate::context::Import;
use crate::engine::{Analysis, DocCounts};
use crate::finding::{Finding, FindingKind, HeaderPart, Target};
use crate::names;
use crate::rule::ids;

/// A document of the project.
pub(super) struct Checked<'a> {
    analysis: &'a Analysis,
    snapshot: &'a Snapshot,
    doc: DocId,
    document: &'a Document,
    key: String,
    counts: Option<&'a DocCounts>,
    ontology: Option<OntologyId>,
    /// The annotations of the ontology.
    annotations: Vec<(AxiomId, Iri, Value)>,
}

type Check = fn(&Checked<'_>, &'static str, &mut Vec<Finding>);

/// The rules, each with its check.
pub(super) const RULES: &[(&str, Check)] = &[
    (ids::PROJECT_MISSING_ONTOLOGY_IRI, missing_ontology_iri),
    (ids::PROJECT_DUPLICATE_ONTOLOGY_IRI, duplicate_ontology_iri),
    (ids::PROJECT_DUPLICATE_VERSION_IRI, duplicate_version_iri),
    (ids::META_VERSION_MISMATCH, version_mismatch),
    (ids::META_NO_LICENSE, no_license),
    (ids::MODELING_IRI_FILE_EXTENSION, file_extension),
    (ids::MODELING_MISSING_DISJOINTNESS, missing_disjointness),
    (ids::MODELING_NAMING_CONVENTION, naming_convention),
    (ids::PREFIX_UNUSED, unused_prefix),
    (ids::PREFIX_DUPLICATE_NAMESPACE, duplicate_namespace),
    (
        ids::PREFIX_FROM_UNRESOLVED_IMPORT,
        prefix_of_unresolved_import,
    ),
    (ids::PROJECT_IMPORT_CYCLE, import_cycle),
    (ids::IMPORT_UNUSED, unused_import),
];

/// What one document of the project gives.
pub(crate) fn document(analysis: &Analysis, snapshot: &Snapshot, doc: DocId) -> Vec<Finding> {
    let mut out = Vec::new();
    if !analysis.context().project.contains(&doc) {
        return out;
    }
    let Some(document) = snapshot.document(doc) else {
        return out;
    };
    let store = document.store();
    let checked = Checked {
        analysis,
        snapshot,
        doc,
        document,
        key: doc.raw().to_string(),
        counts: analysis.counts.get(&doc),
        ontology: store.ontology_ids().next().map(|(_, id)| id.clone()),
        annotations: store
            .by_kind(ComponentKind::OntologyAnnotation)
            .filter_map(|key| match facts::shape(&store.get(key)?.component) {
                Shape::OntologyAnnotation { property, value } => {
                    Some((AxiomId { doc, key }, property, value))
                }
                _ => None,
            })
            .collect(),
    };
    for (rule, check) in RULES {
        check(&checked, rule, &mut out);
    }
    // The ontology is a subject of annotations too.
    if let Some(iri) = checked.ontology_iri() {
        subject::functional_values(
            doc,
            iri,
            &checked.annotations,
            &analysis.context().labels,
            &mut out,
        );
    }
    out
}

impl Checked<'_> {
    fn ontology_iri(&self) -> Option<&Iri> {
        self.ontology.as_ref()?.iri.as_ref()
    }

    /// Its header; the document as a whole without an ontology IRI.
    fn header(&self) -> Target {
        match self.ontology_iri() {
            Some(_) => Target::Header {
                doc: self.doc,
                part: HeaderPart::OntologyIri,
            },
            None => Target::Document(self.doc),
        }
    }

    fn imports(&self) -> &[Import] {
        self.analysis
            .context()
            .imports
            .get(&self.doc)
            .map(|imports| &imports[..])
            .unwrap_or_default()
    }

    /// Its prefixes with their namespaces, without the built-in ones.
    fn prefixes(&self) -> impl Iterator<Item = (&str, &str)> {
        self.document
            .prefixes()
            .iter()
            .filter(|(_, namespace)| !names::is_built_in(namespace))
    }

    fn uses(&self, namespace: &str) -> bool {
        self.counts.is_some_and(|c| c.uses_namespace(namespace))
    }

    /// The finding of `rule` at the prefix `name`.
    fn at_prefix(&self, rule: &'static str, name: &str, kind: FindingKind) -> Finding {
        let at = Target::Prefix {
            doc: self.doc,
            name: name.to_owned(),
        };
        finding(rule, format!("{}|{name}", self.key), vec![at], kind)
    }

    /// The finding of `rule` at the import `import`; `None` if the document does not state it.
    fn at_import(&self, rule: &'static str, import: &Import) -> Option<Finding> {
        let component = AxiomId {
            doc: self.doc,
            key: self.document.store().import_of(&import.iri)?,
        };
        Some(finding(
            rule,
            format!("{}|{}", self.key, import.iri),
            vec![Target::Component {
                id: component,
                iri: Some(model::iri(&import.iri)),
            }],
            FindingKind::UnusedImport {
                import: import.iri.clone(),
                component,
            },
        ))
    }
}

/// No ontology IRI (P38, P39).
fn missing_ontology_iri(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if d.ontology_iri().is_none() {
        out.push(finding(
            rule,
            d.key.clone(),
            vec![Target::Document(d.doc)],
            FindingKind::MissingOntologyIri,
        ));
    }
}

/// The ontology IRI of another document of the project, shown at every header.
fn duplicate_ontology_iri(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    duplicate(d, rule, HeaderPart::OntologyIri, |id| id.iri.as_ref(), out);
}

/// The version IRI of another document of the project, shown at every header.
fn duplicate_version_iri(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    duplicate(d, rule, HeaderPart::VersionIri, |id| id.viri.as_ref(), out);
}

fn duplicate(
    d: &Checked<'_>,
    rule: &'static str,
    part: HeaderPart,
    iri: fn(&OntologyId) -> Option<&Iri>,
    out: &mut Vec<Finding>,
) {
    let Some(mine) = d.ontology.as_ref().and_then(iri) else {
        return;
    };
    let others: Vec<Target> = d
        .analysis
        .context()
        .project
        .iter()
        .filter(|other| **other != d.doc)
        .filter(|other| {
            d.snapshot.document(**other).is_some_and(|other| {
                other
                    .store()
                    .ontology_ids()
                    .any(|(_, id)| iri(id) == Some(mine))
            })
        })
        .map(|other| Target::Header { doc: *other, part })
        .collect();
    if !others.is_empty() {
        let mut f = finding(
            rule,
            format!("{}|{mine}", d.key),
            vec![Target::Header { doc: d.doc, part }],
            FindingKind::Entities {
                iris: vec![mine.clone()],
                axioms: Vec::new(),
            },
        );
        f.related = others;
        out.push(f);
    }
}

/// `owl:versionInfo` names another version than the version IRI.
fn version_mismatch(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if let Some(version_iri) = d.ontology.as_ref().and_then(|o| o.viri.clone())
        && let Some(span) = names::version_span(&version_iri)
        && let Some((annotation, _, value)) = d
            .annotations
            .iter()
            .find(|(_, p, _)| &**p == model::vocab::OWL_VERSION_INFO)
        && let Some(info) = value.text()
        && !names::same_version(info.trim(), &version_iri[span.clone()])
    {
        let mut f = finding(
            rule,
            d.key.clone(),
            vec![Target::Header {
                doc: d.doc,
                part: HeaderPart::VersionIri,
            }],
            FindingKind::VersionMismatch {
                version: version_iri[span.clone()].to_owned(),
                span,
                info: info.trim().to_owned(),
                annotation: *annotation,
                version_iri: version_iri.clone(),
            },
        );
        f.related.push(Target::Literal {
            id: *annotation,
            text: info.into(),
        });
        out.push(f);
    }
}

/// An ontology without a license (P41).
fn no_license(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let licensed = d
        .annotations
        .iter()
        .any(|(_, p, _)| names::LICENSE_PROPERTIES.contains(&&**p));
    if d.ontology_iri().is_some() && !licensed {
        out.push(finding(
            rule,
            d.key.clone(),
            vec![d.header()],
            FindingKind::NoLicense,
        ));
    }
}

/// An ontology IRI with a file extension (P36).
fn file_extension(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if d.ontology_iri()
        .is_some_and(|iri| names::has_file_extension(iri))
    {
        out.push(finding(
            rule,
            d.key.clone(),
            vec![d.header()],
            FindingKind::Document,
        ));
    }
}

/// Classes, but none disjoint from another (P10).
fn missing_disjointness(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let store = d.document.store();
    if store.count(ComponentKind::DeclareClass) >= 2
        && store.count(ComponentKind::DisjointClasses) == 0
        && store.count(ComponentKind::DisjointUnion) == 0
    {
        out.push(finding(
            rule,
            d.key.clone(),
            vec![d.header()],
            FindingKind::Document,
        ));
    }
}

/// An entity named by another convention than most (P22): one finding per entity, each at its own place.
fn naming_convention(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let Some(conventions) = d.counts.map(|counts| &counts.conventions) else {
        return;
    };
    let Some((majority, _)) = conventions
        .iter()
        .max_by(|a, b| a.1.len().cmp(&b.1.len()).then(b.0.cmp(a.0)))
    else {
        return;
    };
    let others = conventions.iter().filter(|(c, _)| *c != majority);
    for iri in others.flat_map(|(_, iris)| iris) {
        out.push(finding(
            rule,
            format!("{}|{iri}", d.key),
            vec![Target::Entity {
                doc: d.doc,
                iri: iri.clone(),
            }],
            FindingKind::NamingConvention {
                majority,
                iris: vec![iri.clone()],
            },
        ));
    }
}

/// A prefix whose namespace nothing uses, unless the settings allow it.
fn unused_prefix(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let empty = d.analysis.context().unused_empty_prefix;
    // The list for the fix that removes them all comes from here too: what is allowed stays.
    let unused: Vec<(&str, &str)> = d
        .prefixes()
        .filter(|(name, _)| !(empty && name.is_empty()))
        .filter(|(_, namespace)| !d.uses(namespace))
        .collect();
    let mut all: Vec<String> = unused.iter().map(|(name, _)| (*name).to_owned()).collect();
    all.sort();
    for (name, namespace) in unused {
        let kind = FindingKind::UnusedPrefix {
            name: name.to_owned(),
            namespace: namespace.to_owned(),
            unused: all.clone(),
        };
        out.push(d.at_prefix(rule, name, kind));
    }
}

/// A prefix for the namespace of an earlier one.
fn duplicate_namespace(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let mut seen: HashMap<&str, &str> = HashMap::new();
    for (name, namespace) in d.prefixes() {
        let Some(other) = seen.get(namespace) else {
            seen.insert(namespace, name);
            continue;
        };
        let kind = FindingKind::DuplicateNamespace {
            name: name.to_owned(),
            other: (*other).to_owned(),
            namespace: namespace.to_owned(),
        };
        let mut f = d.at_prefix(rule, name, kind);
        f.related.push(Target::Prefix {
            doc: d.doc,
            name: (*other).to_owned(),
        });
        out.push(f);
    }
}

/// A prefix for the namespace of an import that does not resolve.
fn prefix_of_unresolved_import(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let unresolved: Vec<&str> = d.analysis.context().unresolved(d.doc).collect();
    for (name, namespace) in d.prefixes() {
        let stem = namespace.trim_end_matches(['#', '/']);
        let import = unresolved.iter().find(|import| {
            let import = import.trim_end_matches(['#', '/']);
            !stem.is_empty()
                && (import == stem
                    || import
                        .strip_prefix(stem)
                        .is_some_and(|rest| rest.starts_with(['/', '#'])))
        });
        if let Some(import) = import {
            let kind = FindingKind::PrefixOfUnresolvedImport {
                name: name.to_owned(),
                namespace: namespace.to_owned(),
                import: (*import).to_owned(),
                unused: !d.uses(namespace),
            };
            out.push(d.at_prefix(rule, name, kind));
        }
    }
}

/// An import whose closure leads back to the document, itself included.
fn import_cycle(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let leads_back = |target: DocId| target == d.doc || d.analysis.closure(target).contains(&d.doc);
    for import in d.imports() {
        if import.doc.is_some_and(leads_back) {
            out.extend(d.at_import(rule, import));
        }
    }
}

/// An import none of whose entities the document uses.
fn unused_import(d: &Checked<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    for import in d.imports() {
        let hits = d.counts.and_then(|c| c.imports.get(&import.iri));
        if import.doc.is_some_and(|target| target != d.doc) && hits.is_none_or(|hits| *hits == 0) {
            out.extend(d.at_import(rule, import));
        }
    }
}
