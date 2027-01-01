//! The entity index and the refactorings of entities and axioms.

use super::*;
use crate::message::msg;

/// The entity index, built on a task when it is asked for and the one there does not fit; one build at a time,
/// requests meanwhile wait for it.
#[derive(Default)]
pub(super) struct EntityIndexCache {
    state: Mutex<IndexState>,
    built: Condvar,
    /// Held while an index over some documents is built.
    scoped_build: Mutex<()>,
    /// How often an index over some documents was built, for tests.
    #[cfg(test)]
    pub(super) scoped_builds: std::sync::atomic::AtomicUsize,
    /// How often a build of the index over all documents began, for tests, and how many of the next ones fail.
    #[cfg(test)]
    pub(super) builds: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    pub(super) failing: std::sync::atomic::AtomicUsize,
}

#[derive(Default)]
struct IndexState {
    index: Option<Arc<EntityIndex>>,
    building: bool,
    /// Whether a thread has the index built because names were asked for.
    soon: Soon,
    /// The index of the latest revision over some documents only: its revision, the documents, the index. Like the
    /// one above it holds for the names it was built with.
    scoped: Option<(Revision, Vec<DocId>, Arc<EntityIndex>)>,
}

/// The thread that has the index built for names.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Soon {
    /// There is none.
    #[default]
    Idle,
    /// It waits for the index.
    Waiting,
    /// It waits, and names found no index that fits since it began: the one it waits for may be of other settings or an
    /// older revision.
    Again,
}

/// The index over all documents that `state` has for `snapshot` with the names of the settings.
fn fitting_index(state: &ProjectState, snapshot: &model::Snapshot) -> Option<Arc<EntityIndex>> {
    let index = state
        .session
        .entities
        .state
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .index
        .clone()?;
    let fits = index.revision() == snapshot.revision() || index.fits(snapshot);
    let graph = state.imports.graph(snapshot);
    (fits && index.names_as(&state.names, graph.counts(), snapshot.revision())).then_some(index)
}

/// The build of the entity index under way; ending it, however the builder leaves, lets the next one start and
/// wakes those waiting.
struct IndexBuild<'a>(&'a EntityIndexCache);

impl Drop for IndexBuild<'_> {
    fn drop(&mut self) {
        self.0
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .building = false;
        self.0.built.notify_all();
    }
}

impl EntityIndexCache {
    fn lock(&self) -> std::sync::MutexGuard<'_, IndexState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The writer changed `before` into `after` with `set`: an index of `before` that the change leaves as it is
    /// holds for `after` too.
    pub(super) fn follow(
        &self,
        before: &model::Snapshot,
        after: &model::Snapshot,
        set: &ChangeSet,
    ) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(index) = &state.index else {
            return;
        };
        if index.revision() >= after.revision()
            || !index.fits(before)
            || !crate::view::untouched(index, before, after, set)
        {
            return;
        }
        state.index = Some(Arc::new(index.moved_to(after)));
    }
}

impl Core {
    /// The number of entities of each kind that `scope` lists.
    pub fn entity_kinds_in(&self, scope: &EntityScope) -> Result<EntityKinds, ApiError> {
        Ok(self.scoped_index(scope)?.0.kinds())
    }

    /// `limit` children of `parent` in the tree of `kind` that `scope` lists, from `offset` on; without a parent the
    /// top of the kind (`owl:Thing` for classes).
    pub fn entity_children_in(
        &self,
        scope: &EntityScope,
        kind: EntityKindDto,
        parent: Option<&str>,
        offset: u32,
        limit: u32,
    ) -> Result<EntityPage, ApiError> {
        let (index, focus) = self.scoped_index(scope)?;
        Ok(index.children(kind.into(), parent, offset, limit, &focus))
    }

    /// The entities of `scope` whose names contain `text`: at most `limit`, and how many in all; only those of `kind`
    /// if given (the tool windows of one kind).
    pub fn entity_filter_in(
        &self,
        scope: &EntityScope,
        text: &str,
        limit: u32,
        kind: Option<EntityKindDto>,
    ) -> Result<EntityMatches, ApiError> {
        let (index, focus) = self.scoped_index(scope)?;
        Ok(index.filter(text, limit, kind.map(Into::into), &focus))
    }

