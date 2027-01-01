//! The settings as the UI and the website see them: the schema of every option ([`settings_schema`]) and values in a
//! form that crosses the bridge ([`SettingValueDto`]).

use std::collections::BTreeMap;

use camino::Utf8Path;
use model::label::SKOS_PREF_LABEL;
use model::vocab::RDFS_LABEL;
use model::wellformed::is_full_iri;
use serde::{Deserialize, Serialize};
use settings::{
    Applies, At, Change, Choice, FileKey, Kind, LanguageTarget, Layer, NameCase, RuleSetting,
    Settings, Spec, TargetSides, Value, Wrong,
};
use specta::Type;

use crate::diagnostic::language::Unusable;
use crate::error::ApiError;
use crate::language::TargetSide;
use crate::message::{Message, kind_case, msg};
use crate::settings_checks::CHECKS;
use crate::view::{NameLang, NameSource};

/// Where a value is set; a later layer overrides an earlier one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum SettingLayer {
    /// The default of Noesis.
    Default,
    /// The user's settings.
    User,
    /// The project's settings.
    Project,
    /// The project's settings on this machine.
    ProjectLocal,
    /// One document's entry in the project's settings.
    Document,
}

impl From<Layer> for SettingLayer {
    fn from(layer: Layer) -> SettingLayer {
        match layer {
            Layer::Default => SettingLayer::Default,
            Layer::User => SettingLayer::User,
            Layer::Project => SettingLayer::Project,
            Layer::ProjectLocal => SettingLayer::ProjectLocal,
            Layer::Document => SettingLayer::Document,
        }
    }
}

impl From<SettingLayer> for Layer {
    fn from(layer: SettingLayer) -> Layer {
        match layer {
            SettingLayer::Default => Layer::Default,
            SettingLayer::User => Layer::User,
            SettingLayer::Project => Layer::Project,
            SettingLayer::ProjectLocal => Layer::ProjectLocal,
            SettingLayer::Document => Layer::Document,
        }
    }
}

/// A change of one option on one layer, or of one entry of an option that is a table of rules or groups or the language
/// targets.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
pub struct SettingChangeDto {
    /// The layer.
    pub layer: SettingLayer,
    /// The option.
    pub key: String,
    /// The name of the entry, for targets the key of the file; `None` for the option as a whole.
    pub entry: Option<String>,
    /// Its value there, for a rule a switch or the name of a severity; `None` removes it, so that the layer before
    /// decides again.
    pub value: Option<SettingValueDto>,
}

/// A value of an option, as the UI sends and shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "value")]
pub enum SettingValueDto {
    /// On or off.
    Bool(bool),
    /// A whole number, also milliseconds.
    Int(i32),
    /// A text, also the name of a choice.
    Text(String),
    /// Texts in their order.
    List(Vec<String>),
    /// Texts by name, in their order.
    Map(Vec<(String, String)>),
    /// The sources of names in their order.
    Names(Vec<NameSourceDto>),
    /// The language targets of a file, those of the ontology and of its imports closure. Shown, both sides are there; in a
    /// change, one that is `None` stays as the file has it, and an empty one is cleared.
    Targets {
        /// Of the ontology itself.
        ontology: Option<Vec<String>>,
        /// Of its imports closure.
        closure: Option<Vec<String>>,
    },
}

/// A source of names in its parts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "value")]
pub enum NameSourceDto {
    /// `rdfs:label` in a language.
    Label(NameLangDto),
    /// `skos:prefLabel` in a language.
    PrefLabel(NameLangDto),
    /// Another annotation property in a language.
    Property {
        /// The IRI of the property.
        iri: String,
        /// The language.
        lang: NameLangDto,
    },
    /// The part of the IRI after its last `#` or `/`.
    Fragment,
    /// The prefixed name.
    Prefixed,
    /// The whole IRI.
    Iri,
    /// An entry of the file that names no source, as it is written; it cannot be set.
    Unread(String),
}

/// Which literals of a source of names count.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "value")]
pub enum NameLangDto {
    /// Those without a language tag.
    Untagged,
    /// Those in the content languages.
    Project,
    /// Those in the language of the interface.
    Interface,
    /// Those in the languages of the system.
    System,
    /// All.
    Any,
    /// Those with this tag.
    Tag(String),
}

