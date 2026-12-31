//! Reading settings files: each file is read once into a [`LayerFile`], every value checked against the schema;
//! what does not fit becomes a [`Problem`] at its place and never a value. [`Settings`] puts the layers together.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::ops::Range;
use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};
use toml_edit::{Item, TableLike};

use crate::diagnostics::{DiagnosticSettings, RuleSetting, SEVERITIES};
use crate::document::{CURRENT_VERSION, tables};
use crate::key::FileKey;
use crate::language::LanguageTarget;
use crate::options::{self, SCHEMA};
use crate::project::{LOCAL_SETTINGS, PROJECT_SETTINGS};
use crate::schema::{Kind, Layer, Setting, Spec};
use crate::value::{SettingValue, TargetEntry, Value};
use crate::wrong::{Form, Wrong};

/// What is wrong with a settings file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProblemKind {
    /// The file does not read, or a value does not fit its option: the value does not count.
    Invalid,
    /// A key no option has, or a file of a newer version of Noesis.
    Unknown,
}

/// A problem of a settings file, at its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The file.
    pub file: Utf8PathBuf,
    /// What kind of problem.
    pub kind: ProblemKind,
    /// The option, if the problem belongs to one.
    pub key: Option<String>,
    /// What is wrong.
    pub wrong: Wrong,
    /// Where in the value of the option, as far as it is read.
    pub at: At,
    /// The byte range in the file; `None` for the file as a whole.
    pub range: Option<Range<usize>>,
    /// The line, counted from 1.
    pub line: Option<usize>,
    /// The column of the first character, counted from 1 in characters.
    pub column: Option<usize>,
}

/// Where in a value a check found something: the whole, the entry at an index, or the entry with a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    /// The whole value.
    Whole,
    /// The entry at this index of a list.
    Index(usize),
    /// The entry with this key of a table.
    Key(String),
}

/// A check of the values of one option beyond its kind, by a part that knows more (the names of rules, the grammar
/// of name sources): the places that do not fit, with what is wrong.
pub type Check = fn(&Value) -> Vec<(At, Wrong)>;

/// The checks of options, by key.
#[derive(Clone, Copy, Debug, Default)]
pub struct Checks(pub &'static [(&'static str, Check)]);

impl Checks {
    /// What does not fit in the value `value` of the option `key`, and where.
    pub fn of(self, key: &str, value: &Value) -> impl Iterator<Item = (At, Wrong)> {
        self.0
            .iter()
            .filter(move |(option, _)| *option == key)
            .flat_map(|(_, check)| check(value))
    }
}

/// One value of a file, with where it and its entries are written.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    value: Value,
    range: Option<Range<usize>>,
    parts: Vec<(At, Range<usize>)>,
}

/// One settings file as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerFile {
    layer: Layer,
    path: Utf8PathBuf,
    /// The version the file says it has; `None` without a file.
    version: Option<i64>,
    values: BTreeMap<&'static str, Entry>,
    documents: BTreeMap<FileKey, BTreeMap<&'static str, Entry>>,
    problems: Vec<Problem>,
}

impl LayerFile {
    /// A layer without a file.
    pub fn empty(layer: Layer, path: Utf8PathBuf) -> LayerFile {
        LayerFile {
            layer,
            path,
            version: None,
            values: BTreeMap::new(),
            documents: BTreeMap::new(),
            problems: Vec::new(),
        }
    }

