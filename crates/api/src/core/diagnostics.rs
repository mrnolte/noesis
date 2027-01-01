//! The problems of the project: the index, its pages and the settings of the rules.

use super::*;

/// The problems the views show, with the indexes they ask by.
pub(super) struct Shown {
    /// What they were built for.
    pub(super) key: IndexKey,
    pub(super) index: Arc<DiagnosticIndex>,
    /// Whether they are the whole result of the check for `key`, else what the open tabs show, found first.
    whole: bool,
}

impl Shown {
    /// The whole problems built for `key`.
    fn whole_for(&self, key: &IndexKey) -> Option<&Arc<DiagnosticIndex>> {
        (self.whole && self.key == *key).then_some(&self.index)
    }
}

/// What the diagnostic index was built for: the model (so that mapping the source texts, which moves the revision and
/// not the model, keeps it), the project state and the generation of resets.
#[derive(Clone)]
pub(super) struct IndexKey {
    pub(super) model: crate::language::key::ModelKey,
    state: std::sync::Weak<ProjectState>,
    generation: u64,
}

impl PartialEq for IndexKey {
    fn eq(&self, other: &IndexKey) -> bool {
        self.generation == other.generation
            && std::sync::Weak::ptr_eq(&self.state, &other.state)
            && self.model == other.model
    }
}

impl IndexKey {
    fn of(state: &Arc<ProjectState>, snapshot: &model::Snapshot, generation: u64) -> IndexKey {
        IndexKey {
            model: crate::language::key::ModelKey::of(snapshot),
            state: Arc::downgrade(state),
            generation,
        }
    }

    /// Whether it is of the project state `state`, of whatever model.
    pub(super) fn is_of(&self, state: &ProjectState) -> bool {
        std::ptr::eq(self.state.as_ptr(), state)
    }
}

