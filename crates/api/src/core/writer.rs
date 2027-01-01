//! The writer thread: it alone changes the model.

use commands::Side;

use super::*;

/// What hands a mapped source text to the writer thread and waits for its answer. The sender is taken only while
/// sending, so that the writer thread ends with the core.
pub(super) fn deliver_to_writer(requests: Arc<Mutex<Option<Sender<Request>>>>) -> Deliver {
    Box::new(move |doc, generation, version, text| {
        let Some(sender) = requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        else {
            return false;
        };
        let (reply, answer) = mpsc::channel();
        let sent = sender
            .send(Request::AttachSource {
                doc,
                generation,
                version,
                text: Box::new(text),
                reply,
            })
            .is_ok();
        drop(sender);
        sent && answer.recv().unwrap_or(false)
    })
}

/// Lets the open session go of the steps on files whose entries the writer dropped.
fn free_dropped(writer: &mut Writer, project: &RwLock<Option<Arc<ProjectState>>>) {
    let dropped = writer.take_dropped_external();
    if !dropped.is_empty()
        && let Some(session) = open_session(project)
    {
        session.forget_file_steps(&dropped);
    }
}

/// The files of the documents `set` changed between the snapshots `before` and `after`.
fn files<'a>(
    set: &ChangeSet,
    before: &'a model::Snapshot,
    after: &'a model::Snapshot,
) -> Vec<&'a Utf8Path> {
    set.documents()
        .union(&set.moved)
        .filter_map(|doc| after.document(*doc).or_else(|| before.document(*doc)))
        .map(|document| document.path())
        .collect()
}

/// Tells the log that the step `applied` was undone or redone, taken from `side`.
fn told_step(side: Side, applied: &Applied, before: &model::Snapshot, after: &model::Snapshot) {
    let files = || files(&applied.changed, before, after);
    let (step, revision) = (&applied.inverse.label, applied.revision);
    match side {
        Side::Undo => {
            logging::info!("undone", step = step, files = files(), revision = revision);
        }
        Side::Redo => {
            logging::info!("redone", step = step, files = files(), revision = revision);
        }
    }
}

/// Tells that the mapping of the texts in `set` ended, with a source text or without one.
fn tell_mapped(
    events: &Broadcast,
    set: &ChangeSet,
    before: (&model::Snapshot, &Sources),
    after: (&model::Snapshot, &Sources),
) {
    let mut event = ModelChanged::new(msg!("undo-map-source"), set, before, after, None);
    // Views that were partial show source order, stale marks and lines now, or that there are none.
    event.rerender = true;
    events.send(&Event::ModelChanged(event));
}