impl NameSourceDto {
    /// The source the entry `entry` of the settings names.
    fn of(entry: &str) -> NameSourceDto {
        let (property, lang) = match NameSource::parse(entry) {
            None => return NameSourceDto::Unread(entry.to_owned()),
            Some(NameSource::Fragment) => return NameSourceDto::Fragment,
            Some(NameSource::Prefixed) => return NameSourceDto::Prefixed,
            Some(NameSource::Iri) => return NameSourceDto::Iri,
            Some(NameSource::Annotation { property, lang }) => (property, lang),
        };
        let lang = match lang {
            NameLang::Untagged => NameLangDto::Untagged,
            NameLang::Project => NameLangDto::Project,
            NameLang::Interface => NameLangDto::Interface,
            NameLang::System => NameLangDto::System,
            NameLang::Any => NameLangDto::Any,
            NameLang::Tag(tag) => NameLangDto::Tag(tag),
        };
        match property.as_str() {
            RDFS_LABEL => NameSourceDto::Label(lang),
            SKOS_PREF_LABEL => NameSourceDto::PrefLabel(lang),
            // One the settings take in brackets only shows in them, as it is to be typed.
            _ if !is_full_iri(&property) => NameSourceDto::Property {
                iri: format!("<{property}>"),
                lang,
            },
            _ => NameSourceDto::Property {
                iri: property,
                lang,
            },
        }
    }

    /// The entry of the settings that names the source, or what does not fit in it.
    fn written(self) -> Result<String, Message> {
        let (property, lang) = match self {
            NameSourceDto::Fragment => return Ok(NameSource::Fragment.written()),
            NameSourceDto::Prefixed => return Ok(NameSource::Prefixed.written()),
            NameSourceDto::Iri => return Ok(NameSource::Iri.written()),
            // The check of the option says what is wrong with it.
            NameSourceDto::Unread(entry) => return Ok(entry),
            NameSourceDto::Label(lang) => (RDFS_LABEL.to_owned(), lang),
            NameSourceDto::PrefLabel(lang) => (SKOS_PREF_LABEL.to_owned(), lang),
            NameSourceDto::Property { iri, lang } => (iri, lang),
        };
        // In brackets, an `@` belongs to the IRI: the language has a place of its own.
        let typed = property.trim();
        let entry = match is_full_iri(typed) && !typed.starts_with('<') {
            true => format!("<{typed}>"),
            false => typed.to_owned(),
        };
        let property = match NameSource::parse(&entry) {
            Some(NameSource::Annotation {
                property,
                lang: NameLang::Untagged,
            }) => property,
            _ if property.trim().is_empty() => return Err(msg!("setting-property-missing")),
            _ => {
                return Err(msg!(
                    "setting-no-property",
                    property = code(property.trim().to_owned())
                ));
            }
        };
        let lang = match lang {
            NameLangDto::Untagged => NameLang::Untagged,
            NameLangDto::Project => NameLang::Project,
            NameLangDto::Interface => NameLang::Interface,
            NameLangDto::System => NameLang::System,
            NameLangDto::Any => NameLang::Any,
            NameLangDto::Tag(tag) => match tag.trim() {
                "" => return Err(msg!("setting-language-missing")),
                tag if model::annotation::is_language_tag(tag) => NameLang::Tag(tag.to_owned()),
                tag => {
                    return Err(crate::refusal::wrong_setting(
                        &settings::Wrong::NoLanguage {
                            key: settings::options::RENDERING_NAMES.key().to_owned(),
                            tag: tag.to_owned(),
                        },
                    ));
                }
            },
        };
        Ok(NameSource::Annotation { property, lang }.written())
    }
}

/// A value to be set, as the core reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingCheckDto {
    /// The value as the settings give it once it is set; `None` if it does not fit.
    pub value: Option<SettingValueDto>,
    /// What does not fit.
    pub faults: Vec<SettingFaultDto>,
}

/// What does not fit in a value to be set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingFaultDto {
    /// The entry of the list or table, counted from 0; `None` for the value as a whole.
    pub index: Option<u32>,
    /// What does not fit.
    pub message: Message,
}

impl SettingFaultDto {
    fn at(index: usize, message: Message) -> SettingFaultDto {
        SettingFaultDto {
            index: u32::try_from(index).ok(),
            message,
        }
    }
}

/// The texts of `list` with their places, without the empty ones, which are no entries.
fn entries(list: Vec<String>) -> (Vec<usize>, Vec<String>) {
    list.into_iter()
        .enumerate()
        .map(|(at, text)| (at, text.trim().to_owned()))
        .filter(|(_, text)| !text.is_empty())
        .unzip()
}

