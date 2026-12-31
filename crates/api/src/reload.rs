//! Resolver inputs and writer plans for reloading changed files.
//! [`Core::reload`](crate::Core::reload) coordinates resolution, retries and source mapping.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use camino::{Utf8Path, Utf8PathBuf};
use commands::{AddedDocument, ExternalChange, MovedDocument, Reloaded, Unsaved};
use model::{Comp, ComponentKind, DocId, Kinded, ParsedOntology, Snapshot, Unmapped};
use syntax::PendingSource;
use tasks::{Task, TaskCtx, TaskError, TaskGroup, TaskKind};

use crate::dto::RevisionDto;
use crate::error::ApiError;
use crate::message::{Message, msg};
use crate::project::{DocumentRecord, Origin, Pending, ProjectState};

/// How to reload.
#[derive(Clone, Debug, Default)]
pub struct ReloadOptions {
    /// Reload the documents of the files reloaded also if they have unsaved changes, discarding them („take the
    /// external changes and discard mine“), and hold none of them open; else they are kept and reported
    /// ([`ReloadReport::externally_changed`]). It says nothing about other documents.
    pub discard_unsaved: bool,
}

/// What a reload did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReloadReport {
    /// The revision after it.
    pub revision: RevisionDto,
    /// Documents with unsaved changes whose files changed or could not be read; they were not reloaded.
    pub externally_changed: Vec<DocId>,
}

/// What the resolver needs of the open project: its documents with their ontology ids, imports and declarations.
pub(crate) fn previous(
    state: &ProjectState,
    snapshot: &Snapshot,
    reread: BTreeSet<Utf8PathBuf>,
    keep: BTreeSet<Utf8PathBuf>,
    held: BTreeSet<Utf8PathBuf>,
    open: BTreeSet<Utf8PathBuf>,
) -> resolver::Previous {
    let known = state
        .documents
        .iter()
        .filter_map(|info| {
            let document = snapshot.document(info.id)?;
            let components = document
                .store()
                .iter()
                .filter(|(_, comp)| is_header(comp))
                .map(|(_, comp)| Arc::new(comp.clone()))
                .collect();
            Some(resolver::Known {
                path: info.path.clone(),
                origin: resolver_origin(state, info),
                parsed: Arc::new(ParsedOntology {
                    format: document.format(),
                    components,
                    prefixes: None,
                    unmapped: Unmapped::default(),
                    file: document.file().clone(),
                }),
            })
        })
        .collect();
    resolver::Previous {
        root: state.root.clone(),
        single_file: state.single_file.clone(),
        known,
        imports: state.imports.iter().cloned().collect(),
        refreshed: BTreeMap::new(),
        catalogs: state.catalogs.keys().cloned().collect(),
        failed: state
            .problems
            .iter()
            .filter(|p| matches!(p.kind, resolver::ProblemKind::LoadFailed { .. }))
            .map(|p| p.file.clone())
            .collect(),
        reread,
        keep,
        held,
        open,
    }
}

/// Whether `comp` is what resolving imports and reading the importing files need: the ontology id, an import or a
/// declaration.
fn is_header(comp: &Comp) -> bool {
    matches!(
        comp.kind(),
        ComponentKind::OntologyID | ComponentKind::Import
    ) || model::declared(&comp.component).is_some()
}

/// The resolver's origin of a document; a web document counts as taken from the cache, which it is when reloading, and
/// stays as old as it was.
fn resolver_origin(state: &ProjectState, info: &DocumentRecord) -> resolver::Origin {
    match &info.origin {
        Origin::Project => resolver::Origin::Project,
        Origin::External => resolver::Origin::External,
        Origin::Web { iri, fetched } => {
            let before = state.imports.web_leading_to(&info.path);
            let (checked, stale) = match before.map(|import| &import.resolution) {
                Some(resolver::Resolution::Web { source, .. }) => (source.checked, source.stale()),
                _ => (*fetched, false),
            };
            resolver::Origin::Web(resolver::WebSource {
                iri: iri.clone(),
                fetched: *fetched,
                checked,
                how: resolver::Obtained::Cached { stale },
            })
        }
    }
}

