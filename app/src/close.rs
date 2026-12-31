//! Closing windows that may hold unsaved changes. The documents of a project live in the core of its project window,
//! but the text of a text tab lives only in the page of its window; so closing a project window together with its
//! editor windows (closing the window, closing or replacing its project, „Exit“) asks every one of them that holds
//! some, or the project window for all of them (`windows.unsaved_on_close`).
//!
//! An attempt first has every window it closes settle its input: what was typed just before and is still on its way
//! to the core is either taken or kept as unsaved input. Only once every one of them answered, or went, or could not
//! be reached, is it decided what is unsaved; a window that does not answer in time keeps everything open, as a
//! „Cancel“ does. After the last answer every window settles again.
//!
//! One attempt runs at a time. Its windows are asked one after the other, and nothing closes before every one agreed:
//! „Cancel“, a window that cannot be asked and a window asked that goes meanwhile end the attempt, and every window
//! stays as it is, with its changes. An agreement is about what was unsaved when the attempt started: a file or document
//! that changed in the meantime, even if it stayed unsaved, needs fresh consent. Whatever
//! the app sets for closing („Exit“ keeps the open projects) is set only then. A window that never answers a question
//! (its page broke) holds the attempt until it goes.

use std::collections::{BTreeSet, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use api::dto::{DocIdDto, ErrorDto};
use api::{DocId, UnsavedOnClose};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_specta::Event;

use crate::bridge::{focus, internal};
use crate::windows::{EDITOR_PREFIX, Windows};

/// What an attempt closes once every window agreed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// The window: a project window with its editor and tool windows, or an editor window alone.
    Window(String),
    /// The project of the project window: its page closes or replaces it then.
    Project(String),
    /// „Exit“: every project window.
    Exit,
}

impl Purpose {
    /// The window the attempt is for; it going ends the attempt.
    fn window(&self) -> Option<&str> {
        match self {
            Purpose::Window(label) | Purpose::Project(label) => Some(label),
            Purpose::Exit => None,
        }
    }
}

/// One window asked in an attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The window.
    pub label: String,
    /// The documents of the core with unsaved changes it asks about: a project window about all, an editor window
    /// about those whose files are gone and that go with it.
    pub unsaved: Vec<DocId>,
    /// The read-only documents whose files are gone and that go with the window: it names them, no save keeps them.
    pub lost: Vec<DocId>,
    /// The unsaved text of other windows it names too; they save it on „Save“.
    pub texts: Vec<String>,
    /// Whether it asks; otherwise it saves its text and agrees, or does not if that fails.
    pub ask: bool,
    /// The windows that save their text without asking if this one answers „Save“.
    pub then_save: Vec<String>,
}

impl Step {
    fn asking(label: &str) -> Step {
        Step {
            label: label.to_owned(),
            unsaved: Vec::new(),
            lost: Vec::new(),
            texts: Vec::new(),
            ask: true,
            then_save: Vec::new(),
        }
    }
}

/// What a project window and its editor windows hold unsaved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unsaved {
    /// The project window.
    pub owner: String,
    /// The documents of its core with unsaved changes.
    pub docs: Vec<DocId>,
    /// Its read-only documents whose files are gone.
    pub lost: Vec<DocId>,
    /// The files of its own text tabs with unsaved changes.
    pub owner_texts: Vec<String>,
    /// Its editor windows with unsaved text, and the files of that text.
    pub editors: Vec<(String, Vec<String>)>,
}

/// The windows to ask, in order, before the project window of `unsaved` closes with its editor windows.
pub fn steps(mode: UnsavedOnClose, unsaved: Unsaved) -> Vec<Step> {
    let owner_asks =
        !unsaved.docs.is_empty() || !unsaved.lost.is_empty() || !unsaved.owner_texts.is_empty();
    match mode {
        UnsavedOnClose::EachWindow => {
            let mut steps: Vec<Step> = unsaved
                .editors
                .iter()
                .map(|(label, _)| Step::asking(label))
                .collect();
            if owner_asks {
                steps.push(Step {
                    unsaved: unsaved.docs,
                    lost: unsaved.lost,
                    ..Step::asking(&unsaved.owner)
                });
            }
            steps
        }
        UnsavedOnClose::ProjectWindow => {
            if !owner_asks && unsaved.editors.is_empty() {
                return Vec::new();
            }
            let (then_save, texts): (Vec<String>, Vec<Vec<String>>) =
                unsaved.editors.into_iter().unzip();
            vec![Step {
                unsaved: unsaved.docs,
                lost: unsaved.lost,
                texts: texts.into_iter().flatten().collect(),
                then_save,
                ..Step::asking(&unsaved.owner)
            }]
        }
    }
}

/// What the windows of an attempt hold unsaved: what their agreement is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// Documents of a core with unsaved changes, by the window that asks about them, with the revision of that core:
    /// any edit since makes them something new. Read-only ones whose files are gone too, always with 0: nothing edits
    /// them.
    pub docs: Vec<(String, DocId, u64)>,
    /// Files of unsaved text, by the window that holds it, with their mark (renewed on edits).
    pub texts: Vec<(String, String, u64)>,
}

impl Held {
    /// What the project windows of `all` and their editor windows hold; `revision` of a project window's core,
    /// `mark` of a window's file.
    pub fn of(
        all: &[Unsaved],
        revision: impl Fn(&str) -> u64,
        mark: impl Fn(&str, &str) -> u64,
    ) -> Held {
        let mut held = Held::default();
        for unsaved in all {
            let owner = &unsaved.owner;
            let now = revision(owner);
            held.docs
                .extend(unsaved.docs.iter().map(|doc| (owner.clone(), *doc, now)));
            held.docs
                .extend(unsaved.lost.iter().map(|doc| (owner.clone(), *doc, 0)));
            let texts = std::iter::once((owner, &unsaved.owner_texts))
                .chain(unsaved.editors.iter().map(|(label, files)| (label, files)));
            for (label, files) in texts {
                held.texts.extend(
                    files
                        .iter()
                        .map(|file| (label.clone(), file.clone(), mark(label, file))),
                );
            }
        }
        held
    }
}

/// Once every window agreed to what `agreed` holds: the steps of `fresh` (the steps for what is unsaved `now`) whose
/// window holds something the agreement was not about: unsaved since, also again after „Save“, or in a window that
/// had nothing at the start. Empty: everything unsaved now was agreed to, and the windows may close.
pub fn again(agreed: &Held, now: &Held, fresh: Vec<Step>) -> Vec<Step> {
    let texts: Vec<&String> = now
        .texts
        .iter()
        .filter(|text| !agreed.texts.contains(text))
        .map(|(label, _, _)| label)
        .collect();
    let docs: Vec<(&String, &DocId)> = now
        .docs
        .iter()
        .filter(|doc| !agreed.docs.contains(doc))
        .map(|(owner, doc, _)| (owner, doc))
        .collect();
    fresh
        .into_iter()
        .filter(|step| {
            texts
                .iter()
                .any(|label| **label == step.label || step.then_save.contains(label))
                || docs.iter().any(|(owner, doc)| {
                    **owner == step.label && (step.unsaved.contains(doc) || step.lost.contains(doc))
                })
        })
        .collect()
}

