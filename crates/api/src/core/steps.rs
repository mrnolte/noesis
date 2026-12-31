//! Transactions on the model: execute, undo and redo, and what the writer refuses.

use super::*;
use commands::Side;

impl Session {
    /// The turn to move through the history or to make a step on files: one at a time.
    pub(super) fn history_turn(&self) -> std::sync::MutexGuard<'_, ()> {
        match self.history.try_lock() {
            Ok(turn) => turn,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                tasks::pause::point("history.waiting");
                self.history.lock().unwrap_or_else(PoisonError::into_inner)
            }
        }
    }
}

impl Core {
    /// Applies `tx` on the writer thread; a rejection is an error with the structured reason.
    /// If a document it changes is still being mapped after opening, it waits for that first.
    pub fn execute(&self, tx: TransactionDto) -> Result<AppliedDto, ApiError> {
        let _span = logging::span!("execute").entered();
        self.inner.tasks.user_input();
        self.apply(tx.into())
    }

    /// Undoes the latest step; without one, the answer has no effect and names the current revision.
    pub fn undo(&self) -> Result<AppliedDto, ApiError> {
        self.moved_through(Side::Undo)
    }

    /// Redoes the latest undone step, with the same ids.
    pub fn redo(&self) -> Result<AppliedDto, ApiError> {
        self.moved_through(Side::Redo)
    }

    /// [`history_step`](Core::history_step); then the documents nothing keeps any more go
    /// ([`let_go`](Core::let_go)), also without an effect: steps may have been dropped on the way.
    fn moved_through(&self, side: Side) -> Result<AppliedDto, ApiError> {
        let result = self.history_step(side);
        self.let_go();
        result
    }

