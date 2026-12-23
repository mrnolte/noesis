//! The windows of the app and their cores: every window shows at most one project and has a
//! core of its own, with its own writer and task pools. A project shows in one window only; two writers on the same
//! files would overwrite each other.
//!
//! The project a window is to show has one owner from the start: the window itself from the moment it is made for the
//! project, then the one opening ([`Opening`]) that runs in it. Until that ends, no other opening begins in the window,
//! and only the opening decides whether the project becomes the window's.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

use api::{Core, DocId};
use camino::{Utf8Path, Utf8PathBuf};
use serde::Serialize;
use specta::Type;

use crate::editors::TabDropAnswer;
use crate::tools::ToolTarget;

/// The label of the window the app starts with.
pub const MAIN: &str = "main";

/// The prefix of the labels of further windows; the capabilities grant them the same commands (`project-*`).
pub const PREFIX: &str = "project-";

/// The label of the welcome window: no core, no project.
pub const WELCOME: &str = "welcome";

/// The label of the start window.
pub const SPLASH: &str = "splash";

/// The prefix of the labels of tool windows in a window of their own: `tool-<owner>-<n>`, new for each opening, so
/// that a late event of a closed window never concerns the next window of the same tool.
pub const TOOL_PREFIX: &str = "tool-";

/// The prefix of the labels of editor windows: `editor-<owner>-<n>`.
pub const EDITOR_PREFIX: &str = "editor-";

/// How long a new window has to show what it was opened with.
const START_LIMIT: Duration = Duration::from_secs(10);

/// How a project window came to be, which decides where cancelling its opening returns to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum WindowOrigin {
    /// The project was given on the command line.
    CommandLine,
    /// Opened from the welcome window.
    Welcome,
    /// „New Window“ from another project window.
    NewWindow,
}

/// The cores of the windows, by window label.
#[derive(Default)]
pub struct Windows {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    windows: HashMap<String, Entry>,
    /// The tool windows in windows of their own, by label: no core of their own, they use their owner's.
    tools: HashMap<String, ToolEntry>,
    /// The editor windows, by label: tabs of a project window in a window of their own, on its core.
    editors: HashMap<String, EditorWindow>,
    /// The number of the last window opened besides the main one.
    last: u64,
    /// The files of the text tabs with unsaved changes, by window: the text is in their UI only. Each with its mark,
    /// new each time the file becomes unsaved, so that an agreement to close is about this unsaved text only.
    unsaved_text: HashMap<String, Vec<(String, u64)>>,
    /// The documents each project or editor window shows in tabs.
    shown: HashMap<String, BTreeSet<DocId>>,
    /// Local edit identities at the last close check, by window and path.
    settled_text: HashMap<String, HashMap<String, Vec<u64>>>,
    /// The last mark given.
    last_mark: u64,
    last_tab_drop: u64,
    tab_drops: HashMap<u64, PendingTabDrop>,
    last_opening: u64,
    /// The project and editor windows whose page is up: from then on they hear questions and may hold input.
    ready: HashSet<String>,
}

struct PendingTabDrop {
    owner: String,
    from: String,
    to: String,
    claimed: bool,
    expires: Instant,
    reply: mpsc::Sender<TabDropAnswer>,
    /// Drafts still owned by the sender while the destination is starting.
    drafts: Vec<(String, u64)>,
    /// The documents its tabs show.
    docs: Vec<DocId>,
}

impl Inner {
    fn tab_window_owner<'a>(&'a self, label: &'a str) -> Option<&'a str> {
        if let Some(editor) = self.editors.get(label) {
            return Some(&editor.owner);
        }
        self.windows.contains_key(label).then_some(label)
    }

    fn record_texts(&mut self, label: &str, files: Vec<String>) {
        let before = self.unsaved_text.remove(label).unwrap_or_default();
        let mut marked = Vec::with_capacity(files.len());
        for file in files {
            let mark = match before.iter().find(|(known, _)| *known == file) {
                Some((_, mark)) => *mark,
                None => {
                    self.last_mark += 1;
                    self.last_mark
                }
            };
            marked.push((file, mark));
        }
        if !marked.is_empty() {
            self.unsaved_text.insert(label.to_owned(), marked);
        }
    }

    /// Counts `file` as unsaved in the window `label`, keeping its mark if it already is.
    fn mark_unsaved_text(&mut self, label: &str, file: String) {
        if self
            .unsaved_text
            .get(label)
            .is_some_and(|files| files.iter().any(|(known, _)| *known == file))
        {
            return;
        }
        self.last_mark += 1;
        let mark = self.last_mark;
        self.unsaved_text
            .entry(label.to_owned())
            .or_default()
            .push((file, mark));
    }

    fn forget_drops(&mut self, label: &str) {
        self.tab_drops.retain(|_, drop| {
            drop.owner != label && drop.to != label && (drop.from != label || drop.claimed)
        });
    }
}

/// Removes an unanswered transfer when the sender stops waiting.
pub(crate) struct TabDropGuard<'a> {
    pub(crate) id: u64,
    pub(crate) expires: Instant,
    windows: &'a Windows,
}

impl Drop for TabDropGuard<'_> {
    fn drop(&mut self) {
        self.windows.lock().tab_drops.remove(&self.id);
    }
}

/// A tool window in a window of its own (mode „Window“).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    /// The label of the project window it belongs to.
    pub owner: String,
    /// The tool window, e.g. `entities`.
    pub id: String,
    /// Its slot in the owner, for the checkmarks of its menu.
    pub slot: String,
}

struct ToolEntry {
    tool: Tool,
    /// Answers the opening that still waits for the page.
    starting: Option<mpsc::Sender<ToolStart>>,
}

/// How the start of a tool window ended, when it did not fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToolStart {
    /// Its page shows the tool.
    Ready,
    /// The project window closed it before.
    Closed,
}

/// What opening a tool window comes to.
pub(crate) enum ToolOpening {
    /// Its window shows already.
    Open(String),
    /// Its window still starts, and shows by itself.
    Starting,
    /// A window to build under this label, with the answer of its page until `expires`.
    New {
        label: String,
        expires: Instant,
        reply: mpsc::Receiver<ToolStart>,
    },
}

/// An editor window: the project window it belongs to and the tabs it starts with (taken once).
#[derive(Clone, Debug, PartialEq)]
pub struct EditorWindow {
    /// The label of the project window it belongs to.
    pub owner: String,
    /// The pending transfer for a newly detached group of tabs.
    pub drop_id: Option<u64>,
    /// The tabs to open when its page is up.
    pub tabs: Vec<crate::editors::TabTransfer>,
    /// What it showed last time, to restore when its page is up.
    pub part: Option<crate::workspace::WindowPart>,
}

