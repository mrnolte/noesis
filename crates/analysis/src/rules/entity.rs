//! What one IRI gives in each document of the project that mentions it.

use model::{AxiomId, DocId, EntityKind, Iri, Snapshot};

use super::{declarations, finding, pitfalls, uses_in};
use crate::engine::Analysis;
use crate::finding::{Finding, FindingKind, Target};
use crate::names;
use crate::rule::ids;

/// An IRI in a document that mentions it.
pub(super) struct Mention<'a> {
    analysis: &'a Analysis,
    snapshot: &'a Snapshot,
    doc: DocId,
    iri: &'a Iri,
    key: String,
    /// The import closure of the document.
    closure: Vec<DocId>,
    /// The declarations of the IRI in the closure.
    declared: Vec<(DocId, EntityKind, AxiomId)>,
}

type Check = fn(&Mention<'_>, &'static str, &mut Vec<Finding>);

/// The rules, each with its check.
pub(super) const RULES: &[(&str, Check)] = &[
    (ids::OWL_UNDECLARED_ENTITY, undeclared),
    (ids::OWL_DEPRECATED_USAGE, deprecated),
    (ids::OWL_PUNNING, punned),
    (ids::MODELING_NAMESPACE_HIJACKING, hijacked),
];

/// What one IRI gives: undeclared, deprecated, punned, hijacked, and the pitfalls of the entity it names.
pub(crate) fn entity(analysis: &Analysis, snapshot: &Snapshot, iri: &Iri) -> Vec<Finding> {
    let mut out = Vec::new();
    if names::is_built_in(iri) {
        return out;
    }
    for doc in &analysis.context().project {
        let Some(document) = snapshot.document(*doc) else {
            continue;
        };
        if !document.store().mentions(iri) {
            continue;
        }
        let closure = analysis.closure(*doc);
        let mention = Mention {
            analysis,
            snapshot,
            doc: *doc,
            iri,
            key: format!("{}|{iri}", doc.raw()),
            declared: declarations(snapshot, &closure, iri),
            closure,
        };
        for (rule, check) in RULES {
            check(&mention, rule, &mut out);
        }
        let mut kinds: Vec<EntityKind> = mention.kinds_here().collect();
        kinds.dedup();
        for kind in kinds {
            pitfalls::pitfalls(analysis, snapshot, *doc, iri, kind, &mut out);
        }
    }
    out
}

impl Mention<'_> {
    /// The kinds the document itself declares the IRI as.
    fn kinds_here(&self) -> impl Iterator<Item = EntityKind> {
        self.declared
            .iter()
            .filter(|(doc, _, _)| *doc == self.doc)
            .map(|(_, kind, _)| *kind)
    }

    /// Whether the IRI names an ontology and no term: the document neither declares nor uses it as an entity, but imports
    /// it, or an ontology of its closure has it as its own or as that of its version.
    fn names_only_an_ontology(&self) -> bool {
        if self.kinds_here().next().is_some()
            || !uses_in(self.snapshot, self.doc, self.iri, false).is_empty()
        {
            return false;
        }
        let imported = self.analysis.context().imports.get(&self.doc);
        let mut documents = self
            .closure
            .iter()
            .filter_map(|d| self.snapshot.document(*d));
        imported.is_some_and(|imports| imports.iter().any(|import| import.iri == **self.iri))
            || documents.any(|document| {
                let mut ids = document.store().ontology_ids();
                ids.any(|(_, id)| [&id.iri, &id.viri].contains(&&Some(self.iri.clone())))
            })
    }

    fn at(&self) -> Vec<Target> {
        vec![Target::Entity {
            doc: self.doc,
            iri: self.iri.clone(),
        }]
    }

    fn components(&self, used: &[(AxiomId, EntityKind)]) -> Vec<Target> {
        used.iter()
            .map(|(id, _)| Target::Component {
                id: *id,
                iri: Some(self.iri.clone()),
            })
            .collect()
    }
}

/// Used, but declared nowhere in the closure (P34, P35).
fn undeclared(m: &Mention<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if !m.declared.is_empty() {
        return;
    }
    let used = uses_in(m.snapshot, m.doc, m.iri, false);
    if let Some((_, kind)) = used.first() {
        out.push(finding(
            rule,
            m.key.clone(),
            m.components(&used),
            FindingKind::Undeclared {
                iri: m.iri.clone(),
                kind: *kind,
                similar: similar(m.analysis, m.snapshot, &m.closure, m.iri, *kind),
                doc: m.doc,
            },
        ));
    }
}

/// Used although deprecated.
fn deprecated(m: &Mention<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let Some(annotations) = m.analysis.index.annotations.get(m.iri) else {
        return;
    };
    if annotations.deprecated.is_empty() {
        return;
    }
    let used = uses_in(m.snapshot, m.doc, m.iri, true);
    if !used.is_empty() {
        out.push(finding(
            rule,
            m.key.clone(),
            m.components(&used),
            FindingKind::Deprecated {
                iri: m.iri.clone(),
                replacement: annotations.replaced_by.values().next().cloned(),
            },
        ));
    }
}

/// Declared here, and as several kinds in the closure.
fn punned(m: &Mention<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if m.kinds_here().next().is_none() {
        return;
    }
    let mut kinds: Vec<(EntityKind, AxiomId)> = Vec::new();
    for (_, kind, id) in &m.declared {
        if !kinds.iter().any(|(k, _)| k == kind) {
            kinds.push((*kind, *id));
        }
    }
    if kinds.len() > 1 {
        out.push(finding(
            rule,
            m.key.clone(),
            m.at(),
            FindingKind::Punning {
                iri: m.iri.clone(),
                kinds,
            },
        ));
    }
}

/// In the namespace of an imported ontology that does not declare it (P40). What names an ontology is no term.
fn hijacked(m: &Mention<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let Some(owner) = m.analysis.owners.get(names::namespace(m.iri)) else {
        return;
    };
    if *owner != m.doc
        && m.closure.contains(owner)
        && m.snapshot
            .document(*owner)
            .is_some_and(|d| d.store().declarations(m.iri).next().is_none())
        && !m.names_only_an_ontology()
    {
        let mut f = finding(
            rule,
            m.key.clone(),
            m.at(),
            FindingKind::Entities {
                iris: vec![m.iri.clone()],
                axioms: Vec::new(),
            },
        );
        f.related.push(Target::Document(*owner));
        out.push(f);
    }
}

/// Declared entities of the project documents in `closure` with a name similar to `iri`'s, the closest first (at most
/// three).
fn similar(
    analysis: &Analysis,
    snapshot: &Snapshot,
    closure: &[DocId],
    iri: &Iri,
    kind: EntityKind,
) -> Vec<Iri> {
    let name = names::local_name(iri);
    let mut candidates: Vec<(usize, Iri)> = Vec::new();
    for doc in closure
        .iter()
        .filter(|d| analysis.context().project.contains(d))
    {
        let Some(document) = snapshot.document(*doc) else {
            continue;
        };
        for (k, candidate) in document.store().declared_iris() {
            if k != kind || candidate == iri {
                continue;
            }
            if let Some(score) = names::similar(name, names::local_name(candidate))
                && !candidates.iter().any(|(_, c)| c == candidate)
            {
                candidates.push((score, candidate.clone()));
            }
        }
    }
    candidates.sort();
    candidates.into_iter().take(3).map(|(_, iri)| iri).collect()
}
