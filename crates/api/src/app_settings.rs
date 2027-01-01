//! The user settings that concern the app's own behaviour, for the app, which has no other way to `settings`.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use settings::{Settings, UnsavedOnClose, options};
use specta::Type;

use crate::message::Language;
use crate::save::AutoSave;

/// `windows.unsaved_on_close` in the user settings `settings`.
pub fn unsaved_on_close(settings: &crate::UserSettings) -> UnsavedOnClose {
    settings
        .settings()
        .get(&settings::options::WINDOWS_UNSAVED_ON_CLOSE)
}

/// The color theme of every window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum Theme {
    /// As the system says.
    #[default]
    System,
    /// Islands Dark.
    Dark,
    /// Islands Light.
    Light,
}

impl Theme {
    /// The theme the setting `appearance.theme` names.
    pub fn of(setting: options::Theme) -> Theme {
        match setting {
            options::Theme::System => Theme::System,
            options::Theme::Dark => Theme::Dark,
            options::Theme::Light => Theme::Light,
        }
    }

    /// The setting that names this theme.
    pub fn setting(self) -> options::Theme {
        match self {
            Theme::System => options::Theme::System,
            Theme::Dark => options::Theme::Dark,
            Theme::Light => options::Theme::Light,
        }
    }
}

/// The language of the user interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum LanguageChoice {
    /// The first language of the system Noesis speaks, else English.
    #[default]
    System,
    /// English.
    English,
    /// German.
    German,
}

impl LanguageChoice {
    /// The choice the setting `appearance.language` names.
    pub fn of(setting: options::Language) -> LanguageChoice {
        match setting {
            options::Language::System => LanguageChoice::System,
            options::Language::English => LanguageChoice::English,
            options::Language::German => LanguageChoice::German,
        }
    }

    /// The language it means on a system that prefers the languages `system` (tags, the first most): the first of them
    /// Noesis speaks, else English. The windows choose theirs by the same rule (`languageOf`).
    pub fn shown(self, system: &[String]) -> Language {
        match self {
            LanguageChoice::English => Language::English,
            LanguageChoice::German => Language::German,
            LanguageChoice::System => system
                .iter()
                .find_map(|tag| {
                    let primary = tag.split('-').next().unwrap_or_default();
                    Language::ALL
                        .into_iter()
                        .find(|language| language.tag().eq_ignore_ascii_case(primary))
                })
                .unwrap_or_default(),
        }
    }

    /// The setting that names this choice.
    pub fn setting(self) -> options::Language {
        match self {
            LanguageChoice::System => options::Language::System,
            LanguageChoice::English => options::Language::English,
            LanguageChoice::German => options::Language::German,
        }
    }
}

/// How tables wider than the view show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum WideTables {
    /// Each table scrolls sideways on its own.
    #[default]
    Scroll,
    /// Cells wrap; tables take the width of the view.
    Wrap,
    /// The whole view scrolls sideways, as wide as its widest table.
    Whole,
}

impl WideTables {
    /// The mode the setting `editor.wide_tables` names.
    pub fn of(setting: options::WideTables) -> WideTables {
        match setting {
            options::WideTables::Scroll => WideTables::Scroll,
            options::WideTables::Wrap => WideTables::Wrap,
            options::WideTables::Whole => WideTables::Whole,
        }
    }

    /// The setting that names this mode.
    pub fn setting(self) -> options::WideTables {
        match self {
            WideTables::Scroll => options::WideTables::Scroll,
            WideTables::Wrap => options::WideTables::Wrap,
            WideTables::Whole => options::WideTables::Whole,
        }
    }
}

/// The order in which the views show rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum RowOrder {
    /// The user's own: annotations by property, everything else by its text.
    #[default]
    Custom,
    /// As the rows stand in the documents.
    Document,
}

impl RowOrder {
    /// The order the setting `editor.row_order` names.
    pub fn of(setting: options::RowOrder) -> RowOrder {
        match setting {
            options::RowOrder::Custom => RowOrder::Custom,
            options::RowOrder::Document => RowOrder::Document,
        }
    }

