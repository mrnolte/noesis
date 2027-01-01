use super::*;

/// The view of the entity `iri`.
#[tauri::command]
#[specta::specta]
pub async fn view_entity(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    iri: String,
) -> Result<EntityView, ErrorDto> {
    blocking("view_entity", &windows, &window, move |core| {
        core.view_entity(&iri)
    })
    .await
}

/// The expressivity and OWL 2 profiles of the ontology document `doc` and its import closure.
#[tauri::command]
#[specta::specta]
pub async fn ontology_language(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
) -> Result<api::language::LanguageDto, ErrorDto> {
    blocking("ontology_language", &windows, &window, move |core| {
        core.ontology_language(doc.into())
    })
    .await
}

/// Sets the targets of the ontology `doc` or of its imports closure, chosen while they were `expected`; empty
/// removes them. One undoable step.
#[tauri::command]
#[specta::specta]
pub async fn set_language_targets(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
    side: api::language::TargetSide,
    expected: Vec<String>,
    targets: Vec<String>,
) -> Result<api::language::TargetsSet, ErrorDto> {
    blocking("set_language_targets", &windows, &window, move |core| {
        core.set_language_targets(doc.into(), side, &expected, &targets)
    })
    .await
}

/// What the Language window shows for the ontology `doc` or its imports closure.
#[tauri::command]
#[specta::specta]
pub async fn language_details(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
    side: api::language::TargetSide,
    filter: api::language_details::LanguageFilter,
) -> Result<api::language_details::LanguageDetails, ErrorDto> {
    blocking("language_details", &windows, &window, move |core| {
        core.language_details(doc.into(), side, &filter)
    })
    .await
}

/// `limit` items of a group of the Language window from `offset`.
#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)]
pub async fn language_page(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
    side: api::language::TargetSide,
    key: api::language_details::LanguageGroupKey,
    filter: api::language_details::LanguageFilter,
    offset: usize,
    limit: usize,
) -> Result<api::language_details::LanguagePage, ErrorDto> {
    blocking("language_page", &windows, &window, move |core| {
        core.language_page(doc.into(), side, &key, &filter, offset, limit)
    })
    .await
}

/// How axioms shown by an earlier page of the Language window read now.
#[tauri::command]
#[specta::specta]
pub async fn language_axioms_now(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    marks: Vec<api::language_details::AxiomMark>,
) -> Result<api::language_details::AxiomsNow, ErrorDto> {
    blocking("language_axioms_now", &windows, &window, move |core| {
        core.language_axioms_now(&marks)
    })
    .await
}

/// Reads `text` as a target while it is typed: the target as Noesis writes it, or why it is none.
#[tauri::command]
#[specta::specta]
pub fn read_language_target(text: String) -> Result<String, ErrorDto> {
    api::Core::read_language_target(&text).map_err(|e| ErrorDto::from(&e))
}

/// The view of the ontology document `doc`.
#[tauri::command]
#[specta::specta]
pub async fn view_ontology(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
) -> Result<OntologyView, ErrorDto> {
    blocking("view_ontology", &windows, &window, move |core| {
        core.view_ontology(doc.into())
    })
    .await
}

/// The view of entity `iri` without the rows the UI has, with the full rows of `ids`.
#[tauri::command]
#[specta::specta]
pub async fn view_entity_patch(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    iri: String,
    ids: Vec<AxiomIdDto>,
) -> Result<EntityPatch, ErrorDto> {
    blocking("view_entity_patch", &windows, &window, move |core| {
        core.view_entity_patch(&iri, &ids)
    })
    .await
}

/// The view of document `doc` without the rows the UI has, with the full rows of `ids`.
#[tauri::command]
#[specta::specta]
pub async fn view_ontology_patch(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
    ids: Vec<AxiomIdDto>,
) -> Result<OntologyPatch, ErrorDto> {
    blocking("view_ontology_patch", &windows, &window, move |core| {
        core.view_ontology_patch(doc.into(), &ids)
    })
    .await
}

/// The rows `ids` of a view, as they come into sight.
#[tauri::command]
#[specta::specta]
pub async fn view_rows(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    view: api::view::ViewRef,
    ids: Vec<AxiomIdDto>,
) -> Result<api::view::RowsView, ErrorDto> {
    blocking("view_rows", &windows, &window, move |core| {
        core.view_rows(&view, &ids)
    })
    .await
}

/// The context popup of an entity or IRI.
#[tauri::command]
#[specta::specta]
pub async fn view_reference(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    iri: String,
    from: Option<DocIdDto>,
) -> Result<ReferenceView, ErrorDto> {
    blocking("view_reference", &windows, &window, move |core| {
        core.view_reference(&iri, from)
    })
    .await
}