/// A window's answer to [`CloseRequestedEvent`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Type)]
pub enum CloseAnswer {
    /// It saved what it asked about.
    Save,
    /// What it asked about may go.
    Discard,
    /// It stays open: „Cancel“, or saving failed.
    Cancel,
}

/// How an attempt ended.
#[derive(Debug)]
pub struct Ended {
    /// What it was for.
    pub purpose: Purpose,
    /// Whether every window agreed.
    pub agreed: bool,
    /// What the agreement is about.
    held: Held,
    pages: Vec<mpsc::Sender<()>>,
    /// Who waits for the outcome.
    reply: Option<mpsc::Sender<bool>>,
}

/// How long the windows of an attempt have to settle their input; one that takes longer keeps everything open.
const SETTLE_WAIT: Duration = Duration::from_secs(10);

/// What follows from a start, a settled window, an answer, a window going or the time for settling running out.
#[derive(Debug)]
pub enum Next {
    /// Have the windows `labels` settle their input.
    Settle {
        /// The attempt, which their answers name.
        attempt: u64,
        /// The windows.
        labels: Vec<String>,
    },
    /// Every window settled: decide what is unsaved now and ask about it ([`Closing::decide`]).
    Decide {
        /// The attempt.
        attempt: u64,
        /// What it is for.
        purpose: Purpose,
    },
    /// Ask the window of `step`.
    Ask {
        /// The attempt, which its answer names.
        attempt: u64,
        /// The window and what it asks about.
        step: Step,
    },
    /// The attempt is over.
    Ended(Ended),
    /// Nothing to do now.
    Wait,
}

/// Where an attempt stands.
#[derive(Debug)]
enum Phase {
    /// The windows that have not settled their input yet.
    Settling(BTreeSet<String>),
    /// Every window settled; what is unsaved is being decided ([`Closing::decide`]).
    Deciding,
    /// The window of this step is asked.
    Asking(Step),
}

struct Attempt {
    id: u64,
    purpose: Purpose,
    phase: Phase,
    /// Windows to check again after the last answer.
    labels: BTreeSet<String>,
    verifying: bool,
    /// Dropped together when the decision is made or the attempt is cancelled.
    pages: Vec<mpsc::Sender<()>>,
    queue: VecDeque<Step>,
    held: Held,
    reply: Option<mpsc::Sender<bool>>,
}

impl Attempt {
    /// It ended, not agreed: every window stays as it is.
    fn cancelled(self) -> Next {
        Next::Ended(Ended {
            purpose: self.purpose,
            agreed: false,
            pages: Vec::new(),
            held: self.held,
            reply: self.reply,
        })
    }
}

#[derive(Default)]
struct State {
    last: u64,
    attempt: Option<Attempt>,
    detaching: BTreeSet<String>,
    projects: std::collections::HashMap<String, Vec<mpsc::Sender<()>>>,
}

/// The attempt to close under way, if any.
#[derive(Default)]
pub struct Closing {
    state: Mutex<State>,
}

/// The origin must stay open until the hidden editor has accepted its tabs or failed.
pub(crate) struct Detaching<'a> {
    closing: &'a Closing,
    origin: String,
}

impl Drop for Detaching<'_> {
    fn drop(&mut self) {
        self.closing.lock().detaching.remove(&self.origin);
    }
}

impl Closing {
    /// The project command keeps its pages still through success and every error return.
    pub(crate) fn take_pages(&self, label: &str) -> Option<Vec<mpsc::Sender<()>>> {
        self.lock().projects.remove(label)
    }

