//! Tool windows in windows of their own (mode „Window“): a window `tool-<owner>-<n>` with
//! the page `tool.html`, on the core of its project window. Clicks in it open tabs in the project window, the
//! project window tells it which target its active tab shows, and changes from its ⋮ menu go back to the project
//! window, which owns the layout. × in such a window docks the tool window again.

use api::dto::{DocIdDto, ErrorDto};
use api::view::EntityKindDto;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_specta::Event;

use crate::bridge::{answer_until, focus, internal, refused};
use crate::newwindow;
use crate::windows::{ToolOpening, ToolStart, Windows};

/// What a click in a tool window opens in its project window, and what the active tab of the project window shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum ToolTarget {
    /// An entity tab.
    Entity {
        /// The IRI.
        iri: String,
        /// The name for the tab title.
        name: String,
        /// The kind for the tab badge.
        kind: EntityKindDto,
    },
    /// An ontology tab.
    Ontology {
        /// The document.
        doc: DocIdDto,
    },
    /// A text tab.
    File {
        /// The file: relative to the project folder with `/`, or absolute outside it.
        path: String,
    },
}

/// A change from the ⋮ menu of a tool window in its own window, for the layout of its project window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum ToolChange {
    /// „View Mode“, e.g. `pinned`.
    Mode {
        /// The mode.
        mode: String,
    },
    /// „Move To“, e.g. `lt`.
    Slot {
        /// The slot.
        slot: String,
    },
    /// „Hide“.
    Hide,
    /// × of the window: back to its slot, docked pinned.
    Dock,
}

/// A point on the screen in logical px.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ScreenPoint {
    /// From the left.
    pub x: i32,
    /// From the top.
    pub y: i32,
}

/// How a tool window in its own window starts: which one, of which project window.
#[derive(Clone, Debug, Serialize, Type)]
pub struct ToolStartup {
    /// The tool window, e.g. `entities`.
    pub id: String,
    /// Its slot in the project window.
    pub slot: String,
    /// The label of the project window.
    pub owner: String,
    /// What the active tab of the project window shows; later changes come as [`ActiveTargetEvent`].
    pub active: Option<ToolTarget>,
}

/// A place in the latest source text, identified by its diagnostic.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct SourceText {
    /// The diagnostic.
    pub id: String,
    /// Index among related places, absent for the primary place.
    pub related: Option<usize>,
}

/// A problem to show in a view or its source.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct Reveal {
    /// The view to open.
    pub view: api::view::ViewRef,
    /// The item in the view.
    pub anchor: Option<api::Anchor>,
    /// Diagnostics for the popup.
    pub ids: Vec<String>,
    /// Fallback file for an entity outside the view.
    pub file: Option<String>,
    /// The place in the source when no item stands for it.
    pub text: Option<SourceText>,
}

/// What a detached tool asks the project window to show.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum ToolOpen {
    /// Open a tab.
    Tab {
        /// The item or file.
        target: ToolTarget,
        /// One-based line for a text file.
        line: Option<usize>,
    },
    /// Open a diagnostic at its place.
    Problem {
        /// The place and its popup.
        reveal: Reveal,
    },
}

/// To a project window: open `target`, chosen in one of its tool windows.
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct ToolOpenEvent {
    /// The root of the project the tool window showed: the numbers of the ontologies in `target` are its own. The
    /// project window may show another one by now.
    pub project: String,
    /// What to open.
    pub target: ToolOpen,
}

/// To a project window: `target` was selected in one of its tool windows; its preview tab shows it.
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct ToolSelectEvent {
    /// The root of the project the tool window showed, as in [`ToolOpenEvent`].
    pub project: String,
    /// What was selected.
    pub target: ToolTarget,
}

/// To a project window: change the layout of tool window `id` (from its own window).
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct ToolChangeEvent {
    /// The tool window.
    pub id: String,
    /// The change.
    pub change: ToolChange,
}

/// To a tool window: the active tab of its project window shows `target` (none: no tab, or another kind of tab).
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct ActiveTargetEvent {
    /// What the tab shows.
    pub target: Option<ToolTarget>,
}

/// What an editor leads to in the list of a tool window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum Goal {
    /// The first of the problems it lists.
    Problems {
        /// Their ids.
        ids: Vec<String>,
    },
    /// Exactly these problems, as counted in an editor, until the user ends the filter.
    Counted {
        /// Their ids.
        ids: Vec<String>,
        /// The name of what the editor shows.
        title: String,
    },
    /// An entity.
    Entity {
        /// Its IRI.
        iri: String,
    },
    /// The file of an ontology.
    Document {
        /// The document.
        doc: DocIdDto,
    },
    /// Another file.
    File {
        /// Its absolute path.
        path: String,
    },
}