/// The entries of the table `map` of the option `key`, each with a name of its own and a text.
fn named_texts(
    key: &str,
    map: Vec<(String, String)>,
) -> Result<Vec<(String, String)>, Vec<SettingFaultDto>> {
    let mut faults = Vec::new();
    let mut out: Vec<(String, String)> = Vec::new();
    for (at, (name, text)) in map.into_iter().enumerate() {
        let (name, text) = (name.trim().to_owned(), text.trim().to_owned());
        let fault = if name.is_empty() {
            Some(msg!("setting-entry-nameless", key = code(key.to_owned())))
        } else if out.iter().any(|(other, _)| *other == name) {
            Some(msg!(
                "setting-entry-twice",
                name = code(name.clone()),
                key = code(key.to_owned())
            ))
        } else if text.is_empty() {
            Some(msg!(
                "setting-entry-empty",
                name = code(name.clone()),
                key = code(key.to_owned())
            ))
        } else {
            None
        };
        faults.extend(fault.map(|message| SettingFaultDto::at(at, message)));
        out.push((name, text));
    }
    if faults.is_empty() {
        Ok(out)
    } else {
        Err(faults)
    }
}

impl SettingValueDto {
    /// The value in the shared form, checked as reading it from a file does, or everything that does not fit.
    fn into_checked(self, spec: &Spec) -> Result<Value, Vec<SettingFaultDto>> {
        let mut faults = Vec::new();
        // The place each entry of the list was given at.
        let mut places: Option<Vec<usize>> = None;
        let value = match (spec.kind, self) {
            (Kind::TextList, SettingValueDto::List(list)) => {
                let (at, list) = entries(list);
                places = Some(at);
                Value::List(list)
            }
            (Kind::TextList, SettingValueDto::Names(sources))
                if spec.key == settings::options::RENDERING_NAMES.key() =>
            {
                let mut list = Vec::new();
                let mut at = Vec::new();
                for (place, source) in sources.into_iter().enumerate() {
                    match source.written() {
                        Ok(entry) => {
                            list.push(entry);
                            at.push(place);
                        }
                        Err(message) => faults.push(SettingFaultDto::at(place, message)),
                    }
                }
                places = Some(at);
                Value::List(list)
            }
            (Kind::TextMap, SettingValueDto::Map(map)) => Value::Map(named_texts(spec.key, map)?),
            (_, value) => value.into_value(spec).map_err(|message| {
                vec![SettingFaultDto {
                    index: None,
                    message,
                }]
            })?,
        };
        faults.extend(CHECKS.of(spec.key, &value).map(|(at, wrong)| {
            let place = match (&at, &places) {
                (At::Index(at), Some(places)) => places.get(*at).copied(),
                _ => index_in(&value, &at),
            };
            SettingFaultDto {
                index: place.and_then(|at| u32::try_from(at).ok()),
                message: crate::refusal::wrong_setting(&wrong),
            }
        }));
        faults.sort_by_key(|fault| fault.index);
        if faults.is_empty() {
            Ok(value)
        } else {
            Err(faults)
        }
    }

    /// The value of a kind without entries in the shared form, or why it is none.
    fn into_value(self, spec: &Spec) -> Result<Value, Message> {
        Ok(match (spec.kind, self) {
            (Kind::Bool, SettingValueDto::Bool(on)) => Value::Bool(on),
            (Kind::Int { min, max } | Kind::Millis { min, max }, SettingValueDto::Int(n))
                if (min..=max).contains(&i64::from(n)) =>
            {
                Value::Int(i64::from(n))
            }
            (Kind::Choice(names), SettingValueDto::Text(name))
                if names.contains(&name.as_str()) =>
            {
                Value::Text(name)
            }
            (Kind::Text, SettingValueDto::Text(text)) => Value::Text(text.trim().to_owned()),
            _ => return Err(msg!("error-setting-value", key = code(spec.key))),
        })
    }

