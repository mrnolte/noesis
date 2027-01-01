//! The settings in effect and how a change takes effect: read again, compared with what was in effect, and applied
//! as the schema says for each changed option; [`Event::SettingsChanged`] names what changed. Every change goes this
//! way, whether it was made here, in another window or in an editor.

use std::sync::{Arc, MutexGuard, PoisonError};

use camino::{Utf8Path, Utf8PathBuf};
use settings::{
    Applies, Change, FileKey, LanguageTarget, Layer, ProjectLayers, Settings, Value, options,
};

use super::{Core, Request};
use crate::diagnostic::language::Targets;
use crate::diagnostic::suppress::SuppressionDto;
use crate::dto::AppliedDto;
use crate::error::ApiError;
use crate::event::{
    Event, LanguageChanged, NamesChanged, OrderChanged, ProjectRenamed, SettingsChanged,
};
use crate::message::msg;
use crate::project::ProjectState;
use crate::settings_checks::CHECKS;
use crate::settings_dto::{
    SettingChangeDto, SettingValueDto, SettingsStateDto, checked, checked_entry,
};
use crate::view::Order;

/// Hands one option to its part with its value in `after`.
type Push = fn(&Core, &Settings);

/// The handler of each option that applies by [`Applies::Push`]; every such option has exactly one.
const PUSHED: &[(&str, Push)] = &[
    (options::EDITOR_UNDO_DEPTH.key(), |core, after| {
        let depth = after.get(&options::EDITOR_UNDO_DEPTH);
        // Without a writer the core has stopped; nothing is left to undo.
        let _ = core.send(Request::SetUndoDepth(
            usize::try_from(depth).unwrap_or(usize::MAX),
        ));
    }),
    (options::TASKS_IDLE.key(), |core, after| {
        core.inner.tasks.set_idle(after.get(&options::TASKS_IDLE));
    }),
];

impl Core {
    /// The settings in effect now: the user's, and the open project's.
    pub fn settings(&self) -> Arc<Settings> {
        match self.project() {
            Ok(state) => state.settings(),
            Err(_) => self
                .lock_in_effect()
                .clone()
                .unwrap_or_else(|| Arc::new(self.inner.user_settings.settings())),
        }
    }

    /// The settings as the settings dialog shows them.
    pub fn settings_state(&self) -> SettingsStateDto {
        let state = self.project().ok();
        let settings = match &state {
            Some(state) => state.settings(),
            None => self.settings(),
        };
        let mut shown = SettingsStateDto::of(&settings, state.is_some());
        if let Some(state) = &state {
            let snapshot = self.inner.snapshots.latest();
            shown.add_unusable(Targets::read(state, &snapshot).unusable());
        }
        shown
    }

