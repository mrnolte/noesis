//! Quick fixes: planning, preview and applying them.

use super::*;
use crate::message::Message;

/// How often applying a fix plans it again after a change that came in between planning and the writer: each time
/// the change must still be the one previewed.
const APPLY_ATTEMPTS: usize = 3;

/// A quick fix planned on one revision.
pub(super) struct PlannedFix {
    pub(super) title: Message,
    snapshot: model::Snapshot,
    change: Change,
    /// When the entity it makes says it was made, if it does.
    created: Option<String>,
    /// What the user should know before applying it.
    warnings: Vec<Message>,
}

/// What a planned fix changes.
enum Change {
    Model(Vec<Command>),
    /// A step on files, with the opening of the project it was planned for.
    Files(Arc<super::Session>, crate::fileops::FileStep),
}

impl PlannedFix {
    /// The key of the preview of this change and what it warns of, with the time it writes: applying plans it anew,
    /// later, and must write what the preview showed ([`created_in`]).
    fn key(&self) -> String {
        let key = match &self.change {
            Change::Model(commands) => {
                crate::diagnostic::fixes::change_key(&self.snapshot, &self.title, commands)
            }
            Change::Files(_, step) => crate::diagnostic::external::step_key(step, &self.title),
        };
        let key = match &self.warnings[..] {
            [] => key,
            warnings => crate::refactor::preview_key(&format!("{key}{warnings:?}")),
        };
        match &self.created {
            Some(created) => format!("{key} {created}"),
            None => key,
        }
    }
}

/// The time in the preview key `key`, if the change writes one.
fn created_in(key: &str) -> Option<&str> {
    key.split_once(' ')
        .map(|(_, created)| created)
        .filter(|created| crate::new_entity::is_time(created))
}

/// The one problem of `found` that has the id: none if it went, refused if the id names several, as then no one
/// knows which of them was meant.
fn only(found: Vec<Diagnostic>, id: &str) -> Result<Option<Diagnostic>, ApiError> {
    let mut found = found.into_iter().filter(|d| d.id == id);
    let first = found.next();
    if found.next().is_some() {
        return Err(ApiError::Invalid(msg!(
            "error-several-problems",
            id = text(id.to_owned())
        )));
    }
    Ok(first)
}

impl Core {
    /// Resolve imports changed in the model before diagnosing them, keeping dirty source texts.
    pub(super) fn resolve_diagnostic_imports(&self) -> Result<(), ApiError> {
        let state = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        if !state.imports.fit(&snapshot) {
            self.reload(&[], &ReloadOptions::default())?;
        }
        Ok(())
    }

    /// The quick fix with the key `fix` of the diagnostic `id`, planned on the latest revision, with `input` for a
    /// fix that asks for one; an entity it makes is made at `created`, else now. [`ApiError::PreviewChanged`] if the
    /// problem has no such fix now: it went, or its fix would do something else.
    pub(super) fn plan_quick_fix(
        &self,
        id: &str,
        fix: &str,
        input: Option<&str>,
        created: Option<&str>,
    ) -> Result<PlannedFix, ApiError> {
        self.resolve_diagnostic_imports()?;
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        self.prepare_diagnostics(&state, &snapshot, &sources, true, true)?;
        let planned = self.with_analysis(&state, &snapshot, None, |analysis| {
            // The list as it is now: a fix of a problem that is gone cannot be applied.
            let Some(diagnostic) = only(state.check_with(&snapshot, &sources, analysis), id)?
            else {
                return Ok::<_, ApiError>(None);
            };
            Ok(crate::diagnostic::fixes::Fixer::new(
                &state,
                &snapshot,
                &sources,
                crate::diagnostic::fixes::Imports::Known(analysis.context()),
            )
            .plan(&diagnostic)
            .into_iter()
            .find(|p| p.fix.key == fix)
            .map(|p| (p.fix.title, p.action, analysis.context().clone())))
        })??;
        let (title, action, context) = planned.ok_or(ApiError::PreviewChanged)?;
        let (mut made, mut warnings) = (None, Vec::new());
        let mut commands = match action {
            crate::diagnostic::fixes::Action::External(operation) => {
                let step =
                    crate::diagnostic::external::plan(&state, &operation, input, title.clone())?;
                return Ok(PlannedFix {
                    title,
                    snapshot,
                    change: Change::Files(Arc::clone(&state.session), step),
                    created: None,
                    warnings,
                });
            }
            crate::diagnostic::fixes::Action::Commands(commands) => {
                warnings.extend(crate::diagnostic::fixes::lost_annotations(
                    &snapshot, &commands,
                ));
                crate::diagnostic::fixes::once_each(&snapshot, commands)
            }
            crate::diagnostic::fixes::Action::Inverse {
                doc,
                property,
                name,
            } => {
                let inverse = crate::diagnostic::fixes::plan_inverse(
                    &state,
                    &snapshot,
                    &sources,
                    (doc, &property, name),
                    created.map(str::to_owned),
                )?;
                (made, warnings) = (inverse.created, inverse.warnings);
                inverse.commands
            }
            crate::diagnostic::fixes::Action::Input { then, .. } => {
                crate::diagnostic::fixes::plan_input(&snapshot, &then, input.unwrap_or_default())?
            }
            crate::diagnostic::fixes::Action::Navigate(_)
            | crate::diagnostic::fixes::Action::Go(_) => {
                return Err(ApiError::Invalid(msg!("error-fix-only-jumps")));
            }
        };
        if commands.is_empty() {
            return Err(ApiError::Invalid(msg!("error-fix-changes-nothing")));
        }
        crate::diagnostic::fixes::declare_new_uses(&snapshot, &context, &mut commands);
        Ok(PlannedFix {
            title,
            snapshot,
            change: Change::Model(commands),
            created: made,
            warnings,
        })
    }

