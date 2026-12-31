//! The view of one ontology document, as its editor tab shows it: header with figures, imports (direct ones editable,
//! indirect ones read-only with their import path, cycles marked), prefixes and general class axioms.

use std::collections::{BTreeSet, HashMap};

use model::frame::is_general_class_axiom;
use model::{
    AxiomId, Component, ComponentKind, DocId, Document, EntityKind, Format, Snapshot, Token, tokens,
};
use serde::Serialize;
use specta::Type;
use syntax::Sources;

use super::derived::{DocDerived, PREDEFINED};
use super::order::Place;
use super::{
    DocRef, Field, FieldKind, ImportEdge, Imports, Row, annotation_cell, annotation_field, row,
    with_annotations,
};
use crate::dto::{AxiomIdDto, DocIdDto, RevisionDto};
use crate::error::ApiError;
use crate::literal::Literals;
use crate::message::{Message, msg};
use crate::project::ProjectState;

/// The view of an ontology document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct OntologyView {
    /// The revision it shows.
    pub revision: RevisionDto,
    /// Whether a document it reads has no source text yet, which follows after opening: source order,
    /// stale marks and source lines are missing until a `ModelChanged` names its text.
    pub partial: bool,
    /// The document.
    pub doc: DocRef,
    /// The format of its file, e.g. „Turtle“.
    pub format: String,
    /// Whether its rows move in its text.
    pub reorder: Reorder,
    /// Ontology IRI, version IRI, annotations, figures.
    pub header: OntologyHeader,
    /// The direct imports; editable with the document.
    pub imports: Vec<ImportRow>,
    /// The rest of the import closure, read-only.
    pub indirect_imports: Vec<IndirectImport>,
    /// The prefix table, by name or in the order of the document, as the settings say.
    pub prefixes: Vec<PrefixRow>,
    /// All general class axioms, by their text or in the order of the document, as the settings say.
    pub general_class_axiom_ids: Vec<AxiomIdDto>,
    /// The rows of the general class axioms: all of them, or of the first [`FIRST`] if there are more than
    /// [`LONG`]; the UI asks for the others as they come into sight (`view_rows`).
    pub general_class_axioms: Vec<Row>,
    /// The documents the rows and imports refer to.
    pub documents: Vec<DocRef>,
    /// How the document came into the project, shown below its IRI: how an import resolved
    /// to it; `None` if no import leads to it (a file of the project).
    pub source: Option<ImportSource>,
    /// For a web import: its copy in the cache.
    pub cached: Option<CachedCopy>,
}

/// A section with more rows than this sends the content of its first ones only:
/// the 43 000 general class axioms of ChEBI were 43 MB.
pub const LONG: usize = 1000;
/// How many rows of a long section come with the view.
pub const FIRST: usize = 100;

/// Rows of a view asked for as they come into sight.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct RowsView {
    /// The revision they show.
    pub revision: RevisionDto,
    /// The rows of the ids asked for that are there, in their order.
    pub rows: Vec<Row>,
}

/// The rows of the general class axioms `ids` of `doc`; ids that name none are left out.
pub(crate) fn general_class_axiom_rows(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    doc: DocId,
    ids: &[AxiomIdDto],
) -> Result<Vec<Row>, ApiError> {
    let document = snapshot
        .document(doc)
        .ok_or(ApiError::UnknownDocument(doc))?;
    let store = document.store();
    let prefixes = document.prefixes();
    let closure = Imports::new(state, snapshot, sources).closure(doc);
    let literals = Literals::new(snapshot, &closure);
    let order = state.order();
    Ok(ids
        .iter()
        .map(|id| AxiomId::from(*id))
        .filter(|id| id.doc == doc)
        .filter_map(|id| {
            let comp = store.get(id.key)?;
            is_general_class_axiom(&comp.component).then(|| {
                let shown = tokens::component(comp, prefixes);
                let row = row(document, sources, id, shown);
                with_annotations(row, comp, prefixes, &literals, &order)
            })
        })
        .collect())
}

/// The header of an ontology.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct OntologyHeader {
    /// The ontology IRI.
    pub ontology_iri: Option<String>,
    /// The version IRI.
    pub version_iri: Option<String>,
    /// The ontology annotations; each row shows property and value.
    pub annotations: Vec<Row>,
    /// Figures: axioms, logical axioms, entities per kind, size of the import closure.
    pub metrics: Vec<Metric>,
}