    /// The setting that names this order.
    pub fn setting(self) -> options::RowOrder {
        match self {
            RowOrder::Custom => options::RowOrder::Custom,
            RowOrder::Document => options::RowOrder::Document,
        }
    }
}

/// What an ontology or catalog from outside the project does when dropped on the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum ExternalDrop {
    /// Copy it into the project folder and open it there.
    CopyIntoProject,
    /// Open it as a project of its own.
    OpenAsProject,
}

impl ExternalDrop {
    /// The answer the setting `editor.external_drop` keeps; `None`: it asks.
    pub fn of(setting: options::ExternalDrop) -> Option<ExternalDrop> {
        match setting {
            options::ExternalDrop::Ask => None,
            options::ExternalDrop::CopyIntoProject => Some(ExternalDrop::CopyIntoProject),
            options::ExternalDrop::OpenAsProject => Some(ExternalDrop::OpenAsProject),
        }
    }

    /// The setting that keeps `answer`; `None`: ask.
    pub fn setting(answer: Option<ExternalDrop>) -> options::ExternalDrop {
        match answer {
            None => options::ExternalDrop::Ask,
            Some(ExternalDrop::CopyIntoProject) => options::ExternalDrop::CopyIntoProject,
            Some(ExternalDrop::OpenAsProject) => options::ExternalDrop::OpenAsProject,
        }
    }
}

/// A change a window makes to what the windows follow, written to the option it belongs to; the option's key and
/// the names of its values stay here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum UiSettingChange {
    /// The color theme.
    Theme(Theme),
    /// The language of the user interface.
    Language(LanguageChoice),
    /// The answer kept for ontologies and catalogs from outside dropped on the editor; `None` asks again.
    ExternalDrop(Option<ExternalDrop>),
    /// Whether web imports come from the cache only.
    Offline(bool),
    /// How tables wider than the view show.
    WideTables(WideTables),
    /// The order in which the views show rows.
    RowOrder(RowOrder),
    /// Whether empty sections of the editor take less room.
    CompactEmptySections(bool),
    /// Whether the entity trees mark where an entity is declared.
    MarkDeclared(bool),
    /// Whether the popup of a problem says what is wrong.
    ProblemTitle(bool),
    /// Whether the popup of a problem says why it is one.
    ProblemExplanation(bool),
    /// Whether the popup of a problem offers its quick fixes without being asked for them.
    ProblemFixes(bool),
}

/// The user's settings that every window of the app follows, also one without a project: the shell sends them anew
/// when they change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UiSettingsDto {
    /// The color theme.
    pub theme: Theme,
    /// The language of the user interface.
    pub language: LanguageChoice,
    /// Whether the interface moves, unless the system asks for reduced motion.
    pub animations: bool,
    /// The answer kept for ontologies and catalogs from outside dropped on the editor; `None` asks.
    pub external_drop: Option<ExternalDrop>,
    /// When the text tabs save by themselves.
    pub auto_save: AutoSave,
    /// Whether web imports come from the cache only.
    pub offline: bool,
    /// How long the pointer rests on a reference before its popup opens, in milliseconds.
    pub hover_open_ms: u32,
    /// How long a popup stays after the pointer left, in milliseconds.
    pub hover_close_ms: u32,
    /// How long the pointer rests before a tooltip shows, in milliseconds.
    pub tooltip_ms: u32,
    /// How long an information notification shows, in milliseconds.
    pub info_ms: u32,
    /// Whether selecting in a tool window opens the preview tab when none is open.
    pub preview_on_select: bool,
    /// How tables wider than the view show.
    pub wide_tables: WideTables,
    /// The order in which the views show rows.
    pub row_order: RowOrder,
    /// Whether empty sections of the editor take less room.
    pub compact_empty_sections: bool,
    /// Whether the entity trees mark where an entity is declared.
    pub mark_declared: bool,
    /// Whether the popup of a problem says what is wrong.
    pub problem_title: bool,
    /// Whether the popup of a problem says why it is one.
    pub problem_explanation: bool,
    /// Whether the popup of a problem offers its quick fixes without being asked for them.
    pub problem_fixes: bool,
}

