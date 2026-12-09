//! The settings in effect and how a change takes effect: read again, compared with what was in effect, and applied
//! as the schema says for each changed option; [`Event::SettingsChanged`] names what changed. Every change goes this
//! way, whether it was made here, in another window or in an editor.

use std::sync::{Arc, PoisonError};

use settings::{Applies, Layer, ProjectLayers, Settings};

use super::Core;
use crate::dto::AppliedDto;
use crate::error::ApiError;
use crate::event::{Event, ProjectRenamed, SettingsChanged};
use crate::settings_checks::CHECKS;
use crate::settings_dto::SettingValueDto;

impl Core {
    /// The settings in effect now: the user's, and the open project's.
    pub fn settings(&self) -> Arc<Settings> {
        match self.project() {
            Ok(state) => state.settings(),
            Err(_) => Arc::new(self.inner.user_settings.settings()),
        }
    }

    /// Reads the settings again, the project's files too if `project_files`, and applies what changed. Returns the
    /// keys of the options whose value changed.
    pub(crate) fn refresh_settings(&self, project_files: bool) -> Vec<&'static str> {
        let Ok(state) = self.project() else {
            return Vec::new();
        };
        let session = &state.session;
        let (before, after) = {
            let _one = session
                .settings_refresh
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let before = session.settings();
            let project = if project_files {
                state
                    .settings_root()
                    .map(|root| ProjectLayers::read(root, CHECKS))
            } else {
                before.project().cloned()
            };
            let after = Arc::new(Settings::new(self.inner.user_settings.layer(), project));
            if *after == *before {
                return Vec::new();
            }
            *session
                .settings
                .write()
                .unwrap_or_else(PoisonError::into_inner) = Arc::clone(&after);
            (before, after)
        };
        let changed = after.changed(&before);
        let problems_changed = !after.problems().eq(before.problems());
        if changed.contains(&settings::options::PROJECT_NAME.key()) {
            self.inner
                .events
                .send(&Event::ProjectRenamed(ProjectRenamed {
                    name: self.display_name(&state),
                }));
        }
        let applies = |how: Applies| {
            changed
                .iter()
                .filter_map(|key| settings::options::spec(key))
                .any(|spec| spec.applies == how)
        };
        if applies(Applies::Reload) {
            let options = crate::reload::ReloadOptions {
                discard_unsaved: false,
            };
            match self.reload(std::slice::from_ref(&state.root), &options) {
                Ok(_) | Err(ApiError::NoProject | ApiError::Cancelled | ApiError::Stopped) => {}
                Err(err) => tracing::warn!(%err, "reloading after a change of the settings failed"),
            }
        } else if problems_changed || applies(Applies::OnRead) {
            // Rules, groups, exclusions and targets only filter what was found; the problems of the settings files
            // themselves are among the project's.
            self.diagnostics_reset();
        }
        if !changed.is_empty() {
            self.inner
                .events
                .send(&Event::SettingsChanged(SettingsChanged {
                    keys: changed.iter().map(|key| (*key).to_owned()).collect(),
                }));
        }
        changed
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
        let spec = settings::options::spec(key)
            .ok_or_else(|| ApiError::Invalid(format!("Noesis has no setting `{key}`")))?;
        if !spec.levels.allows(layer) || layer == Layer::Default || layer == Layer::Document {
            return Err(ApiError::Invalid(format!(
                "`{key}` cannot be set on this layer"
            )));
        }
        let value = value.map(|value| value.into_value(spec)).transpose()?;
        match layer {
            Layer::User => {
                let path = self.inner.user_settings.path().ok_or_else(|| {
                    ApiError::Invalid("There are no user settings to change".to_owned())
                })?;
                settings::write_value(path, key, value, &atomic_file::Policy::PRIVATE)?;
                self.inner.user_settings.reread();
                Ok(AppliedDto::none(self.inner.snapshots.latest().revision()))
            }
            _ => {
                let state = self.project()?;
                let root = state.settings_to_change()?;
                let file = root.join(if layer == Layer::ProjectLocal {
                    settings::LOCAL_SETTINGS
                } else {
                    settings::PROJECT_SETTINGS
                });
                let bytes = settings::plan_value(&file, key, value)?;
                let applied = self.settings_step(&file, format!("Change {key}"), bytes)?;
                // The change is made and undoable; keeping the file out of Git is a help on top that may fail.
                if layer == Layer::ProjectLocal
                    && let Err(err) = crate::settings_dto::ignore_local_settings(root)
                {
                    tracing::warn!(%err, "cannot keep the local settings out of Git");
                }
                Ok(applied)
            }
        }
    }
}
