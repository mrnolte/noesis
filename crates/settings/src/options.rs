//! Every option of Noesis, listed once: the list makes both the typed constants and [`SCHEMA`].

use std::collections::BTreeMap;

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
        applies: Applies::OnRead,
        description: "Rules by id: `false` turns one off, `\"Error\"`, `\"Warning\"`, `\"WeakWarning\"` or \
            `\"Info\"` gives it another severity.",
    };

    /// Groups of rules on or off.
    pub const DIAGNOSTICS_GROUPS: BTreeMap<String, bool> = BTreeMap::new() => {
        key: "diagnostics.groups",
        kind: Kind::Flags,
        levels: PROJECT_AND_LOCAL,
        applies: Applies::OnRead,
        description: "Groups of rules by key: `false` turns all rules of the group off.",
    };

    /// Folders whose files are not checked.
    pub const DIAGNOSTICS_EXCLUDE: Vec<String> = Vec::new() => {
        key: "diagnostics.exclude",
        kind: Kind::TextList,
        levels: PROJECT_AND_LOCAL,
        applies: Applies::OnRead,
        description: "Folders whose files are not checked, relative to the project folder; a name without `/` \
            matches a folder of that name anywhere.",
    };

    /// The language targets of the ontologies.
    pub const LANGUAGE_TARGETS: Vec<TargetEntry> = Vec::new() => {
        key: "language.target",
        kind: Kind::Targets,
        levels: PROJECT,
        applies: Applies::OnRead,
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
        assert_eq!(APPEARANCE_THEME.default_value(), Theme::System);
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