/// The API's origin of a loaded document.
pub(crate) fn origin(origin: &resolver::Origin) -> Origin {
    match origin {
        resolver::Origin::Project => Origin::Project,
        resolver::Origin::External => Origin::External,
        resolver::Origin::Web(source) => Origin::Web {
            iri: source.iri.clone(),
            fetched: source.fetched,
        },
    }
}

/// A document read again, as the resolver found it.
struct Read {
    doc: DocId,
    path: Utf8PathBuf,
    /// The components, for RDF formats with the prefixes of the syntax tree.
    parsed: ParsedOntology,
    source: Option<PendingSource>,
    editable: model::Editable,
}

/// A new document, as the resolver found it.
struct New {
    path: Utf8PathBuf,
    origin: resolver::Origin,
    editable: model::Editable,
    parsed: ParsedOntology,
    source: Option<PendingSource>,
    /// The document of the same file in its former format, which it takes the place of.
    replaces: Option<DocId>,
}

/// What a reload changes, by document id: kept until the writer took it, since a stale attempt is computed again.
pub(crate) struct Plan {
    read: Vec<Read>,
    added: Vec<New>,
    removed: Vec<DocId>,
    /// Renamed documents, with the origin of their new place.
    moved: Vec<(MovedDocument, Origin)>,
    /// What the resolver found besides the documents, for the new project state.
    pub(crate) imports: Vec<resolver::Import>,
    pub(crate) problems: Vec<resolver::Problem>,
    pub(crate) catalogs: Vec<resolver::CatalogFile>,
    /// Which documents' files are gone or there again ([`Plan::follow_files`]).
    gone: BTreeMap<DocId, bool>,
}

/// One attempt to apply a [`Plan`]: the documents it reads again, with the versions they are diffed against.
pub(crate) struct Attempt {
    /// The documents read again: id, components and whether a source text follows.
    read: Vec<(DocId, ParsedOntology, bool)>,
    added: Vec<AddedDocument>,
    removed: BTreeSet<DocId>,
    moved: Vec<MovedDocument>,
    /// Which documents' files are gone or there again.
    gone: BTreeMap<DocId, bool>,
}

impl Plan {
    /// Builds a plan from the resolver result and the latest snapshot. A document whose file now
    /// holds another format is replaced by a new one.
    pub(crate) fn new(state: &ProjectState, found: resolver::Reload, snapshot: &Snapshot) -> Plan {
        let id = |path: &Utf8PathBuf| {
            state
                .documents
                .iter()
                .find(|info| &info.path == path)
                .map(|info| info.id)
        };
        let with_prefixes = |mut parsed: ParsedOntology, source: &Option<PendingSource>| {
            if parsed.prefixes.is_none()
                && let Some(source) = source
            {
                parsed.prefixes = Some(source.prefixes());
            }
            parsed
        };
        let mut plan = Plan {
            read: Vec::new(),
            added: Vec::new(),
            removed: found.removed.iter().filter_map(id).collect(),
            moved: found
                .moved
                .iter()
                .filter_map(|moved| {
                    let doc = MovedDocument {
                        doc: id(&moved.from)?,
                        path: moved.to.clone(),
                        editable: moved.editable,
                    };
                    Some((doc, origin(&moved.origin)))
                })
                .collect(),
            imports: found.imports,
            problems: found.problems,
            catalogs: found.catalogs,
            gone: BTreeMap::new(),
        };
        for loaded in found.changed {
            let parsed = with_prefixes(loaded.parsed, &loaded.source);
            let before = found.moved.iter().find(|moved| moved.to == loaded.path);
            match id(before.map_or(&loaded.path, |moved| &moved.from)) {
                Some(doc)
                    if snapshot
                        .document(doc)
                        .is_some_and(|d| d.format() == parsed.format) =>
                {
                    plan.read.push(Read {
                        doc,
                        path: loaded.path,
                        parsed,
                        source: loaded.source,
                        editable: loaded.editable,
                    });
                }
                replaces => {
                    plan.added.push(New {
                        path: loaded.path,
                        origin: loaded.origin,
                        editable: loaded.editable,
                        parsed,
                        source: loaded.source,
                        replaces,
                    });
                }
            }
        }
        for loaded in found.added {
            let parsed = with_prefixes(loaded.parsed, &loaded.source);
            plan.added.push(New {
                path: loaded.path,
                origin: loaded.origin,
                editable: loaded.editable,
                parsed,
                source: loaded.source,
                replaces: None,
            });
        }
        plan.follow_rights(state, snapshot);
        plan
    }

