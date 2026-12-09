//! Closing windows that may hold unsaved changes. The documents of a project live in the core of its project window,
//! but the text of a text tab lives only in the page of its window; so closing a project window together with its
//! editor windows (closing the window, closing or replacing its project, „Exit“) asks every one of them that holds
//! some, or the project window for all of them (`windows.unsaved_on_close`).
//!
//! One attempt runs at a time. Its windows are asked one after the other, and nothing closes before every one agreed:
//! „Cancel“, a window that cannot be asked and a window that goes meanwhile end the attempt, and every window stays
//! as it is, with its changes. An agreement is about what was unsaved when the attempt started: a file or document
//! that became unsaved meanwhile, also again after „Save“, is asked about before anything closes. Typing on in a
//! text that was unsaved already is not seen (the page reports which files are unsaved, not each change). Whatever
//! the app sets for closing („Exit“ keeps the open projects) is set only then. A window that never answers (its page
//! broke) holds the attempt until it goes.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};

use api::dto::{DocIdDto, ErrorDto};
use api::{DocId, UnsavedOnClose};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_specta::Event;

use crate::bridge::{focus, internal};
use crate::profile::Dirs;
use crate::windows::{WELCOME, Windows};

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
    /// The documents of the core with unsaved changes it asks about (a project window only).
    pub unsaved: Vec<DocId>,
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
    /// The files of its own text tabs with unsaved changes.
    pub owner_texts: Vec<String>,
    /// Its editor windows with unsaved text, and the files of that text.
    pub editors: Vec<(String, Vec<String>)>,
}

/// The windows to ask, in order, before the project window of `unsaved` closes with its editor windows.
pub fn steps(mode: UnsavedOnClose, unsaved: Unsaved) -> Vec<Step> {
    let owner_asks = !unsaved.docs.is_empty() || !unsaved.owner_texts.is_empty();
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
    /// Documents of a core with unsaved changes, by its project window, with the revision of that core: any edit
    /// since makes them something new.
    pub docs: Vec<(String, DocId, u64)>,
    /// Files of unsaved text, by the window that holds it, with their mark (new each time a file becomes unsaved).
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
                || docs
                    .iter()
                    .any(|(owner, doc)| **owner == step.label && step.unsaved.contains(doc))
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
    /// Who waits for the outcome.
    reply: Option<mpsc::Sender<bool>>,
}

/// What follows from a start, an answer or a window going.
#[derive(Debug)]
pub enum Next {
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

struct Attempt {
    id: u64,
    purpose: Purpose,
    asking: Step,
    queue: VecDeque<Step>,
    held: Held,
    reply: Option<mpsc::Sender<bool>>,
}

#[derive(Default)]
struct State {
    last: u64,
    attempt: Option<Attempt>,
}

/// The attempt to close under way, if any.
#[derive(Default)]
pub struct Closing {
    state: Mutex<State>,
}

impl Closing {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts the attempt for `purpose` about what the windows `held` at its start, asking the windows of `steps` in
    /// order; `reply` hears whether it ends agreed. While another attempt runs, its window is asked again instead and
    /// `reply` hears `false`.
    pub fn start(
        &self,
        purpose: Purpose,
        steps: Vec<Step>,
        held: Held,
        reply: Option<mpsc::Sender<bool>>,
    ) -> Next {
        let mut state = self.lock();
        if let Some(running) = &state.attempt {
            return Next::Ask {
                attempt: running.id,
                step: running.asking.clone(),
            };
        }
        state.last += 1;
        let attempt = Attempt {
            id: state.last,
            purpose,
            asking: Step::asking(""),
            queue: steps.into(),
            held,
            reply,
        };
        advance(&mut state, attempt)
    }

    /// The window `label` answered the question of the attempt `attempt`; an answer to another question does nothing.
    pub fn answer(&self, label: &str, attempt: u64, answer: CloseAnswer) -> Next {
        let mut state = self.lock();
        let Some(running) = state
            .attempt
            .take_if(|a| a.id == attempt && a.asking.label == label)
        else {
            return Next::Wait;
        };
        let mut running = running;
        match answer {
            CloseAnswer::Cancel => Next::Ended(Ended {
                purpose: running.purpose,
                agreed: false,
                held: running.held,
                reply: running.reply,
            }),
            CloseAnswer::Save => {
                let then_save = std::mem::take(&mut running.asking.then_save);
                for label in then_save.iter().rev() {
                    running.queue.push_front(Step {
                        ask: false,
                        ..Step::asking(label)
                    });
                }
                advance(&mut state, running)
            }
            CloseAnswer::Discard => advance(&mut state, running),
        }
    }

    /// The window `label` is gone. The attempt for it, or one waiting for its answer, ends; otherwise it is not asked.
    pub fn gone(&self, label: &str) -> Next {
        let mut state = self.lock();
        let Some(running) = state.attempt.as_mut() else {
            return Next::Wait;
        };
        if running.asking.label == label || running.purpose.window() == Some(label) {
            let Some(running) = state.attempt.take() else {
                return Next::Wait;
            };
            return Next::Ended(Ended {
                purpose: running.purpose,
                agreed: false,
                held: running.held,
                reply: running.reply,
            });
        }
        running.queue.retain(|step| step.label != label);
        for step in std::iter::once(&mut running.asking).chain(running.queue.iter_mut()) {
            step.then_save.retain(|other| other != label);
        }
        Next::Wait
    }

