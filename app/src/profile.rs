//! Where the app keeps what it writes and reads its user settings, and the size of its project windows. By default
//! the folders of the system for the app (data, log, WebView data, web cache, user settings); `--profile=<dir>` moves all
//! of them into one folder, so that a test run leaves the user's state alone and brings its own settings.
//! `--window-size=<w>x<h>` gives the project windows a fixed size.

use std::path::PathBuf;

use camino::{Utf8Path, Utf8PathBuf};
use tauri::{AppHandle, Manager, WebviewWindowBuilder};

/// The options of a start that only the shell needs: the UI never sees them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Launch {
    /// `--profile=<dir>`: everything the app writes goes into this folder.
    pub profile: Option<Utf8PathBuf>,
    /// `--window-size=<w>x<h>`: the inner size of the project windows, in logical pixels.
    pub window_size: Option<WindowSize>,
}

/// The inner size of a window in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowSize {
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

impl WindowSize {
    /// Reads `<w>x<h>` with positive whole numbers, e.g. `1280x800`.
    pub fn parse(text: &str) -> Option<WindowSize> {
        let (width, height) = text.split_once('x')?;
        let width: u32 = width.trim().parse().ok()?;
        let height: u32 = height.trim().parse().ok()?;
        (width > 0 && height > 0).then_some(WindowSize {
            width: f64::from(width),
            height: f64::from(height),
        })
    }
}

/// The folders the app writes to; `None` where the system has none (the app then keeps nothing there).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dirs {
    /// The data folder: user-wide state (recent projects, theme), UI state of single files.
    pub data: Option<PathBuf>,
    /// The log folder.
    pub log: Option<PathBuf>,
    /// The WebView's data (its cache among it); `None` leaves it where Tauri puts it.
    pub webview: Option<PathBuf>,
    /// The cache of ontologies loaded from the web; `None` leaves it to the user's settings and the system.
    pub cache: Option<Utf8PathBuf>,
    /// The user settings file (`settings.toml`).
    pub settings: Option<Utf8PathBuf>,
}

impl Dirs {
    /// The folders for the profile `profile`, else those `system` gives (data, log, user settings). The only place
    /// that asks the system for the app's folders.
    pub fn resolve(
        profile: Option<&Utf8Path>,
        system: impl FnOnce() -> (Option<PathBuf>, Option<PathBuf>, Option<Utf8PathBuf>),
    ) -> Dirs {
        match profile {
            Some(profile) => Dirs {
                data: Some(profile.join("data").into()),
                log: Some(profile.join("log").into()),
                webview: Some(profile.join("webview").into()),
                cache: Some(profile.join("cache")),
                settings: Some(profile.join(api::USER_SETTINGS)),
            },
            None => {
                let (data, log, settings) = system();
                Dirs {
                    data,
                    log,
                    webview: None,
                    cache: None,
                    settings,
                }
            }
        }
    }

    /// The user's settings, read from their file and watched; none without a file.
    pub fn user_settings(&self) -> api::UserSettings {
        let Some(file) = self.settings.clone() else {
            return api::UserSettings::none();
        };
        let settings = api::UserSettings::at(file);
        settings.watch();
        settings
    }

    /// The folders of the app `app` started with `launch`.
    pub fn of(app: &AppHandle, launch: &Launch) -> Dirs {
        Dirs::resolve(launch.profile.as_deref(), || {
            let paths = app.path();
            (
                paths.app_data_dir().ok(),
                paths.app_log_dir().ok(),
                api::user_settings_file(),
            )
        })
    }
}

/// Gives the window of `builder` the WebView data folder of the profile. Every window gets the same one: WebView2
/// shares one browser process per data folder, which the WebDriver of the tests needs to see all windows.
pub(crate) fn webview<'a>(
    app: &AppHandle,
    builder: WebviewWindowBuilder<'a, tauri::Wry, AppHandle>,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    match app
        .try_state::<Dirs>()
        .and_then(|dirs| dirs.webview.clone())
    {
        Some(folder) => builder.data_directory(folder),
        None => builder,
    }
}

/// The size of a project window: `--window-size` if given, else `default`.
pub(crate) fn project_window_size(app: &AppHandle, default: WindowSize) -> WindowSize {
    app.try_state::<Launch>()
        .and_then(|launch| launch.window_size)
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_profile_the_system_folders_apply() {
        let dirs = Dirs::resolve(None, || {
            (
                Some(PathBuf::from("/sys/data")),
                Some(PathBuf::from("/sys/log")),
                Some(Utf8PathBuf::from("/sys/config/settings.toml")),
            )
        });
        assert_eq!(
            dirs,
            Dirs {
                data: Some(PathBuf::from("/sys/data")),
                log: Some(PathBuf::from("/sys/log")),
                webview: None,
                cache: None,
                settings: Some(Utf8PathBuf::from("/sys/config/settings.toml")),
            }
        );
    }

    #[test]
    fn profile_holds_every_folder() {
        let profile = Utf8Path::new("/tmp/p");
        let dirs = Dirs::resolve(Some(profile), || panic!("the system is not asked"));
        let Dirs {
            data,
            log,
            webview,
            cache,
            settings,
        } = &dirs;
        for folder in [data, log, webview] {
            let folder = folder.as_deref().unwrap_or_else(|| panic!("a folder"));
            assert!(folder.starts_with(profile), "{}", folder.display());
        }
        for path in [cache, settings] {
            let path = path.as_deref().unwrap_or_else(|| panic!("a path"));
            assert!(path.starts_with(profile), "{path}");
        }
    }

    #[test]
    fn window_size_parses() {
        assert_eq!(
            WindowSize::parse("1280x800"),
            Some(WindowSize {
                width: 1280.0,
                height: 800.0
            })
        );
        for bad in ["", "1280", "x800", "0x800", "1280x-1", "axb", "1280x800x2"] {
            assert_eq!(WindowSize::parse(bad), None, "{bad}");
        }
    }
}