struct Entry {
    core: Core,
    /// When it was added.
    since: Instant,
    /// The project the window shows: the target as the user chose it, absolute.
    project: Option<Utf8PathBuf>,
    /// The folder of that project if it was opened as a folder: only a folder keeps its current ontology.
    folder: Option<Utf8PathBuf>,
    /// The project the window is to show next: no other window may open it, and it becomes the window's project only
    /// once the core opened it.
    next: Option<NextProject>,
    /// The project the window opens when it starts (command line, „New Window“).
    startup: Option<String>,
    /// How the window came to be.
    origin: WindowOrigin,
    /// What its active tab shows, for tool windows that start later.
    active: Option<ToolTarget>,
}

impl Entry {
    /// The projects no other window may open.
    fn projects(&self) -> impl Iterator<Item = &Utf8PathBuf> {
        self.project
            .iter()
            .chain(self.next.as_ref().map(|next| &next.project))
    }
}

/// The project a window is to show next.
struct NextProject {
    /// The target as the user chose it, absolute.
    project: Utf8PathBuf,
    /// Its folder if it is opened as one.
    folder: Option<Utf8PathBuf>,
    /// The opening that runs; `None` until the page of a window made for the project begins it.
    opening: Option<u64>,
    /// It was closed before the opening ended, which then leaves no project.
    given_up: bool,
}

/// Why an opening did not begin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// This other window shows or opens the project.
    Elsewhere(String),
    /// The window opens a project already.
    Opening,
}

/// The one opening that runs in a window. It ends with [`Opening::opened`] or [`Opening::not_opened`]; dropped before,
/// it only lets the project go.
pub struct Opening<'a> {
    windows: &'a Windows,
    label: String,
    id: u64,
}

impl Opening<'_> {
    /// Whether the project was closed while it opened, or its window went.
    pub fn given_up(&self) -> bool {
        self.of(&mut self.windows.lock())
            .is_none_or(|entry| entry.next.as_ref().is_none_or(|next| next.given_up))
    }

    /// The core opened the project: it is the window's now. `false` if it was closed meanwhile or the window went:
    /// then the window shows none.
    pub fn opened(self) -> bool {
        let mut inner = self.windows.lock();
        let Some(entry) = self.of(&mut inner) else {
            return false;
        };
        let next = entry.next.take().filter(|next| !next.given_up);
        let opened = next.is_some();
        (entry.project, entry.folder) = next.map_or((None, None), |n| (Some(n.project), n.folder));
        inner.forget_drops(&self.label);
        opened
    }

    /// The core did not open the project; with `closed`, the window's project before is closed too.
    pub fn not_opened(self, closed: bool) {
        let mut inner = self.windows.lock();
        if closed {
            inner.forget_drops(&self.label);
        }
        if let Some(entry) = self.of(&mut inner) {
            entry.next = None;
            if closed {
                entry.project = None;
                entry.folder = None;
            }
        }
    }

    /// The window, while this opening runs in it.
    fn of<'a>(&self, inner: &'a mut Inner) -> Option<&'a mut Entry> {
        inner
            .windows
            .get_mut(&self.label)
            .filter(|entry| entry.next.as_ref().and_then(|next| next.opening) == Some(self.id))
    }
}

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        let mut inner = self.windows.lock();
        if let Some(entry) = self.of(&mut inner) {
            entry.next = None;
        }
    }
}

impl Windows {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds the window `label` with its core, to open `startup` when its UI is up: the project is the window's to open
    /// from now on. `Err` with the label of another window that shows or opens it already; then nothing is added.
    pub(crate) fn insert(
        &self,
        label: &str,
        core: crate::shell::AppCore,
        startup: Option<String>,
        origin: WindowOrigin,
    ) -> Result<(), String> {
        let project = startup.as_deref().map(target_of);
        let entry = Entry {
            core: core.core().clone(),
            since: Instant::now(),
            project: None,
            folder: None,
            next: project.clone().map(|project| NextProject {
                project,
                folder: None,
                opening: None,
                given_up: false,
            }),
            startup,
            origin,
            active: None,
        };
        let add = |inner: &mut Inner| {
            inner.windows.insert(label.to_owned(), entry);
        };
        match project {
            Some(project) => self.unless_elsewhere(&project, label, add),
            None => {
                add(&mut self.lock());
                Ok(())
            }
        }
    }

    /// The page of the project or editor window `label` is up.
    pub fn set_ready(&self, label: &str) {
        self.lock().ready.insert(label.to_owned());
    }

    /// Whether the project window `label` is made and its page may still come up: it shows by itself then.
    pub fn is_starting(&self, label: &str) -> bool {
        let inner = self.lock();
        !inner.ready.contains(label)
            && inner
                .windows
                .get(label)
                .is_some_and(|entry| entry.since.elapsed() < crate::splash::TIMEOUT)
    }

    /// Whether the page of the project or editor window `label` is up. One that never was holds no input and answers
    /// no question.
    pub fn is_ready(&self, label: &str) -> bool {
        self.lock().ready.contains(label)
    }

    /// How the window `label` came to be.
    pub fn origin(&self, label: &str) -> Option<WindowOrigin> {
        self.lock().windows.get(label).map(|entry| entry.origin)
    }

    /// The number of project windows (each has a core).
    pub fn len(&self) -> usize {
        self.lock().windows.len()
    }

    /// Whether there is no project window.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The labels of the project windows, `main` first, then in the order the windows opened.
    pub fn labels(&self) -> Vec<String> {
        let mut labels: Vec<String> = self.lock().windows.keys().cloned().collect();
        labels.sort_by_key(|label| order(label));
        labels
    }

    /// Whether `label` is a project window.
    pub fn is_project_window(&self, label: &str) -> bool {
        self.lock().windows.contains_key(label)
    }

    /// A label for a new window.
    pub fn next_label(&self) -> String {
        let mut inner = self.lock();
        inner.last += 1;
        format!("{PREFIX}{}", inner.last)
    }

    /// The projects the project windows other than `except` show or open, `main` first, then in the order the windows
    /// opened. A window that opens a project counts with that one, also before its page is up.
    pub fn projects(&self, except: &str) -> Vec<Utf8PathBuf> {
        let inner = self.lock();
        let mut windows: Vec<(&String, &Entry)> = inner
            .windows
            .iter()
            .filter(|(label, _)| label.as_str() != except)
            .collect();
        windows.sort_by_key(|(label, _)| order(label));
        windows
            .into_iter()
            .filter_map(|(_, entry)| {
                let next = entry.next.as_ref().filter(|next| !next.given_up);
                next.map(|next| &next.project)
                    .or(entry.project.as_ref())
                    .cloned()
            })
            .collect()
    }

    /// Removes the window `label` and returns its core, to end it.
    pub fn remove(&self, label: &str) -> Option<Core> {
        let mut inner = self.lock();
        inner.forget_drops(label);
        inner.ready.remove(label);
        inner.shown.remove(label);
        inner.windows.remove(label).map(|entry| entry.core)
    }

