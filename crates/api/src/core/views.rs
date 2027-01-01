//! The view models of entities, ontologies, sources and their patches.

use super::*;

impl Core {
    /// Whether a view that reads `docs` is partial: one of them is being mapped. One whose mapping is put off until
    /// it is shown does not count: nothing would complete the view.
    pub(super) fn partial(&self, sources: &Sources, docs: impl IntoIterator<Item = DocId>) -> bool {
        let pending: Vec<DocId> = docs
            .into_iter()
            .filter(|doc| sources.get(*doc).is_none())
            .collect();
        !pending.is_empty() && self.inner.mapping.any_mapping(pending)
    }

    /// The view of the entity `iri` on the latest snapshot.
    pub fn view_entity(&self, iri: &str) -> Result<EntityView, ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let mut view = view_entity_paged(&state, &snapshot, &sources, iri, &state.session.places)?;
        view.partial = self.partial(&sources, view.documents.iter().map(|d| d.id.into()));
        if let Some(name) = self.indexed_name(&state, &snapshot, iri) {
            view.shown = name;
        }
        Ok(view)
    }

    /// The view of the ontology document `doc` on the latest snapshot; shown, its source text is mapped first.
    pub fn view_ontology(&self, doc: DocId) -> Result<OntologyView, ApiError> {
        let state = self.project()?;
        self.inner.mapping.raise(&BTreeSet::from([doc]));
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let derived = Self::derived(&state, &snapshot, &sources, doc)?;
        let mut view = view_ontology(&state, &snapshot, &sources, doc, &derived)?;
        let closure = Imports::new(&state, &snapshot, &sources).closure(doc);
        view.partial = self.partial(&sources, closure);
        Ok(view)
    }

    /// The derived state of `doc` in `snapshot`, from the cache of the project `state`.
    pub(super) fn derived(
        state: &ProjectState,
        snapshot: &model::Snapshot,
        sources: &Sources,
        doc: DocId,
    ) -> Result<Arc<crate::view::DocDerived>, ApiError> {
        state
            .session
            .derived
            .get(snapshot, sources, doc)
            .ok_or(ApiError::UnknownDocument(doc))
    }

    /// The rows `ids` of a view: a long list sends the
    /// content of its first rows only, the UI asks for the others as they come into sight. For an ontology, its general
    /// class axioms; for an entity, the rows of its groups.
    pub fn view_rows(&self, view: &ViewRef, ids: &[AxiomIdDto]) -> Result<RowsView, ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let rows = match view {
            ViewRef::Ontology { doc } => {
                general_class_axiom_rows(&state, &snapshot, &sources, (*doc).into(), ids)?
            }
            ViewRef::Entity { iri } => {
                entity_rows(&state, &snapshot, &sources, iri, ids, &state.session.places)?
            }
        };
        Ok(RowsView {
            revision: snapshot.revision().into(),
            rows,
        })
    }

    /// The patch of the view of entity `iri` with the full rows of `ids`.
    pub fn view_entity_patch(
        &self,
        iri: &str,
        ids: &[AxiomIdDto],
    ) -> Result<EntityPatch, ApiError> {
        let _span = logging::span!("patch", iri = logging::iri(iri)).entered();
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let mut patch = entity_patch(&state, &snapshot, &sources, iri, ids, &state.session.places)?;
        if let Some(name) = self.indexed_name(&state, &snapshot, iri) {
            patch.shown = name;
        }
        Ok(patch)
    }

    /// The patch of the view of document `doc` with the full rows of `ids`.
    pub fn view_ontology_patch(
        &self,
        doc: DocId,
        ids: &[AxiomIdDto],
    ) -> Result<OntologyPatch, ApiError> {
        let _span = logging::span!("patch", doc = doc).entered();
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let derived = Self::derived(&state, &snapshot, &sources, doc)?;
        ontology_patch(&state, &snapshot, &sources, doc, ids, &derived)
    }

    /// What the context popup shows for the entity or IRI `iri`.
    ///
    /// `from` is the document the popup is asked from; the view then has the import paths to the declaring document.
    pub fn view_reference(
        &self,
        iri: &str,
        from: Option<DocIdDto>,
    ) -> Result<ReferenceView, ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let mut view = view_reference(&state, &snapshot, &sources, iri, from.map(DocId::from));
        if let Some(name) = self.indexed_name(&state, &snapshot, iri) {
            view.shown = name;
        }
        let scope = entity_scope_of(&state, &snapshot, &sources, &model::iri(iri));
        view.partial = self.partial(&sources, scope);
        Ok(view)
    }

    /// Where the link `href` leads on Ctrl/Cmd+click: an entity, a document of the project, or the
    /// browser.
    pub fn follow_link(&self, href: &str) -> Result<LinkTarget, ApiError> {
        let state = self.project()?;
        Ok(link_target(&state, &self.inner.snapshots.latest(), href))
    }

    /// What the context popup shows for the document `doc`.
    pub fn view_document(&self, doc: DocId) -> Result<DocumentView, ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        view_document(&state, &snapshot, &sources, doc)
    }

    /// What the context popup shows for the namespace `namespace` of a prefix of document `doc`: its
    /// prefixes and how many IRIs of the document lie in it.
    pub fn view_namespace(&self, doc: DocId, namespace: &str) -> Result<NamespaceView, ApiError> {
        let state = self.project()?;
        view_namespace(&state, &self.inner.snapshots.latest(), doc, namespace)
    }

    /// What the context popup shows for the import `iri` of document `doc` or of its closure: how it
    /// resolved and every import path to it.
    pub fn view_import_paths(&self, doc: DocId, iri: &str) -> Result<ImportPathsView, ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        view_import_paths(&state, &snapshot, &sources, doc, iri)
    }

    /// Edits one field: the core reads the text in its context and applies the commands
    /// it plans as one transaction. A field confirmed unchanged has no effect and sends no event;
    /// text that does not read is an [`ApiError::Field`] with the place in the field.
    pub fn edit_field(&self, edit: FieldEditDto) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let Some((tx, renamed)) = plan_edit(&state, &snapshot, &sources, &edit)? else {
            return Ok(AppliedDto::none(snapshot.revision()));
        };
        let docs = tx.documents();
        if !self.inner.mapping.any_pending(docs.iter().copied()) {
            let applied = self.apply(tx)?;
            return Ok(AppliedDto { renamed, ..applied });
        }
        // Planned on a document whose text was pending: once it is there, plan again on it.
        self.inner.mapping.wait(&docs)?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        match plan_edit(&state, &snapshot, &sources, &edit)? {
            Some((tx, renamed)) => {
                let applied = self.apply(tx)?;
                Ok(AppliedDto { renamed, ..applied })
            }
            None => Ok(AppliedDto::none(snapshot.revision())),
        }
    }

    /// Gives the values of the annotations `ids` the type `value_type` as one step, all or none: a value that does not
    /// suit the type is an [`ApiError::Field`] and leaves every one as it is.
    pub fn change_value_types(
        &self,
        ids: &[AxiomIdDto],
        value_type: &crate::view::ValueTypeDto,
        expected: RevisionDto,
    ) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        let state = self.project()?;
        let docs = ids.iter().map(|id| id.doc.into()).collect();
        self.inner.mapping.wait(&docs)?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        match plan_value_types(&state, &snapshot, &sources, ids, value_type, expected)? {
            Some((tx, renamed)) => {
                let applied = self.apply(tx)?;
                Ok(AppliedDto { renamed, ..applied })
            }
            None => Ok(AppliedDto::none(snapshot.revision())),
        }
    }

    /// Copies the components `ids` (read-only rows) into the current ontology.
    pub fn copy_to_current(
        &self,
        ids: &[AxiomIdDto],
        expected: RevisionDto,
    ) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        self.project()?;
        let tx = plan_copy(&self.inner.snapshots.latest(), ids, expected)?;
        self.apply(tx)
    }

    /// The value types the popover offers for annotations in document `doc`.
    pub fn value_types(&self, doc: DocId) -> Result<ValueTypes, ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let closure = Imports::new(&state, &snapshot, &sources).closure(doc);
        value_types(&snapshot, doc, &closure, &state.languages)
    }

    /// The source text of document `doc`, to read: it hands out no base for input ([`Core::open_source`]). While
    /// the text is still being mapped after opening, the view is partial and its mapping goes first.
    pub fn view_source(&self, doc: DocId) -> Result<SourceView, ApiError> {
        let state = self.project()?;
        Ok(self.source_view(&state, doc)?.0)
    }

    /// The source text of document `doc` for the editor `editor` of the window `owner`, or for a new editor if
    /// `editor` is `None`, unknown, or on another document: the text its next input is based on. The editor ends with
    /// [`Core::close_source`], [`Core::close_sources_of`] or the project.
    pub fn open_source(
        &self,
        doc: DocId,
        owner: &str,
        editor: Option<EditorId>,
    ) -> Result<OpenedSource, ApiError> {
        let state = self.project()?;
        let (view, source) = self.source_view(&state, doc)?;
        let mut editors = state.session.lock_editors();
        let editor = editors
            .open(owner, doc, editor)
            .ok_or_else(|| ApiError::SourceReadOnly(msg!("error-window-closed")))?;
        if let Some(source) = source {
            editors.set_base(editor, view.version.into(), source);
        }
        Ok(OpenedSource { editor, view })
    }

    /// Ends the source editor `editor` of the window `owner`; its input is no longer taken. Another window's editor
    /// stays.
    pub fn close_source(&self, editor: EditorId, owner: &str) {
        if let Ok(state) = self.project() {
            state.session.lock_editors().close(editor, owner);
        }
    }

    /// Ends the source editors of the window `owner`, which closed.
    pub fn close_sources_of(&self, owner: &str) {
        if let Ok(state) = self.project() {
            state.session.lock_editors().close_owner(owner);
        }
    }

    /// The source view of `doc` with its version, and its source text once it is mapped.
    fn source_view(
        &self,
        state: &ProjectState,
        doc: DocId,
    ) -> Result<(SourceView, Option<Arc<SourceText>>), ApiError> {
        self.inner.mapping.raise(&BTreeSet::from([doc]));
        let (mut snapshot, mut sources) = self.inner.snapshots.latest_with_sources();
        tasks::pause::point("source_view.read");
        let unmapped = self.inner.mapping.unmapped_text(doc);
        // Read again, and its text is not here yet.
        let expected = unmapped.is_none() && self.partial(&sources, [doc]);
        if sources.get(doc).is_none() && unmapped.is_none() && !expected {
            // Mapped meanwhile: the source text is there now. Otherwise the format has none.
            (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        }
        let as_read = unmapped.is_some() || expected;
        let mut view = view_source(state, &snapshot, &sources, doc, unmapped)?;
        if expected {
            view.partial = true;
            view.reason = Some(msg!("source-preparing"));
        }
        let source = sources.get(doc).cloned();
        let mut editors = state.session.lock_editors();
        view.version = match &source {
            Some(source) => editors.version(doc, source, snapshot.revision()),
            None if as_read => editors.pending_version(doc, snapshot.revision()),
            None => snapshot.revision(),
        }
        .into();
        Ok((view, source))
    }

    /// Highlighting, folding and broken regions of the editor range `from..to` of the latest text of `doc`.
    pub fn source_decorations(
        &self,
        doc: DocId,
        from: usize,
        to: usize,
    ) -> Result<SourceDecorations, ApiError> {
        let state = self.project()?;
        self.inner.mapping.raise(&BTreeSet::from([doc]));
        let (mut snapshot, mut sources) = self.inner.snapshots.latest_with_sources();
        if sources.get(doc).is_none() {
            // Being mapped: the text as read, colored from the blocks around the part.
            if let Some((text, provisional, scan)) = self.inner.mapping.provisional(doc, from, to) {
                if let Some(scan) = scan {
                    let weak = Arc::downgrade(&self.inner);
                    let events = self.inner.events.clone();
                    let doc = scan.doc();
                    self.inner.tasks.submit(scan.task(
                        Box::new(move |doc, generation| {
                            weak.upgrade()
                                .is_none_or(|inner| inner.mapping.scan_stopped(doc, generation))
                        }),
                        Box::new(move || {
                            events.send(&Event::ProvisionalColors(ProvisionalColors {
                                doc: doc.into(),
                            }));
                        }),
                    ));
                }
                let version = state
                    .session
                    .lock_editors()
                    .pending_version(doc, snapshot.revision());
                return Ok(crate::source::provisional_decorations(
                    version,
                    doc,
                    &text,
                    &provisional,
                ));
            }
            // Mapped meanwhile: the source text is there now.
            (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        }
        let source = sources
            .get(doc)
            .ok_or(ApiError::UnknownDocument(doc))?
            .clone();
        let version = state
            .session
            .lock_editors()
            .version(doc, &source, snapshot.revision());
        let mut decorated = decorations(version, doc, &source, from, to);
        decorated.problems = self
            .diagnostic_index_soon()
            .map(|(_, _, index)| crate::source::problem_marks(&index, doc, &source, from, to))
            .unwrap_or_default();
        Ok(decorated)
    }

    /// The marks for the scroll bar of the source text of `doc`: at most
    /// [`MAX_STRIPE_MARKS`](crate::diagnostic::view::MAX_STRIPE_MARKS), one per part of the file with its highest
    /// severity, without information.
    pub fn source_problem_marks(&self, doc: DocId) -> Result<Vec<StripeMark>, ApiError> {
        self.project()?;
        self.inner.mapping.raise(&BTreeSet::from([doc]));
        let (_, sources) = self.inner.snapshots.latest_with_sources();
        let source = sources.get(doc).ok_or(ApiError::UnknownDocument(doc))?;
        let (_, _, index) = self.diagnostic_index_soon()?;
        Ok(crate::source::stripe_marks(&index, doc, source))
    }

    /// The place of the problem `id` in the source text of `doc`: where the problem is, or the `related` place it
    /// names. Found anew in the latest text, so that text typed since the problem was shown does not shift it.
    pub fn source_place(
        &self,
        doc: DocId,
        id: &str,
        related: Option<usize>,
    ) -> Result<SourcePlace, ApiError> {
        let state = self.project()?;
        self.inner.mapping.raise(&BTreeSet::from([doc]));
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let (_, _, index) = self.diagnostic_index_soon()?;
        let Some(source) = sources.get(doc) else {
            return Ok(SourcePlace::Later);
        };
        if !index.fits_texts(&crate::diagnostic::view::texts_key(&sources)) {
            return Ok(SourcePlace::Later);
        }
        let range = index
            .place(id, related)
            .filter(|place| place.doc == Some(doc))
            .and_then(|place| place.range.clone());
        Ok(range.map_or(SourcePlace::Gone, |range| {
            let text = source.text();
            SourcePlace::At {
                version: state
                    .session
                    .lock_editors()
                    .version(doc, source, snapshot.revision())
                    .into(),
                from: text.to_editor(range.start),
                to: text.to_editor(range.end),
            }
        }))
    }

    /// The next (or previous) range with a problem after editor position `offset` in the source text of `doc`,
    /// wrapping at the end of the file; information is skipped.
    pub fn source_next_problem(
        &self,
        doc: DocId,
        offset: usize,
        forward: bool,
    ) -> Result<Option<ProblemMark>, ApiError> {
        self.project()?;
        self.inner.mapping.raise(&BTreeSet::from([doc]));
        let (_, sources) = self.inner.snapshots.latest_with_sources();
        let source = sources.get(doc).ok_or(ApiError::UnknownDocument(doc))?;
        let (_, _, index) = self.diagnostic_index_soon()?;
        let marks = crate::source::problem_marks(&index, doc, source, 0, usize::MAX);
        let next = if forward {
            marks.iter().find(|m| m.from > offset).or(marks.first())
        } else {
            marks
                .iter()
                .rev()
                .find(|m| m.from < offset)
                .or(marks.last())
        };
        Ok(next.cloned())
    }

    /// Input in the source view of the window `owner`, into an editor of its own: another window's editor counts as
    /// closed, and nothing changes. Plans it as a task on the latest snapshot and applies it as one undo
    /// step per line. If the text changed since the input's base, the edits are moved onto the new text
    /// and planned again; those that touch the change come back as drafts, the rest is applied. Input the planning or
    /// the writer refuses for what it says is not taken: the answer says why (with diagnostics), the base stays, and
    /// the editor keeps its text. Where editor and core no longer mean the same text (drafts, older base, edits that do
    /// not fit, a read-only document) the answer carries the core's text for the editor to take. A planning task that
    /// fails or stops is an error.
    pub fn input_text(&self, input: InputDto, owner: &str) -> Result<InputResult, ApiError> {
        let result = self.take_input(input, owner)?;
        if result.applied {
            self.let_go();
        }
        Ok(result)
    }

    fn take_input(&self, input: InputDto, owner: &str) -> Result<InputResult, ApiError> {
        self.inner.tasks.user_input();
        let state = self.project()?;
        let editor = input.editor;
        let found = state
            .session
            .lock_editors()
            .get(editor, owner, input.base.into());
        let Some((doc, base)) = found else {
            return Err(ApiError::SourceReadOnly(msg!("error-editor-closed")));
        };
        let this = InputRef {
            editor,
            seq: input.seq,
        };
        // The core's text `source` (at `revision`) for the editor, which takes it as its new base; `drafts` is what
        // the editor typed that is not in it, at its place there, or `None` if it could not be placed.
        let take = |source: Option<Arc<SourceText>>,
                    revision: model::Revision,
                    applied: bool,
                    message: Message,
                    drafts: Option<&[Draft]>| {
            let mut version = revision;
            if let Some(source) = &source {
                let mut editors = state.session.lock_editors();
                version = editors.version(doc, source, revision);
                editors.set_base(editor, version, Arc::clone(source));
            }
            let drafts = drafts.map(|drafts| {
                drafts
                    .iter()
                    .map(|draft| DraftDto {
                        at: source.as_ref().map_or(0, |s| s.text().to_editor(draft.at)),
                        text: syntax::editor_text(&draft.text),
                        deleted: syntax::editor_text(&draft.deleted),
                    })
                    .collect()
            });
            InputResult {
                diagnostics: Vec::new(),
                seq: input.seq,
                version: version.into(),
                applied,
                resync: Some(source.map(|s| s.text().to_string()).unwrap_or_default()),
                joined: Vec::new(),
                drafts,
                message: Some(message),
            }
        };
        let latest_take = |core: &Core, message: Message| {
            let (snapshot, sources) = core.inner.snapshots.latest_with_sources();
            Ok(take(
                sources.get(doc).cloned(),
                snapshot.revision(),
                false,
                message,
                None,
            ))
        };
        // Refused for what it says: the editor keeps its text and sends it again with its next change, on the same
        // base, which stays as it was.
        let not_taken = |message: Message, diagnostics: Vec<Diagnostic>| InputResult {
            diagnostics,
            seq: input.seq,
            version: input.base,
            applied: false,
            resync: None,
            joined: Vec::new(),
            drafts: Some(Vec::new()),
            message: Some(message),
        };
        let Some(mut old) = base else {
            return latest_take(self, msg!("source-stale"));
        };
        let edits = input.edits.iter().map(|e| (e.from, e.to, e.text.as_str()));
        let Some(mut edits) = old.text().editor_edits(edits) else {
            return latest_take(self, msg!("source-edits-misfit"));
        };
        // What collided with a change of the core, in the text of `old`: it stays with the editor as a draft.
        let mut drafts: Vec<Draft> = Vec::new();
        let mut last = (Arc::clone(&old), model::Revision::default());
        for _ in 0..5 {
            let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
            let Some(latest) = sources.get(doc).cloned() else {
                return Err(ApiError::SourceReadOnly(msg!("source-none")));
            };
            // The editor typed on the latest text, as a rule; else its edits and drafts move onto it, and those
            // that touch the change become drafts.
            let rebased = !Arc::ptr_eq(&old, &latest);
            if rebased {
                (edits, drafts) = rebase(old.text(), latest.text(), &edits, &drafts);
            }
            last = (Arc::clone(&latest), snapshot.revision());
            let document = snapshot
                .document(doc)
                .ok_or(ApiError::UnknownDocument(doc))?;
            if let Some(message) = input_blocked(document, latest.tree().language()) {
                drafts.extend(edits.drain(..).map(Draft::of(latest.text())));
                drafts.sort_by_key(|draft| draft.at);
                return Ok(take(
                    Some(latest),
                    snapshot.revision(),
                    false,
                    message,
                    Some(&drafts),
                ));
            }
            if edits.is_empty() && !drafts.is_empty() {
                let message = msg!("source-collision");
                return Ok(take(
                    Some(latest),
                    snapshot.revision(),
                    false,
                    message,
                    Some(&drafts),
                ));
            }
            let imports = self.imports(&state, &snapshot, &sources, doc);
            // The undo key: an input on a new line starts a new step.
            let line = edits
                .first()
                .map_or(0, |e| latest.text().line_of(e.range.start));
            let planned = self.plan_input(snapshot, sources, doc, edits.clone(), imports)?;
            let planned = match planned {
                Ok(planned) => planned,
                Err(message) => return Ok(not_taken(message, Vec::new())),
            };
            tasks::pause::point("input.planned");
            let coalesce = Coalesce {
                key: format!("source:{doc}:{line}"),
                at: Instant::now(),
            };
            let (result, text) = self.request(|reply| Request::Input {
                planned: Box::new(planned),
                coalesce,
                doc,
                input: this,
                reply,
            })?;
            match result {
                Ok(applied) => {
                    self.applied(&applied);
                    if !drafts.is_empty() {
                        // The editor takes the new text, which also brings its line breaks; the drafts move onto it.
                        let new = text
                            .or_else(|| {
                                self.inner
                                    .snapshots
                                    .latest_with_sources()
                                    .1
                                    .get(doc)
                                    .cloned()
                            })
                            .unwrap_or_else(|| Arc::clone(&latest));
                        let drafts = moved_by(&drafts, &edits);
                        let message = msg!("source-collision");
                        return Ok(take(
                            Some(new),
                            applied.revision,
                            true,
                            message,
                            Some(&drafts),
                        ));
                    }
                    // Moved onto changes the editor does not have yet, the editor takes the whole new text when it
                    // hears of them; that also brings its line breaks.
                    let joined = text
                        .as_ref()
                        .filter(|_| !rebased)
                        .map(|new| latest.text().editor_joins(&edits, new.text()))
                        .unwrap_or_default();
                    let mut version = applied.revision;
                    if let Some(text) = text {
                        let mut editors = state.session.lock_editors();
                        version = editors.version(doc, &text, applied.revision);
                        editors.set_base(editor, version, text);
                    }
                    return Ok(InputResult {
                        diagnostics: Vec::new(),
                        seq: input.seq,
                        version: version.into(),
                        applied: true,
                        resync: None,
                        joined,
                        drafts: Some(Vec::new()),
                        message: None,
                    });
                }
                Err(Rejection::Conflict { .. } | Rejection::ReadOnly(_)) => {
                    // The text or the lock changed between planning and applying: look again at the newest state.
                    old = latest;
                }
                Err(rejection) => {
                    let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
                    let targets = [vec![analysis::Target::Document(doc)]];
                    let diagnostics = crate::diagnostic::rejection::diagnostics(
                        &rejection, None, &snapshot, &sources, &targets,
                    );
                    return Ok(not_taken(
                        crate::refusal::rejection(&rejection, &snapshot, &targets),
                        diagnostics,
                    ));
                }
            }
        }
        // The text keeps changing: what was typed stays with the editor, as drafts on the text last seen.
        let (latest, revision) = last;
        drafts.extend(edits.drain(..).map(Draft::of(latest.text())));
        drafts.sort_by_key(|draft| draft.at);
        Ok(take(
            Some(latest),
            revision,
            false,
            msg!("source-keeps-changing"),
            Some(&drafts),
        ))
    }

    /// The source of the entity tab `iri`: its Manchester frame over the closure, read-only.
    pub fn view_entity_source(&self, iri: &str) -> Result<EntitySourceView, ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let view = view_entity(&state, &snapshot, &sources, iri)?;
        let entity = model::iri(iri);
        let scope = entity_scope_of(&state, &snapshot, &sources, &entity);
        let kinds: Vec<model::EntityKind> = match view.kinds.as_slice() {
            [] => vec![model::EntityKind::Class],
            kinds => kinds.iter().map(|k| (*k).into()).collect(),
        };
        let mut frames: Vec<syntax::EntityFrame> = kinds
            .into_iter()
            .map(|kind| syntax::EntityFrame { kind, head: None })
            .collect();
        let mut comps = Vec::new();
        for doc in &scope {
            let Some(document) = snapshot.document(*doc) else {
                continue;
            };
            let store = document.store();
            for comp in store.by_iri(&entity).filter_map(|key| store.get(key)) {
                let slot = model::frame::place(comp, &entity, document.prefixes()).slot;
                if slot == model::frame::Slot::Declaration
                    && let Some((kind, _)) = model::store::declared(&comp.component)
                    && let Some(frame) = frames.iter_mut().find(|f| f.kind == kind)
                {
                    frame.head.get_or_insert(*doc);
                }
                let own = !matches!(
                    slot,
                    model::frame::Slot::Usage | model::frame::Slot::GeneralClassAxiom
                );
                comps.push((*doc, store, Arc::new(comp.clone()), own));
            }
        }
        // The kinds declared here first: what is said of the IRI whatever it is stands in the first frame.
        frames.sort_by_key(|frame| frame.head.is_none());
        let prefixes_doc = snapshot
            .current_ontology()
            .or_else(|| frames.iter().find_map(|frame| frame.head))
            .and_then(|d| snapshot.document(d));
        let prefixes = prefixes_doc
            .map(|d| model::tokens::with_built_in(d.prefixes()))
            .unwrap_or_default();
        let parts: Vec<syntax::FramePart<'_>> = comps
            .iter()
            .map(|(doc, store, comp, own)| syntax::FramePart {
                doc: *doc,
                store,
                comp,
                own: *own,
            })
            .collect();
        let frame = syntax::frame_text(&frames, &entity, &parts, &prefixes);
        let (highlights, folds) = whole_text(&frame.text, syntax::SyntaxLanguage::Manchester);
        let lines = frame
            .origins
            .iter()
            .map(|origin| LineOrigin {
                doc: origin.map(DocIdDto::from),
                editable: origin
                    .and_then(|d| snapshot.document(d))
                    .is_some_and(|d| d.editable().is_editable()),
            })
            .collect();
        Ok(EntitySourceView {
            revision: snapshot.revision().into(),
            iri: iri.to_owned(),
            text: frame.text,
            lines,
            highlights,
            folds,
            documents: scope
                .iter()
                .filter_map(|d| snapshot.document(*d).map(|d| DocRef::of(&state, d)))
                .collect(),
        })
    }
}