    /// Whether an attempt runs.
    pub fn running(&self) -> bool {
        self.lock().attempt.is_some()
    }
}

/// Asks the next window of `attempt`, or ends it agreed if none is left.
fn advance(state: &mut State, mut attempt: Attempt) -> Next {
    match attempt.queue.pop_front() {
        Some(step) => {
            let id = attempt.id;
            attempt.asking = step.clone();
            state.attempt = Some(attempt);
            Next::Ask { attempt: id, step }
        }
        None => Next::Ended(Ended {
            purpose: attempt.purpose,
            agreed: true,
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
    /// The unsaved text of other windows of the project it names too; they save it on „Save“.
    pub texts: Vec<String>,
    /// Whether it asks; otherwise it saves its text and answers `Save`, or `Cancel` if that fails.
    pub ask: bool,
}

/// `windows.unsaved_on_close` from the user settings now.
fn mode(app: &AppHandle) -> UnsavedOnClose {
    let user = app
        .try_state::<Dirs>()
        .and_then(|dirs| dirs.user_settings());
    api::unsaved_on_close(user.as_deref())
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
    let owners = match purpose {
        Purpose::Window(label) if !windows.is_project_window(label) => {
            let texts = windows.unsaved_text_marks(label);
            let steps = if texts.is_empty() {
                Vec::new()
            } else {
                vec![Step::asking(label)]
            };
            let held = Held {
                docs: Vec::new(),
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
    let revision = |owner: &str| {
        windows
            .core(owner)
            .and_then(|core| core.project_info().ok())
            .map_or(0, |info| info.revision.0)
    };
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

/// Starts the attempt for `purpose`; `reply` hears whether it ends agreed.
fn start(app: &AppHandle, purpose: Purpose, reply: Option<mpsc::Sender<bool>>) {
    let (steps, held) = scope(app, &purpose);
    let next = app.state::<Closing>().start(purpose, steps, held, reply);
    follow(app, next);
}

/// The user wants to close the window `label` (its ×).
pub(crate) fn window(app: &AppHandle, label: &str) {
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
        Next::Ask { attempt, step } => {
            focus(app, &step.label);
            let event = CloseRequestedEvent {
                attempt,
                unsaved: step.unsaved.iter().copied().map(Into::into).collect(),
                texts: step.texts.clone(),
                ask: step.ask,
            };
            if let Err(err) = event.emit_to(app, step.label.as_str()) {
                // Not asked, not closed: the window keeps its changes.
                tracing::warn!(%err, label = step.label, "cannot ask before closing; it stays open");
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
                    // Unsaved since the agreement: asked about before anything closes.
                    let next = app
                        .state::<Closing>()
                        .start(ended.purpose, ask, now, ended.reply);
                    follow(app, next);
                    return;
                }
            }
            if let Some(reply) = ended.reply {
                // The page that waited may be gone meanwhile.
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
        tracing::warn!(%err, label, "cannot close the window");
    }
}

/// Every window agreed to „Exit“: the projects open now are the ones to open at the next start, every project window
/// goes, and the app ends with the last one.
fn exit_now(app: &AppHandle) {
    crate::shell::exiting(app);
    if let Some(welcome) = app.get_webview_window(WELCOME)
        && let Err(err) = welcome.hide()
    {
        tracing::warn!(%err, "cannot hide the welcome window");
    }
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
        .map_err(|err| internal(err.to_string()))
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
        let (attempt, step) = asked(closing.start(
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
        let (attempt, _) = asked(closing.start(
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
        let (again, step) = asked(closing.start(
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
            owner_texts: Vec::new(),
            editors: Vec::new(),
        };
        let mut all = steps(UnsavedOnClose::ProjectWindow, unsaved());
        all.extend(steps(UnsavedOnClose::ProjectWindow, second));
        let (attempt, step) = asked(closing.start(Purpose::Exit, all, Held::default(), None));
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
        let (attempt, _) = asked(closing.start(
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
        let (attempt, _) = asked(closing.start(
            Purpose::Window("main".to_owned()),
            steps(UnsavedOnClose::EachWindow, unsaved()),
            Held::default(),
            None,
        ));
        let (reply, outcome) = mpsc::channel();
        let (again, step) =
            asked(closing.start(Purpose::Exit, Vec::new(), Held::default(), Some(reply)));
        assert_eq!((again, step.label.as_str()), (attempt, "editor-main-1"));
        // The refused one hears no.
        assert_eq!(outcome.recv().ok(), None);
    }

    #[test]
    fn a_window_going_meanwhile_ends_or_shortens_the_attempt() {
        let closing = Closing::default();
        let (attempt, _) = asked(closing.start(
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
            ended(closing.start(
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
        let (attempt, _) = asked(closing.start(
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
    fn a_document_edited_since_the_agreement_is_asked_about_again() {
        let agreed = Held::of(&[unsaved()], |_| 7, |_, _| 0);
        let now = Held::of(&[unsaved()], |_| 8, |_, _| 0);
        let asked = again(&agreed, &now, steps(UnsavedOnClose::EachWindow, unsaved()));
        assert_eq!(labels(&asked), ["main"]);
    }
}