    /// Reads the file `path` as the layer `layer`; `root`, the project folder, makes the names of files in it. Never
    /// fails: what does not read is a problem of the layer, and what is not there counts as unset.
    pub fn read(
        path: &Utf8Path,
        layer: Layer,
        root: Option<&Utf8Path>,
        checks: Checks,
    ) -> LayerFile {
        let mut file = LayerFile::empty(layer, path.to_owned());
        let text = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return file,
            Err(err) => {
                file.whole(Wrong::Unreadable(err.to_string()));
                return file;
            }
        };
        let Ok(text) = String::from_utf8(text) else {
            file.whole(Wrong::NoUtf8);
            return file;
        };
        file.version = Some(1);
        let doc = match toml_edit::Document::parse(text.as_str()) {
            Ok(doc) => doc,
            Err(err) => {
                let wrong = Wrong::NoToml(err.message().trim().to_owned());
                match err.span() {
                    Some(range) => {
                        file.problem(&text, ProblemKind::Invalid, None, wrong, Some(range))
                    }
                    None => file.whole(wrong),
                }
                return file;
            }
        };
        let reader = Reader {
            text: &text,
            root,
            checks,
        };
        reader.read(&mut file, doc.as_table());
        file
    }

    /// The layer it is.
    pub fn layer(&self) -> Layer {
        self.layer
    }

    /// The file.
    pub fn path(&self) -> &Utf8Path {
        &self.path
    }

    /// Its problems, in the order of the file.
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    /// Whether the file is of a newer version than this Noesis writes; Noesis does not change it.
    pub fn is_newer(&self) -> bool {
        self.version.is_some_and(|v| v > CURRENT_VERSION)
    }

    /// Why Noesis does not change the file: it does not read, or it is of a newer version.
    pub fn locked_by(&self) -> Option<&Wrong> {
        self.problems
            .iter()
            .map(|problem| &problem.wrong)
            .find(|wrong| {
                matches!(
                    wrong,
                    Wrong::Unreadable(_) | Wrong::NoUtf8 | Wrong::NoToml(_) | Wrong::Newer(_)
                )
            })
    }

    /// What is wrong with the option `key`, in the order of the file.
    pub fn problems_of(&self, key: &str) -> impl Iterator<Item = &Problem> {
        self.problems
            .iter()
            .filter(move |problem| problem.key.as_deref() == Some(key))
    }

    fn whole(&mut self, wrong: Wrong) {
        self.problems.push(Problem {
            file: self.path.clone(),
            kind: ProblemKind::Invalid,
            key: None,
            wrong,
            at: At::Whole,
            range: None,
            line: None,
            column: None,
        });
    }

    fn problem(
        &mut self,
        text: &str,
        kind: ProblemKind,
        key: Option<&str>,
        wrong: Wrong,
        range: Option<Range<usize>>,
    ) {
        self.problem_at(text, kind, key, (At::Whole, wrong), range);
    }

    fn problem_at(
        &mut self,
        text: &str,
        kind: ProblemKind,
        key: Option<&str>,
        (at, wrong): (At, Wrong),
        range: Option<Range<usize>>,
    ) {
        let (line, column) = match &range {
            Some(range) => {
                let (line, column) = position(text, range.start);
                (Some(line), Some(column))
            }
            None => (None, None),
        };
        self.problems.push(Problem {
            file: self.path.clone(),
            kind,
            key: key.map(str::to_owned),
            wrong,
            at,
            range,
            line,
            column,
        });
    }
}

/// The line and column (from 1, the column in characters) of the byte `offset` of `text`.
fn position(text: &str, offset: usize) -> (usize, usize) {
    let before = text.get(..offset).unwrap_or(text);
    let line = before.matches('\n').count() + 1;
    let start = before.rfind('\n').map_or(0, |at| at + 1);
    let column = before.get(start..).unwrap_or_default().chars().count() + 1;
    (line, column)
}

/// What does not fit in a value, with its place in the text and in the value.
type Bad = (Option<Range<usize>>, At, Wrong);

/// Reads the values of one file.
struct Reader<'a> {
    text: &'a str,
    root: Option<&'a Utf8Path>,
    checks: Checks,
}