    /// The core of the window `label`; for a tool or editor window the core of its project window.
    pub fn core(&self, label: &str) -> Option<Core> {
        let inner = self.lock();
        let label = inner
            .tools
            .get(label)
            .map(|entry| entry.tool.owner.as_str())
            .or_else(|| inner.editors.get(label).map(|e| e.owner.as_str()))
            .unwrap_or(label);
        inner.windows.get(label).map(|entry| entry.core.clone())
    }

    /// The project window the window `label` belongs to: itself, or the owner of a tool or editor window.
    pub fn owner(&self, label: &str) -> String {
        let inner = self.lock();
        inner
            .tools
            .get(label)
            .map(|entry| entry.tool.owner.clone())
            .or_else(|| inner.editors.get(label).map(|e| e.owner.clone()))
            .unwrap_or_else(|| label.to_owned())
    }

    /// Records a new editor window of `owner` with `tabs` (or what it showed last time, `part`) and returns its label.
    pub fn add_editor(
        &self,
        owner: &str,
        tabs: Vec<crate::editors::TabTransfer>,
        part: Option<crate::workspace::WindowPart>,
    ) -> String {
        let mut inner = self.lock();
        inner.last += 1;
        let label = format!("{EDITOR_PREFIX}{owner}-{}", inner.last);
        inner.editors.insert(
            label.clone(),
            EditorWindow {
                owner: owner.to_owned(),
                drop_id: None,
                tabs,
                part,
            },
        );
        label
    }

    /// The editor window `label`, with the tabs it starts with, which it gets only once.
    pub fn take_editor(&self, label: &str) -> Option<EditorWindow> {
        let mut inner = self.lock();
        let editor = inner.editors.get_mut(label)?;
        let tabs = std::mem::take(&mut editor.tabs);
        let part = editor.part.take();
        Some(EditorWindow {
            owner: editor.owner.clone(),
            drop_id: editor.drop_id.take(),
            tabs,
            part,
        })
    }

    /// The labels of the editor windows of the project window `owner`.
    pub fn editors_of(&self, owner: &str) -> Vec<String> {
        let mut labels: Vec<String> = self
            .lock()
            .editors
            .iter()
            .filter(|(_, editor)| editor.owner == owner)
            .map(|(label, _)| label.clone())
            .collect();
        labels.sort();
        labels
    }

    /// Forgets the editor window `label`; it was there if `Some`.
    pub fn remove_editor(&self, label: &str) -> Option<EditorWindow> {
        let mut inner = self.lock();
        inner.forget_drops(label);
        inner.unsaved_text.remove(label);
        inner.settled_text.remove(label);
        inner.shown.remove(label);
        inner.ready.remove(label);
        inner.editors.remove(label)
    }

    /// Begins a drop between two views of the same project, with one reply for the whole transfer.
    pub(crate) fn begin_tab_drop(
        &self,
        from: &str,
        to: &str,
        drafts: impl IntoIterator<Item = String>,
        docs: impl IntoIterator<Item = DocId>,
    ) -> Option<(TabDropGuard<'_>, mpsc::Receiver<TabDropAnswer>)> {
        let mut inner = self.lock();
        let owner = inner.tab_window_owner(from)?;
        if from == to
            || inner.tab_window_owner(to) != Some(owner)
            || inner.windows.get(owner)?.project.is_none()
        {
            return None;
        }
        let owner = owner.to_owned();
        inner.last_tab_drop += 1;
        let id = inner.last_tab_drop;
        let expires = Instant::now() + START_LIMIT;
        let (reply, receiver) = mpsc::channel();
        if let Some(editor) = inner.editors.get_mut(to)
            && !editor.tabs.is_empty()
        {
            if editor.drop_id.is_some() {
                return None;
            }
            editor.drop_id = Some(id);
        }
        let drafts = drafts
            .into_iter()
            .map(|file| {
                inner.last_mark += 1;
                (file, inner.last_mark)
            })
            .collect();
        inner.tab_drops.insert(
            id,
            PendingTabDrop {
                owner,
                from: from.to_owned(),
                to: to.to_owned(),
                claimed: false,
                expires,
                reply,
                drafts,
                docs: docs.into_iter().collect(),
            },
        );
        Some((
            TabDropGuard {
                id,
                expires,
                windows: self,
            },
            receiver,
        ))
    }

    /// Claims the drop once and gives the receiver its remaining time in milliseconds.
    pub(crate) fn claim_tab_drop(&self, label: &str, id: u64) -> Option<u64> {
        let mut inner = self.lock();
        let drop = inner.tab_drops.get_mut(&id)?;
        let remaining = drop.expires.checked_duration_since(Instant::now())?;
        if drop.to != label || drop.claimed {
            return None;
        }
        drop.claimed = true;
        u64::try_from(remaining.as_millis()).ok()
    }

    /// Completes a claimed transfer; `true` if the origin still waited for the answer. A window can only answer a
    /// drop addressed to it. An accepted draft counts as unsaved in the destination at once, and a document as shown
    /// there, before the origin lets go of it.
    pub(crate) fn answer_tab_drop(&self, label: &str, id: u64, answer: TabDropAnswer) -> bool {
        let mut inner = self.lock();
        let waiting = inner
            .tab_drops
            .get(&id)
            .is_some_and(|drop| drop.to == label && drop.claimed && Instant::now() < drop.expires);
        let Some(drop) = waiting.then(|| inner.tab_drops.remove(&id)).flatten() else {
            return false;
        };
        // The sender cannot inspect the marks until this lock is released.
        if drop.reply.send(answer).is_err() {
            return false;
        }
        if answer == TabDropAnswer::Accepted {
            inner.ready.insert(label.to_owned());
            for (file, _) in drop.drafts {
                inner.mark_unsaved_text(label, file);
            }
            let shown = inner.shown.entry(label.to_owned()).or_default();
            shown.extend(drop.docs);
        }
        true
    }

    /// Records the documents the window `label` shows in tabs; only project and editor windows have such tabs.
    pub fn set_shown(&self, label: &str, docs: BTreeSet<DocId>) {
        let mut inner = self.lock();
        if inner.tab_window_owner(label).is_some() {
            inner.shown.insert(label.to_owned(), docs);
        }
    }

    /// The documents the project window `owner` and its editor windows show in tabs.
    pub fn shown(&self, owner: &str) -> BTreeSet<DocId> {
        self.shown_but(owner, "")
    }

    /// The documents that only the window `label` shows in tabs, none of the other windows of its project.
    pub fn shown_only_by(&self, label: &str) -> BTreeSet<DocId> {
        let elsewhere = self.shown_elsewhere(label);
        let mut docs = self.lock().shown.get(label).cloned().unwrap_or_default();
        docs.retain(|doc| !elsewhere.contains(doc));
        docs
    }

