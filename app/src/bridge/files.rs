use super::*;

/// The formats a new ontology can have, with their names, the default first.
#[tauri::command]
#[specta::specta]
pub fn new_file_formats() -> Vec<api::fileops::NamedNewFileFormat> {
    api::fileops::NewFileFormat::named()
}

/// What a new file would be.
#[tauri::command]
#[specta::specta]
pub async fn preview_new_file(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    request: NewFileDto,
) -> Result<NewFilePreview, ErrorDto> {
    blocking("preview_new_file", &windows, &window, move |core| {
        core.preview_new_file(&request)
    })
    .await
}

/// Makes a file, folder, ontology or catalog as one undo step.
#[tauri::command]
#[specta::specta]
pub async fn new_file(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    request: NewFileDto,
    key: String,
) -> Result<NewFileApplied, ErrorDto> {
    blocking("new_file", &windows, &window, move |core| {
        core.new_file(&request, &key)
    })
    .await
}

/// What deleting files would mean.
#[tauri::command]
#[specta::specta]
pub async fn preview_delete_files(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    paths: Vec<String>,
) -> Result<DeleteFilesPreview, ErrorDto> {
    blocking("preview_delete_files", &windows, &window, move |core| {
        core.preview_delete_files(&paths)
    })
    .await
}

/// Deletes files and folders as one undo step; returns its label.
#[tauri::command]
#[specta::specta]
pub async fn delete_files(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    paths: Vec<String>,
    key: String,
) -> Result<api::Message, ErrorDto> {
    blocking("delete_files", &windows, &window, move |core| {
        core.delete_files(&paths, &key)
    })
    .await
}

/// What opening the file `path` shows: a loaded document, or the path of its text tab.
#[tauri::command]
#[specta::specta]
pub async fn file_target(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    path: String,
) -> Result<api::files::FileTarget, ErrorDto> {
    blocking("file_target", &windows, &window, move |core| {
        core.file_target(&path)
    })
    .await
}

/// For each of `paths` whether it lies in one of `roots` or is one.
#[tauri::command]
#[specta::specta]
pub async fn paths_below(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    paths: Vec<String>,
    roots: Vec<String>,
) -> Result<Vec<bool>, ErrorDto> {
    blocking("paths_below", &windows, &window, move |core| {
        core.paths_below(&paths, &roots)
    })
    .await
}

/// For each of `entries` of the option `key`, a list that names files, whether it names an ontology file of the project.
#[tauri::command]
#[specta::specta]
pub async fn entries_with_file(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    key: String,
    entries: Vec<String>,
) -> Result<Vec<bool>, ErrorDto> {
    blocking("entries_with_file", &windows, &window, move |core| {
        core.entries_with_file(&key, &entries)
    })
    .await
}

/// The entries of `folder` of the project, relative with `/`.
#[tauri::command]
#[specta::specta]
pub async fn project_files(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    folder: String,
) -> Result<FileList, ErrorDto> {
    blocking("project_files", &windows, &window, move |core| {
        core.project_files(&folder)
    })
    .await
}

/// Where the file `path` (relative to the project folder, or absolute) is in the file tree; `None` outside it.
#[tauri::command]
#[specta::specta]
pub async fn project_file_path(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    path: String,
) -> Result<Option<FilePath>, ErrorDto> {
    blocking("project_file_path", &windows, &window, move |core| {
        core.project_file_path(&path)
    })
    .await
}

/// The files of the project whose names contain `text`.
#[tauri::command]
#[specta::specta]
pub async fn project_files_filter(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    text: String,
    limit: u32,
) -> Result<FileMatches, ErrorDto> {
    blocking("project_files_filter", &windows, &window, move |core| {
        core.project_files_filter(&text, limit)
    })
    .await
}