impl Reader<'_> {
    fn read(&self, file: &mut LayerFile, root: &toml_edit::Table) {
        if let Some((key, item)) = root.get_key_value("version") {
            match item.as_integer() {
                Some(version) if version >= 1 => {
                    file.version = Some(version);
                    if version > CURRENT_VERSION {
                        file.problem(
                            self.text,
                            ProblemKind::Unknown,
                            None,
                            Wrong::Newer(version),
                            item.span().or_else(|| key.span()),
                        );
                    }
                }
                _ => file.problem(
                    self.text,
                    ProblemKind::Invalid,
                    None,
                    Wrong::Version,
                    item.span().or_else(|| key.span()),
                ),
            }
        }
        let mut values = BTreeMap::new();
        self.walk(file, file.layer, root, "", &mut values);
        file.values = values;
        if file.layer == Layer::Project
            && let Some((key, item)) = root.get_key_value("documents")
        {
            match item.as_table_like() {
                Some(documents) => {
                    for (name, item) in documents.iter() {
                        let entry = documents.get_key_value(name).map(|(k, _)| k);
                        let Some(table) = item.as_table_like() else {
                            file.problem(
                                self.text,
                                ProblemKind::Invalid,
                                None,
                                Wrong::Document(name.to_owned()),
                                item.span().or_else(|| entry.and_then(|k| k.span())),
                            );
                            continue;
                        };
                        let key = match self.root {
                            Some(root) => FileKey::of_entry(root, name.trim()),
                            None => FileKey::of(Utf8Path::new(""), Utf8Path::new(name.trim())),
                        };
                        let mut values = BTreeMap::new();
                        self.walk(file, Layer::Document, table, "", &mut values);
                        file.documents.entry(key).or_default().extend(values);
                    }
                }
                None => file.problem(
                    self.text,
                    ProblemKind::Invalid,
                    None,
                    Wrong::Documents,
                    item.span().or_else(|| key.span()),
                ),
            }
        }
    }

    /// Reads the options in `table`, the table at `path`, into `values`; keys that are no option nor lead to one are
    /// problems.
    fn walk(
        &self,
        file: &mut LayerFile,
        layer: Layer,
        table: &dyn TableLike,
        path: &str,
        values: &mut BTreeMap<&'static str, Entry>,
    ) {
        for (name, item) in table.iter() {
            let key_span = table.get_key_value(name).and_then(|(k, _)| k.span());
            if path.is_empty()
                && (name == "version" || (name == "documents" && file.layer == Layer::Project))
            {
                continue;
            }
            let full = if path.is_empty() {
                name.to_owned()
            } else {
                format!("{path}.{name}")
            };
            let place = item.span().or(key_span.clone());
            if let Some(spec) = options::spec(&full) {
                if !spec.levels.allows(layer) {
                    file.problem(
                        self.text,
                        ProblemKind::Invalid,
                        Some(spec.key),
                        Wrong::Level {
                            key: spec.key.to_owned(),
                            layer,
                        },
                        key_span.or(place),
                    );
                    continue;
                }
                if let Some(entry) = self.value(file, spec, item) {
                    values.insert(spec.key, entry);
                }
                continue;
            }
            let leads = SCHEMA
                .iter()
                .any(|spec| spec.key.starts_with(&format!("{full}.")));
            match item.as_table_like() {
                Some(inner) if leads => self.walk(file, layer, inner, &full, values),
                _ => file.problem(
                    self.text,
                    ProblemKind::Unknown,
                    Some(&full),
                    Wrong::NoSetting(full.clone()),
                    key_span.or(place),
                ),
            }
        }
    }

    /// The value of `spec` in `item`, checked; `None` if it does not count (a problem says why).
    fn value(&self, file: &mut LayerFile, spec: &Spec, item: &Item) -> Option<Entry> {
        let mut parts = Vec::new();
        let mut bad: Vec<Bad> = Vec::new();
        let mut checked = Vec::new();
        let key = spec.key;
        let form = |form| Wrong::Form {
            key: key.to_owned(),
            form,
        };
        let value = match spec.kind {
            Kind::Bool => item.as_bool().map(Value::Bool).or_else(|| {
                bad.push((item.span(), At::Whole, form(Form::Bool)));
                None
            }),
            Kind::Int { min, max } | Kind::Millis { min, max } => match item.as_integer() {
                Some(n) if (min..=max).contains(&n) => Some(Value::Int(n)),
                _ => {
                    let millis = matches!(spec.kind, Kind::Millis { .. });
                    bad.push((item.span(), At::Whole, form(Form::Int { min, max, millis })));
                    None
                }
            },
            Kind::Choice(names) => match item.as_str().map(str::trim) {
                Some(name) if names.contains(&name) => Some(Value::Text(name.to_owned())),
                _ => {
                    bad.push((item.span(), At::Whole, form(Form::Choice(names))));
                    None
                }
            },
            Kind::Text => match item.as_str() {
                Some(text) => {
                    let text = text.trim();
                    (!text.is_empty()).then(|| Value::Text(text.to_owned()))
                }
                None => {
                    bad.push((item.span(), At::Whole, form(Form::Text)));
                    None
                }
            },
            Kind::TextList => match item.as_array() {
                Some(array) => {
                    let mut list = Vec::new();
                    for element in array.iter() {
                        match element.as_str() {
                            Some(text) if !text.trim().is_empty() => {
                                if let Some(range) = element.span() {
                                    parts.push((At::Index(list.len()), range));
                                }
                                list.push(text.trim().to_owned());
                            }
                            Some(_) => {}
                            None => bad.push((
                                element.span(),
                                At::Whole,
                                Wrong::Entries(key.to_owned()),
                            )),
                        }
                    }
                    Some(Value::List(list))
                }
                None => {
                    bad.push((item.span(), At::Whole, form(Form::TextList)));
                    None
                }
            },
            Kind::TextMap | Kind::Rules | Kind::Flags => match item.as_table_like() {
                Some(table) => Some(self.table(spec, table, &mut parts, &mut bad)),
                None => {
                    bad.push((item.span(), At::Whole, form(Form::Table)));
                    None
                }
            },
            Kind::Targets => Some(self.targets(key, item, &mut parts, &mut bad)),
        };
        let entry = value.map(|value| Entry {
            value,
            range: item.span(),
            parts,
        });
        if let Some(entry) = &entry {
            for (at, wrong) in self.checks.of(key, &entry.value) {
                let range = match &at {
                    At::Whole => entry.range.clone(),
                    at => entry
                        .parts
                        .iter()
                        .find(|(part, _)| part == at)
                        .map(|(_, range)| range.clone())
                        .or_else(|| entry.range.clone()),
                };
                checked.push(((at, wrong), range));
            }
        }
        for (range, at, wrong) in bad {
            let found = (at, wrong);
            file.problem_at(self.text, ProblemKind::Invalid, Some(key), found, range);
        }
        for (found, range) in checked {
            file.problem_at(self.text, ProblemKind::Invalid, Some(key), found, range);
        }
        entry
    }

    /// The entries of a table option.
    fn table(
        &self,
        spec: &Spec,
        table: &dyn TableLike,
        parts: &mut Vec<(At, Range<usize>)>,
        bad: &mut Vec<Bad>,
    ) -> Value {
        let key = spec.key;
        let mut map = Vec::new();
        let mut rules = BTreeMap::new();
        let mut flags = BTreeMap::new();
        for (name, item) in table.iter() {
            let name = name.trim().to_owned();
            let span = item.span();
            let fits = match spec.kind {
                Kind::TextMap => item
                    .as_str()
                    .map(|text| map.push((name.clone(), text.trim().to_owned()))),
                Kind::Rules => {
                    if let Some(on) = item.as_bool() {
                        rules.insert(name.clone(), RuleSetting::Enabled(on));
                        Some(())
                    } else {
                        match item.as_str().map(str::trim) {
                            Some(severity) if SEVERITIES.contains(&severity) => {
                                rules.insert(
                                    name.clone(),
                                    RuleSetting::Severity(severity.to_owned()),
                                );
                                Some(())
                            }
                            _ => None,
                        }
                    }
                }
                _ => item.as_bool().map(|on| {
                    flags.insert(name.clone(), on);
                }),
            };
            match fits {
                Some(()) => {
                    if let Some(range) = span {
                        parts.push((At::Key(name), range));
                    }
                }
                None => {
                    let form = match spec.kind {
                        Kind::TextMap => Form::Text,
                        Kind::Rules => Form::Rule(SEVERITIES),
                        _ => Form::Bool,
                    };
                    let key = key.to_owned();
                    let at = At::Key(name.clone());
                    bad.push((span, at, Wrong::Entry { key, name, form }));
                }
            }
        }
        match spec.kind {
            Kind::TextMap => Value::Map(map),
            Kind::Rules => Value::Rules(rules),
            _ => Value::Flags(flags),
        }
    }

    /// The language targets: entries without a file do not count, of two for the same file the first counts.
    fn targets(
        &self,
        key: &str,
        item: &Item,
        parts: &mut Vec<(At, Range<usize>)>,
        bad: &mut Vec<Bad>,
    ) -> Value {
        let mut out: Vec<TargetEntry> = Vec::new();
        let mut files: Vec<FileKey> = Vec::new();
        let entries = tables(Some(item));
        if entries.is_empty() && !is_empty_array(item) {
            bad.push((
                item.span(),
                At::Whole,
                Wrong::Form {
                    key: key.to_owned(),
                    form: Form::Tables,
                },
            ));
        }
        for table in entries {
            let file = table
                .get("file")
                .and_then(Item::as_str)
                .map(str::trim)
                .filter(|f| !f.is_empty());
            let span = table.get("file").and_then(Item::span);
            let Some(file) = file else {
                // The place of the entry: its first key.
                let first = table
                    .iter()
                    .next()
                    .and_then(|(name, _)| table.get_key_value(name))
                    .and_then(|(key, _)| key.span());
                bad.push((span.or(first), At::Whole, Wrong::NoFile(key.to_owned())));
                continue;
            };
            let file_key = match self.root {
                Some(root) => FileKey::of_entry(root, file),
                None => FileKey::of(Utf8Path::new(""), Utf8Path::new(file)),
            };
            if files.contains(&file_key) {
                bad.push((
                    span,
                    At::Whole,
                    Wrong::SecondFile {
                        key: key.to_owned(),
                        file: file.to_owned(),
                    },
                ));
                continue;
            }
            let mut texts = |name: &str| -> Vec<String> {
                crate::language::target_texts(table.get(name), |value| {
                    let (key, name) = (key.to_owned(), name.to_owned());
                    let form = Form::Texts;
                    let at = At::Key(file_key.to_string());
                    bad.push((value.span(), at, Wrong::Entry { key, name, form }));
                })
            };
            let entry = TargetEntry {
                file: file.to_owned(),
                ontology: texts("ontology"),
                closure: texts("closure"),
            };
            if let Some(range) = span {
                parts.push((At::Index(out.len()), range));
            }
            files.push(file_key);
            out.push(entry);
        }
        Value::Targets(out)
    }
}

