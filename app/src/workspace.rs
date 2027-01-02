//! The UI state of each project: what every window of a project
//! shows, where the windows are, the current ontology and the answers about rewriting. The app holds it per
//! project window while the project is open; every window sends its part ([`WindowPart`]), the app adds where the
//! windows are and writes it debounced (1 s) and when the project closes, atomically, to `.noesis/workspace.json`
//! (a single file: in the app's data folder). Read tolerantly: unknown fields are ignored, missing ones take their
//! default, an entry that does not fit (a tab, a group, a window) drops alone; a file that does not read at all is
//! set aside as `.bak` and the window layout starts anew („Window Layout Was Reset“).
//!
//! The state of a project is held in a window exactly while the core of the window has the project open. While it
//! opens, the file is only read ([`Workspaces::part_of`]) and held by the opening ([`Prepared`]); an opening that is
//! cancelled, fails or loses its window therefore writes nothing. While a project is about to close or to be
//! replaced, its state is written once and then left alone ([`Workspaces::leave`]): what goes with the project is no
//! choice of the user.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::ErrorKind;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use api::dto::ErrorDto;
use api::paths::FileKey;
use api::workspace::SettingsError;
use api::{Core, CurrentOntology, DocId, ProjectInfo};
use camino::{Utf8Path, Utf8PathBuf};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, State, WebviewWindow, WebviewWindowBuilder};

use tauri_specta::Event;

use crate::profile::WindowSize;
use crate::windows::{EDITOR_PREFIX, Windows};

/// The version of the file; another one is not read.
pub const VERSION: u32 = 1;

/// How long changes collect before the file is written.
const DEBOUNCE: Duration = Duration::from_secs(1);

/// How long a window stays at a place before that counts as its place while it is not maximized: the system reports
/// the place of a maximized window before it says that the window is maximized.
const SETTLED: Duration = Duration::from_millis(500);

/// The message when the file did not read and the layout starts anew.
pub fn reset() -> api::Message {
    api::msg!("app-layout-reset")
}

/// The message when the file cannot be written (a read-only project folder), once per project.
pub fn not_saved() -> api::Message {
    api::msg!("app-layout-not-saved")
}

/// Where a window is: its outer position and inner size in logical px, and whether it is maximized (then the
/// position and size are those it has when not maximized).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct Geometry {
    /// From the left of the screen.
    pub x: f64,
    /// From the top of the screen.
    pub y: f64,
    /// The inner width.
    pub width: f64,
    /// The inner height.
    pub height: f64,
    /// Maximized.
    pub maximized: bool,
}

/// What a tab shows, by stable names: an entity by IRI, a document or file by its path relative to the project
/// folder (absolute outside it), never by `DocId`, which holds for a session only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum SavedTarget {
    /// An entity tab.
    Entity {
        /// The IRI.
        iri: String,
    },
    /// An ontology tab.
    Ontology {
        /// The document's file.
        path: String,
    },
    /// A text tab.
    File {
        /// The file.
        path: String,
    },
}

/// A tab as it is saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct TabPart {
    /// Its id in the window, which the groups name.
    pub id: String,
    /// What it shows.
    pub target: SavedTarget,
    /// `editor` or `source`; of a file `editor` (its text), `both` or `rendered`.
    #[serde(default)]
    pub mode: String,
    /// The preview tab.
    #[serde(default)]
    pub preview: bool,
    /// The title and the kind, for the first picture before the views load.
    #[serde(default)]
    pub title: String,
    /// The kind for the badge, e.g. `Class`, `Ontology`, `File`.
    #[serde(default)]
    pub kind: String,
    /// Collapsed sections and groups, by their stable ids.
    #[serde(default)]
    pub collapsed: Vec<String>,
    /// Expanded axiom annotations, by stable axiom keys.
    #[serde(default)]
    pub expanded: Vec<String>,
    /// The scroll position.
    #[serde(default)]
    pub scroll_top: f64,
    /// The focused row, by stable axiom key or item key.
    #[serde(default)]
    pub focus: Option<String>,
}

/// A closed tab of the stack of „Reopen Closed Tab“.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct ClosedPart {
    /// What it showed.
    pub target: SavedTarget,
    /// Its title.
    #[serde(default)]
    pub title: String,
    /// Its kind.
    #[serde(default)]
    pub kind: String,
    /// Its mode.
    #[serde(default)]
    pub mode: String,
    /// Its group.
    #[serde(default)]
    pub group: String,
    /// Its place in the group.
    #[serde(default)]
    pub index: u32,
    /// Whether it was pinned.
    #[serde(default)]
    pub pinned: bool,
}

/// A node of the tree of editor groups: a group, or a split of two nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum NodePart {
    /// A group.
    Group {
        /// Its id.
        id: String,
    },
    /// Two nodes side by side (`row`) or one above the other (`column`).
    Split {
        /// `row` or `column`.
        dir: String,
        /// The share of the first one.
        share: f64,
        /// The first one.
        a: Box<NodePart>,
        /// The second one.
        b: Box<NodePart>,
    },
}

/// An editor group: its tabs in order and the active one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct GroupPart {
    /// Its id.
    pub id: String,
    /// The ids of its tabs, in the order of the tab bar.
    #[serde(default)]
    pub tabs: Vec<String>,
    /// The active one.
    #[serde(default)]
    pub active: Option<String>,
}

/// The editor groups of a window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct GroupsPart {
    /// The tree of splits.
    pub root: NodePart,
    /// The groups.
    #[serde(default, deserialize_with = "lenient")]
    #[specta(type = Vec<GroupPart>)]
    pub groups: Vec<GroupPart>,
    /// The group with the focus.
    #[serde(default)]
    pub focused: String,
    /// The pinned tabs.
    #[serde(default)]
    pub pinned: Vec<String>,
}

/// Where a tool window is and how it shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ToolPart {
    /// Its slot, e.g. `lt`.
    pub slot: String,
    /// Its mode, e.g. `pinned`.
    pub mode: String,
    /// Whether it shows.
    #[serde(default)]
    pub visible: bool,
}

/// A box in px.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct BoxPart {
    /// From the left.
    pub x: f64,
    /// From the top.
    pub y: f64,
    /// The width.
    pub w: f64,
    /// The height.
    pub h: f64,
}

/// The tool window layout of a project window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct LayoutPart {
    /// Each tool window.
    pub tools: BTreeMap<String, ToolPart>,
    /// The sizes of the docked areas, by name (`left`, `leftSplit` …).
    pub sizes: BTreeMap<String, f64>,
    /// The floating tool windows.
    pub floats: BTreeMap<String, BoxPart>,
    /// Where the tool windows in windows of their own opened on the screen.
    pub window_at: BTreeMap<String, BoxPart>,
    /// The tool windows „Maximize Editor“ hid, to show again.
    pub restoring: Option<Vec<String>>,
    /// The order of the tool window buttons on the stripes; empty: the default.
    pub order: Vec<String>,
    /// The side that keeps its width after the other one was dragged.
    pub held: Option<HeldPart>,
}

