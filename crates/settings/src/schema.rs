//! What an option is: its key, kind, default, the layers it may be set on and how a change takes effect.
//! The options themselves are listed once, in [`crate::options`].

use std::marker::PhantomData;

use crate::value::Value;

/// Where a value comes from; a later layer overrides an earlier one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    /// The schema's default.
    Default,
    /// The user's settings, `<config>/noesis/settings.toml`.
    User,
    /// The project's settings, `.noesis/settings.toml`, versioned with the project.
    Project,
    /// The project's settings on this machine, `.noesis/settings.local.toml`, kept out of version control.
    ProjectLocal,
    /// One document's entry `[documents."<file>"]` in the project's settings.
    Document,
}

/// The layers an option may be set on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Levels(u8);

impl Levels {
    /// The user's settings.
    pub const USER: Levels = Levels(1);
    /// The project's settings.
    pub const PROJECT: Levels = Levels(2);
    /// The project's settings on this machine.
    pub const PROJECT_LOCAL: Levels = Levels(4);
    /// One document's entry.
    pub const DOCUMENT: Levels = Levels(8);

    /// Both sets of layers.
    pub const fn and(self, other: Levels) -> Levels {
        Levels(self.0 | other.0)
    }

    /// Whether `layer` is one of them; the default always is.
    pub fn allows(self, layer: Layer) -> bool {
        let bit = match layer {
            Layer::Default => return true,
            Layer::User => Levels::USER,
            Layer::Project => Levels::PROJECT,
            Layer::ProjectLocal => Levels::PROJECT_LOCAL,
            Layer::Document => Levels::DOCUMENT,
        };
        self.0 & bit.0 != 0
    }

    /// The layers, in their order.
    pub fn layers(self) -> Vec<Layer> {
        [
            Layer::User,
            Layer::Project,
            Layer::ProjectLocal,
            Layer::Document,
        ]
        .into_iter()
        .filter(|layer| self.allows(*layer))
        .collect()
    }
}

/// The form of an option's value, and what is valid in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `true` or `false`.
    Bool,
    /// A whole number from `min` to `max`.
    Int {
        /// The least valid value.
        min: i64,
        /// The greatest valid value.
        max: i64,
    },
    /// A duration in whole milliseconds from `min` to `max`.
    Millis {
        /// The least valid value.
        min: i64,
        /// The greatest valid value.
        max: i64,
    },
    /// One of the names.
    Choice(&'static [&'static str]),
    /// A text; spaces around it do not count.
    Text,
    /// Texts in their order; empty ones do not count. A later layer replaces the list.
    TextList,
    /// Texts by name (a table of strings). A later layer overrides single entries.
    TextMap,
    /// Rules on or off or with another severity, by rule id (a table). A later layer overrides single entries.
    Rules,
    /// On or off by name (a table of booleans). A later layer overrides single entries.
    Flags,
    /// Language targets: an array of tables with `file`, `ontology` and `closure`. A later layer replaces the list.
    Targets,
}

impl Kind {
    /// Whether a later layer overrides single entries of the value instead of the whole.
    pub fn merges(self) -> bool {
        matches!(self, Kind::TextMap | Kind::Rules | Kind::Flags)
    }
}

/// How a change of an option takes effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applies {
    /// Read where it is used, so the next use has the new value.
    OnRead,
    /// Handed to a part that does not read settings; the core does that on every change.
    Push,
    /// Filters the problems found: the problems shown are built again, nothing is checked anew.
    Recheck,
    /// May give entities other names: they are named anew, and no file is read again for it.
    Names,
    /// Lets the open project load what it could not: its unresolved imports are resolved again, what is loaded stays.
    LoadMissing,
    /// Changes what is loaded: the project is loaded again.
    Reload,
    /// Takes effect after a restart of Noesis.
    Restart,
}

/// One option.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// The key, with `.` between its tables: `write.read_back`.
    pub key: &'static str,
    /// The form of its value.
    pub kind: Kind,
    /// The value without any setting.
    pub default: fn() -> Value,
    /// The layers it may be set on.
    pub levels: Levels,
    /// The key of a boolean option that must be on for this one to matter (and to show).
    pub when: Option<&'static str>,
    /// How a change takes effect.
    pub applies: Applies,
}

impl Spec {
    /// Whether a change takes effect only after a restart.
    pub fn restart(&self) -> bool {
        self.applies == Applies::Restart
    }
}

/// An option read as `T`. Made only by [`crate::options`], which lists each in [`SCHEMA`](crate::SCHEMA) too.
pub struct Setting<T> {
    spec: Spec,
    default: fn() -> T,
    value: PhantomData<fn() -> T>,
}

impl<T> Setting<T> {
    pub(crate) const fn new(spec: Spec, default: fn() -> T) -> Setting<T> {
        Setting {
            spec,
            default,
            value: PhantomData,
        }
    }

    /// Its default.
    pub fn default_value(&self) -> T {
        (self.default)()
    }

    /// Its key.
    pub const fn key(&self) -> &'static str {
        self.spec.key
    }

    /// Its entry in the schema.
    pub fn spec(&self) -> &Spec {
        &self.spec
    }

    /// The entry in the schema, for the list.
    pub(crate) const fn entry(&self) -> Spec {
        self.spec
    }
}

impl<T> Clone for Setting<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Setting<T> {}

impl<T> std::fmt::Debug for Setting<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.spec.key)
    }
}