fn is_empty_array(item: &Item) -> bool {
    item.as_array().is_some_and(toml_edit::Array::is_empty)
        || item
            .as_array_of_tables()
            .is_some_and(toml_edit::ArrayOfTables::is_empty)
}

/// The settings files of a project folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectLayers {
    root: Utf8PathBuf,
    project: Arc<LayerFile>,
    local: Arc<LayerFile>,
}

impl ProjectLayers {
    /// Reads the settings of the project in the folder `root`.
    pub fn read(root: &Utf8Path, checks: Checks) -> ProjectLayers {
        ProjectLayers {
            root: root.to_owned(),
            project: Arc::new(LayerFile::read(
                &root.join(PROJECT_SETTINGS),
                Layer::Project,
                Some(root),
                checks,
            )),
            local: Arc::new(LayerFile::read(
                &root.join(LOCAL_SETTINGS),
                Layer::ProjectLocal,
                Some(root),
                checks,
            )),
        }
    }

    /// The project folder.
    pub fn root(&self) -> &Utf8Path {
        &self.root
    }
}

/// The settings in effect: the defaults, the user's settings and, with a project, the project's. Unchangeable; a
/// change makes new settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    user: Option<Arc<LayerFile>>,
    project: Option<ProjectLayers>,
}

