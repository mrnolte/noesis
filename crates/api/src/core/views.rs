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
        let _span = tracing::info_span!("patch", iri).entered();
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
        let _span = tracing::info_span!("patch", doc = doc.raw()).entered();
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
        view_document(&state, &self.inner.snapshots.latest(), doc)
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
        let Some(tx) = plan_edit(&state, &snapshot, &sources, &edit)? else {
            return Ok(AppliedDto::none(snapshot.revision()));
        };
        let docs = tx.documents();
        if !self.inner.mapping.any_pending(docs.iter().copied()) {
            return self.apply(tx);
        }
        // Planned on a document whose text was pending: once it is there, plan again on it.
        self.inner.mapping.wait(&docs)?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        match plan_edit(&state, &snapshot, &sources, &edit)? {
            Some(tx) => self.apply(tx),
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
            .ok_or_else(|| ApiError::SourceReadOnly("The window is closed".to_owned()))?;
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
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let pending = self.inner.mapping.pending_text(doc);
        let mut view = view_source(state, &snapshot, &sources, doc, pending)?;
        view.partial = self.partial(&sources, [doc]);
        if view.partial && view.text.is_empty() {
            view.reason = Some("The source text is being prepared".to_owned());
        }
        let source = sources.get(doc).cloned();
        let mut editors = state.session.lock_editors();
        view.version = match &source {
            Some(source) => editors.version(doc, source, snapshot.revision()),
            None if view.partial => editors.pending_version(doc, snapshot.revision()),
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

    /// Input in the source view: plans it as a task on the latest snapshot and applies it as one undo
    /// step per line. If the text changed since the input's base, the edits are moved onto the new text
    /// and planned again. Input the planning or the writer refuses for what it says is not taken: the answer says why
    /// (with diagnostics), the base stays, and the editor keeps its text. Only where editor and core no longer mean the
    /// same text (older base, edits that do not fit, edits that cannot be moved, RDF/XML) the answer carries the
    /// core's text for the editor to take. A planning task that fails or stops is an error.
    pub fn input_text(&self, input: InputDto) -> Result<InputResult, ApiError> {
        self.inner.tasks.user_input();
        let state = self.project()?;
        let editor = input.editor;
        let found = state.session.lock_editors().get(editor, input.base.into());
        let Some((doc, base)) = found else {
            return Err(ApiError::SourceReadOnly(
                "The source editor is closed".to_owned(),
            ));
        };
        let this = InputRef {
            editor,
            seq: input.seq,
        };
        // The core's text for the editor, which takes it as its new base.
        let resync = |core: &Core, message: &str| -> Result<InputResult, ApiError> {
            let (snapshot, sources) = core.inner.snapshots.latest_with_sources();
            let source = sources.get(doc).cloned();
            let mut version = snapshot.revision();
            if let Some(source) = &source {
                let mut editors = state.session.lock_editors();
                version = editors.version(doc, source, snapshot.revision());
                editors.set_base(editor, version, Arc::clone(source));
            }
            Ok(InputResult {
                diagnostics: Vec::new(),
                seq: input.seq,
                version: version.into(),
                applied: false,
                resync: Some(source.map(|s| s.text().to_string()).unwrap_or_default()),
                joined: Vec::new(),
                message: Some(message.to_owned()),
            })
        };
        // Refused for what it says: the editor keeps its text and sends it again with its next change, on the same
        // base, which stays as it was.
        let not_taken = |message: String, diagnostics: Vec<Diagnostic>| InputResult {
            diagnostics,
            seq: input.seq,
            version: input.base,
            applied: false,
            resync: None,
            joined: Vec::new(),
            message: Some(message),
        };
        let Some(mut old) = base else {
            return resync(self, "The editor text is older than the core's");
        };
        let edits = input.edits.iter().map(|e| (e.from, e.to, e.text.as_str()));
        let Some(mut edits) = old.text().editor_edits(edits) else {
            return resync(self, "The edits do not fit the text");
        };
        for _ in 0..5 {
            let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
            let Some(latest) = sources.get(doc).cloned() else {
                return Err(ApiError::SourceReadOnly(
                    "The document has no source text".to_owned(),
                ));
            };
            if latest.tree().language() == syntax::SyntaxLanguage::RdfXml {
                return resync(self, "RDF/XML is read-only in the source view");
            }
            // The editor typed on the latest text, as a rule; else its edits move onto it.
            let rebased = !Arc::ptr_eq(&old, &latest);
            let moved = if !rebased {
                Some(edits.clone())
            } else {
                syntax::TextEdit::rebase_all(old.text(), latest.text(), &edits)
            };
            let Some(moved) = moved else {
                return resync(self, "The text changed where you typed");
            };
            edits = moved;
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
                        message: None,
                    });
                }
                Err(Rejection::Conflict { .. }) => {
                    // The text changed between planning and applying: plan again on the newest one.
                    old = latest;
                }
                Err(rejection) => {
                    let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
                    let diagnostics = crate::diagnostic::rejection::diagnostics(
                        &rejection,
                        &snapshot,
                        &sources,
                        &[vec![analysis::Target::Document(doc)]],
                    );
                    return Ok(not_taken(rejection.to_string(), diagnostics));
                }
            }
        }
        resync(self, "The text keeps changing")
    }

    /// The source of the entity tab `iri`: its Manchester frame over the closure, read-only.
    pub fn view_entity_source(&self, iri: &str) -> Result<EntitySourceView, ApiError> {
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let view = view_entity(&state, &snapshot, &sources, iri)?;
        let entity = model::iri(iri);
        let scope = entity_scope_of(&state, &snapshot, &sources, &entity);
        let kind = view
            .kinds
            .first()
            .map_or(model::EntityKind::Class, |k| (*k).into());
        let mut comps = Vec::new();
        let mut head = None;
        for doc in &scope {
            let Some(document) = snapshot.document(*doc) else {
                continue;
            };
            let store = document.store();
            for key in store.by_iri(&entity) {
                if let Some(comp) = store.get(key) {
                    let slot = model::frame::place(comp, &entity, document.prefixes()).slot;
                    if slot == model::frame::Slot::Declaration && head.is_none() {
                        head = Some(*doc);
                    }
                    let own = !matches!(
                        slot,
                        model::frame::Slot::Usage | model::frame::Slot::GeneralClassAxiom
                    );
                    comps.push((*doc, store, Arc::new(comp.clone()), own));
                }
            }
        }
        let prefixes_doc = snapshot
            .current_ontology()
            .or(head)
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
        let frame = syntax::frame_text(kind, &entity, &view.name, head, &parts, &prefixes);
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
