//! The UI state of each project: what every window of a project
//! shows, where the windows are, the current ontology and the answers about rewriting. The app holds it per
//! project window while the project is open; every window sends its part ([`WindowPart`]), the app adds where the
//! windows are and writes it debounced (1 s) and when the project closes, atomically, to `.noesis/workspace.json`
//! (a single file: in the app's data folder). Read tolerantly: unknown fields are ignored, missing ones take their
//! default, an entry that does not fit (a tab, a group, a window) drops alone; a file that does not read at all is
//! set aside as `.bak` and the window layout starts anew („Window Layout Was Reset“).

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use api::dto::ErrorDto;
use api::paths::FileKey;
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

/// The message when the file did not read and the layout starts anew.
pub const RESET: &str = "Window Layout Was Reset";

/// The message when the file cannot be written (a read-only project folder), once per project.
pub const NOT_SAVED: &str = "Cannot Save the Window Layout";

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
    /// `editor` or `source`.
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
    /// The severities shown (`Error`, `Warning`, `WeakWarning`, `Info`); empty: all.
    pub severities: Vec<String>,
    /// Only the problems of the tabs in the foreground.
    pub foreground: bool,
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

/// What a window gets when its page starts: its part, and a message for the status bar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Type)]
pub struct WorkspaceStartup {
    /// What the window showed last time; `None` the first time.
    pub part: Option<WindowPart>,
    /// „Window Layout Was Reset“ after a file that did not read.
    pub notice: Option<String>,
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
    /// What is saved, as read or last sent.
    state: WorkspaceFile,
    /// The editor windows open now, by label: their parts and geometry.
    editors: BTreeMap<String, SavedWindow>,
    /// The editor windows to open again, taken once after the project window restored its own.
    restore: Vec<SavedWindow>,
    /// A write is scheduled.
    pending: bool,
    /// Writing failed once and said so.
    warned: bool,
    /// „Window Layout Was Reset“, for the page, once.
    notice: Option<String>,
}

/// The state of a project about to open in a window, held only once the core opened the project.
pub struct Prepared(Next);

enum Next {
    /// The window holds the state of that project already.
    Keep,
    /// The state read for it.
    Read(Box<Held>),
    /// It has none (a single file without a data folder).
    None,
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

    /// Reads the file of `target` without holding it, for where its project window opens; `None` without one or if
    /// it does not read.
    pub fn peek(&self, target: &Utf8Path) -> Option<WorkspaceFile> {
        let file = self.file(target)?;
        let text = api::workspace::read_workspace(&file).ok()??;
        parse(&text)
    }

    /// Holds the state of the project opened from `target` in the window `label`, which shows none yet.
    pub fn load(&self, label: &str, target: &Utf8Path) {
        let (prepared, _) = self.prepare(label, target, None);
        self.install(label, prepared);
    }

    /// What the window `label` shows while it opens the project in `target`: its state, held from now on unless the
    /// window holds the one of another project.
    pub fn startup_of(&self, label: &str, target: &Utf8Path) -> WorkspaceStartup {
        let file = self.file(target);
        let replaces = self
            .lock()
            .get(label)
            .is_some_and(|held| Some(&held.file) != file.as_ref());
        if replaces {
            let part = self.peek(target).map(|state| state.main.part);
            return WorkspaceStartup {
                part: part.filter(|part| *part != WindowPart::default()),
                notice: None,
            };
        }
        self.load(label, target);
        self.startup(label, label)
    }

    /// Reads the state of the project the window `label` is to open from `target`, without holding it yet
    /// ([`Workspaces::install`]), and the current ontology to open it with: the one kept for it, else `kept` from the
    /// store of earlier versions, taken over once. The state the window holds for that file already stays. A file
    /// that does not read is set aside and the state starts anew with a message.
    pub fn prepare(
        &self,
        label: &str,
        target: &Utf8Path,
        kept: Option<CurrentOntology>,
    ) -> (Prepared, Option<CurrentOntology>) {
        let Some(file) = self.file(target) else {
            return (Prepared(Next::None), None);
        };
        if let Some(held) = self.lock().get_mut(label)
            && held.file == file
        {
            if held.state.current.is_none() {
                held.state.current = kept;
            }
            return (Prepared(Next::Keep), held.state.current.clone());
        }
        let (mut state, notice) = match api::workspace::read_workspace(&file) {
            Ok(None) => (WorkspaceFile::default(), None),
            Ok(Some(text)) => match parse(&text) {
                Some(state) => (state, None),
                None => {
                    if let Err(err) = api::workspace::set_aside(&file) {
                        tracing::warn!(%err, "cannot set the window layout aside");
                    }
                    (WorkspaceFile::default(), Some(RESET.to_owned()))
                }
            },
            Err(err) => {
                tracing::warn!(%err, "cannot read the window layout");
                (WorkspaceFile::default(), None)
            }
        };
        if state.current.is_none() {
            state.current = kept;
        }
        let current = state.current.clone();
        let restore = state.editors.clone();
        let held = Held {
            file,
            state,
            editors: BTreeMap::new(),
            restore,
            pending: false,
            warned: false,
            notice,
        };
        (Prepared(Next::Read(Box::new(held))), current)
    }