    /// Makes every document as editable as its file and the settings say now, also one whose content did not change or
    /// is kept for its unsaved changes: a document whose rights changed counts as moved to where it is. A file that is
    /// gone or cannot be looked at says nothing about them.
    fn follow_rights(&mut self, state: &ProjectState, snapshot: &Snapshot) {
        let settings = state.settings();
        let lock = |path: &Utf8Path, editable| crate::project::locked(&settings, path, editable);
        for new in &mut self.added {
            new.editable = lock(&new.path, new.editable);
        }
        for (moved, _) in &mut self.moved {
            moved.editable = lock(&moved.path, moved.editable);
        }
        let moved: BTreeSet<DocId> = self.moved.iter().map(|(m, _)| m.doc).collect();
        let replaced: BTreeSet<DocId> = self.added.iter().filter_map(|new| new.replaces).collect();
        for info in &state.documents {
            if moved.contains(&info.id)
                || self.removed.contains(&info.id)
                || replaced.contains(&info.id)
            {
                continue;
            }
            let Some(document) = snapshot.document(info.id) else {
                continue;
            };
            let by_file = resolver::editable(&info.path, &resolver_origin(state, info))
                .unwrap_or_else(|_| document.editable());
            let editable = lock(&info.path, by_file);
            if editable != document.editable() {
                self.moved.push((
                    MovedDocument {
                        doc: info.id,
                        path: info.path.clone(),
                        editable,
                    },
                    info.origin.clone(),
                ));
            }
        }
    }

    /// The next attempt to apply the plan.
    pub(crate) fn attempt(&self) -> Attempt {
        Attempt {
            read: self
                .read
                .iter()
                .map(|r| (r.doc, r.parsed.clone(), r.source.is_some()))
                .collect(),
            added: self
                .added
                .iter()
                .map(|new| AddedDocument {
                    path: new.path.clone(),
                    editable: new.editable,
                    parsed: new.parsed.clone(),
                    pending: new.source.is_some(),
                    replaces: new.replaces,
                })
                .collect(),
            removed: self.removed.iter().copied().collect(),
            moved: self.moved.iter().map(|(moved, _)| moved.clone()).collect(),
            gone: self.gone.clone(),
        }
    }

    /// Marks each document whose file is gone and that stays, because `shown` names it or it has changes of its own,
    /// and takes the mark from one whose file is there again. Looks at the files of the documents `affected` and of
    /// those marked before.
    pub(crate) fn follow_files(
        &mut self,
        state: &ProjectState,
        snapshot: &Snapshot,
        shown: &BTreeSet<DocId>,
        affected: impl Fn(&Utf8Path) -> bool,
    ) {
        for info in &state.documents {
            let Some(document) = snapshot.document(info.id) else {
                continue;
            };
            let goes = (self.removed.contains(&info.id) && !document.edited())
                || self
                    .moved
                    .iter()
                    .any(|(m, _)| m.doc == info.id && m.path != info.path);
            if goes || !(document.gone() || affected(&info.path)) {
                continue;
            }
            let missing = !info.path.is_file();
            let stays = shown.contains(&info.id) || document.edited();
            if missing != document.gone() && (stays || !missing) {
                self.gone.insert(info.id, missing);
            }
        }
    }

    /// Forgets the new places of `docs`, which the writer left as they were ([`holding`]).
    pub(crate) fn hold(&mut self, docs: &BTreeSet<DocId>) {
        self.moved.retain(|(moved, _)| !docs.contains(&moved.doc));
    }

    /// The file of the new document that takes the place of `doc`, which had another format.
    pub(crate) fn replaced_at(&self, doc: DocId) -> Option<&Utf8Path> {
        let mut added = self.added.iter();
        let new = added.find(|new| new.replaces == Some(doc))?;
        Some(&new.path)
    }

