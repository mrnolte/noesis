//! What the context popup shows: an entity with its kinds, the declaring
//! ontology, whether it is imported or deprecated, its annotations as „property grey, content below“, a short form
//! of its description and its number of usages; an IRI without entity with its namespace; a namespace of a prefix
//! with its usages; a document with title, IRIs, file, source, axioms and status; the import paths of an import.
//! The problem area follows with the diagnostics.

use std::collections::{BTreeSet, HashMap};

use analysis::names::REPLACEMENT_PROPERTIES;
use model::frame::{Slot, place};
use model::{AxiomId, Component, ComponentKind, DocId, EntityKind, Snapshot, tokens};
use serde::Serialize;
use specta::Type;
use syntax::Sources;

use super::ontology::{
    CachedCopy, all_paths, doc_source, import_info, indirect_imports, source, title,
};
use super::order::Place;
use super::{
    AnnotationCell, DocRef, EntityKindDto, ImportInfo, ImportSource, ImportedFrom, Imports,
    NameDto, ShortNames, TokenDto, annotation_cell, document_name, entity_scope_of, name_of,
    slot_title, token_dtos,
};
use crate::dto::{AxiomIdDto, DocIdDto, RevisionDto};
use crate::error::ApiError;
use crate::literal::Literals;
use crate::message::Message;
use crate::project::ProjectState;

/// How many axioms of the description the popup of an entity shows.
pub const POPUP_AXIOMS: usize = 3;

/// An entity or IRI in the context popup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ReferenceView {
    /// The revision.
    pub revision: RevisionDto,
    /// Whether a document it reads has no source text yet, which follows after opening: source order,
    /// stale marks and source lines are missing until a `ModelChanged` names its text.
    pub partial: bool,
    /// The IRI.
    pub iri: String,
    /// Its short name.
    pub name: String,
    /// The name it shows in the popup's head.
    pub shown: NameDto,
    /// The declared kinds; none for an IRI that is no entity of the closure.
    pub kinds: Vec<EntityKindDto>,
    /// The document that declares it (the first in the closure).
    pub declared_in: Option<DocRef>,
    /// Whether an editable document declares it.
    pub editable: bool,
    /// The read-only ontology it comes from, if only read-only documents declare it.
    pub imported_from: Option<ImportedFrom>,
    /// Whether it has `owl:deprecated true`.
    pub deprecated: bool,
    /// Its annotations, in the order the settings give; of a deprecated entity first its replacement and that it is
    /// deprecated.
    pub annotations: Vec<ReferenceAnnotation>,
    /// The first [`POPUP_AXIOMS`] axioms of its description, in the order of the view.
    pub axioms: Vec<PopupAxiom>,
    /// How many more axioms its description has.
    pub more_axioms: usize,
    /// How many usages it has.
    pub usages: usize,
    /// The namespace of the IRI: the longest namespace of a prefix it lies in, else everything up to its last `#`
    /// or `/`.
    pub namespace: String,
    /// Indirect import paths to the declaring document. A direct import is already visible in the header.
    pub paths: Vec<Vec<PathStep>>,
}

/// An axiom of the description in the popup of an entity: its group and what its row shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PopupAxiom {
    /// The title of its group, e.g. „SubClass Of“.
    pub group: Message,
    /// What the row shows.
    pub tokens: Vec<TokenDto>,
}

/// An annotation of an entity in the context popup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ReferenceAnnotation {
    /// The annotation assertion.
    pub id: AxiomIdDto,
    /// Whether it can be edited in place.
    pub editable: bool,
    /// Property and value.
    pub cell: AnnotationCell,
}

/// A document in the context popup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct DocumentView {
    /// The revision.
    pub revision: RevisionDto,
    /// The document.
    pub doc: DocRef,
    /// Its title (`dcterms:title`, `dc:title`, `rdfs:label`).
    pub title: Option<String>,
    /// Its ontology IRI.
    pub ontology_iri: Option<String>,
    /// Its version IRI.
    pub version_iri: Option<String>,
    /// The format of its file.
    pub format: String,
    /// How many components it has.
    pub components: usize,
    /// How it came into the project: how an import resolved to it; `None` if no import
    /// leads to it (a file of the project).
    pub source: Option<ImportSource>,
    /// For a web import: its copy in the cache.
    pub cached: Option<CachedCopy>,
    /// Its ontology annotations of the properties [`POPUP_ANNOTATIONS`].
    pub annotations: Vec<ReferenceAnnotation>,
}

