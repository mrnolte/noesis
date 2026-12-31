use super::*;
use crate::windows::Refused;

/// Opens the project in `path` with its import closure in this window; the files load as tasks. A
/// folder makes the ontology current that was current last time. With a project open, it
/// fails with `AlreadyOpen` unless `replace` („This Window“): then that project closes first, and with
/// unsaved changes only with `discard_unsaved` (`UnsavedChanges`). `None` if another window shows the project: that
/// one comes to the front instead. `languages` are the system's (`navigator.languages`):
/// the content languages if the project's settings give none.
// Three of them are Tauri's injected state, not arguments of the page.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn open_project(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    session: State<'_, Session>,
    path: String,
    replace: bool,
    discard_unsaved: bool,
    languages: Vec<String>,
) -> Result<Option<ProjectInfo>, ErrorDto> {
    let _pages = app
        .state::<crate::close::Closing>()
        .take_pages(window.label());
    let path = Utf8PathBuf::from(path);
    let target = crate::windows::target_of(path.as_str());
    let folder = path.is_dir().then(|| target.clone());
    let label = window.label().to_owned();
    if let Some(other) = windows.showing(&target, &label) {
        focus(&app, &other);
        return Ok(None);
    }
    // Unsaved changes ask before anything changes, also the UI state kept for the window.
    if replace
        && !discard_unsaved
        && let Some(core) = windows.core(&label)
    {
        let docs = core.unsaved_documents();
        if !docs.is_empty() || windows.project_has_unsaved_text(&label) {
            return Err(ErrorDto::from(ApiError::UnsavedChanges { docs }));
        }
    }
    let opening = match windows.begin_opening(&label, &target, folder.clone()) {
        Ok(opening) => opening,
        Err(Refused::Elsewhere(other)) => {
            focus(&app, &other);
            return Ok(None);
        }
        Err(Refused::Opening) => return Err(ErrorDto::from(ApiError::AlreadyOpen)),
    };
    let workspaces = app.state::<Workspaces>();
    let had = shows_a_project(&windows, &label);
    // The project open now writes its UI state as it is; it is forgotten only once the core closed the project.
    if had {
        crate::workspace::leave(&app, &label);
    }
    let prepared = workspaces.prepare(&target, folder.and_then(|f| session.kept.get(&f)));
    let current = prepared.current.clone();
    let cache = app
        .try_state::<crate::profile::Dirs>()
        .and_then(|dirs| dirs.cache.clone());
    let mut result = if opening.given_up() {
        Err(ErrorDto::from(ApiError::Cancelled))
    } else {
        blocking("open_project", &windows, &window, move |core| {
            core.open_project(
                &path,
                &OpenOptions {
                    current,
                    replace,
                    discard_unsaved,
                    system_languages: languages,
                    // Files changed on disk are reloaded.
                    watch: true,
                    // Opening waits for no server that only confirms the cache.
                    ask_later: true,
                    cache,
                    ..OpenOptions::default()
                },
            )
        })
        .await
    };
    // The editor windows of the project before, also those opened while the core was opening this one.
    let editors = windows.editors_of(&label);
    if result.is_ok() {
        if opening.opened() {
            // The editor windows of the project before go with it; they agreed before. First, so that nothing they
            // still send is taken for the new project's.
            crate::editors::close_all(&app, &editors);
        } else {
            // Closed just as the core was done. The core may have closed it already.
            let closed = blocking("open_project", &windows, &window, |core| {
                core.close_project(&CloseOptions {
                    discard_unsaved: true,
                })
            });
            let _ = closed.await;
            result = Err(ErrorDto::from(ApiError::Cancelled));
            workspaces.forget(&label);
            crate::editors::close_all(&app, &editors);
        }
    } else {
        // Refused, the project before is still open; otherwise the core closed it on the way.
        let closed = !shows_a_project(&windows, &label);
        opening.not_opened(closed);
        match (had, closed) {
            (true, true) => {
                workspaces.forget(&label);
                crate::editors::close_all(&app, &editors);
            }
            (true, false) => crate::workspace::stay(&app, &label),
            (false, _) => {}
        }
    }
    if let Ok(info) = &result {
        if let Some(notice) = workspaces.install(&label, prepared) {
            crate::workspace::notice(&app, &label, notice);
        }
        // Where the window is now, if it moved while the project opened.
        crate::workspace::moved(&window.as_ref().window());
        // It joins the recent projects; the window is named after it.
        shell::remember(&app, &target);
        name_window(&window, &info.name);
        if let Some(core) = windows.core(&label) {
            workspaces.opened(&label, &core, info);
        }
    }
    shell::record_open(&app, "");
    result.map(Some)
}