impl Goal {
    /// The tool window whose list has it.
    pub(crate) fn tool(&self) -> &'static str {
        match self {
            Goal::Problems { .. } | Goal::Counted { .. } => "problems",
            Goal::Entity { .. } => "entities",
            Goal::Document { .. } | Goal::File { .. } => "project",
        }
    }
}

/// A [`Goal`] in the project it is of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ToolGoal {
    /// The root of the project: a window that shows another one by now leads nowhere.
    pub project: String,
    /// What to go to.
    pub goal: Goal,
}

/// To a tool window: there is a [`ToolGoal`] to take ([`take_tool_goal`]).
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct ToolGoalEvent;

/// To a project window: one of its editor windows leads to `asked` in a list of the project window.
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct SelectInListEvent {
    /// What to go to.
    pub asked: ToolGoal,
}

/// Opens tool window `id` of this project window in a window of its own, or brings that window to the front; `at`
/// places it on the screen (logical px; dragged out of the project window), else it opens where it was
/// last time. Answers once its page shows the tool, or with an error and no window left; also without an error if this
/// project window closed it meanwhile.
#[tauri::command]
#[specta::specta]
pub async fn open_tool_window(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    id: String,
    title: String,
    slot: String,
    at: Option<ScreenPoint>,
) -> Result<(), ErrorDto> {
    let (label, expires, reply) = match windows.open_tool(window.label(), &id, &slot) {
        ToolOpening::Open(label) => {
            focus(&app, &label);
            return Ok(());
        }
        ToolOpening::Starting => return Ok(()),
        ToolOpening::New {
            label,
            expires,
            reply,
        } => (label, expires, reply),
    };
    let started = match build(&app, &label, window.label(), &id, &title, at).await {
        Ok(()) => answer_until(expires, reply).await,
        Err(err) => Err(crate::bridge::native_for("open_tool_window")(err)),
    };
    let result = match started {
        Ok(Some(ToolStart::Ready)) => return Ok(()),
        Ok(Some(ToolStart::Closed)) => Ok(()),
        Ok(None) => Err(refused(api::msg!("app-window-not-started"))),
        Err(err) => Err(err),
    };
    // Also when it was closed: its window may have been built only after that.
    windows.remove_tool(&label);
    destroy(&app, &label);
    result
}

async fn build(
    app: &AppHandle,
    label: &str,
    owner: &str,
    id: &str,
    title: &str,
    at: Option<ScreenPoint>,
) -> tauri::Result<()> {
    let mut builder = newwindow::titled(app, label, "tool.html")
        .title(title)
        .inner_size(360.0, 560.0);
    let geometry = match at {
        Some(at) => {
            builder = builder.position(f64::from(at.x), f64::from(at.y));
            None
        }
        None => app
            .state::<crate::workspace::Workspaces>()
            .tool_geometry(owner, id),
    };
    builder = crate::workspace::place(
        app,
        builder,
        geometry,
        crate::profile::WindowSize {
            width: 220.0,
            height: 200.0,
        },
    );
    newwindow::make(builder).await.map(drop)
}

/// Closes the window `label` if it is there.
fn destroy(app: &AppHandle, label: &str) {
    if let Some(window) = app.get_webview_window(label)
        && let Err(err) = window.destroy()
    {
        api::logging::warn!(
            "cannot close the tool window",
            why = crate::bridge::native_reason(&err),
            window = crate::windows::WindowLabel(label)
        );
    }
}

/// Closes the window of tool window `id` of this project window: it docked again or was hidden there. No event
/// goes back, the project window knows.
#[tauri::command]
#[specta::specta]
pub async fn close_tool_window(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    id: String,
) -> Result<(), ErrorDto> {
    if let Some(label) = windows.close_tool(window.label(), &id)
        && let Some(tool) = app.get_webview_window(&label)
    {
        tool.destroy()
            .map_err(crate::bridge::native_for("close_tool_window"))?;
    }
    Ok(())
}

/// Which tool window this window shows; `None` in any other window.
#[tauri::command]
#[specta::specta]
pub fn tool_startup(window: WebviewWindow, windows: State<'_, Windows>) -> Option<ToolStartup> {
    windows.tool(window.label()).map(|tool| ToolStartup {
        id: tool.id,
        slot: tool.slot,
        active: windows.active(&tool.owner),
        owner: tool.owner,
    })
}