    /// The value of the option `spec` as the UI shows it; `None` for kinds that show entry by entry (rules, groups,
    /// targets).
    fn of(spec: &Spec, value: &Value) -> Option<SettingValueDto> {
        Some(match value {
            Value::Bool(on) => SettingValueDto::Bool(*on),
            Value::Int(n) => SettingValueDto::Int(i32::try_from(*n).ok()?),
            Value::Text(text) => SettingValueDto::Text(text.clone()),
            Value::List(list) if spec.key == settings::options::RENDERING_NAMES.key() => {
                SettingValueDto::Names(list.iter().map(|entry| NameSourceDto::of(entry)).collect())
            }
            Value::List(list) => SettingValueDto::List(list.clone()),
            Value::Map(map) => SettingValueDto::Map(map.clone()),
            Value::Rules(_) | Value::Flags(_) | Value::Targets(_) | Value::TargetSides(_) => {
                return None;
            }
        })
    }
}

/// The place of `at` among the entries of `value`.
fn index_in(value: &Value, at: &At) -> Option<usize> {
    match (value, at) {
        (_, At::Index(at)) => Some(*at),
        (Value::Map(map), At::Key(name)) => map.iter().position(|(key, _)| key == name),
        _ => None,
    }
}

/// One option as the settings dialog and the website describe it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingSpecDto {
    /// The key, with `.` between its tables: `write.read_back`.
    pub key: String,
    /// The form of its value: `bool`, `int`, `millis`, `choice`, `theme`, `text`, `text-list`, `text-map`, `rules`,
    /// `flags`, `targets`, or a list or table with entries of its own form: `files`, `languages`, `names`,
    /// `namespaces`, `first-ids`, `kind-cases`, `kind-ontologies`.
    pub kind: String,
    /// The least and greatest valid number, for `int` and `millis`.
    pub range: Option<(i32, i32)>,
    /// What its number counts, for `int` and `millis`: „ms“, „days“.
    pub unit: Option<Message>,
    /// The number that means something of its own instead of an amount, and what.
    pub named: Option<SettingNamedDto>,
    /// What to choose from, for `choice` and `theme`, and for the values of `kind-cases`.
    pub choices: Vec<SettingChoiceDto>,
    /// The names the entries of a table can have, for `kind-cases` and `kind-ontologies`; empty where any can be.
    pub names: Vec<SettingChoiceDto>,
    /// The value without any setting; `None` for kinds that show entry by entry.
    pub default: Option<SettingValueDto>,
    /// Its name.
    pub title: Message,
    /// What it does.
    pub description: Message,
    /// The value that risks something, and what.
    pub warning: Option<SettingWarningDto>,
    /// The layers it may be set on.
    pub levels: Vec<SettingLayer>,
    /// The key of the boolean option that must be on for this one to matter.
    pub when: Option<String>,
    /// How a change takes effect: `on-read`, `push`, `recheck`, `load-missing`, `reload`, `restart`.
    pub applies: String,
}

/// A value to choose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingChoiceDto {
    /// The value, as the file has it.
    pub value: String,
    /// Its name.
    pub label: Message,
}

/// A number with a meaning of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingNamedDto {
    /// The number.
    pub value: SettingValueDto,
    /// What it means.
    pub label: Message,
}

/// The options whose 0 is no amount but means something of its own; the words are `option-…-zero`.
const NAMED_ZERO: &[&str] = &[settings::options::CACHE_MAX_AGE_DAYS.key()];

/// A value that risks something.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingWarningDto {
    /// The value.
    pub value: SettingValueDto,
    /// What it risks.
    pub message: Message,
}

/// The switches that risk something when off; the words are `option-…-warning`.
const RISKY_OFF: &[&str] = &[settings::options::WRITE_READ_BACK.key()];

/// What the settings files say now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingsStateDto {
    /// The folder of the project whose settings these are; `None` without a project or for a single file.
    pub project: Option<String>,
    /// The files of the user and of the project.
    pub files: Vec<SettingsFileDto>,
    /// Every option, in the order of the schema.
    pub options: Vec<SettingStateDto>,
}

/// A settings file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingsFileDto {
    /// The layer it is.
    pub layer: SettingLayer,
    /// Its path; `None` where there is none.
    pub path: Option<String>,
    /// Why nothing can be set on the layer; `None` if it can.
    pub locked: Option<Message>,
}

/// What is set for one option.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingStateDto {
    /// The option.
    pub key: String,
    /// Its value in effect; `None` for kinds that show entry by entry.
    pub value: Option<SettingValueDto>,
    /// The layer that value comes from.
    pub origin: SettingLayer,
    /// The layers that set it, in their order, each with its value.
    pub set: Vec<SettingAtDto>,
    /// The entries of a table of rules or groups or of the targets on each layer, also those Noesis does not know.
    pub entries: Vec<SettingEntryDto>,
    /// What is wrong with it in the files.
    pub problems: Vec<SettingProblemDto>,
}