impl Core {
    /// The groups of the Problems window under `filter`: the project, then the files.
    pub fn problem_summary(&self, filter: &ProblemFilter) -> Result<ProblemSummary, ApiError> {
        let (revision, partial, index) = self.diagnostic_index_soon()?;
        let docs = self.problem_docs(filter)?;
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let key = self.index_key(&state, &snapshot);
        let failed = state
            .session
            .index_failed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|(at, _)| *at == key)
            .map(|(_, why)| why.clone());
        let sieve = index.sieve(filter, || self.naming(&state, &snapshot));
        Ok(ProblemSummary {
            revision,
            partial,
            groups: index.groups(&sieve, docs.as_ref()),
            mapping: self.partial(&sources, state.documents.iter().map(|d| d.id)),
            positioned: index.positioned(),
            failed,
            stand: index.stand(Some(&sieve)),
        })
    }

    /// The group of the Problems window of the file `path` (relative to the project folder, or absolute), as the
    /// latest problems have it; `None` if the file has no problems. The UI finds a text tab's group so instead
    /// of comparing paths.
    pub fn problem_group_of(
        &self,
        path: &str,
    ) -> Result<Option<crate::diagnostic::view::ProblemGroupKey>, ApiError> {
        let state = self.project()?;
        let (_, _, index) = self.diagnostic_index_soon()?;
        Ok(index.group_of_file(&state.root.join(path)))
    }

    /// Problems for a plain text tab, including catalog entries grouped under Project.
    pub fn text_problems(&self, path: &str) -> Result<crate::TextProblems, ApiError> {
        let state = self.project()?;
        let (revision, partial, index) = self.diagnostic_index_soon()?;
        let hits = index.file_locations(&state.root.join(path));
        let mut result = crate::TextProblems {
            revision,
            partial,
            hash: None,
            problems: Vec::new(),
        };
        if hits.is_empty() {
            return Ok(result);
        }
        let file = self.read_file(path)?;
        // A save can precede the reload that maps the new catalog entries.
        if hits.iter().any(|(_, place)| {
            state
                .catalogs
                .get(&*place.file)
                .is_some_and(|saved| *saved != file.text)
        }) {
            return Ok(result);
        }
        let text = syntax::Text::new(&file.text);
        result.hash = Some(file.hash);
        for (diagnostic, place) in hits {
            let range = place
                .range
                .as_ref()
                .filter(|range| {
                    range.start <= range.end
                        && text.is_char_boundary(range.start)
                        && text.is_char_boundary(range.end)
                })
                .map(|range| crate::edit::RangeDto::of(&text, range));
            result.problems.push(crate::TextProblem {
                id: diagnostic.id.clone(),
                rule: diagnostic.rule,
                severity: diagnostic.severity,
                line: place.line,
                range,
            });
        }
        result
            .problems
            .sort_by_key(|p| (p.line, p.range.map(|r| r.from), p.severity));
        Ok(result)
    }

    /// The documents whose problems the filter lets through, by ontology; `None`: all.
    pub(super) fn problem_docs(
        &self,
        filter: &ProblemFilter,
    ) -> Result<Option<std::collections::HashSet<DocId>>, ApiError> {
        let Some(scope) = &filter.scope else {
            return Ok(None);
        };
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let current = scope.current.map(DocId::from);
        let closure = current.map_or_else(Vec::new, |doc| {
            Imports::new(&state, &snapshot, &sources).closure(doc)
        });
        Ok(match scope.mode {
            ScopeMode::All => None,
            ScopeMode::Closure if current.is_none() => None,
            ScopeMode::Closure => Some(closure.into_iter().collect()),
            ScopeMode::Current => Some(current.into_iter().collect()),
            ScopeMode::Chosen => Some(scope.chosen.iter().copied().map(DocId::from).collect()),
        })
    }

    /// What `filter` lets through of `index`, searched with the names entities show now.
    fn sieve<'f>(
        &self,
        index: &DiagnosticIndex,
        filter: &'f ProblemFilter,
    ) -> Result<crate::diagnostic::view::Sieve<'f>, ApiError> {
        let state = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        Ok(index.sieve(filter, || self.naming(&state, &snapshot)))
    }

    /// `limit` problems of the group `key` from `offset` under `filter`, by severity, then line and column.
    pub fn problem_page(
        &self,
        key: &ProblemGroupKey,
        filter: &ProblemFilter,
        offset: usize,
        limit: usize,
    ) -> Result<ProblemPage, ApiError> {
        let (revision, _, index) = self.diagnostic_index_soon()?;
        let docs = self.problem_docs(filter)?;
        let sieve = self.sieve(&index, filter)?;
        let (total, items) = index.page(key, &sieve, docs.as_ref(), offset, limit);
        Ok(ProblemPage {
            revision,
            total,
            items: self.with_fixes(items)?,
            stand: index.stand(Some(&sieve)),
        })
    }

    /// The problems of `sources` in groups by `order`: their ids only, and no quick fix is planned for them. Without the
    /// groups if they are those `known` names ([`ProblemGroups::made`]): in a large project they take megabytes, and most
    /// changes of names leave them as they are.
    pub fn problem_groups(
        &self,
        filter: &ProblemFilter,
        sources: &[ProblemSource],
        order: ProblemOrder,
        known: Option<u64>,
    ) -> Result<ProblemGroups, ApiError> {
        let (revision, partial, index) = self.diagnostic_index_soon()?;
        let state = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        let naming = || self.naming(&state, &snapshot);
        let docs = self.problem_docs(filter)?;
        let sieve = index.sieve(filter, naming);
        let items = index.of_sources(sources, &sieve, docs.as_ref());
        let groups = index.grouped(&items, order, |entities| naming().each_apart(entities));
        let made = crate::diagnostic::view::made_of(&groups);
        Ok(ProblemGroups {
            revision,
            partial,
            stand: index.stand(Some(&sieve)),
            made,
            groups: (known != Some(made)).then_some(groups),
        })
    }

    /// Where the Problems window lists the first of the problems `ids` that `filter` lets through, or what of the
    /// filter hides them.
    pub fn problem_spot(
        &self,
        ids: &[String],
        filter: &ProblemFilter,
    ) -> Result<ProblemPlace, ApiError> {
        let (revision, _, index) = self.diagnostic_index_soon()?;
        let docs = self.problem_docs(filter)?;
        let sieve = self.sieve(&index, filter)?;
        Ok(ProblemPlace {
            revision,
            stand: index.stand(Some(&sieve)),
            spot: index.spot(ids, &sieve, docs.as_ref()),
        })
    }

    /// The problems of the project, from the same checker as `noesis check` ([`Project::check`](crate::Project)):
    /// the findings are followed from the changes and built on a task when they are stale.
    pub fn check(&self) -> Result<Diagnostics, ApiError> {
        self.diagnostics_where(|_| true)
    }

    /// Tells which views are open in tabs, so the check looks at what they show first and says what it found there
    /// before the rest.
    pub fn set_open_views(&self, views: Vec<ViewRef>) {
        let mut open = self
            .inner
            .open_views
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *open != views {
            *open = views;
            self.inner
                .open_views_generation
                .fetch_add(1, Ordering::SeqCst);
        }
    }

    /// The key of the diagnostic index of `snapshot` now.
    pub(super) fn index_key(
        &self,
        state: &Arc<ProjectState>,
        snapshot: &model::Snapshot,
    ) -> IndexKey {
        IndexKey::of(
            state,
            snapshot,
            self.inner.diagnostic_generation.load(Ordering::SeqCst),
        )
    }

    /// The diagnostic index built for `key`, if there is one.
    fn cached_index(state: &ProjectState, key: &IndexKey) -> Option<Arc<DiagnosticIndex>> {
        state
            .session
            .shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .and_then(|shown| shown.whole_for(key))
            .cloned()
    }

    /// Stores the index with the latest language findings. Shares the lock with [`Core::language_announce`]
    /// so findings published during a build are retained.
    pub(super) fn store_index(
        &self,
        state: &Arc<ProjectState>,
        key: IndexKey,
        index: &Arc<DiagnosticIndex>,
    ) -> Arc<DiagnosticIndex> {
        let mut shown = state
            .session
            .shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let mut index = index.replacing(
            &crate::diagnostic::language::RULES,
            state.language_diagnostics(&snapshot, &sources),
            &state.root,
        );
        if !index.positioned()
            && let Some(former) = shown
                .as_ref()
                .filter(|shown| shown.whole && shown.key.is_of(state))
        {
            let settings = state.diagnostic_settings();
            // What was found in a text alone stays while its rule, its document and the suppressions let it.
            let keep = |found: &mut Vec<Diagnostic>| {
                found.retain(|d| {
                    crate::diagnostic::settings::effective(&settings, d.rule, d.severity).is_some()
                        && d.location()
                            .and_then(|place| place.doc)
                            .is_some_and(|doc| snapshot.document(doc).is_some())
                });
                let hidden = state.session.suppressions();
                crate::diagnostic::suppress::retain_unsuppressed(state, &snapshot, found, &hidden);
            };
            index = index.with_former_places(&former.index, keep, &state.root);
        }
        let index = Arc::new(index);
        *shown = Some(Shown {
            key,
            index: Arc::clone(&index),
            whole: true,
        });
        index
    }

    /// Shows the problems found so far by the check for `key`, unless whole ones of the same project state are
    /// shown: an older whole result stands until the new one replaces it.
    pub(super) fn show_early(&self, state: &ProjectState, key: IndexKey, index: DiagnosticIndex) {
        let mut shown = state
            .session
            .shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if shown
            .as_ref()
            .is_some_and(|shown| shown.whole && shown.key.is_of(state))
        {
            return;
        }
        *shown = Some(Shown {
            key,
            index: Arc::new(index),
            whole: false,
        });
    }

    /// Probes the ontology IRIs on the web beside the check (OOPS! pitfall P37); a new problem found
    /// builds the problems again.
    fn probe_web(&self, state: &Arc<ProjectState>, snapshot: &model::Snapshot) {
        let weak = Arc::downgrade(&self.inner);
        self.inner.tasks.submit(crate::diagnostic::web::Probing {
            state: Arc::clone(state),
            snapshot: snapshot.clone(),
            done: Box::new(move |changed| {
                if changed && let Some(inner) = weak.upgrade() {
                    Core { inner }.diagnostics_reset();
                }
            }),
        });
    }

    /// What the open tabs show, as the analysis wants it: the entities with the components that mention them, the
    /// documents with their header (imports, annotations).
    pub(super) fn wanted(&self, snapshot: &model::Snapshot) -> analysis::Wanted {
        let views = self
            .inner
            .open_views
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let mut wanted = analysis::Wanted::default();
        for view in views {
            match view {
                ViewRef::Entity { iri } => {
                    let iri = model::iri(&iri);
                    for document in snapshot.documents() {
                        for key in document.store().by_iri(&iri) {
                            wanted.comps.insert(AxiomId {
                                doc: document.id(),
                                key,
                            });
                        }
                    }
                    wanted.iris.insert(iri);
                }
                ViewRef::Ontology { doc } => {
                    let doc = DocId::from(doc);
                    if let Some(document) = snapshot.document(doc) {
                        let store = document.store();
                        for kind in [
                            model::ComponentKind::Import,
                            model::ComponentKind::OntologyAnnotation,
                        ] {
                            for key in store.by_kind(kind) {
                                wanted.comps.insert(AxiomId { doc, key });
                            }
                        }
                    }
                    wanted.docs.insert(doc);
                }
            }
        }
        wanted
    }

    /// The diagnostics of the latest model with their indexes, built once per model; with
    /// the revision and whether source texts are still being mapped.
    pub(super) fn diagnostic_index(
        &self,
    ) -> Result<(RevisionDto, bool, Arc<DiagnosticIndex>), ApiError> {
        self.resolve_diagnostic_imports()?;
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        self.check_language(&state, &snapshot);
        // The rules read the model, not the source texts: they run while the texts are still being mapped. The places
        // in the texts (line, column, range) and the syntax errors follow once the texts are there; until then the
        // problems have their place in the model (axiom, entity, prefix, header) and no line.
        let mapping = self.partial(&sources, state.documents.iter().map(|d| d.id));
        let key = self.index_key(&state, &snapshot);
        let texts = crate::diagnostic::view::texts_key(&sources);
        let fitting = |cached: &Option<Arc<DiagnosticIndex>>| {
            cached
                .as_ref()
                .filter(|index| mapping || index.fits_texts(&texts))
                .map(Arc::clone)
        };
        if let Some(index) = fitting(&Self::cached_index(&state, &key)) {
            return Ok((snapshot.revision().into(), false, index));
        }
        tasks::pause::point("diagnostic_index.missed");
        // One build of the project's problems at a time: a caller that comes during one takes its result.
        let _build = state
            .session
            .index_build
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let cached = Self::cached_index(&state, &key);
        if let Some(index) = fitting(&cached) {
            return Ok((snapshot.revision().into(), false, index));
        }
        tasks::pause::point("diagnostic_index.building");
        #[cfg(test)]
        state.session.index_builds.fetch_add(1, Ordering::SeqCst);
        // Stage 1, without the source texts: the rules read the model. The problems have their place in the model
        // (axiom, entity, prefix, header); the check is whole with this, the window stops waiting. The check task
        // makes them at its end (one progress); if the findings fitted already, they are made here.
        let first = match cached {
            Some(index) => index,
            None => {
                self.probe_web(&state, &snapshot);
                self.with_analysis(&state, &snapshot, Some(key.clone()), |_| ())?;
                match Self::cached_index(&state, &key) {
                    Some(index) => index,
                    None => {
                        let all = self.with_analysis(&state, &snapshot, None, |analysis| {
                            state.check_with(&snapshot, &syntax::Sources::default(), analysis)
                        })?;
                        let index = Arc::new(DiagnosticIndex::new(all, &state.root));
                        self.store_index(&state, key.clone(), &index)
                    }
                }
            }
        };
        if mapping {
            return Ok((snapshot.revision().into(), false, first));
        }
        // Stage 2, with the texts: the places in the texts, the syntax errors, the RDF statements without an axiom.
        // They take their time and come after, on a quiet task; the views are told that the first stage is there.
        self.diagnostics_announce();
        tasks::pause::point("diagnostic_index.unplaced");
        self.prepare_diagnostics(&state, &snapshot, &sources, false, true)?;
        let all = self.with_analysis(&state, &snapshot, None, |analysis| {
            state.check_with(&snapshot, &sources, analysis)
        })?;
        let index = Arc::new(DiagnosticIndex::new(all, &state.root).with_texts(texts));
        let index = self.store_index(&state, key, &index);
        Ok((snapshot.revision().into(), false, index))
    }

    /// Like [`Core::diagnostic_index`], but never waits for a build: while the findings are being built (on a task,
    /// in the background), the answer is the index of an older model, or for the first one what is found so far, else
    /// only the problems that need no rules (resolver, syntax). `partial` is true for each of them: only problems
    /// built for the latest model count as checked. The build ends with `DiagnosticsChanged { all }`.
    pub(super) fn diagnostic_index_soon(
        &self,
    ) -> Result<(RevisionDto, bool, Arc<DiagnosticIndex>), ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        self.check_language(&state, &snapshot);
        let mapping = self.partial(&sources, state.documents.iter().map(|d| d.id));
        let key = self.index_key(&state, &snapshot);
        let texts = crate::diagnostic::view::texts_key(&sources);
        let mut places_missing = false;
        // Of this project, of whatever model, never the findings of another one: the whole findings of an older
        // revision stand for the time being; what the open tabs show is found first and counts while nothing whole
        // is there.
        let shown = {
            let shown = state
                .session
                .shown
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            match shown.as_ref() {
                Some(shown) if shown.whole && shown.key == key => {
                    // Whole, but without the places in the texts: they are added once the texts are mapped.
                    if mapping || shown.index.fits_texts(&texts) {
                        return Ok((snapshot.revision().into(), false, Arc::clone(&shown.index)));
                    }
                    places_missing = true;
                    Some(Arc::clone(&shown.index))
                }
                Some(shown) if shown.key.is_of(&state) => Some(Arc::clone(&shown.index)),
                Some(_) | None => None,
            }
        };
        let failed = state
            .session
            .index_failed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|(at, _)| *at == key);
        if !failed && !state.session.index_building.swap(true, Ordering::SeqCst) {
            let core = self.clone();
            let key = key.clone();
            let session = Arc::clone(&state.session);
            thread::spawn(move || {
                // Whatever happens below, the flag ends and the views are told: a build that fails or panics must
                // not leave the window „checking“ for good.
                struct Done {
                    core: Core,
                    session: Arc<Session>,
                }
                impl Drop for Done {
                    fn drop(&mut self) {
                        self.session.index_building.store(false, Ordering::SeqCst);
                        self.core.diagnostics_announce();
                    }
                }
                let done = Done {
                    core: core.clone(),
                    session,
                };
                let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    core.diagnostic_index().map(|_| ())
                }));
                let failure = match built {
                    Ok(Ok(())) => None,
                    Ok(Err(err)) => {
                        logging::warn!("the diagnostics were not built", why = err);
                        Some(err.message())
                    }
                    Err(payload) => {
                        let why = payload
                            .downcast_ref::<&str>()
                            .map(|s| (*s).to_owned())
                            .or_else(|| payload.downcast_ref::<String>().cloned())
                            .unwrap_or_else(|| "unknown".to_owned());
                        // The panic itself is in the log.
                        logging::debug!("building the diagnostics panicked");
                        Some(msg!("error-check-panicked", why = text(why)))
                    }
                };
                *done
                    .session
                    .index_failed
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = failure.map(|why| (key, why));
            });
        }
        let index = shown.unwrap_or_else(|| {
            Arc::new(DiagnosticIndex::new(
                state.check_with(
                    &snapshot,
                    &syntax::Sources::default(),
                    &analysis::Analysis::default(),
                ),
                &state.root,
            ))
        });
        // Only the places missing: the problems are all there.
        Ok((snapshot.revision().into(), !places_missing, index))
    }

    /// Tries the check again after it failed: forgets the failure and builds anew.
    pub fn retry_check(&self) {
        if let Ok(state) = self.project() {
            *state
                .session
                .index_failed
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = None;
        }
        self.diagnostics_reset();
    }

    /// The diagnostics with `ids`, in that order; ids that name none are left out: for the
    /// popup and the lists of the pills.
    pub fn diagnostics_by_id(&self, ids: &[String]) -> Result<Vec<Diagnostic>, ApiError> {
        let items = self.diagnostic_index_soon()?.2.by_ids(ids);
        self.with_fixes(items)
    }

    /// `items` with their quick fixes, planned on the latest revision as applying one is.
    fn with_fixes(&self, mut items: Vec<Diagnostic>) -> Result<Vec<Diagnostic>, ApiError> {
        if items.is_empty() {
            return Ok(items);
        }
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let imports = crate::diagnostic::fixes::Imports::later(&state);
        crate::diagnostic::fixes::Fixer::new(&state, &snapshot, &sources, imports).fill(&mut items);
        Ok(items)
    }

    /// The problems that have a place in `view`, in the order the view shows them: for the
    /// marks, the pills and F2.
    pub fn view_problems(&self, view: &ViewRef) -> Result<ViewProblems, ApiError> {
        let (revision, partial, index) = self.diagnostic_index_soon()?;
        Ok(ViewProblems {
            revision,
            partial,
            problems: self.problems_in_view(&index, view)?,
        })
    }

    /// The group of the Problems window of a tab showing `view`: the problems the view counts (as its pills do) that
    /// `filter` lets through, searched as the groups of the window are. The window does not search itself.
    pub fn view_problem_group(
        &self,
        view: &ViewRef,
        filter: &ProblemFilter,
    ) -> Result<crate::diagnostic::view::ViewProblemGroup, ApiError> {
        let (revision, partial, index) = self.diagnostic_index_soon()?;
        let problems = self.problems_in_view(&index, view)?;
        let (counts, items) = index.listed(&problems, &self.sieve(&index, filter)?);
        Ok(crate::diagnostic::view::ViewProblemGroup {
            revision,
            partial,
            counts,
            items: self.with_fixes(items)?,
        })
    }

    /// The problems of `index` that have a place in `view`, in the order the view shows them.
    fn problems_in_view(
        &self,
        index: &DiagnosticIndex,
        view: &ViewRef,
    ) -> Result<Vec<crate::diagnostic::view::ViewProblem>, ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let problems = match view {
            ViewRef::Ontology { doc } => {
                let doc = DocId::from(*doc);
                let derived = Self::derived(&state, &snapshot, &sources, doc)?;
                let view = view_ontology(&state, &snapshot, &sources, doc, &derived)?;
                let ids = |rows: &[AxiomIdDto]| -> Vec<AxiomId> {
                    rows.iter().map(|id| (*id).into()).collect()
                };
                let annotations: Vec<AxiomIdDto> =
                    view.header.annotations.iter().map(|r| r.id).collect();
                let imports: Vec<AxiomIdDto> = view.imports.iter().map(|i| i.row.id).collect();
                let prefixes: Vec<String> = view.prefixes.iter().map(|p| p.name.clone()).collect();
                index.of_ontology(
                    doc,
                    &ids(&annotations),
                    &ids(&imports),
                    &prefixes,
                    &ids(&view.general_class_axiom_ids),
                )
            }
            ViewRef::Entity { iri } => {
                let view = view_entity_rows(
                    &state,
                    &snapshot,
                    &sources,
                    iri,
                    Some(&BTreeSet::new()),
                    Some(&state.session.places),
                )?;
                let rows: Vec<(AxiomId, bool)> = view
                    .sections
                    .iter()
                    .flat_map(|s| {
                        let counted = s.id != "usages";
                        s.groups
                            .iter()
                            .flat_map(|g| g.ids.iter())
                            .map(move |id| (AxiomId::from(*id), counted))
                    })
                    .collect();
                index.of_entity(iri, &rows)
            }
        };
        Ok(problems)
    }

    fn diagnostics_where(
        &self,
        keep: impl Fn(&Diagnostic) -> bool,
    ) -> Result<Diagnostics, ApiError> {
        self.resolve_diagnostic_imports()?;
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        self.prepare_diagnostics(&state, &snapshot, &sources, true, true)?;
        // The whole check waits for the language findings, as for the web probes; the views never do.
        self.check_language(&state, &snapshot);
        while state.language_findings.is_running() && !state.is_closed() {
            thread::sleep(Duration::from_millis(10));
        }
        let diagnostics = self.with_analysis(&state, &snapshot, None, |analysis| {
            let mut all = state.check_with(&snapshot, &sources, analysis);
            all.retain(|d| keep(d));
            crate::diagnostic::fixes::Fixer::new(
                &state,
                &snapshot,
                &sources,
                crate::diagnostic::fixes::Imports::Known(analysis.context()),
            )
            .fill(&mut all);
            all
        })?;
        Ok(Diagnostics {
            revision: snapshot.revision().into(),
            partial: self.partial(&sources, state.documents.iter().map(|d| d.id)),
            diagnostics,
        })
    }

    pub(super) fn prepare_diagnostics(
        &self,
        state: &Arc<ProjectState>,
        snapshot: &model::Snapshot,
        sources: &Sources,
        probes: bool,
        residual: bool,
    ) -> Result<(), ApiError> {
        crate::task::done(
            self.inner
                .tasks
                .submit(crate::diagnostic::web::Checking {
                    state: Arc::clone(state),
                    snapshot: snapshot.clone(),
                    sources: sources.clone(),
                    probes,
                    residual,
                })
                .wait(),
        )
        .map(drop)
    }

    /// Runs `f` on the findings of `snapshot`; builds them on a task first if they do not fit it. With `collect`, the
    /// task also makes the problems of the whole findings at its end and keeps them as the index of that key.
    pub(super) fn with_analysis<R>(
        &self,
        state: &Arc<ProjectState>,
        snapshot: &model::Snapshot,
        collect: Option<IndexKey>,
        f: impl FnOnce(&analysis::Analysis) -> R,
    ) -> Result<R, ApiError> {
        let cache = &state.session.analysis;
        let mut cached = cache.state.lock().unwrap_or_else(PoisonError::into_inner);
        let context = crate::diagnostic::context::context(state, snapshot);
        // A newer revision with the same documents (source texts mapped, nothing else) fits: no second pass.
        let same_model = |a: &model::Snapshot, b: &model::Snapshot| {
            a.documents().count() == b.documents().count()
                && a.documents()
                    .all(|d| b.document(d.id()).is_some_and(|e| Arc::ptr_eq(d, e)))
        };
        if let Some(c) = cached.as_mut()
            && c.revision != snapshot.revision()
            && c.analysis.context() == &context
            && same_model(&c.snapshot, snapshot)
        {
            c.revision = snapshot.revision();
            c.snapshot = snapshot.clone();
        }
        let fits = cached
            .as_ref()
            .is_some_and(|c| c.revision == snapshot.revision() && c.analysis.context() == &context);
        if !fits {
            let _span = logging::span!("analysis").entered();
            let previous = cached.take();
            // What the open tabs show, asked again whenever they changed (a tab opened during the check).
            let wanted = {
                let weak = Arc::downgrade(&self.inner);
                let snapshot = snapshot.clone();
                let mut seen = None;
                Box::new(move || {
                    let inner = weak.upgrade()?;
                    let now = inner.open_views_generation.load(Ordering::SeqCst);
                    if seen == Some(now) {
                        return None;
                    }
                    seen = Some(now);
                    Some(Core { inner }.wanted(&snapshot))
                })
            };
            // The findings so far, while the model is the one checked: the source texts being mapped move the
            // revision, not the model.
            let early = {
                let weak = Arc::downgrade(&self.inner);
                let (state, snapshot) = (Arc::clone(state), snapshot.clone());
                Box::new(move |found: &analysis::Analysis| {
                    let Some(inner) = weak.upgrade() else {
                        return std::time::Duration::from_secs(1);
                    };
                    let core = Core { inner };
                    let key = core.index_key(&state, &snapshot);
                    if key != core.index_key(&state, &core.inner.snapshots.latest()) {
                        return std::time::Duration::from_secs(1);
                    }
                    let began = std::time::Instant::now();
                    let all = state.check_with(&snapshot, &syntax::Sources::default(), found);
                    core.show_early(&state, key, DiagnosticIndex::new(all, &state.root));
                    core.diagnostics_announce();
                    // The next time after a few times what this took: the check is not slowed down much by showing.
                    (began.elapsed() * 4).max(std::time::Duration::from_secs(1))
                })
            };
            let collect = collect.map(|key| {
                let weak = Arc::downgrade(&self.inner);
                let (state, snapshot) = (Arc::clone(state), snapshot.clone());
                Box::new(move |found: &analysis::Analysis| {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    let all = state.check_with(&snapshot, &syntax::Sources::default(), found);
                    let index = Arc::new(DiagnosticIndex::new(all, &state.root));
                    Core { inner }.store_index(&state, key, &index);
                }) as crate::diagnostic::cache::CollectFn
            });
            let task = crate::diagnostic::cache::Checking {
                project: Arc::clone(state),
                previous,
                snapshot: snapshot.clone(),
                context,
                wanted,
                early,
                collect,
            };
            let handle = self.inner.tasks.submit(task);
            // The user waits for it, and the source texts are mapped meanwhile: it must not queue behind them.
            handle.set_priority(tasks::Priority::High);
            let analysis = crate::task::taken(&handle)?;
            *cached = Some(crate::diagnostic::cache::Cached {
                snapshot: snapshot.clone(),
                revision: snapshot.revision(),
                analysis,
            });
        }
        match cached.as_ref() {
            Some(c) => Ok(f(&c.analysis)),
            None => Err(ApiError::TaskFailed(msg!("error-no-findings"))),
        }
    }

    /// Calls `part` with each part of the findings of the latest revision and a function that clones it (see
    /// [`analysis::Analysis::parts`]), building them first if needed; to measure their memory.
    #[doc(hidden)]
    pub fn analysis_parts(&self, part: &mut analysis::PartProbe<'_>) -> Result<(), ApiError> {
        let state = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        self.with_analysis(&state, &snapshot, None, |analysis| analysis.parts(part))
    }

    /// Switches rule `rule` on or off and sets its severity in the project settings; `enabled: true` without a
    /// severity restores the default, with an entry only where the user's settings say otherwise. One undoable step on
    /// `.noesis/settings.toml`; none if the settings say so already (the answer has no effect). Refused where the
    /// settings of this computer set the rule, as theirs would still count. Sends [`Event::DiagnosticsChanged`] with
    /// `all`.
    pub fn set_diagnostic_rule(
        &self,
        rule: &str,
        enabled: bool,
        severity: Option<crate::Severity>,
    ) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        let state = self.project()?;
        let info = analysis::rule_info(rule).ok_or_else(|| {
            ApiError::Invalid(msg!("error-no-rule", rule = text(rule.to_owned())))
        })?;
        if state.settings().of_this_computer(rule) {
            return Err(ApiError::Invalid(msg!(
                "error-rule-set-here",
                rule = message(crate::diagnostic::rule_words::title(info.id)),
                file = file(state.root.join(settings::LOCAL_SETTINGS))
            )));
        }
        let setting = match (enabled, severity) {
            (false, _) => Some(settings::RuleSetting::Enabled(false)),
            (true, severity) => {
                let default = crate::Severity::from(info.severity);
                let severity = severity.unwrap_or(default);
                (severity != default || state.settings().of_the_user(rule))
                    .then(|| settings::RuleSetting::Severity(severity.name().to_owned()))
            }
        };
        let root = state.settings_to_change()?;
        let label = if enabled {
            msg!("undo-enable-rule", rule = text(rule.to_owned()))
        } else {
            msg!("undo-disable-rule", rule = text(rule.to_owned()))
        };
        // Undo, redo and the step itself reload the settings, which resets the diagnostics.
        self.settings_step(
            &state.session,
            &root.join(settings::PROJECT_SETTINGS),
            label,
            || Ok(settings::with_project_rule(root, rule, setting.as_ref())?),
        )
    }

    /// Hides the problem `id`, or every problem of its rule in its file, in `.noesis/suppressions.toml`: one
    /// undoable step on files.
    pub fn suppress_diagnostic(
        &self,
        id: &str,
        scope: crate::SuppressScope,
    ) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        let state = self.project()?;
        let (_, _, index) = self.diagnostic_index()?;
        let diagnostic = index
            .by_ids(&[id.to_owned()])
            .into_iter()
            .next()
            .ok_or_else(|| ApiError::Invalid(msg!("error-no-problem", id = text(id.to_owned()))))?;
        let snapshot = self.inner.snapshots.latest();
        let entry = crate::diagnostic::suppress::entry_for(&state, &snapshot, &diagnostic, scope)?;
        let root = state.settings_to_change()?;
        self.settings_step(
            &state.session,
            &root.join(settings::SUPPRESSIONS),
            msg!("undo-suppress", rule = text(diagnostic.rule.to_string())),
            || Ok(settings::with_suppression(root, &entry)?),
        )
    }

    /// The entries of `.noesis/suppressions.toml`, for the settings page of the rules, each with its place in words and
    /// whether that is gone. For those at axioms, the axioms of their documents are keyed first, on a task.
    pub fn suppressions(&self) -> Result<Vec<crate::SuppressionDto>, ApiError> {
        let state = self.project()?;
        let Some(root) = state.settings_root() else {
            return Ok(Vec::new());
        };
        let entries = settings::read_suppressions(root)?;
        if entries.is_empty() {
            return Ok(Vec::new());
        }
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let loaded: HashMap<settings::FileKey, DocId> = state
            .documents
            .iter()
            .map(|record| (settings::FileKey::of(&state.root, &record.path), record.id))
            .collect();
        entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                let document = loaded
                    .get(&entry.file)
                    .and_then(|doc| Some((*doc, snapshot.document(*doc)?)));
                let axiom = match (document, entry.at.as_deref()) {
                    (Some((doc, document)), Some(at)) => {
                        self.axiom_at(&state, doc, document, at)?
                    }
                    _ => None,
                };
                // What of a file did not read is known once its text is mapped, for a read-only one maybe never; a
                // format without a source text reads as a whole or not at all.
                let whole = document.is_none_or(|(doc, document)| match sources.get(doc) {
                    Some(text) => text.broken().is_empty(),
                    None => syntax::SyntaxLanguage::for_format(document.format()).is_none(),
                });
                let document = document.map(|(_, document)| &**document);
                Ok(crate::diagnostic::suppress::shown(
                    index, entry, root, document, whole, axiom,
                ))
            })
            .collect()
    }

    /// The axiom of `document`, which is `doc`, that the place `at` of a suppression names; `None` if it names none or
    /// one that is gone.
    fn axiom_at<'a>(
        &self,
        state: &ProjectState,
        doc: DocId,
        document: &'a Arc<model::Document>,
        at: &str,
    ) -> Result<Option<&'a model::Comp>, ApiError> {
        let Some((axiom, _)) = crate::diagnostic::suppress::axiom_of(at) else {
            return Ok(None);
        };
        let Some(key) = crate::keys::StableKey::parse(&format!("#{axiom}")) else {
            return Ok(None);
        };
        let keyed = self.keyed(state, doc, document)?;
        let found = keyed.get(&key.hash).and_then(|equal| equal.get(key.n));
        Ok(found.and_then(|key| document.store().get(*key)))
    }

    /// Sets the targets of the ontology `doc` (`side` Ontology) or of its imports closure: profiles (`EL`) and at most
    /// one description logic name (`ALC`); empty removes them. `expected` are the targets the choice was made on: if
    /// the settings file has others by now, nothing is written and the answer names them. One undoable step on
    /// `.noesis/settings.toml`; none if the targets are those set already. A text that is no target fails with
    /// [`ApiError::Invalid`].
    pub fn set_language_targets(
        &self,
        doc: DocId,
        side: crate::language::TargetSide,
        expected: &[String],
        targets: &[String],
    ) -> Result<crate::language::TargetsSet, ApiError> {
        use crate::language::{TargetSide, TargetsSet};
        self.inner.tasks.user_input();
        let state = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        let document = snapshot
            .document(doc)
            .ok_or(ApiError::UnknownDocument(doc))?;
        let (root, file) = Self::target_file(&state, document)?;
        let expected = crate::diagnostic::language::written(expected)?;
        let target = crate::diagnostic::language::written(targets)?;
        let label = if target.is_empty() {
            msg!("undo-remove-targets")
        } else {
            msg!("undo-set-targets", targets = text(target.join(", ")))
        };
        // What the file had instead of `expected`, if it did.
        let found: std::cell::RefCell<Option<Vec<String>>> = std::cell::RefCell::default();
        let applied = self.settings_step(
            &state.session,
            &root.join(settings::PROJECT_SETTINGS),
            label,
            || {
                settings::with_language_target_changed(root, &file, |entry| {
                    let (ontology, closure) =
                        crate::diagnostic::language::read_entry(entry).unwrap_or_default();
                    let (shown, texts) = match side {
                        TargetSide::Ontology => (ontology, &mut entry.ontology),
                        TargetSide::Closure => (closure, &mut entry.closure),
                    };
                    let shown: Vec<String> = shown.iter().map(ToString::to_string).collect();
                    if shown != expected {
                        let changed = ApiError::Conflict(root.join(settings::PROJECT_SETTINGS));
                        *found.borrow_mut() = Some(shown);
                        return Err(changed);
                    }
                    crate::diagnostic::language::put(texts, &target);
                    Ok(())
                })
            },
        );
        if let Some(current) = found.into_inner() {
            return Ok(TargetsSet::Changed { current });
        }
        Ok(TargetsSet::Set { applied: applied? })
    }

    /// `text` read as a target: as Noesis writes it (`EL`, `SHIQ(D)`), or [`ApiError::Invalid`] with why
    /// not; for the field that sets it, while it is typed.
    pub fn read_language_target(text: &str) -> Result<String, ApiError> {
        text.parse::<model::language::Target>()
            .map(|t| t.to_string())
            .map_err(|e| {
                ApiError::Invalid(msg!(
                    "error-no-target",
                    why = message(crate::refusal::target(&e))
                ))
            })
    }

    /// Targets are project settings. Even a read-only ontology can have them if it has a project-relative key.
    pub(super) fn target_file<'a>(
        state: &'a ProjectState,
        document: &model::Document,
    ) -> Result<(&'a camino::Utf8Path, settings::FileKey), ApiError> {
        let root = state.settings_to_change()?;
        let key = settings::FileKey::of(root, document.path());
        if key.is_inside() {
            Ok((root, key))
        } else {
            Err(ApiError::Invalid(msg!(
                "error-outside-project",
                file = file(document.path().to_owned())
            )))
        }
    }

    /// Changes the settings file `path` of the project opening `session` as `plan` plans it, as
    /// [`settings_files_step`](Self::settings_files_step) does.
    pub(super) fn settings_step(
        &self,
        session: &Arc<super::Session>,
        path: &Utf8Path,
        label: Message,
        plan: impl Fn() -> Result<settings::Planned, ApiError>,
    ) -> Result<AppliedDto, ApiError> {
        self.settings_files_step(session, label, || Ok(vec![(path.to_owned(), plan()?)]))
    }

    /// Changes settings files of the project opening `session` as `plan` plans them, each with its path, on the files
    /// as they are: in one step on files, all or none, written only over the bytes it was planned on. If someone else
    /// changed one between planning and writing, all are planned again on what they hold then, so that their change
    /// stays, up to three times; then it fails with [`ApiError::Conflict`]. A plan that changes nothing writes nothing
    /// and makes no step: the answer has no effect.
    pub(super) fn settings_files_step(
        &self,
        session: &Arc<super::Session>,
        label: Message,
        plan: impl Fn() -> Result<Vec<(Utf8PathBuf, settings::Planned)>, ApiError>,
    ) -> Result<AppliedDto, ApiError> {
        const TRIES: usize = 3;
        let mut tries = 1;
        let done = loop {
            let mut planned = plan()?;
            planned.retain(|(_, planned)| !planned.changes_nothing());
            if planned.is_empty() {
                return Ok(AppliedDto::none(self.inner.snapshots.latest().revision()));
            }
            tasks::pause::point("settings.planned");
            let step = crate::fileops::FileStep {
                label: label.clone(),
                changes: planned
                    .into_iter()
                    .map(|(path, planned)| crate::fileops::Change::planned(path, planned))
                    .collect(),
                folders: Vec::new(),
                taken: Vec::new(),
            };
            match self.run_file_step(session, step) {
                Err(ApiError::Conflict(_)) if tries < TRIES => tries += 1,
                result => break result?,
            }
        };
        Ok(AppliedDto {
            revision: self.inner.snapshots.latest().revision().into(),
            label: Some(done),
            effect: true,
            changed_docs: Vec::new(),
            created: Vec::new(),
            renamed: Vec::new(),
        })
    }

    /// Reads the suppressions of `state` again after a change of their file or folder; only if they changed, the problems
    /// are built again.
    pub(super) fn refresh_suppressions(&self, state: &ProjectState) {
        if state.session.read_suppressions(state.settings_root()) {
            self.diagnostics_reset();
        }
    }

    /// Tells the views that every diagnostic may have changed.
    pub(super) fn diagnostics_reset(&self) {
        self.inner
            .diagnostic_generation
            .fetch_add(1, Ordering::SeqCst);
        self.diagnostics_announce();
    }

    /// Tells the views that every diagnostic may have changed, without making the index stale.
    pub(super) fn diagnostics_announce(&self) {
        self.inner
            .events
            .send(&Event::DiagnosticsChanged(DiagnosticsChanged {
                revision: self.inner.snapshots.latest().revision().into(),
                added: Vec::new(),
                removed: Vec::new(),
                changed: Vec::new(),
                all: true,
            }));
    }
}