impl Settings {
    /// The settings of the user layer `layer` and the project layers `project`.
    pub fn new(layer: Option<Arc<LayerFile>>, project: Option<ProjectLayers>) -> Settings {
        Settings {
            user: layer,
            project,
        }
    }

    /// Reads the user settings file `file` and the settings of the project in the folder `root`.
    pub fn read(file: Option<&Utf8Path>, root: Option<&Utf8Path>, checks: Checks) -> Settings {
        Settings {
            user: file.map(|file| Arc::new(LayerFile::read(file, Layer::User, None, checks))),
            project: root.map(|root| ProjectLayers::read(root, checks)),
        }
    }

    /// The user layer.
    pub fn user(&self) -> Option<&Arc<LayerFile>> {
        self.user.as_ref()
    }

    /// The project layers.
    pub fn project(&self) -> Option<&ProjectLayers> {
        self.project.as_ref()
    }

    /// The layers with files, in their order.
    pub fn files(&self) -> Vec<&LayerFile> {
        let mut out: Vec<&LayerFile> = self.user.iter().map(AsRef::as_ref).collect();
        if let Some(project) = &self.project {
            out.push(&project.project);
            out.push(&project.local);
        }
        out
    }

    /// The problems of every file, but for those with what the user says of rules where the project leaves that out.
    pub fn problems(&self) -> impl Iterator<Item = &Problem> {
        self.files().into_iter().flat_map(|file| {
            file.problems.iter().filter(|problem| {
                let key = problem.key.as_deref();
                key.is_none_or(|key| self.counts(key, file.layer))
            })
        })
    }