/// The value a layer gives an option.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingAtDto {
    /// The layer.
    pub layer: SettingLayer,
    /// The value.
    pub value: SettingValueDto,
}

/// The value a layer gives an entry of a table or of the targets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingEntryDto {
    /// The layer.
    pub layer: SettingLayer,
    /// The name of the entry: a rule, a group, or the key of a file.
    pub name: String,
    /// The value: whether it is on, for a rule the name of its severity, or the targets.
    pub value: SettingValueDto,
    /// Whether it is about a file outside the project folder: it can only be removed.
    pub outside: bool,
}

/// What is wrong with an option in a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingProblemDto {
    /// The layer of the file.
    pub layer: SettingLayer,
    /// The entry of the value of that layer it is about, counted from 0; `None` for the option as a whole.
    pub index: Option<u32>,
    /// The name of the entry it is about, as [`SettingEntryDto`] has it; `None` for the option as a whole.
    pub entry: Option<String>,
    /// The side of the entry of a language target it is about; `None` for the entry as a whole.
    pub side: Option<TargetSide>,
    /// What is wrong.
    pub message: Message,
}

impl SettingsStateDto {
    /// What `settings` say, with a project open if `project`: one of a single file has no settings of its own.
    pub(crate) fn of(settings: &Settings, project: bool) -> SettingsStateDto {
        let file = |layer: Layer, none: Message| {
            let file = settings.file(layer);
            SettingsFileDto {
                layer: layer.into(),
                path: file.map(|file| file.path().to_string()),
                locked: match file {
                    Some(file) => file.locked_by().map(crate::refusal::wrong_setting),
                    None => Some(none),
                },
            }
        };
        let no_project = if project {
            msg!("settings-of-single-file")
        } else {
            msg!("settings-without-project")
        };
        SettingsStateDto {
            project: settings.project().map(|project| project.root().to_string()),
            files: vec![
                file(Layer::User, msg!("error-no-user-settings")),
                file(Layer::Project, no_project.clone()),
                file(Layer::ProjectLocal, no_project),
            ],
            options: settings::SCHEMA
                .iter()
                .map(|spec| option_state(settings, spec))
                .collect(),
        }
    }
}

impl SettingsStateDto {
    /// Adds the targets that do not apply to the problems.
    pub(crate) fn add_unusable(&mut self, targets: &[Unusable]) {
        let key = settings::options::LANGUAGE_TARGETS.key();
        if let Some(option) = self.options.iter_mut().find(|option| option.key == key) {
            let problem = |unusable: &Unusable| SettingProblemDto {
                layer: SettingLayer::Project,
                index: None,
                entry: Some(unusable.file.to_string()),
                side: unusable.side,
                message: unusable.why.clone(),
            };
            option.problems.extend(targets.iter().map(problem));
        }
    }
}