    /// The documents that windows of the project of the window `label` other than `label` show in tabs.
    pub fn shown_elsewhere(&self, label: &str) -> BTreeSet<DocId> {
        self.shown_but(&self.owner(label), label)
    }

    fn shown_but(&self, owner: &str, except: &str) -> BTreeSet<DocId> {
        let inner = self.lock();
        inner
            .shown
            .iter()
            .filter(|(label, _)| *label != except && inner.tab_window_owner(label) == Some(owner))
            .flat_map(|(_, docs)| docs.iter().copied())
            .collect()
    }

    /// Record a close check. A path can hold several independent source drafts.
    pub fn settle_texts(&self, label: &str, files: Vec<String>, versions: Vec<Vec<u64>>) {
        let mut inner = self.lock();
        let current: HashMap<_, _> = files.iter().cloned().zip(versions).collect();
        let previous = inner.settled_text.remove(label).unwrap_or_default();
        if let Some(marked) = inner.unsaved_text.get_mut(label) {
            marked.retain(|(file, _)| previous.get(file) == current.get(file));
        }
        if !current.is_empty() {
            inner.settled_text.insert(label.to_owned(), current);
        }
        inner.record_texts(label, files);
    }

    /// Records the files of the text tabs of the window `label` with unsaved changes, which closing it asks about.
    pub fn set_unsaved_texts(&self, label: &str, files: Vec<String>) {
        let mut inner = self.lock();
        if files.is_empty() {
            inner.settled_text.remove(label);
        }
        inner.record_texts(label, files);
    }

    /// The files of the text tabs of the window `label` with unsaved changes.
    pub fn unsaved_texts(&self, label: &str) -> Vec<String> {
        self.unsaved_text_marks(label)
            .into_iter()
            .map(|(file, _)| file)
            .collect()
    }

    /// The files of the text tabs of the window `label` with unsaved changes, each with its mark: a file saved and
    /// changed again has a new one.
    pub fn unsaved_text_marks(&self, label: &str) -> Vec<(String, u64)> {
        let inner = self.lock();
        let mut files = inner.unsaved_text.get(label).cloned().unwrap_or_default();
        for pending in inner.tab_drops.values().filter(|drop| drop.from == label) {
            for draft in &pending.drafts {
                if !files.iter().any(|(path, _)| path == &draft.0) {
                    files.push(draft.clone());
                }
            }
        }
        files
    }

    /// Whether the project window `owner` or one of its editor windows has text with unsaved changes.
    pub fn project_has_unsaved_text(&self, owner: &str) -> bool {
        let inner = self.lock();
        inner
            .tab_drops
            .values()
            .any(|drop| drop.owner == owner && !drop.drafts.is_empty())
            || inner.unsaved_text.keys().any(|label| {
                label == owner
                    || inner
                        .editors
                        .get(label)
                        .is_some_and(|editor| editor.owner == owner)
            })
    }

    /// Begins to open tool window `id` of the project window `owner`, which has at most one window.
    pub(crate) fn open_tool(&self, owner: &str, id: &str, slot: &str) -> ToolOpening {
        let mut inner = self.lock();
        if let Some((label, entry)) = inner
            .tools
            .iter()
            .find(|(_, entry)| entry.tool.owner == owner && entry.tool.id == id)
        {
            return match entry.starting {
                Some(_) => ToolOpening::Starting,
                None => ToolOpening::Open(label.clone()),
            };
        }
        inner.last += 1;
        let label = format!("{TOOL_PREFIX}{owner}-{}", inner.last);
        let (starting, reply) = mpsc::channel();
        inner.tools.insert(
            label.clone(),
            ToolEntry {
                tool: Tool {
                    owner: owner.to_owned(),
                    id: id.to_owned(),
                    slot: slot.to_owned(),
                },
                starting: Some(starting),
            },
        );
        ToolOpening::New {
            label,
            expires: Instant::now() + START_LIMIT,
            reply,
        }
    }

    /// The page of the tool window `label` can draw; `false` if its opening was given up, so that it must not show.
    pub(crate) fn tool_ready(&self, label: &str) -> bool {
        let mut inner = self.lock();
        let Some(entry) = inner.tools.get_mut(label) else {
            return false;
        };
        entry
            .starting
            .take()
            .is_none_or(|starting| starting.send(ToolStart::Ready).is_ok())
    }

    /// Forgets the window of tool window `id` of `owner`, which its project window closes, and returns its label.
    pub(crate) fn close_tool(&self, owner: &str, id: &str) -> Option<String> {
        let mut inner = self.lock();
        let label = inner
            .tools
            .iter()
            .find(|(_, entry)| entry.tool.owner == owner && entry.tool.id == id)
            .map(|(label, _)| label.clone())?;
        if let Some(starting) = inner.tools.remove(&label).and_then(|entry| entry.starting) {
            // The opening may have stopped waiting.
            let _ = starting.send(ToolStart::Closed);
        }
        Some(label)
    }

    /// Records what the active tab of the project window `label` shows.
    pub(crate) fn set_active(&self, label: &str, target: Option<ToolTarget>) {
        if let Some(entry) = self.lock().windows.get_mut(label) {
            entry.active = target;
        }
    }

    /// What the active tab of the project window `label` shows.
    pub(crate) fn active(&self, label: &str) -> Option<ToolTarget> {
        self.lock()
            .windows
            .get(label)
            .and_then(|entry| entry.active.clone())
    }

    /// The tool window shown in the window `label`, if it is one.
    pub fn tool(&self, label: &str) -> Option<Tool> {
        self.lock().tools.get(label).map(|entry| entry.tool.clone())
    }

    /// The labels of the tool windows of the project window `owner`.
    pub fn tools_of(&self, owner: &str) -> Vec<String> {
        let mut labels: Vec<String> = self
            .lock()
            .tools
            .iter()
            .filter(|(_, entry)| entry.tool.owner == owner)
            .map(|(label, _)| label.clone())
            .collect();
        labels.sort();
        labels
    }

    /// Forgets the tool window in the window `label`, which is gone; it was there if `Some`. `true`: it had shown,
    /// else its opening fails and answers for it.
    pub(crate) fn remove_tool(&self, label: &str) -> Option<(Tool, bool)> {
        let entry = self.lock().tools.remove(label)?;
        Some((entry.tool, entry.starting.is_none()))
    }

    /// The project the window `label` opens when it starts.
    pub fn startup(&self, label: &str) -> Option<String> {
        self.lock()
            .windows
            .get(label)
            .and_then(|entry| entry.startup.clone())
    }

    /// The window other than `except` that shows or opens `project`.
    pub fn showing(&self, project: &Utf8Path, except: &str) -> Option<String> {
        self.unless_elsewhere(project, except, |_| ()).err()
    }

