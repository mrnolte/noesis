//! Editor windows: tabs of a project window in a window `editor-<owner>-<n>` of their own
//! with the page `editor.html`, on the core of the project window. A tab dragged out of a window opens one there; a
//! tab dragged over another window of the same project shows its drop preview there and moves there when released.
//! Closing an editor window closes its tabs; closing the project window closes its editor windows.

use std::sync::mpsc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_specta::Event;

use crate::bridge::{answer_until, focus, internal, refused};
use crate::newwindow;
use crate::profile::WindowSize;
use crate::tools::{ScreenPoint, ToolTarget};
use crate::windows::Windows;
use crate::workspace::{Geometry, WindowPart};
use api::dto::{DocIdDto, ErrorDto};
use api::{ApiError, DocId};

/// The smallest size of an editor window.
const MIN_SIZE: WindowSize = WindowSize {
    width: 360.0,
    height: 240.0,
};

/// A tab that goes to another window: what it shows and in which mode (`editor` or `source`), and how its view
/// stood.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct TabTransfer {
    /// What the tab shows.
    pub target: ToolTarget,
    /// Editor or source text.
    pub mode: String,
    /// The unsaved text of a text tab, which goes with it: the text lives in the window's UI.
    pub unsaved: Option<UnsavedText>,
    /// Folding, scroll position and focused row of its view, which go with it.
    #[serde(default)]
    pub view: Option<TabView>,
}

/// How the view of a tab stood: in another window of the same project, with the keys of this session.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct TabView {
    /// Collapsed sections and groups.
    pub collapsed: Vec<String>,
    /// Expanded rows and nested annotations.
    pub expanded: Vec<String>,
    /// The scroll position.
    pub scroll_top: f64,
    /// The focused row.
    pub focus: Option<String>,
}

/// The unsaved text of a text tab and the hash of the file it was read from (`None`: the file was gone).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct UnsavedText {
    /// The text in the tab.
    pub text: String,
    /// The text of the file as last read or written.
    pub saved: String,
    /// The hash of the file as last read or written.
    pub hash: Option<String>,
}

/// How an editor window starts: its project window and the tabs to open, or what it showed last time.
#[derive(Clone, Debug, Serialize, Type)]
pub struct EditorStartup {
    /// The label of the project window.
    pub owner: String,
    /// A live transfer must be claimed and answered before the window can be shown.
    pub drop_id: Option<u64>,
    /// The tabs, the first one active.
    pub tabs: Vec<TabTransfer>,
    /// What it showed last time: groups and tabs.
    pub part: Option<WindowPart>,
}

/// A tab dragged over a window from another one: what it is and where the pointer is on the screen (logical px).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct DragOver {
    /// The title of the tab, for the picture at the pointer.
    pub title: String,
    /// Its kind (`Class`, `Ontology` …), for the badge.
    pub kind: String,
    /// The pointer on the screen.
    pub at: ScreenPoint,
}

/// To a window: a tab of another window of the project is dragged over it (`None`: no longer).
#[derive(Clone, Debug, Serialize, Type, Event)]
#[serde(transparent)]
pub struct TabDragEvent(pub Option<DragOver>);

/// To a window: a tab of another window of the project was released over it at `at` on the screen.
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct TabDropEvent {
    /// The transfer that the destination must claim and answer.
    pub id: u64,
    /// The tab.
    pub tab: TabTransfer,
    /// Where it was released.
    pub at: ScreenPoint,
}

/// Whether the destination was able to adopt the tab.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Type)]
pub enum TabDropAnswer {
    /// The destination opened the tab and retained its local text.
    Accepted,
    /// The destination has different unsaved text for the same file.
    ConflictingText,
    /// The project or the destination view is no longer available.
    Unavailable,
}

/// The project window of this window and its editor windows: the windows tabs move between.
fn group(windows: &Windows, label: &str) -> Vec<String> {
    let owner = windows.owner(label);
    let mut labels = windows.editors_of(&owner);
    labels.insert(0, owner);
    labels
}