/// A side of the project window that keeps the width it showed when the other one was dragged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct HeldPart {
    /// `left` or `right`.
    pub side: String,
    /// Its width in px.
    pub size: f64,
    /// The width of the window then, in px.
    pub room: f64,
}

/// The state of the tree of a tool window: its open rows, the row with the focus and the selected rows, by row key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct TreePart {
    /// The open rows.
    pub open: Vec<String>,
    /// The row with the focus.
    pub selected: Option<String>,
    /// The selected rows; empty in a state saved before: then `selected` alone.
    pub selection: Vec<String>,
    /// Where each of these rows was among its siblings, so the rebuilt tree loads the page that holds it; empty in a
    /// state saved before.
    pub places: BTreeMap<String, u32>,
}

/// One filter setting of the trees or the axioms: what it lists, and for `Chosen` the
/// ontologies by their path in the project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct ScopePart {
    /// `All`, `Closure`, `Current` or `Chosen`; anything else is `All`.
    pub mode: String,
    /// The chosen ontologies.
    pub chosen: Vec<String>,
}

/// The state of the Problems tool window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct ProblemsPart {
    /// The groups the user closed, by key (`project`, or the path of the file).
    pub collapsed: Vec<String>,
    /// The groupings whose groups the user closed all at once, each with the keys of the groups open nonetheless;
    /// `collapsed` says nothing of them.
    pub all_collapsed: std::collections::BTreeMap<String, Vec<String>>,
    /// The severities shown (`Error`, `Warning`, `WeakWarning`, `Info`); empty: all.
    pub severities: Vec<String>,
    /// Only the problems of the tabs in the foreground.
    pub foreground: bool,
    /// Whether each problem names its rule.
    pub rules: bool,
    /// What the problems are grouped by (`file`, `severity`, `entity`); anything else is `file`.
    pub grouping: String,
}

/// What a window sends of its state. The project window sends all of it, an editor window its groups
/// and tabs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct WindowPart {
    /// The tool windows (project window).
    #[serde(deserialize_with = "or_default")]
    #[specta(type = Option<LayoutPart>)]
    pub layout: Option<LayoutPart>,
    /// The focus mode.
    pub focus_mode: bool,
    /// What the focus mode shows.
    #[serde(deserialize_with = "or_default")]
    #[specta(type = Option<TabPart>)]
    pub focus: Option<TabPart>,
    /// Whether the IRI line stays at the top; `None`: as by default.
    pub pin_iri: Option<bool>,
    /// The Problems tool window: closed groups and the severity filter.
    #[serde(deserialize_with = "or_default")]
    #[specta(type = Option<ProblemsPart>)]
    pub problems: Option<ProblemsPart>,
    /// The filter of the taxonomies of all tool windows without a setting of their own.
    #[serde(deserialize_with = "or_default")]
    #[specta(type = Option<ScopePart>)]
    pub taxonomy_scope: Option<ScopePart>,
    /// The filter of the axioms of all editors.
    #[serde(deserialize_with = "or_default")]
    #[specta(type = Option<ScopePart>)]
    pub axiom_scope: Option<ScopePart>,
    /// The filters of single tool windows, by tool window id.
    #[serde(deserialize_with = "or_default")]
    #[specta(type = std::collections::HashMap<String, ScopePart>)]
    pub tool_scopes: std::collections::HashMap<String, ScopePart>,
    /// The editor groups.
    #[serde(deserialize_with = "or_default")]
    #[specta(type = Option<GroupsPart>)]
    pub groups: Option<GroupsPart>,
    /// The tabs of the groups.
    #[serde(deserialize_with = "lenient")]
    #[specta(type = Vec<TabPart>)]
    pub tabs: Vec<TabPart>,
    /// The closed tabs, the last closed last.
    #[serde(deserialize_with = "lenient")]
    #[specta(type = Vec<ClosedPart>)]
    pub closed: Vec<ClosedPart>,
    /// The trees of the tool windows, by tool window id.
    #[serde(deserialize_with = "or_default")]
    #[specta(type = BTreeMap<String, TreePart>)]
    pub trees: BTreeMap<String, TreePart>,
    /// The scroll position of each tab bar, by group id.
    #[serde(deserialize_with = "or_default")]
    #[specta(type = BTreeMap<String, f64>)]
    pub tab_scroll: BTreeMap<String, f64>,
    /// The widths of table columns the user set, in px, by table kind and column (`imports.direct:1`,
    /// `annotations:type`).
    #[serde(deserialize_with = "or_default")]
    #[specta(type = BTreeMap<String, f64>)]
    pub columns: BTreeMap<String, f64>,
}

/// One saved window: where it was and what its page sent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedWindow {
    /// Where it was.
    #[serde(deserialize_with = "or_default")]
    pub geometry: Option<Geometry>,
    /// What it showed.
    #[serde(deserialize_with = "or_default")]
    pub part: WindowPart,
}

/// The file (`version` 1).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceFile {
    /// The version of the format.
    pub version: u32,
    /// The current ontology, found again by ontology IRI or path.
    #[serde(deserialize_with = "or_default")]
    pub current: Option<CurrentOntology>,
    /// The documents that may be rewritten in a new layout, by path.
    #[serde(deserialize_with = "or_default")]
    pub rewrite: Vec<String>,
    /// The project window.
    #[serde(deserialize_with = "or_default")]
    pub main: SavedWindow,
    /// The editor windows.
    #[serde(deserialize_with = "lenient")]
    pub editors: Vec<SavedWindow>,
    /// Where the tool windows in windows of their own are, by tool window id.
    #[serde(deserialize_with = "or_default")]
    pub tools: BTreeMap<String, Geometry>,
}

/// The items of a list that read; the others drop alone. Not a list: none.
fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(match value {
        serde_json::Value::Array(items) => items
            .into_iter()
            .filter_map(|item| serde_json::from_value(item).ok())
            .collect(),
        _ => Vec::new(),
    })
}

/// The value if it reads, else the default.
fn or_default<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(
    d: D,
) -> Result<T, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// The file in `text`; `None` if it is no JSON object or another version.
pub fn parse(text: &str) -> Option<WorkspaceFile> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    if value.get("version").and_then(serde_json::Value::as_u64) != Some(u64::from(VERSION)) {
        return None;
    }
    serde_json::from_value(value).ok()
}

/// A rectangle on the screen in logical px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    /// From the left.
    pub x: f64,
    /// From the top.
    pub y: f64,
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