    /// Undoes or redoes the latest step. A step on files is reserved, does its work on the files, and the writer
    /// then moves exactly that step, before reloading, so that a failed reload leaves the step on the side the files
    /// are on. A step on files that fails stays where it is. One that the writer reaches by dropping steps without
    /// effect is the step taken too.
    fn history_step(&self, side: Side) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        let plain = || {
            self.request(|reply| match side {
                Side::Undo => Request::Undo { reply },
                Side::Redo => Request::Redo { reply },
            })
        };
        let Ok(state) = self.project() else {
            let (result, revision) = plain()?;
            return self.step(result.map_err(|r| self.rejected(r, None, &[]))?, revision);
        };
        let session = Arc::clone(&state.session);
        drop(state);
        let _one = session.history_turn();
        // It may have waited while another project opened, whose steps are not meant.
        self.still_open(&session)?;
        let before = self.inner.snapshots.latest();
        let reserve = || self.request(|reply| Request::ReserveExternal { side, reply });
        let (token, label) = match reserve()? {
            Some(reserved) => reserved,
            None => match plain()? {
                (Ok(Some(applied)), revision) => {
                    let bases = applied.changed.saved.clone();
                    let renamed = self.renamed_by(&applied, &before);
                    let answer = self.step(Some(applied), revision);
                    self.files_against_bases(&session, &bases);
                    return answer.map(|answer| AppliedDto { renamed, ..answer });
                }
                // Nothing applied: the steps dropped on the way may have left a step on files on top.
                (Ok(None), revision) => match reserve()? {
                    Some(reserved) => reserved,
                    None => return self.step(None, revision),
                },
                (result, revision) => {
                    return self.step(result.map_err(|r| self.rejected(r, None, &[]))?, revision);
                }
            },
        };
        let mut reservation = Reservation {
            core: self,
            side,
            token,
            label,
            ended: false,
        };
        tasks::pause::point("history.file_step");
        let done = self.file_step(&session, token, side == Side::Undo);
        reservation.end(done.is_ok())?;
        self.after_files(&session, &done?)?;
        Ok(AppliedDto {
            label: Some((&reservation.label).into()),
            ..AppliedDto::none(self.inner.snapshots.latest().revision())
        })
    }

    /// What the step `applied` right after `before` gave another name; nothing if other changes came before or after it,
    /// which cannot be told from it.
    fn renamed_by(&self, applied: &Applied, before: &model::Snapshot) -> Vec<crate::edit::Renamed> {
        let after = self.inner.snapshots.latest();
        let alone = before.revision().raw() + 1 == applied.revision.raw()
            && after.revision() == applied.revision;
        if alone {
            crate::edit::renamed_between(before, &after, &applied.changed.replaced)
        } else {
            Vec::new()
        }
    }

    /// Undoing or redoing a merge gave `docs` another base: whether their files hold it is seen now, not when the
    /// next save finds out. After an undo the file is to be decided about again; after a redo no longer.
    fn files_against_bases(&self, session: &Arc<Session>, docs: &BTreeSet<DocId>) {
        if docs.is_empty() {
            return;
        }
        let Ok(state) = self.project() else { return };
        if !Arc::ptr_eq(&state.session, session) {
            return;
        }
        let again = self.report_external(&state, docs, BTreeMap::new());
        drop(state);
        if again.is_empty() {
            return;
        }
        let paths: Vec<Utf8PathBuf> = again.into_values().collect();
        if let Err(err) = self.reload(&paths, &ReloadOptions::default()) {
            // The step is done; the watcher or the next save finds the files.
            logging::warn!(
                "cannot read the files after a merge was undone or redone",
                why = err
            );
        }
    }

    /// Applies the transaction that was refused for missing declarations under `token`, with the declarations
    /// added in the same undo step; `remember` makes adding them the user's setting.
    pub fn add_declarations(&self, token: u64, remember: bool) -> Result<AppliedDto, ApiError> {
        self.waiting(token, Waits::Declarations, false)?;
        // The decision is kept before the change goes: if it cannot be kept, the change still waits.
        if remember {
            self.user_settings().set(
                &settings::options::WRITE_MISSING_DECLARATIONS,
                Some(&settings::MissingDeclarations::Add),
            )?;
        }
        let pending = self
            .waiting(token, Waits::Declarations, true)?
            .ok_or_else(gone)?;
        let (tx, take) = pending.decided();
        self.apply_once(tx, take)
    }

    /// Applies the transaction that was refused under `token` because RDF would read it back as other components,
    /// with the components RDF reads, in one undo step: only those the refusal named
    /// ([`commands::Writer::apply_reading_back`]). Reading back anything else refuses it again, with a new token.
    pub fn accept_read_back(&self, token: u64) -> Result<AppliedDto, ApiError> {
        let pending = self
            .waiting(token, Waits::ReadBack, true)?
            .ok_or_else(gone)?;
        let (tx, take) = pending.decided();
        self.apply_once(tx, take)
    }

    /// Drops the change waiting under `token`, if it still waits.
    pub fn discard_declarations(&self, token: u64) {
        self.session()
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take_if(|pending| pending.token == token);
    }

    /// The change waiting under `token` for a decision of `kind`, taken with `take`; an error if none waits.
    fn waiting(&self, token: u64, kind: Waits, take: bool) -> Result<Option<Waiting>, ApiError> {
        let session = self.session();
        let mut pending = session
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match pending.as_ref() {
            Some(p) if p.token == token && p.waits() == kind => {
                Ok(if take { pending.take() } else { None })
            }
            _ => Err(gone()),
        }
    }

    /// The labels and sizes of the undo and redo stacks, for the menu.
    pub fn undo_state(&self) -> Result<UndoStateDto, ApiError> {
        let (state, revision) = self.request(|reply| Request::UndoState { reply })?;
        Ok(UndoStateDto::of(state, revision))
    }

    /// Applies `tx` once the source texts of the documents it changes are there. A refusal for missing declarations
    /// or for components RDF reads back as others waits for the user's decision, as the settings say.
    pub(super) fn apply(&self, tx: Transaction) -> Result<AppliedDto, ApiError> {
        self.apply_with(tx, true, commands::Accept::Nothing)
    }

    /// [`Core::apply`] of a transaction the user decided about: refused again for missing declarations, it is not
    /// asked about; `take`: what RDF reads back that it takes.
    fn apply_once(&self, tx: Transaction, take: commands::Accept) -> Result<AppliedDto, ApiError> {
        self.apply_with(tx, false, take)
    }

    fn apply_with(
        &self,
        tx: Transaction,
        ask: bool,
        take: commands::Accept,
    ) -> Result<AppliedDto, ApiError> {
        // Spans for measuring where a command waits.
        logging::span!("wait_for_mapping").in_scope(|| self.inner.mapping.wait(&tx.documents()))?;
        let targets: Vec<_> = tx
            .commands
            .iter()
            .map(crate::diagnostic::rejection::targets)
            .collect();
        // The setting takes every reading back, also beyond what a user agreed to.
        let take = if self.reads_differently_setting()? == settings::ReadsDifferently::Accept {
            commands::Accept::All
        } else {
            take
        };
        let all = matches!(take, commands::Accept::All);
        let sent = tx.clone();
        let result = logging::span!("writer").in_scope(|| {
            self.request(|reply| Request::Apply {
                tx: sent,
                take,
                reply,
            })
        })?;
        let applied = match result {
            Ok(applied) => applied,
            Err(Rejection::Invalid(violations))
                if ask && let Some(pending) = Waiting::declarations(&tx, &violations) =>
            {
                return self.missing_declarations(pending);
            }
            Err(rejection) => {
                // The user decides about all the refusal names, and only about that.
                let shown =
                    (!all && Waiting::reads_back(&rejection)).then(|| rejection.read_backs());
                let mut error = self.rejected(rejection, Some(&tx.label), &targets);
                if let Some(shown) = shown
                    && let ApiError::Rejected(refused) = &mut error
                {
                    let token = self.keep(Waiting::read_back(tx, shown))?;
                    // Without a place to offer it, nobody can decide: the change does not wait.
                    if !refused.offer(crate::diagnostic::QuickFix::new(
                        crate::message::msg!("fix-keep-what-rdf-reads"),
                        crate::diagnostic::QuickFixKind::AcceptReadBack { token },
                    )) {
                        self.discard_declarations(token);
                    }
                }
                return Err(error);
            }
        };
        self.applied(&applied);
        self.let_go();
        Ok(AppliedDto::of(&applied))
    }

    /// Adds the declarations of `pending` as the setting says, or keeps it for the user to decide.
    pub(super) fn missing_declarations(&self, pending: Waiting) -> Result<AppliedDto, ApiError> {
        if self.missing_declarations_setting()? == settings::MissingDeclarations::Add {
            let (tx, take) = pending.decided();
            return self.apply_once(tx, take);
        }
        let Decision::Declarations { format, .. } = &pending.decision else {
            return Err(gone());
        };
        let (format, iris) = (*format, pending.iris());
        let token = self.keep(pending)?;
        Err(ApiError::MissingDeclarations {
            format,
            iris,
            token: Some(token),
        })
    }

    /// Keeps `pending` for the user's decision, in place of the change that waited before, and returns its token.
    fn keep(&self, mut pending: Waiting) -> Result<u64, ApiError> {
        pending.token = NEXT_PENDING.fetch_add(1, Ordering::Relaxed);
        let token = pending.token;
        *self
            .project()?
            .session
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(pending);
        Ok(token)
    }

    /// The declarations of the documents `doc` imports, directly or not, for reading input in it (the RDF
    /// reader needs them to map constructs that use imported entities).
    pub(super) fn imports(
        &self,
        state: &ProjectState,
        snapshot: &model::Snapshot,
        sources: &Sources,
        doc: DocId,
    ) -> Vec<Arc<ParsedOntology>> {
        let closure = Imports::new(state, snapshot, sources).closure(doc);
        let session = &state.session;
        let mut cache = session
            .import_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        closure
            .into_iter()
            .filter(|d| *d != doc)
            .filter_map(|d| {
                let document = snapshot.document(d)?;
                if let Some((version, parsed)) = cache.get(&d)
                    && Arc::ptr_eq(version, document)
                {
                    return Some(Arc::clone(parsed));
                }
                let parsed = Arc::new(crate::view::declarations(document));
                cache.insert(d, (Arc::clone(document), Arc::clone(&parsed)));
                Some(parsed)
            })
            .collect()
    }

    /// Plans input as a task (it can take longer than 100 ms on large files) and waits for it.
    pub(super) fn plan_input(
        &self,
        snapshot: model::Snapshot,
        sources: Sources,
        doc: DocId,
        edits: Vec<syntax::TextEdit>,
        imports: Vec<Arc<ParsedOntology>>,
    ) -> Result<Result<PlannedInput, Message>, ApiError> {
        let name = crate::names::doc_label(&snapshot, doc);
        let handle = self.inner.tasks.submit(Planning {
            title: msg!("task-read-input", file = text(name)),
            work: Box::new(move || {
                let imports: Vec<&ParsedOntology> = imports.iter().map(|p| &**p).collect();
                commands::plan_input_planned(
                    &snapshot,
                    &sources,
                    doc,
                    edits,
                    &imports,
                    msg!("undo-typing"),
                )
                .map_err(|err| crate::refusal::input(&err))
            }),
        });
        // The planning read the input and found it wrong: an answer. The task failing or stopping is none.
        crate::task::taken(&handle)
    }

    /// Tells the task manager about an applied command: no task's result depends on a command yet, so
    /// none is stale; they are rescheduled, not cancelled.
    pub(super) fn applied(&self, applied: &Applied) {
        if !applied.changed.is_empty() {
            self.inner.tasks.command_applied(|_| false);
        }
    }

    /// `rejection` as the writer would refuse a transaction without targets: for tests of how refusals are shown.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn refuse(&self, rejection: Rejection) -> ApiError {
        self.rejected(rejection, None, &[])
    }

    /// The refusal `rejection` of the writer, located in the latest texts; `label` and `targets` are those of the refused
    /// transaction and its commands, none where none was sent. A change that came in between may move the places a little:
    /// the writer does not hand out the snapshot it refused on.
    pub(super) fn rejected(
        &self,
        rejection: Rejection,
        label: Option<&commands::Label>,
        targets: &[Vec<analysis::Target>],
    ) -> ApiError {
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        ApiError::Rejected(Box::new(crate::Refused::new(
            rejection, label, &snapshot, &sources, targets,
        )))
    }

    /// The answer to an undo or a redo that `applied` something or nothing, at `revision`.
    pub(super) fn step(
        &self,
        applied: Option<Applied>,
        revision: Revision,
    ) -> Result<AppliedDto, ApiError> {
        Ok(match applied {
            Some(applied) => {
                self.applied(&applied);
                AppliedDto::of(&applied)
            }
            None => AppliedDto::none(revision),
        })
    }
}

