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
            description: $description:literal $(,)?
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
                description: $description,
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
const PROJECT_AND_LOCAL: Levels = Levels::PROJECT.and(Levels::PROJECT_LOCAL);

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
        description: "The name the project shows. Without one, the name of its folder shows.",
    };

    /// The content languages of the project, in their order.
    pub const PROJECT_LANGUAGES: Vec<String> = Vec::new() => {
        key: "project.languages",
        kind: Kind::TextList,
        levels: PROJECT,
        applies: Applies::Reload,
        description: "The languages of the project's content, in their order, as language tags (`en`, `de`). \
            Without any, the languages of the system count.",
    };

    /// Files that are not roots of the project; they can still be reached as imports.
    pub const PROJECT_EXCLUDE: Vec<String> = Vec::new() => {
        key: "project.exclude",
        kind: Kind::TextList,
        levels: PROJECT,
        applies: Applies::Reload,
        description: "Files in the project folder that do not belong to the project. They can still be imported.",
    };

    /// Documents that cannot be changed, by pattern.
    pub const PROJECT_LOCKED: Vec<String> = Vec::new() => {
        key: "project.locked",
        kind: Kind::TextList,
        levels: PROJECT_AND_LOCAL,
        applies: Applies::Reload,
        description: "Documents that stay read-only: a file or folder relative to the project folder, or a folder \
            name without `/`, which matches a folder of that name anywhere.",
    };

    /// The sources of an entity's name, in their order.
    pub const RENDERING_NAMES: Vec<String> = texts(&[
        "rdfs:label@project",
        "rdfs:label",
        "rdfs:label@system",
        "rdfs:label@en",
        "skos:prefLabel@project",
        "skos:prefLabel",
        "skos:prefLabel@system",
        "skos:prefLabel@en",
        "fragment",
        "prefixed",
    ]) => {
        key: "rendering.names",
        kind: Kind::TextList,
        levels: USER_AND_PROJECT,
        applies: Applies::Reload,
        description: "Where the name of an entity comes from, the first source that gives one: `fragment`, \
            `prefixed`, `iri`, or an annotation property (`rdfs:label`, `skos:prefLabel` or an IRI) with `@` and a \
            language tag, `project`, `system` or `*`; without `@`, literals without a tag.",
    };

    /// Whether two entities with the same name take the next source that tells them apart.
    pub const RENDERING_DISAMBIGUATE: bool = true => {
        key: "rendering.disambiguate",
        kind: Kind::Bool,
        levels: USER_AND_PROJECT,
        applies: Applies::Reload,
        description: "Two entities with the same name take, each, the next source that tells them apart.",
    };

    /// Whether the name told-apart entities share follows in parentheses.
    pub const RENDERING_SHOW_AMBIGUOUS: bool = true => {
        key: "rendering.show_ambiguous",
        kind: Kind::Bool,
        levels: USER_AND_PROJECT,
        applies: Applies::Reload,
        when: "rendering.disambiguate",
        description: "The name entities that were told apart share follows in parentheses.",
    };

    /// How the words of a new entity's name join in its IRI.
    pub const NEW_ENTITIES_SEPARATOR: Separator = Separator::Camel => {
        key: "new_entities.separator",
        kind: Kind::Choice(<Separator as crate::value::Choice>::NAMES),
        levels: PROJECT,
        applies: Applies::OnRead,
        description: "How the words of the name of a new entity join in its IRI: `camel` (`CuttingTool`) or \
            `underscore` (`Cutting_Tool`).",
    };

    /// How a new entity's label is written.
    pub const NEW_ENTITIES_LABEL_CASE: LabelCase = LabelCase::Title => {
        key: "new_entities.label_case",
        kind: Kind::Choice(<LabelCase as crate::value::Choice>::NAMES),
        levels: PROJECT,
        applies: Applies::OnRead,
        description: "How the label of a new entity is written: `title` (`Cutting Tool`), `lower` \
            (`cutting tool`) or `as_typed`.",
    };

    /// How the dialog for a new entity shows its IRI.
    pub const NEW_ENTITIES_IRI_DISPLAY: IriDisplay = IriDisplay::Prefixed => {
        key: "new_entities.iri_display",
        kind: Kind::Choice(<IriDisplay as crate::value::Choice>::NAMES),
        levels: PROJECT,
        applies: Applies::OnRead,
        description: "How the dialog for a new entity shows its IRI: `prefixed` or `full`.",
    };

    /// Where the IRIs of new entities begin.
    pub const NEW_ENTITIES_NAMESPACE: String = String::from("ontology") => {
        key: "new_entities.namespace",
        kind: Kind::Text,
        levels: PROJECT,
        applies: Applies::OnRead,
        description: "Where the IRIs of new entities begin: `ontology` (the IRI of the target ontology), an IRI, \
            or a prefix with `:`.",
    };

    /// The namespace of new entities for single ontologies.
    pub const NEW_ENTITIES_NAMESPACES: Vec<(String, String)> = Vec::new() => {
        key: "new_entities.namespaces",
        kind: Kind::TextMap,
        levels: PROJECT,
        applies: Applies::OnRead,
        description: "The namespace of new entities for single ontologies, by ontology IRI, file name, or name \
            without extension; as `new_entities.namespace`.",
    };

    /// Rules on or off, or with another severity.
    pub const DIAGNOSTICS_RULES: BTreeMap<String, RuleSetting> = BTreeMap::new() => {
        key: "diagnostics.rules",
        kind: Kind::Rules,
        levels: PROJECT_AND_LOCAL,
        applies: Applies::Recheck,
        description: "Rules by id: `false` turns one off, `\"Error\"`, `\"Warning\"`, `\"WeakWarning\"` or \
            `\"Info\"` gives it another severity.",
    };

    /// Groups of rules on or off.
    pub const DIAGNOSTICS_GROUPS: BTreeMap<String, bool> = BTreeMap::new() => {
        key: "diagnostics.groups",
        kind: Kind::Flags,
        levels: PROJECT_AND_LOCAL,
        applies: Applies::Recheck,
        description: "Groups of rules by key: `false` turns all rules of the group off.",
    };

    /// Folders whose files are not checked.
    pub const DIAGNOSTICS_EXCLUDE: Vec<String> = Vec::new() => {
        key: "diagnostics.exclude",
        kind: Kind::TextList,
        levels: PROJECT_AND_LOCAL,
        applies: Applies::Recheck,
        description: "Folders whose files are not checked, relative to the project folder; a name without `/` \
            matches a folder of that name anywhere.",
    };

    /// The language targets of the ontologies.
    pub const LANGUAGE_TARGETS: Vec<TargetEntry> = Vec::new() => {
        key: "language.target",
        kind: Kind::Targets,
        levels: PROJECT,
        applies: Applies::Recheck,
        description: "What an ontology and its imports closure should stay within: OWL 2 profiles (`EL`, `QL`, \
            `RL`, `DL`) or a description logic name (`ALC`, `SROIQ(D)`), per file.",
    };

    /// What to do when a document lacks declarations its format needs.
    pub const WRITE_MISSING_DECLARATIONS: MissingDeclarations = MissingDeclarations::Ask => {
        key: "write.missing_declarations",
        kind: Kind::Choice(<MissingDeclarations as crate::value::Choice>::NAMES),
        levels: USER_AND_PROJECT,
        applies: Applies::OnRead,
        description: "When a document lacks declarations its format needs to keep what is written: `ask` before \
            adding them, or `add` them without asking.",
    };

    /// What to do when RDF would read changed axioms back as other axioms.
    pub const WRITE_READS_DIFFERENTLY: ReadsDifferently = ReadsDifferently::Reject => {
        key: "write.reads_differently",
        kind: Kind::Choice(<ReadsDifferently as crate::value::Choice>::NAMES),
        levels: USER_AND_PROJECT,
        applies: Applies::OnRead,
        description: "When Turtle or RDF/XML would read changed axioms back as other axioms (an equivalence of \
            three classes as two of two classes): `reject` the change, or `accept` the axioms as RDF reads them.",
    };

    /// Whether a document written anew is read back before it is saved or converted.
    pub const WRITE_READ_BACK: bool = true => {
        key: "write.read_back",
        kind: Kind::Bool,
        levels: USER_AND_PROJECT,
        applies: Applies::OnRead,
        description: "A document written anew (converted, or saved without its source text) is read back before \
            it is written. Off, a loss or text that does not read goes unnoticed.",
    };

    /// Whether read-only documents are mapped to their text only once needed.
    pub const LOAD_MAP_READ_ONLY_ON_DEMAND: bool = true => {
        key: "load.map_read_only_on_demand",
        kind: Kind::Bool,
        levels: USER_AND_PROJECT,
        applies: Applies::OnRead,
        description: "Read-only imports are mapped to their text only once a view, a jump or a command needs them; \
            until then their problems have no line and syntax errors are missing. Off, every document is mapped in \
            the background after opening.",
    };

    /// Who asks about unsaved text when a project window closes with its editor windows.
    pub const WINDOWS_UNSAVED_ON_CLOSE: UnsavedOnClose = UnsavedOnClose::EachWindow => {
        key: "windows.unsaved_on_close",
        kind: Kind::Choice(<UnsavedOnClose as crate::value::Choice>::NAMES),
        levels: USER,
        applies: Applies::OnRead,
        description: "When a project window closes with its editor windows: `each_window` asks in every editor \
            window about its text, `project_window` asks once for all.",
    };

    /// The color theme.
    pub const APPEARANCE_THEME: Theme = Theme::System => {
        key: "appearance.theme",
        kind: Kind::Choice(<Theme as crate::value::Choice>::NAMES),
        levels: USER,
        applies: Applies::OnRead,
        description: "The color theme of every window: `system`, `dark` or `light`.",
    };

    /// The language of the user interface.
    pub const APPEARANCE_LANGUAGE: Language = Language::System => {
        key: "appearance.language",
        kind: Kind::Choice(<Language as crate::value::Choice>::NAMES),
        levels: USER,
        applies: Applies::OnRead,
        description: "The language of the user interface: `system` (English where Noesis does not speak the \
            language of the system), `en` or `de`. The content of ontologies is not translated.",
    };

    /// How many steps undo reaches back.
    pub const EDITOR_UNDO_DEPTH: u32 = 500 => {
        key: "editor.undo_depth",
        kind: Kind::Int { min: 0, max: 10_000 },
        levels: USER,
        applies: Applies::Push,
        description: "How many steps undo reaches back; 0 turns undo off. Fewer steps drop the oldest at once.",
    };

    /// Whether a selection in a tool window opens the preview tab when none is open.
    pub const EDITOR_PREVIEW_ON_SELECT: bool = false => {
        key: "editor.preview_on_select",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
        description: "A selection in a tool window opens the preview tab when none is open. Off, it opens only on \
            request.",
    };

    /// How tables wider than the view show.
    pub const EDITOR_WIDE_TABLES: WideTables = WideTables::Scroll => {
        key: "editor.wide_tables",
        kind: Kind::Choice(<WideTables as crate::value::Choice>::NAMES),
        levels: USER,
        applies: Applies::OnRead,
        description: "How tables wider than the view show: `scroll` each table sideways, `wrap` the cells, or \
            scroll the `whole` view sideways.",
    };

    /// Whether empty sections take less room.
    pub const EDITOR_COMPACT_EMPTY_SECTIONS: bool = true => {
        key: "editor.compact_empty_sections",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
        description: "Empty sections of the editor take less room: no imports in one line, empty groups without \
            folding. Off, they show like the others.",
    };

    /// Whether the entity trees mark where an entity is declared.
    pub const EDITOR_MARK_DECLARED: bool = true => {
        key: "editor.mark_declared",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
        description: "The entity trees show entities declared in the current ontology in bold, those declared \
            outside its imports closure in italics.",
    };

    /// How long work in the background pauses after input.
    pub const TASKS_IDLE: Duration = Duration::from_millis(500) => {
        key: "tasks.idle",
        kind: Kind::Millis { min: 0, max: 10_000 },
        levels: USER,
        applies: Applies::Push,
        description: "How long work in the background (checks, indexes) pauses after input, in milliseconds.",
    };

    /// Whether web imports come from the cache only.
    pub const CACHE_OFFLINE: bool = false => {
        key: "cache.offline",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::LoadMissing,
        description: "No network access: web imports come from the cache only. Going online loads the web \
            imports that are missing.",
    };

    /// How long a cached web import is used without asking its server again.
    pub const CACHE_MAX_AGE_DAYS: u32 = 7 => {
        key: "cache.max_age_days",
        kind: Kind::Int { min: 0, max: 3650 },
        levels: USER,
        applies: Applies::OnRead,
        description: "How many days a cached web import is used without asking its server again; 0 asks every \
            time.",
    };

    /// How long a server of the web may take to answer.
    pub const CACHE_TIMEOUT: Duration = Duration::from_secs(10) => {
        key: "cache.timeout",
        kind: Kind::Millis { min: 1000, max: 600_000 },
        levels: USER,
        applies: Applies::OnRead,
        description: "How long a server of the web may take to answer, redirects included, and how long it may pause while it sends the content, in milliseconds. The download itself may take longer.",
    };

    /// The folder of the cache of web imports; unset, the user's.
    pub const CACHE_FOLDER: Option<String> = None => {
        key: "cache.folder",
        kind: Kind::Text,
        levels: USER,
        applies: Applies::OnRead,
        description: "The folder of the cache of web imports. Without one, the cache folder of the user.",
    };

    /// Whether a document is saved when the window loses the focus.
    pub const SAVE_ON_FOCUS_LOSS: bool = true => {
        key: "save.on_focus_loss",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
        description: "Changed documents are saved when the window loses the focus.",
    };

    /// Whether a document is saved after a quiet time.
    pub const SAVE_AFTER_IDLE: bool = false => {
        key: "save.after_idle",
        kind: Kind::Bool,
        levels: USER,
        applies: Applies::OnRead,
        description: "Changed documents are saved once nothing changed for `save.idle_seconds`.",
    };

    /// The quiet time after which documents are saved.
    pub const SAVE_IDLE_SECONDS: u32 = 15 => {
        key: "save.idle_seconds",
        kind: Kind::Int { min: 1, max: 3600 },
        levels: USER,
        applies: Applies::OnRead,
        when: "save.after_idle",
        description: "How many seconds without a change pass before changed documents are saved.",
    };

    /// How long the pointer rests on a reference before its popup opens.
    pub const POPUPS_HOVER_OPEN: Duration = Duration::from_millis(380) => {
        key: "popups.hover_open",
        kind: Kind::Millis { min: 0, max: 5000 },
        levels: USER,
        applies: Applies::OnRead,
        description: "How long the pointer rests on a reference before its popup opens, in milliseconds.",
    };

    /// How long a popup stays after the pointer left it.
    pub const POPUPS_HOVER_CLOSE: Duration = Duration::from_millis(220) => {
        key: "popups.hover_close",
        kind: Kind::Millis { min: 0, max: 5000 },
        levels: USER,
        applies: Applies::OnRead,
        description: "How long a popup stays after the pointer left it, in milliseconds.",
    };

    /// How long the pointer rests on a control before its tooltip shows.
    pub const POPUPS_TOOLTIP: Duration = Duration::from_millis(550) => {
        key: "popups.tooltip",
        kind: Kind::Millis { min: 0, max: 5000 },
        levels: USER,
        applies: Applies::OnRead,
        description: "How long the pointer rests on a control before its tooltip shows, in milliseconds.",
    };

    /// How long a notification that needs nothing stays.
    pub const NOTIFICATIONS_INFO_DURATION: Duration = Duration::from_secs(10) => {
        key: "notifications.info_duration",
        kind: Kind::Millis { min: 1000, max: 60_000 },
        levels: USER,
        applies: Applies::OnRead,
        description: "How long a notification that asks for nothing stays, in milliseconds.",
    };

    /// What an ontology or catalog from outside the project does when dropped on the editor.
    pub const EDITOR_EXTERNAL_DROP: ExternalDrop = ExternalDrop::Ask => {
        key: "editor.external_drop",
        kind: Kind::Choice(<ExternalDrop as crate::value::Choice>::NAMES),
        levels: USER,
        applies: Applies::OnRead,
        description: "What an ontology or catalog from outside the project does when dropped on the editor: \
            `ask`, `copy_into_project` or `open_as_project`.",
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
    fn every_option_has_key_kind_default_description_levels_and_effect() {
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
                spec.description.ends_with('.') && spec.description.len() > 20,
                "{} has no description",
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
            EDITOR_EXTERNAL_DROP.key(),
            EDITOR_PREVIEW_ON_SELECT.key(),
            EDITOR_WIDE_TABLES.key(),
            EDITOR_COMPACT_EMPTY_SECTIONS.key(),
            EDITOR_MARK_DECLARED.key(),
            SAVE_ON_FOCUS_LOSS.key(),
            SAVE_AFTER_IDLE.key(),
            SAVE_IDLE_SECONDS.key(),
            POPUPS_HOVER_OPEN.key(),
            POPUPS_HOVER_CLOSE.key(),
            POPUPS_TOOLTIP.key(),
            NOTIFICATIONS_INFO_DURATION.key(),
            CACHE_OFFLINE.key(),
            CACHE_MAX_AGE_DAYS.key(),
            CACHE_TIMEOUT.key(),
            CACHE_FOLDER.key(),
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