/// The entries of the table of rules or groups or of the targets `value` in the project folder `root`; none of another
/// value.
fn named_values(root: &Utf8Path, value: &Value) -> Vec<(String, SettingValueDto)> {
    match value {
        Value::Rules(rules) => rules
            .iter()
            .map(|(name, setting)| {
                let value = match setting {
                    RuleSetting::Enabled(on) => SettingValueDto::Bool(*on),
                    RuleSetting::Severity(severity) => SettingValueDto::Text(severity.clone()),
                };
                (name.clone(), value)
            })
            .collect(),
        Value::Flags(flags) => flags
            .iter()
            .map(|(name, on)| (name.clone(), SettingValueDto::Bool(*on)))
            .collect(),
        Value::Targets(targets) => targets
            .iter()
            .map(|entry| {
                let target = LanguageTarget {
                    file: FileKey::of(root, Utf8Path::new(&entry.file)),
                    ontology: entry.ontology.clone(),
                    closure: entry.closure.clone(),
                };
                let (ontology, closure) = crate::diagnostic::language::shown(&target);
                let value = SettingValueDto::Targets {
                    ontology: Some(ontology),
                    closure: Some(closure),
                };
                (target.file.to_string(), value)
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn option_state(settings: &Settings, spec: &Spec) -> SettingStateDto {
    let (value, origin) = settings
        .value(spec.key)
        .unwrap_or_else(|| ((spec.default)(), Layer::Default));
    let root = settings
        .project()
        .map_or(Utf8Path::new(""), |project| project.root());
    SettingStateDto {
        key: spec.key.to_owned(),
        value: SettingValueDto::of(spec, &value),
        origin: origin.into(),
        set: spec
            .levels
            .layers()
            .into_iter()
            .filter_map(|layer| {
                let value = SettingValueDto::of(spec, &settings.value_at(spec.key, layer)?)?;
                let layer = layer.into();
                Some(SettingAtDto { layer, value })
            })
            .collect(),
        entries: spec
            .levels
            .layers()
            .into_iter()
            .filter_map(|layer| Some((layer, settings.value_at(spec.key, layer)?)))
            .flat_map(|(layer, value)| {
                let entry = move |(name, value)| SettingEntryDto {
                    layer: layer.into(),
                    outside: spec.kind == Kind::Targets
                        && !FileKey::of(root, Utf8Path::new(&name)).is_inside(),
                    name,
                    value,
                };
                named_values(root, &value).into_iter().map(entry)
            })
            .collect(),
        problems: settings
            .files()
            .into_iter()
            .flat_map(|file| {
                let value = settings.value_at(spec.key, file.layer());
                file.problems_of(spec.key)
                    .map(move |problem| SettingProblemDto {
                        layer: file.layer().into(),
                        index: value
                            .as_ref()
                            .and_then(|value| index_in(value, &problem.at))
                            .and_then(|at| u32::try_from(at).ok()),
                        entry: match (&problem.at, spec.kind) {
                            (At::Key(name), Kind::Rules | Kind::Flags | Kind::Targets) => {
                                Some(name.clone())
                            }
                            _ => None,
                        },
                        side: match (&problem.wrong, spec.kind) {
                            (Wrong::Entry { name, .. }, Kind::Targets) if name == "ontology" => {
                                Some(TargetSide::Ontology)
                            }
                            (Wrong::Entry { name, .. }, Kind::Targets) if name == "closure" => {
                                Some(TargetSide::Closure)
                            }
                            _ => None,
                        },
                        message: crate::refusal::wrong_setting(&problem.wrong),
                    })
            })
            .collect(),
    }
}

/// The option `key`, if it can be set on `layer`.
fn settable(layer: Layer, key: &str) -> Result<&'static Spec, ApiError> {
    let spec = settings::options::spec(key)
        .ok_or_else(|| ApiError::Invalid(msg!("error-no-setting", key = code(key.to_owned()))))?;
    if !spec.levels.allows(layer) || layer == Layer::Default || layer == Layer::Document {
        return Err(ApiError::Invalid(msg!(
            "error-setting-layer",
            key = code(key.to_owned())
        )));
    }
    Ok(spec)
}

/// The option `key`, if it can be removed on `layer`: in the files of the project whatever belongs there, so that what
/// stands in one of them in vain can go.
fn removable(layer: Layer, key: &str) -> Result<&'static Spec, ApiError> {
    match settings::options::spec(key) {
        Some(spec) if matches!(layer, Layer::Project | Layer::ProjectLocal) => Ok(spec),
        _ => settable(layer, key),
    }
}

/// `value` for the option `key` on `layer`, checked as reading it from a file does; `None` removes it there.
pub(crate) fn checked(
    layer: Layer,
    key: &str,
    value: Option<SettingValueDto>,
) -> Result<Change, ApiError> {
    let Some(value) = value else {
        return Ok(Change::of(removable(layer, key)?.key, None));
    };
    let spec = settable(layer, key)?;
    let value = value.into_checked(spec).map_err(|faults| {
        let first = faults.into_iter().next().map(|fault| fault.message);
        let none = || msg!("error-setting-value", key = code(spec.key));
        ApiError::Invalid(first.unwrap_or_else(none))
    })?;
    Ok(Change::of(spec.key, Some(value)))
}

/// As [`checked`], for the entry `name` of a table of rules or groups or of the targets in the project folder `root`. Any
/// entry can be removed. On the first layer that can set it, a value that says no more than Noesis does by itself
/// removes the entry.
pub(crate) fn checked_entry(
    layer: Layer,
    root: Option<&Utf8Path>,
    key: &str,
    name: &str,
    value: Option<SettingValueDto>,
) -> Result<Change, ApiError> {
    let spec = settable(layer, key)?;
    let name = name.trim();
    if spec.kind == Kind::Targets {
        return checked_targets(spec, root.unwrap_or(Utf8Path::new("")), name, value);
    }
    let rule = |setting| Value::Rules(BTreeMap::from([(name.to_owned(), setting)]));
    // The table with this entry alone, as reading it gives it; the value as it is written; whether it is the default.
    let (table, value, default) = match (spec.kind, value) {
        (Kind::Rules | Kind::Flags, None) => return Ok(Change::entry(spec.key, name, None)),
        (Kind::Flags, Some(SettingValueDto::Bool(on))) => {
            let table = Value::Flags(BTreeMap::from([(name.to_owned(), on)]));
            (table, Value::Bool(on), on)
        }
        (Kind::Rules, Some(SettingValueDto::Bool(on))) => {
            (rule(RuleSetting::Enabled(on)), Value::Bool(on), on)
        }
        (Kind::Rules, Some(SettingValueDto::Text(severity)))
            if settings::SEVERITIES.contains(&severity.as_str()) =>
        {
            let default =
                analysis::rule_info(name).is_some_and(|rule| rule.severity.name() == severity);
            let table = rule(RuleSetting::Severity(severity.clone()));
            (table, Value::Text(severity), default)
        }
        _ => {
            return Err(ApiError::Invalid(msg!(
                "error-setting-value",
                key = code(spec.key)
            )));
        }
    };
    if let Some((_, wrong)) = CHECKS.of(spec.key, &table).next() {
        return Err(ApiError::Invalid(crate::refusal::wrong_setting(&wrong)));
    }
    let says_nothing = default && spec.levels.layers().first() == Some(&layer);
    Ok(Change::entry(
        spec.key,
        name,
        (!says_nothing).then_some(value),
    ))
}

/// The change of the targets of the file `name` in the project folder `root` to `value`; without one the entry goes.
fn checked_targets(
    spec: &'static Spec,
    root: &Utf8Path,
    name: &str,
    value: Option<SettingValueDto>,
) -> Result<Change, ApiError> {
    let key = FileKey::of(root, Utf8Path::new(name));
    let (ontology, closure) = match value {
        None => return Ok(Change::entry(spec.key, key.as_str(), None)),
        Some(SettingValueDto::Targets { ontology, closure }) => (ontology, closure),
        Some(_) => {
            return Err(ApiError::Invalid(msg!(
                "error-setting-value",
                key = code(spec.key)
            )));
        }
    };
    if !key.is_inside() {
        return Err(ApiError::Invalid(msg!(
            "error-outside-project",
            file = file(key.path(root))
        )));
    }
    let written = |side: Option<Vec<String>>| {
        side.map(|texts| crate::diagnostic::language::written(&texts))
            .transpose()
    };
    let sides = TargetSides {
        ontology: written(ontology)?,
        closure: written(closure)?,
    };
    let value = Some(Value::TargetSides(sides));
    Ok(Change::entry(spec.key, key.as_str(), value))
}

/// What setting the option `key` to `value` would come to: the value as the settings then give it, or what does not
/// fit, for every entry.
pub fn check_setting(key: &str, value: SettingValueDto) -> SettingCheckDto {
    let checked = match settings::options::spec(key) {
        Some(spec) => value
            .into_checked(spec)
            .map(|value| SettingValueDto::of(spec, &value)),
        None => Err(vec![SettingFaultDto {
            index: None,
            message: msg!("error-no-setting", key = code(key.to_owned())),
        }]),
    };
    match checked {
        Ok(value) => SettingCheckDto {
            value,
            faults: Vec::new(),
        },
        Err(faults) => SettingCheckDto {
            value: None,
            faults,
        },
    }
}

/// Every option, in the order of the schema.
pub fn settings_schema() -> Vec<SettingSpecDto> {
    settings::SCHEMA.iter().map(spec_dto).collect()
}

/// Words about the option `spec`: the message `option-` and its key, then `part` if it is not empty, with `-` for `.`
/// and `_`. Without a part, what the option does.
fn words(spec: &Spec, part: &str) -> Message {
    let id = format!("option-{}{part}", spec.key).replace(['.', '_'], "-");
    Message::new(id, [])
}

/// What to choose from for `spec`, by the names in the files.
fn choices_of(spec: &Spec, names: &[&str]) -> Vec<SettingChoiceDto> {
    let choice = |name: &&str| SettingChoiceDto {
        value: (*name).to_owned(),
        label: words(spec, &format!("-value-{name}")),
    };
    names.iter().map(choice).collect()
}

/// The form of the entries of the list or table `spec`.
fn entries_kind(spec: &Spec) -> &'static str {
    use settings::options::{
        NEW_ENTITIES_FIRST_IDS, NEW_ENTITIES_NAME_CASE, NEW_ENTITIES_NAMESPACES,
        NEW_ENTITIES_TARGETS, PROJECT_LANGUAGES, RENDERING_NAMES,
    };
    if settings::names_files(spec.key) {
        return "files";
    }
    match spec.key {
        key if key == RENDERING_NAMES.key() => "names",
        key if key == PROJECT_LANGUAGES.key() => "languages",
        key if key == NEW_ENTITIES_NAMESPACES.key() => "namespaces",
        key if key == NEW_ENTITIES_FIRST_IDS.key() => "first-ids",
        key if key == NEW_ENTITIES_NAME_CASE.key() => "kind-cases",
        key if key == NEW_ENTITIES_TARGETS.key() => "kind-ontologies",
        _ if spec.kind == Kind::TextMap => "text-map",
        _ => "text-list",
    }
}

fn spec_dto(spec: &Spec) -> SettingSpecDto {
    let clamp = |n: i64| i32::try_from(n).unwrap_or(if n < 0 { i32::MIN } else { i32::MAX });
    let (kind, range, choices) = match spec.kind {
        Kind::Bool => ("bool", None, Vec::new()),
        Kind::Int { min, max } => ("int", Some((clamp(min), clamp(max))), Vec::new()),
        Kind::Millis { min, max } => ("millis", Some((clamp(min), clamp(max))), Vec::new()),
        Kind::Choice(names) => (
            if spec.key == settings::options::APPEARANCE_THEME.key() {
                "theme"
            } else {
                "choice"
            },
            None,
            choices_of(spec, names),
        ),
        Kind::Text => ("text", None, Vec::new()),
        Kind::TextList | Kind::TextMap => {
            let kind = entries_kind(spec);
            let cases = match kind {
                "kind-cases" => choices_of(spec, NameCase::NAMES),
                _ => Vec::new(),
            };
            (kind, None, cases)
        }
        Kind::Rules => ("rules", None, Vec::new()),
        Kind::Flags => ("flags", None, Vec::new()),
        Kind::Targets => ("targets", None, Vec::new()),
    };
    SettingSpecDto {
        key: spec.key.to_owned(),
        kind: kind.to_owned(),
        range,
        unit: match spec.kind {
            Kind::Millis { .. } => Some(msg!("setting-unit-millis")),
            Kind::Int { .. } => Some(words(spec, "-unit")),
            _ => None,
        },
        named: NAMED_ZERO.contains(&spec.key).then(|| SettingNamedDto {
            value: SettingValueDto::Int(0),
            label: words(spec, "-zero"),
        }),
        choices,
        names: match kind {
            "kind-cases" | "kind-ontologies" => crate::new_entity::kinds()
                .map(|(name, kind)| SettingChoiceDto {
                    value: name.to_owned(),
                    label: msg!("kind-title", kind = case(kind_case(kind))),
                })
                .collect(),
            _ => Vec::new(),
        },
        default: SettingValueDto::of(spec, &(spec.default)()),
        title: words(spec, "-title"),
        description: words(spec, ""),
        warning: RISKY_OFF.contains(&spec.key).then(|| SettingWarningDto {
            value: SettingValueDto::Bool(false),
            message: words(spec, "-warning"),
        }),
        levels: spec
            .levels
            .layers()
            .into_iter()
            .map(SettingLayer::from)
            .collect(),
        when: spec.when.map(str::to_owned),
        applies: match spec.applies {
            Applies::OnRead => "on-read",
            Applies::Push => "push",
            Applies::Recheck => "recheck",
            Applies::Names => "names",
            Applies::LoadMissing => "load-missing",
            Applies::Reload => "reload",
            Applies::Restart => "restart",
        }
        .to_owned(),
    }
}

/// Keeps the local project settings of the project in `root` out of version control, as far as Noesis may.
pub(crate) fn ignore_local_settings(root: &Utf8Path) -> Result<(), ApiError> {
    settings::workspace::ignore_local_settings(root)?;
    Ok(())
}