/// Opens `tabs` of this window's project in a new editor window, at `at` on the screen if given (logical px).
#[tauri::command]
#[specta::specta]
pub async fn open_editor_window(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    tabs: Vec<TabTransfer>,
    at: Option<ScreenPoint>,
) -> Result<(), ErrorDto> {
    let closing = app.state::<crate::close::Closing>();
    let _moving = closing
        .detaching(window.label())
        .ok_or_else(|| refused(api::msg!("app-window-closing")))?;
    let owner = windows.owner(window.label());
    if tabs.is_empty() {
        return Err(refused(api::msg!("app-no-tabs")));
    }
    let drafts: Vec<_> = tabs.iter().filter_map(draft_path).collect();
    let docs: Vec<_> = tabs.iter().filter_map(shown_doc).collect();
    let label = windows.add_editor(&owner, tabs, None);
    let result = async {
        let (pending, reply) = windows
            .begin_tab_drop(window.label(), &label, drafts, docs)
            .ok_or_else(|| refused(api::msg!("app-no-destination")))?;
        let editor = build(&app, &owner, &label, None, at).await?;
        wait_for_drop(&pending, reply).await?;
        editor
            .show()
            .map_err(crate::bridge::native_for("open_editor_window"))?;
        focus(&app, &label);
        Ok(())
    }
    .await;
    if result.is_err() {
        close_all(&app, &[label]);
    }
    result
}

/// Builds the editor window `label` of last time again, which its project window `owner` has already. Restored tabs
/// have no live sender and do not participate in a transfer.
pub(crate) async fn reopen(
    app: &AppHandle,
    owner: &str,
    label: &str,
    geometry: Option<Geometry>,
) -> Result<(), ErrorDto> {
    build(app, owner, label, geometry, None)
        .await
        .map(|_| ())
        .inspect_err(|_| {
            app.state::<Windows>().remove_editor(label);
        })
}

async fn build(
    app: &AppHandle,
    owner: &str,
    label: &str,
    geometry: Option<Geometry>,
    at: Option<ScreenPoint>,
) -> Result<WebviewWindow, ErrorDto> {
    let title = app
        .get_webview_window(owner)
        .and_then(|w| w.title().ok())
        .unwrap_or_else(|| "Noesis".to_owned());
    let mut builder = newwindow::titled(app, label, "editor.html")
        .title(&title)
        .inner_size(900.0, 680.0);
    if geometry.is_none()
        && let Some(at) = at
    {
        builder = builder.position(f64::from(at.x), f64::from(at.y));
    }
    builder = crate::workspace::place(app, builder, geometry, MIN_SIZE);
    newwindow::make(builder)
        .await
        .map_err(crate::bridge::native_for("build"))
}

/// Which editor window this is and the tabs it starts with; `None` in any other window.
#[tauri::command]
#[specta::specta]
pub fn editor_startup(window: WebviewWindow, windows: State<'_, Windows>) -> Option<EditorStartup> {
    windows
        .take_editor(window.label())
        .map(|editor| EditorStartup {
            owner: editor.owner,
            drop_id: editor.drop_id,
            tabs: editor.tabs,
            part: editor.part,
        })
}

/// The other window of this window's project under the point `at` on the screen (logical px), if any: where a
/// dragged tab would go. Overlapping windows: the first found.
#[tauri::command]
#[specta::specta]
pub fn window_at(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    at: ScreenPoint,
) -> Option<String> {
    group(&windows, window.label())
        .into_iter()
        .filter(|label| label != window.label())
        .find(|label| {
            let Some(other) = app.get_webview_window(label) else {
                return false;
            };
            if !other.is_visible().unwrap_or(false) || other.is_minimized().unwrap_or(true) {
                return false;
            }
            let (Ok(position), Ok(size), Ok(scale)) = (
                other.outer_position(),
                other.outer_size(),
                other.scale_factor(),
            ) else {
                return false;
            };
            let (x, y) = (f64::from(at.x) * scale, f64::from(at.y) * scale);
            x >= f64::from(position.x)
                && y >= f64::from(position.y)
                && x < f64::from(position.x) + f64::from(size.width)
                && y < f64::from(position.y) + f64::from(size.height)
        })
}

/// A tab of this window is dragged over the window `label` of the same project (`None`: it left): `label` shows
/// the preview.
#[tauri::command]
#[specta::specta]
pub fn drag_over(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    label: String,
    over: Option<DragOver>,
) -> Result<(), ErrorDto> {
    if !group(&windows, window.label()).contains(&label) {
        return Err(internal(format!("{label} shows another project")));
    }
    TabDragEvent(over)
        .emit_to(&app, label.as_str())
        .map_err(crate::bridge::native_for("drag_over"))
}

fn draft_path(tab: &TabTransfer) -> Option<String> {
    match (&tab.target, &tab.unsaved) {
        (ToolTarget::File { path }, Some(_)) => Some(path.clone()),
        _ => None,
    }
}

fn shown_doc(tab: &TabTransfer) -> Option<DocId> {
    match &tab.target {
        ToolTarget::Ontology { doc } => Some((*doc).into()),
        _ => None,
    }
}