/// A step on files reserved by [`Core::history_step`]: ended once its work is done, or as not done if it is dropped
/// before, so that no reservation outlives its caller.
struct Reservation<'a> {
    core: &'a Core,
    side: Side,
    token: u64,
    label: commands::Label,
    ended: bool,
}

impl Reservation<'_> {
    fn end(&mut self, done: bool) -> Result<(), ApiError> {
        self.ended = true;
        self.core.request(|reply| Request::FinishExternal {
            side: self.side,
            token: self.token,
            label: self.label.clone(),
            done,
            reply,
        })
    }
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        if !self.ended {
            let _ = self.end(false);
        }
    }
}

/// Planning input as a task.
struct Planning {
    title: Message,
    work: Box<dyn FnOnce() -> Result<PlannedInput, Message> + Send>,
}

impl Task for Planning {
    type Output = Mutex<Option<Result<PlannedInput, Message>>>;

    fn title(&self) -> tasks::Words {
        self.title.clone().into()
    }

    fn kind(&self) -> TaskKind {
        // Work the user waits for, on the compute pool, never paused by input.
        TaskKind::Refactoring
    }

    fn cancellable(&self) -> bool {
        false
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
        ctx.indeterminate();
        Ok(Mutex::new(Some((self.work)())))
    }
}