    fn lock_in_effect(&self) -> MutexGuard<'_, Option<Arc<Settings>>> {
        self.inner
            .in_effect
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads the settings again, the project's files too if `project_files`, and applies what changed. Without a
    /// project, the user's settings alone count. Returns the keys of the options whose value changed.
    pub(crate) fn refresh_settings(&self, project_files: bool) -> Vec<&'static str> {
        let mut in_effect = self.lock_in_effect();
        // Read under the lock: closing refreshes after it, so the last refresh sees the project gone.
        let state = self.project().ok();
        let (before, after) = match &state {
            Some(state) => {
                let session = &state.session;
                let before = session.settings();
                let project = if project_files {
                    state
                        .settings_root()
                        .map(|root| ProjectLayers::read(root, CHECKS))
                } else {
                    before.project().cloned()
                };
                let after = Arc::new(Settings::new(self.inner.user_settings.layer(), project));
                *session
                    .settings
                    .write()
                    .unwrap_or_else(PoisonError::into_inner) = Arc::clone(&after);
                (before, after)
            }
            None => {
                let after = Arc::new(self.inner.user_settings.settings());
                (
                    in_effect.clone().unwrap_or_else(|| Arc::clone(&after)),
                    after,
                )
            }
        };
        // Opening and closing change what counts without a change of the settings: compared with what was
        // pushed, not with the session's.
        self.apply_pushed(in_effect.as_deref(), &after);
        *in_effect = Some(Arc::clone(&after));
        if *after == *before {
            return Vec::new();
        }
        drop(in_effect);
        let changed = after.changed(&before);
        if let Some(state) = &state {
            self.project_settings_changed(state, &before, &after, &changed);
        }
        let layers = after.changed_on_layers(&before);
        if !changed.is_empty() || !layers.is_empty() {
            let owned = |keys: &[&str]| keys.iter().map(|key| (*key).to_owned()).collect();
            self.inner
                .events
                .send(&Event::SettingsChanged(SettingsChanged {
                    keys: owned(&changed),
                    layers: owned(&layers),
                }));
        }
        changed
    }

    /// Hands the options that apply by [`Applies::Push`] to their parts: each that differs between `before` and
    /// `after`, every one without `before`.
    fn apply_pushed(&self, before: Option<&Settings>, after: &Settings) {
        for (key, push) in PUSHED {
            if before.is_none_or(|before| before.value(key) != after.value(key)) {
                push(self, after);
            }
        }
    }

    /// What a change of the open project's settings does to it: its name, its file tree, its documents, its problems.
    fn project_settings_changed(
        &self,
        state: &Arc<ProjectState>,
        before: &Settings,
        after: &Settings,
        changed: &[&'static str],
    ) {
        if changed.contains(&options::PROJECT_NAME.key()) {
            self.inner
                .events
                .send(&Event::ProjectRenamed(ProjectRenamed {
                    name: self.display_name(state),
                }));
        }
        // The cache folder the tree leaves out: the one before comes back, the one now goes.
        let hidden = |settings| crate::files::hidden_cache(&state.root, &state.options, settings);
        let (was, is) = (hidden(before), hidden(after));
        if was != is {
            self.files_changed(&was.into_iter().chain(is).collect());
        }
        let applies = |how: Applies| {
            changed
                .iter()
                .filter_map(|key| options::spec(key))
                .any(|spec| spec.applies == how)
        };
        // Compared with what the project was loaded under: a change while it opened counts once it is open.
        let roots = if applies(Applies::Reload) {
            Some(std::slice::from_ref(&state.root))
        } else if applies(Applies::LoadMissing)
            && !crate::project::web_options(&state.options, after)
                .web
                .offline
        {
            // Resolving again fetches only what is unresolved; loaded web imports stay, also if their cache entry
            // is old.
            Some(&[][..])
        } else {
            None
        };
        if let Some(roots) = roots {
            let options = crate::reload::ReloadOptions {
                discard_unsaved: false,
            };
            match self.reload(roots, &options) {
                Ok(_) | Err(ApiError::NoProject | ApiError::Cancelled | ApiError::Stopped) => {}
                Err(err) => logging::warn!(
                    "files are not read again after a change of the settings",
                    why = err
                ),
            }
        }
        if applies(Applies::Names) {
            self.name_anew();
        }
        if changed.contains(&options::EDITOR_UNDO_DEPTH.key()) {
            // The steps to redo that went may have kept some.
            self.let_go();
        }
        // Also after a reload: one that finds nothing to load leaves the problems as they were. The problems of the
        // settings files themselves are among the project's.
        if applies(Applies::Recheck) || !after.problems().eq(before.problems()) {
            self.diagnostics_reset();
        }
        if changed.contains(&options::LANGUAGE_TARGETS.key()) {
            self.targets_changed(before, after);
        }
        if Order::from_settings(before) != Order::from_settings(after) {
            self.inner.events.send(&Event::OrderChanged(OrderChanged {
                revision: self.inner.snapshots.latest().revision().into(),
            }));
        }
    }

    /// Names the entities of the open project as the settings in effect say; [`Event::NamesChanged`] tells it if they
    /// say anything else than before.
    fn name_anew(&self) {
        // A reload would put its own state in the place of this one.
        let _one = self
            .inner
            .reloading
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        {
            let mut project = self
                .inner
                .project
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let Some(state) = project.as_ref() else {
                return;
            };
            let (names, languages, project_languages) =
                crate::project::naming(&state.settings(), &state.options.system_languages);
            if *names == *state.names {
                return;
            }
            let next = ProjectState {
                names,
                languages,
                project_languages,
                ..ProjectState::clone(state)
            };
            *project = Some(Arc::new(next));
        }
        self.diagnostics_reset();
        self.inner.events.send(&Event::NamesChanged(NamesChanged {
            revision: self.inner.snapshots.latest().revision().into(),
        }));
    }

    /// Checks the ontologies against their targets in `after` and tells the views of each whose targets differ from
    /// those in `before`.
    fn targets_changed(&self, before: &Settings, after: &Settings) {
        // Reloading may have made a new state.
        let Ok(state) = self.project() else {
            return;
        };
        self.check_language(&state, &self.inner.snapshots.latest());
        let (was, is) = (before.language_targets(), after.language_targets());
        for document in &state.documents {
            let file = FileKey::of(&state.root, &document.path);
            let of = |targets: &[LanguageTarget]| targets.iter().find(|t| t.file == file).cloned();
            if of(&was) != of(&is) {
                self.inner
                    .events
                    .send(&Event::LanguageChanged(LanguageChanged {
                        doc: document.id.into(),
                    }));
            }
        }
    }

    /// `changes` of `layer` with the entries of `rendering.names` and the targets that the file has already as it
    /// spells them.
    fn as_spelled(&self, layer: Layer, changes: &mut [Change]) {
        let settings = self.settings();
        for change in changes {
            match &mut change.value {
                Some(Value::List(new)) if change.key == options::RENDERING_NAMES.key() => {
                    if let Some(Value::List(old)) = settings.value_at(change.key, layer) {
                        crate::view::keep_spelling(&old, new);
                    }
                }
                Some(Value::TargetSides(sides)) => {
                    let targets = settings.language_targets();
                    let file = change.entry.as_deref();
                    let Some(old) = targets.iter().find(|t| Some(t.file.as_str()) == file) else {
                        continue;
                    };
                    for (old, new) in [
                        (&old.ontology, &mut sides.ontology),
                        (&old.closure, &mut sides.closure),
                    ] {
                        if let Some(new) = new {
                            let mut texts = old.clone();
                            crate::diagnostic::language::put(&mut texts, new);
                            *new = texts;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Sets the option `key` on `layer` to `value`, or removes it there for `None`, so that the layer before decides
    /// again. A project layer changes as one undoable step; the user layer is written directly, as it belongs to no
    /// project. The change takes effect at once ([`Event::SettingsChanged`]).
    pub fn set_setting(
        &self,
        layer: Layer,
        key: &str,
        value: Option<SettingValueDto>,
    ) -> Result<AppliedDto, ApiError> {
        let mut change = [checked(layer, key, value)?];
        self.as_spelled(layer, &mut change);
        if layer == Layer::User {
            self.inner.user_settings.change_values(&change)?;
            Ok(AppliedDto::none(self.inner.snapshots.latest().revision()))
        } else {
            let state = self.project()?;
            self.change_project_files(&state, &[(layer, change.to_vec())], &[])
        }
    }

    /// Makes `changes` as [`set_setting`](Core::set_setting) does and removes the entries `unsuppress` of the
    /// suppressions (as [`suppressions`](Core::suppressions) gave them; one that is gone already is no error), all or,
    /// if one is not valid, none. `project` is the folder of the project those of project layers and the suppressions
    /// are for, refused if it is not the open one. The user's file is written first; those of the project change as one
    /// undoable step, all or none. A file that cannot be changed (broken, of a newer version) refuses everything before
    /// the first is written; if writing the project's fails all the same, the changes of the user's file stay.
    pub fn change_settings(
        &self,
        project: Option<&Utf8Path>,
        changes: Vec<SettingChangeDto>,
        unsuppress: &[SuppressionDto],
    ) -> Result<AppliedDto, ApiError> {
        let open = self.project().ok();
        let root = open.as_ref().and_then(|state| state.settings_root());
        let changes = changes
            .into_iter()
            .map(|change| {
                let layer = Layer::from(change.layer);
                let change = match &change.entry {
                    Some(name) => checked_entry(layer, root, &change.key, name, change.value)?,
                    None => checked(layer, &change.key, change.value)?,
                };
                Ok((layer, change))
            })
            .collect::<Result<Vec<(Layer, Change)>, ApiError>>()?;
        let of = |wanted: Layer| -> Vec<Change> {
            let mut own: Vec<Change> = changes
                .iter()
                .filter(|(layer, _)| *layer == wanted)
                .map(|(_, change)| change.clone())
                .collect();
            self.as_spelled(wanted, &mut own);
            own
        };
        let of_a_project = |(layer, _): &(Layer, Change)| *layer != Layer::User;
        let state = if !unsuppress.is_empty() || changes.iter().any(of_a_project) {
            let state = self.project()?;
            if project != Some(state.settings_to_change()?) {
                return Err(ApiError::Invalid(msg!("error-other-project")));
            }
            Some(state)
        } else {
            None
        };
        let user = of(Layer::User);
        let of_project: Vec<(Layer, Vec<Change>)> = [Layer::Project, Layer::ProjectLocal]
            .map(|layer| (layer, of(layer)))
            .into_iter()
            .filter(|(_, own)| !own.is_empty())
            .collect();
        // Planned once for nothing but its refusal.
        if !user.is_empty() {
            self.inner.user_settings.plan_values(&user)?;
        }
        if let Some(state) = &state {
            project_plans(state.settings_to_change()?, &of_project, unsuppress)?;
        }
        if !user.is_empty() {
            self.inner.user_settings.change_values(&user)?;
        }
        match state {
            Some(state) => self.change_project_files(&state, &of_project, unsuppress),
            None => Ok(AppliedDto::none(self.inner.snapshots.latest().revision())),
        }
    }

    /// Makes `changes`, those of each project layer, in the files of the project `state` and removes the entries
    /// `unsuppress` of its suppressions, as one undoable step; refused if that project is not open any more.
    fn change_project_files(
        &self,
        state: &ProjectState,
        changes: &[(Layer, Vec<Change>)],
        unsuppress: &[SuppressionDto],
    ) -> Result<AppliedDto, ApiError> {
        let root = state.settings_to_change()?;
        let mut each = changes.iter().flat_map(|(_, own)| own);
        let label = match (each.next(), each.next(), unsuppress) {
            (Some(change), None, []) => {
                let key = match &change.entry {
                    Some(name) => format!("{}.{name}", change.key),
                    None => change.key.to_owned(),
                };
                msg!("undo-change-setting", key = text(key))
            }
            (None, None, [one]) => msg!("undo-unsuppress", rule = text(one.rule.clone())),
            _ => msg!("undo-change-settings"),
        };
        let applied = self.settings_files_step(&state.session, label, || {
            project_plans(root, changes, unsuppress)
        })?;
        // The change is made and undoable; keeping the file out of Git is a help on top that may fail.
        if changes
            .iter()
            .any(|(layer, _)| *layer == Layer::ProjectLocal)
            && let Err(err) = crate::settings_dto::ignore_local_settings(root)
        {
            logging::warn!("cannot keep the local settings out of Git", why = err);
        }
        Ok(applied)
    }
}

/// Plans `changes`, those of each project layer, and the removal of the suppressions `unsuppress` on the files of the
/// project in `root` as they are now, each file with its plan.
fn project_plans(
    root: &Utf8Path,
    changes: &[(Layer, Vec<Change>)],
    unsuppress: &[SuppressionDto],
) -> Result<Vec<(Utf8PathBuf, settings::Planned)>, ApiError> {
    let mut plans = changes
        .iter()
        .map(|(layer, own)| {
            let file = settings_file(root, *layer);
            let planned = settings::plan_values(&file, Some(root), own)?;
            Ok((file, planned))
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    if !unsuppress.is_empty() {
        let shown: Vec<_> = unsuppress
            .iter()
            .map(|shown| (shown.entry(root), shown.index))
            .collect();
        let planned = settings::without_suppressions(root, &shown)?;
        plans.push((root.join(settings::SUPPRESSIONS), planned));
    }
    Ok(plans)
}

/// The file of the project layer `layer` of the project in `root`.
fn settings_file(root: &Utf8Path, layer: Layer) -> Utf8PathBuf {
    root.join(if layer == Layer::ProjectLocal {
        settings::LOCAL_SETTINGS
    } else {
        settings::PROJECT_SETTINGS
    })
}

#[cfg(test)]
mod tests {
    use settings::{Applies, options::SCHEMA};

    use super::PUSHED;

    #[test]
    fn every_pushed_option_has_one_handler() {
        let mut pushed: Vec<&str> = SCHEMA
            .iter()
            .filter(|spec| spec.applies == Applies::Push)
            .map(|spec| spec.key)
            .collect();
        let mut handled: Vec<&str> = PUSHED.iter().map(|(key, _)| *key).collect();
        pushed.sort_unstable();
        handled.sort_unstable();
        assert_eq!(handled, pushed);
    }
}