/// Tells the app the documents `window` shows in tabs: while a tab shows one, it stays when another program deletes its
/// file.
#[tauri::command]
#[specta::specta]
pub async fn set_shown_documents(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    docs: Vec<DocIdDto>,
) -> Result<(), ErrorDto> {
    let label = window.label().to_owned();
    windows.set_shown(&label, docs.into_iter().map(Into::into).collect());
    tauri::async_runtime::spawn_blocking(move || tell_shown(&app, &label))
        .await
        .map_err(crate::bridge::native_for("set_shown_documents"))
}

/// Whether another window of this window's project shows the document `doc` in a tab.
#[tauri::command]
#[specta::specta]
pub fn document_shown_elsewhere(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
) -> bool {
    windows
        .shown_elsewhere(window.label())
        .contains(&doc.into())
}

/// Has the core of the window `label` know which documents the windows of its project show. It may read files: call it
/// off the main thread.
fn tell_shown(app: &AppHandle, label: &str) {
    let windows = app.state::<Windows>();
    let owner = windows.owner(label);
    let Some(core) = windows.core(&owner) else {
        return;
    };
    match core.show_documents(|| windows.shown(&owner)) {
        // Closed meanwhile: the next project hears of its own tabs.
        Ok(()) | Err(ApiError::NoProject) => {}
        Err(err) => api::logging::warn!(
            "cannot let go of documents nothing shows any more",
            why = err
        ),
    }
}

/// Delivers a tab to another window and waits for its decision. Only an accepted drop allows the caller to close
/// its tab.
#[tauri::command]
#[specta::specta]
pub async fn drop_tab(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    label: String,
    tab: TabTransfer,
    at: ScreenPoint,
) -> Result<(), ErrorDto> {
    let draft = draft_path(&tab);
    let (pending, reply) = windows
        .begin_tab_drop(window.label(), &label, draft, shown_doc(&tab))
        .ok_or_else(|| refused(api::msg!("app-no-destination")))?;
    TabDropEvent {
        id: pending.id,
        tab,
        at,
    }
    .emit_to(&app, label.as_str())
    .map_err(crate::bridge::native_for("drop_tab"))?;
    wait_for_drop(&pending, reply).await?;
    focus(&app, &label);
    Ok(())
}

async fn wait_for_drop(
    pending: &crate::windows::TabDropGuard<'_>,
    reply: mpsc::Receiver<TabDropAnswer>,
) -> Result<(), ErrorDto> {
    match answer_until(pending.expires, reply).await? {
        Some(TabDropAnswer::Accepted) => Ok(()),
        Some(TabDropAnswer::ConflictingText) => Err(refused(api::msg!("app-draft-differs"))),
        Some(TabDropAnswer::Unavailable) | None => Err(refused(api::msg!("app-tab-not-taken"))),
    }
}

/// Claims a drop that is still waiting for this window and returns its remaining milliseconds.
#[tauri::command]
#[specta::specta]
pub fn claim_tab_drop(window: WebviewWindow, windows: State<'_, Windows>, id: u64) -> Option<u64> {
    windows.claim_tab_drop(window.label(), id)
}

/// Tells the origin whether this window adopted the tab; `false` if the origin no longer waited for the answer.
#[tauri::command]
#[specta::specta]
pub fn answer_tab_drop(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    id: u64,
    answer: TabDropAnswer,
) -> bool {
    windows.answer_tab_drop(window.label(), id, answer)
}

/// The window `label` was closed: an editor window is forgotten; a project window takes its editor windows with it,
/// which agreed to close with it.
pub(crate) fn closed(app: &AppHandle, label: &str) {
    let windows = app.state::<Windows>();
    if let Some(editor) = windows.remove_editor(label) {
        let app = app.clone();
        drop(tauri::async_runtime::spawn_blocking(move || {
            tell_shown(&app, &editor.owner);
        }));
        return;
    }
    close_all(app, &windows.editors_of(label));
}

/// Closes the editor windows `labels` without asking: they agreed to close with their project.
pub(crate) fn close_all(app: &AppHandle, labels: &[String]) {
    let windows = app.state::<Windows>();
    for editor in labels {
        windows.remove_editor(editor);
        if let Some(window) = app.get_webview_window(editor)
            && let Err(err) = window.destroy()
        {
            api::logging::warn!(
                "cannot close the editor window",
                why = crate::bridge::native_reason(&err),
                window = crate::windows::WindowLabel(editor)
            );
        }
    }
}