/// One figure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Metric {
    /// What is counted, e.g. „Classes“.
    pub name: Message,
    /// How many.
    pub value: usize,
}

/// A direct import.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ImportRow {
    /// The import component.
    pub row: Row,
    /// The imported IRI.
    pub iri: String,
    /// The loaded document it resolved to.
    pub resolved: Option<DocIdDto>,
    /// How it resolved.
    pub source: ImportSource,
    /// What the table shows of the imported document.
    pub info: ImportInfo,
}

/// The copy of a web import that is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub struct CachedCopy {
    /// When its server last gave or confirmed it, in ms since 1970.
    pub checked_ms: u64,
    /// Whether it may be out of date: past its validity, and its server could not be asked or did not answer.
    pub stale: bool,
}

/// The columns of an import beyond its IRI and source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ImportInfo {
    /// The title of the imported document: `dcterms:title`, `dc:title` or `rdfs:label`, in the language names take;
    /// `None` without one or while it is not loaded.
    pub title: Option<String>,
    /// The file it resolved to, relative to the project folder with `/` (absolute outside it).
    pub path: Option<String>,
    /// For a web import: its copy in the cache.
    pub cached: Option<CachedCopy>,
    /// Why it did not resolve.
    pub reason: Option<Message>,
    /// How many entities the imported document declares that this document uses; `None` while it is not loaded.
    pub referenced: Option<usize>,
}

/// Whether the rows of an ontology (annotations, imports, prefixes, general class axioms) move in its text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum Reorder {
    /// Its text keeps an order of its own; rows move in it.
    Keeps,
    /// Its format writes in canonical order; rows do not move.
    Canonical {
        /// The name of the format, e.g. „Functional Syntax“.
        format: String,
    },
}

impl Reorder {
    /// Whether rows of a document in `format` move, as [`syntax::reorder`] says.
    pub(crate) fn of(format: model::Format) -> Reorder {
        match syntax::reorder(format) {
            Ok(()) => Reorder::Keeps,
            Err(no) => Reorder::Canonical {
                format: no.format.name().to_owned(),
            },
        }
    }
}

/// How an import resolved while loading.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum ImportSource {
    /// Through a catalog entry.
    Catalog {
        /// The file.
        file: crate::paths::ShownPath,
        /// The catalog.
        catalog: crate::paths::ShownPath,
        /// The line of the entry.
        line: usize,
    },
    /// To the project file with this ontology IRI.
    ProjectFile {
        /// The file.
        file: crate::paths::ShownPath,
    },
    /// A `file:` IRI.
    File {
        /// The file.
        file: crate::paths::ShownPath,
    },
    /// From the web, through the cache.
    Web {
        /// The file in the cache.
        file: crate::paths::ShownPath,
        /// The IRI after redirects.
        iri: String,
        /// The address fetched, the imported IRI or where a catalog sends it: what
        /// [`Core::refresh_import`](crate::Core::refresh_import) takes.
        address: String,
    },
    /// Not resolved; `noesis check` and the problems view say why.
    Unresolved {
        /// The catalog with an entry for the IRI whose file does not exist (a wrong mapping);
        /// `None` if no catalog names the IRI.
        catalog: Option<crate::paths::ShownPath>,
    },
    /// Added after loading; resolved on the next reload.
    NotLoaded,
}

/// An import of the closure that the document does not import itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct IndirectImport {
    /// The imported IRI.
    pub iri: String,
    /// The loaded document it resolved to.
    pub resolved: Option<DocIdDto>,
    /// The import path from this document: the IRIs of the imports that lead to it, the last one this import.
    pub via: Vec<String>,
    /// Every import path from this document to it, `via` first; at most [`MAX_PATHS`].
    pub paths: Vec<Vec<String>>,
    /// The import leads back to a document on its path (an import cycle).
    pub cycle: bool,
    /// How it resolved.
    pub source: ImportSource,
    /// What the table shows of the imported document.
    pub info: ImportInfo,
}

/// How many import paths an indirect import lists at most.
pub const MAX_PATHS: usize = 16;

/// A prefix declaration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PrefixRow {
    /// The prefix name; `""` is the default prefix.
    pub name: String,
    /// The namespace IRI.
    pub namespace: String,
    /// How many different IRIs of the document lie in the namespace.
    pub usages: usize,
    /// Predefined by the format (Functional and Manchester Syntax) and not set by the document: read-only.
    pub built_in: bool,
}

