//! The values of options: one dynamic form ([`Value`]) for files, the schema and the UI, and the typed form each
//! option is read as ([`SettingValue`]).

use std::collections::BTreeMap;
use std::time::Duration;

use crate::diagnostics::RuleSetting;

/// The value of an option in the form every option shares; [`Kind`](crate::Kind) says which form an option takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// `true` or `false`.
    Bool(bool),
    /// A whole number, also a duration in milliseconds.
    Int(i64),
    /// A text, also the name of a choice.
    Text(String),
    /// Texts in their order.
    List(Vec<String>),
    /// Texts by name, in their order.
    Map(Vec<(String, String)>),
    /// What the settings say about rules, by rule id.
    Rules(BTreeMap<String, RuleSetting>),
    /// On or off, by name.
    Flags(BTreeMap<String, bool>),
    /// The language targets, in their order.
    Targets(Vec<TargetEntry>),
    /// What a change sets of the language targets of one file; no option has it.
    TargetSides(TargetSides),
}

/// What a change sets of the language targets of a file: a side that is `None` stays as the settings file has it, an
/// empty one is cleared. A file left without targets has no entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TargetSides {
    /// The targets of the ontology itself.
    pub ontology: Option<Vec<String>>,
    /// The targets of its imports closure.
    pub closure: Option<Vec<String>>,
}

/// One language target as written: the file as the entry names it, the targets of the ontology and of its imports
/// closure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetEntry {
    /// The file, relative to the project folder or absolute.
    pub file: String,
    /// The targets of the ontology itself, in the order written.
    pub ontology: Vec<String>,
    /// The targets of its imports closure.
    pub closure: Vec<String>,
}

mod sealed {
    pub trait Sealed {}
}

/// A type an option is read as. Only `settings` implements it, so that every option has one of the kinds the schema
/// knows.
pub trait SettingValue: sealed::Sealed + Clone + Sized {
    /// The value in the shared form.
    fn to_value(&self) -> Value;
    /// The typed value of `value`; `None` if it is not of this type's form. The schema checked the form when the
    /// file was read, so `None` only comes from a schema that gives this option another kind.
    fn from_value(value: &Value) -> Option<Self>;
}

impl sealed::Sealed for bool {}
impl SettingValue for bool {
    fn to_value(&self) -> Value {
        Value::Bool(*self)
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Bool(on) => Some(*on),
            _ => None,
        }
    }
}

impl sealed::Sealed for u32 {}
impl SettingValue for u32 {
    fn to_value(&self) -> Value {
        Value::Int(i64::from(*self))
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Int(n) => u32::try_from(*n).ok(),
            _ => None,
        }
    }
}

impl sealed::Sealed for Duration {}
/// A duration, written in whole milliseconds.
impl SettingValue for Duration {
    fn to_value(&self) -> Value {
        Value::Int(i64::try_from(self.as_millis()).unwrap_or(i64::MAX))
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Int(ms) => u64::try_from(*ms).ok().map(Duration::from_millis),
            _ => None,
        }
    }
}

impl sealed::Sealed for String {}
impl SettingValue for String {
    fn to_value(&self) -> Value {
        Value::Text(self.clone())
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Text(text) => Some(text.clone()),
            _ => None,
        }
    }
}

impl sealed::Sealed for Option<String> {}
/// A text that may be unset; an unset one is written as no entry.
impl SettingValue for Option<String> {
    fn to_value(&self) -> Value {
        Value::Text(self.clone().unwrap_or_default())
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Text(text) => Some((!text.is_empty()).then(|| text.clone())),
            _ => None,
        }
    }
}

impl sealed::Sealed for Vec<String> {}
impl SettingValue for Vec<String> {
    fn to_value(&self) -> Value {
        Value::List(self.clone())
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::List(list) => Some(list.clone()),
            _ => None,
        }
    }
}

impl sealed::Sealed for Vec<(String, String)> {}
impl SettingValue for Vec<(String, String)> {
    fn to_value(&self) -> Value {
        Value::Map(self.clone())
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Map(map) => Some(map.clone()),
            _ => None,
        }
    }
}

impl sealed::Sealed for BTreeMap<String, RuleSetting> {}
impl SettingValue for BTreeMap<String, RuleSetting> {
    fn to_value(&self) -> Value {
        Value::Rules(self.clone())
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Rules(rules) => Some(rules.clone()),
            _ => None,
        }
    }
}

impl sealed::Sealed for BTreeMap<String, bool> {}
impl SettingValue for BTreeMap<String, bool> {
    fn to_value(&self) -> Value {
        Value::Flags(self.clone())
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Flags(flags) => Some(flags.clone()),
            _ => None,
        }
    }
}

impl sealed::Sealed for Vec<TargetEntry> {}
impl SettingValue for Vec<TargetEntry> {
    fn to_value(&self) -> Value {
        Value::Targets(self.clone())
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Targets(targets) => Some(targets.clone()),
            _ => None,
        }
    }
}

/// A choice among names: an enum whose variants are written as the names of [`Choice::NAMES`], in variant order.
pub trait Choice: Copy + PartialEq + 'static {
    /// The variants, in the order of [`Choice::NAMES`].
    const ALL: &'static [Self];
    /// The name each variant is written as.
    const NAMES: &'static [&'static str];

    /// The name this variant is written as.
    fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .position(|v| *v == self)
            .and_then(|at| Self::NAMES.get(at))
            .copied()
            .unwrap_or_default()
    }

    /// The variant written as `name`.
    fn of_name(name: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .position(|n| *n == name)
            .and_then(|at| Self::ALL.get(at))
            .copied()
    }
}

/// Declares an enum read as a choice among names: `choice! { /// doc  pub enum Name { /// doc  A = "a", … } }`.
macro_rules! choice {
    ($(#[$meta:meta])* pub enum $name:ident { $($(#[$vmeta:meta])* $variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($(#[$vmeta])* $variant),+ }

        impl $crate::value::Choice for $name {
            const ALL: &'static [Self] = &[$($name::$variant),+];
            const NAMES: &'static [&'static str] = &[$($text),+];
        }

        impl $crate::value::sealed_choice::Sealed for $name {}
        impl $crate::value::SettingValue for $name {
            fn to_value(&self) -> $crate::Value {
                $crate::Value::Text($crate::value::Choice::name(*self).to_owned())
            }
            fn from_value(value: &$crate::Value) -> Option<Self> {
                match value {
                    $crate::Value::Text(text) => $crate::value::Choice::of_name(text),
                    _ => None,
                }
            }
        }
    };
}
pub(crate) use choice;

/// Lets [`choice!`] implement the sealed trait from another module of the crate.
pub(crate) mod sealed_choice {
    pub use super::sealed::Sealed;
}