    pub(crate) fn detaching(&self, origin: &str) -> Option<Detaching<'_>> {
        let mut state = self.lock();
        if state.attempt.is_some() || !state.detaching.insert(origin.to_owned()) {
            return None;
        }
        Some(Detaching {
            closing: self,
            origin: origin.to_owned(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// While an attempt runs: its open question asked again, or nothing while it settles or decides.
    fn running_again(running: &Attempt) -> Next {
        match &running.phase {
            Phase::Asking(step) => Next::Ask {
                attempt: running.id,
                step: step.clone(),
            },
            Phase::Settling(_) | Phase::Deciding => Next::Wait,
        }
    }

    #[cfg(test)]
    /// Starts directly at the questions for tests of the queue.
    pub fn ask_again(
        &self,
        purpose: Purpose,
        steps: Vec<Step>,
        held: Held,
        reply: Option<mpsc::Sender<bool>>,
    ) -> Next {
        let mut state = self.lock();
        if let Some(running) = &state.attempt {
            return Closing::running_again(running);
        }
        state.last += 1;
        let attempt = Attempt {
            id: state.last,
            purpose,
            phase: Phase::Deciding,
            labels: BTreeSet::new(),
            verifying: false,
            pages: Vec::new(),
            queue: steps.into(),
            held,
            reply,
        };
        advance(&mut state, attempt)
    }

    /// Starts the attempt for `purpose` by having the windows `labels` settle their input; `reply` hears whether it
    /// ends agreed. While another attempt runs, its open question is asked again, or nothing happens while it settles
    /// or decides, and `reply` hears `false`.
    pub fn settle(
        &self,
        purpose: Purpose,
        labels: Vec<String>,
        reply: Option<mpsc::Sender<bool>>,
    ) -> Next {
        let mut state = self.lock();
        if let Some(running) = &state.attempt {
            return Closing::running_again(running);
        }
        if labels.iter().any(|label| state.detaching.contains(label)) {
            if let Some(reply) = reply {
                let _ = reply.send(false);
            }
            return Next::Wait;
        }
        state.last += 1;
        let id = state.last;
        let settling: BTreeSet<String> = labels.into_iter().collect();
        let (phase, next) = if settling.is_empty() {
            let next = Next::Decide {
                attempt: id,
                purpose: purpose.clone(),
            };
            (Phase::Deciding, next)
        } else {
            let next = Next::Settle {
                attempt: id,
                labels: settling.iter().cloned().collect(),
            };
            (Phase::Settling(settling.clone()), next)
        };
        state.attempt = Some(Attempt {
            id,
            purpose,
            phase,
            labels: settling,
            verifying: false,
            pages: Vec::new(),
            queue: VecDeque::new(),
            held: Held::default(),
            reply,
        });
        next
    }

    #[cfg(test)]
    /// Whether the attempt `attempt` waits for the window `label` to settle.
    pub fn waits_for(&self, label: &str, attempt: u64) -> bool {
        self.lock().attempt.as_ref().is_some_and(|running| {
            running.id == attempt
                && matches!(&running.phase, Phase::Settling(labels) if labels.contains(label))
        })
    }

    /// The window `label` settled its input for the attempt `attempt`; once every window did, it is decided.
    pub fn settled(&self, label: &str, attempt: u64) -> Next {
        let mut state = self.lock();
        let Some(running) = state.attempt.as_mut().filter(|a| a.id == attempt) else {
            return Next::Wait;
        };
        settle_one(running, label)
    }

    /// The time for settling the attempt `attempt` is over: if a window has not answered, it ends, and every window
    /// stays as it is.
    pub fn expired(&self, attempt: u64) -> Next {
        let mut state = self.lock();
        match state
            .attempt
            .take_if(|a| a.id == attempt && matches!(a.phase, Phase::Settling(_)))
        {
            Some(running) => {
                if let Phase::Settling(labels) = &running.phase {
                    api::logging::warn!(
                        "windows did not settle their input in time; nothing closes",
                        windows = labels
                            .iter()
                            .map(|label| crate::windows::WindowLabel(label))
                            .collect::<Vec<_>>()
                    );
                }
                running.cancelled()
            }
            None => Next::Wait,
        }
    }

    /// Asks the windows of `steps` about what they `held` once the attempt `attempt` settled.
    pub fn decide(&self, attempt: u64, steps: Vec<Step>, held: Held) -> Next {
        let mut state = self.lock();
        let Some(mut running) = state
            .attempt
            .take_if(|a| a.id == attempt && matches!(a.phase, Phase::Deciding))
        else {
            return Next::Wait;
        };
        running.queue = if running.verifying {
            again(&running.held, &held, steps)
        } else {
            steps
        }
        .into();
        running.held = held;
        if !running.queue.is_empty() {
            running.pages.clear();
        }
        advance(&mut state, running)
    }

    /// The window `label` answered the question of the attempt `attempt`; an answer to another question does nothing.
    pub fn answer(&self, label: &str, attempt: u64, answer: CloseAnswer) -> Next {
        let mut state = self.lock();
        let Some(mut running) = state.attempt.take_if(|a| {
            a.id == attempt && matches!(&a.phase, Phase::Asking(step) if step.label == label)
        }) else {
            return Next::Wait;
        };
        match answer {
            CloseAnswer::Cancel => running.cancelled(),
            CloseAnswer::Save => {
                if let Phase::Asking(step) = &mut running.phase {
                    // Agreed to is saving them: one that is unsaved all the same is asked about again, not lost.
                    running.held.docs.retain(|(owner, doc, _)| {
                        *owner != step.label || !step.unsaved.contains(doc)
                    });
                    let then_save = std::mem::take(&mut step.then_save);
                    for label in then_save.iter().rev() {
                        running.queue.push_front(Step {
                            ask: false,
                            ..Step::asking(label)
                        });
                    }
                }
                advance(&mut state, running)
            }
            CloseAnswer::Discard => advance(&mut state, running),
        }
    }

    /// The window `label` is gone. The attempt for it, or one waiting for its answer, ends; otherwise it is neither
    /// asked nor waited for while the others settle.
    pub fn gone(&self, label: &str) -> Next {
        let mut state = self.lock();
        state.projects.remove(label);
        let Some(running) = state.attempt.as_mut() else {
            return Next::Wait;
        };
        let asked = matches!(&running.phase, Phase::Asking(step) if step.label == label);
        if asked || running.purpose.window() == Some(label) {
            return state.attempt.take().map_or(Next::Wait, Attempt::cancelled);
        }
        running.labels.remove(label);
        running.queue.retain(|step| step.label != label);
        if let Phase::Asking(step) = &mut running.phase {
            step.then_save.retain(|other| other != label);
        }
        for step in &mut running.queue {
            step.then_save.retain(|other| other != label);
        }
        // A window that goes while the others settle has nothing left to settle.
        settle_one(running, label)
    }

    /// Whether an attempt runs.
    pub fn running(&self) -> bool {
        self.lock().attempt.is_some()
    }
}

/// The window `label` of `running` settled, or went: once none is left to settle, it is decided.
fn settle_one(running: &mut Attempt, label: &str) -> Next {
    let Phase::Settling(labels) = &mut running.phase else {
        return Next::Wait;
    };
    if !labels.remove(label) || !labels.is_empty() {
        return Next::Wait;
    }
    running.phase = Phase::Deciding;
    Next::Decide {
        attempt: running.id,
        purpose: running.purpose.clone(),
    }
}

/// Asks the next window of `attempt`, or ends it agreed if none is left.
fn advance(state: &mut State, mut attempt: Attempt) -> Next {
    match attempt.queue.pop_front() {
        Some(step) => {
            let id = attempt.id;
            attempt.phase = Phase::Asking(step.clone());
            state.attempt = Some(attempt);
            Next::Ask { attempt: id, step }
        }
        None if matches!(attempt.phase, Phase::Asking(_)) && !attempt.labels.is_empty() => {
            // A new id keeps delayed answers and the previous timeout out of this round.
            state.last += 1;
            attempt.id = state.last;
            attempt.verifying = true;
            attempt.phase = Phase::Settling(attempt.labels.clone());
            let next = Next::Settle {
                attempt: attempt.id,
                labels: attempt.labels.iter().cloned().collect(),
            };
            state.attempt = Some(attempt);
            next
        }
        None => Next::Ended(Ended {
            purpose: attempt.purpose,
            agreed: true,
            pages: attempt.pages,
            held: attempt.held,
            reply: attempt.reply,
        }),
    }
}

/// To a window: it is asked whether it may close, as part of the attempt `attempt`. It answers with `answer_close`.
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct CloseRequestedEvent {
    /// The attempt, which the answer names.
    pub attempt: u64,
    /// The documents of the core with unsaved changes it asks about too.
    pub unsaved: Vec<DocIdDto>,
    /// The read-only documents whose files are gone: closing loses them, and no save keeps them.
    pub lost: Vec<DocIdDto>,
    /// The unsaved text of other windows of the project it names too; they save it on „Save“.
    pub texts: Vec<String>,
    /// Whether it asks; otherwise it saves its text and answers `Save`, or `Cancel` if that fails.
    pub ask: bool,
}

/// To a window: settle the input of the attempt `attempt` (what was typed just before goes to the core, or stays as
/// input not taken) and answer with `answer_settle`.
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct SettleRequestedEvent {
    /// The attempt, which the answer names.
    pub attempt: u64,
}

/// The windows whose input settles before `purpose` is decided: those it closes, with their editor windows. One whose
/// page never came up has no input and could not answer.
fn settling(windows: &Windows, purpose: &Purpose) -> Vec<String> {
    let owners = match purpose {
        Purpose::Window(label) | Purpose::Project(label) => vec![label.clone()],
        Purpose::Exit => windows.labels(),
    };
    owners
        .into_iter()
        .flat_map(|owner| {
            let editors = windows.editors_of(&owner);
            std::iter::once(owner).chain(editors)
        })
        .filter(|label| windows.is_ready(label))
        .collect()
}

/// `windows.unsaved_on_close` from the user settings now.
fn mode(app: &AppHandle) -> UnsavedOnClose {
    app.try_state::<crate::shell::Shell>()
        .map(|shell| api::unsaved_on_close(&shell.settings))
        .unwrap_or(UnsavedOnClose::EachWindow)
}

/// What the project window `owner` and its editor windows hold unsaved.
fn unsaved_of(app: &AppHandle, owner: &str) -> Unsaved {
    let windows = app.state::<Windows>();
    Unsaved {
        owner: owner.to_owned(),
        docs: windows
            .core(owner)
            .map(|core| core.unsaved_documents())
            .unwrap_or_default(),
        lost: windows
            .core(owner)
            .map(|core| core.lost_documents())
            .unwrap_or_default(),
        owner_texts: windows.unsaved_texts(owner),
        editors: windows
            .editors_of(owner)
            .into_iter()
            .filter_map(|label| {
                let texts = windows.unsaved_texts(&label);
                (!texts.is_empty()).then_some((label, texts))
            })
            .collect(),
    }
}

/// The windows to ask for `purpose` about what is unsaved now, and what that is: before the window `label` closes (a
/// project window with its editor windows, or an editor window alone), before its project closes, or before „Exit“
/// (every project window).
fn scope(app: &AppHandle, purpose: &Purpose) -> (Vec<Step>, Held) {
    let windows = app.state::<Windows>();
    let revision = |label: &str| {
        windows
            .core(label)
            .and_then(|core| core.project_info().ok())
            .map_or(0, |info| info.revision.0)
    };
    let owners = match purpose {
        Purpose::Window(label) if !windows.is_project_window(label) => {
            let texts = windows.unsaved_text_marks(label);
            // The documents of the project stay with it, but not one whose file is gone and that only this window shows.
            let own = windows.shown_only_by(label);
            let (mut docs, mut lost) = windows
                .core(label)
                .map(|core| (core.gone_documents(), core.lost_documents()))
                .unwrap_or_default();
            docs.retain(|doc| own.contains(doc));
            lost.retain(|doc| own.contains(doc));
            let steps = if texts.is_empty() && docs.is_empty() && lost.is_empty() {
                Vec::new()
            } else {
                vec![Step {
                    unsaved: docs.clone(),
                    lost: lost.clone(),
                    ..Step::asking(label)
                }]
            };
            let now = revision(label);
            let held = Held {
                docs: docs
                    .into_iter()
                    .map(|doc| (label.clone(), doc, now))
                    .chain(lost.into_iter().map(|doc| (label.clone(), doc, 0)))
                    .collect(),
                texts: texts
                    .into_iter()
                    .map(|(file, mark)| (label.clone(), file, mark))
                    .collect(),
            };
            return (steps, held);
        }
        Purpose::Window(label) | Purpose::Project(label) => vec![label.clone()],
        Purpose::Exit => windows.labels(),
    };
    let mode = mode(app);
    let all: Vec<Unsaved> = owners.iter().map(|owner| unsaved_of(app, owner)).collect();
    let mark = |label: &str, file: &str| {
        windows
            .unsaved_text_marks(label)
            .into_iter()
            .find_map(|(known, mark)| (known == file).then_some(mark))
            .unwrap_or(0)
    };
    let held = Held::of(&all, revision, mark);
    let steps = all
        .into_iter()
        .flat_map(|unsaved| steps(mode, unsaved))
        .collect();
    (steps, held)
}

/// Starts the attempt for `purpose`, its windows settling their input first; `reply` hears whether it ends agreed.
fn start(app: &AppHandle, purpose: Purpose, reply: Option<mpsc::Sender<bool>>) {
    let labels = settling(&app.state::<Windows>(), &purpose);
    let next = app.state::<Closing>().settle(purpose, labels, reply);
    follow(app, next);
}

/// Whether the window `label` closes without an attempt: an editor window whose page never came up holds nothing and
/// does not show yet. Its page closes it when nothing of what it showed is left, also while another attempt runs.
fn goes_unasked(windows: &Windows, label: &str) -> bool {
    label.starts_with(EDITOR_PREFIX) && !windows.is_ready(label)
}

/// The user wants to close the window `label` (its ×).
pub(crate) fn window(app: &AppHandle, label: &str) {
    if goes_unasked(&app.state::<Windows>(), label) {
        destroy(app, label);
        return;
    }
    start(app, Purpose::Window(label.to_owned()), None);
}

/// „Exit“: every project window, after every one of them and its editor windows agreed.
pub(crate) fn exit(app: &AppHandle) {
    start(app, Purpose::Exit, None);
}

/// The window `label` is gone: an attempt for it or waiting for it ends.
pub(crate) fn gone(app: &AppHandle, label: &str) {
    let next = app.state::<Closing>().gone(label);
    follow(app, next);
}

/// Does what `next` says.
fn follow(app: &AppHandle, next: Next) {
    match next {
        Next::Wait => {}
        Next::Settle { attempt, labels } => {
            for label in labels {
                if app.get_webview_window(&label).is_none() {
                    let next = app.state::<Closing>().settled(&label, attempt);
                    follow(app, next);
                    continue;
                }
                // Failed delivery to a live page must time out like a missing answer.
                if let Err(err) = (SettleRequestedEvent { attempt }).emit_to(app, label.as_str()) {
                    api::logging::warn!(
                        "cannot have the window settle its input",
                        why = crate::bridge::native_reason(&err),
                        window = crate::windows::WindowLabel(&label)
                    );
                }
            }
            let timer = app.clone();
            let waited = std::thread::Builder::new()
                .name("close-settle-wait".to_owned())
                .spawn(move || {
                    std::thread::sleep(SETTLE_WAIT);
                    let next = timer.state::<Closing>().expired(attempt);
                    follow(&timer, next);
                });
            if let Err(err) = waited {
                api::logging::warn!("cannot time the settling; it ends now", why = err);
                let next = app.state::<Closing>().expired(attempt);
                follow(app, next);
            }
        }
        Next::Decide { attempt, purpose } => {
            let (steps, held) = scope(app, &purpose);
            let next = app.state::<Closing>().decide(attempt, steps, held);
            follow(app, next);
        }
        Next::Ask { attempt, step } => {
            focus(app, &step.label);
            let event = CloseRequestedEvent {
                attempt,
                unsaved: step.unsaved.iter().copied().map(Into::into).collect(),
                lost: step.lost.iter().copied().map(Into::into).collect(),
                texts: step.texts.clone(),
                ask: step.ask,
            };
            if let Err(err) = event.emit_to(app, step.label.as_str()) {
                // Not asked, not closed: the window keeps its changes.
                api::logging::warn!(
                    "cannot ask before closing; it stays open",
                    why = crate::bridge::native_reason(&err),
                    window = crate::windows::WindowLabel(&step.label)
                );
                let next = app
                    .state::<Closing>()
                    .answer(&step.label, attempt, CloseAnswer::Cancel);
                follow(app, next);
            }
        }
        Next::Ended(ended) => {
            if ended.agreed {
                let (fresh, now) = scope(app, &ended.purpose);
                let ask = again(&ended.held, &now, fresh);
                if !ask.is_empty() {
                    // The scope changed even after verification. Include any new windows in a fresh attempt.
                    start(app, ended.purpose, ended.reply);
                    return;
                }
            }
            if let Some(reply) = ended.reply {
                if ended.agreed
                    && let Purpose::Project(label) = &ended.purpose
                {
                    let closing = app.state::<Closing>();
                    let mut state = closing.lock();
                    state.projects.insert(label.clone(), ended.pages);
                    if reply.send(true).is_err() {
                        state.projects.remove(label);
                    }
                    return;
                }
                let _ = reply.send(ended.agreed);
            }
            if !ended.agreed {
                return;
            }
            match ended.purpose {
                Purpose::Window(label) => destroy(app, &label),
                Purpose::Project(_) => {}
                Purpose::Exit => exit_now(app),
            }
        }
    }
}

fn destroy(app: &AppHandle, label: &str) {
    if let Some(window) = app.get_webview_window(label)
        && let Err(err) = window.destroy()
    {
        api::logging::warn!(
            "cannot close the window",
            why = crate::bridge::native_reason(&err),
            window = crate::windows::WindowLabel(label)
        );
    }
}

/// Every window agreed to „Exit“: the projects open now are the ones to open at the next start, every project window
/// goes, and the app ends with the last one.
fn exit_now(app: &AppHandle) {
    crate::shell::exiting(app);
    crate::shell::hide_welcome(app);
    let owners = app.state::<Windows>().labels();
    if owners.is_empty() {
        app.exit(0);
        return;
    }
    for owner in owners {
        destroy(app, &owner);
    }
}

/// Asks the windows of this project window's project, as before closing the window, whether the project may close
/// or be replaced; `true` once every one agreed (saved, or its changes may go), `false` on „Cancel“ or while another
/// attempt runs.
#[tauri::command]
#[specta::specta]
pub async fn request_close(app: AppHandle, window: WebviewWindow) -> Result<bool, ErrorDto> {
    let label = window.label().to_owned();
    if !app.state::<Windows>().is_project_window(&label) {
        return Err(internal(format!("{label} is no project window")));
    }
    let (reply, outcome) = mpsc::channel();
    start(&app, Purpose::Project(label), Some(reply));
    tauri::async_runtime::spawn_blocking(move || outcome.recv().unwrap_or(false))
        .await
        .map_err(crate::bridge::native_for("request_close"))
}

/// This window settled its input for the attempt `attempt`; `files` are the files it holds unsaved now, also typed
/// input the core did not take. Each entry in `versions` identifies the edits held at the corresponding path.
#[tauri::command]
#[specta::specta]
pub async fn answer_settle(
    app: AppHandle,
    window: WebviewWindow,
    attempt: u64,
    files: Vec<String>,
    versions: Vec<Vec<u64>>,
) {
    let closing = app.state::<Closing>();
    // A confirmed page holds its input still until all pages have been checked, including on timeout.
    let (release, checked) = mpsc::channel();
    let next = {
        let mut state = closing.lock();
        let Some(running) = state.attempt.as_mut().filter(|a| a.id == attempt) else {
            return;
        };
        if !matches!(&running.phase, Phase::Settling(labels) if labels.contains(window.label()))
            || versions.len() != files.len()
        {
            return;
        }
        app.state::<Windows>()
            .settle_texts(window.label(), files, versions);
        running.pages.push(release);
        settle_one(running, window.label())
    };
    follow(&app, next);
    let _ = tauri::async_runtime::spawn_blocking(move || checked.recv()).await;
}

/// This window answers the question `attempt` about closing.
#[tauri::command]
#[specta::specta]
pub fn answer_close(app: AppHandle, window: WebviewWindow, attempt: u64, answer: CloseAnswer) {
    let next = app
        .state::<Closing>()
        .answer(window.label(), attempt, answer);
    follow(&app, next);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(n: u32) -> DocId {
        DocId::from_raw(n)
    }

    fn unsaved() -> Unsaved {
        Unsaved {
            owner: "main".to_owned(),
            docs: vec![doc(1)],
            lost: Vec::new(),
            owner_texts: Vec::new(),
            editors: vec![
                ("editor-main-1".to_owned(), vec!["a.md".to_owned()]),
                ("editor-main-2".to_owned(), vec!["b.md".to_owned()]),
            ],
        }
    }

    /// What `all` holds, every core at revision 0 and every file with mark 0.
    fn held(all: &[Unsaved]) -> Held {
        Held::of(all, |_| 0, |_, _| 0)
    }

    fn labels(steps: &[Step]) -> Vec<&str> {
        steps.iter().map(|s| s.label.as_str()).collect()
    }

    fn asked(next: Next) -> (u64, Step) {
        match next {
            Next::Ask { attempt, step } => (attempt, step),
            other => panic!("not asked: {other:?}"),
        }
    }

    fn ended(next: Next) -> (Purpose, bool) {
        match next {
            Next::Ended(ended) => (ended.purpose, ended.agreed),
            other => panic!("not ended: {other:?}"),
        }
    }

    fn decided(next: Next) -> (u64, Purpose) {
        match next {
            Next::Decide { attempt, purpose } => (attempt, purpose),
            other => panic!("not decided: {other:?}"),
        }
    }

    /// The attempt that settles `labels` before closing `purpose`.
    fn settle_attempt(closing: &Closing, purpose: Purpose, labels: &[&str]) -> u64 {
        let labels = labels.iter().map(|l| (*l).to_owned()).collect();
        match closing.settle(purpose, labels, None) {
            Next::Settle { attempt, .. } => attempt,
            other => panic!("not settling: {other:?}"),
        }
    }

    #[test]
    fn project_pages_stay_held_until_the_command_finishes() {
        let closing = Closing::default();
        let id = settle_attempt(&closing, Purpose::Project("main".into()), &["main"]);
        let (page, released) = mpsc::channel();
        closing.lock().attempt.as_mut().unwrap().pages.push(page);
        decided(closing.settled("main", id));
        let Next::Ended(outcome) = closing.decide(id, vec![], Held::default()) else {
            panic!("expected agreement");
        };
        closing.lock().projects.insert("main".into(), outcome.pages);
        let held = closing.take_pages("main").unwrap();
        assert_eq!(released.try_recv(), Err(mpsc::TryRecvError::Empty));
        drop(held);
        assert_eq!(released.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }

    #[test]
    fn close_settles_windows_before_deciding() {
        let closing = Closing::default();
        let purpose = Purpose::Window("main".to_owned());
        let attempt = settle_attempt(&closing, purpose.clone(), &["main", "editor-main-1"]);
        assert!(closing.waits_for("main", attempt));
        assert!(matches!(closing.settled("main", attempt), Next::Wait));
        assert!(!closing.waits_for("main", attempt), "settled once");
        assert_eq!(
            decided(closing.settled("editor-main-1", attempt)),
            (attempt, purpose)
        );
        let (asked_in, step) = asked(closing.decide(
            attempt,
            steps(UnsavedOnClose::EachWindow, unsaved()),
            Held::default(),
        ));
        assert_eq!((asked_in, step.label.as_str()), (attempt, "editor-main-1"));
    }

    #[test]
    fn nothing_is_asked_until_deciding_is_done() {
        let closing = Closing::default();
        let purpose = Purpose::Window("main".to_owned());
        let attempt = settle_attempt(&closing, purpose.clone(), &["main"]);
        assert!(matches!(
            closing.answer("main", attempt, CloseAnswer::Save),
            Next::Wait
        ));
        assert!(matches!(
            closing.decide(attempt, Vec::new(), Held::default()),
            Next::Wait
        ));
        assert!(
            matches!(closing.settled("main", attempt + 1), Next::Wait),
            "another attempt"
        );
        decided(closing.settled("main", attempt));
        // A second close between settling and deciding waits; it does not end this one.
        assert!(matches!(
            closing.settle(purpose.clone(), vec!["main".to_owned()], None),
            Next::Wait
        ));
        assert!(matches!(
            closing.ask_again(purpose, Vec::new(), Held::default(), None),
            Next::Wait
        ));
        assert!(matches!(
            closing.answer("", attempt, CloseAnswer::Cancel),
            Next::Wait
        ));
        assert!(closing.running());
        // The time running out after it settled changes nothing.
        assert!(matches!(closing.expired(attempt), Next::Wait));
    }

    #[test]
    fn close_stays_open_without_settle_answer() {
        let closing = Closing::default();
        let (reply, outcome) = mpsc::channel();
        let next = closing.settle(Purpose::Exit, vec!["main".to_owned()], Some(reply));
        let Next::Settle { attempt, .. } = next else {
            panic!("not settling: {next:?}");
        };
        assert!(
            matches!(closing.expired(attempt + 1), Next::Wait),
            "another attempt's time"
        );
        let Next::Ended(ended) = closing.expired(attempt) else {
            panic!("not ended");
        };
        assert!(!ended.agreed);
        if let Some(reply) = ended.reply {
            let _ = reply.send(ended.agreed);
        }
        assert_eq!(outcome.recv().ok(), Some(false));
        assert!(!closing.running());
        assert!(
            matches!(closing.settled("main", attempt), Next::Wait),
            "too late"
        );
    }

    #[test]
    fn a_window_going_while_settling_is_not_waited_for() {
        let closing = Closing::default();
        let attempt = settle_attempt(&closing, Purpose::Exit, &["main", "editor-main-1"]);
        assert!(matches!(closing.gone("editor-main-1"), Next::Wait));
        decided(closing.settled("main", attempt));
        // The window the attempt is for going ends it.
        let closing = Closing::default();
        settle_attempt(
            &closing,
            Purpose::Window("main".to_owned()),
            &["main", "editor-main-1"],
        );
        assert_eq!(
            ended(closing.gone("main")),
            (Purpose::Window("main".to_owned()), false)
        );
    }

    #[test]
    fn exit_asks_for_input_taken_while_settling() {
        // Settled, the input of the window made a document unsaved: deciding only then, the question includes it.
        let closing = Closing::default();
        let attempt = settle_attempt(&closing, Purpose::Exit, &["main"]);
        let (attempt, _) = decided(closing.settled("main", attempt));
        let after = Unsaved {
            owner: "main".to_owned(),
            docs: vec![doc(2)],
            ..Unsaved::default()
        };
        let (_, step) = asked(closing.decide(
            attempt,
            steps(UnsavedOnClose::EachWindow, after.clone()),
            held(&[after]),
        ));
        assert_eq!(step.unsaved, [doc(2)]);
    }

    #[test]
    fn without_windows_to_settle_it_is_decided_at_once() {
        let closing = Closing::default();
        decided(closing.settle(Purpose::Exit, Vec::new(), None));
    }

    #[test]
    fn each_window_asks_its_editors_then_the_project_window() {
        let steps = steps(UnsavedOnClose::EachWindow, unsaved());
        assert_eq!(labels(&steps), ["editor-main-1", "editor-main-2", "main"]);
        assert!(steps.iter().all(|s| s.ask && s.texts.is_empty()));
        assert_eq!(steps[2].unsaved, [doc(1)]);
        // Nothing unsaved anywhere: nobody asks.
        let clean = Unsaved {
            owner: "main".to_owned(),
            ..Unsaved::default()
        };
        assert!(super::steps(UnsavedOnClose::EachWindow, clean.clone()).is_empty());
        assert!(super::steps(UnsavedOnClose::ProjectWindow, clean).is_empty());
    }

    #[test]
    fn project_window_asks_once_for_its_editors() {
        let only_editors = Unsaved {
            docs: Vec::new(),
            ..unsaved()
        };
        let steps = steps(UnsavedOnClose::ProjectWindow, only_editors);
        assert_eq!(labels(&steps), ["main"]);
        assert_eq!(steps[0].texts, ["a.md", "b.md"]);
        assert_eq!(steps[0].then_save, ["editor-main-1", "editor-main-2"]);
    }

    #[test]
    fn nothing_closes_before_every_window_agreed() {
        let closing = Closing::default();
        let (attempt, step) = asked(closing.ask_again(
            Purpose::Window("main".to_owned()),
            steps(UnsavedOnClose::EachWindow, unsaved()),
            Held::default(),
            None,
        ));
        assert_eq!(step.label, "editor-main-1");
        // An answer from another window, or to another question, does nothing.
        assert!(matches!(
            closing.answer("main", attempt, CloseAnswer::Discard),
            Next::Wait
        ));
        assert!(matches!(
            closing.answer("editor-main-1", attempt + 1, CloseAnswer::Discard),
            Next::Wait
        ));
        let (_, step) = asked(closing.answer("editor-main-1", attempt, CloseAnswer::Save));
        assert_eq!(step.label, "editor-main-2");
        let (_, step) = asked(closing.answer("editor-main-2", attempt, CloseAnswer::Discard));
        assert_eq!(step.label, "main");
        assert_eq!(
            ended(closing.answer("main", attempt, CloseAnswer::Save)),
            (Purpose::Window("main".to_owned()), true)
        );
        assert!(!closing.running());
    }

    #[test]
    fn cancel_ends_the_attempt_and_the_next_one_starts_anew() {
        let closing = Closing::default();
        let (attempt, _) = asked(closing.ask_again(
            Purpose::Exit,
            steps(UnsavedOnClose::EachWindow, unsaved()),
            Held::default(),
            None,
        ));
        assert_eq!(
            ended(closing.answer("editor-main-1", attempt, CloseAnswer::Cancel)),
            (Purpose::Exit, false)
        );
        assert!(!closing.running());
        // A late answer to the cancelled attempt does nothing; „Exit“ again asks from the start.
        assert!(matches!(
            closing.answer("editor-main-2", attempt, CloseAnswer::Discard),
            Next::Wait
        ));
        let (again, step) = asked(closing.ask_again(
            Purpose::Exit,
            steps(UnsavedOnClose::EachWindow, unsaved()),
            Held::default(),
            None,
        ));
        assert_ne!(again, attempt);
        assert_eq!(step.label, "editor-main-1");
    }

    #[test]
    fn exit_asks_every_project_window_in_turn() {
        let closing = Closing::default();
        let second = Unsaved {
            owner: "project-2".to_owned(),
            docs: vec![doc(7)],
            lost: Vec::new(),
            owner_texts: Vec::new(),
            editors: Vec::new(),
        };
        let mut all = steps(UnsavedOnClose::ProjectWindow, unsaved());
        all.extend(steps(UnsavedOnClose::ProjectWindow, second));
        let (attempt, step) = asked(closing.ask_again(Purpose::Exit, all, Held::default(), None));
        assert_eq!(step.label, "main");
        // „Save All“ in the project window: its editor windows save without asking, then the next project window.
        let (_, step) = asked(closing.answer("main", attempt, CloseAnswer::Save));
        assert_eq!((step.label.as_str(), step.ask), ("editor-main-1", false));
        let (_, step) = asked(closing.answer("editor-main-1", attempt, CloseAnswer::Save));
        assert_eq!((step.label.as_str(), step.ask), ("editor-main-2", false));
        let (_, step) = asked(closing.answer("editor-main-2", attempt, CloseAnswer::Save));
        assert_eq!(step.label, "project-2");
        assert_eq!(
            ended(closing.answer("project-2", attempt, CloseAnswer::Discard)),
            (Purpose::Exit, true)
        );
    }

    #[test]
    fn dont_save_in_the_project_window_leaves_its_editors_unasked() {
        let closing = Closing::default();
        let (attempt, _) = asked(closing.ask_again(
            Purpose::Project("main".to_owned()),
            steps(UnsavedOnClose::ProjectWindow, unsaved()),
            Held::default(),
            None,
        ));
        assert_eq!(
            ended(closing.answer("main", attempt, CloseAnswer::Discard)),
            (Purpose::Project("main".to_owned()), true)
        );
    }

    #[test]
    fn a_second_attempt_asks_the_open_question_again() {
        let closing = Closing::default();
        let (attempt, _) = asked(closing.ask_again(
            Purpose::Window("main".to_owned()),
            steps(UnsavedOnClose::EachWindow, unsaved()),
            Held::default(),
            None,
        ));
        let (reply, outcome) = mpsc::channel();
        let (again, step) =
            asked(closing.ask_again(Purpose::Exit, Vec::new(), Held::default(), Some(reply)));
        assert_eq!((again, step.label.as_str()), (attempt, "editor-main-1"));
        // The refused one hears no.
        assert_eq!(outcome.recv().ok(), None);
    }

    #[test]
    fn a_window_going_meanwhile_ends_or_shortens_the_attempt() {
        let closing = Closing::default();
        let (attempt, _) = asked(closing.ask_again(
            Purpose::Window("main".to_owned()),
            steps(UnsavedOnClose::EachWindow, unsaved()),
            Held::default(),
            None,
        ));
        // An editor window not asked yet is not asked any more.
        assert!(matches!(closing.gone("editor-main-2"), Next::Wait));
        let (_, step) = asked(closing.answer("editor-main-1", attempt, CloseAnswer::Discard));
        assert_eq!(step.label, "main");
        // The window being asked goes: nothing else closes.
        assert_eq!(
            ended(closing.gone("main")),
            (Purpose::Window("main".to_owned()), false)
        );
        // Nothing to ask: agreed at once.
        assert_eq!(
            ended(closing.ask_again(
                Purpose::Project("main".to_owned()),
                Vec::new(),
                Held::default(),
                None
            )),
            (Purpose::Project("main".to_owned()), true)
        );
    }

    #[test]
    fn what_was_agreed_to_closes_without_asking_again() {
        let agreed = held(&[unsaved()]);
        let fresh = steps(UnsavedOnClose::EachWindow, unsaved());
        assert!(again(&agreed, &agreed, fresh).is_empty());
        // Saved meanwhile: less is unsaved, nothing new.
        let less = Unsaved {
            editors: vec![("editor-main-1".to_owned(), vec!["a.md".to_owned()])],
            ..unsaved()
        };
        let fresh = steps(UnsavedOnClose::EachWindow, less.clone());
        assert!(again(&agreed, &held(&[less]), fresh).is_empty());
    }

    #[test]
    fn text_unsaved_since_the_agreement_is_asked_about_again() {
        let agreed = held(&[unsaved()]);
        // Another file in an editor window that agreed, and a window that had nothing at the start.
        let now = Unsaved {
            editors: vec![
                (
                    "editor-main-1".to_owned(),
                    vec!["a.md".to_owned(), "c.md".to_owned()],
                ),
                ("editor-main-2".to_owned(), vec!["b.md".to_owned()]),
                ("editor-main-3".to_owned(), vec!["d.md".to_owned()]),
            ],
            ..unsaved()
        };
        let fresh = steps(UnsavedOnClose::EachWindow, now.clone());
        let asked = again(&agreed, &held(std::slice::from_ref(&now)), fresh);
        assert_eq!(labels(&asked), ["editor-main-1", "editor-main-3"]);
        // Asked in the project window: it asks once more for all of them.
        let fresh = steps(UnsavedOnClose::ProjectWindow, now.clone());
        let asked = again(&agreed, &held(&[now]), fresh);
        assert_eq!(labels(&asked), ["main"]);
    }

    #[test]
    fn documents_changed_since_the_agreement_are_asked_about_again() {
        let agreed = held(&[unsaved()]);
        let now = Unsaved {
            docs: vec![doc(1), doc(2)],
            ..unsaved()
        };
        let fresh = steps(UnsavedOnClose::EachWindow, now.clone());
        let asked = again(&agreed, &held(&[now]), fresh);
        assert_eq!(labels(&asked), ["main"]);
        // The same document in another project window is something else.
        let other = Unsaved {
            owner: "main-2".to_owned(),
            docs: vec![doc(1)],
            ..Unsaved::default()
        };
        let fresh = steps(UnsavedOnClose::EachWindow, other.clone());
        let asked = again(&agreed, &held(&[unsaved(), other]), fresh);
        assert_eq!(labels(&asked), ["main-2"]);
    }

    #[test]
    fn an_ended_attempt_keeps_what_it_was_about() {
        let closing = Closing::default();
        let agreed = held(&[unsaved()]);
        let (attempt, _) = asked(closing.ask_again(
            Purpose::Window("editor-main-1".to_owned()),
            vec![Step::asking("editor-main-1")],
            agreed.clone(),
            None,
        ));
        match closing.answer("editor-main-1", attempt, CloseAnswer::Discard) {
            Next::Ended(ended) => {
                assert!(ended.agreed);
                assert_eq!(ended.held, agreed);
            }
            other => panic!("not ended: {other:?}"),
        }
    }

    /// Closes the project window `main`, which holds one document, up to its answer and the check after it, by when
    /// the document is `still` unsaved at the same revision.
    fn answered_and_checked(answer: CloseAnswer, still: bool) -> Next {
        let main = Unsaved {
            owner: "main".to_owned(),
            docs: vec![doc(1)],
            ..Unsaved::default()
        };
        let mode = UnsavedOnClose::EachWindow;
        let closing = Closing::default();
        let first = settle_attempt(&closing, Purpose::Window("main".into()), &["main"]);
        decided(closing.settled("main", first));
        asked(closing.decide(
            first,
            steps(mode, main.clone()),
            held(std::slice::from_ref(&main)),
        ));
        let Next::Settle { attempt, .. } = closing.answer("main", first, answer) else {
            panic!("not checked after the answer");
        };
        decided(closing.settled("main", attempt));
        let now = if still { main } else { Unsaved::default() };
        closing.decide(
            attempt,
            steps(mode, now.clone()),
            held(std::slice::from_ref(&now)),
        )
    }

    #[test]
    fn a_document_still_unsaved_after_save_keeps_its_window_open() {
        // Agreed to was saving it, not losing it.
        let (_, step) = asked(answered_and_checked(CloseAnswer::Save, true));
        assert_eq!(step.unsaved, [doc(1)]);
        for (answer, still) in [(CloseAnswer::Save, false), (CloseAnswer::Discard, true)] {
            assert!(ended(answered_and_checked(answer, still)).1);
        }
    }

    #[test]
    fn text_saved_and_changed_again_is_asked_about_again() {
        let agreed = Held::of(&[unsaved()], |_| 0, |_, _| 1);
        // a.md was saved on „Save“ and became unsaved again: a new mark.
        let now = Held::of(
            &[unsaved()],
            |_| 0,
            |label, _| if label == "editor-main-1" { 2 } else { 1 },
        );
        let asked = again(&agreed, &now, steps(UnsavedOnClose::EachWindow, unsaved()));
        assert_eq!(labels(&asked), ["editor-main-1"]);
    }

    #[test]
    fn closing_and_detaching_cannot_take_the_same_tab() {
        let closing = Closing::default();
        let moving = closing.detaching("editor").unwrap();
        let (reply, answer) = mpsc::channel();
        assert!(matches!(
            closing.settle(Purpose::Exit, vec!["editor".into()], Some(reply)),
            Next::Wait
        ));
        assert_eq!(answer.try_recv(), Ok(false));
        drop(moving);
        let attempt = settle_attempt(&closing, Purpose::Exit, &["editor"]);
        assert!(closing.detaching("editor").is_none());
        ended(closing.expired(attempt));
        assert!(closing.detaching("editor").is_some());
    }

    #[test]
    fn closing_waits_for_fresh_answers_after_discard() {
        let closing = Closing::default();
        let first = settle_attempt(&closing, Purpose::Exit, &["main", "editor"]);
        assert!(matches!(closing.settled("main", first), Next::Wait));
        decided(closing.settled("editor", first));
        let steps = vec![Step::asking("editor"), Step::asking("main")];
        asked(closing.decide(first, steps, Held::default()));
        asked(closing.answer("editor", first, CloseAnswer::Discard));
        let Next::Settle { attempt, labels } = closing.answer("main", first, CloseAnswer::Discard)
        else {
            panic!("both windows must confirm their latest input")
        };
        assert_eq!(labels, ["editor", "main"]);
        assert_ne!(attempt, first);
        assert!(matches!(closing.expired(first), Next::Wait));
        assert!(matches!(closing.settled("main", first), Next::Wait));
        assert!(matches!(closing.settled("editor", attempt), Next::Wait));
        assert_eq!(ended(closing.expired(attempt)), (Purpose::Exit, false));
    }

    #[test]
    fn editing_the_same_dirty_file_again_requires_fresh_consent() {
        let windows = Windows::default();
        let snapshot = || Unsaved {
            owner: "main".into(),
            editors: vec![("editor".into(), windows.unsaved_texts("editor"))],
            ..Unsaved::default()
        };
        let held = || {
            Held::of(
                &[snapshot()],
                |_| 0,
                |label, _| windows.unsaved_text_marks(label)[0].1,
            )
        };
        windows.settle_texts("editor", vec!["a.md".into()], vec![vec![1]]);
        let agreed = held();
        windows.settle_texts("editor", vec!["a.md".into()], vec![vec![1]]);
        assert_eq!(agreed, held());
        // Another edit while a second window is answering sends the same dirty paths.
        windows.settle_texts("editor", vec!["a.md".into()], vec![vec![2]]);
        let asked = again(
            &agreed,
            &held(),
            steps(UnsavedOnClose::EachWindow, snapshot()),
        );
        assert_eq!(
            labels(&asked),
            ["editor"],
            "a later edit needs fresh consent"
        );
    }

    #[test]
    fn a_document_edited_since_the_agreement_is_asked_about_again() {
        let agreed = Held::of(&[unsaved()], |_| 7, |_, _| 0);
        let now = Held::of(&[unsaved()], |_| 8, |_, _| 0);
        let asked = again(&agreed, &now, steps(UnsavedOnClose::EachWindow, unsaved()));
        assert_eq!(labels(&asked), ["main"]);
    }

    #[test]
    fn a_read_only_document_whose_file_is_gone_is_named_once() {
        let all = [Unsaved {
            owner: "main".to_owned(),
            docs: vec![doc(1)],
            lost: vec![doc(2)],
            ..Unsaved::default()
        }];
        for mode in [UnsavedOnClose::EachWindow, UnsavedOnClose::ProjectWindow] {
            let asked = steps(mode, all[0].clone());
            assert_eq!(labels(&asked), ["main"]);
            assert_eq!(
                (&asked[0].unsaved, &asked[0].lost),
                (&vec![doc(1)], &vec![doc(2)])
            );
        }
        let agreed = Held::of(&all, |_| 1, |_, _| 0);
        assert_eq!(
            again(
                &Held::default(),
                &agreed,
                steps(UnsavedOnClose::EachWindow, all[0].clone())
            )
            .len(),
            1
        );
        // Saving the other one made a revision: nothing new about the one that is gone.
        let now = [Unsaved {
            docs: Vec::new(),
            ..all[0].clone()
        }];
        let fresh = steps(UnsavedOnClose::EachWindow, now[0].clone());
        assert!(again(&agreed, &Held::of(&now, |_| 2, |_, _| 0), fresh).is_empty());
    }

    #[test]
    fn an_editor_window_that_never_came_up_closes_unasked() {
        let windows = Windows::default();
        let editor = windows.add_editor("main", Vec::new(), None);
        assert!(goes_unasked(&windows, &editor));
        assert!(!goes_unasked(&windows, "main"));
        windows.set_ready(&editor);
        assert!(!goes_unasked(&windows, &editor));
    }

    /// A window whose page never came up could not answer, and nothing would close any more.
    #[test]
    fn a_window_that_never_started_does_not_keep_the_app_open() {
        let windows = Windows::default();
        for label in ["main", "project-1"] {
            let core = crate::shell::AppCore::unconfigured();
            let origin = crate::windows::WindowOrigin::CommandLine;
            assert_eq!(windows.insert(label, core, None, origin), Ok(()));
        }
        let editor = windows.add_editor("main", Vec::new(), None);
        assert!(settling(&windows, &Purpose::Exit).is_empty());
        let closing = Closing::default();
        let labels = settling(&windows, &Purpose::Exit);
        assert!(matches!(
            closing.settle(Purpose::Exit, labels, None),
            Next::Decide { .. }
        ));
        windows.set_ready("main");
        assert_eq!(settling(&windows, &Purpose::Exit), ["main"]);
        windows.set_ready(&editor);
        assert_eq!(
            settling(&windows, &Purpose::Exit),
            ["main".to_owned(), editor.clone()]
        );
        assert_eq!(
            settling(&windows, &Purpose::Window(editor.clone())),
            [editor]
        );
        assert!(settling(&windows, &Purpose::Project("project-1".to_owned())).is_empty());
    }
}