    /// Does `then` while no window other than `except` shows or opens `project`; `Err` with the label of one that
    /// does. The places are compared without the lock, as asking the file system may wait for a drive; a project that
    /// came meanwhile is compared before `then` runs.
    fn unless_elsewhere<T>(
        &self,
        project: &Utf8Path,
        except: &str,
        then: impl FnOnce(&mut Inner) -> T,
    ) -> Result<T, String> {
        let place = api::paths::Located::of(project);
        let mut compared: Vec<Utf8PathBuf> = Vec::new();
        loop {
            let left: Vec<(String, Utf8PathBuf)> = {
                let mut inner = self.lock();
                let left: Vec<_> = inner
                    .windows
                    .iter()
                    .filter(|(label, _)| label.as_str() != except)
                    .flat_map(|(label, entry)| {
                        entry
                            .projects()
                            .map(|project| (label.clone(), project.clone()))
                    })
                    .filter(|(_, project)| !compared.contains(project))
                    .collect();
                if left.is_empty() {
                    return Ok(then(&mut inner));
                }
                left
            };
            for (label, project) in left {
                if place.same_as(&project) {
                    return Err(label);
                }
                compared.push(project);
            }
        }
    }

    /// Begins to open `project` (`folder` if it is one) in the window `label`, unless another window shows or opens it
    /// or this one is opening a project already. The window keeps showing its project until [`Opening::opened`].
    pub fn begin_opening(
        &self,
        label: &str,
        project: &Utf8Path,
        folder: Option<Utf8PathBuf>,
    ) -> Result<Opening<'_>, Refused> {
        let begun = self
            .unless_elsewhere(project, label, |inner| {
                inner.last_opening += 1;
                let id = inner.last_opening;
                // Without the window, the opening finds it gone when it ends.
                let Some(entry) = inner.windows.get_mut(label) else {
                    return Some(id);
                };
                if entry
                    .next
                    .as_ref()
                    .is_some_and(|next| next.opening.is_some())
                {
                    return None;
                }
                entry.next = Some(NextProject {
                    project: project.to_owned(),
                    folder,
                    opening: Some(id),
                    given_up: false,
                });
                Some(id)
            })
            .map_err(Refused::Elsewhere)?;
        begun
            .map(|id| Opening {
                windows: self,
                label: label.to_owned(),
                id,
            })
            .ok_or(Refused::Opening)
    }

    /// The opening that runs in the window `label` is to leave no project; `false` if none runs.
    pub fn give_up(&self, label: &str) -> bool {
        let mut inner = self.lock();
        let next = inner
            .windows
            .get_mut(label)
            .and_then(|entry| entry.next.as_mut())
            .filter(|next| next.opening.is_some());
        next.map(|next| next.given_up = true).is_some()
    }

    /// The project of the window `label` closed; one it is opening is given up.
    pub fn release(&self, label: &str) {
        self.give_up(label);
        let mut inner = self.lock();
        inner.forget_drops(label);
        if let Some(entry) = inner.windows.get_mut(label) {
            entry.project = None;
            entry.folder = None;
        }
    }

    /// The folder of the project of window `label`, if it was opened as a folder.
    pub fn folder(&self, label: &str) -> Option<Utf8PathBuf> {
        self.lock()
            .windows
            .get(label)
            .and_then(|entry| entry.folder.clone())
    }
}

/// The project in `path` as the windows name it: absolute.
pub(crate) fn target_of(path: &str) -> Utf8PathBuf {
    api::absolute_path(Utf8Path::new(path)).unwrap_or_else(|_| path.into())
}