/// The source of the tokens of [`Waiting`].
static NEXT_PENDING: AtomicU64 = AtomicU64::new(1);

/// The answer when the change a decision is for no longer waits.
fn gone() -> ApiError {
    ApiError::Invalid(msg!("error-decision-gone"))
}

/// A transaction the writer refused, kept until the user decides about it. One waits at a time, in the session of the
/// project, and goes with it.
pub(super) struct Waiting {
    token: u64,
    tx: Transaction,
    decision: Decision,
}

/// What the user decides about a [`Waiting`] transaction.
pub(super) enum Decision {
    /// Whether to add the declarations its documents' formats need.
    Declarations {
        /// The commands that add the declarations, document by document.
        additions: Vec<Command>,
        /// The format of the first document that needs them, for the message.
        format: model::Format,
    },
    /// Whether to take the components RDF reads back instead of those it cannot hold, as the refusal showed them.
    ReadBack(Vec<commands::ReadBack>),
}

/// The kind of a [`Decision`], which a token is valid for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waits {
    Declarations,
    ReadBack,
}

impl Waiting {
    /// The pending transaction for `tx`, if missing declarations are all the writer refused it for.
    fn declarations(tx: &Transaction, violations: &[commands::Violation]) -> Option<Waiting> {
        let mut additions = Vec::new();
        let mut format = None;
        for violation in violations {
            let commands::ViolationKind::MissingDeclarations {
                doc,
                format: f,
                entities,
            } = &violation.kind
            else {
                return None;
            };
            format.get_or_insert(*f);
            additions.extend(
                model::declarations::declarations(entities)
                    .into_iter()
                    .map(|comp| Command::AddComponent {
                        doc: *doc,
                        component: Arc::new(comp),
                    }),
            );
        }
        Some(Waiting {
            token: 0,
            tx: tx.clone(),
            decision: Decision::Declarations {
                additions,
                format: format?,
            },
        })
    }