/// The annotation properties the popup of an ontology lists: those the settings order come first, the others in this
/// order.
pub const POPUP_ANNOTATIONS: [&str; 14] = [
    model::rdfs!("label"),
    "http://purl.org/dc/terms/title",
    "http://purl.org/dc/elements/1.1/title",
    model::rdfs!("comment"),
    "http://purl.org/dc/terms/description",
    "http://purl.org/dc/elements/1.1/description",
    model::vocab::DCTERMS_CREATOR,
    "http://purl.org/dc/elements/1.1/creator",
    "http://purl.org/dc/terms/contributor",
    "http://purl.org/dc/elements/1.1/contributor",
    "http://purl.org/dc/terms/license",
    "http://purl.org/dc/terms/rights",
    model::owl!("versionInfo"),
    model::rdfs!("seeAlso"),
];

/// A namespace of a prefix in the context popup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct NamespaceView {
    /// The revision.
    pub revision: RevisionDto,
    /// The document whose prefix it is.
    pub doc: DocRef,
    /// The prefixes of the document with this namespace.
    pub prefixes: Vec<String>,
    /// The namespace IRI.
    pub namespace: String,
    /// How many different IRIs of the document lie in it.
    pub usages: usize,
}

/// An import in the context popup: its status and the paths selected by [`view_import_paths`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ImportPathsView {
    /// The revision.
    pub revision: RevisionDto,
    /// The imported IRI.
    pub iri: String,
    /// The loaded document it resolved to.
    pub doc: Option<DocRef>,
    /// How it resolved.
    pub source: ImportSource,
    /// Title, file, reason, figures.
    pub info: ImportInfo,
    /// The direct import's own edge, or the indirect import's paths (at most [`super::MAX_PATHS`]).
    pub paths: Vec<Vec<PathStep>>,
    /// The import leads back to a document on its path.
    pub cycle: bool,
}

/// One import on an import path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PathStep {
    /// The imported IRI.
    pub iri: String,
    /// The document it resolved to.
    pub doc: Option<DocIdDto>,
    /// Its short name: the document's, else the last segment of the IRI.
    pub name: String,
}

/// The place of the annotations of `property` in the popup of a deprecated entity, before the order of the settings:
/// what replaces it, that it is deprecated, then all others.
fn deprecation_place(property: &str) -> usize {
    REPLACEMENT_PROPERTIES
        .iter()
        .chain(&[model::vocab::OWL_DEPRECATED])
        .position(|p| *p == property)
        .unwrap_or(usize::MAX)
}