/// The view of document `doc` in `snapshot`.
pub(crate) fn view_ontology(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    doc: DocId,
    derived: &DocDerived,
) -> Result<OntologyView, ApiError> {
    let document = snapshot
        .document(doc)
        .ok_or(ApiError::UnknownDocument(doc))?;
    let store = document.store();
    let prefixes = document.prefixes();
    let imports = Imports::new(state, snapshot, sources);
    let closure = imports.closure(doc);
    let literals = Literals::new(snapshot, &closure);
    let editable = document.editable().is_editable();

    let (ontology_iri, version_iri) = store
        .ontology_ids()
        .next()
        .map(|(_, id)| {
            (
                id.iri.as_ref().map(ToString::to_string),
                id.viri.as_ref().map(ToString::to_string),
            )
        })
        .unwrap_or_default();
    let order = state.order();
    // The text the rows follow; without one they stand by their own text.
    let followed = sources.get(doc).filter(|_| order.follows_document());
    let mut annotations: Vec<(Place, String, Row)> = store
        .by_kind(ComponentKind::OntologyAnnotation)
        .filter_map(|key| match &store.get(key)?.component {
            Component::OntologyAnnotation(annotation) => {
                let shown = tokens::annotation(&annotation.0, prefixes);
                let text = tokens::plain(&shown);
                let comp = store.get(key)?;
                let mut row = with_annotations(
                    row(document, sources, AxiomId { doc, key }, shown),
                    comp,
                    prefixes,
                    &literals,
                    &order,
                );
                let cell = annotation_cell(&annotation.0, prefixes, &literals);
                if editable {
                    row.fields.extend(annotation_field(&cell));
                }
                row.annotation = Some(cell);
                let place = order.place(0, followed.map(|s| s.as_ref()), key, &comp.component);
                Some((place, text, row))
            }
            _ => None,
        })
        .collect();
    annotations.sort_by(|a, b| (a.0, &a.1, a.2.id).cmp(&(b.0, &b.1, b.2.id)));
    let figures = derived.figures.counts();
    let entity = |kind: EntityKind| derived.figures.entities(kind);
    let metrics = [
        (msg!("metric-axioms"), figures.components),
        (msg!("metric-logical-axioms"), figures.logical_axioms),
        (msg!("metric-classes"), entity(EntityKind::Class)),
        (
            msg!("metric-object-properties"),
            entity(EntityKind::ObjectProperty),
        ),
        (
            msg!("metric-data-properties"),
            entity(EntityKind::DataProperty),
        ),
        (
            msg!("metric-annotation-properties"),
            entity(EntityKind::AnnotationProperty),
        ),
        (
            msg!("metric-individuals"),
            entity(EntityKind::NamedIndividual),
        ),
        (msg!("metric-datatypes"), entity(EntityKind::Datatype)),
        (msg!("metric-imports-closure"), closure.len()),
    ]
    .into_iter()
    .map(|(name, value)| Metric { name, value })
    .collect();

    let mut edges = imports.of(doc);
    if !order.follows_document() {
        edges.sort_by(|a, b| (&a.iri, a.id).cmp(&(&b.iri, b.id)));
    }
    let direct: Vec<ImportRow> = edges
        .into_iter()
        .map(|edge| {
            let info = import_info(state, snapshot, document, &edge);
            let shown = vec![Token::Iri {
                iri: edge.iri.clone(),
                text: format!("<{}>", edge.iri),
            }];
            let mut row = row(document, sources, edge.id, shown);
            if editable {
                row.fields.push(Field {
                    kind: FieldKind::Iri,
                    text: edge.iri.clone(),
                });
            }
            ImportRow {
                row,
                resolved: edge.target.map(DocIdDto::from),
                source: source(state, edge.resolution),
                iri: edge.iri,
                info,
            }
        })
        .collect();
    let indirect = indirect_imports(state, snapshot, &imports, doc);

    // The order of the document is kept along; sorted here only if it is not for this text.
    let general: Vec<AxiomId> = match (followed, &derived.text) {
        (Some(source), Some(text)) if text.fits(source) => text.ids(doc, &derived.gcas),
        (Some(source), _) => {
            let mut general: Vec<AxiomId> = derived.gcas.ids().collect();
            general.sort_by_cached_key(|id| {
                syntax::position(source, id.key).unwrap_or((usize::MAX, usize::MAX))
            });
            general
        }
        (None, _) => derived.gcas.ids().collect(),
    };
    let shown = if general.len() > LONG {
        FIRST
    } else {
        general.len()
    };
    let general_rows: Vec<Row> = general
        .iter()
        .copied()
        .take(shown)
        .filter_map(|id| {
            let comp = store.get(id.key)?;
            let shown = tokens::component(comp, prefixes);
            Some(with_annotations(
                row(document, sources, id, shown),
                comp,
                prefixes,
                &literals,
                &order,
            ))
        })
        .collect();

    let mut referred: BTreeSet<DocId> = BTreeSet::from([doc]);
    referred.extend(direct.iter().filter_map(|i| i.resolved.map(DocId::from)));
    referred.extend(indirect.iter().filter_map(|i| i.resolved.map(DocId::from)));
    let (doc_from, cached) = doc_source(state, document);
    Ok(OntologyView {
        partial: false,
        source: doc_from,
        cached,
        revision: snapshot.revision().into(),
        doc: DocRef::of(state, document),
        format: document.format().name().to_owned(),
        reorder: Reorder::of(document.format()),
        header: OntologyHeader {
            ontology_iri,
            version_iri,
            annotations: annotations.into_iter().map(|(_, _, row)| row).collect(),
            metrics,
        },
        imports: direct,
        indirect_imports: indirect,
        prefixes: prefix_rows(document, derived, followed.map(|s| s.as_ref())),
        general_class_axiom_ids: general.into_iter().map(AxiomIdDto::from).collect(),
        general_class_axioms: general_rows,
        documents: referred
            .into_iter()
            .filter_map(|doc| snapshot.document(doc).map(|d| DocRef::of(state, d)))
            .collect(),
    })
}

