//! What can be wrong in a settings file.

use crate::schema::Layer;

/// Why a file of settings cannot be changed or read whole. Displayed in English; other languages word the variants.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unfit {
    /// It is no TOML, as the parser says.
    #[error("{0}")]
    Toml(String),
    /// The change does not come out as TOML, as the parser says.
    #[error("the change does not come out as TOML: {0}")]
    Change(String),
    /// This entry is no table.
    #[error("{0} must be a table")]
    Table(String),
    /// This entry is no array of tables.
    #[error("{0} must be an array of tables")]
    Tables(String),
    /// This entry is no array.
    #[error("{0} must be an array")]
    Array(String),
    /// An entry of this list to change is not there any more.
    #[error("{0} lost an entry")]
    LostEntry(String),
}

/// What is wrong at a place of a settings file. Displayed in English; other languages word the variants.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Wrong {
    /// The file does not read.
    #[error("The settings file does not read: {0}.")]
    Unreadable(String),
    /// The file is no text.
    #[error("The settings file is no UTF-8 text; its values do not count.")]
    NoUtf8,
    /// The file is no TOML, as the parser says.
    #[error("The settings file is no valid TOML ({0}); its values do not count.")]
    NoToml(String),
    /// The file is of a newer version.
    #[error(
        "The settings file is of version {0}, written by a newer Noesis; what this one knows counts, and it does not \
         change the file."
    )]
    Newer(i64),
    /// The version is none.
    #[error("`version` must be a whole number from 1.")]
    Version,
    /// `documents` is no table.
    #[error("`documents` must be a table of documents.")]
    Documents,
    /// The entry of this document is no table.
    #[error("The entry of the document `{0}` must be a table.")]
    Document(String),
    /// The option cannot be set on the layer.
    #[error("`{key}` cannot be set {}.", place(*.layer))]
    Level {
        /// The option.
        key: String,
        /// The layer.
        layer: Layer,
    },
    /// No option has this key.
    #[error("Noesis has no setting `{0}`.")]
    NoSetting(String),
    /// The value of the option has another form.
    #[error("`{key}` must be {form}.")]
    Form {
        /// The option.
        key: String,
        /// The form it takes.
        form: Form,
    },
    /// An entry of a list is no text.
    #[error("The entries of `{0}` must be texts.")]
    Entries(String),
    /// An entry of a table has another form.
    #[error("`{name}` in `{key}` must be {form}.")]
    Entry {
        /// The option.
        key: String,
        /// The name of the entry.
        name: String,
        /// The form it takes.
        form: Form,
    },
    /// A language target names no file.
    #[error("An entry of `{0}` needs a `file`.")]
    NoFile(String),
    /// A second language target for a file.
    #[error("A second entry of `{key}` for `{file}` does not count.")]
    SecondFile {
        /// The option.
        key: String,
        /// The file.
        file: String,
    },
    /// The cache folder is a relative path.
    #[error(
        "`cache.folder` must be an absolute path; until it is, the cache folder of the user counts."
    )]
    RelativeCacheFolder,
    /// An entry of `rendering.names` names no source.
    #[error(
        "`{0}` in `rendering.names` names no source: `fragment`, `prefixed`, `iri`, or a property with an optional `@` \
         and a language tag, `project`, `interface`, `system` or `*`."
    )]
    NoNameSource(String),
    /// An entry of the option `key` names no annotation property.
    #[error(
        "`{property}` in `{key}` names no annotation property: a full IRI, or a name like `rdfs:label` or \
         `skos:definition`."
    )]
    NoProperty {
        /// The option.
        key: String,
        /// The entry.
        property: String,
    },
    /// An entry of the option `key` is no language tag.
    #[error("`{tag}` in `{key}` is no language tag, like `en` or `de-CH`.")]
    NoLanguage {
        /// The option.
        key: String,
        /// The entry.
        tag: String,
    },
    /// An entry of the option `key` can be no namespace.
    #[error(
        "`{namespace}` in `{key}` is no namespace: `ontology`, an absolute IRI, or a prefix like `ex:`."
    )]
    NoNamespace {
        /// The option.
        key: String,
        /// The entry.
        namespace: String,
    },
    /// The value of the option `key` is no absolute IRI.
    #[error("`{iri}` in `{key}` is no absolute IRI, like `https://orcid.org/0000-0002-1825-0097`.")]
    NoIri {
        /// The option.
        key: String,
        /// The value.
        iri: String,
    },
    /// An entry of the option `key` is no first ID.
    #[error("`{id}` in `{key}` is no first ID, like `MFG_0000001`.")]
    NoFirstId {
        /// The option.
        key: String,
        /// The entry.
        id: String,
    },
    /// The value of the option `key` is no range of numbers.
    #[error("`{range}` in `{key}` is no range, like `2000-2999`.")]
    NoRange {
        /// The option.
        key: String,
        /// The value.
        range: String,
    },
    /// An entry of the table `key` is for no kind of entity.
    #[error(
        "`{name}` in `{key}` is no kind of entity: `class`, `object_property`, `data_property`, `annotation_property`, \
         `individual` or `datatype`."
    )]
    NoKind {
        /// The option.
        key: String,
        /// The name of the entry.
        name: String,
    },
    /// No rule has this id.
    #[error("Noesis has no rule `{0}`.")]
    NoRule(String),
    /// No group of rules has this key.
    #[error("Noesis has no group of rules `{0}`.")]
    NoGroup(String),
}

/// The form a value takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Form {
    /// `true` or `false`.
    Bool,
    /// A whole number in these limits.
    Int {
        /// The least.
        min: i64,
        /// The greatest.
        max: i64,
        /// Whether it counts milliseconds.
        millis: bool,
    },
    /// One of these names.
    Choice(&'static [&'static str]),
    /// A text.
    Text,
    /// Texts.
    Texts,
    /// A list of texts.
    TextList,
    /// A table.
    Table,
    /// An array of tables.
    Tables,
    /// A rule off, on, or with one of these severities.
    Rule(&'static [&'static str]),
}

impl std::fmt::Display for Form {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Form::Bool => f.write_str("true or false"),
            Form::Int { min, max, millis } => {
                let unit = if *millis { " (milliseconds)" } else { "" };
                write!(f, "a whole number from {min} to {max}{unit}")
            }
            Form::Choice(names) => write!(f, "one of {}", quoted(names)),
            Form::Text => f.write_str("a text"),
            Form::Texts => f.write_str("texts"),
            Form::TextList => f.write_str("a list of texts"),
            Form::Table => f.write_str("a table"),
            Form::Tables => f.write_str("an array of tables"),
            Form::Rule(severities) => {
                write!(f, "false, true or a severity ({})", quoted(severities))
            }
        }
    }
}

/// `names` as `` `a`, `b` or `c` ``.
fn quoted(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
    match quoted.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// Where a layer is: „in the user settings“.
fn place(layer: Layer) -> &'static str {
    match layer {
        Layer::Default => "by default",
        Layer::User => "in the user settings",
        Layer::Project => "in the project settings",
        Layer::ProjectLocal => "in the local project settings",
        Layer::Document => "for a single document",
    }
}