impl UiSettingsDto {
    /// What `settings` say.
    pub(crate) fn of(settings: &Settings) -> UiSettingsDto {
        let millis = |duration: Duration| u32::try_from(duration.as_millis()).unwrap_or(u32::MAX);
        UiSettingsDto {
            theme: Theme::of(settings.get(&options::APPEARANCE_THEME)),
            language: LanguageChoice::of(settings.get(&options::APPEARANCE_LANGUAGE)),
            animations: settings.get(&options::APPEARANCE_ANIMATIONS),
            external_drop: ExternalDrop::of(settings.get(&options::EDITOR_EXTERNAL_DROP)),
            auto_save: AutoSave::of(settings),
            offline: settings.get(&options::CACHE_OFFLINE),
            hover_open_ms: millis(settings.get(&options::POPUPS_HOVER_OPEN)),
            hover_close_ms: millis(settings.get(&options::POPUPS_HOVER_CLOSE)),
            tooltip_ms: millis(settings.get(&options::POPUPS_TOOLTIP)),
            info_ms: millis(settings.get(&options::NOTIFICATIONS_INFO_DURATION)),
            preview_on_select: settings.get(&options::EDITOR_PREVIEW_ON_SELECT),
            wide_tables: WideTables::of(settings.get(&options::EDITOR_WIDE_TABLES)),
            row_order: RowOrder::of(settings.get(&options::EDITOR_ROW_ORDER)),
            compact_empty_sections: settings.get(&options::EDITOR_COMPACT_EMPTY_SECTIONS),
            mark_declared: settings.get(&options::EDITOR_MARK_DECLARED),
            problem_title: settings.get(&options::POPUPS_PROBLEM_TITLE),
            problem_explanation: settings.get(&options::POPUPS_PROBLEM_EXPLANATION),
            problem_fixes: settings.get(&options::POPUPS_PROBLEM_FIXES),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_language_of_the_system_noesis_speaks_counts_else_english() {
        let shown = |choice: LanguageChoice, system: &[&str]| {
            let system: Vec<String> = system.iter().map(|tag| (*tag).to_owned()).collect();
            choice.shown(&system).tag()
        };
        assert_eq!(shown(LanguageChoice::System, &["de-DE", "en"]), "de");
        assert_eq!(shown(LanguageChoice::System, &["fr", "en-US", "de"]), "en");
        assert_eq!(shown(LanguageChoice::System, &["fr"]), "en");
        assert_eq!(shown(LanguageChoice::System, &[]), "en");
        assert_eq!(shown(LanguageChoice::English, &["de"]), "en");
        assert_eq!(shown(LanguageChoice::German, &["en"]), "de");
    }

    #[test]
    fn window_values_round_trip_through_their_settings() {
        for theme in [Theme::System, Theme::Dark, Theme::Light] {
            assert_eq!(Theme::of(theme.setting()), theme);
        }
        for language in [
            LanguageChoice::System,
            LanguageChoice::English,
            LanguageChoice::German,
        ] {
            assert_eq!(LanguageChoice::of(language.setting()), language);
        }
        for order in [RowOrder::Custom, RowOrder::Document] {
            assert_eq!(RowOrder::of(order.setting()), order);
        }
        for mode in [WideTables::Scroll, WideTables::Wrap, WideTables::Whole] {
            assert_eq!(WideTables::of(mode.setting()), mode);
        }
        for answer in [
            None,
            Some(ExternalDrop::CopyIntoProject),
            Some(ExternalDrop::OpenAsProject),
        ] {
            assert_eq!(ExternalDrop::of(ExternalDrop::setting(answer)), answer);
        }
        assert_eq!(
            <options::WideTables as settings::Choice>::NAMES.len(),
            3,
            "every setting has its mode"
        );
        assert_eq!(<options::Theme as settings::Choice>::NAMES.len(), 3);
        assert_eq!(<options::Language as settings::Choice>::NAMES.len(), 3);
    }
}