    /// Holds the state `prepared` for the window `label`: the core opened its project. The state held before for
    /// another project is forgotten, also when the new one has none.
    pub fn install(&self, label: &str, prepared: Prepared) {
        match prepared.0 {
            Next::Keep => {}
            Next::Read(held) => {
                self.lock().insert(label.to_owned(), *held);
            }
            Next::None => {
                self.lock().remove(label);
            }
        }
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

    /// What the window `label` (of the project window `owner`) gets when its page starts. An editor window gets its
    /// part from its startup instead.
    pub fn startup(&self, owner: &str, label: &str) -> WorkspaceStartup {
        let mut held = self.lock();
        let Some(held) = held.get_mut(owner) else {
            return WorkspaceStartup::default();
        };
        if owner != label {
            return WorkspaceStartup::default();
        }
        let part = held.state.main.part.clone();
        WorkspaceStartup {
            part: (part != WindowPart::default()).then_some(part),
            notice: held.notice.take(),
        }
    }

    /// The editor windows of `owner` to open again with their parts and geometry, once.
    pub fn take_editors(&self, owner: &str) -> Vec<SavedWindow> {
        self.lock()
            .get_mut(owner)
            .map(|h| std::mem::take(&mut h.restore))
            .unwrap_or_default()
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

    /// The window `label` of `owner` (a tool window: `tool` is its id) moved or changed its size; `true` if it
    /// belongs to a held project.
    pub fn set_geometry(
        &self,
        owner: &str,
        label: &str,
        tool: Option<&str>,
        geometry: Geometry,
    ) -> bool {
        let mut held = self.lock();
        let Some(held) = held.get_mut(owner) else {
            return false;
        };
        match tool {
            Some(id) => {
                held.state.tools.insert(id.to_owned(), geometry);
            }
            None if owner == label => held.state.main.geometry = Some(geometry),
            None => held.editors.entry(label.to_owned()).or_default().geometry = Some(geometry),
        }
        true
    }

    /// Where the window `label` of `owner` is, as kept.
    pub fn geometry(&self, owner: &str, label: &str) -> Option<Geometry> {
        let held = self.lock();
        let held = held.get(owner)?;
        if owner == label {
            held.state.main.geometry
        } else {
            held.editors.get(label).and_then(|e| e.geometry)
        }
    }

    /// The editor window `label` of `owner` was closed by the user: it is not opened again. Editor windows that close
    /// with their project close after its state was written and forgotten, so they stay in it.
    pub fn editor_closed(&self, owner: &str, label: &str) {
        if let Some(held) = self.lock().get_mut(owner) {
            held.editors.remove(label);
        }
    }

    /// Asks for a write; `true` if one is to be scheduled now (none was).
    pub fn schedule(&self, owner: &str) -> bool {
        let mut held = self.lock();
        match held.get_mut(owner) {
            Some(held) if !held.pending => {
                held.pending = true;
                true
            }
            _ => false,
        }
    }

    /// Writes the state of the project of window `owner` now, with the current ontology and the answers about
    /// rewriting from `core`. `Err` with the message for the status bar if it failed for the first time.
    pub fn write(&self, owner: &str, core: Option<&Core>) -> Result<(), String> {
        let snapshot = {
            let mut held = self.lock();
            let Some(held) = held.get_mut(owner) else {
                return Ok(());
            };
            held.pending = false;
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
            held.state.version = VERSION;
            held.state.editors = held.editors.values().cloned().collect();
            (held.file.clone(), held.state.clone())
        };
        let (file, state) = snapshot;
        let text = serde_json::to_string_pretty(&state).map_err(|e| e.to_string())?;
        match api::workspace::write_workspace(&file, &text) {
            Ok(()) => Ok(()),
            Err(err) => {
                tracing::warn!(%err, "cannot save the window layout");
                let mut held = self.lock();
                match held.get_mut(owner) {
                    Some(held) if !held.warned => {
                        held.warned = true;
                        Err(NOT_SAVED.to_owned())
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

/// To a project window: a message about its window layout for the status bar („Cannot Save the Window Layout“).
#[derive(Clone, Debug, Serialize, Type, Event)]
#[serde(transparent)]
pub struct WorkspaceNoticeEvent(pub String);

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
        tracing::warn!(%err, "cannot schedule saving the window layout");
    }
}

/// Writes the state of the project of window `owner` now; a first failure goes to its status bar.
pub(crate) fn save_now(app: &AppHandle, owner: &str) {
    let core = app.state::<Windows>().core(owner);
    if let Err(message) = app.state::<Workspaces>().write(owner, core.as_ref())
        && let Err(err) = WorkspaceNoticeEvent(message).emit_to(app, owner)
    {
        tracing::debug!(%err, "the project window is gone");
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

/// The geometry to keep for a window that shows as `shown`, was kept at `before` and is at `now` (asked only when
/// needed). Maximized, it keeps the place it has when not maximized; minimized, nothing changes: the system reports a
/// place off the screen and the size of a title bar.
pub fn kept(
    shown: Shown,
    before: Option<Geometry>,
    now: impl FnOnce() -> Option<Geometry>,
) -> Option<Geometry> {
    match (shown, before) {
        (
            Shown {
                minimized: true, ..
            },
            _,
        ) => None,
        (
            Shown {
                maximized: true, ..
            },
            Some(before),
        ) => Some(Geometry {
            maximized: true,
            ..before
        }),
        (Shown { maximized, .. }, _) => now().map(|now| Geometry { maximized, ..now }),
    }
}

/// The window `window` moved or changed its size: kept for its project, written soon (see [`kept`]).
pub(crate) fn moved(window: &tauri::Window) {
    let app = window.app_handle();
    let windows = app.state::<Windows>();
    let label = window.label();
    let tool = windows.tool(label);
    let owner = tool
        .as_ref()
        .map_or_else(|| windows.owner(label), |t| t.owner.clone());
    let is_project = owner == label && windows.core(label).is_some();
    if tool.is_none() && !is_project && !label.starts_with(EDITOR_PREFIX) {
        return;
    }
    let workspaces = app.state::<Workspaces>();
    let before = match &tool {
        Some(t) => workspaces.tool_geometry(&owner, &t.id),
        None => workspaces.geometry(&owner, label),
    };
    let shown = Shown {
        minimized: window.is_minimized().unwrap_or(false),
        maximized: window.is_maximized().unwrap_or(false),
    };
    let Some(geometry) = kept(shown, before, || {
        let (Ok(position), Ok(size), Ok(scale)) = (
            window.outer_position(),
            window.inner_size(),
            window.scale_factor(),
        ) else {
            return None;
        };
        Some(Geometry {
            x: f64::from(position.x) / scale,
            y: f64::from(position.y) / scale,
            width: f64::from(size.width) / scale,
            height: f64::from(size.height) / scale,
            maximized: false,
        })
    }) else {
        return;
    };
    if workspaces.set_geometry(
        &owner,
        label,
        tool.as_ref().map(|t| t.id.as_str()),
        geometry,
    ) {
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

/// What this window showed last time, and a message for its status bar. A project window passes the
/// project it opens (`path`): its state is read then, before the project opens, so the layout stands at once. While
/// the window holds the state of another project, which the new one replaces, that one stays held until the new one
/// is open.
#[tauri::command]
#[specta::specta]
pub fn workspace_state(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    workspaces: State<'_, Workspaces>,
    path: Option<String>,
) -> WorkspaceStartup {
    let label = window.label();
    let owner = windows.owner(label);
    if owner == label
        && let Some(path) = path
    {
        let target = api::absolute_path(Utf8Path::new(&path)).unwrap_or_else(|_| path.into());
        return workspaces.startup_of(label, &target);
    }
    workspaces.startup(&owner, label)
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
/// with what it showed.
#[tauri::command]
#[specta::specta]
pub async fn restore_windows(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    workspaces: State<'_, Workspaces>,
) -> Result<(), ErrorDto> {
    let owner = window.label().to_owned();
    for saved in workspaces.take_editors(&owner) {
        crate::editors::restore(&app, &windows, &owner, saved.part, saved.geometry)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        let file = root.join(".noesis/workspace.json");
        std::fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        for broken in ["{ not json", "[1, 2]", "{\"version\": 7, \"main\": {}}"] {
            std::fs::write(&file, broken).unwrap_or_else(|e| panic!("{e}"));
            let workspaces = Workspaces::new(None);
            workspaces.load("main", &root);
            // The default for everything, a message once, the file set aside.
            let startup = workspaces.startup("main", "main");
            assert_eq!(startup.part, None, "{broken}");
            assert_eq!(startup.notice.as_deref(), Some(RESET));
            assert_eq!(workspaces.startup("main", "main").notice, None, "once");
            assert!(!file.exists());
            assert_eq!(
                std::fs::read_to_string(root.join(".noesis/workspace.json.bak"))
                    .unwrap_or_else(|e| panic!("{e}")),
                broken
            );
        }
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
        let normal = Geometry {
            x: 100.0,
            y: 80.0,
            width: 1200.0,
            height: 700.0,
            maximized: false,
        };
        let title_bar = Geometry {
            x: -21333.3,
            y: -21333.3,
            width: 143.0,
            height: 17.0,
            maximized: false,
        };
        let shown = |minimized, maximized| Shown {
            minimized,
            maximized,
        };
        assert_eq!(
            kept(shown(true, false), Some(normal), || Some(title_bar)),
            None
        );
        assert_eq!(
            kept(shown(true, true), Some(normal), || Some(title_bar)),
            None
        );
        assert_eq!(
            kept(shown(false, true), Some(normal), || Some(title_bar)),
            Some(Geometry {
                maximized: true,
                ..normal
            })
        );
        assert_eq!(
            kept(shown(false, false), None, || Some(normal)),
            Some(normal)
        );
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

    #[test]
    fn editor_windows_kept_while_the_project_closes() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        let workspaces = Workspaces::new(None);
        workspaces.load("main", &root);
        assert!(workspaces.set_part(
            "main",
            "editor-main-1",
            WindowPart {
                focus_mode: true,
                ..WindowPart::default()
            }
        ));
        assert!(workspaces.set_part("main", "editor-main-2", WindowPart::default()));
        // Closed by the user: gone. Closing with the project, after its state was written and forgotten: kept.
        workspaces.editor_closed("main", "editor-main-1");
        workspaces
            .write("main", None)
            .unwrap_or_else(|e| panic!("{e}"));
        workspaces.forget("main");
        workspaces.editor_closed("main", "editor-main-2");
        let text = std::fs::read_to_string(root.join(".noesis/workspace.json"))
            .unwrap_or_else(|e| panic!("{e}"));
        let state = parse(&text).unwrap_or_else(|| panic!("reads"));
        assert_eq!(state.editors.len(), 1);
        assert!(!state.editors[0].part.focus_mode);
        // The next session opens it again, once.
        let next = Workspaces::new(None);
        next.load("main", &root);
        assert_eq!(next.take_editors("main").len(), 1);
        assert!(next.take_editors("main").is_empty());
    }

    /// The state of a project about to open is held only once its core opened it: until then, and if it never
    /// opens, the project before keeps its own.
    #[test]
    fn prepared_state_is_held_only_once_installed() {
        let dirs =
            [tempfile::tempdir(), tempfile::tempdir()].map(|d| d.unwrap_or_else(|e| panic!("{e}")));
        let [a, b] = [&dirs[0], &dirs[1]].map(|d| {
            Utf8PathBuf::from_path_buf(d.path().to_owned())
                .unwrap_or_else(|p| panic!("{}", p.display()))
        });
        let workspaces = Workspaces::new(None);
        workspaces.load("main", &a);
        let focus = WindowPart {
            focus_mode: true,
            ..WindowPart::default()
        };
        assert!(workspaces.set_part("main", "main", focus.clone()));
        // What B shows while it opens is B's, and A's stays held.
        assert_eq!(workspaces.startup_of("main", &b).part, None);
        assert_eq!(workspaces.startup("main", "main").part, Some(focus.clone()));
        // B prepared, but not opened (refused, or failed): A's state is the window's still.
        let (prepared, _) = workspaces.prepare("main", &b, None);
        drop(prepared);
        assert_eq!(workspaces.startup("main", "main").part, Some(focus.clone()));
        // B opened: its own state from now on.
        let (prepared, _) = workspaces.prepare("main", &b, None);
        workspaces.install("main", prepared);
        assert_eq!(workspaces.startup("main", "main").part, None);
        // A project without a state of its own (a single file without a data folder) leaves none of A's behind.
        let single = Workspaces::new(None);
        single.load("main", &a);
        let file = b.join("o.ttl");
        let (prepared, _) = single.prepare("main", &file, None);
        single.install("main", prepared);
        assert!(!single.set_part("main", "main", WindowPart::default()));
        // Prepared again for the project it holds: what it holds stays.
        assert!(workspaces.set_part("main", "main", focus.clone()));
        let (prepared, _) = workspaces.prepare("main", &b, None);
        workspaces.install("main", prepared);
        assert_eq!(workspaces.startup("main", "main").part, Some(focus));
    }
}