/// Typed input the core did not place in its text: where it would go there, what it writes, what it deleted.
#[derive(Clone, Debug)]
struct Draft {
    at: usize,
    text: String,
    deleted: String,
}

impl Draft {
    /// The draft of `edit` of `text`.
    fn of(text: &syntax::Text) -> impl Fn(syntax::TextEdit) -> Draft + '_ {
        move |edit| Draft {
            at: edit.range.start,
            deleted: text.slice(edit.range.clone()).into_owned(),
            text: edit.text,
        }
    }
}

/// `edits` and `drafts` of `old` moved onto `new`, which differs from `old` by one change ([`syntax::TextEdit::rebase_each`]):
/// the edits that touch it become drafts.
fn rebase(
    old: &syntax::Text,
    new: &syntax::Text,
    edits: &[syntax::TextEdit],
    drafts: &[Draft],
) -> (Vec<syntax::TextEdit>, Vec<Draft>) {
    let mut moved = Vec::new();
    let markers: Vec<syntax::TextEdit> = drafts
        .iter()
        .map(|draft| syntax::TextEdit {
            range: draft.at..draft.at,
            text: String::new(),
        })
        .collect();
    let mut out: Vec<Draft> = syntax::TextEdit::rebase_each(old, new, &markers)
        .into_iter()
        .zip(drafts)
        .map(|(marker, draft)| Draft {
            at: match marker {
                syntax::Rebased::Moved(edit) => edit.range.start,
                syntax::Rebased::Colliding { at, .. } => at,
            },
            ..draft.clone()
        })
        .collect();
    for rebased in syntax::TextEdit::rebase_each(old, new, edits) {
        match rebased {
            syntax::Rebased::Moved(edit) => moved.push(edit),
            syntax::Rebased::Colliding { at, text, deleted } => {
                out.push(Draft { at, text, deleted });
            }
        }
    }
    out.sort_by_key(|draft| draft.at);
    (moved, out)
}

/// `drafts` moved past `edits` (sorted, of the same text, apart from the drafts): the text the writer made of an
/// input is the text with exactly its edits.
fn moved_by(drafts: &[Draft], edits: &[syntax::TextEdit]) -> Vec<Draft> {
    drafts
        .iter()
        .map(|draft| {
            let (grow, shrink) = edits
                .iter()
                .filter(|edit| edit.range.end <= draft.at)
                .fold((0, 0), |(grow, shrink), edit| {
                    (grow + edit.text.len(), shrink + edit.range.len())
                });
            // The edits before it lie wholly before it: they shrink it by at most its own offset.
            Draft {
                at: draft.at + grow - shrink,
                ..draft.clone()
            }
        })
        .collect()
}