    /// Where `iri` is in the tree `scope` lists („Select in Entities Window“): its kind and the IRIs from the top down
    /// to it, the first place in the tree's order; with `only` as that kind, for one of several kinds. `None` if it is
    /// no listed entity.
    pub fn entity_path_in(
        &self,
        scope: &EntityScope,
        iri: &str,
        only: Option<EntityKindDto>,
    ) -> Result<Option<EntityPath>, ApiError> {
        Ok(self.scoped_index(scope)?.0.path(iri, only.map(Into::into)))
    }

    /// Stable keys of the axioms `ids` for the saved UI state: the document's path
    /// in the project, `#`, the component's key, `~n` for the n-th of equal components. `None` for an id that names
    /// nothing.
    pub fn axiom_keys(&self, ids: &[AxiomIdDto]) -> Result<Vec<Option<String>>, ApiError> {
        let state = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        Ok(ids
            .iter()
            .map(|id| keys::key_of(&state, &snapshot, (*id).into()).map(|key| key.to_string()))
            .collect())
    }

    /// The axioms the saved `keys` name now; `None` for a key that names nothing any more. The keys of a
    /// document's components are computed once per version of it, on a task.
    pub fn find_axioms(&self, keys: &[String]) -> Result<Vec<Option<AxiomIdDto>>, ApiError> {
        let state = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        keys.iter()
            .map(|key| self.find_axiom(&state, &snapshot, key))
            .collect()
    }

    fn find_axiom(
        &self,
        state: &ProjectState,
        snapshot: &model::Snapshot,
        key: &str,
    ) -> Result<Option<AxiomIdDto>, ApiError> {
        let Some(keys::StableKey { path, hash, n }) = keys::StableKey::parse(key) else {
            return Ok(None);
        };
        let Some(doc) = state.documents.iter().map(|d| d.id).find(|doc| {
            keys::doc_path(state, *doc)
                == Some(settings::FileKey::of(&state.root, Utf8Path::new(&path)))
        }) else {
            return Ok(None);
        };
        let Some(document) = snapshot.document(doc) else {
            return Ok(None);
        };
        let keyed = self.keyed(state, doc, document)?;
        Ok(keyed
            .get(&hash)
            .and_then(|found| found.get(n))
            .map(|key| model::AxiomId { doc, key: *key }.into()))
    }

    /// The components of `document`, which is `doc`, by key: computed once per version of it, on a task.
    pub(super) fn keyed(
        &self,
        state: &ProjectState,
        doc: DocId,
        document: &Arc<model::Document>,
    ) -> Result<Arc<keys::Keyed>, ApiError> {
        if let Some(keyed) = state.session.keys.get(doc, document) {
            return Ok(keyed);
        }
        let task = keys::Keying {
            document: Arc::clone(document),
        };
        let keyed = crate::task::done(self.inner.tasks.submit(task).wait())?;
        state.session.keys.put(doc, document, Arc::clone(&keyed));
        Ok(keyed)
    }

    /// The name of `iri` as the entity index has it, told apart from others, if there is
    /// an index for `snapshot` already; a view does not wait for one.
    pub(super) fn indexed_name(
        &self,
        state: &ProjectState,
        snapshot: &model::Snapshot,
        iri: &str,
    ) -> Option<NameDto> {
        fitting_index(state, snapshot)?.name(iri)
    }

    /// The names of the entities `iris`, in that order. It does not wait for the entity index: without one that fits,
    /// names are not told apart yet, and the index is built in the background; [`Event::EntityIndexReady`] says when.
    pub fn entity_names(&self, iris: &[String]) -> Result<EntityNames, ApiError> {
        let state = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        let naming = self.naming(&state, &snapshot);
        Ok(EntityNames {
            revision: snapshot.revision().into(),
            settled: naming.settled(),
            names: iris.iter().map(|iri| naming.shown(iri)).collect(),
        })
    }