pub(crate) fn source(
    state: &ProjectState,
    resolution: Option<&resolver::Resolution>,
) -> ImportSource {
    match resolution {
        Some(resolver::Resolution::Catalog {
            file,
            catalog,
            line,
        }) => ImportSource::Catalog {
            file: state.shown(file),
            catalog: state.shown(catalog),
            line: *line,
        },
        Some(resolver::Resolution::ProjectFile { file }) => ImportSource::ProjectFile {
            file: state.shown(file),
        },
        Some(resolver::Resolution::File { file }) => ImportSource::File {
            file: state.shown(file),
        },
        Some(resolver::Resolution::Web {
            file,
            fetch,
            source,
        }) => ImportSource::Web {
            file: state.shown(file),
            iri: source.iri.clone(),
            address: fetch.clone(),
        },
        Some(resolver::Resolution::Unresolved { attempts }) => ImportSource::Unresolved {
            catalog: attempts.iter().find_map(|a| match a {
                resolver::Attempt::CatalogTargetMissing { catalog, .. } => {
                    Some(state.shown(catalog))
                }
                _ => None,
            }),
        },
        None => ImportSource::NotLoaded,
    }
}

/// The imports of the closure of `root` beyond its own, breadth-first: each imported document once, with the
/// first path that reaches it and all paths (at most [`MAX_PATHS`]); an import back to a document on its path is a
/// cycle. A document importing itself adds nothing to the closure: its own view shows that import, the closures of
/// others do not.
pub(crate) fn indirect_imports(
    state: &ProjectState,
    snapshot: &Snapshot,
    imports: &Imports<'_>,
    root: DocId,
) -> Vec<IndirectImport> {
    let Some(document) = snapshot.document(root) else {
        return Vec::new();
    };
    let mut edges: HashMap<DocId, Vec<(String, Option<DocId>)>> = HashMap::new();
    let mut of = |doc: DocId| -> Vec<(String, Option<DocId>)> {
        edges
            .entry(doc)
            .or_insert_with(|| {
                imports
                    .of(doc)
                    .into_iter()
                    .map(|e| (e.iri, e.target))
                    .collect()
            })
            .clone()
    };
    let paths = all_paths(&mut of, root);
    let mut out = Vec::new();
    let mut listed: BTreeSet<DocId> = BTreeSet::from([root]);
    let mut unresolved: BTreeSet<String> = BTreeSet::new();
    // Documents to expand, with the import IRIs and documents on the way from `root`.
    let mut queue: std::collections::VecDeque<(DocId, Vec<String>, Vec<DocId>)> = imports
        .of(root)
        .into_iter()
        .filter_map(|edge| {
            let target = edge.target?;
            Some((target, vec![edge.iri], vec![root, target]))
        })
        .collect();
    for (target, _, _) in &queue {
        listed.insert(*target);
    }
    while let Some((doc, via, path)) = queue.pop_front() {
        for edge in imports.of(doc) {
            if edge.target == Some(doc) {
                continue;
            }
            let mut via = via.clone();
            via.push(edge.iri.clone());
            match edge.target {
                Some(target) if path.contains(&target) => out.push(IndirectImport {
                    info: import_info(state, snapshot, document, &edge),
                    source: source(state, edge.resolution),
                    iri: edge.iri,
                    resolved: Some(target.into()),
                    paths: vec![via.clone()],
                    via,
                    cycle: true,
                }),
                Some(target) => {
                    if listed.insert(target) {
                        let mut all = paths.get(&target).cloned().unwrap_or_default();
                        all.retain(|p| *p != via);
                        all.insert(0, via.clone());
                        all.truncate(MAX_PATHS);
                        out.push(IndirectImport {
                            info: import_info(state, snapshot, document, &edge),
                            source: source(state, edge.resolution),
                            iri: edge.iri,
                            resolved: Some(target.into()),
                            via: via.clone(),
                            paths: all,
                            cycle: false,
                        });
                        let mut path = path.clone();
                        path.push(target);
                        queue.push_back((target, via, path));
                    }
                }
                None => {
                    if unresolved.insert(edge.iri.clone()) {
                        out.push(IndirectImport {
                            info: import_info(state, snapshot, document, &edge),
                            source: source(state, edge.resolution),
                            iri: edge.iri,
                            resolved: None,
                            paths: vec![via.clone()],
                            via,
                            cycle: false,
                        });
                    }
                }
            }
        }
    }
    out
}