/// Whether the core of the window `label` has a project open.
fn shows_a_project(windows: &Windows, label: &str) -> bool {
    windows
        .core(label)
        .is_some_and(|core| core.project_info().is_ok())
}

/// Closes the project of this window; with unsaved changes (also of the text of its windows) only with
/// `discard_unsaved`. Returns at once; while the project is opening, that is cancelled. Its editor windows go with
/// it: closing with `discard_unsaved` means they agreed (`request_close`).
#[tauri::command]
#[specta::specta]
pub async fn close_project(
    app: AppHandle,
    window: WebviewWindow,
    windows: State<'_, Windows>,
    discard_unsaved: bool,
) -> Result<RevisionDto, ErrorDto> {
    let label = window.label().to_owned();
    let _pages = app.state::<crate::close::Closing>().take_pages(&label);
    if !discard_unsaved && windows.project_has_unsaved_text(&label) {
        let docs = windows
            .core(&label)
            .map(|core| core.unsaved_documents())
            .unwrap_or_default();
        return Err(ErrorDto::from(ApiError::UnsavedChanges { docs }));
    }
    // Its UI state is written as it is now, while the core still knows the project; it is forgotten only once the
    // core closed it.
    crate::workspace::leave(&app, &label);
    let closed = blocking("close_project", &windows, &window, move |core| {
        core.close_project(&CloseOptions { discard_unsaved })
    })
    .await;
    let revision = match closed {
        Ok(revision) => revision,
        // The opening has not reached the core yet: it ends before it does.
        Err(err) if err.code == ErrorCode::NoProject && windows.give_up(&label) => RevisionDto(0),
        Err(err) => {
            crate::workspace::stay(&app, &label);
            return Err(err);
        }
    };
    let editors = windows.editors_of(&label);
    app.state::<Workspaces>().forget(&label);
    windows.release(&label);
    crate::editors::close_all(&app, &editors);
    shell::record_open(&app, "");
    Ok(revision)
}

/// Opens the project in `path` in a new window with a core of its own („New Window“); the window opens it
/// as it starts. If a window shows the project already, that one comes to the front. Returns the window's label.
#[tauri::command]
#[specta::specta]
pub async fn open_in_new_window(app: AppHandle, path: String) -> Result<String, ErrorDto> {
    shell::open_window(&app, path, WindowOrigin::NewWindow).await
}

/// Saves the documents `docs`; each that fails is in the report with the reason.
#[tauri::command]
#[specta::specta]
pub async fn save(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    docs: Vec<DocIdDto>,
    request: SaveRequest,
) -> Result<SaveReport, ErrorDto> {
    let docs: Vec<api::DocId> = docs.into_iter().map(Into::into).collect();
    blocking("save", &windows, &window, move |core| {
        core.save(&docs, &request)
    })
    .await
}

/// Saves every document with unsaved changes („Save All“).
#[tauri::command]
#[specta::specta]
pub async fn save_all(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    request: SaveRequest,
) -> Result<SaveReport, ErrorDto> {
    blocking("save_all", &windows, &window, move |core| {
        core.save_all(&request)
    })
    .await
}

/// „Keep Mine“ for documents whose files changed on disk: the next save overwrites the files in the versions seen.
#[tauri::command]
#[specta::specta]
pub async fn keep_mine(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    seen: Vec<api::DiskChange>,
) -> Result<(), ErrorDto> {
    blocking("keep_mine", &windows, &window, move |core| {
        core.keep_mine(&seen)
    })
    .await
}

/// „Merge“ for documents whose files changed on disk: three-way on components, mine wins conflicts. `agreed`: the text
/// the user agreed to lose, as an earlier report named it.
#[tauri::command]
#[specta::specta]
pub async fn merge_external(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    docs: Vec<DocIdDto>,
    agreed: Vec<api::MergeLoss>,
) -> Result<MergeReport, ErrorDto> {
    let docs: Vec<api::DocId> = docs.into_iter().map(Into::into).collect();
    blocking("merge_external", &windows, &window, move |core| {
        core.merge_external(&docs, &agreed)
    })
    .await
}