/// `geometry` on the monitors `monitors`, at least `min` large: kept if its middle top is on one of them (where the
/// title bar is grabbed), else moved onto `primary` and shrunk to it.
pub fn fit(
    geometry: Geometry,
    monitors: &[Area],
    primary: Option<Area>,
    min: WindowSize,
) -> Geometry {
    let geometry = Geometry {
        width: geometry.width.max(min.width),
        height: geometry.height.max(min.height),
        ..geometry
    };
    let (cx, cy) = (geometry.x + geometry.width / 2.0, geometry.y + 16.0);
    let shown = monitors
        .iter()
        .any(|m| cx >= m.x && cx < m.x + m.width && cy >= m.y && cy < m.y + m.height);
    match primary.or_else(|| monitors.first().copied()) {
        Some(screen) if !shown => Geometry {
            x: screen.x + 40.0_f64.min(screen.width / 10.0),
            y: screen.y + 40.0_f64.min(screen.height / 10.0),
            width: geometry
                .width
                .min(screen.width - 80.0_f64.min(screen.width / 5.0))
                .max(min.width),
            height: geometry
                .height
                .min(screen.height - 80.0_f64.min(screen.height / 5.0))
                .max(min.height),
            maximized: geometry.maximized,
        },
        _ => geometry,
    }
}

/// The documents `paths` name in `info`, each path as [`doc_path`] makes it or in another spelling of the same file.
pub fn docs_of(info: &ProjectInfo, paths: &[String]) -> Vec<DocId> {
    let keys: Vec<FileKey> = paths
        .iter()
        .map(|path| FileKey::of(&info.root, Utf8Path::new(path)))
        .collect();
    info.documents
        .iter()
        .filter(|d| keys.contains(&FileKey::of(&info.root, d.path.path())))
        .map(|d| d.id)
        .collect()
}

/// The name under which the workspace file records the file `path` of the project in `root`.
pub fn doc_path(root: &Utf8Path, path: &Utf8Path) -> String {
    FileKey::of(root, path).to_string()
}

/// The state of one open project.
struct Held {
    /// The file it is written to.
    file: Utf8PathBuf,
    /// What is saved, as read or last sent; its editor windows are in `editors` and `waiting`.
    state: WorkspaceFile,
    /// The editor windows open now, by label: their parts and geometry.
    editors: BTreeMap<String, SavedWindow>,
    /// The editor windows of last time that are not open again yet.
    waiting: VecDeque<SavedWindow>,
    /// Where the windows are while not maximized, by label.
    normal: HashMap<String, Normal>,
    /// A write is scheduled.
    pending: bool,
    /// The project is about to go from the window: its state was written and stays as it is.
    leaving: bool,
    /// Writing failed once and said so.
    warned: bool,
    /// Held while the file is written, so that an older state never replaces a newer one.
    writing: Arc<Mutex<()>>,
}

impl Held {
    fn new(file: Utf8PathBuf, state: WorkspaceFile) -> Held {
        Held {
            file,
            waiting: state.editors.iter().cloned().collect(),
            state,
            editors: BTreeMap::new(),
            normal: HashMap::new(),
            pending: false,
            leaving: false,
            warned: false,
            writing: Arc::new(Mutex::new(())),
        }
    }

    /// The state as the file takes it.
    fn saved(&self) -> WorkspaceFile {
        WorkspaceFile {
            version: VERSION,
            editors: self
                .editors
                .values()
                .chain(&self.waiting)
                .cloned()
                .collect(),
            ..self.state.clone()
        }
    }

    /// The geometry kept for `window`.
    fn geometry(&self, window: Which<'_>) -> Option<Geometry> {
        match window {
            Which::Project(_) => self.state.main.geometry,
            Which::Editor(label) => self.editors.get(label).and_then(|e| e.geometry),
            Which::Tool(_, id) => self.state.tools.get(id).copied(),
        }
    }

    fn set_geometry(&mut self, window: Which<'_>, geometry: Geometry) {
        match window {
            Which::Project(_) => self.state.main.geometry = Some(geometry),
            Which::Editor(label) => {
                self.editors.entry(label.to_owned()).or_default().geometry = Some(geometry);
            }
            Which::Tool(_, id) => {
                self.state.tools.insert(id.to_owned(), geometry);
            }
        }
    }
}

/// A window of a project whose place is kept, by its label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which<'a> {
    /// The project window.
    Project(&'a str),
    /// An editor window.
    Editor(&'a str),
    /// The window of a tool window, with the id of that one.
    Tool(&'a str, &'a str),
}

impl Which<'_> {
    fn label(&self) -> &str {
        match self {
            Which::Project(label) | Which::Editor(label) | Which::Tool(label, _) => label,
        }
    }
}

/// The state of a project about to open in a window, held by the window only once the core opened the project.
pub struct Prepared {
    /// `None` for a project without a state (a single file without a data folder).
    held: Option<Held>,
    /// The content of the file does not read: the file is set aside before the state takes its place.
    broken: bool,
    /// The current ontology to open the project with.
    pub current: Option<CurrentOntology>,
    /// For the status bar: „Window Layout Was Reset“, or that the layout will not be saved.
    pub notice: Option<api::Message>,
}

/// The UI state of the open projects, by project window label.
pub struct Workspaces {
    /// The app's data folder, for projects of a single file.
    data: Option<Utf8PathBuf>,
    held: Mutex<HashMap<String, Held>>,
}