    /// What the quick fix with the key `fix` of the diagnostic `id` would change.
    pub fn preview_quick_fix(
        &self,
        id: &str,
        fix: &str,
        input: Option<&str>,
    ) -> Result<crate::diagnostic::QuickFixPreview, ApiError> {
        let planned = self.plan_quick_fix(id, fix, input, None)?;
        let key = planned.key();
        let preview = match &planned.change {
            Change::Files(_, step) => crate::diagnostic::external::preview(step, planned.title),
            Change::Model(commands) => {
                crate::diagnostic::fixes::preview(&planned.snapshot, planned.title, commands)
            }
        };
        Ok(crate::diagnostic::QuickFixPreview {
            key,
            confirm: preview.confirm || !planned.warnings.is_empty(),
            warnings: planned.warnings,
            ..preview
        })
    }

    /// Applies the quick fix with the key `fix` of the diagnostic `id` as one step with undo, if it still changes
    /// exactly what the preview with the key `preview` showed; else nothing changes and the error is
    /// [`ApiError::PreviewChanged`]. A conflict with changes made while it is applied that remains after the last
    /// attempt is the writer's rejection.
    pub fn apply_quick_fix(
        &self,
        id: &str,
        fix: &str,
        input: Option<&str>,
        preview: &str,
    ) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        // A fix may make an entity: planned and applied in turn with the others, no two get the same number.
        let session = Arc::clone(&self.project()?.session);
        let _one = session
            .new_entity
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut attempt = 0;
        loop {
            attempt += 1;
            let planned = self.plan_quick_fix(id, fix, input, created_in(preview))?;
            if planned.key() != preview {
                return Err(ApiError::PreviewChanged);
            }
            tasks::pause::point("quick_fix.planned");
            let commands = match planned.change {
                Change::Files(session, step) => {
                    // A file the step rewrites must still hold what it held when planned, and a path it makes must
                    // still be free; else it is refused. Quick fixes delete nothing.
                    self.run_file_step(&session, step)?;
                    self.diagnostics_reset();
                    return Ok(AppliedDto {
                        revision: self.inner.snapshots.latest().revision().into(),
                        label: Some(planned.title),
                        effect: true,
                        changed_docs: Vec::new(),
                        created: Vec::new(),
                        renamed: Vec::new(),
                    });
                }
                Change::Model(commands) => commands,
            };
            // Planned on this revision: a change since that touches what the commands touch is a conflict.
            let result = self.apply(Transaction {
                label: planned.title.into(),
                commands,
                expected: planned.snapshot.revision(),
            });
            match result {
                Err(ApiError::Rejected(refused))
                    if attempt < APPLY_ATTEMPTS
                        && matches!(refused.rejection(), Rejection::Conflict { .. }) => {}
                other => return other,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(id: &str, line: usize) -> Diagnostic {
        let mut location = crate::diagnostic::Location::file(camino::Utf8Path::new("/p/a.ttl"));
        location.line = Some(line);
        let mut d = Diagnostic::new(
            "r",
            crate::diagnostic::Severity::Warning,
            location,
            crate::message::msg!("problem-not-owl"),
            None,
        );
        d.id = id.to_owned();
        d
    }

    #[test]
    fn only_the_problem_with_the_id_is_taken_and_a_shared_id_is_refused() {
        let found = only(vec![problem("a", 1), problem("b", 2)], "b");
        assert_eq!(
            found
                .ok()
                .flatten()
                .and_then(|d| d.location().and_then(|l| l.line)),
            Some(2)
        );
        assert!(matches!(only(vec![problem("a", 1)], "b"), Ok(None)));
        assert!(matches!(
            only(vec![problem("a", 1), problem("a", 2)], "a"),
            Err(ApiError::Invalid(_))
        ));
    }
}
