use super::*;

/// The group of the Problems window of the file `path` of a text tab, if it has problems.
#[tauri::command]
#[specta::specta]
pub async fn problem_group_of(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    path: String,
) -> Result<Option<api::ProblemGroupKey>, ErrorDto> {
    blocking("problem_group_of", &windows, &window, move |core| {
        core.problem_group_of(&path)
    })
    .await
}

/// Problems that mark the text of a file, including those grouped under Project.
#[tauri::command]
#[specta::specta]
pub async fn text_problems(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    path: String,
) -> Result<api::TextProblems, ErrorDto> {
    blocking("text_problems", &windows, &window, move |core| {
        core.text_problems(&path)
    })
    .await
}

/// The groups of the Problems window.
#[tauri::command]
#[specta::specta]
pub async fn problem_summary(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    filter: api::ProblemFilter,
) -> Result<api::ProblemSummary, ErrorDto> {
    blocking("problem_summary", &windows, &window, move |core| {
        core.problem_summary(&filter)
    })
    .await
}

/// One page of a group of the Problems window.
#[tauri::command]
#[specta::specta]
pub async fn problem_page(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    key: api::ProblemGroupKey,
    filter: api::ProblemFilter,
    offset: usize,
    limit: usize,
) -> Result<api::ProblemPage, ErrorDto> {
    blocking("problem_page", &windows, &window, move |core| {
        core.problem_page(&key, &filter, offset, limit)
    })
    .await
}

/// The ids of the problems of `sources` under `filter` in groups by severity or entity, or as given; without the groups if
/// they are those `known` names.
#[tauri::command]
#[specta::specta]
pub async fn problem_groups(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    filter: api::ProblemFilter,
    sources: Vec<api::ProblemSource>,
    order: api::ProblemOrder,
    known: Option<u64>,
) -> Result<api::ProblemGroups, ErrorDto> {
    blocking("problem_groups", &windows, &window, move |core| {
        core.problem_groups(&filter, &sources, order, known)
    })
    .await
}

/// Where the Problems window lists the first of the problems `ids` the filter lets through, or what hides them.
#[tauri::command]
#[specta::specta]
pub async fn problem_spot(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    ids: Vec<String>,
    filter: api::ProblemFilter,
) -> Result<api::ProblemPlace, ErrorDto> {
    blocking("problem_spot", &windows, &window, move |core| {
        core.problem_spot(&ids, &filter)
    })
    .await
}

/// The problems of the project (the checker of `noesis check`).
#[tauri::command]
#[specta::specta]
pub async fn check(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<Diagnostics, ErrorDto> {
    blocking("check", &windows, &window, Core::check).await
}

/// Tries the check of the project again after it failed.
#[tauri::command]
#[specta::specta]
pub async fn retry_check(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<(), ErrorDto> {
    blocking("retry_check", &windows, &window, move |core| {
        core.retry_check();
        Ok(())
    })
    .await
}

/// Tells the core which views are open in tabs, so the check looks at them first.
#[tauri::command]
#[specta::specta]
pub async fn set_open_views(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    views: Vec<api::view::ViewRef>,
) -> Result<(), ErrorDto> {
    blocking("set_open_views", &windows, &window, move |core| {
        core.set_open_views(views);
        Ok(())
    })
    .await
}

/// The diagnostics with `ids`, in that order; unknown ids are left out.
#[tauri::command]
#[specta::specta]
pub async fn diagnostics_by_id(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    ids: Vec<String>,
) -> Result<Vec<Diagnostic>, ErrorDto> {
    blocking("diagnostics_by_id", &windows, &window, move |core| {
        core.diagnostics_by_id(&ids)
    })
    .await
}

/// The problems that have a place in a view, in its order.
#[tauri::command]
#[specta::specta]
pub async fn view_problems(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    view: api::view::ViewRef,
) -> Result<api::ViewProblems, ErrorDto> {
    blocking("view_problems", &windows, &window, move |core| {
        core.view_problems(&view)
    })
    .await
}

/// The group of the Problems window of a tab in the foreground: the problems its view counts, under the filter.
#[tauri::command]
#[specta::specta]
pub async fn view_problem_group(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    view: api::view::ViewRef,
    filter: api::ProblemFilter,
) -> Result<api::ViewProblemGroup, ErrorDto> {
    blocking("view_problem_group", &windows, &window, move |core| {
        core.view_problem_group(&view, &filter)
    })
    .await
}

/// Hides a problem or every problem of its rule in its file.
#[tauri::command]
#[specta::specta]
pub async fn suppress_diagnostic(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    id: String,
    scope: api::SuppressScope,
) -> Result<api::dto::AppliedDto, ErrorDto> {
    blocking("suppress_diagnostic", &windows, &window, move |core| {
        core.suppress_diagnostic(&id, scope)
    })
    .await
}

/// The entries of the project's suppressions.
#[tauri::command]
#[specta::specta]
pub async fn suppressions(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<Vec<api::SuppressionDto>, ErrorDto> {
    blocking("suppressions", &windows, &window, move |core| {
        core.suppressions()
    })
    .await
}

/// Every rule of the diagnostics by its group.
#[tauri::command]
#[specta::specta]
pub fn rule_catalog() -> Vec<api::RuleGroupDto> {
    api::rule_catalog()
}

/// Switches a rule on or off and sets its severity; one undoable step.
#[tauri::command]
#[specta::specta]
pub async fn set_diagnostic_rule(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    rule: String,
    enabled: bool,
    severity: Option<api::Severity>,
) -> Result<api::dto::AppliedDto, ErrorDto> {
    blocking("set_diagnostic_rule", &windows, &window, move |core| {
        core.set_diagnostic_rule(&rule, enabled, severity)
    })
    .await
}

/// What the quick fix with the key `fix` would change.
#[tauri::command]
#[specta::specta]
pub async fn preview_quick_fix(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    id: String,
    fix: String,
    input: Option<String>,
) -> Result<api::QuickFixPreview, ErrorDto> {
    blocking("preview_quick_fix", &windows, &window, move |core| {
        core.preview_quick_fix(&id, &fix, input.as_deref())
    })
    .await
}

/// Applies the quick fix with the key `fix` as one step, if it still does what the preview with the key `preview`
/// showed.
#[tauri::command]
#[specta::specta]
pub async fn apply_quick_fix(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    id: String,
    fix: String,
    input: Option<String>,
    preview: String,
) -> Result<AppliedDto, ErrorDto> {
    blocking("apply_quick_fix", &windows, &window, move |core| {
        core.apply_quick_fix(&id, &fix, input.as_deref(), &preview)
    })
    .await
}