    /// What names the entities of `snapshot` now; has the index that tells names apart built if there is none.
    pub(super) fn naming(&self, state: &ProjectState, snapshot: &model::Snapshot) -> Naming {
        let index = fitting_index(state, snapshot);
        if index.is_none() {
            self.entity_index_soon(state);
        }
        let graph = state.imports.graph(snapshot);
        Naming::new(
            snapshot.clone(),
            Arc::clone(&state.names),
            graph.counts(),
            index,
        )
    }

    /// Has the entity index of the latest revision built, on a thread that waits for it; at most one such thread. It has
    /// it built again if names found none that fits meanwhile, also after a build that failed; after a second failure in
    /// a row the next question starts anew.
    fn entity_index_soon(&self, state: &ProjectState) {
        /// However the thread ends, the next question starts another one.
        struct Waiting {
            cache: Arc<EntityIndexCache>,
            over: bool,
        }
        impl Waiting {
            /// Whether names were asked for in vain since the last build; if not, the thread is over: whoever asks
            /// from now on starts the next one.
            fn again(&mut self) -> bool {
                let mut state = self.cache.lock();
                let again = state.soon == Soon::Again;
                state.soon = if again { Soon::Waiting } else { Soon::Idle };
                self.over = !again;
                again
            }
        }
        impl Drop for Waiting {
            fn drop(&mut self) {
                if !self.over {
                    self.cache.lock().soon = Soon::Idle;
                }
            }
        }
        let cache = &state.session.entities;
        {
            let mut state = cache.lock();
            if state.soon != Soon::Idle {
                state.soon = Soon::Again;
                return;
            }
            state.soon = Soon::Waiting;
        }
        let mut waiting = Waiting {
            cache: Arc::clone(cache),
            over: false,
        };
        let core = self.clone();
        thread::spawn(move || {
            let mut failures = 0;
            loop {
                // One that fits is there at once.
                match core.entity_index() {
                    Ok(_) => failures = 0,
                    Err(err) => {
                        logging::debug!("no index names the entities", why = err);
                        failures += 1;
                    }
                }
                if failures == 2 || !waiting.again() {
                    return;
                }
            }
        });
    }

    /// The entity index of the latest revision with the names of the settings: the one built, or built now on a task.
    pub(super) fn entity_index(&self) -> Result<Arc<EntityIndex>, ApiError> {
        let project = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        let revision = snapshot.revision();
        let imports = Arc::clone(project.imports.graph(&snapshot).counts());
        let cache = &project.session.entities;
        let mut state = cache.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(index) = &state.index
                && index.revision() >= revision
                && index.names_as(&project.names, &imports, revision)
            {
                return Ok(Arc::clone(index));
            }
            // Only source texts arrived since (or the revision moved otherwise): the documents are the same.
            if let Some(index) = &state.index
                && index.fits(&snapshot)
                && index.names_as(&project.names, &imports, revision)
            {
                let index = Arc::new(index.at(revision));
                state.index = Some(Arc::clone(&index));
                return Ok(index);
            }
            // One build at a time: the one under way may fit this revision too.
            if !state.building {
                break;
            }
            state = cache
                .built
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        state.building = true;
        drop(state);
        let reservation = IndexBuild(cache);
        tasks::pause::point("entity_index.reserved");
        #[cfg(test)]
        {
            cache.builds.fetch_add(1, Ordering::SeqCst);
            let fails = |left: usize| left.checked_sub(1);
            if cache
                .failing
                .try_update(Ordering::SeqCst, Ordering::SeqCst, fails)
                .is_ok()
            {
                return Err(ApiError::Cancelled);
            }
        }
        let names = Arc::clone(&project.names);
        let outcome = self
            .inner
            .tasks
            .submit(Indexing {
                snapshot,
                names,
                imports: Arc::clone(&imports),
                only: None,
            })
            .wait();
        // The settings can have changed during the build: an index with the names before does not take the place of
        // one with those now.
        let current = self.project().is_ok_and(|now| *now.names == *project.names);
        let mut state = cache.state.lock().unwrap_or_else(PoisonError::into_inner);
        let result = crate::task::done(outcome).inspect(|index| {
            let newer = state.index.as_ref().is_none_or(|old| {
                old.revision() < index.revision()
                    || !old.names_as(&project.names, &imports, revision)
            });
            if newer && current {
                state.index = Some(Arc::clone(index));
                // Views opened before it fetch names and titles again.
                self.inner
                    .events
                    .send(&Event::EntityIndexReady(EntityIndexReady {
                        revision: index.revision().into(),
                    }));
            }
        });
        drop(state);
        drop(reservation);
        result
    }

