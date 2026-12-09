use super::*;

/// The source text of document `doc`.
#[tauri::command]
#[specta::specta]
pub async fn view_source(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
) -> Result<SourceView, ErrorDto> {
    blocking(&windows, &window, move |core| core.view_source(doc.into())).await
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
    blocking(&windows, &window, move |core| {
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
    blocking(&windows, &window, move |core| {
        core.source_problem_marks(doc.into())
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
    blocking(&windows, &window, move |core| {
        core.source_next_problem(doc.into(), offset, forward)
    })
    .await
}

/// Input in the source view.
#[tauri::command]
#[specta::specta]
pub async fn input_text(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    input: InputDto,
) -> Result<InputResult, ErrorDto> {
    blocking(&windows, &window, move |core| core.input_text(input)).await
}

/// The source of an entity tab, read-only.
#[tauri::command]
#[specta::specta]
pub async fn view_entity_source(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    iri: String,
) -> Result<EntitySourceView, ErrorDto> {
    blocking(&windows, &window, move |core| core.view_entity_source(&iri)).await
}
