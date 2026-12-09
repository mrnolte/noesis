use super::*;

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
    let path = Utf8PathBuf::from(path);
    let target = api::absolute_path(&path).unwrap_or_else(|_| path.clone());
    let folder = folder_of(&path, &target);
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
    if let Err(other) = windows.reserve(&label, &target, folder) {
        focus(&app, &other);
        return Ok(None);
    }
    let workspaces = app.state::<Workspaces>();
    let had = shows_a_project(&windows, &label);
    // The project open now writes its UI state as it is; it is forgotten only once the core closed the project.
    if had {
        crate::workspace::save_now(&app, &label);
    }
    let (prepared, current) = workspaces.prepare(
        &label,
        &target,
        folder_of(&path, &target).and_then(|f| session.kept.get(&f)),
    );
    let result = blocking(&windows, &window, move |core| {
        core.open_project(
            &path,
            &OpenOptions {
                current,
                replace,
                discard_unsaved,
                system_languages: languages,
                // Files changed on disk are reloaded.
                watch: true,
                ..OpenOptions::default()
            },
        )
    })
    .await;
    // The editor windows of the project before, also those opened while the core was opening this one.
    let editors = windows.editors_of(&label);
    match &result {
        Ok(info) => {
            windows.opened(&label);
            workspaces.install(&label, prepared);
            // The editor windows of the project before go with it; they agreed before.
            crate::editors::close_all(&app, &editors);
            // It joins the recent projects; the window is named after it.
            shell::remember(&app, &target);
            name_window(&window, &info.name);
            if let Some(core) = windows.core(&label) {
                workspaces.opened(&label, &core, info);
            }
            shell::record_open(&app, "");
        }
        Err(_) => {
            // Refused, the project before is still open; otherwise the core closed it on the way.
            let closed = !shows_a_project(&windows, &label);
            windows.not_opened(&label, closed);
            if closed && had {
                workspaces.forget(&label);
                crate::editors::close_all(&app, &editors);
            }
            shell::record_open(&app, "");
        }
    }
    result.map(Some)
}

/// Whether the core of the window `label` has a project open.
fn shows_a_project(windows: &Windows, label: &str) -> bool {
    windows
        .core(label)
        .is_some_and(|core| core.project_info().is_ok())
}

/// The folder `target` if the project in `path` is opened as a folder: only a folder keeps its current ontology.
fn folder_of(path: &Utf8Path, target: &Utf8Path) -> Option<Utf8PathBuf> {
    path.is_dir().then(|| target.to_owned())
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
    if !discard_unsaved && windows.project_has_unsaved_text(&label) {
        let docs = windows
            .core(&label)
            .map(|core| core.unsaved_documents())
            .unwrap_or_default();
        return Err(ErrorDto::from(ApiError::UnsavedChanges { docs }));
    }
    // Its UI state is written as it is now, while the core still knows the project; it is forgotten only once the
    // core closed it.
    crate::workspace::save_now(&app, &label);
    let revision = blocking(&windows, &window, move |core| {
        core.close_project(&CloseOptions { discard_unsaved })
    })
    .await?;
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
pub async fn open_in_new_window(
    app: AppHandle,
    windows: State<'_, Windows>,
    path: String,
) -> Result<String, ErrorDto> {
    let target = api::absolute_path(Utf8Path::new(&path)).unwrap_or_else(|_| path.clone().into());
    if let Some(other) = windows.showing(&target, "") {
        focus(&app, &other);
        return Ok(other);
    }
    let core = shell::new_core(&app).map_err(ErrorDto::from)?;
    let label = windows.next_label();
    shell::project_window(&app, &label, core, Some(path), WindowOrigin::NewWindow)?;
    Ok(label)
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
    blocking(&windows, &window, move |core| core.save(&docs, &request)).await
}

/// Saves every document with unsaved changes („Save All“).
#[tauri::command]
#[specta::specta]
pub async fn save_all(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    request: SaveRequest,
) -> Result<SaveReport, ErrorDto> {
    blocking(&windows, &window, move |core| core.save_all(&request)).await
}

/// „Keep Mine“ for documents whose files changed on disk: the next save overwrites the files.
#[tauri::command]
#[specta::specta]
pub async fn keep_mine(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    docs: Vec<DocIdDto>,
) -> Result<(), ErrorDto> {
    let docs: Vec<api::DocId> = docs.into_iter().map(Into::into).collect();
    blocking(&windows, &window, move |core| core.keep_mine(&docs)).await
}

/// „Merge“ for documents whose files changed on disk: three-way on components, mine wins conflicts.
#[tauri::command]
#[specta::specta]
pub async fn merge_external(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    docs: Vec<DocIdDto>,
) -> Result<MergeReport, ErrorDto> {
    let docs: Vec<api::DocId> = docs.into_iter().map(Into::into).collect();
    blocking(&windows, &window, move |core| core.merge_external(&docs)).await
}

/// Fetches the web import `iri` anew into the cache and reloads it („Refresh“).
/// Returns the revision after it.
#[tauri::command]
#[specta::specta]
pub async fn refresh_import(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    iri: String,
) -> Result<RevisionDto, ErrorDto> {
    blocking(&windows, &window, move |core| {
        core.refresh_import(&iri).map(|report| report.revision)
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
    blocking(&windows, &window, move |core| {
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
    blocking(&windows, &window, |core| {
        core.focus_lost();
        Ok(())
    })
    .await
}

/// Sets when the core of this window saves by itself; there is no settings page for it yet.
#[tauri::command]
#[specta::specta]
pub async fn set_auto_save(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    auto_save: AutoSave,
) -> Result<(), ErrorDto> {
    blocking(&windows, &window, move |core| {
        core.set_auto_save(auto_save);
        Ok(())
    })
    .await
}

/// When the core of this window saves by itself; the text tabs follow it.
#[tauri::command]
#[specta::specta]
pub async fn auto_save(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<AutoSave, ErrorDto> {
    blocking(&windows, &window, |core| Ok(core.auto_save())).await
}

/// The documents with unsaved changes, for the question before closing the project together with the text tabs.
#[tauri::command]
#[specta::specta]
pub async fn unsaved_documents(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<Vec<DocIdDto>, ErrorDto> {
    blocking(&windows, &window, |core| {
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
    blocking(&windows, &window, move |core| {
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
    blocking(&windows, &window, move |core| core.undo_followed(token)).await
}

/// The open project as it is now: documents come and go when files change on disk.
#[tauri::command]
#[specta::specta]
pub async fn project_info(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<ProjectInfo, ErrorDto> {
    blocking(&windows, &window, Core::project_info).await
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
    blocking(&windows, &window, move |core| {
        core.rename_project(name.as_deref())
    })
    .await
}