/// Fetches the web imports fetched at `address` anew into the cache and reloads them („Refresh“).
/// Returns the revision after it.
#[tauri::command]
#[specta::specta]
pub async fn refresh_import(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    address: String,
) -> Result<RevisionDto, ErrorDto> {
    blocking("refresh_import", &windows, &window, move |core| {
        core.refresh_import(&address).map(|report| report.revision)
    })
    .await
}

/// Reads the files of `docs` again; with `discard_unsaved` also of documents with unsaved changes
/// („Take External Changes and Discard Mine“). Returns the revision after it.
#[tauri::command]
#[specta::specta]
pub async fn reload_documents(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    docs: Vec<DocIdDto>,
    discard_unsaved: bool,
) -> Result<RevisionDto, ErrorDto> {
    let docs: Vec<api::DocId> = docs.into_iter().map(Into::into).collect();
    blocking("reload_documents", &windows, &window, move |core| {
        let options = ReloadOptions { discard_unsaved };
        core.reload_documents(&docs, &options)
            .map(|report| report.revision)
    })
    .await
}

/// The window lost the focus: auto-save if set so.
#[tauri::command]
#[specta::specta]
pub async fn focus_lost(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<(), ErrorDto> {
    blocking("focus_lost", &windows, &window, |core| {
        core.focus_lost();
        Ok(())
    })
    .await
}

/// The documents with unsaved changes, for the question before closing the project together with the text tabs.
#[tauri::command]
#[specta::specta]
pub async fn unsaved_documents(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<Vec<DocIdDto>, ErrorDto> {
    blocking("unsaved_documents", &windows, &window, |core| {
        Ok(core
            .unsaved_documents()
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

/// Whether this window shows the project in `path` already: the native side decides what the same place is.
#[tauri::command]
#[specta::specta]
pub async fn shows_project(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    path: String,
) -> Result<bool, ErrorDto> {
    blocking("shows_project", &windows, &window, move |core| {
        Ok(core.shows_project(camino::Utf8Path::new(&path)))
    })
    .await
}

/// Takes back the settings entries that followed moved files (the notification's „Undo“).
#[tauri::command]
#[specta::specta]
pub async fn undo_followed(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    token: u64,
) -> Result<(), ErrorDto> {
    blocking("undo_followed", &windows, &window, move |core| {
        core.undo_followed(token)
    })
    .await
}

/// The open project as it is now: documents come and go when files change on disk.
#[tauri::command]
#[specta::specta]
pub async fn project_info(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<ProjectInfo, ErrorDto> {
    blocking("project_info", &windows, &window, Core::project_info).await
}

/// Names the project of this window: `name` goes to its `.noesis/settings.toml`; `None`
/// or empty gives the folder's name back. Returns the display name; the windows hear `ProjectRenamed`.
#[tauri::command]
#[specta::specta]
pub async fn rename_project(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    name: Option<String>,
) -> Result<String, ErrorDto> {
    blocking("rename_project", &windows, &window, move |core| {
        core.rename_project(name.as_deref())
    })
    .await
}

/// Every option of the settings.
#[tauri::command]
#[specta::specta]
pub fn settings_schema() -> Vec<api::SettingSpecDto> {
    api::settings_schema()
}

/// The pages of the settings, each with its options.
#[tauri::command]
#[specta::specta]
pub fn settings_pages() -> Vec<api::SettingsPageDto> {
    api::settings_pages()
}

/// What setting the option `key` to `value` would come to: the value as the settings then give it, or what does not
/// fit, for every entry.
#[tauri::command]
#[specta::specta]
pub fn check_setting(key: String, value: api::SettingValueDto) -> api::SettingCheckDto {
    api::check_setting(&key, value)
}

/// What the settings files of the user and of the project of this window say.
#[tauri::command]
#[specta::specta]
pub async fn settings_state(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<api::SettingsStateDto, ErrorDto> {
    blocking("settings_state", &windows, &window, |core| {
        Ok(core.settings_state())
    })
    .await
}

/// Changes options of the user's and the project's settings and removes the entries `unsuppress` of the project's
/// suppressions, all or, if one is not valid, none; `project` is the folder of the project they were shown for. Every
/// window and core follows.
#[tauri::command]
#[specta::specta]
pub async fn change_settings(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    project: Option<String>,
    changes: Vec<api::SettingChangeDto>,
    unsuppress: Vec<api::SuppressionDto>,
) -> Result<AppliedDto, ErrorDto> {
    blocking("change_settings", &windows, &window, move |core| {
        let project = project.as_deref().map(camino::Utf8Path::new);
        core.change_settings(project, changes, &unsuppress)
    })
    .await
}