    /// The value of `setting`.
    pub fn get<T: SettingValue>(&self, setting: &Setting<T>) -> T {
        let (value, _) = self.effective(setting.spec(), None);
        T::from_value(&value).unwrap_or_else(|| setting.default_value())
    }

    /// The value of `setting` for the document `file`: its entry in the project settings counts last.
    pub fn get_for<T: SettingValue>(&self, setting: &Setting<T>, file: &FileKey) -> T {
        let (value, _) = self.effective(setting.spec(), Some(file));
        T::from_value(&value).unwrap_or_else(|| setting.default_value())
    }

    /// The layer the value of `setting` comes from: the last that sets it.
    pub fn origin<T>(&self, setting: &Setting<T>) -> Layer {
        self.effective(setting.spec(), None).1
    }

    /// The value of the option `key` and the layer it comes from; `None` for no option.
    pub fn value(&self, key: &str) -> Option<(Value, Layer)> {
        options::spec(key).map(|spec| self.effective(spec, None))
    }

    /// The value the layer `layer` gives the option `key`, if it sets one.
    pub fn value_at(&self, key: &str, layer: Layer) -> Option<Value> {
        self.file(layer)
            .and_then(|file| file.values.get(key))
            .map(|entry| entry.value.clone())
    }

    /// The file of the layer `layer`, if it has one.
    pub fn file(&self, layer: Layer) -> Option<&LayerFile> {
        self.files().into_iter().find(|file| file.layer == layer)
    }

    /// The keys of the options that differ from `before` on a layer they may be set on: in the value the layer gives,
    /// in what is wrong with it, or in whether its file can be changed. The value in effect may be the same.
    pub fn changed_on_layers(&self, before: &Settings) -> Vec<&'static str> {
        let differs = |spec: &Spec, layer: Layer| {
            let (now, then) = (self.file(layer), before.file(layer));
            self.value_at(spec.key, layer) != before.value_at(spec.key, layer)
                || now.and_then(LayerFile::locked_by) != then.and_then(LayerFile::locked_by)
                || !now
                    .into_iter()
                    .flat_map(|file| file.problems_of(spec.key))
                    .eq(then.into_iter().flat_map(|file| file.problems_of(spec.key)))
        };
        SCHEMA
            .iter()
            .filter(|spec| {
                spec.levels
                    .layers()
                    .into_iter()
                    .any(|layer| differs(spec, layer))
            })
            .map(|spec| spec.key)
            .collect()
    }

    /// The keys of the options whose value differs from that in `before`, for the project or for one of its
    /// documents.
    pub fn changed(&self, before: &Settings) -> Vec<&'static str> {
        SCHEMA
            .iter()
            .filter(|spec| {
                self.effective(spec, None).0 != before.effective(spec, None).0
                    || self.documents_of(spec.key) != before.documents_of(spec.key)
            })
            .map(|spec| spec.key)
            .collect()
    }

    /// What the entries of documents give the option `key`, by document.
    fn documents_of(&self, key: &str) -> Vec<(&FileKey, &Value)> {
        self.project
            .iter()
            .flat_map(|project| project.project.documents.iter())
            .filter_map(|(file, values)| values.get(key).map(|entry| (file, &entry.value)))
            .collect()
    }

    /// Whether the user's settings say something of the rule `rule` that counts unless the project does.
    pub fn of_the_user(&self, rule: &str) -> bool {
        let key = options::DIAGNOSTICS_RULES.key();
        self.counts(key, Layer::User)
            && matches!(self.value_at(key, Layer::User), Some(Value::Rules(rules)) if rules.contains_key(rule))
    }

    /// Whether the settings of this computer say something of the rule `rule`.
    pub fn of_this_computer(&self, rule: &str) -> bool {
        matches!(
            self.value_at(options::DIAGNOSTICS_RULES.key(), Layer::ProjectLocal),
            Some(Value::Rules(rules)) if rules.contains_key(rule)
        )
    }

    /// Whether what `layer` says of the option `key` counts: the project may leave out what its user says of rules.
    fn counts(&self, key: &str, layer: Layer) -> bool {
        let of_rules = [
            options::DIAGNOSTICS_RULES.key(),
            options::DIAGNOSTICS_GROUPS.key(),
            options::DIAGNOSTICS_ALLOW_UNUSED_EMPTY_PREFIX.key(),
        ]
        .contains(&key);
        layer != Layer::User || !of_rules || self.get(&options::DIAGNOSTICS_USER_RULES)
    }

    fn effective(&self, spec: &Spec, document: Option<&FileKey>) -> (Value, Layer) {
        let mut value = (spec.default)();
        let mut origin = Layer::Default;
        let mut layers: Vec<(&Entry, Layer)> = self
            .files()
            .into_iter()
            .filter_map(|file| file.values.get(spec.key).map(|entry| (entry, file.layer)))
            .filter(|(_, layer)| self.counts(spec.key, *layer))
            .collect();
        if let (Some(file), Some(project)) = (document, &self.project) {
            layers.extend(
                project
                    .project
                    .documents
                    .get(file)
                    .and_then(|values| values.get(spec.key))
                    .map(|entry| (entry, Layer::Document)),
            );
        }
        for (entry, layer) in layers {
            value = if spec.kind.merges() {
                merged(value, &entry.value)
            } else {
                entry.value.clone()
            };
            origin = layer;
        }
        (value, origin)
    }

    /// The files that are not roots of the project.
    pub fn excluded_files(&self) -> Vec<FileKey> {
        let Some(project) = &self.project else {
            return Vec::new();
        };
        self.get(&options::PROJECT_EXCLUDE)
            .iter()
            .map(|file| FileKey::of_entry(&project.root, file))
            .collect()
    }

    /// Whether the document `relative` (to the project folder, with `/`) is locked by a setting.
    pub fn is_locked(&self, relative: &str) -> bool {
        crate::diagnostics::matches_any(&self.get(&options::PROJECT_LOCKED), relative)
    }

    /// The language targets, in the order of the file, one per file.
    pub fn language_targets(&self) -> Vec<LanguageTarget> {
        let Some(project) = &self.project else {
            return Vec::new();
        };
        self.get(&options::LANGUAGE_TARGETS)
            .into_iter()
            .map(|entry| LanguageTarget {
                file: FileKey::of_entry(&project.root, &entry.file),
                ontology: entry.ontology,
                closure: entry.closure,
            })
            .collect()
    }

    /// What the settings say about the diagnostics.
    pub fn diagnostics(&self) -> DiagnosticSettings {
        DiagnosticSettings {
            rules: self.get(&options::DIAGNOSTICS_RULES),
            groups: self.get(&options::DIAGNOSTICS_GROUPS),
            exclude: self
                .get(&options::DIAGNOSTICS_EXCLUDE)
                .iter()
                .map(|folder| folder.trim_matches('/').to_owned())
                .filter(|folder| !folder.is_empty())
                .collect(),
        }
    }
}

