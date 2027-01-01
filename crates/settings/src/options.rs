//! Every option of Noesis, listed once: the list makes both the typed constants and [`SCHEMA`].

use std::collections::BTreeMap;
use std::time::Duration;

use crate::diagnostics::RuleSetting;
use crate::schema::{Applies, Kind, Levels, Setting, Spec};
use crate::value::{SettingValue, TargetEntry, choice};

/// Lists options: each becomes a constant `Setting<T>` and an entry of [`SCHEMA`], so that neither exists without
/// the other.
macro_rules! options {
    ($(
        $(#[$meta:meta])*
        pub const $name:ident : $ty:ty = $default:expr => {
            key: $key:literal,
            kind: $kind:expr,
            levels: $levels:expr,
            applies: $applies:expr,
            $(when: $when:literal,)?
        };
    )*) => {
        $(
            $(#[$meta])*
            pub const $name: Setting<$ty> = Setting::new(Spec {
                key: $key,
                kind: $kind,
                default: || {
                    let value: $ty = $default;
                    SettingValue::to_value(&value)
                },
                levels: $levels,
                when: options!(@when $($when)?),
                applies: $applies,
            }, || $default);
        )*

        /// Every option, in the order of the list.
        pub static SCHEMA: &[Spec] = &[$($name.entry()),*];
    };
    (@when) => { None };
    (@when $when:literal) => { Some($when) };
}

const USER: Levels = Levels::USER;
const PROJECT: Levels = Levels::PROJECT;
const USER_AND_PROJECT: Levels = Levels::USER.and(Levels::PROJECT);
const PROJECT_LOCAL: Levels = Levels::PROJECT_LOCAL;
const PROJECT_AND_LOCAL: Levels = Levels::PROJECT.and(Levels::PROJECT_LOCAL);
const USER_PROJECT_AND_LOCAL: Levels = Levels::USER.and(PROJECT_AND_LOCAL);

choice! {
    /// What to do when a document lacks declarations its format needs to keep what is written.
    pub enum MissingDeclarations {
        /// Ask before adding them.
        Ask = "ask",
        /// Add them without asking.
        Add = "add",
    }
}

choice! {
    /// What to do when RDF would read changed axioms back as other axioms.
    pub enum ReadsDifferently {
        /// Refuse the change.
        Reject = "reject",
        /// Take the axioms as RDF reads them.
        Accept = "accept",
    }
}

choice! {
    /// Who asks about unsaved text when a project window closes together with its editor windows (closing the
    /// window, closing or replacing its project, „Exit“).
    pub enum UnsavedOnClose {
        /// Every editor window asks about its own text, one after the other; then the project window asks about its
        /// own.
        EachWindow = "each_window",
        /// The project window asks once, naming the text of its editor windows too, which save it on „Save All“.
        ProjectWindow = "project_window",
    }
}

choice! {
    /// The color theme of every window.
    pub enum Theme {
        /// As the system says.
        System = "system",
        /// Islands Dark.
        Dark = "dark",
        /// Islands Light.
        Light = "light",
    }
}

choice! {
    /// The language of the user interface; the content of ontologies has its own (`project.languages`).
    pub enum Language {
        /// The language of the system; English where Noesis does not speak it.
        System = "system",
        /// English.
        English = "en",
        /// German.
        German = "de",
    }
}

choice! {
    /// What an ontology or catalog from outside the project does when dropped on the editor.
    pub enum ExternalDrop {
        /// Ask each time.
        Ask = "ask",
        /// Copy it into the project folder and open it there.
        CopyIntoProject = "copy_into_project",
        /// Open it as a project of its own.
        OpenAsProject = "open_as_project",
    }
}

choice! {
    /// How the words of a name join in the IRI fragment of a new entity.
    pub enum Separator {
        /// `CuttingTool`, `hasPart`.
        Camel = "camel",
        /// `Cutting_Tool`, `has_Part`.
        Underscore = "underscore",
    }
}

choice! {
    /// How the first letter of a name is written in the IRI fragment of a new entity.
    pub enum NameCase {
        /// `CuttingTool`.
        Upper = "upper",
        /// `cuttingTool`; an acronym all small.
        Lower = "lower",
        /// As it is typed.
        AsTyped = "as_typed",
    }
}

choice! {
    /// What to do when an entity of the same kind has the IRI made for a new one.
    pub enum Collision {
        /// Make none.
        Block = "block",
        /// Add the smallest number that makes the IRI a new one: `Tool2`.
        Number = "number",
    }
}

choice! {
    /// How the label of a new entity is written.
    pub enum LabelCase {
        /// `Cutting Tool`.
        Title = "title",
        /// `cutting tool`, acronyms stay: `HTTP server`.
        Lower = "lower",
        /// The name as typed, without outer white space.
        AsTyped = "as_typed",
    }
}

choice! {
    /// How the dialog for a new entity shows its IRI.
    pub enum IriDisplay {
        /// With a prefix where one fits.
        Prefixed = "prefixed",
        /// In full.
        Full = "full",
    }
}

choice! {
    /// How tables wider than the view show.
    pub enum WideTables {
        /// Each table scrolls sideways on its own.
        Scroll = "scroll",
        /// Cells wrap; tables take the width of the view.
        Wrap = "wrap",
        /// The whole view scrolls sideways, as wide as its widest table.
        Whole = "whole",
    }
}

choice! {
    /// The order in which the views show rows.
    pub enum RowOrder {
        /// The user's own: annotations by property, as `editor.annotation_order` lists them, everything else by its text.
        Custom = "custom",
        /// As the rows stand in the documents.
        Document = "document",
    }
}

/// The names of `names` as owned texts.
fn texts(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

options! {
    /// The project's display name; unset, the folder's name shows.
    pub const PROJECT_NAME: Option<String> = None => {
        key: "project.name",
        kind: Kind::Text,
        levels: PROJECT,
        applies: Applies::OnRead,
    };

    /// The content languages of the project, in their order.
    pub const PROJECT_LANGUAGES: Vec<String> = Vec::new() => {
        key: "project.languages",
        kind: Kind::TextList,
        levels: PROJECT,
        applies: Applies::Reload,
    };

    /// Files that are not roots of the project; they can still be reached as imports.
    pub const PROJECT_EXCLUDE: Vec<String> = Vec::new() => {
        key: "project.exclude",
        kind: Kind::TextList,
        levels: PROJECT,
        applies: Applies::Reload,
    };

    /// Documents that cannot be changed, by pattern.
    pub const PROJECT_LOCKED: Vec<String> = Vec::new() => {
        key: "project.locked",
        kind: Kind::TextList,
        levels: PROJECT_AND_LOCAL,
        applies: Applies::Reload,
    };

    /// The sources of an entity's name, in their order.
    pub const RENDERING_NAMES: Vec<String> = texts(&[
        "rdfs:label@project",
        "rdfs:label",
        "rdfs:label@interface",
        "rdfs:label@system",
        "rdfs:label@en",
        "skos:prefLabel@project",
        "skos:prefLabel",
        "skos:prefLabel@interface",
        "skos:prefLabel@system",
        "skos:prefLabel@en",
        "fragment",
        "prefixed",
    ]) => {
        key: "rendering.names",
        kind: Kind::TextList,
        levels: USER_AND_PROJECT,
        applies: Applies::Reload,
    };

    /// Whether two entities with the same name take the next source that tells them apart.
    pub const RENDERING_DISAMBIGUATE: bool = true => {
        key: "rendering.disambiguate",
        kind: Kind::Bool,
        levels: USER_AND_PROJECT,
        applies: Applies::Reload,
    };

    /// Whether the name told-apart entities share follows in parentheses.
    pub const RENDERING_SHOW_AMBIGUOUS: bool = true => {
        key: "rendering.show_ambiguous",
        kind: Kind::Bool,
        levels: USER_AND_PROJECT,
        applies: Applies::Reload,
        when: "rendering.disambiguate",
    };

    /// How the words of a new entity's name join in its IRI.
    pub const NEW_ENTITIES_SEPARATOR: Separator = Separator::Camel => {
        key: "new_entities.separator",
        kind: Kind::Choice(<Separator as crate::value::Choice>::NAMES),
        levels: PROJECT,
        applies: Applies::OnRead,
    };

    /// How a new entity's label is written.
    pub const NEW_ENTITIES_LABEL_CASE: LabelCase = LabelCase::Title => {
        key: "new_entities.label_case",
        kind: Kind::Choice(<LabelCase as crate::value::Choice>::NAMES),
        levels: PROJECT,
        applies: Applies::OnRead,
        when: "new_entities.label",
    };

    /// How the dialog for a new entity shows its IRI.
    pub const NEW_ENTITIES_IRI_DISPLAY: IriDisplay = IriDisplay::Prefixed => {
        key: "new_entities.iri_display",
        kind: Kind::Choice(<IriDisplay as crate::value::Choice>::NAMES),
        levels: PROJECT,
        applies: Applies::OnRead,
    };

    /// Where the IRIs of new entities begin.
    pub const NEW_ENTITIES_NAMESPACE: String = String::from("ontology") => {
        key: "new_entities.namespace",
        kind: Kind::Text,
        levels: PROJECT,
        applies: Applies::OnRead,
    };

    /// The namespace of new entities for single ontologies.
    pub const NEW_ENTITIES_NAMESPACES: Vec<(String, String)> = Vec::new() => {
        key: "new_entities.namespaces",
        kind: Kind::TextMap,
        levels: PROJECT,
        applies: Applies::OnRead,
    };

    /// Whether the IRIs of new entities get the next number instead of the name.
    pub const NEW_ENTITIES_AUTO_ID: bool = false => {
        key: "new_entities.auto_id",
        kind: Kind::Bool,
        levels: PROJECT,
        applies: Applies::OnRead,
    };

    /// The first ID of new entities, `MFG_0000001`: what stands before the number, its digits and where counting
    /// starts.
    pub const NEW_ENTITIES_FIRST_ID: Option<String> = None => {
        key: "new_entities.first_id",
        kind: Kind::Text,
        levels: PROJECT,
        applies: Applies::OnRead,
        when: "new_entities.auto_id",
    };

    /// The first ID of new entities for single ontologies.
    pub const NEW_ENTITIES_FIRST_IDS: Vec<(String, String)> = Vec::new() => {
        key: "new_entities.first_ids",
        kind: Kind::TextMap,
        levels: PROJECT,
        applies: Applies::OnRead,
        when: "new_entities.auto_id",
    };

    /// The numbers this person gives, `2000-2999`; it is each one's own, so it is never shared.
    pub const NEW_ENTITIES_ID_RANGE: Option<String> = None => {
        key: "new_entities.id_range",
        kind: Kind::Text,
        levels: PROJECT_LOCAL,
        applies: Applies::OnRead,
        when: "new_entities.auto_id",
    };

    /// How the names of new entities begin in their IRIs, by kind.
    pub const NEW_ENTITIES_NAME_CASE: Vec<(String, String)> = Vec::new() => {
        key: "new_entities.name_case",
        kind: Kind::TextMap,
        levels: PROJECT,
        applies: Applies::OnRead,
    };

    /// What to do when the IRI made for a new entity is taken.
    pub const NEW_ENTITIES_COLLISION: Collision = Collision::Block => {
        key: "new_entities.collision",
        kind: Kind::Choice(<Collision as crate::value::Choice>::NAMES),
        levels: PROJECT,
        applies: Applies::OnRead,
    };

    /// Whether the name of a new entity becomes its label.
    pub const NEW_ENTITIES_LABEL: bool = true => {
        key: "new_entities.label",
        kind: Kind::Bool,
        levels: PROJECT,
        applies: Applies::OnRead,
    };

    /// The language of the labels of new entities; unset, the first content language of the project.
    pub const NEW_ENTITIES_LABEL_LANGUAGE: Option<String> = None => {
        key: "new_entities.label_language",
        kind: Kind::Text,
        levels: PROJECT,
        applies: Applies::OnRead,
        when: "new_entities.label",
    };

    /// Whether new entities name who made them.
    pub const NEW_ENTITIES_CREATOR: bool = false => {
        key: "new_entities.creator",
        kind: Kind::Bool,
        levels: USER_AND_PROJECT,
        applies: Applies::OnRead,
    };

    /// The IRI that stands for the user.
    pub const NEW_ENTITIES_CREATOR_IRI: Option<String> = None => {
        key: "new_entities.creator_iri",
        kind: Kind::Text,
        levels: USER,
        applies: Applies::OnRead,
        when: "new_entities.creator",
    };

    /// Whether new entities say when they were made.
    pub const NEW_ENTITIES_CREATED: bool = false => {
        key: "new_entities.created",
        kind: Kind::Bool,
        levels: USER_AND_PROJECT,
        applies: Applies::OnRead,
    };

    /// The ontologies new entities go to, by kind; the others go to the current one.
    pub const NEW_ENTITIES_TARGETS: Vec<(String, String)> = Vec::new() => {
        key: "new_entities.targets",
        kind: Kind::TextMap,
        levels: PROJECT,
        applies: Applies::OnRead,
    };

    /// Whether what the user says of rules, groups and the unused empty prefix counts in the project.
    pub const DIAGNOSTICS_USER_RULES: bool = true => {
        key: "diagnostics.user_rules",
        kind: Kind::Bool,
        levels: PROJECT,
        applies: Applies::Recheck,
    };

    /// Rules on or off, or with another severity.
    pub const DIAGNOSTICS_RULES: BTreeMap<String, RuleSetting> = BTreeMap::new() => {
        key: "diagnostics.rules",
        kind: Kind::Rules,
        levels: USER_PROJECT_AND_LOCAL,
        applies: Applies::Recheck,
    };

    /// Groups of rules on or off.
    pub const DIAGNOSTICS_GROUPS: BTreeMap<String, bool> = BTreeMap::new() => {
        key: "diagnostics.groups",
        kind: Kind::Flags,
        levels: USER_PROJECT_AND_LOCAL,
        applies: Applies::Recheck,
    };

    /// Whether the empty prefix may be unused, whatever its namespace.
    pub const DIAGNOSTICS_ALLOW_UNUSED_EMPTY_PREFIX: bool = false => {
        key: "diagnostics.allow_unused_empty_prefix",
        kind: Kind::Bool,
        levels: USER_AND_PROJECT,
        applies: Applies::Recheck,
    };

    /// Folders whose files are not checked.
    pub const DIAGNOSTICS_EXCLUDE: Vec<String> = Vec::new() => {
        key: "diagnostics.exclude",
        kind: Kind::TextList,
        levels: PROJECT_AND_LOCAL,
        applies: Applies::Recheck,
    };

    /// The language targets of the ontologies.
    pub const LANGUAGE_TARGETS: Vec<TargetEntry> = Vec::new() => {
        key: "language.target",
        kind: Kind::Targets,
        levels: PROJECT,
        applies: Applies::Recheck,
    };

    /// What to do when a document lacks declarations its format needs.
    pub const WRITE_MISSING_DECLARATIONS: MissingDeclarations = MissingDeclarations::Ask => {
        key: "write.missing_declarations",
        kind: Kind::Choice(<MissingDeclarations as crate::value::Choice>::NAMES),
        levels: USER_AND_PROJECT,
        applies: Applies::OnRead,
    };

    /// What to do when RDF would read changed axioms back as other axioms.
    pub const WRITE_READS_DIFFERENTLY: ReadsDifferently = ReadsDifferently::Reject => {
        key: "write.reads_differently",
        kind: Kind::Choice(<ReadsDifferently as crate::value::Choice>::NAMES),
        levels: USER_AND_PROJECT,
        applies: Applies::OnRead,
    };

    /// Whether a document written anew is read back before it is saved or converted.
    pub const WRITE_READ_BACK: bool = true => {
        key: "write.read_back",
        kind: Kind::Bool,
        levels: USER_AND_PROJECT,
        applies: Applies::OnRead,
    };

    /// Whether read-only documents are mapped to their text only once needed.
    pub const LOAD_MAP_READ_ONLY_ON_DEMAND: bool = true => {
        key: "load.map_read_only_on_demand",
        kind: Kind::Bool,
        levels: USER_AND_PROJECT,
        applies: Applies::OnRead,
    };

    /// Who asks about unsaved text when a project window closes with its editor windows.
    pub const WINDOWS_UNSAVED_ON_CLOSE: UnsavedOnClose = UnsavedOnClose::EachWindow => {
        key: "windows.unsaved_on_close",
        kind: Kind::Choice(<UnsavedOnClose as crate::value::Choice>::NAMES),
        levels: USER,
        applies: Applies::OnRead,
    };

    /// The color theme.
    pub const APPEARANCE_THEME: Theme = Theme::System => {
        key: "appearance.theme",
        kind: Kind::Choice(<Theme as crate::value::Choice>::NAMES),
        levels: USER,
        applies: Applies::OnRead,
    };

    /// The language of the user interface.
    pub const APPEARANCE_LANGUAGE: Language = Language::System => {
        key: "appearance.language",
        kind: Kind::Choice(<Language as crate::value::Choice>::NAMES),
        levels: USER,
        applies: Applies::Names,
    };

    /// Whether tabs, sections and progress bars move; the system's wish for reduced motion counts either way.
    pub const APPEARANCE_ANIMATIONS: bool = true => {
        key: "appearance.animations",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
    };

    /// How many steps undo reaches back.
    pub const EDITOR_UNDO_DEPTH: u32 = 500 => {
        key: "editor.undo_depth",
        kind: Kind::Int { min: 0, max: 10_000 },
        levels: USER,
        applies: Applies::Push,
    };

    /// Whether a selection in a tool window opens the preview tab when none is open.
    pub const EDITOR_PREVIEW_ON_SELECT: bool = false => {
        key: "editor.preview_on_select",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
    };

    /// How tables wider than the view show.
    pub const EDITOR_WIDE_TABLES: WideTables = WideTables::Scroll => {
        key: "editor.wide_tables",
        kind: Kind::Choice(<WideTables as crate::value::Choice>::NAMES),
        levels: USER,
        applies: Applies::OnRead,
    };

    /// The order in which the views show rows.
    pub const EDITOR_ROW_ORDER: RowOrder = RowOrder::Custom => {
        key: "editor.row_order",
        kind: Kind::Choice(<RowOrder as crate::value::Choice>::NAMES),
        levels: USER,
        applies: Applies::OnRead,
    };

    /// The properties whose annotations come first in the user's own order.
    pub const EDITOR_ANNOTATION_ORDER: Vec<String> = texts(&[
        "rdfs:label",
        "rdfs:comment",
        "skos:definition",
        "http://purl.obolibrary.org/obo/IAO_0000115",
    ]) => {
        key: "editor.annotation_order",
        kind: Kind::TextList,
        levels: USER_AND_PROJECT,
        applies: Applies::OnRead,
    };

    /// Whether empty sections take less room.
    pub const EDITOR_COMPACT_EMPTY_SECTIONS: bool = true => {
        key: "editor.compact_empty_sections",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
    };

    /// Whether the entity trees mark where an entity is declared.
    pub const EDITOR_MARK_DECLARED: bool = true => {
        key: "editor.mark_declared",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
    };

    /// How long work in the background pauses after input.
    pub const TASKS_IDLE: Duration = Duration::from_millis(500) => {
        key: "tasks.idle",
        kind: Kind::Millis { min: 0, max: 10_000 },
        levels: USER,
        applies: Applies::Push,
    };

    /// Whether web imports come from the cache only.
    pub const CACHE_OFFLINE: bool = false => {
        key: "cache.offline",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::LoadMissing,
    };

    /// How long a cached web import is used without asking its server again.
    pub const CACHE_MAX_AGE_DAYS: u32 = 7 => {
        key: "cache.max_age_days",
        kind: Kind::Int { min: 0, max: 3650 },
        levels: USER,
        applies: Applies::OnRead,
    };

    /// How long a server of the web may take to answer.
    pub const CACHE_TIMEOUT: Duration = Duration::from_secs(10) => {
        key: "cache.timeout",
        kind: Kind::Millis { min: 1000, max: 600_000 },
        levels: USER,
        applies: Applies::OnRead,
    };

    /// The folder of the cache of web imports; unset, the user's.
    pub const CACHE_FOLDER: Option<String> = None => {
        key: "cache.folder",
        kind: Kind::Text,
        levels: USER,
        applies: Applies::OnRead,
    };

    /// Whether the file tree shows the cache folder where it lies in the project folder.
    pub const FILES_SHOW_CACHE_FOLDER: bool = true => {
        key: "files.show_cache_folder",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
    };

    /// Whether a document is saved when the window loses the focus.
    pub const SAVE_ON_FOCUS_LOSS: bool = true => {
        key: "save.on_focus_loss",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
    };

    /// Whether a document is saved after a quiet time.
    pub const SAVE_AFTER_IDLE: bool = false => {
        key: "save.after_idle",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
    };

    /// The quiet time after which documents are saved.
    pub const SAVE_IDLE_SECONDS: u32 = 15 => {
        key: "save.idle_seconds",
        kind: Kind::Int { min: 1, max: 3600 },
        levels: USER,
        applies: Applies::OnRead,
        when: "save.after_idle",
    };

    /// How long the pointer rests on a reference before its popup opens.
    pub const POPUPS_HOVER_OPEN: Duration = Duration::from_millis(380) => {
        key: "popups.hover_open",
        kind: Kind::Millis { min: 0, max: 5000 },
        levels: USER,
        applies: Applies::OnRead,
    };

    /// How long a popup stays after the pointer left it.
    pub const POPUPS_HOVER_CLOSE: Duration = Duration::from_millis(220) => {
        key: "popups.hover_close",
        kind: Kind::Millis { min: 0, max: 5000 },
        levels: USER,
        applies: Applies::OnRead,
    };

    /// How long the pointer rests on a control before its tooltip shows.
    pub const POPUPS_TOOLTIP: Duration = Duration::from_millis(550) => {
        key: "popups.tooltip",
        kind: Kind::Millis { min: 0, max: 5000 },
        levels: USER,
        applies: Applies::OnRead,
    };

    /// Whether the popup of a problem says what is wrong.
    pub const POPUPS_PROBLEM_TITLE: bool = true => {
        key: "popups.problem_title",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
    };

    /// Whether the popup of a problem says why it is one.
    pub const POPUPS_PROBLEM_EXPLANATION: bool = true => {
        key: "popups.problem_explanation",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
    };

    /// Whether the popup of a problem offers its quick fixes without being asked for them.
    pub const POPUPS_PROBLEM_FIXES: bool = true => {
        key: "popups.problem_fixes",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
    };

    /// How long a notification that needs nothing stays.
    pub const NOTIFICATIONS_INFO_DURATION: Duration = Duration::from_secs(10) => {
        key: "notifications.info_duration",
        kind: Kind::Millis { min: 1000, max: 60_000 },
        levels: USER,
        applies: Applies::OnRead,
    };

    /// What an ontology or catalog from outside the project does when dropped on the editor.
    pub const EDITOR_EXTERNAL_DROP: ExternalDrop = ExternalDrop::Ask => {
        key: "editor.external_drop",
        kind: Kind::Choice(<ExternalDrop as crate::value::Choice>::NAMES),
        levels: USER,
        applies: Applies::OnRead,
    };
}

/// The option with the key `key`.
pub fn spec(key: &str) -> Option<&'static Spec> {
    SCHEMA.iter().find(|spec| spec.key == key)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::Value;
    use crate::schema::Layer;

    #[test]
    fn every_option_has_key_kind_default_levels_and_effect() {
        let mut keys = BTreeSet::new();
        for spec in SCHEMA {
            assert!(keys.insert(spec.key), "{} twice", spec.key);
            assert!(
                spec.key.split('.').count() >= 2
                    && spec.key.split('.').all(|part| !part.is_empty()
                        && part.chars().all(|c| c.is_ascii_lowercase() || c == '_')),
                "{} is no key of a table",
                spec.key
            );
            assert!(
                !spec.levels.layers().is_empty(),
                "{} has no layer",
                spec.key
            );
            assert!(!spec.levels.allows(Layer::Document) || spec.applies != Applies::Reload);
        }
        // No key is a table of another.
        for a in SCHEMA {
            for b in SCHEMA {
                assert!(
                    !b.key.starts_with(&format!("{}.", a.key)),
                    "{} lies in {}",
                    b.key,
                    a.key
                );
            }
        }
        assert!(!keys.contains("version"), "`version` is the file's");
    }

    #[test]
    fn every_default_is_a_valid_value_of_its_kind() {
        for spec in SCHEMA {
            let default = (spec.default)();
            let fits = match (spec.kind, &default) {
                (Kind::Bool, Value::Bool(_)) => true,
                (Kind::Int { min, max } | Kind::Millis { min, max }, Value::Int(n)) => {
                    (min..=max).contains(n)
                }
                (Kind::Choice(names), Value::Text(name)) => names.contains(&name.as_str()),
                (Kind::Text, Value::Text(_))
                | (Kind::TextList, Value::List(_))
                | (Kind::TextMap, Value::Map(_))
                | (Kind::Rules, Value::Rules(_))
                | (Kind::Flags, Value::Flags(_))
                | (Kind::Targets, Value::Targets(_)) => true,
                _ => false,
            };
            assert!(fits, "{}: {default:?} is no {:?}", spec.key, spec.kind);
        }
        assert!(WRITE_READ_BACK.default_value());
        assert_eq!(
            WRITE_READS_DIFFERENTLY.default_value(),
            ReadsDifferently::Reject
        );
        assert_eq!(APPEARANCE_THEME.default_value(), Theme::System);
    }

    #[test]
    fn ui_options_are_user_only() {
        // They belong to the person or the machine: a project would carry them to others.
        let ui = [
            APPEARANCE_THEME.key(),
            APPEARANCE_LANGUAGE.key(),
            APPEARANCE_ANIMATIONS.key(),
            EDITOR_EXTERNAL_DROP.key(),
            EDITOR_PREVIEW_ON_SELECT.key(),
            EDITOR_WIDE_TABLES.key(),
            EDITOR_ROW_ORDER.key(),
            EDITOR_COMPACT_EMPTY_SECTIONS.key(),
            EDITOR_MARK_DECLARED.key(),
            SAVE_ON_FOCUS_LOSS.key(),
            SAVE_AFTER_IDLE.key(),
            SAVE_IDLE_SECONDS.key(),
            POPUPS_HOVER_OPEN.key(),
            POPUPS_HOVER_CLOSE.key(),
            POPUPS_TOOLTIP.key(),
            POPUPS_PROBLEM_TITLE.key(),
            POPUPS_PROBLEM_EXPLANATION.key(),
            POPUPS_PROBLEM_FIXES.key(),
            NOTIFICATIONS_INFO_DURATION.key(),
            CACHE_OFFLINE.key(),
            CACHE_MAX_AGE_DAYS.key(),
            CACHE_TIMEOUT.key(),
            CACHE_FOLDER.key(),
            FILES_SHOW_CACHE_FOLDER.key(),
        ];
        for option in SCHEMA {
            if matches!(option.applies, Applies::Push | Applies::LoadMissing)
                || ui.contains(&option.key)
            {
                assert_eq!(option.levels, Levels::USER, "{}", option.key);
            }
        }
    }

    #[test]
    fn editor_options_are_user_settings_with_defaults() {
        assert_eq!(EDITOR_WIDE_TABLES.default_value(), WideTables::Scroll);
        assert!(EDITOR_COMPACT_EMPTY_SECTIONS.default_value());
        assert!(EDITOR_MARK_DECLARED.default_value());
        for key in [
            EDITOR_WIDE_TABLES.key(),
            EDITOR_COMPACT_EMPTY_SECTIONS.key(),
            EDITOR_MARK_DECLARED.key(),
        ] {
            let option = spec(key).unwrap_or_else(|| panic!("{key} in the schema"));
            assert_eq!(option.levels, Levels::USER, "{key}");
            assert_eq!(option.applies, Applies::OnRead, "{key}");
        }
        assert_eq!(
            <WideTables as crate::value::Choice>::NAMES,
            ["scroll", "wrap", "whole"]
        );
    }

    #[test]
    fn when_names_a_bool_option() {
        for option in SCHEMA {
            if let Some(when) = option.when {
                let other =
                    spec(when).unwrap_or_else(|| panic!("{}: no option {when}", option.key));
                assert_eq!(
                    other.kind,
                    Kind::Bool,
                    "{}: {when} is no boolean",
                    option.key
                );
                assert_ne!(other.key, option.key);
            }
        }
    }
}
