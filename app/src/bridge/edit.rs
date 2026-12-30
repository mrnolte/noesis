use super::*;

/// Applies a transaction.
#[tauri::command]
#[specta::specta]
pub async fn execute(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    tx: TransactionDto,
) -> Result<AppliedDto, ErrorDto> {
    blocking("execute", &windows, &window, move |core| core.execute(tx)).await
}

/// Applies the change that waited for missing declarations under `token`, with them; `remember` adds them without
/// asking from now on.
#[tauri::command]
#[specta::specta]
pub async fn add_declarations(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    token: u64,
    remember: bool,
) -> Result<AppliedDto, ErrorDto> {
    blocking("add_declarations", &windows, &window, move |core| {
        core.add_declarations(token, remember)
    })
    .await
}

/// Applies the change refused under `token` because RDF reads it back as other components, with those components.
#[tauri::command]
#[specta::specta]
pub async fn accept_read_back(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    token: u64,
) -> Result<AppliedDto, ErrorDto> {
    blocking("accept_read_back", &windows, &window, move |core| {
        core.accept_read_back(token)
    })
    .await
}

/// Drops the change that waited for missing declarations under `token`.
#[tauri::command]
#[specta::specta]
pub async fn discard_declarations(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    token: u64,
) -> Result<(), ErrorDto> {
    blocking("discard_declarations", &windows, &window, move |core| {
        core.discard_declarations(token);
        Ok(())
    })
    .await
}

/// Undoes the latest step.
#[tauri::command]
#[specta::specta]
pub async fn undo(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<AppliedDto, ErrorDto> {
    blocking("undo", &windows, &window, Core::undo).await
}

/// Redoes the latest undone step.
#[tauri::command]
#[specta::specta]
pub async fn redo(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<AppliedDto, ErrorDto> {
    blocking("redo", &windows, &window, Core::redo).await
}

/// The labels and sizes of the undo and redo stacks.
#[tauri::command]
#[specta::specta]
pub async fn undo_state(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<UndoStateDto, ErrorDto> {
    blocking("undo_state", &windows, &window, Core::undo_state).await
}

/// Edits one field of a view.
#[tauri::command]
#[specta::specta]
pub async fn edit_field(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    edit: FieldEditDto,
) -> Result<AppliedDto, ErrorDto> {
    blocking("edit_field", &windows, &window, move |core| {
        core.edit_field(edit)
    })
    .await
}

/// Gives the values of several annotations one type, as one step.
#[tauri::command]
#[specta::specta]
pub async fn change_value_types(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    ids: Vec<AxiomIdDto>,
    value_type: ValueTypeDto,
    expected: RevisionDto,
) -> Result<AppliedDto, ErrorDto> {
    blocking("change_value_types", &windows, &window, move |core| {
        core.change_value_types(&ids, &value_type, expected)
    })
    .await
}

/// Copies read-only rows into the current ontology.
#[tauri::command]
#[specta::specta]
pub async fn copy_to_current(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    ids: Vec<AxiomIdDto>,
    expected: RevisionDto,
) -> Result<AppliedDto, ErrorDto> {
    blocking("copy_to_current", &windows, &window, move |core| {
        core.copy_to_current(&ids, expected)
    })
    .await
}

/// What a new entity would be.
#[tauri::command]
#[specta::specta]
pub async fn preview_new_entity(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    request: NewEntityDto,
) -> Result<NewEntityPreview, ErrorDto> {
    blocking("preview_new_entity", &windows, &window, move |core| {
        core.preview_new_entity(&request)
    })
    .await
}

/// Makes a new entity in the ontology `request` names, else in the current one, just as its preview with the key `key`
/// showed it; the error `PreviewChanged` if the request means something else now, and nothing changes.
#[tauri::command]
#[specta::specta]
pub async fn new_entity(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    request: NewEntityDto,
    expected: RevisionDto,
    key: String,
) -> Result<NewEntityApplied, ErrorDto> {
    blocking("new_entity", &windows, &window, move |core| {
        core.new_entity(&request, expected, &key)
    })
    .await
}

/// What moving axioms to another ontology would do.
#[tauri::command]
#[specta::specta]
pub async fn preview_move(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    ids: Vec<AxiomIdDto>,
    to: DocIdDto,
) -> Result<MovePreview, ErrorDto> {
    blocking("preview_move", &windows, &window, move |core| {
        core.preview_move(&ids, to.into())
    })
    .await
}

/// Moves axioms to another ontology, with the suggested imports if `add_imports`.
#[tauri::command]
#[specta::specta]
pub async fn move_axioms(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    ids: Vec<AxiomIdDto>,
    to: DocIdDto,
    add_imports: bool,
    expected: RevisionDto,
) -> Result<AppliedDto, ErrorDto> {
    blocking("move_axioms", &windows, &window, move |core| {
        core.move_axioms(&ids, to.into(), add_imports, expected)
    })
    .await
}

/// What deleting entities would do.
#[tauri::command]
#[specta::specta]
pub async fn preview_delete_entities(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    iris: Vec<String>,
) -> Result<DeletePreview, ErrorDto> {
    blocking("preview_delete_entities", &windows, &window, move |core| {
        core.preview_delete_entities(&iris)
    })
    .await
}

/// Deletes entities with every component that names them.
#[tauri::command]
#[specta::specta]
pub async fn delete_entities(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    iris: Vec<String>,
    expected: RevisionDto,
) -> Result<AppliedDto, ErrorDto> {
    blocking("delete_entities", &windows, &window, move |core| {
        core.delete_entities(&iris, expected)
    })
    .await
}

/// Copies an ontology from the web into the project and maps its IRI to the copy.
#[tauri::command]
#[specta::specta]
pub async fn make_local_copy(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
) -> Result<AppliedDto, ErrorDto> {
    blocking("make_local_copy", &windows, &window, move |core| {
        core.make_local_copy(doc.into())
    })
    .await
}

/// Declares an entity in an editable ontology.
#[tauri::command]
#[specta::specta]
pub async fn declare_entity(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    iri: String,
    doc: DocIdDto,
    expected: RevisionDto,
) -> Result<AppliedDto, ErrorDto> {
    blocking("declare_entity", &windows, &window, move |core| {
        core.declare_entity(&iri, doc.into(), expected)
    })
    .await
}

/// Puts entities below another in the hierarchy.
#[tauri::command]
#[specta::specta]
pub async fn reparent(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    moves: Vec<ReparentDto>,
    to: Option<String>,
    copy: bool,
    expected: RevisionDto,
) -> Result<AppliedDto, ErrorDto> {
    blocking("reparent", &windows, &window, move |core| {
        core.reparent(&moves, to.as_deref(), copy, expected)
    })
    .await
}

/// Moves a row in the source text.
#[tauri::command]
#[specta::specta]
pub async fn move_in_text(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
    item: TextItemDto,
    before: Option<TextItemDto>,
    expected: RevisionDto,
) -> Result<AppliedDto, ErrorDto> {
    blocking("move_in_text", &windows, &window, move |core| {
        core.move_in_text(doc.into(), &item, before.as_ref(), expected)
    })
    .await
}