/// The popup of `iri` over [`entity_scope_of`]: the current closure if it mentions the IRI, else all documents.
pub(crate) fn view_reference(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    iri_text: &str,
    from: Option<DocId>,
) -> ReferenceView {
    let iri = model::iri(iri_text);
    let scope = entity_scope_of(state, snapshot, sources, &iri);
    let literals = Literals::new(snapshot, &scope);
    let order = state.order();
    let mut kinds: BTreeSet<EntityKind> = BTreeSet::new();
    let mut declared_in = None;
    let mut editable = false;
    let mut annotations: Vec<((usize, Place), ReferenceAnnotation)> = Vec::new();
    let mut described: Vec<(usize, String, PopupAxiom)> = Vec::new();
    let mut usages = 0;
    let mut deprecated = false;
    for (nth, doc) in scope.iter().enumerate() {
        let Some(document) = snapshot.document(*doc) else {
            continue;
        };
        let store = document.store();
        let text = sources.get(*doc).map(|source| source.as_ref());
        for (kind, _) in store.declarations(&iri) {
            kinds.insert(kind);
            editable |= document.editable().is_editable();
            if declared_in.is_none() {
                declared_in = Some(document);
            }
        }
        for key in store.by_iri(&iri) {
            let Some(comp) = store.get(key) else {
                continue;
            };
            if model::annotation::assertion_subject(&comp.component).as_deref() == Some(iri_text)
                && let Some(annotation) = model::annotation::of_component(&comp.component)
            {
                if let model::facts::Shape::AnnotationAssertion {
                    property, value, ..
                } = model::facts::shape(&comp.component)
                {
                    deprecated |= model::facts::deprecates(&property, &value);
                }
                let shown = ReferenceAnnotation {
                    id: AxiomId { doc: *doc, key }.into(),
                    editable: document.editable().is_editable(),
                    cell: annotation_cell(annotation, document.prefixes(), &literals),
                };
                let place = order.place(nth, text, key, &comp.component);
                annotations.push(((deprecation_place(&annotation.ap.0), place), shown));
                continue;
            }
            let placement = place(comp, &iri, document.prefixes());
            match (placement.kind, placement.slot) {
                (_, Slot::Usage) => usages += 1,
                (Some(kind), slot) => {
                    if let Some((at, group)) = slot_title(kind, slot) {
                        let order = group_order(kind, at);
                        described.push((
                            order,
                            tokens::plain(&placement.tokens),
                            PopupAxiom {
                                group,
                                tokens: token_dtos(placement.tokens),
                            },
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    annotations.sort_by(|a, b| {
        let key = |((first, place), a): &((usize, Place), ReferenceAnnotation)| {
            (
                if deprecated { *first } else { 0 },
                *place,
                a.cell.property.text().to_owned(),
                a.cell.value.text.clone(),
                a.id,
            )
        };
        key(a).cmp(&key(b))
    });
    described.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let shorts = ShortNames::new(snapshot, state.imports.graph(snapshot).counts());
    let more_axioms = described.len().saturating_sub(POPUP_AXIOMS);
    let name_prefixes = declared_in
        .or_else(|| scope.first().and_then(|d| snapshot.document(*d)))
        .map(|d| d.prefixes().clone())
        .unwrap_or_default();
    let imported_from = declared_in
        .filter(|_| !editable)
        .map(|document| ImportedFrom::of(state, document));
    let paths = match (from, declared_in) {
        (Some(from), Some(declared)) if from != declared.id() => {
            path_steps(state, snapshot, sources, from, declared.id())
        }
        _ => Vec::new(),
    };
    ReferenceView {
        partial: false,
        revision: snapshot.revision().into(),
        iri: iri_text.to_owned(),
        name: shorts.of(&iri),
        shown: name_of(snapshot, iri_text, &state.names, &shorts),
        kinds: kinds.into_iter().map(EntityKindDto::from).collect(),
        declared_in: declared_in.map(|d| DocRef::of(state, d)),
        editable,
        imported_from,
        deprecated,
        annotations: annotations.into_iter().map(|(_, shown)| shown).collect(),
        axioms: described
            .into_iter()
            .take(POPUP_AXIOMS)
            .map(|(_, _, axiom)| axiom)
            .collect(),
        more_axioms,
        usages,
        namespace: namespace_of(iri_text, &name_prefixes),
        paths,
    }
}

/// Indirect import paths from `from` to `to` (at most [`super::MAX_PATHS`]), with the names of its steps.
fn path_steps(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    from: DocId,
    to: DocId,
) -> Vec<Vec<PathStep>> {
    let imports = Imports::new(state, snapshot, sources);
    let mut targets: HashMap<String, Option<DocId>> = HashMap::new();
    for of in imports.closure(from) {
        for edge in imports.of(of) {
            targets.entry(edge.iri).or_insert(edge.target);
        }
    }
    let mut of = |doc: DocId| -> Vec<(String, Option<DocId>)> {
        imports
            .of(doc)
            .into_iter()
            .map(|e| (e.iri, e.target))
            .collect()
    };
    all_paths(&mut of, from)
        .remove(&to)
        .unwrap_or_default()
        .iter()
        .filter(|path| path.len() > 1)
        .map(|path| {
            path.iter()
                .map(|iri| {
                    let target = targets.get(iri).copied().flatten();
                    PathStep {
                        iri: iri.clone(),
                        doc: target.map(DocIdDto::from),
                        name: target
                            .and_then(|t| snapshot.document(t))
                            .map_or_else(|| last_segment(iri), |d| document_name(d)),
                    }
                })
                .collect()
        })
        .collect()
}

/// The place of the group `at` of `kind` among all description groups, so the popup lists them as the view does.
fn group_order(kind: EntityKind, at: usize) -> usize {
    let kinds = [
        EntityKind::Class,
        EntityKind::ObjectProperty,
        EntityKind::DataProperty,
        EntityKind::AnnotationProperty,
        EntityKind::NamedIndividual,
        EntityKind::Datatype,
    ];
    kinds.iter().position(|k| *k == kind).unwrap_or(0) * 100 + at
}

/// The namespace of `iri`: the longest prefix namespace it lies in, else everything up to its last `#` or `/`.
fn namespace_of(iri: &str, prefixes: &model::Prefixes) -> String {
    prefixes
        .iter()
        .map(|(_, namespace)| namespace)
        .filter(|namespace| !namespace.is_empty() && iri.starts_with(namespace))
        .max_by_key(|namespace| namespace.len())
        .map(str::to_owned)
        .unwrap_or_else(|| match iri.rfind(['#', '/']) {
            Some(at) => iri[..=at].to_owned(),
            None => iri.to_owned(),
        })
}

/// The popup of document `doc`.
pub(crate) fn view_document(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    doc: DocId,
) -> Result<DocumentView, ApiError> {
    let document = snapshot
        .document(doc)
        .ok_or(ApiError::UnknownDocument(doc))?;
    let (ontology_iri, version_iri) = document
        .store()
        .ontology_ids()
        .next()
        .map(|(_, id)| {
            (
                id.iri.as_ref().map(ToString::to_string),
                id.viri.as_ref().map(ToString::to_string),
            )
        })
        .unwrap_or_default();
    let (source, cached) = doc_source(state, document);
    let literals = Literals::new(snapshot, &[doc]);
    let store = document.store();
    let order = state.order();
    let text = sources.get(doc).map(|source| source.as_ref());
    let mut annotations: Vec<((Place, usize), String, ReferenceAnnotation)> = store
        .by_kind(ComponentKind::OntologyAnnotation)
        .filter_map(|key| match &store.get(key)?.component {
            component @ Component::OntologyAnnotation(annotation) => {
                let at = POPUP_ANNOTATIONS
                    .iter()
                    .position(|p| *p == &*annotation.0.ap.0)?;
                let cell = annotation_cell(&annotation.0, document.prefixes(), &literals);
                Some((
                    (order.place(0, text, key, component), at),
                    model::annotation::parts(&annotation.0).value,
                    ReferenceAnnotation {
                        id: AxiomId { doc, key }.into(),
                        editable: document.editable().is_editable(),
                        cell,
                    },
                ))
            }
            _ => None,
        })
        .collect();
    annotations.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    Ok(DocumentView {
        revision: snapshot.revision().into(),
        doc: DocRef::of(state, document),
        title: title(state, document),
        ontology_iri,
        version_iri,
        format: document.format().name().to_owned(),
        components: document.store().len(),
        source,
        cached,
        annotations: annotations.into_iter().map(|(_, _, a)| a).collect(),
    })
}

/// The popup of the namespace `namespace` of a prefix of document `doc`.
pub(crate) fn view_namespace(
    state: &ProjectState,
    snapshot: &Snapshot,
    doc: DocId,
    namespace: &str,
) -> Result<NamespaceView, ApiError> {
    let document = snapshot
        .document(doc)
        .ok_or(ApiError::UnknownDocument(doc))?;
    let usages = if namespace.is_empty() {
        0
    } else {
        document
            .store()
            .iris()
            .filter(|iri| {
                let text: &str = iri.as_ref();
                text.starts_with(namespace)
            })
            .count()
    };
    Ok(NamespaceView {
        revision: snapshot.revision().into(),
        doc: DocRef::of(state, document),
        prefixes: document
            .prefixes()
            .iter()
            .filter(|(_, ns)| *ns == namespace)
            .map(|(name, _)| name.to_owned())
            .collect(),
        namespace: namespace.to_owned(),
        usages,
    })
}

/// The popup of import `iri` of `doc` or its closure. Direct imports show their own edge; indirect imports show
/// their bounded paths and cycle status.
pub(crate) fn view_import_paths(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    doc: DocId,
    iri: &str,
) -> Result<ImportPathsView, ApiError> {
    let document = snapshot
        .document(doc)
        .ok_or(ApiError::UnknownDocument(doc))?;
    let imports = Imports::new(state, snapshot, sources);
    // The document each import IRI of the closure resolved to, for the names of the steps.
    let mut targets: HashMap<String, Option<DocId>> = HashMap::new();
    for of in imports.closure(doc) {
        for edge in imports.of(of) {
            targets.entry(edge.iri).or_insert(edge.target);
        }
    }
    let step = |iri: &String| {
        let target = targets.get(iri).copied().flatten();
        PathStep {
            iri: iri.clone(),
            doc: target.map(DocIdDto::from),
            name: target
                .and_then(|t| snapshot.document(t))
                .map_or_else(|| last_segment(iri), |d| document_name(d)),
        }
    };
    let found = match imports.of(doc).into_iter().find(|e| e.iri == iri) {
        Some(edge) => Some((
            source(state, edge.resolution),
            import_info(state, snapshot, document, &edge),
            edge.target,
            vec![vec![edge.iri.clone()]],
            false,
        )),
        None => indirect_imports(state, snapshot, &imports, doc)
            .into_iter()
            .find(|i| i.iri == iri)
            .map(|i| {
                (
                    i.source,
                    i.info,
                    i.resolved.map(DocId::from),
                    i.paths,
                    i.cycle,
                )
            }),
    };
    let (source, info, target, paths, cycle) =
        found.ok_or_else(|| ApiError::UnknownEntity(iri.to_owned()))?;
    Ok(ImportPathsView {
        revision: snapshot.revision().into(),
        iri: iri.to_owned(),
        doc: target
            .and_then(|t| snapshot.document(t))
            .map(|d| DocRef::of(state, d)),
        source,
        info,
        paths: paths
            .iter()
            .map(|path| path.iter().map(step).collect())
            .collect(),
        cycle,
    })
}

/// The last segment of `iri`, without a trailing `#` or `/`.
fn last_segment(iri: &str) -> String {
    let trimmed = iri.trim_end_matches(['/', '#']);
    trimmed
        .rsplit(['/', '#'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(iri)
        .to_owned()
}