/// The loaded files outside the project folder.
#[tauri::command]
#[specta::specta]
pub async fn project_external(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<ExternalFiles, ErrorDto> {
    blocking("project_external", &windows, &window, move |core| {
        core.project_external()
    })
    .await
}

/// What the paths dropped on the window are.
#[tauri::command]
#[specta::specta]
pub async fn inspect_paths(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    paths: Vec<String>,
) -> Result<InspectedPaths, ErrorDto> {
    blocking("inspect_paths", &windows, &window, move |core| {
        core.inspect_paths(&paths)
    })
    .await
}

/// The text of a file for the text tab: relative to the project folder or absolute.
#[tauri::command]
#[specta::specta]
pub async fn read_file(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    path: String,
) -> Result<FileText, ErrorDto> {
    blocking("read_file", &windows, &window, move |core| {
        core.read_file(&path)
    })
    .await
}

/// The blocks of `text`, the Markdown of the file `path` as its text tab holds it, saved or not. What `view` of the
/// window asked before is cancelled.
#[tauri::command]
#[specta::specta]
pub async fn markdown_file(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    view: String,
    path: String,
    text: String,
) -> Result<Vec<api::literal::TextBlock>, ErrorDto> {
    let view = in_window(&window, &view);
    blocking("markdown_file", &windows, &window, move |core| {
        core.markdown_file(&view, &path, text)
    })
    .await
}

/// `view` of the window no longer waits for the Markdown it asked for.
#[tauri::command]
#[specta::specta]
pub async fn cancel_markdown(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    view: String,
) -> Result<(), ErrorDto> {
    let view = in_window(&window, &view);
    blocking("cancel_markdown", &windows, &window, move |core| {
        core.cancel_markdown(&view);
        Ok(())
    })
    .await
}

/// Where the link `href` in the Markdown of the file `path` leads.
#[tauri::command]
#[specta::specta]
pub async fn markdown_link(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    path: String,
    href: String,
) -> Result<api::reference::FileLink, ErrorDto> {
    blocking("markdown_link", &windows, &window, move |core| {
        core.markdown_link(&path, &href)
    })
    .await
}

/// The image `src` in the Markdown of the file `path` as a `data:` address.
#[tauri::command]
#[specta::specta]
pub async fn markdown_image(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    path: String,
    src: String,
) -> Result<String, ErrorDto> {
    blocking("markdown_image", &windows, &window, move |core| {
        core.markdown_image(&path, &src)
    })
    .await
}

/// The name of `view` among those of all windows.
fn in_window(window: &WebviewWindow, view: &str) -> String {
    format!("{}/{view}", window.label())
}

/// Writes the text tab's text to its file, only if the file is in the version `expected`.
#[tauri::command]
#[specta::specta]
pub async fn write_file(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    path: String,
    text: String,
    expected: api::FileVersionDto,
) -> Result<String, ErrorDto> {
    blocking("write_file", &windows, &window, move |core| {
        core.write_file(&path, &text, &expected)
    })
    .await
}

/// The sources whose names `folder` of the project has already, each by its index, with what is there.
#[tauri::command]
#[specta::specta]
pub async fn add_conflicts(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    sources: Vec<String>,
    folder: String,
) -> Result<Vec<api::files::AddConflict>, ErrorDto> {
    blocking("add_conflicts", &windows, &window, move |core| {
        core.add_conflicts(&sources, &folder)
    })
    .await
}

/// Copies files and folders into `folder` of the project, as a task.
#[tauri::command]
#[specta::specta]
pub async fn add_files(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    sources: Vec<AddSource>,
    folder: String,
) -> Result<Vec<AddedFile>, ErrorDto> {
    blocking("add_files", &windows, &window, move |core| {
        core.add_files(&sources, &folder)
    })
    .await
}

/// Tells the app the files of the text tabs of `window` with unsaved changes, which closing it asks about.
#[tauri::command]
#[specta::specta]
pub fn set_unsaved_text(window: WebviewWindow, windows: State<'_, Windows>, files: Vec<String>) {
    windows.set_unsaved_texts(window.label(), files);
}