impl Workspaces {
    /// The states of a new app, which keeps those of single files in `data`.
    pub fn new(data: Option<Utf8PathBuf>) -> Workspaces {
        Workspaces {
            data,
            held: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Held>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The file of the project opened from `target`.
    pub fn file(&self, target: &Utf8Path) -> Option<Utf8PathBuf> {
        if target.is_dir() {
            return Some(api::workspace::workspace_path(target, Utf8Path::new("")));
        }
        self.data
            .as_deref()
            .map(|data| api::workspace::workspace_path(target, data))
    }

    /// Reads the file of `target` without holding it; `None` without one or if it does not read.
    pub fn peek(&self, target: &Utf8Path) -> Option<WorkspaceFile> {
        let file = self.file(target)?;
        let text = api::workspace::read_workspace(&file).ok()??;
        parse(&text)
    }

    /// What the project window showed of the project in `target` last time, for the window that opens it; `None` the
    /// first time.
    pub fn part_of(&self, target: &Utf8Path) -> Option<WindowPart> {
        shown_part(self.peek(target)?.main.part)
    }

    /// Reads the state of the project a window is to open from `target`, without holding it in the window yet
    /// ([`Workspaces::install`]). Its current ontology is the one kept for it, else `kept` from the store of earlier
    /// versions, taken over once. With a file whose content does not read, the state starts anew with a message. One
    /// that cannot be read now (another program holds it, its drive is away) may hold a whole session: it stays as it
    /// is, and the project has no state this time.
    pub fn prepare(&self, target: &Utf8Path, kept: Option<CurrentOntology>) -> Prepared {
        let Some(file) = self.file(target) else {
            return Prepared {
                held: None,
                broken: false,
                current: kept,
                notice: None,
            };
        };
        let read = match api::workspace::read_workspace(&file) {
            Ok(None) => Some(WorkspaceFile::default()),
            Ok(Some(text)) => parse(&text),
            Err(SettingsError::Io { source, .. }) if source.kind() == ErrorKind::InvalidData => {
                None
            }
            Err(err) => {
                api::logging::warn!("cannot read the window layout", why = err);
                return Prepared {
                    held: None,
                    broken: false,
                    current: kept,
                    notice: Some(not_saved()),
                };
            }
        };
        let broken = read.is_none();
        let mut state = read.unwrap_or_default();
        state.current = state.current.or(kept);
        Prepared {
            current: state.current.clone(),
            held: Some(Held::new(file, state)),
            broken,
            notice: broken.then(reset),
        }
    }

    /// Holds the state `prepared` for the window `label`: the core opened its project. The state held before for
    /// another project is forgotten, also when the new one has none. A file that does not read and cannot be set aside
    /// stays as it is, and the project has no state this time. Returns what the status bar says.
    pub fn install(&self, label: &str, mut prepared: Prepared) -> Option<api::Message> {
        if prepared.broken
            && let Some(held) = &prepared.held
            && let Err(err) = api::workspace::set_aside(&held.file)
        {
            api::logging::warn!("cannot set the window layout aside", why = err);
            prepared.held = None;
            prepared.notice = Some(not_saved());
        }
        let mut held = self.lock();
        match prepared.held {
            Some(state) => held.insert(label.to_owned(), state),
            None => held.remove(label),
        };
        prepared.notice
    }

    /// The current ontology kept for the project of window `label`.
    pub fn current(&self, label: &str) -> Option<CurrentOntology> {
        self.lock().get(label).and_then(|h| h.state.current.clone())
    }

    /// The project of window `label` opened in `core` as `info`: the answers about rewriting go back to the core.
    pub fn opened(&self, label: &str, core: &Core, info: &ProjectInfo) {
        let rewrite = self
            .lock()
            .get(label)
            .map(|h| h.state.rewrite.clone())
            .unwrap_or_default();
        core.allow_rewrite(&docs_of(info, &rewrite));
    }

    /// What the project window `owner` showed of its project last; `None` the first time.
    pub fn part(&self, owner: &str) -> Option<WindowPart> {
        shown_part(self.lock().get(owner)?.state.main.part.clone())
    }

    /// The next editor window of last time to open again for `owner`, under the label `label_of` gives it: from here
    /// on it is one of the open ones, with its part and geometry, whether or not its page ever sends any.
    pub fn next_editor(
        &self,
        owner: &str,
        label_of: impl FnOnce(&SavedWindow) -> String,
    ) -> Option<(String, Option<Geometry>)> {
        let mut held = self.lock();
        let held = held.get_mut(owner)?;
        let saved = held.waiting.pop_front()?;
        let (label, geometry) = (label_of(&saved), saved.geometry);
        held.editors.insert(label.clone(), saved);
        Some((label, geometry))
    }

    /// Where the tool window `id` of `owner` was in a window of its own.
    pub fn tool_geometry(&self, owner: &str, id: &str) -> Option<Geometry> {
        self.lock()
            .get(owner)
            .and_then(|h| h.state.tools.get(id).copied())
    }

    /// The window `label` of `owner` sent its part; `true` if it belongs to a held project.
    pub fn set_part(&self, owner: &str, label: &str, part: WindowPart) -> bool {
        let mut held = self.lock();
        let Some(held) = held.get_mut(owner) else {
            return false;
        };
        if owner == label {
            held.state.main.part = part;
        } else {
            held.editors.entry(label.to_owned()).or_default().part = part;
        }
        true
    }

    /// The window `window` of `owner` shows as `shown` and is at `now`, at the time `at`; `true` if that changed what
    /// is kept for a held project.
    pub fn moved(
        &self,
        owner: &str,
        window: Which<'_>,
        shown: Shown,
        now: Geometry,
        at: Instant,
    ) -> bool {
        let mut held = self.lock();
        let Some(held) = held.get_mut(owner) else {
            return false;
        };
        let before = held.geometry(window);
        let normal = held
            .normal
            .entry(window.label().to_owned())
            .or_insert_with(|| Normal::from(before));
        let Some(geometry) = normal.moved(shown, now, at) else {
            return false;
        };
        held.set_geometry(window, geometry);
        true
    }

    /// The editor window `label` of `owner` closed: it is not opened again. One that closes with its project stays in
    /// the state of that one, which was written before ([`Workspaces::leave`]).
    pub fn editor_closed(&self, owner: &str, label: &str) {
        if let Some(held) = self.lock().get_mut(owner) {
            held.editors.remove(label);
        }
    }

    /// Asks for a write; `true` if one is to be scheduled now (none was).
    pub fn schedule(&self, owner: &str) -> bool {
        let mut held = self.lock();
        match held.get_mut(owner) {
            Some(held) if !held.pending && !held.leaving => {
                held.pending = true;
                true
            }
            _ => false,
        }
    }

    /// Writes the state of the project of window `owner` now, with the current ontology and the answers about
    /// rewriting from `core`, unless the project is leaving. `Err` with the message for the status bar if it failed
    /// for the first time.
    pub fn write(&self, owner: &str, core: Option<&Core>) -> Result<(), api::Message> {
        self.write_as(owner, core, false)
    }

    /// The project of window `owner` is about to close or to be replaced: writes its state, which from then on stays
    /// as it is, until [`Workspaces::stay`] or the project is gone ([`Workspaces::install`], [`Workspaces::forget`]).
    pub fn leave(&self, owner: &str, core: Option<&Core>) -> Result<(), api::Message> {
        self.write_as(owner, core, true)
    }

    /// The project of window `owner` stays after all: its state is written again.
    pub fn stay(&self, owner: &str) {
        if let Some(held) = self.lock().get_mut(owner) {
            held.leaving = false;
        }
    }

    fn write_as(
        &self,
        owner: &str,
        core: Option<&Core>,
        leaving: bool,
    ) -> Result<(), api::Message> {
        let Some(writing) = self.lock().get(owner).map(|held| Arc::clone(&held.writing)) else {
            return Ok(());
        };
        let _writing = writing.lock().unwrap_or_else(PoisonError::into_inner);
        let (file, state) = {
            let mut held = self.lock();
            // Another project may be in the window by now.
            let Some(held) = held
                .get_mut(owner)
                .filter(|held| Arc::ptr_eq(&held.writing, &writing))
            else {
                return Ok(());
            };
            held.pending = false;
            if held.leaving {
                return Ok(());
            }
            held.leaving = leaving;
            if let Some(core) = core
                && let Ok(info) = core.project_info()
            {
                if let Ok((_, current)) = core.current_ontology()
                    && current.is_some()
                {
                    held.state.current = current;
                }
                let allowed = core.rewrite_allowed();
                held.state.rewrite = info
                    .documents
                    .iter()
                    .filter(|d| allowed.contains(&d.id))
                    .map(|d| doc_path(&info.root, d.path.path()))
                    .collect();
            }
            (held.file.clone(), held.saved())
        };
        let text = serde_json::to_string_pretty(&state).map_err(|e| api::foreign(e.to_string()))?;
        match api::workspace::write_workspace(&file, &text) {
            Ok(()) => Ok(()),
            Err(err) => {
                api::logging::warn!("cannot save the window layout", why = err);
                let mut held = self.lock();
                match held.get_mut(owner) {
                    Some(held) if !held.warned => {
                        held.warned = true;
                        Err(not_saved())
                    }
                    _ => Ok(()),
                }
            }
        }
    }

    /// Forgets the state of the project of window `owner` (after its last write).
    pub fn forget(&self, owner: &str) {
        self.lock().remove(owner);
    }

    /// The project windows with a held state.
    pub fn owners(&self) -> Vec<String> {
        self.lock().keys().cloned().collect()
    }
}

/// `part` if a window sent it.
fn shown_part(part: WindowPart) -> Option<WindowPart> {
    (part != WindowPart::default()).then_some(part)
}

/// To a project window: a message about its window layout for the status bar („Cannot Save the Window Layout“).
#[derive(Clone, Debug, Serialize, Type, Event)]
#[serde(transparent)]
pub struct WorkspaceNoticeEvent(pub api::Message);

/// Writes the state of the project of window `owner` in [`DEBOUNCE`], unless a write is scheduled already.
pub(crate) fn save_soon(app: &AppHandle, owner: &str) {
    if !app.state::<Workspaces>().schedule(owner) {
        return;
    }
    let app = app.clone();
    let owner = owner.to_owned();
    let spawned = std::thread::Builder::new()
        .name(format!("workspace-{owner}"))
        .spawn(move || {
            std::thread::sleep(DEBOUNCE);
            save_now(&app, &owner);
        });
    if let Err(err) = spawned {
        api::logging::warn!("cannot schedule saving the window layout", why = err);
    }
}

/// Writes the state of the project of window `owner` now; a first failure goes to its status bar.
pub(crate) fn save_now(app: &AppHandle, owner: &str) {
    let core = app.state::<Windows>().core(owner);
    if let Err(message) = app.state::<Workspaces>().write(owner, core.as_ref()) {
        notice(app, owner, message);
    }
}

/// The project of window `owner` is about to close or to be replaced ([`Workspaces::leave`]).
pub(crate) fn leave(app: &AppHandle, owner: &str) {
    let core = app.state::<Windows>().core(owner);
    if let Err(message) = app.state::<Workspaces>().leave(owner, core.as_ref()) {
        notice(app, owner, message);
    }
}

/// The project of window `owner` stays: what changed in its windows meanwhile is written soon.
pub(crate) fn stay(app: &AppHandle, owner: &str) {
    app.state::<Workspaces>().stay(owner);
    save_soon(app, owner);
}

/// Shows `message` in the status bar of the project window `owner`.
pub(crate) fn notice(app: &AppHandle, owner: &str, message: api::Message) {
    if let Err(err) = WorkspaceNoticeEvent(message).emit_to(app, owner) {
        api::logging::debug!(
            "the project window is gone",
            why = crate::bridge::native_reason(&err)
        );
    }
}

/// The project window `owner` closed (the window, the app): its state is written as it is, with its editor and tool
/// windows, and forgotten before they close.
pub(crate) fn finish(app: &AppHandle, owner: &str) {
    save_now(app, owner);
    app.state::<Workspaces>().forget(owner);
}

/// How a window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    /// Minimized.
    pub minimized: bool,
    /// Maximized.
    pub maximized: bool,
}

/// Where a window is while it is neither maximized nor minimized.
#[derive(Clone, Copy, Debug)]
struct Normal {
    /// Where it was before it began to move.
    settled: Option<Geometry>,
    /// Where it was reported last, and when.
    latest: Option<Geometry>,
    at: Option<Instant>,
}

impl From<Option<Geometry>> for Normal {
    fn from(kept: Option<Geometry>) -> Normal {
        Normal {
            settled: kept,
            latest: kept,
            at: None,
        }
    }
}

impl Normal {
    /// The geometry to keep for the window that shows as `shown` and is at `now`, at the time `at`. Maximized, it keeps
    /// the place it has when not maximized: the one before a move that ended with it maximized (dragged to the top of
    /// the screen, or brought back from the task bar, which reports the maximized place first). Minimized, nothing
    /// changes: the system reports a place off the screen and the size of a title bar.
    fn moved(&mut self, shown: Shown, now: Geometry, at: Instant) -> Option<Geometry> {
        if shown.minimized {
            return None;
        }
        let moving = self
            .at
            .is_some_and(|last| at.duration_since(last) < SETTLED);
        if shown.maximized {
            if moving {
                self.latest = self.settled.or(self.latest);
            }
            return Some(Geometry {
                maximized: true,
                ..self.latest.unwrap_or(now)
            });
        }
        if !moving {
            self.settled = self.latest;
        }
        self.latest = Some(now);
        self.at = Some(at);
        self.latest
    }
}

/// The window `window` moved or changed its size: kept for its project, written soon.
pub(crate) fn moved(window: &tauri::Window) {
    let app = window.app_handle();
    let windows = app.state::<Windows>();
    let label = window.label();
    let tool = windows.tool(label);
    let owner = tool
        .as_ref()
        .map_or_else(|| windows.owner(label), |t| t.owner.clone());
    let which = match &tool {
        Some(tool) => Which::Tool(label, &tool.id),
        None if label.starts_with(EDITOR_PREFIX) => Which::Editor(label),
        None if owner == label && windows.core(label).is_some() => Which::Project(label),
        None => return,
    };
    let shown = Shown {
        minimized: window.is_minimized().unwrap_or(false),
        maximized: window.is_maximized().unwrap_or(false),
    };
    let (Ok(position), Ok(size), Ok(scale)) = (
        window.outer_position(),
        window.inner_size(),
        window.scale_factor(),
    ) else {
        return;
    };
    let now = Geometry {
        x: f64::from(position.x) / scale,
        y: f64::from(position.y) / scale,
        width: f64::from(size.width) / scale,
        height: f64::from(size.height) / scale,
        maximized: false,
    };
    let workspaces = app.state::<Workspaces>();
    if workspaces.moved(&owner, which, shown, now, Instant::now()) {
        save_soon(app, &owner);
    }
}

/// The monitors in logical px, and the primary one.
fn monitors(app: &AppHandle) -> (Vec<Area>, Option<Area>) {
    let area = |m: &tauri::Monitor| {
        let scale = m.scale_factor();
        Area {
            x: f64::from(m.position().x) / scale,
            y: f64::from(m.position().y) / scale,
            width: f64::from(m.size().width) / scale,
            height: f64::from(m.size().height) / scale,
        }
    };
    let all = app
        .available_monitors()
        .map(|list| list.iter().map(area).collect())
        .unwrap_or_default();
    let primary = app.primary_monitor().ok().flatten().map(|m| area(&m));
    (all, primary)
}

/// `builder` with the smallest size `min`, at `geometry` if one is kept, moved onto a monitor that is there.
pub(crate) fn place<'a>(
    app: &AppHandle,
    builder: WebviewWindowBuilder<'a, tauri::Wry, AppHandle>,
    geometry: Option<Geometry>,
    min: WindowSize,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let builder = builder.min_inner_size(min.width, min.height);
    let Some(geometry) = geometry else {
        return builder;
    };
    let (all, primary) = monitors(app);
    let fitted = fit(geometry, &all, primary, min);
    let builder = builder
        .position(fitted.x, fitted.y)
        .inner_size(fitted.width, fitted.height);
    if fitted.maximized {
        builder.maximized(true)
    } else {
        builder
    }
}