/// Every import path without a cycle from `root` to each document of its closure, as import IRIs; at most
/// [`MAX_PATHS`] per document.
pub(super) fn all_paths(
    of: &mut impl FnMut(DocId) -> Vec<(String, Option<DocId>)>,
    root: DocId,
) -> HashMap<DocId, Vec<Vec<String>>> {
    fn walk(
        of: &mut impl FnMut(DocId) -> Vec<(String, Option<DocId>)>,
        doc: DocId,
        on: &mut Vec<DocId>,
        via: &mut Vec<String>,
        out: &mut HashMap<DocId, Vec<Vec<String>>>,
    ) {
        for (iri, target) in of(doc) {
            let Some(target) = target else { continue };
            if on.contains(&target) {
                continue;
            }
            let found = out.entry(target).or_default();
            if found.len() >= MAX_PATHS {
                continue;
            }
            via.push(iri);
            found.push(via.clone());
            on.push(target);
            walk(of, target, on, via, out);
            on.pop();
            via.pop();
        }
    }
    let mut out = HashMap::new();
    walk(of, root, &mut vec![root], &mut Vec::new(), &mut out);
    out
}

/// The title properties of an imported document, in order.
const TITLES: [&str; 3] = [
    "http://purl.org/dc/terms/title",
    "http://purl.org/dc/elements/1.1/title",
    model::rdfs!("label"),
];

/// The columns of the import `edge` seen from `document`: title, provenance, unresolved reason and the number
/// of entities declared by its target that `document` mentions.
pub(crate) fn import_info(
    state: &ProjectState,
    snapshot: &Snapshot,
    document: &Document,
    edge: &ImportEdge<'_>,
) -> ImportInfo {
    let target = edge.target.and_then(|doc| snapshot.document(doc));
    let path = edge
        .resolution
        .and_then(|r| r.file())
        .map(|file| crate::files::relative(&state.root, file));
    let cached = cached(state, edge.resolution);
    let reason = match edge.resolution {
        Some(resolver::Resolution::Unresolved { attempts }) => Some(if attempts.is_empty() {
            msg!("unresolved-none")
        } else {
            crate::refusal::joined(attempts.iter().map(attempt))
        }),
        _ => None,
    };
    ImportInfo {
        title: target.and_then(|t| title(state, t)),
        path,
        cached,
        reason,
        referenced: target.map(|t| referenced(t, document)),
    }
}