/// `value` with the entries of `later` over its own.
fn merged(value: Value, later: &Value) -> Value {
    match (value, later) {
        (Value::Map(mut map), Value::Map(later)) => {
            for (key, text) in later {
                match map.iter_mut().find(|(k, _)| k == key) {
                    Some(entry) => entry.1 = text.clone(),
                    None => map.push((key.clone(), text.clone())),
                }
            }
            Value::Map(map)
        }
        (Value::Rules(mut rules), Value::Rules(later)) => {
            rules.extend(later.iter().map(|(k, v)| (k.clone(), v.clone())));
            Value::Rules(rules)
        }
        (Value::Flags(mut flags), Value::Flags(later)) => {
            flags.extend(later.iter().map(|(k, v)| (k.clone(), *v)));
            Value::Flags(flags)
        }
        (_, later) => later.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_for_one_document_is_a_change() {
        let root = Utf8PathBuf::from("/p");
        let layers = |read_back: bool| {
            let mut project = LayerFile::empty(Layer::Project, root.join(PROJECT_SETTINGS));
            project
                .documents
                .entry(FileKey::of(&root, Utf8Path::new("a.ttl")))
                .or_default()
                .insert(
                    options::WRITE_READ_BACK.key(),
                    Entry {
                        value: Value::Bool(read_back),
                        range: None,
                        parts: Vec::new(),
                    },
                );
            Settings::new(
                None,
                Some(ProjectLayers {
                    root: root.clone(),
                    project: Arc::new(project),
                    local: Arc::new(LayerFile::empty(
                        Layer::ProjectLocal,
                        root.join(LOCAL_SETTINGS),
                    )),
                }),
            )
        };
        assert_eq!(layers(false).changed(&layers(true)), ["write.read_back"]);
        assert!(layers(true).changed(&layers(true)).is_empty());
    }
}