/// Where the project window `label` comes among the others: `main` first, then in the order the windows opened.
fn order(label: &str) -> (bool, u64) {
    let number = label
        .strip_prefix(PREFIX)
        .and_then(|n| n.parse::<u64>().ok());
    (number.is_some(), number.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::AppCore;

    /// Adds a project window that starts without a project.
    fn add(windows: &Windows, label: &str, origin: WindowOrigin) {
        assert_eq!(
            windows.insert(label, AppCore::unconfigured(), None, origin),
            Ok(())
        );
    }

    fn begin<'a>(windows: &'a Windows, label: &str, project: &str) -> Opening<'a> {
        windows
            .begin_opening(label, Utf8Path::new(project), None)
            .unwrap_or_else(|e| panic!("{e:?}"))
    }

    fn project_with_editor(windows: &Windows) -> String {
        add(windows, MAIN, WindowOrigin::CommandLine);
        assert!(begin(windows, MAIN, "/project").opened());
        windows.add_editor(MAIN, Vec::new(), None)
    }

    #[test]
    fn a_pending_draft_counts_at_the_origin_until_accepted() {
        let windows = Windows::default();
        let editor = project_with_editor(&windows);
        let (pending, reply) = windows
            .begin_tab_drop(MAIN, &editor, Some("draft.md".into()), [])
            .unwrap();
        assert_eq!(windows.unsaved_texts(MAIN), ["draft.md"]);
        assert!(windows.unsaved_texts(&editor).is_empty());
        assert!(windows.claim_tab_drop(&editor, pending.id).is_some());
        assert_eq!(reply.try_recv(), Err(mpsc::TryRecvError::Empty));
        assert!(windows.answer_tab_drop(&editor, pending.id, TabDropAnswer::Accepted));
        assert_eq!(reply.try_recv(), Ok(TabDropAnswer::Accepted));
        assert!(windows.unsaved_texts(MAIN).is_empty());
        assert_eq!(windows.unsaved_texts(&editor), ["draft.md"]);
    }

    /// Closing settles its input and asks it, as any window whose page is up.
    #[test]
    fn a_window_that_took_a_tab_is_ready() {
        let windows = Windows::default();
        let editor = project_with_editor(&windows);
        let (drop, _reply) = windows.begin_tab_drop(MAIN, &editor, None, []).unwrap();
        assert!(windows.claim_tab_drop(&editor, drop.id).is_some());
        assert!(!windows.is_ready(&editor));
        assert!(windows.answer_tab_drop(&editor, drop.id, TabDropAnswer::Accepted));
        assert!(windows.is_ready(&editor));
    }

    #[test]
    fn documents_count_as_shown_while_any_tab_shows_them() {
        let windows = Windows::default();
        let editor = project_with_editor(&windows);
        let docs = |ids: &[u32]| ids.iter().map(|id| DocId::from_raw(*id)).collect();
        windows.set_shown(MAIN, docs(&[1, 2]));
        windows.set_shown("tool-main-1", docs(&[9]));
        assert_eq!(windows.shown(MAIN), docs(&[1, 2]));
        // The tab of 2 moves: the editor window shows it before the project window lets go.
        let (drop, _reply) = windows
            .begin_tab_drop(MAIN, &editor, None, docs(&[2]))
            .unwrap();
        assert!(windows.claim_tab_drop(&editor, drop.id).is_some());
        assert!(windows.shown_elsewhere(MAIN).is_empty());
        assert!(windows.answer_tab_drop(&editor, drop.id, TabDropAnswer::Accepted));
        windows.set_shown(MAIN, docs(&[1]));
        assert_eq!(windows.shown(MAIN), docs(&[1, 2]));
        assert_eq!(windows.shown_elsewhere(MAIN), docs(&[2]));
        assert_eq!(windows.shown_elsewhere(&editor), docs(&[1]));
        windows.set_shown(&editor, docs(&[1, 2]));
        assert_eq!(windows.shown_only_by(&editor), docs(&[2]));
        assert!(windows.shown_only_by(MAIN).is_empty());
        // Its window closes.
        windows.remove_editor(&editor);
        assert_eq!(windows.shown(MAIN), docs(&[1]));
    }

    #[test]
    fn a_disconnected_sender_cannot_leave_a_phantom_draft() {
        let windows = Windows::default();
        let editor = project_with_editor(&windows);
        let (pending, reply) = windows
            .begin_tab_drop(MAIN, &editor, Some("draft.md".into()), [])
            .unwrap();
        assert!(windows.claim_tab_drop(&editor, pending.id).is_some());
        drop(reply);
        assert!(!windows.answer_tab_drop(&editor, pending.id, TabDropAnswer::Accepted));
        assert!(windows.unsaved_texts(&editor).is_empty());
    }

    #[test]
    fn an_expired_transfer_cannot_be_accepted() {
        let windows = Windows::default();
        let editor = project_with_editor(&windows);
        let (pending, _reply) = windows
            .begin_tab_drop(MAIN, &editor, Some("draft.md".into()), [])
            .unwrap();
        assert!(windows.claim_tab_drop(&editor, pending.id).is_some());
        windows
            .lock()
            .tab_drops
            .get_mut(&pending.id)
            .unwrap()
            .expires = Instant::now();
        assert!(!windows.answer_tab_drop(&editor, pending.id, TabDropAnswer::Accepted));
        assert!(windows.unsaved_texts(&editor).is_empty());
    }

    #[test]
    fn a_tab_drop_requires_the_receiving_window_to_claim_and_accept() {
        let windows = Windows::default();
        let editor = project_with_editor(&windows);
        let (drop, reply) = windows.begin_tab_drop(MAIN, &editor, None, []).unwrap();
        windows.answer_tab_drop(&editor, drop.id, TabDropAnswer::Accepted);
        assert_eq!(reply.try_recv(), Err(mpsc::TryRecvError::Empty));
        assert!(windows.claim_tab_drop(MAIN, drop.id).is_none());
        assert!(windows.claim_tab_drop(&editor, drop.id).is_some());
        assert!(windows.claim_tab_drop(&editor, drop.id).is_none());
        windows.answer_tab_drop(MAIN, drop.id, TabDropAnswer::Accepted);
        assert_eq!(reply.try_recv(), Err(mpsc::TryRecvError::Empty));
        windows.answer_tab_drop(&editor, drop.id, TabDropAnswer::ConflictingText);
        assert_eq!(reply.try_recv(), Ok(TabDropAnswer::ConflictingText));
        assert!(windows.claim_tab_drop(&editor, drop.id).is_none());
    }

    #[test]
    fn an_accepted_draft_counts_as_unsaved_in_the_destination_before_the_origin_lets_go() {
        let windows = Windows::default();
        let editor = project_with_editor(&windows);
        let (drop, reply) = windows
            .begin_tab_drop(MAIN, &editor, Some("notes.md".to_owned()), [])
            .unwrap();
        assert!(windows.claim_tab_drop(&editor, drop.id).is_some());
        assert!(windows.answer_tab_drop(&editor, drop.id, TabDropAnswer::Accepted));
        assert_eq!(windows.unsaved_texts(&editor), ["notes.md"]);
        assert_eq!(reply.try_recv(), Ok(TabDropAnswer::Accepted));
    }

    #[test]
    fn an_answer_after_the_origin_stopped_waiting_is_refused() {
        let windows = Windows::default();
        let editor = project_with_editor(&windows);
        let (drop, reply) = windows
            .begin_tab_drop(MAIN, &editor, Some("notes.md".to_owned()), [])
            .unwrap();
        assert!(windows.claim_tab_drop(&editor, drop.id).is_some());
        let id = drop.id;
        std::mem::drop((reply, drop));
        assert!(!windows.answer_tab_drop(&editor, id, TabDropAnswer::Accepted));
        assert!(windows.unsaved_texts(&editor).is_empty());
    }

    #[test]
    fn a_tab_drop_ends_with_its_project_or_destination() {
        let windows = Windows::default();
        let editor = project_with_editor(&windows);
        let (first, reply) = windows.begin_tab_drop(MAIN, &editor, None, []).unwrap();
        assert!(windows.claim_tab_drop(&editor, first.id).is_some());
        windows.release(MAIN);
        assert_eq!(reply.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        assert!(windows.claim_tab_drop(&editor, first.id).is_none());
        assert!(windows.begin_tab_drop(&editor, MAIN, None, []).is_none());

        assert!(begin(&windows, MAIN, "/next").opened());
        let editor = windows.add_editor(MAIN, Vec::new(), None);
        let (second, reply) = windows.begin_tab_drop(MAIN, &editor, None, []).unwrap();
        windows.remove_editor(&editor);
        assert_eq!(reply.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        assert!(windows.claim_tab_drop(&editor, second.id).is_none());
    }

    fn new_tool(windows: &Windows, owner: &str, id: &str) -> (String, mpsc::Receiver<ToolStart>) {
        match windows.open_tool(owner, id, "lt") {
            ToolOpening::New { label, reply, .. } => (label, reply),
            _ => panic!("{id} has a window already"),
        }
    }

    fn add_tool(windows: &Windows, owner: &str, id: &str) -> String {
        let (label, _reply) = new_tool(windows, owner, id);
        assert!(windows.tool_ready(&label));
        label
    }

    #[test]
    fn a_tool_window_is_open_once_its_page_is_ready() {
        let windows = Windows::default();
        let (label, reply) = new_tool(&windows, MAIN, "classes");
        assert_eq!(reply.try_recv(), Err(mpsc::TryRecvError::Empty));
        assert!(matches!(
            windows.open_tool(MAIN, "classes", "lt"),
            ToolOpening::Starting
        ));
        assert!(windows.tool_ready(&label));
        assert_eq!(reply.try_recv(), Ok(ToolStart::Ready));
        assert!(matches!(
            windows.open_tool(MAIN, "classes", "lt"),
            ToolOpening::Open(open) if open == label
        ));
        // A page that loads again shows as before.
        assert!(windows.tool_ready(&label));
    }

    #[test]
    fn a_tool_window_given_up_must_not_show() {
        let windows = Windows::default();
        let (label, reply) = new_tool(&windows, MAIN, "classes");
        drop(reply);
        assert!(!windows.tool_ready(&label), "nobody waits any more");
        let (late, _reply) = new_tool(&windows, MAIN, "project");
        assert!(windows.remove_tool(&late).is_some());
        assert!(!windows.tool_ready(&late), "forgotten");
    }

    #[test]
    fn closing_a_starting_tool_window_is_no_failure_but_losing_it_is() {
        let windows = Windows::default();
        let (closed, reply) = new_tool(&windows, MAIN, "classes");
        assert_eq!(windows.close_tool(MAIN, "classes"), Some(closed.clone()));
        assert_eq!(reply.try_recv(), Ok(ToolStart::Closed));
        // Opened again at once: the end of the first window does not concern the second.
        let (next, reply) = new_tool(&windows, MAIN, "classes");
        assert_ne!(next, closed);
        assert!(windows.remove_tool(&closed).is_none());
        assert_eq!(reply.try_recv(), Err(mpsc::TryRecvError::Empty));
        let shown = windows.remove_tool(&next).map(|(_, shown)| shown);
        assert_eq!(shown, Some(false));
        assert_eq!(reply.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        assert_eq!(windows.close_tool(MAIN, "classes"), None);
    }

    #[test]
    fn a_tool_window_starts_with_the_active_tab_of_its_project_window() {
        let windows = Windows::default();
        add(&windows, MAIN, WindowOrigin::CommandLine);
        let target = ToolTarget::File {
            path: "notes.md".to_owned(),
        };
        windows.set_active(MAIN, Some(target.clone()));
        assert_eq!(windows.active(MAIN), Some(target));
        windows.set_active(MAIN, None);
        assert_eq!(windows.active(MAIN), None);
    }

    #[test]
    fn tool_window_uses_owner_core() {
        let windows = Windows::default();
        add(&windows, MAIN, WindowOrigin::CommandLine);
        let label = add_tool(&windows, MAIN, "entities");
        assert!(label.starts_with(TOOL_PREFIX));
        let tool = windows.tool(&label).unwrap_or_else(|| panic!("no tool"));
        assert_eq!(
            (tool.owner.as_str(), tool.id.as_str(), tool.slot.as_str()),
            (MAIN, "entities", "lt")
        );
        assert!(windows.core(&label).is_some(), "the owner's core");
        assert_eq!(windows.len(), 1, "a tool window is no project window");
        assert_eq!(windows.tool(MAIN), None);
    }

    #[test]
    fn closing_owner_closes_tool_windows() {
        let windows = Windows::default();
        add(&windows, MAIN, WindowOrigin::CommandLine);
        let other = windows.next_label();
        add(&windows, &other, WindowOrigin::NewWindow);
        let entities = add_tool(&windows, MAIN, "entities");
        let project = add_tool(&windows, MAIN, "project");
        let foreign = add_tool(&windows, &other, "project");
        assert_eq!(
            windows.tools_of(MAIN),
            vec![entities.clone(), project.clone()]
        );
        assert_eq!(windows.tools_of(&other), vec![foreign]);
        // The owner goes: its tool windows lose their core, the ones that close are forgotten.
        assert!(windows.remove(MAIN).is_some());
        assert!(windows.core(&entities).is_none());
        assert!(windows.remove_tool(&entities).is_some());
        assert!(windows.remove_tool(&entities).is_none(), "closed once");
        assert_eq!(windows.tools_of(MAIN), vec![project]);
    }

    #[test]
    fn editor_window_uses_owner_core() {
        let windows = Windows::default();
        add(&windows, MAIN, WindowOrigin::CommandLine);
        let tab = crate::editors::TabTransfer {
            target: ToolTarget::Ontology {
                doc: api::dto::DocIdDto(3),
            },
            mode: "source".to_owned(),
            unsaved: None,
            view: None,
        };
        let label = windows.add_editor(MAIN, vec![tab.clone()], None);
        assert!(label.starts_with(EDITOR_PREFIX));
        assert!(windows.core(&label).is_some(), "the owner's core");
        assert_eq!(windows.owner(&label), MAIN);
        assert_eq!(windows.owner(MAIN), MAIN);
        assert_eq!(windows.len(), 1, "an editor window is no project window");
        // Its tabs come once: a reload of its page does not open them again.
        assert_eq!(windows.take_editor(&label).map(|e| e.tabs), Some(vec![tab]));
        assert_eq!(windows.take_editor(&label).map(|e| e.tabs), Some(vec![]));
    }

    #[test]
    fn closing_owner_closes_editor_windows() {
        let windows = Windows::default();
        add(&windows, MAIN, WindowOrigin::CommandLine);
        let other = windows.next_label();
        add(&windows, &other, WindowOrigin::NewWindow);
        let first = windows.add_editor(MAIN, vec![], None);
        let second = windows.add_editor(MAIN, vec![], None);
        let foreign = windows.add_editor(&other, vec![], None);
        assert_eq!(windows.editors_of(MAIN), vec![first.clone(), second]);
        assert_eq!(windows.editors_of(&other), vec![foreign]);
        assert!(windows.remove(MAIN).is_some());
        assert!(windows.core(&first).is_none());
        assert!(windows.remove_editor(&first).is_some());
        assert!(windows.remove_editor(&first).is_none(), "closed once");
    }

    /// The projects of the project windows, `main` first, then as the windows opened.
    #[test]
    fn projects_of_the_windows_in_order() {
        let windows = Windows::default();
        for label in ["project-10", MAIN, "project-2"] {
            add(&windows, label, WindowOrigin::CommandLine);
            assert!(begin(&windows, label, &format!("/p/{label}")).opened());
        }
        add(&windows, "project-3", WindowOrigin::Welcome);
        let projects = |except| {
            windows
                .projects(except)
                .into_iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(projects(""), ["/p/main", "/p/project-2", "/p/project-10"]);
        assert_eq!(projects("project-2"), ["/p/main", "/p/project-10"]);
        assert_eq!(
            windows.labels(),
            [MAIN, "project-2", "project-3", "project-10"]
        );
    }

    #[test]
    fn same_project_focuses_existing_window() {
        let windows = Windows::default();
        add(&windows, MAIN, WindowOrigin::CommandLine);
        let second = windows.next_label();
        assert!(second.starts_with(PREFIX));
        add(&windows, &second, WindowOrigin::NewWindow);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows.origin(&second), Some(WindowOrigin::NewWindow));
        let p = Utf8Path::new("/p");
        let elsewhere = || Some(Refused::Elsewhere(MAIN.to_owned()));
        let opening = windows
            .begin_opening(MAIN, p, Some(p.to_owned()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        // While the main window opens it, the second window may not open it too: the main window comes forward.
        assert_eq!(windows.begin_opening(&second, p, None).err(), elsewhere());
        assert!(opening.opened());
        assert_eq!(windows.begin_opening(&second, p, None).err(), elsewhere());
        assert_eq!(windows.showing(p, &second), Some(MAIN.to_owned()));
        assert_eq!(
            windows.showing(p, MAIN),
            None,
            "a window may open its own project again"
        );
        assert_eq!(windows.showing(Utf8Path::new("/q"), &second), None);
        assert_eq!(windows.folder(MAIN), Some(p.to_owned()));
        // Closed in the main window, the project can open in the second one.
        windows.release(MAIN);
        assert_eq!(windows.folder(MAIN), None);
        assert!(begin(&windows, &second, "/p").opened());
        assert_eq!(windows.showing(p, MAIN), Some(second.clone()));
        assert!(windows.remove(&second).is_some());
        assert_eq!(windows.showing(p, MAIN), None);
    }

    /// A project the core did not open leaves the window as it was: the project before stays its project unless the
    /// core closed it.
    #[test]
    fn failed_opening_keeps_the_project_before() {
        let windows = Windows::default();
        add(&windows, MAIN, WindowOrigin::CommandLine);
        let (a, b) = (Utf8Path::new("/a"), Utf8Path::new("/b"));
        let opening = windows
            .begin_opening(MAIN, a, Some(a.to_owned()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(opening.opened());
        // Refused (already open, unsaved changes): A stays, B is free.
        begin(&windows, MAIN, "/b").not_opened(false);
        assert_eq!(windows.projects(""), [a.to_owned()]);
        assert_eq!(windows.folder(MAIN), Some(a.to_owned()));
        assert_eq!(windows.showing(b, ""), None);
        // Failed after closing A: neither.
        begin(&windows, MAIN, "/b").not_opened(true);
        assert!(windows.projects("").is_empty());
        assert_eq!(windows.showing(a, ""), None);
        assert_eq!(windows.showing(b, ""), None);
    }

    /// The opening under way has the window: another project can neither take its place nor end it.
    #[test]
    fn a_second_project_does_not_take_over_the_opening_under_way() {
        let windows = Windows::default();
        add(&windows, MAIN, WindowOrigin::Welcome);
        let (a, b) = (Utf8Path::new("/a"), Utf8Path::new("/b"));
        let opening = windows
            .begin_opening(MAIN, a, Some(a.to_owned()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        for project in [a, b] {
            let second = windows.begin_opening(MAIN, project, None);
            assert_eq!(second.err(), Some(Refused::Opening));
        }
        assert_eq!(windows.showing(a, ""), Some(MAIN.to_owned()));
        assert_eq!(windows.showing(b, ""), None);
        assert!(opening.opened());
        assert_eq!(windows.projects(""), [a.to_owned()]);
        assert_eq!(windows.folder(MAIN), Some(a.to_owned()));
        // One that stops without an end lets go of its project.
        drop(begin(&windows, MAIN, "/b"));
        assert_eq!(windows.showing(b, ""), None);
        assert!(begin(&windows, MAIN, "/b").opened());
    }

    #[test]
    fn an_opening_given_up_leaves_no_project_even_if_the_core_was_faster() {
        let windows = Windows::default();
        add(&windows, MAIN, WindowOrigin::Welcome);
        assert!(!windows.give_up(MAIN), "nothing opens");
        let opening = begin(&windows, MAIN, "/a");
        assert!(!opening.given_up());
        windows.release(MAIN);
        assert!(opening.given_up());
        assert!(windows.projects("").is_empty());
        assert!(!opening.opened());
        assert!(windows.projects("").is_empty());
        assert_eq!(windows.showing(Utf8Path::new("/a"), ""), None);
        // Its window went.
        let opening = begin(&windows, MAIN, "/a");
        assert!(windows.remove(MAIN).is_some());
        assert!(!opening.opened());
    }

    #[test]
    fn a_window_has_the_project_it_starts_with_from_the_beginning() {
        let windows = Windows::default();
        let start = |label: &str| {
            windows.insert(
                label,
                AppCore::unconfigured(),
                Some("/a".to_owned()),
                WindowOrigin::Welcome,
            )
        };
        assert_eq!(start("project-1"), Ok(()));
        let a = target_of("/a");
        assert_eq!(windows.showing(&a, ""), Some("project-1".to_owned()));
        assert_eq!(windows.projects(""), vec![a.clone()]);
        assert!(windows.is_starting("project-1"));
        windows.set_ready("project-1");
        assert!(!windows.is_starting("project-1"));
        // Chosen twice: no second window for it.
        assert_eq!(start("project-2"), Err("project-1".to_owned()));
        assert_eq!(windows.len(), 1);
        let opening = begin(&windows, "project-1", a.as_str());
        assert_eq!(windows.projects(""), vec![a.clone()], "still opening");
        opening.not_opened(true);
        assert!(windows.projects("").is_empty(), "it did not open");
        assert_eq!(windows.showing(&a, ""), None);
        assert_eq!(windows.startup("project-1"), Some("/a".to_owned()));
    }

    #[test]
    fn unsaved_text_of_a_project_counts_its_editor_windows() {
        let windows = Windows::default();
        add(&windows, MAIN, WindowOrigin::CommandLine);
        let other = windows.next_label();
        add(&windows, &other, WindowOrigin::NewWindow);
        let editor = windows.add_editor(MAIN, Vec::new(), None);
        assert!(!windows.project_has_unsaved_text(MAIN));
        windows.set_unsaved_texts(&editor, vec!["a.md".to_owned()]);
        assert!(windows.project_has_unsaved_text(MAIN));
        assert!(!windows.project_has_unsaved_text(&other));
        assert_eq!(windows.unsaved_texts(&editor), ["a.md"]);
        windows.set_unsaved_texts(&editor, Vec::new());
        assert!(!windows.project_has_unsaved_text(MAIN));
    }

    #[test]
    fn unsaved_text_gets_a_new_mark_each_time_it_becomes_unsaved() {
        let windows = Windows::default();
        windows.set_unsaved_texts("w", vec!["a.md".to_owned()]);
        let [(_, first)] = windows.unsaved_text_marks("w")[..] else {
            panic!("one file")
        };
        // Still unsaved, with another file: it keeps its mark.
        windows.set_unsaved_texts("w", vec!["a.md".to_owned(), "b.md".to_owned()]);
        assert_eq!(
            windows.unsaved_text_marks("w")[0],
            ("a.md".to_owned(), first)
        );
        // Saved, then changed again: a new mark.
        windows.set_unsaved_texts("w", vec!["b.md".to_owned()]);
        windows.set_unsaved_texts("w", vec!["a.md".to_owned(), "b.md".to_owned()]);
        let marks = windows.unsaved_text_marks("w");
        assert_ne!(marks[0], ("a.md".to_owned(), first));
        assert_eq!(marks[0].0, "a.md");
    }
}
