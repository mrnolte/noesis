//! Quick fixes: planning, preview and applying them.

use super::*;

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

    /// The quick fix `index` of the diagnostic `id` planned on the latest revision,
    /// with `input` for a fix that asks for one.
    pub(super) fn plan_quick_fix(
        &self,
        id: &str,
        index: usize,
        input: Option<&str>,
    ) -> Result<
        (
            String,
            Vec<Command>,
            model::Snapshot,
            Option<crate::fileops::FileStep>,
        ),
        ApiError,
    > {
        self.resolve_diagnostic_imports()?;
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        self.prepare_diagnostics(&state, &snapshot, &sources, true, true)?;
        let planned = self.with_analysis(&state, &snapshot, None, |analysis| {
            // The list as it is now: a fix of a problem that is gone cannot be applied.
            let diagnostic = state
                .check_with(&snapshot, &sources, analysis)
                .into_iter()
                .find(|d| d.id == id)?;
            crate::diagnostic::fixes::Fixer::new(
                &state,
                &snapshot,
                &sources,
                crate::diagnostic::fixes::Imports::Known(analysis.context()),
            )
            .plan(&diagnostic)
            .into_iter()
            .nth(index)
            .map(|p| (p.fix.title.plain(|p| p.to_string()), p.action))
        })?;
        let (title, action) =
            planned.ok_or_else(|| ApiError::Invalid(format!("no quick fix {index} of {id}")))?;
        let commands = match action {
            crate::diagnostic::fixes::Action::External(operation) => {
                let step =
                    crate::diagnostic::external::plan(&state, &operation, input, title.clone())?;
                return Ok((title, Vec::new(), snapshot, Some(step)));
            }
            crate::diagnostic::fixes::Action::Commands(commands) => commands,
            crate::diagnostic::fixes::Action::Input { then, .. } => {
                crate::diagnostic::fixes::plan_input(&then, input.unwrap_or_default())
                    .ok_or_else(|| ApiError::Invalid("the quick fix needs a value".to_owned()))?
            }
            crate::diagnostic::fixes::Action::Navigate(_)
            | crate::diagnostic::fixes::Action::Go(_) => {
                return Err(ApiError::Invalid(
                    "the quick fix only jumps to a place".to_owned(),
                ));
            }
        };
        if commands.is_empty() {
            return Err(ApiError::Invalid(
                "the quick fix changes nothing".to_owned(),
            ));
        }
        Ok((title, commands, snapshot, None))
    }

    /// What the quick fix `index` of the diagnostic `id` would change.
    pub fn preview_quick_fix(
        &self,
        id: &str,
        index: usize,
        input: Option<&str>,
    ) -> Result<crate::diagnostic::QuickFixPreview, ApiError> {
        let (label, commands, snapshot, files) = self.plan_quick_fix(id, index, input)?;
        if let Some(step) = files {
            return Ok(crate::diagnostic::external::preview(&snapshot, &step));
        }
        Ok(crate::diagnostic::fixes::preview(
            &snapshot, label, &commands,
        ))
    }

    /// Applies the quick fix `index` of the diagnostic `id` as one transaction with undo.
    pub fn apply_quick_fix(
        &self,
        id: &str,
        index: usize,
        input: Option<&str>,
        expected: RevisionDto,
    ) -> Result<AppliedDto, ApiError> {
        self.inner.tasks.user_input();
        let (label, commands, snapshot, files) = self.plan_quick_fix(id, index, input)?;
        if let Some(step) = files {
            if snapshot.revision() != expected.into() {
                return Err(self.rejected(
                    Rejection::Conflict {
                        expected: expected.into(),
                        current: snapshot.revision(),
                        cause: commands::ConflictCause::HistoryExpired,
                    },
                    &[],
                ));
            }
            self.run_file_step(step)?;
            self.diagnostics_reset();
            return Ok(AppliedDto {
                revision: self.inner.snapshots.latest().revision().into(),
                label,
                effect: true,
                changed_docs: Vec::new(),
                created: Vec::new(),
            });
        }
        self.apply(Transaction {
            label,
            commands,
            expected: expected.into(),
        })
    }
}