    /// The index that lists what `scope` says, and the focus its origins are read from. The full index is shared; one
    /// over fewer documents is built on a task and kept for its revision.
    fn scoped_index(&self, scope: &EntityScope) -> Result<(Arc<EntityIndex>, Focus), ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let current = scope.current.map(DocId::from);
        let closure = current.map_or_else(Vec::new, |doc| {
            Imports::new(&state, &snapshot, &sources).closure(doc)
        });
        let focus = Focus::new(current, &closure);
        let mut only: Vec<DocId> = match scope.mode {
            ScopeMode::All => return Ok((self.entity_index()?, focus)),
            ScopeMode::Closure if current.is_none() => return Ok((self.entity_index()?, focus)),
            ScopeMode::Closure => closure,
            ScopeMode::Current => current.into_iter().collect(),
            ScopeMode::Chosen => scope.chosen.iter().copied().map(DocId::from).collect(),
        };
        only.sort_unstable();
        only.dedup();
        let revision = snapshot.revision();
        let cache = &state.session.entities;
        let names = Arc::clone(&state.names);
        let imports = Arc::clone(state.imports.graph(&snapshot).counts());
        let kept = || {
            let state = cache.state.lock().unwrap_or_else(PoisonError::into_inner);
            state
                .scoped
                .as_ref()
                .filter(|(at, docs, index)| {
                    *at == revision && *docs == only && index.names_as(&names, &imports, revision)
                })
                .map(|(_, _, index)| Arc::clone(index))
        };
        if let Some(index) = kept() {
            return Ok((index, focus));
        }
        tasks::pause::point("scoped_index.missed");
        // One build at a time: a request that comes during one waits and takes its result if it is for the same
        // documents.
        let _build = cache
            .scoped_build
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(index) = kept() {
            return Ok((index, focus));
        }
        tasks::pause::point("scoped_index.building");
        #[cfg(test)]
        cache.scoped_builds.fetch_add(1, Ordering::SeqCst);
        let wanted = only.clone();
        let outcome = self
            .inner
            .tasks
            .submit(Indexing {
                snapshot,
                names: Arc::clone(&names),
                imports: Arc::clone(&imports),
                only: Some(wanted),
            })
            .wait();
        let index = crate::task::done(outcome)?;
        let mut state = cache.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.scoped = Some((revision, only, Arc::clone(&index)));
        Ok((index, focus))
    }

    /// What a new entity would be (the dialog „New Entity“): its IRI, the
    /// components, and what blocks it.
    pub fn preview_new_entity(
        &self,
        request: &crate::refactor::NewEntityDto,
    ) -> Result<crate::refactor::NewEntityPreview, ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        crate::refactor::preview_new_entity(&state, &snapshot, &sources, request)
    }

    /// Makes a new entity in the ontology `request` names, else in the current one, as one transaction, just as its
    /// preview with the key `key` showed it. [`ApiError::PreviewChanged`] if the request means something else now (the
    /// model or the settings changed), [`ApiError::Invalid`] if the preview has a blocker; nothing changes then.
    pub fn new_entity(
        &self,
        request: &crate::refactor::NewEntityDto,
        expected: RevisionDto,
        key: &str,
    ) -> Result<crate::refactor::NewEntityApplied, ApiError> {
        self.inner.tasks.user_input();
        let session = Arc::clone(&self.project()?.session);
        let _one = session
            .new_entity
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let (tx, iri) =
            crate::refactor::plan_new_entity(&state, &snapshot, &sources, request, expected, key)?;
        tasks::pause::point("new_entity.planned");
        Ok(crate::refactor::NewEntityApplied {
            applied: self.apply(tx)?,
            iri,
        })
    }

    /// What deleting the entities `iris` would do.
    pub fn preview_delete_entities(
        &self,
        iris: &[String],
    ) -> Result<crate::refactor::DeletePreview, ApiError> {
        self.project()?;
        crate::refactor::preview_delete_entities(&self.inner.snapshots.latest(), iris)
    }

    /// Declares the entity `iri` in the editable document `doc`.
    pub fn declare_entity(
        &self,
        iri: &str,
        doc: DocId,
        expected: RevisionDto,
    ) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        self.project()?;
        let tx = crate::refactor::plan_declare(&self.inner.snapshots.latest(), iri, doc, expected)?;
        self.apply(tx)
    }

    /// Deletes the entities `iris`: every component of an editable document that names one of them, as one
    /// transaction.
    pub fn delete_entities(
        &self,
        iris: &[String],
        expected: RevisionDto,
    ) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        self.project()?;
        let tx =
            crate::refactor::plan_delete_entities(&self.inner.snapshots.latest(), iris, expected)?;
        self.apply(tx)
    }

    /// Puts the entities `moves` below `to` (`None`: the top level) in the hierarchy, replacing the axiom to their
    /// old parent, or adding one in the current ontology if `copy`.
    pub fn reparent(
        &self,
        moves: &[crate::refactor::ReparentDto],
        to: Option<&str>,
        copy: bool,
        expected: RevisionDto,
    ) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        self.project()?;
        let tx = crate::refactor::plan_reparent(
            &self.inner.snapshots.latest(),
            moves,
            to,
            copy,
            expected,
        )?;
        self.apply(tx)
    }

    /// What moving the axioms `ids` to the document `to` would do („Move axioms“).
    pub fn preview_move(
        &self,
        ids: &[AxiomIdDto],
        to: DocId,
    ) -> Result<crate::refactor::MovePreview, ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        crate::refactor::preview_move(&state, &snapshot, &sources, ids, to)
    }

    /// Moves the axioms `ids` to the document `to` as one transaction: axioms the target has already are removed
    /// instead, and the imports the preview suggests are added if `add_imports`.
    pub fn move_axioms(
        &self,
        ids: &[AxiomIdDto],
        to: DocId,
        add_imports: bool,
        expected: RevisionDto,
    ) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let tx = crate::refactor::plan_move(
            &state,
            &snapshot,
            &sources,
            ids,
            to,
            add_imports,
            expected,
        )?;
        self.apply(tx)
    }

    /// Moves a row in the source text of `doc`: `item` goes right before
    /// `before`, or to the end of its group. Only the text changes. Refused while the settings show the rows in
    /// another order than the text: the user sees no place in it.
    pub fn move_in_text(
        &self,
        doc: DocId,
        item: &TextItemDto,
        before: Option<&TextItemDto>,
        expected: RevisionDto,
    ) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        if !self.project()?.order().follows_document() {
            return Err(ApiError::Invalid(msg!("error-rows-in-own-order")));
        }
        let docs = BTreeSet::from([doc]);
        if self.inner.mapping.any_pending(docs.iter().copied()) {
            self.inner.mapping.wait(&docs)?;
        }
        let tx = plan_move(&self.inner.snapshots.latest(), doc, item, before, expected)?;
        self.apply(tx)
    }
}

/// Building the entity index of a revision.
struct Indexing {
    snapshot: model::Snapshot,
    names: Arc<crate::view::Names>,
    imports: Arc<crate::imports::ImportCounts>,
    /// The documents it reads; `None`: all.
    only: Option<Vec<DocId>>,
}

impl Task for Indexing {
    type Output = EntityIndex;

    fn title(&self) -> tasks::Words {
        msg!("task-index-entities").into()
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Index
    }

    fn cancellable(&self) -> bool {
        false
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
        ctx.indeterminate();
        Ok(EntityIndex::build(
            &self.snapshot,
            &self.names,
            &self.imports,
            self.only.as_deref(),
        ))
    }
}
