//! The user's settings: one handle per app, made from the file the app names and handed to every core and project,
//! so that nothing else finds or reads the user's settings by itself.

use std::sync::{Arc, Mutex, PoisonError, RwLock, Weak};

use camino::{Utf8Path, Utf8PathBuf};
use settings::{Layer, LayerFile, Setting, SettingValue};

use crate::error::ApiError;
use crate::message::msg;

/// Is told that the user's settings changed.
type Listener = dyn Fn() + Send + Sync;

/// The user's settings file and what it holds now. Clones share it: a change through one, or on disk while it is
/// watched, reaches every holder.
#[derive(Clone, Default)]
pub struct UserSettings {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    /// The file; `None`: no user settings, only the defaults.
    path: Option<Utf8PathBuf>,
    layer: RwLock<Option<Arc<LayerFile>>>,
    listeners: Mutex<Vec<Weak<Listener>>>,
    watcher: Mutex<Option<resolver::watch::Watcher>>,
    /// Serializes reading the file again, so that an older read never replaces a newer one.
    reread: Mutex<()>,
    /// Serializes changes of the file: each reads it, changes its options and replaces it, so that one at a time keeps
    /// every change and never meets another's replacement.
    writing: Mutex<()>,
}

impl std::fmt::Debug for UserSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserSettings")
            .field("path", &self.inner.path)
            .finish_non_exhaustive()
    }
}

impl UserSettings {
    /// No user settings: every option has its default unless a project sets it. What tests and tools take that must
    /// not depend on the user.
    pub fn none() -> UserSettings {
        UserSettings::default()
    }

    /// The user settings in the file `path`, read now.
    pub fn at(path: Utf8PathBuf) -> UserSettings {
        let layer = read(&path);
        UserSettings {
            inner: Arc::new(Inner {
                path: Some(path),
                layer: RwLock::new(Some(Arc::new(layer))),
                ..Inner::default()
            }),
        }
    }

    /// The file, if there are user settings.
    pub fn path(&self) -> Option<&Utf8Path> {
        self.inner.path.as_deref()
    }

