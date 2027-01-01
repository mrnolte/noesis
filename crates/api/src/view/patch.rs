//! View patches contain the complete group order and only the requested row contents.
//! Retaining unchanged row objects preserves UI focus, folding and editing without resending large views.

use std::collections::BTreeSet;

use model::{DocId, Snapshot};
use serde::Serialize;
use specta::Type;
use syntax::Sources;

use super::ontology::CachedCopy;
use super::{
    DocRef, EntityKindDto, FieldKind, ImportRow, ImportSource, IndirectImport, Metric, NameDto,
    PrefixRow, Row, general_class_axiom_rows, view_entity_rows, view_ontology,
};
use crate::dto::{AxiomIdDto, DocIdDto, RevisionDto};
use crate::error::ApiError;
use crate::message::Message;
use crate::project::ProjectState;

/// The order of a section's groups.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SectionOrder {
    /// The id of the section.
    pub id: String,
    /// The title.
    pub title: Message,
    /// The groups.
    pub groups: Vec<GroupOrder>,
}

/// The rows of a group, by id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct GroupOrder {
    /// The id of the group.
    pub id: String,
    /// The title.
    pub title: Message,
    /// What its add row takes.
    pub add: Option<FieldKind>,
    /// The ids of its rows, in order.
    pub ids: Vec<AxiomIdDto>,
}

/// An entity view without the rows the UI has already: everything but the rows, which come only for the ids asked
/// for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntityPatch {
    /// The revision.
    pub revision: RevisionDto,
    /// The entity's IRI.
    pub iri: String,
    /// Its short name.
    pub name: String,
    /// The name it shows.
    pub shown: NameDto,
    /// Its kinds.
    pub kinds: Vec<EntityKindDto>,
    /// Whether an editable document declares it.
    pub editable: bool,
    /// The read-only ontology it comes from.
    pub imported_from: Option<super::ImportedFrom>,
    /// The documents the view collects from.
    pub documents: Vec<DocRef>,
    /// As [`EntityView::outside`](super::EntityView::outside).
    pub outside: Vec<DocIdDto>,
    /// The sections with the row ids of each group.
    pub sections: Vec<SectionOrder>,
    /// The rows asked for that the view still has.
    pub rows: Vec<Row>,
}

/// An ontology view without the rows the UI has already. Imports, prefixes and indirect imports come whole: they
/// are few.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct OntologyPatch {
    /// The revision.
    pub revision: RevisionDto,
    /// The document.
    pub doc: DocRef,
    /// The format of its file.
    pub format: String,
    /// Whether its rows move in its text, as [`OntologyView::reorder`](super::OntologyView::reorder) says.
    pub reorder: bool,
    /// The ontology IRI.
    pub ontology_iri: Option<String>,
    /// The version IRI.
    pub version_iri: Option<String>,
    /// The figures.
    pub metrics: Vec<Metric>,
    /// The ids of the ontology annotations, in order.
    pub annotations: Vec<AxiomIdDto>,
    /// The direct imports.
    pub imports: Vec<ImportRow>,
    /// The rest of the closure.
    pub indirect_imports: Vec<IndirectImport>,
    /// The prefixes.
    pub prefixes: Vec<PrefixRow>,
    /// The ids of the general class axioms, in order.
    pub general_class_axioms: Vec<AxiomIdDto>,
    /// The documents the view refers to.
    pub documents: Vec<DocRef>,
    /// The annotation and general class axiom rows asked for that the view still has.
    pub rows: Vec<Row>,
    /// How the document came into the project.
    pub source: Option<ImportSource>,
    /// For a web import: its copy in the cache.
    pub cached: Option<CachedCopy>,
}

/// The patch of the view of entity `iri` with the rows of `ids`.
pub(crate) fn entity_patch(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    iri: &str,
    ids: &[AxiomIdDto],
    cache: &std::sync::Mutex<super::PlaceCache>,
) -> Result<EntityPatch, ApiError> {
    let wanted: BTreeSet<AxiomIdDto> = ids.iter().copied().collect();
    let view = view_entity_rows(state, snapshot, sources, iri, Some(&wanted), Some(cache))?;
    let mut rows = Vec::new();
    let sections = view
        .sections
        .into_iter()
        .map(|section| SectionOrder {
            id: section.id,
            title: section.title,
            groups: section
                .groups
                .into_iter()
                .map(|group| GroupOrder {
                    id: group.id,
                    title: group.title,
                    add: group.add,
                    ids: group
                        .rows
                        .into_iter()
                        .map(|row| {
                            let id = row.id;
                            if wanted.contains(&id) {
                                rows.push(row);
                            }
                            id
                        })
                        .collect(),
                })
                .collect(),
        })
        .collect();
    Ok(EntityPatch {
        revision: view.revision,
        iri: view.iri,
        name: view.name,
        shown: view.shown,
        kinds: view.kinds,
        editable: view.editable,
        imported_from: view.imported_from,
        documents: view.documents,
        outside: view.outside,
        sections,
        rows,
    })
}

/// The patch of the view of document `doc` with the rows of `ids`.
pub(crate) fn ontology_patch(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    doc: DocId,
    ids: &[AxiomIdDto],
    derived: &super::DocDerived,
) -> Result<OntologyPatch, ApiError> {
    let view = view_ontology(state, snapshot, sources, doc, derived)?;
    let wanted: BTreeSet<AxiomIdDto> = ids.iter().copied().collect();
    let mut rows = Vec::new();
    let mut order = |list: Vec<Row>| -> Vec<AxiomIdDto> {
        list.into_iter()
            .map(|row| {
                let id = row.id;
                if wanted.contains(&id) {
                    rows.push(row);
                }
                id
            })
            .collect()
    };
    let annotations = order(view.header.annotations);
    // Long lists contain only their first page; build requested GCA rows independently of that page.
    let general_class_axioms = view.general_class_axiom_ids;
    let gcas: Vec<AxiomIdDto> = general_class_axioms
        .iter()
        .filter(|id| wanted.contains(id))
        .copied()
        .collect();
    rows.extend(general_class_axiom_rows(
        state, snapshot, sources, doc, &gcas,
    )?);
    Ok(OntologyPatch {
        revision: view.revision,
        doc: view.doc,
        format: view.format,
        reorder: view.reorder,
        ontology_iri: view.header.ontology_iri,
        version_iri: view.header.version_iri,
        metrics: view.header.metrics,
        annotations,
        imports: view.imports,
        indirect_imports: view.indirect_imports,
        prefixes: view.prefixes,
        general_class_axioms,
        documents: view.documents,
        rows,
        source: view.source,
        cached: view.cached,
    })
}