/// What this project window showed last time of the project it opens (`path`), read before the project opens, so that
/// the layout stands at once; without `path`, of the project it has open.
#[tauri::command]
#[specta::specta]
pub async fn workspace_state(
    app: AppHandle,
    window: WebviewWindow,
    path: Option<String>,
) -> Option<WindowPart> {
    let Some(path) = path else {
        return app.state::<Workspaces>().part(window.label());
    };
    // Reading may wait for a drive.
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Workspaces>()
            .part_of(&crate::windows::target_of(&path))
    })
    .await
    .unwrap_or_else(|err| {
        api::logging::warn!(
            "cannot read the window layout",
            why = crate::bridge::native_reason(&err)
        );
        None
    })
}

/// This window's part of the UI state of its project changed; written soon.
#[tauri::command]
#[specta::specta]
pub fn set_workspace_part(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    workspaces: State<'_, Workspaces>,
    part: WindowPart,
) {
    let owner = windows.owner(window.label());
    if workspaces.set_part(&owner, window.label(), part) {
        save_soon(&app, &owner);
    }
}

/// The project window restored its own state: its editor windows of last time open again, each where it was and
/// with what it showed. One that cannot open stays in the state for the next time.
#[tauri::command]
#[specta::specta]
pub async fn restore_windows(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    workspaces: State<'_, Workspaces>,
) -> Result<(), ErrorDto> {
    let owner = window.label();
    while let Some((label, geometry)) = workspaces.next_editor(owner, |saved| {
        windows.add_editor(owner, Vec::new(), Some(saved.part.clone()))
    }) {
        // The bridge has reported a failed opening. Try the remaining windows.
        let _ = crate::editors::reopen(&app, owner, &label, geometry).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opens the project in `target` in the window `label`, as far as its state goes.
    fn open(workspaces: &Workspaces, label: &str, target: &Utf8Path) -> Option<api::Message> {
        workspaces.install(label, workspaces.prepare(target, None))
    }

    fn folder() -> (tempfile::TempDir, Utf8PathBuf) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        (dir, root)
    }

    fn focused() -> WindowPart {
        WindowPart {
            focus_mode: true,
            ..WindowPart::default()
        }
    }

    fn at(x: f64) -> Geometry {
        Geometry {
            x,
            y: 80.0,
            width: 1200.0,
            height: 700.0,
            maximized: false,
        }
    }

    const NORMAL: Shown = Shown {
        minimized: false,
        maximized: false,
    };
    const MINIMIZED: Shown = Shown {
        minimized: true,
        maximized: false,
    };
    const MAXIMIZED: Shown = Shown {
        minimized: false,
        maximized: true,
    };

    /// Opens the editor windows of last time again; how many there were.
    fn open_editors(workspaces: &Workspaces, label: &str) -> usize {
        let mut opened = 0;
        while workspaces
            .next_editor(label, |_| format!("editor-{label}-{opened}"))
            .is_some()
        {
            opened += 1;
        }
        opened
    }

    #[test]
    fn documents_are_found_by_any_spelling_of_their_path() {
        let root = Utf8PathBuf::from(if cfg!(windows) { r"C:\p" } else { "/p" });
        let document = |id: u32, path: Utf8PathBuf| api::DocumentInfo {
            id: DocId::from_raw(id),
            key: String::new(),
            path: api::paths::ShownPath::new(&root, &path),
            origin: api::Origin::Project,
            name: String::new(),
            format: String::new(),
            keeps_text: true,
        };
        let info = ProjectInfo {
            revision: api::dto::RevisionDto(1),
            root: root.clone(),
            documents: vec![
                document(1, root.join("onto").join("a.ttl")),
                document(2, root.join("b.ttl")),
            ],
            current: None,
            name: "p".to_owned(),
            has_settings: true,
        };
        assert_eq!(
            doc_path(&root, &root.join("onto").join("a.ttl")),
            "onto/a.ttl"
        );
        let mut spellings = vec!["onto/./a.ttl".to_owned(), "x/../onto/a.ttl".to_owned()];
        if cfg!(windows) {
            spellings.push(r"c:\P\onto\a.ttl".to_owned());
        }
        for spelt in spellings {
            assert_eq!(
                docs_of(&info, std::slice::from_ref(&spelt)),
                vec![DocId::from_raw(1)],
                "{spelt}"
            );
        }
    }

    #[test]
    fn broken_workspace_gives_default_and_backup() {
        let (_dir, root) = folder();
        let file = root.join(".noesis/workspace.json");
        std::fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        let broken: [&[u8]; 4] = [
            b"{ not json",
            b"[1, 2]",
            b"{\"version\": 7, \"main\": {}}",
            b"\xff not UTF-8",
        ];
        for broken in broken {
            std::fs::write(&file, broken).unwrap_or_else(|e| panic!("{e}"));
            let workspaces = Workspaces::new(None);
            // Looked at only, the file stays.
            assert_eq!(workspaces.part_of(&root), None);
            drop(workspaces.prepare(&root, None));
            assert!(file.exists());
            // Opened: the default for everything, a message once, the file set aside.
            assert_eq!(open(&workspaces, "main", &root), Some(reset()));
            assert_eq!(workspaces.part("main"), None);
            assert_eq!(open(&workspaces, "main", &root), None, "once");
            assert!(!file.exists());
            assert_eq!(
                std::fs::read(root.join(".noesis/workspace.json.bak"))
                    .unwrap_or_else(|e| panic!("{e}")),
                broken
            );
        }
    }

    #[test]
    fn a_file_that_cannot_be_set_aside_is_not_written_over() {
        let (_dir, root) = folder();
        let file = root.join(".noesis/workspace.json");
        // Nothing can take the place of a folder that holds something.
        std::fs::create_dir_all(root.join(".noesis/workspace.json.bak/kept"))
            .unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&file, "{ not json").unwrap_or_else(|e| panic!("{e}"));
        let workspaces = Workspaces::new(None);
        let notice = open(&workspaces, "main", &root);
        assert!(
            !workspaces.set_part("main", "main", focused()),
            "a state is held and would be written over the file"
        );
        assert_eq!(notice, Some(not_saved()));
        assert!(file.exists());
    }

    #[test]
    fn workspace_without_view_preferences_reads_old_files() {
        let text = r#"{
            "version": 1,
            "main": {
                "part": {
                    "pin_iri": true,
                    "wide_tables": "Whole",
                    "compact_empty": false,
                    "mark_origin": false,
                    "tabs": [{"id": "a", "target": {"type": "Entity", "iri": "http://e/A"}, "title": "A", "kind": "Class"}]
                }
            }
        }"#;
        let state = parse(text).unwrap_or_else(|| panic!("reads"));
        assert_eq!(state.main.part.pin_iri, Some(true));
        assert_eq!(state.main.part.tabs.len(), 1);
        let written = serde_json::to_string(&state).unwrap_or_else(|e| panic!("{e}"));
        for gone in ["wide_tables", "compact_empty", "mark_origin"] {
            assert!(!written.contains(gone), "{gone} in {written}");
        }
    }

    #[test]
    fn unknown_fields_and_bad_entries_dropped() {
        let text = r#"{
            "version": 1,
            "unknown": {"a": 1},
            "main": {
                "geometry": {"x": 10, "y": 20, "width": 800, "height": 600, "maximized": false, "monitor": "?"},
                "part": {
                    "focus_mode": true,
                    "pin_iri": false,
                    "columns": {"imports.direct:1": 320, "annotations:type": 64},
                    "layout": "not a layout",
                    "tabs": [
                        {"id": "a", "target": {"type": "Entity", "iri": "http://e/A"}, "title": "A", "kind": "Class"},
                        {"id": "b", "target": {"type": "Nonsense"}},
                        {"id": "c", "target": {"type": "Ontology", "path": "o.ttl"}, "expanded": ["o.ttl#ab"], "new": 1},
                        42
                    ],
                    "groups": {"root": {"type": "Group", "id": "g1"}, "groups": [{"id": "g1", "tabs": ["a", "c"]}, {"tabs": 3}], "focused": "g1"}
                }
            },
            "editors": [{"part": {"tabs": []}}, "broken"]
        }"#;
        let state = parse(text).unwrap_or_else(|| panic!("reads"));
        let part = &state.main.part;
        assert!(part.focus_mode);
        assert_eq!(part.pin_iri, Some(false));
        assert_eq!(part.columns.get("imports.direct:1"), Some(&320.0));
        assert_eq!(
            part.layout, None,
            "a layout that does not read is the default"
        );
        let ids: Vec<&str> = part.tabs.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["a", "c"], "tabs that do not read drop alone");
        assert_eq!(part.tabs[1].expanded, ["o.ttl#ab"]);
        let groups = part.groups.as_ref().unwrap_or_else(|| panic!("groups"));
        assert_eq!(groups.groups.len(), 1);
        assert_eq!(
            state.main.geometry.map(|g| (g.x, g.width)),
            Some((10.0, 800.0))
        );
        assert_eq!(state.editors.len(), 1);
        // Written and read again: the same.
        let again = parse(&serde_json::to_string(&state).unwrap_or_else(|e| panic!("{e}")))
            .unwrap_or_else(|| panic!("reads"));
        assert_eq!(again, state);
    }

    #[test]
    fn tree_places_are_kept_and_an_older_tree_reads_without_them() {
        let text = r#"{
            "version": 1,
            "main": {
                "part": {
                    "trees": {
                        "project": {"open": ["root"], "selected": "root\u0000a.ttl", "selection": [], "places": {"root\u0000a.ttl": 203}},
                        "entities": {"open": ["kind:Class"], "selected": null}
                    }
                }
            }
        }"#;
        let state = parse(text).unwrap_or_else(|| panic!("reads"));
        let trees = &state.main.part.trees;
        let project = trees
            .get("project")
            .unwrap_or_else(|| panic!("project tree"));
        assert_eq!(project.places.get("root\u{0}a.ttl"), Some(&203));
        let entities = trees
            .get("entities")
            .unwrap_or_else(|| panic!("entities tree"));
        assert!(entities.places.is_empty());
        assert_eq!(entities.open, ["kind:Class"]);
        let again = parse(&serde_json::to_string(&state).unwrap_or_else(|e| panic!("{e}")))
            .unwrap_or_else(|| panic!("reads"));
        assert_eq!(again, state);
    }

    #[test]
    fn window_on_missing_monitor_moves_to_primary() {
        let primary = Area {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let second = Area {
            x: 1920.0,
            y: 0.0,
            width: 2560.0,
            height: 1440.0,
        };
        let on_second = Geometry {
            x: 2000.0,
            y: 100.0,
            width: 2400.0,
            height: 1300.0,
            maximized: false,
        };
        let min = WindowSize {
            width: 640.0,
            height: 400.0,
        };
        // Both monitors there: it stays.
        assert_eq!(
            fit(on_second, &[primary, second], Some(primary), min),
            on_second
        );
        // The second one unplugged: onto the primary one, shrunk to it.
        let moved = fit(on_second, &[primary], Some(primary), min);
        assert!(
            moved.x >= 0.0 && moved.x + moved.width <= 1920.0,
            "{moved:?}"
        );
        assert!(
            moved.y >= 0.0 && moved.y + moved.height <= 1080.0,
            "{moved:?}"
        );
        // Without a monitor reported, nothing changes.
        assert_eq!(fit(on_second, &[], None, min), on_second);
    }

    /// A window minimized keeps the geometry it had; one kept that small (the size of a title bar) opens at least as
    /// large as its window may be.
    #[test]
    fn minimized_window_keeps_its_geometry() {
        let title_bar = Geometry {
            x: -21333.3,
            y: -21333.3,
            width: 143.0,
            height: 17.0,
            maximized: false,
        };
        let now = Instant::now();
        let mut normal = Normal::from(None);
        assert_eq!(normal.moved(NORMAL, at(100.0), now), Some(at(100.0)));
        assert_eq!(normal.moved(MINIMIZED, title_bar, now), None);
        let primary = Area {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let min = WindowSize {
            width: 640.0,
            height: 400.0,
        };
        let opened = fit(title_bar, &[primary], Some(primary), min);
        assert!(
            opened.width >= 640.0 && opened.height >= 400.0,
            "{opened:?}"
        );
        assert!(opened.x >= 0.0 && opened.y >= 0.0, "{opened:?}");
        let small_on_screen = Geometry {
            x: 100.0,
            y: 100.0,
            ..title_bar
        };
        let opened = fit(small_on_screen, &[primary], Some(primary), min);
        assert_eq!((opened.width, opened.height), (640.0, 400.0));
    }

    /// The system reports the place of the maximized window before it says that the window is maximized, as it comes
    /// back from the task bar or is maximized by the system.
    #[test]
    fn a_maximized_window_keeps_its_normal_place() {
        let maximized = Some(Geometry {
            maximized: true,
            ..at(100.0)
        });
        let screen = at(-8.0);
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut normal = Normal::from(Some(at(100.0)));
        assert_eq!(normal.moved(MAXIMIZED, screen, after(0)), maximized);
        assert_eq!(normal.moved(MINIMIZED, screen, after(5_000)), None);
        normal.moved(NORMAL, screen, after(9_000));
        assert_eq!(normal.moved(MAXIMIZED, screen, after(9_010)), maximized);
        assert_eq!(normal.moved(MAXIMIZED, screen, after(9_020)), maximized);
        // Dragged to the top of the screen: back to where the drag began.
        assert_eq!(
            normal.moved(NORMAL, at(100.0), after(20_000)),
            Some(at(100.0))
        );
        for step in 0..100 {
            normal.moved(
                NORMAL,
                at(100.0 + f64::from(step)),
                after(30_000 + 16 * step as u64),
            );
        }
        assert_eq!(normal.moved(MAXIMIZED, screen, after(31_610)), maximized);
        // Moved and left there: that is its place.
        normal.moved(NORMAL, at(300.0), after(40_000));
        assert_eq!(
            normal.moved(MAXIMIZED, screen, after(45_000)),
            Some(Geometry {
                maximized: true,
                ..at(300.0)
            })
        );
    }

    #[test]
    fn editor_windows_kept_while_the_project_closes() {
        let (_dir, root) = folder();
        let workspaces = Workspaces::new(None);
        open(&workspaces, "main", &root);
        assert!(workspaces.set_part("main", "editor-main-1", focused()));
        assert!(workspaces.set_part("main", "editor-main-2", WindowPart::default()));
        // Closed by the user: gone. Closing with the project, after its state was written and forgotten: kept.
        workspaces.editor_closed("main", "editor-main-1");
        workspaces
            .write("main", None)
            .unwrap_or_else(|e| panic!("{e}"));
        workspaces.forget("main");
        workspaces.editor_closed("main", "editor-main-2");
        let state = saved(&root);
        assert_eq!(state.editors.len(), 1);
        assert!(!state.editors[0].part.focus_mode);
        // The next session opens it again, once.
        let next = Workspaces::new(None);
        open(&next, "main", &root);
        assert_eq!(open_editors(&next, "main"), 1);
        assert_eq!(open_editors(&next, "main"), 0);
    }

    /// A project folder whose last session had two editor windows.
    fn with_two_editor_windows() -> (tempfile::TempDir, Utf8PathBuf) {
        let (dir, root) = folder();
        let workspaces = Workspaces::new(None);
        open(&workspaces, "main", &root);
        for label in ["editor-main-1", "editor-main-2"] {
            assert!(workspaces.set_part("main", label, focused()));
        }
        workspaces
            .write("main", None)
            .unwrap_or_else(|e| panic!("{e}"));
        (dir, root)
    }

    fn saved(root: &Utf8Path) -> WorkspaceFile {
        Workspaces::new(None)
            .peek(root)
            .unwrap_or_else(|| panic!("no file"))
    }

    /// Cancelled, failed, or its window closed: until the project is open, its session is only read.
    #[test]
    fn a_project_that_does_not_open_keeps_its_session() {
        let (_dir, root) = with_two_editor_windows();
        let before = saved(&root);
        let workspaces = Workspaces::new(None);
        workspaces.part_of(&root);
        drop(workspaces.prepare(&root, None));
        assert!(!workspaces.set_part("main", "main", focused()));
        assert!(!workspaces.schedule("main"));
        workspaces
            .leave("main", None)
            .unwrap_or_else(|e| panic!("{e}"));
        workspaces.forget("main");
        assert_eq!(saved(&root), before);
    }

    /// Another program holds the file, or its drive is away for a moment.
    #[test]
    fn a_session_that_cannot_be_read_now_is_left_alone() {
        let (_dir, root) = folder();
        // A folder in its place cannot be read as a file.
        let file = root.join(".noesis/workspace.json");
        std::fs::create_dir_all(&file).unwrap_or_else(|e| panic!("{e}"));
        let workspaces = Workspaces::new(None);
        let notice = open(&workspaces, "main", &root);
        assert_eq!(notice, Some(not_saved()));
        assert!(!workspaces.set_part("main", "main", focused()));
        workspaces
            .write("main", None)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(file.is_dir());
        assert!(!root.join(".noesis/workspace.json.bak").exists());
    }

    #[test]
    fn editor_windows_not_open_again_yet_stay_in_the_session() {
        let (_dir, root) = with_two_editor_windows();
        let next = Workspaces::new(None);
        open(&next, "main", &root);
        for open in 0..=2 {
            next.write("main", None).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(saved(&root).editors.len(), 2, "{open} open again");
            next.next_editor("main", |_| format!("editor-main-{open}"));
        }
    }

    #[test]
    fn an_editor_window_open_again_keeps_its_tabs_before_its_page_sends_them() {
        let (_dir, root) = with_two_editor_windows();
        let next = Workspaces::new(None);
        open(&next, "main", &root);
        assert_eq!(open_editors(&next, "main"), 2);
        let window = Which::Editor("editor-main-0");
        assert!(next.moved("main", window, NORMAL, at(5.0), Instant::now()));
        next.write("main", None).unwrap_or_else(|e| panic!("{e}"));
        let editors = saved(&root).editors;
        assert_eq!(editors.len(), 2);
        assert!(editors.iter().all(|e| e.part.focus_mode));
        assert_eq!(editors[0].geometry, Some(at(5.0)));
    }

    /// The documents of the project go before the next one is open, and with them the last tabs of its editor windows.
    #[test]
    fn editor_windows_that_go_with_their_project_stay_in_its_session() {
        let (_dir, root) = with_two_editor_windows();
        let workspaces = Workspaces::new(None);
        open(&workspaces, "main", &root);
        assert_eq!(open_editors(&workspaces, "main"), 2);
        workspaces
            .leave("main", None)
            .unwrap_or_else(|e| panic!("{e}"));
        workspaces.set_part("main", "editor-main-0", WindowPart::default());
        workspaces.editor_closed("main", "editor-main-0");
        assert!(!workspaces.schedule("main"), "nothing to write");
        workspaces
            .write("main", None)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(saved(&root).editors.len(), 2);
        assert!(saved(&root).editors.iter().all(|e| e.part.focus_mode));
        // Refused, the project stays: from now on the window closed is gone.
        workspaces.stay("main");
        assert!(workspaces.schedule("main"));
        workspaces
            .write("main", None)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(saved(&root).editors.len(), 1);
    }

    /// The state of a project about to open is held only once its core opened it: until then, and if it never
    /// opens, the project before keeps its own.
    #[test]
    fn prepared_state_is_held_only_once_installed() {
        let ((_a, a), (_b, b)) = (folder(), folder());
        let workspaces = Workspaces::new(None);
        open(&workspaces, "main", &a);
        assert!(workspaces.set_part("main", "main", focused()));
        // What B shows while it opens is B's, and A's stays held.
        assert_eq!(workspaces.part_of(&b), None);
        assert_eq!(workspaces.part("main"), Some(focused()));
        // B prepared, but not opened (refused, or failed): A's state is the window's still.
        drop(workspaces.prepare(&b, None));
        assert_eq!(workspaces.part("main"), Some(focused()));
        // B opened: its own state from now on.
        open(&workspaces, "main", &b);
        assert_eq!(workspaces.part("main"), None);
        // A project without a state of its own (a single file without a data folder) leaves none of A's behind.
        let single = Workspaces::new(None);
        open(&single, "main", &a);
        open(&single, "main", &b.join("o.ttl"));
        assert!(!single.set_part("main", "main", WindowPart::default()));
        // Opened in place of itself: what it showed stays, as it was written before.
        assert!(workspaces.set_part("main", "main", focused()));
        workspaces
            .leave("main", None)
            .unwrap_or_else(|e| panic!("{e}"));
        open(&workspaces, "main", &b);
        assert_eq!(workspaces.part("main"), Some(focused()));
    }
}