/// The writer thread: applies requests one after the other and reports every change with effect.
pub(super) fn run_writer(
    mut writer: Writer,
    requests: &Receiver<Request>,
    events: &Broadcast,
    mapping: &Mapping,
    project: &RwLock<Option<Arc<ProjectState>>>,
) {
    let changed = |writer: &Writer,
                   before: (&model::Snapshot, &Sources),
                   label: Message,
                   set: &ChangeSet,
                   input: Option<InputRef>,
                   how: Follow| {
        if !set.is_empty() {
            let after = (writer.snapshot(), writer.sources());
            // The caches of the project open now; a closed project's ended with it.
            let session = open_session(project);
            if let Some(session) = &session {
                session
                    .derived
                    .follow(set, before, (&after.0, &after.1), how);
                // Before the event: whoever asks for the entities after it finds the index carried over.
                session.entities.follow(before.0, &after.0, set);
            }
            let event = ModelChanged::new(label, set, before, (&after.0, &after.1), input);
            events.send(&Event::ModelChanged(event));
            // After the model: the diagnostics of the new revision.
            let followed = session
                .as_ref()
                .and_then(|session| session.analysis.follow(before.0, &after.0, set));
            if followed.as_ref().is_none_or(|c| !c.is_empty()) {
                let hex = |ids: &[analysis::FindingId]| {
                    ids.iter().map(|id| format!("{:016x}", id.0)).collect()
                };
                let event = match &followed {
                    Some(changes) => DiagnosticsChanged {
                        revision: after.0.revision().into(),
                        added: hex(&changes.added),
                        removed: hex(&changes.removed),
                        changed: hex(&changes.changed),
                        all: false,
                    },
                    None => DiagnosticsChanged {
                        revision: after.0.revision().into(),
                        added: Vec::new(),
                        removed: Vec::new(),
                        changed: Vec::new(),
                        all: true,
                    },
                };
                events.send(&Event::DiagnosticsChanged(event));
            }
        }
    };
    for request in requests {
        // What the request before dropped, also one that ended early.
        free_dropped(&mut writer, project);
        let before_snapshot = writer.snapshot();
        let before_sources = writer.sources();
        let before = (&before_snapshot, &before_sources);
        match request {
            Request::Load {
                documents,
                current,
                label,
                reply,
            } => {
                let (infos, pending) = project::add_documents(&mut writer, documents);
                let mut set = ChangeSet {
                    documents_added: infos.iter().map(|info| info.id).collect(),
                    ..ChangeSet::default()
                };
                let current = current.and_then(|path| infos.iter().find(|i| i.path == path));
                if let Some(info) = current {
                    let tx = Transaction {
                        label: label.clone().into(),
                        commands: vec![Command::SetCurrentOntology { doc: Some(info.id) }],
                        expected: writer.revision(),
                    };
                    match writer.apply(tx) {
                        Ok(applied) => set.current_ontology = applied.changed.current_ontology,
                        Err(err) => logging::warn!("cannot set the current ontology", why = err),
                    }
                }
                changed(&writer, before, label, &set, None, Follow::Rebuild);
                let _ = reply.send((infos, writer.revision(), pending));
            }
            Request::AttachSource {
                doc,
                generation,
                version,
                text,
                reply,
            } => {
                // A text of a mapping that was superseded or forgotten meanwhile is not taken.
                if mapping.is_dropped(doc, generation) {
                    let _ = reply.send(true);
                    continue;
                }
                let set = writer.attach_source(doc, &version, *text);
                if let Some(set) = &set {
                    let after = (writer.snapshot(), writer.sources());
                    if let Some(session) = open_session(project) {
                        session
                            .derived
                            .follow(set, before, (&after.0, &after.1), Follow::Rebuild);
                    }
                    tell_mapped(events, set, before, (&after.0, &after.1));
                    // After the event: whoever waited for the text gets it with the event sent. Views find the text
                    // in the snapshot already.
                    mapping.done(doc, generation);
                }
                let _ = reply.send(set.is_some());
            }
            Request::SourceFailed { doc, generation } => {
                // Read again or removed meanwhile: who shows it hears of that.
                if mapping.has_failed(doc, generation) {
                    let set = ChangeSet {
                        texts: BTreeSet::from([doc]),
                        ..ChangeSet::default()
                    };
                    tell_mapped(events, &set, before, before);
                }
            }
            Request::Apply { tx, take, reply } => {
                let result = writer.apply_reading_back(tx, &take);
                if let Ok(applied) = &result {
                    if !applied.changed.is_empty() {
                        logging::info!(
                            "changed",
                            step = applied.inverse.label,
                            files = files(&applied.changed, before.0, &writer.snapshot()),
                            revision = applied.revision
                        );
                    }
                    changed(
                        &writer,
                        before,
                        (&applied.inverse.label).into(),
                        &applied.changed,
                        None,
                        Follow::Carry,
                    );
                }
                let _ = reply.send(result);
            }
            Request::Input {
                planned,
                coalesce,
                doc,
                input,
                reply,
            } => {
                let result = writer.apply_planned(*planned, coalesce);
                if let Ok(applied) = &result {
                    // Typing is one step until it pauses, and tells one sentence.
                    if !applied.changed.is_empty() && !writer.joined_step() {
                        logging::info!(
                            "changed",
                            step = applied.inverse.label,
                            files = files(&applied.changed, before.0, &writer.snapshot()),
                            revision = applied.revision
                        );
                    }
                    changed(
                        &writer,
                        before,
                        (&applied.inverse.label).into(),
                        &applied.changed,
                        Some(input),
                        Follow::Carry,
                    );
                }
                let text = writer.sources().get(doc).cloned();
                let _ = reply.send((result, text));
            }
            Request::Undo { reply } => {
                let result = writer.undo();
                if let Ok(Some(applied)) = &result {
                    told_step(Side::Undo, applied, before.0, &writer.snapshot());
                    changed(
                        &writer,
                        before,
                        (&applied.inverse.label).into(),
                        &applied.changed,
                        None,
                        Follow::Carry,
                    );
                }
                let _ = reply.send((result, writer.revision()));
            }
            Request::Redo { reply } => {
                let result = writer.redo();
                if let Ok(Some(applied)) = &result {
                    told_step(Side::Redo, applied, before.0, &writer.snapshot());
                    changed(
                        &writer,
                        before,
                        (&applied.inverse.label).into(),
                        &applied.changed,
                        None,
                        Follow::Carry,
                    );
                }
                let _ = reply.send((result, writer.revision()));
            }
            Request::RecordExternal {
                session,
                label,
                token,
                undoable,
                reply,
            } => {
                // The history is the open project's: a step of a project closed meanwhile does not belong in it.
                let open = open_session(project).is_some_and(|open| Arc::ptr_eq(&open, &session));
                if open {
                    logging::info!("files changed", step = label);
                    writer.record_external(label.into(), token, undoable);
                    free_dropped(&mut writer, project);
                }
                let _ = reply.send(open);
            }
            Request::ReserveExternal { side, reply } => {
                let _ = reply.send(writer.reserve_external(side));
            }
            Request::FinishExternal {
                side,
                token,
                label,
                done,
                reply,
            } => {
                writer.finish_external(side, token, &label, done);
                if done {
                    match side {
                        Side::Undo => logging::info!("undone", step = label),
                        Side::Redo => logging::info!("redone", step = label),
                    }
                }
                free_dropped(&mut writer, project);
                let _ = reply.send(());
            }
            Request::SetUndoDepth(depth) => writer.set_undo_depth(depth),
            Request::UndoState { reply } => {
                let _ = reply.send((writer.undo_state(), writer.revision()));
            }
            Request::RedoDocuments { reply } => {
                let _ = reply.send(writer.redo_documents());
            }
            Request::External { build, reply } => {
                let change = build(&writer.snapshot(), writer.redo_documents());
                let read: Vec<DocId> = change.reloaded.iter().map(|r| r.doc).collect();
                let result = writer.apply_external(change);
                if let Ok(applied) = &result {
                    // Before the next request, which may be the text of a version that is gone now, and before anyone
                    // hears of the new ones.
                    let revision = writer.revision().raw();
                    for doc in read {
                        if !writer.is_pending(doc) {
                            mapping.supersede(doc, revision);
                        } else if applied.changed.texts.contains(&doc) {
                            mapping.expect(doc, revision);
                        }
                    }
                    mapping.forget(&applied.changed.documents_removed);
                    if !applied.changed.is_empty() {
                        logging::info!(
                            "files read again",
                            files = files(&applied.changed, before.0, &writer.snapshot()),
                            revision = writer.revision()
                        );
                    }
                    changed(
                        &writer,
                        before,
                        msg!("undo-external-change"),
                        &applied.changed,
                        None,
                        Follow::Rebuild,
                    );
                }
                // Removed documents are free when the caller learns they are gone.
                drop(before_sources);
                drop(before_snapshot);
                let _ = reply.send(result.map(|applied| (applied, writer.snapshot())));
            }
            Request::MarkSaved {
                session,
                job,
                file,
                reply,
            } => {
                let doc = job.doc;
                let record = {
                    // Held until the record is published: a reload that finds the file changed again either is seen
                    // here, or sees the document clean and reads it.
                    let versions = session.disk_versions();
                    // The save took what it wrote over along; what is there now came after it. The file does not hold
                    // the document any more, so that stays unsaved until the user decided.
                    if versions.known(doc) != Known::default() {
                        SaveRecord::Superseded
                    } else {
                        writer.mark_saved(&job, file)
                    }
                };
                if record == SaveRecord::Recorded {
                    let set = ChangeSet {
                        saved: BTreeSet::from([doc]),
                        ..ChangeSet::default()
                    };
                    changed(
                        &writer,
                        before,
                        msg!("undo-save"),
                        &set,
                        None,
                        Follow::Carry,
                    );
                }
                let _ = reply.send(record);
            }
            Request::SavedVersion { doc, reply } => {
                let _ = reply.send(writer.saved_version(doc));
            }
            Request::Trial(reply) => {
                let _ = reply.send(writer.trial());
            }
            Request::Merge { plan, reply } => {
                let result = writer.apply_merge(&plan);
                if let Ok(merged) = &result {
                    let set = &merged.applied.changed;
                    logging::info!(
                        "merged",
                        files = files(set, before.0, &writer.snapshot()),
                        conflicts = merged.conflicts,
                        revision = merged.applied.revision
                    );
                    changed(
                        &writer,
                        before,
                        msg!("undo-merge"),
                        set,
                        None,
                        Follow::Rebuild,
                    );
                }
                let _ = reply.send(result);
            }
            Request::Remove {
                docs,
                label,
                new_history,
                reply,
            } => {
                if new_history {
                    writer.new_history();
                    // Freed with the session they belong to, not with the next one's.
                    free_dropped(&mut writer, project);
                }
                let set = writer.remove_documents(&docs);
                changed(&writer, before, label, &set, None, Follow::Rebuild);
                // The removed documents are free when the caller learns they are gone.
                drop(before_sources);
                drop(before_snapshot);
                let _ = reply.send(writer.revision());
            }
        }
    }
}