    /// The origin of the renamed document `doc` at its new place.
    pub(crate) fn moved_origin(&self, doc: DocId) -> Option<&Origin> {
        self.moved
            .iter()
            .find(|(moved, _)| moved.doc == doc)
            .map(|(_, origin)| origin)
    }

    /// Where the web document cached in `file` comes from, as its imports found it now.
    pub(crate) fn web_origin(&self, file: &Utf8Path) -> Option<Origin> {
        self.imports
            .iter()
            .find_map(|import| match &import.resolution {
                resolver::Resolution::Web {
                    file: cached,
                    source,
                    ..
                } if cached == file => Some(origin(&resolver::Origin::Web(source.clone()))),
                _ => None,
            })
    }

    /// The infos of the added documents, which got the ids `ids` in order (`None`: not added).
    pub(crate) fn added_infos(&self, ids: &[Option<DocId>]) -> Vec<DocumentRecord> {
        self.added
            .iter()
            .zip(ids)
            .filter_map(|(new, id)| {
                Some(DocumentRecord::new(
                    (*id)?,
                    new.path.clone(),
                    origin(&new.origin),
                ))
            })
            .collect()
    }

    /// The source texts to map after the writer took the plan, leaving `snapshot`: of the documents read again that
    /// it made pending (`texts`), and of the added ones (`ids`). The documents read again without a text are returned
    /// apart; those the writer `kept` as they were are in neither.
    pub(crate) fn take_sources(
        &mut self,
        snapshot: &Snapshot,
        texts: &BTreeSet<DocId>,
        kept: &BTreeSet<DocId>,
        ids: &[Option<DocId>],
    ) -> (Vec<Pending>, Vec<DocId>) {
        let mut pending = Vec::new();
        let mut without = Vec::new();
        let name = |path: &Utf8PathBuf| crate::names::path_label(path).to_owned();
        for read in self
            .read
            .iter_mut()
            .filter(|read| !kept.contains(&read.doc))
        {
            match read.source.take() {
                Some(source) if texts.contains(&read.doc) => pending.extend(Pending::of(
                    snapshot,
                    read.doc,
                    name(&read.path),
                    source,
                    read.parsed.components.clone(),
                    read.editable.is_editable(),
                )),
                Some(_) => {}
                None => without.push(read.doc),
            }
        }
        for (new, id) in self.added.iter_mut().zip(ids) {
            if let Some(id) = id
                && let Some(source) = new.source.take()
            {
                pending.extend(Pending::of(
                    snapshot,
                    *id,
                    name(&new.path),
                    source,
                    new.parsed.components.clone(),
                    new.editable.is_editable(),
                ));
            }
        }
        (pending, without)
    }
}

impl Attempt {
    /// The external change of the attempt on `snapshot`: diffs computed here, on the writer thread (the last
    /// attempt, so that commands wait and it cannot be stale).
    pub(crate) fn on(mut self, snapshot: &Snapshot) -> ExternalChange {
        let reloaded = std::mem::take(&mut self.read)
            .into_iter()
            .filter_map(|(doc, parsed, pending)| {
                let version = snapshot.document(doc)?.clone();
                Some(Reloaded::new(version, parsed, pending))
            })
            .collect();
        self.change(reloaded)
    }

    /// The external change of the attempt on `snapshot`, its diffs computed as children of `group`.
    pub(crate) fn diffed(
        self,
        snapshot: &Snapshot,
        group: &TaskGroup,
    ) -> Result<ExternalChange, ApiError> {
        let handles: Vec<_> = self
            .read
            .iter()
            .filter_map(|(doc, parsed, pending)| {
                let version = snapshot.document(*doc)?.clone();
                let name = crate::names::file_label(&version);
                let weight = u64::try_from(parsed.components.len())
                    .unwrap_or(u64::MAX)
                    .max(1);
                let (parsed, pending) = (parsed.clone(), *pending);
                Some(group.submit(
                    Work {
                        title: msg!("task-compare", file = text(name)),
                        kind: TaskKind::Load,
                        work: Box::new(move || Reloaded::new(version, parsed, pending)),
                    },
                    weight,
                ))
            })
            .collect();
        let mut reloaded = Vec::with_capacity(handles.len());
        for handle in handles {
            reloaded.push(crate::task::taken(&handle).map_err(|err| match err {
                ApiError::TaskFailed(message) => ApiError::Reload(message),
                err => err,
            })?);
        }
        Ok(self.change(reloaded))
    }

