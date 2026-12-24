//! The settings as the UI and the website see them: the schema of every option ([`settings_schema`]) and values in a
//! form that crosses the bridge ([`SettingValueDto`]).

use camino::Utf8Path;
use serde::{Deserialize, Serialize};
use settings::{Applies, Kind, Layer, Spec, Value};
use specta::Type;

use crate::error::ApiError;
use crate::message::{Message, msg};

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
}

impl SettingValueDto {
    /// The value in the shared form, checked against the option `spec`.
    pub(crate) fn into_value(self, spec: &Spec) -> Result<Value, ApiError> {
        let wrong = || ApiError::Invalid(msg!("error-setting-value", key = code(spec.key)));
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
            (Kind::TextList, SettingValueDto::List(list)) => Value::List(list),
            (Kind::TextMap, SettingValueDto::Map(map)) => Value::Map(map),
            _ => return Err(wrong()),
        })
    }

    /// The value as the UI shows it; `None` for kinds that have commands of their own (rules, groups, targets).
    fn of(value: &Value) -> Option<SettingValueDto> {
        Some(match value {
            Value::Bool(on) => SettingValueDto::Bool(*on),
            Value::Int(n) => SettingValueDto::Int(i32::try_from(*n).ok()?),
            Value::Text(text) => SettingValueDto::Text(text.clone()),
            Value::List(list) => SettingValueDto::List(list.clone()),
            Value::Map(map) => SettingValueDto::Map(map.clone()),
            Value::Rules(_) | Value::Flags(_) | Value::Targets(_) => return None,
        })
    }
}

/// One option as the settings dialog and the website describe it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingSpecDto {
    /// The key, with `.` between its tables: `write.read_back`.
    pub key: String,
    /// The form of its value: `bool`, `int`, `millis`, `choice`, `text`, `text-list`, `text-map`, `rules`, `flags`,
    /// `targets`.
    pub kind: String,
    /// The least and greatest valid number, for `int` and `millis`.
    pub range: Option<(i32, i32)>,
    /// The names to choose from, for `choice`.
    pub choices: Vec<String>,
    /// The value without any setting; `None` for kinds with commands of their own.
    pub default: Option<SettingValueDto>,
    /// What it does.
    pub description: Message,
    /// The layers it may be set on: `user`, `project`, `project-local`, `document`.
    pub levels: Vec<String>,
    /// The key of the boolean option that must be on for this one to matter.
    pub when: Option<String>,
    /// How a change takes effect: `on-read`, `push`, `reload`, `restart`.
    pub applies: String,
}

/// `value` for the option `key` on `layer`, checked against the schema; `None` removes it there.
pub(crate) fn checked(
    layer: Layer,
    key: &str,
    value: Option<SettingValueDto>,
) -> Result<Option<Value>, ApiError> {
    let spec = settings::options::spec(key)
        .ok_or_else(|| ApiError::Invalid(msg!("error-no-setting", key = code(key.to_owned()))))?;
    if !spec.levels.allows(layer) || layer == Layer::Default || layer == Layer::Document {
        return Err(ApiError::Invalid(msg!(
            "error-setting-layer",
            key = code(key.to_owned())
        )));
    }
    value.map(|value| value.into_value(spec)).transpose()
}

/// Every option, in the order of the schema.
pub fn settings_schema() -> Vec<SettingSpecDto> {
    settings::SCHEMA.iter().map(spec_dto).collect()
}

/// What `spec` does: the message `option-` and its key with `-` for `.` and `_`.
fn description(spec: &Spec) -> Message {
    Message::new(format!("option-{}", spec.key.replace(['.', '_'], "-")), [])
}

fn spec_dto(spec: &Spec) -> SettingSpecDto {
    let clamp = |n: i64| i32::try_from(n).unwrap_or(if n < 0 { i32::MIN } else { i32::MAX });
    let (kind, range, choices) = match spec.kind {
        Kind::Bool => ("bool", None, Vec::new()),
        Kind::Int { min, max } => ("int", Some((clamp(min), clamp(max))), Vec::new()),
        Kind::Millis { min, max } => ("millis", Some((clamp(min), clamp(max))), Vec::new()),
        Kind::Choice(names) => (
            "choice",
            None,
            names.iter().map(|name| (*name).to_owned()).collect(),
        ),
        Kind::Text => ("text", None, Vec::new()),
        Kind::TextList => ("text-list", None, Vec::new()),
        Kind::TextMap => ("text-map", None, Vec::new()),
        Kind::Rules => ("rules", None, Vec::new()),
        Kind::Flags => ("flags", None, Vec::new()),
        Kind::Targets => ("targets", None, Vec::new()),
    };
    SettingSpecDto {
        key: spec.key.to_owned(),
        kind: kind.to_owned(),
        range,
        choices,
        default: SettingValueDto::of(&(spec.default)()),
        description: description(spec),
        levels: spec
            .levels
            .layers()
            .into_iter()
            .map(layer_name)
            .map(str::to_owned)
            .collect(),
        when: spec.when.map(str::to_owned),
        applies: match spec.applies {
            Applies::OnRead => "on-read",
            Applies::Push => "push",
            Applies::Recheck => "recheck",
            Applies::LoadMissing => "load-missing",
            Applies::Reload => "reload",
            Applies::Restart => "restart",
        }
        .to_owned(),
    }
}

/// How the UI names a layer.
fn layer_name(layer: Layer) -> &'static str {
    match layer {
        Layer::Default => "default",
        Layer::User => "user",
        Layer::Project => "project",
        Layer::ProjectLocal => "project-local",
        Layer::Document => "document",
    }
}

/// Keeps the local project settings of the project in `root` out of version control, as far as Noesis may.
pub(crate) fn ignore_local_settings(root: &Utf8Path) -> Result<(), ApiError> {
    settings::workspace::ignore_local_settings(root)?;
    Ok(())
}