/// The copy of a web import that `resolution` led to: of the version loaded, not of what the cache has by now.
pub(crate) fn cached(
    state: &ProjectState,
    resolution: Option<&resolver::Resolution>,
) -> Option<CachedCopy> {
    let Some(resolver::Resolution::Web { fetch, source, .. }) = resolution else {
        return None;
    };
    let (checked, stale) = match state.session.web_answer(fetch) {
        // Asked since it was loaded.
        Some(answer) if answer.at > source.checked => match answer.confirmed {
            true => (answer.at, false),
            false => (source.checked, true),
        },
        _ => (source.checked, source.stale()),
    };
    let since = checked.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(CachedCopy {
        checked_ms: u64::try_from(since.as_millis()).ok()?,
        stale,
    })
}

/// How an import resolved to `document`, with its copy in the web cache; `None` if no import leads
/// to it (a file of the project).
pub(crate) fn doc_source(
    state: &ProjectState,
    document: &Document,
) -> (Option<ImportSource>, Option<CachedCopy>) {
    let resolution = state
        .imports
        .leading_to(document.path())
        .map(|i| &i.resolution);
    (
        resolution.map(|r| source(state, Some(r))),
        cached(state, resolution),
    )
}

/// What was tried for an unresolved import.
pub(crate) fn attempt(attempt: &resolver::Attempt) -> Message {
    match attempt {
        resolver::Attempt::CatalogTargetMissing { target, line, .. } => {
            msg!(
                "unresolved-catalog-target",
                line = text(line.to_string()),
                file = file(target.clone())
            )
        }
        resolver::Attempt::NotHttp => msg!("unresolved-not-http"),
        resolver::Attempt::Offline => msg!("unresolved-offline"),
        resolver::Attempt::Http { status } => {
            msg!("unresolved-http", status = text(status.to_string()))
        }
        resolver::Attempt::Network { message } => crate::message::foreign(message.clone()),
    }
}

/// The title of `document`: the first of [`TITLES`] it has, in the language names take.
pub(crate) fn title(state: &ProjectState, document: &Document) -> Option<String> {
    let store = document.store();
    TITLES.iter().find_map(|property| {
        let values: Vec<(String, Option<String>)> = store
            .by_kind(ComponentKind::OntologyAnnotation)
            .filter_map(|key| match &store.get(key)?.component {
                Component::OntologyAnnotation(a) if &*a.0.ap.0 == *property => {
                    let parts = model::annotation::parts(&a.0);
                    let lang = match parts.value_type {
                        model::annotation::ValueType::Language(tag) => Some(tag),
                        _ => None,
                    };
                    Some((parts.value, lang))
                }
                _ => None,
            })
            .filter(|(text, _)| !text.trim().is_empty())
            .collect();
        state.names.pick(&values).map(str::to_owned)
    })
}

/// How many entities `imported` declares that `user` uses.
fn referenced(imported: &Document, user: &Document) -> usize {
    let mut seen: BTreeSet<&model::Iri> = BTreeSet::new();
    let ours = user.store();
    imported
        .store()
        .declared_iris()
        .filter(|(_, iri)| seen.insert(iri) && ours.mentions(iri))
        .count()
}

/// The prefixes of `document` and those its format predefines that it does not set, each with the number of different
/// IRIs of the document in its namespace (carried along): by name, or with `source` in the order of its declarations.
fn prefix_rows(
    document: &Document,
    derived: &DocDerived,
    source: Option<&syntax::SourceText>,
) -> Vec<PrefixRow> {
    let prefixes = document.prefixes();
    let mut rows: Vec<PrefixRow> = prefixes
        .iter()
        .map(|(name, namespace)| PrefixRow {
            name: name.to_owned(),
            namespace: namespace.to_owned(),
            usages: derived.prefixes.of(namespace),
            built_in: false,
        })
        .collect();
    if matches!(document.format(), Format::Functional | Format::Manchester) {
        for (name, namespace) in PREDEFINED {
            if prefixes.get(name).is_none() {
                rows.push(PrefixRow {
                    name: name.to_owned(),
                    namespace: namespace.to_owned(),
                    usages: derived.prefixes.of(namespace),
                    built_in: true,
                });
            }
        }
    }
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    if let Some(source) = source {
        let order: HashMap<String, usize> =
            syntax::group_items(document, source, syntax::TextGroup::Prefixes)
                .into_iter()
                .enumerate()
                .filter_map(|(i, item)| match item {
                    syntax::TextItem::Prefix(name) => Some((name, i)),
                    syntax::TextItem::Component(_) => None,
                })
                .collect();
        rows.sort_by_key(|row| order.get(&row.name).copied().unwrap_or(usize::MAX));
    }
    rows
}