    /// What the file holds now; `None` without user settings.
    pub fn layer(&self) -> Option<Arc<LayerFile>> {
        self.inner
            .layer
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Whether the user's file sets the option `key`.
    pub fn is_set(&self, key: &str) -> bool {
        self.settings().value_at(key, Layer::User).is_some()
    }

    /// The settings in effect without a project.
    pub fn settings(&self) -> settings::Settings {
        settings::Settings::new(self.layer(), None)
    }

    /// Watches the file: a change on disk is read and told to the listeners. Its folder is made if it is missing.
    /// Watching ends with the last holder.
    pub fn watch(&self) {
        let Some(path) = self.path() else {
            return;
        };
        let Some(folder) = path.parent() else {
            return;
        };
        if let Err(err) = std::fs::create_dir_all(folder) {
            logging::warn!(
                "cannot make the folder of the user settings; changes on disk go unnoticed",
                folder = folder,
                why = err
            );
            return;
        }
        let weak = Arc::downgrade(&self.inner);
        let watched = path.to_owned();
        let watcher = resolver::watch::Watcher::new(folder, [], move |changes| {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            if changes.noted.contains(&watched) || changes.listed.contains(&watched) {
                UserSettings {
                    inner: Arc::clone(&inner),
                }
                .reread();
            }
            // If every holder lets go meanwhile, this is the last one: dropping the watcher on its own thread would
            // wait for itself.
            std::thread::spawn(move || drop(inner));
        });
        match watcher {
            Ok(mut watcher) => {
                watcher.note([path.to_owned()]);
                *self
                    .inner
                    .watcher
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(watcher);
            }
            Err(err) => {
                logging::warn!(
                    "cannot watch the user settings; changes on disk go unnoticed",
                    why = err
                )
            }
        }
    }

    /// Tells `listener` of every change while it lives.
    pub(crate) fn listen(&self, listener: &Arc<Listener>) {
        let mut listeners = self
            .inner
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        listeners.retain(|l| l.strong_count() > 0);
        listeners.push(Arc::downgrade(listener));
    }

    /// Tells `listener` of every change while it lives; for the app, whose windows show user settings.
    pub fn on_change(
        &self,
        listener: impl Fn() + Send + Sync + 'static,
    ) -> Arc<dyn Fn() + Send + Sync> {
        let listener: Arc<Listener> = Arc::new(listener);
        self.listen(&listener);
        listener
    }

    /// What the windows of the app follow.
    pub fn ui(&self) -> crate::UiSettingsDto {
        crate::UiSettingsDto::of(&self.settings())
    }

    /// Sets the option `key` in the user's file, checked against the schema (`None` removes it, so the default counts
    /// again), reads the file again and tells the listeners.
    pub fn set_value(
        &self,
        key: &str,
        value: Option<crate::SettingValueDto>,
    ) -> Result<(), ApiError> {
        self.change_values(&[crate::settings_dto::checked(Layer::User, key, value)?])
    }

    /// Sets each option of `changes`, checked before, in one write of the user's file (`None` removes it), reads the
    /// file again and tells the listeners.
    pub(crate) fn change_values(&self, changes: &[settings::Change]) -> Result<(), ApiError> {
        self.change(|path| settings::plan_values(path, None, changes))
    }

    /// Whether [`change_values`](Self::change_values) could make `changes` in the file as it is; writes nothing.
    pub(crate) fn plan_values(&self, changes: &[settings::Change]) -> Result<(), ApiError> {
        settings::plan_values(self.path_to_change()?, None, changes)?;
        Ok(())
    }

    /// The user's file, for a change.
    fn path_to_change(&self) -> Result<&Utf8Path, ApiError> {
        self.path()
            .ok_or_else(|| ApiError::Invalid(msg!("error-no-user-settings-to-change")))
    }

    /// Sets `setting` in the user's file (`None` removes it, so the default counts again), reads the file again and
    /// tells the listeners.
    pub fn set<T: SettingValue>(
        &self,
        setting: &Setting<T>,
        value: Option<&T>,
    ) -> Result<(), ApiError> {
        self.change(|path| settings::plan(path, setting, value))
    }

    /// Writes `change` to the option it belongs to; an answer that asks again removes the option, whose default asks.
    pub fn change_ui(&self, change: crate::UiSettingChange) -> Result<(), ApiError> {
        use settings::options;
        match change {
            crate::UiSettingChange::Theme(theme) => {
                self.set(&options::APPEARANCE_THEME, Some(&theme.setting()))
            }
            crate::UiSettingChange::Language(language) => {
                self.set(&options::APPEARANCE_LANGUAGE, Some(&language.setting()))
            }
            crate::UiSettingChange::ExternalDrop(answer) => {
                let kept = crate::ExternalDrop::setting(answer);
                let kept = (kept != options::ExternalDrop::Ask).then_some(kept);
                self.set(&options::EDITOR_EXTERNAL_DROP, kept.as_ref())
            }
            crate::UiSettingChange::Offline(offline) => {
                self.set(&options::CACHE_OFFLINE, Some(&offline))
            }
            crate::UiSettingChange::WideTables(mode) => {
                self.set(&options::EDITOR_WIDE_TABLES, Some(&mode.setting()))
            }
            crate::UiSettingChange::RowOrder(order) => {
                self.set(&options::EDITOR_ROW_ORDER, Some(&order.setting()))
            }
            crate::UiSettingChange::CompactEmptySections(on) => {
                self.set(&options::EDITOR_COMPACT_EMPTY_SECTIONS, Some(&on))
            }
            crate::UiSettingChange::MarkDeclared(on) => {
                self.set(&options::EDITOR_MARK_DECLARED, Some(&on))
            }
            crate::UiSettingChange::ProblemTitle(on) => {
                self.set(&options::POPUPS_PROBLEM_TITLE, Some(&on))
            }
            crate::UiSettingChange::ProblemExplanation(on) => {
                self.set(&options::POPUPS_PROBLEM_EXPLANATION, Some(&on))
            }
            crate::UiSettingChange::ProblemFixes(on) => {
                self.set(&options::POPUPS_PROBLEM_FIXES, Some(&on))
            }
        }
    }

    /// The user's settings file to edit as text; created empty, with its folder, if it is not there yet. A file
    /// that is there stays as it is.
    pub fn file(&self) -> Result<Utf8PathBuf, ApiError> {
        let path = self
            .path()
            .ok_or_else(|| ApiError::Invalid(msg!("error-no-user-settings")))?;
        if !path.exists() {
            let _one = self
                .inner
                .writing
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let absent = |now: Option<&[u8]>| if now.is_some() { Err(()) } else { Ok(()) };
            match atomic_file::write_checked(path, b"", &atomic_file::Policy::PRIVATE, absent) {
                Ok(_) | Err(atomic_file::Error::Refused(())) => {}
                Err(atomic_file::Error::Io(source)) => {
                    return Err(ApiError::Io {
                        path: path.to_owned(),
                        source,
                    });
                }
            }
        }
        Ok(path.to_owned())
    }

    /// The one way to change the user's file, one change at a time: `plan` plans it on the file as it is, which is
    /// written only over the bytes it was planned on; then the file is read again and the listeners hear of it. If
    /// someone else changed the file between planning and writing, it is planned again on what it holds then, so that
    /// their change stays, up to three times; then it fails with [`ApiError::Conflict`].
    fn change(
        &self,
        plan: impl Fn(&Utf8Path) -> Result<settings::Planned, settings::SettingsError>,
    ) -> Result<(), ApiError> {
        const TRIES: usize = 3;
        let path = self.path_to_change()?;
        {
            // One change of this process at a time; other programs are caught by the checked write.
            let _one = self
                .inner
                .writing
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let mut tries = 1;
            loop {
                let planned = plan(path)?;
                tasks::pause::point("user_settings.planned");
                if settings::write_planned(path, &planned, &atomic_file::Policy::PRIVATE)? {
                    break;
                }
                if tries == TRIES {
                    return Err(ApiError::Conflict(path.to_owned()));
                }
                tries += 1;
            }
        }
        self.reread();
        Ok(())
    }

    /// Reads the file again; tells the listeners if what it holds changed.
    pub(crate) fn reread(&self) {
        let Some(path) = self.path() else {
            return;
        };
        let changed = {
            let _one = self
                .inner
                .reread
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let layer = read(path);
            let mut now = self
                .inner
                .layer
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let changed = now.as_deref() != Some(&layer);
            if changed {
                *now = Some(Arc::new(layer));
            }
            changed
        };
        if changed {
            let listeners: Vec<Arc<Listener>> = self
                .inner
                .listeners
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .filter_map(Weak::upgrade)
                .collect();
            for listener in listeners {
                listener();
            }
        }
    }
}

fn read(path: &Utf8Path) -> LayerFile {
    LayerFile::read(path, Layer::User, None, crate::settings_checks::CHECKS)
}