    fn change(self, reloaded: Vec<Reloaded>) -> ExternalChange {
        ExternalChange {
            reloaded,
            added: self.added,
            removed: self.removed,
            moved: self.moved,
            unsaved: Unsaved::Keep,
            gone: self.gone,
        }
    }

    /// Leaves out the documents `docs`: they have unsaved changes. One a new document replaces stays in the
    /// attempt, so that the ids of the added ones keep their order; the writer keeps it as it is.
    pub(crate) fn without(mut self, docs: &BTreeSet<DocId>) -> Attempt {
        self.read.retain(|(doc, ..)| !docs.contains(doc));
        self.removed.retain(|doc| !docs.contains(doc));
        self
    }

    /// The documents the attempt reads again, removes or replaces.
    pub(crate) fn touched(&self) -> impl Iterator<Item = DocId> + '_ {
        self.read
            .iter()
            .map(|(doc, ..)| *doc)
            .chain(self.removed.iter().copied())
            .chain(self.added.iter().filter_map(|new| new.replaces))
    }
}

/// `change`, discarding the unsaved changes of the documents `agreed` if it meets no others in `snapshot`, the one it
/// is applied on. The writer discards all or none: with others, made meanwhile, all are kept and asked about.
pub(crate) fn discarding(
    mut change: ExternalChange,
    snapshot: &Snapshot,
    agreed: &BTreeSet<DocId>,
) -> ExternalChange {
    let others = change
        .reloaded
        .iter()
        .map(|r| r.doc)
        .chain(change.removed.iter().copied())
        .chain(change.added.iter().filter_map(|new| new.replaces))
        .filter(|doc| !agreed.contains(doc))
        .any(|doc| snapshot.document(doc).is_some_and(|d| d.edited()));
    change.unsaved = match others {
        true => Unsaved::Keep,
        false => Unsaved::Discard,
    };
    change
}

/// `change` without what makes the documents `docs` leave the project: they stay in `snapshot`, with the rights they
/// have there.
pub(crate) fn holding(
    mut change: ExternalChange,
    snapshot: &Snapshot,
    docs: &BTreeSet<DocId>,
) -> ExternalChange {
    change.removed.retain(|doc| !docs.contains(doc));
    for moved in change.moved.iter_mut().filter(|m| docs.contains(&m.doc)) {
        if let Some(document) = snapshot.document(moved.doc) {
            moved.editable = document.editable();
        }
    }
    change
}

/// Work that may fail, done as a task of a group: an error ends the task as failed, with its message, and the error
/// itself goes to whoever waits ([`crate::task::settled`]), as a result would.
pub(crate) struct Fallible<T> {
    pub(crate) title: Message,
    pub(crate) kind: TaskKind,
    pub(crate) work: Box<dyn FnOnce() -> Result<T, ApiError> + Send>,
    pub(crate) slot: Arc<Mutex<Option<Result<T, ApiError>>>>,
}

impl<T: Send + 'static> Task for Fallible<T> {
    type Output = ();

    fn title(&self) -> tasks::Words {
        self.title.clone().into()
    }

    fn kind(&self) -> TaskKind {
        self.kind
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
        ctx.checkpoint()?;
        ctx.indeterminate();
        let result = (self.work)();
        let failed = result.as_ref().err().map(ApiError::message);
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
        match failed {
            Some(message) => Err(TaskError::Failed(message.into())),
            None => Ok(()),
        }
    }
}

/// Work done as a task of a group: comparing a file read again, saving a document.
pub(crate) struct Work<T> {
    pub(crate) title: Message,
    pub(crate) kind: TaskKind,
    pub(crate) work: Box<dyn FnOnce() -> T + Send>,
}

impl<T: Send + 'static> Task for Work<T> {
    type Output = Mutex<Option<T>>;

    fn title(&self) -> tasks::Words {
        self.title.clone().into()
    }

    fn kind(&self) -> TaskKind {
        self.kind
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
        ctx.checkpoint()?;
        ctx.indeterminate();
        Ok(Mutex::new(Some((self.work)())))
    }
}