/// Where a link leads on Ctrl/Cmd+click: an entity, a document of the project, or the browser.
#[tauri::command]
#[specta::specta]
pub async fn follow_link(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    href: String,
) -> Result<LinkTarget, ErrorDto> {
    blocking("follow_link", &windows, &window, move |core| {
        core.follow_link(&href)
    })
    .await
}

/// The context popup of the namespace of a prefix.
#[tauri::command]
#[specta::specta]
pub async fn view_namespace(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
    namespace: String,
) -> Result<NamespaceView, ErrorDto> {
    blocking("view_namespace", &windows, &window, move |core| {
        core.view_namespace(doc.into(), &namespace)
    })
    .await
}

/// The context popup of an import with its import paths.
#[tauri::command]
#[specta::specta]
pub async fn view_import_paths(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
    iri: String,
) -> Result<ImportPathsView, ErrorDto> {
    blocking("view_import_paths", &windows, &window, move |core| {
        core.view_import_paths(doc.into(), &iri)
    })
    .await
}

/// The context popup of a document.
#[tauri::command]
#[specta::specta]
pub async fn view_document(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
) -> Result<DocumentView, ErrorDto> {
    blocking("view_document", &windows, &window, move |core| {
        core.view_document(doc.into())
    })
    .await
}

/// The value types for annotations in document `doc`.
#[tauri::command]
#[specta::specta]
pub async fn value_types(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    doc: DocIdDto,
) -> Result<ValueTypes, ErrorDto> {
    blocking("value_types", &windows, &window, move |core| {
        core.value_types(doc.into())
    })
    .await
}

/// The number of entities of each kind.
#[tauri::command]
#[specta::specta]
pub async fn entity_kinds(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    scope: EntityScope,
) -> Result<EntityKinds, ErrorDto> {
    blocking("entity_kinds", &windows, &window, move |core| {
        core.entity_kinds_in(&scope)
    })
    .await
}

/// `limit` children of `parent` in the tree of `kind` from `offset` on; without a parent the top of the kind.
#[tauri::command]
#[specta::specta]
pub async fn entity_children(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    scope: EntityScope,
    kind: EntityKindDto,
    parent: Option<String>,
    offset: u32,
    limit: u32,
) -> Result<EntityPage, ErrorDto> {
    blocking("entity_children", &windows, &window, move |core| {
        core.entity_children_in(&scope, kind, parent.as_deref(), offset, limit)
    })
    .await
}

/// The entities whose names contain `text`.
#[tauri::command]
#[specta::specta]
pub async fn entity_filter(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    scope: EntityScope,
    text: String,
    limit: u32,
    kind: Option<EntityKindDto>,
) -> Result<EntityMatches, ErrorDto> {
    blocking("entity_filter", &windows, &window, move |core| {
        core.entity_filter_in(&scope, &text, limit, kind)
    })
    .await
}

/// Where `iri` is in the tree of the Entities tool window: its kind and the IRIs from the top down to it
/// („Select in Entities Window“); `None` if it is no listed entity. With `only` as that kind.
#[tauri::command]
#[specta::specta]
pub async fn entity_path(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    scope: EntityScope,
    iri: String,
    only: Option<EntityKindDto>,
) -> Result<Option<EntityPath>, ErrorDto> {
    blocking("entity_path", &windows, &window, move |core| {
        core.entity_path_in(&scope, &iri, only)
    })
    .await
}

/// The names of the entities `iris`, in that order.
#[tauri::command]
#[specta::specta]
pub async fn entity_names(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    iris: Vec<String>,
) -> Result<EntityNames, ErrorDto> {
    blocking("entity_names", &windows, &window, move |core| {
        core.entity_names(&iris)
    })
    .await
}

/// Stable keys of the axioms `ids` for the saved UI state; `None` for an id that names nothing.
#[tauri::command]
#[specta::specta]
pub async fn axiom_keys(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    ids: Vec<AxiomIdDto>,
) -> Result<Vec<Option<String>>, ErrorDto> {
    blocking("axiom_keys", &windows, &window, move |core| {
        core.axiom_keys(&ids)
    })
    .await
}

/// The axioms the saved `keys` name now; `None` for a key that names nothing any more.
#[tauri::command]
#[specta::specta]
pub async fn find_axioms(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    keys: Vec<String>,
) -> Result<Vec<Option<AxiomIdDto>>, ErrorDto> {
    blocking("find_axioms", &windows, &window, move |core| {
        core.find_axioms(&keys)
    })
    .await
}