/// A click in this tool window, which shows `project`: its project window opens `target` and comes to the front.
#[tauri::command]
#[specta::specta]
pub fn open_from_tool(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    project: String,
    target: ToolOpen,
) -> Result<(), ErrorDto> {
    let tool = windows
        .tool(window.label())
        .ok_or_else(|| internal(format!("{} is no tool window", window.label())))?;
    ToolOpenEvent { project, target }
        .emit_to(&app, tool.owner.as_str())
        .map_err(crate::bridge::native_for("open_from_tool"))?;
    focus(&app, &tool.owner);
    Ok(())
}

/// A selection in this tool window, which shows `project`: its project window's preview tab shows `target`; the focus
/// stays here.
#[tauri::command]
#[specta::specta]
pub fn select_from_tool(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    project: String,
    target: ToolTarget,
) -> Result<(), ErrorDto> {
    let tool = windows
        .tool(window.label())
        .ok_or_else(|| internal(format!("{} is no tool window", window.label())))?;
    ToolSelectEvent { project, target }
        .emit_to(&app, tool.owner.as_str())
        .map_err(crate::bridge::native_for("select_from_tool"))
}

/// The ⋮ menu of this tool window: the change goes to the layout of its project window.
#[tauri::command]
#[specta::specta]
pub fn change_tool(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    change: ToolChange,
) -> Result<(), ErrorDto> {
    let tool = windows
        .tool(window.label())
        .ok_or_else(|| internal(format!("{} is no tool window", window.label())))?;
    ToolChangeEvent {
        id: tool.id,
        change,
    }
    .emit_to(&app, tool.owner.as_str())
    .map_err(crate::bridge::native_for("change_tool"))
}

/// The active tab of this project window shows `target`: its tool windows in own windows mark it, also those that
/// start later.
#[tauri::command]
#[specta::specta]
pub fn set_active_target(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    target: Option<ToolTarget>,
) -> Result<(), ErrorDto> {
    // Kept first: a tool window that starts now reads it or hears the event.
    windows.set_active(window.label(), target.clone());
    for label in windows.tools_of(window.label()) {
        ActiveTargetEvent {
            target: target.clone(),
        }
        .emit_to(&app, label.as_str())
        .map_err(crate::bridge::native_for("set_active_target"))?;
    }
    Ok(())
}

/// The tool window that lists `goal`, in a window of its own of this project window, goes to it, also one that still
/// starts.
#[tauri::command]
#[specta::specta]
pub fn set_tool_goal(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    goal: ToolGoal,
) -> Result<(), ErrorDto> {
    let id = goal.goal.tool();
    // Kept first: a window that starts now takes it or hears the event.
    windows.set_goal(window.label(), goal);
    for label in windows.tools_of(window.label()) {
        if windows.tool(&label).is_some_and(|tool| tool.id == id) {
            ToolGoalEvent
                .emit_to(&app, label.as_str())
                .map_err(crate::bridge::native_for("set_tool_goal"))?;
        }
    }
    Ok(())
}

/// What the tool window `tool` goes to next, once: asked by that window, or by its project window after it did not
/// start.
#[tauri::command]
#[specta::specta]
pub fn take_tool_goal(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    tool: String,
) -> Option<ToolGoal> {
    match windows.tool(window.label()) {
        Some(own) if own.id == tool => windows.take_goal(&own.owner, &tool),
        Some(_) => None,
        None => windows.take_goal(window.label(), &tool),
    }
}

/// The project window of this editor window selects `goal` in its list and comes to the front.
#[tauri::command]
#[specta::specta]
pub fn select_in_project_window(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    goal: ToolGoal,
) -> Result<(), ErrorDto> {
    let owner = windows.owner(window.label());
    // Before the event: the list may come to the front in a window of its own.
    focus(&app, &owner);
    SelectInListEvent { asked: goal }
        .emit_to(&app, owner.as_str())
        .map_err(crate::bridge::native_for("select_in_project_window"))
}

/// The window `label` was closed. A tool window closed by its × (not by its project window) docks there again; one
/// that was still starting has the failed opening say so. A project window takes its tool windows with it.
pub(crate) fn closed(app: &AppHandle, label: &str) {
    let windows = app.state::<Windows>();
    if let Some((tool, shown)) = windows.remove_tool(label) {
        if !shown {
            return;
        }
        let docked = ToolChangeEvent {
            id: tool.id,
            change: ToolChange::Dock,
        };
        if let Err(err) = docked.emit_to(app, tool.owner.as_str()) {
            api::logging::debug!(
                "the project window of the tool window is gone",
                why = crate::bridge::native_reason(&err)
            );
        }
        return;
    }
    for tool in windows.tools_of(label) {
        windows.remove_tool(&tool);
        destroy(app, &tool);
    }
}
