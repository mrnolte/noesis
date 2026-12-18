use super::*;

/// The group of the Problems window of the file `path` of a text tab, if it has problems.
#[tauri::command]
#[specta::specta]
pub async fn problem_group_of(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    path: String,
) -> Result<Option<api::ProblemGroupKey>, ErrorDto> {
    blocking(&windows, &window, move |core| core.problem_group_of(&path)).await
}

/// The groups of the Problems window.
#[tauri::command]
#[specta::specta]
pub async fn problem_summary(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    filter: api::ProblemFilter,
) -> Result<api::ProblemSummary, ErrorDto> {
    blocking(&windows, &window, move |core| core.problem_summary(&filter)).await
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
    blocking(&windows, &window, move |core| {
        core.problem_page(&key, &filter, offset, limit)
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
    blocking(&windows, &window, Core::check).await
}

/// Tries the check of the project again after it failed.
#[tauri::command]
#[specta::specta]
pub async fn retry_check(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<(), ErrorDto> {
    blocking(&windows, &window, move |core| {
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
    blocking(&windows, &window, move |core| {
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
    blocking(&windows, &window, move |core| core.diagnostics_by_id(&ids)).await
}

/// The problems that have a place in a view, in its order.
#[tauri::command]
#[specta::specta]
pub async fn view_problems(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    view: api::view::ViewRef,
) -> Result<api::ViewProblems, ErrorDto> {
    blocking(&windows, &window, move |core| core.view_problems(&view)).await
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
    blocking(&windows, &window, move |core| {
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
    blocking(&windows, &window, move |core| {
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
    blocking(&windows, &window, move |core| core.suppressions()).await
}

/// Removes an entry of the project's suppressions.
#[tauri::command]
#[specta::specta]
pub async fn unsuppress(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    suppression: api::SuppressionDto,
) -> Result<api::dto::AppliedDto, ErrorDto> {
    blocking(&windows, &window, move |core| core.unsuppress(&suppression)).await
}

/// Every rule of the diagnostics with what the project settings say.
#[tauri::command]
#[specta::specta]
pub async fn diagnostic_rules(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<Vec<api::RuleDto>, ErrorDto> {
    blocking(&windows, &window, Core::diagnostic_rules).await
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
    blocking(&windows, &window, move |core| {
        core.set_diagnostic_rule(&rule, enabled, severity)
    })
    .await
}

/// Switches a group of rules on or off; one undoable step.
#[tauri::command]
#[specta::specta]
pub async fn set_diagnostic_group(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    group: String,
    enabled: bool,
) -> Result<api::dto::AppliedDto, ErrorDto> {
    blocking(&windows, &window, move |core| {
        core.set_diagnostic_group(&group, enabled)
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
    blocking(&windows, &window, move |core| {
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
    blocking(&windows, &window, move |core| {
        core.apply_quick_fix(&id, &fix, input.as_deref(), &preview)
    })
    .await
}
