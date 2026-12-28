use super::*;

/// The source text of document `doc` for a source editor of this window: `editor` again, or a new one.
#[tauri::command]
#[specta::specta]
pub async fn open_source(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
    editor: Option<EditorId>,
) -> Result<OpenedSource, ErrorDto> {
    let owner = window.label().to_owned();
    blocking("open_source", &windows, &window, move |core| {
        core.open_source(doc.into(), &owner, editor)
    })
    .await
}

/// The source editor `editor` is gone; its input is no longer taken.
#[tauri::command]
#[specta::specta]
pub async fn close_source(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    editor: EditorId,
) -> Result<(), ErrorDto> {
    let owner = window.label().to_owned();
    blocking("close_source", &windows, &window, move |core| {
        core.close_source(editor, &owner);
        Ok(())
    })
    .await
}

/// Highlighting, folding and broken regions of a part of a source text.
#[tauri::command]
#[specta::specta]
pub async fn source_decorations(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
    from: usize,
    to: usize,
) -> Result<SourceDecorations, ErrorDto> {
    blocking("source_decorations", &windows, &window, move |core| {
        core.source_decorations(doc.into(), from, to)
    })
    .await
}

/// The marks of the scroll bar of a source text.
#[tauri::command]
#[specta::specta]
pub async fn source_problem_marks(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
) -> Result<Vec<api::StripeMark>, ErrorDto> {
    blocking("source_problem_marks", &windows, &window, move |core| {
        core.source_problem_marks(doc.into())
    })
    .await
}

/// The place of the problem `id` in the source text of `doc`: its own, or the `related` one it names.
#[tauri::command]
#[specta::specta]
pub async fn source_place(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
    id: String,
    related: Option<usize>,
) -> Result<api::SourcePlace, ErrorDto> {
    blocking("source_place", &windows, &window, move |core| {
        core.source_place(doc.into(), &id, related)
    })
    .await
}

/// The next or previous range with a problem in a source text.
#[tauri::command]
#[specta::specta]
pub async fn source_next_problem(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
    offset: usize,
    forward: bool,
) -> Result<Option<api::ProblemMark>, ErrorDto> {
    blocking("source_next_problem", &windows, &window, move |core| {
        core.source_next_problem(doc.into(), offset, forward)
    })
    .await
}

/// Input in the source view of this window; an editor of another window takes none from it.
#[tauri::command]
#[specta::specta]
pub async fn input_text(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    input: InputDto,
) -> Result<InputResult, ErrorDto> {
    let owner = window.label().to_owned();
    blocking("input_text", &windows, &window, move |core| {
        core.input_text(input, &owner)
    })
    .await
}

/// The source of an entity tab, read-only.
#[tauri::command]
#[specta::specta]
pub async fn view_entity_source(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    iri: String,
) -> Result<EntitySourceView, ErrorDto> {
    blocking("view_entity_source", &windows, &window, move |core| {
        core.view_entity_source(&iri)
    })
    .await
}