    /// `tx`, refused because RDF reads it back as other components, as `shown`.
    fn read_back(tx: Transaction, shown: Vec<commands::ReadBack>) -> Waiting {
        Waiting {
            token: 0,
            tx,
            decision: Decision::ReadBack(shown),
        }
    }

    /// Whether `rejection` is only that RDF would read components back as others that it can take: not nothing,
    /// which would drop the change unseen.
    fn reads_back(rejection: &Rejection) -> bool {
        let Rejection::Invalid(violations) = rejection else {
            return false;
        };
        !violations.is_empty()
            && violations.iter().all(|v| {
                matches!(
                    &v.kind,
                    commands::ViolationKind::NotWritable {
                        reason: syntax::NotWritable::ReadsDifferently { reads_as, .. },
                        ..
                    } if !reads_as.is_empty()
                )
            })
    }

    fn waits(&self) -> Waits {
        match self.decision {
            Decision::Declarations { .. } => Waits::Declarations,
            Decision::ReadBack(_) => Waits::ReadBack,
        }
    }

    /// The declared IRIs, each once, sorted, for the question.
    fn iris(&self) -> Vec<String> {
        let Decision::Declarations { additions, .. } = &self.decision else {
            return Vec::new();
        };
        additions
            .iter()
            .filter_map(|cmd| match cmd {
                Command::AddComponent { component, .. } => {
                    model::declared(&component.component).map(|(_, iri)| iri.to_string())
                }
                _ => None,
            })
            .collect::<BTreeSet<String>>()
            .into_iter()
            .collect()
    }

    /// The transaction to apply now that the user decided, and what it takes of what RDF reads back: with the
    /// declarations added, one undo step, model and text alike; or as it was, taking what the refusal showed.
    fn decided(self) -> (Transaction, commands::Accept) {
        let mut tx = self.tx;
        match self.decision {
            Decision::Declarations { additions, .. } => {
                tx.commands.extend(additions);
                (tx, commands::Accept::Nothing)
            }
            Decision::ReadBack(shown) => (tx, commands::Accept::These(shown)),
        }
    }
}
