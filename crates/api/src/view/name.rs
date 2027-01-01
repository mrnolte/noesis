//! The names of entities (setting „Ontologies › Rendering“): a
//! name comes from an ordered list of sources, the first that gives one counts. A source is an annotation with a
//! property and a language (one tag, none, the content languages of the project, the language of the interface, those
//! of the system, any), the IRI's
//! fragment, the prefixed name, or the whole IRI. With the default list an annotation property has its prefixed name
//! before the fragment. Among labels of one source the alphabetically first counts, so the
//! choice is stable over reloads; an empty one counts for none. Two entities with the same name take, each, the next
//! source of the list that tells them apart; the name they share may follow in parentheses („SOMA:State (State)“).
//! Only the entity index sees all names, so only it tells them apart.

use crate::message::{Language, Message, msg};
use model::annotation::is_language_tag;
use model::label::{SKOS_PREF_LABEL, labels_of};
use model::vocab::RDFS_LABEL;
use model::wellformed::{is_absolute_iri, is_full_iri};
use model::{Document, EntityKind, Iri, Prefixes, Snapshot, facts, tokens};
use serde::Serialize;
use specta::Type;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::EntityIndex;
use crate::dto::{RevisionDto, SharedStr};
use crate::imports::ImportCounts;

/// The name an entity shows, with where it comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct NameDto {
    /// What shows: the name, and if it was told apart from another entity's and the settings say so, the name they
    /// share in parentheses.
    pub text: String,
    /// Where it comes from, for the tooltip: „From rdfs:label@en“, „From the IRI Fragment“.
    pub source: Message,
    /// The name it shares with other entities, if any; `text` then tells it apart where it can.
    pub ambiguous: Option<String>,
}

/// The names of the entities a window asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntityNames {
    /// The revision they are of.
    pub revision: RevisionDto,
    /// Whether names that entities share are told apart; if not, `EntityIndexReady` says when to ask again.
    pub settled: bool,
    /// The name of each entity asked for, in that order.
    pub names: Vec<EntityName>,
}

/// The name of one entity a window asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntityName {
    /// What shows.
    pub text: String,
    /// Its short form, or its IRI in angle brackets where no document has a prefix for it: searches find it by that too.
    pub short: String,
    /// The name it shares with other entities, if any: what `text` would be before names are told apart.
    pub shared: Option<String>,
    /// Whether it is a name after the settings. If not, no document declares the entity and no label names it: `text`
    /// is its short form, and where it is written in a short form of its own, it keeps that.
    pub own: bool,
}

/// The content languages of the project, as they are spelt there, the language of the interface, and the languages of
/// the system, lower case, in their order and as the system gives them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Languages {
    project: Vec<String>,
    interface: Option<Language>,
    system: Vec<String>,
}

impl Languages {
    /// The project's languages as its settings give them, without those that are no language tag, and the system's
    /// (`system`, as the UI reports them, e.g. `de-DE`).
    pub fn new(project: Option<Vec<String>>, system: &[String]) -> Languages {
        let project = unique(
            project
                .unwrap_or_default()
                .iter()
                .map(|tag| tag.trim().to_owned())
                .filter(|tag| is_language_tag(tag)),
        );
        let system = unique(system.iter().map(|tag| tag.trim().to_lowercase()));
        Languages {
            project,
            interface: None,
            system,
        }
    }

    /// These with `language` as that of the interface: it chooses among labels and is no content language.
    pub(crate) fn with_interface(self, language: Language) -> Languages {
        Languages {
            interface: Some(language),
            ..self
        }
    }

    /// The languages of the system: each first with its full tag, then its primary language (`de-DE`, then `de`).
    fn system(&self) -> Vec<String> {
        let tags = self.system.iter();
        unique(tags.flat_map(|tag| [tag.clone(), primary(tag).to_owned()]))
    }

    /// The language of the interface: first as the system speaks it, each region in its order, then alone.
    fn interface(&self) -> Vec<String> {
        let Some(language) = self.interface.map(Language::tag) else {
            return Vec::new();
        };
        let spoken = self.system.iter().filter(|tag| primary(tag) == language);
        unique(spoken.cloned().chain([language.to_owned()]))
    }

    /// The content languages the project's settings give, without the system's.
    pub fn project(&self) -> &[String] {
        &self.project
    }

    /// The content languages: the project's, without any the primary languages of the system (`de` for
    /// `de-DE`).
    pub fn content(&self) -> Vec<String> {
        if self.project.is_empty() {
            unique(self.system.iter().map(|tag| primary(tag).to_owned()))
        } else {
            self.project.clone()
        }
    }
}

/// The primary language of `tag`: `de` of `de-DE`.
fn primary(tag: &str) -> &str {
    tag.split('-').next().unwrap_or_default()
}

/// `tags` without empty and repeated ones, in their order; tags compare without case, and the first spelling stays.
fn unique(tags: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        if !tag.is_empty() && !out.iter().any(|known| known.eq_ignore_ascii_case(&tag)) {
            out.push(tag);
        }
    }
    out
}

/// Which labels of an annotation source count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameLang {
    /// Literals without a language tag.
    Untagged,
    /// One language tag, e.g. `en`.
    Tag(String),
    /// The content languages of the project, in their order.
    Project,
    /// The language the interface shows, in its regions of the system first.
    Interface,
    /// The languages of the system, in their order.
    System,
    /// Any language, and none.
    Any,
}

/// One source of names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameSource {
    /// An annotation of the entity with `property` (its IRI) and a literal in `lang`.
    Annotation {
        /// The IRI of the annotation property.
        property: String,
        /// Which labels count.
        lang: NameLang,
    },
    /// The part of the IRI after its last `#` or `/`.
    Fragment,
    /// The short name, e.g. `obo:GO_0016020`, with the prefix [`ShortNames`] chooses.
    Prefixed,
    /// The whole IRI.
    Iri,
}

impl NameSource {
    /// The source an entry of the settings names: `fragment`, `prefixed`, `iri`, or a property (`rdfs:label`,
    /// `skos:prefLabel` or a full IRI, with or without `<>`) with `@` and a tag, `project`, `interface`, `system` or `*`;
    /// without `@` the literals without a tag. `None` for an entry that does not read, also for a tag that is none: no
    /// literal has it.
    pub fn parse(entry: &str) -> Option<NameSource> {
        let entry = entry.trim();
        match entry.to_lowercase().as_str() {
            "fragment" => return Some(NameSource::Fragment),
            "prefixed" => return Some(NameSource::Prefixed),
            "iri" => return Some(NameSource::Iri),
            _ => {}
        }
        let (property, lang) = match entry.rsplit_once('@') {
            // An IRI may hold `@` too: only a short tail after the IRI's end counts as a language.
            Some((property, lang)) if !lang.contains(['/', '#', '>']) => (property, Some(lang)),
            _ => (entry, None),
        };
        let property = match property.trim() {
            "rdfs:label" => RDFS_LABEL.to_owned(),
            "skos:prefLabel" => SKOS_PREF_LABEL.to_owned(),
            iri => {
                let inner = iri.strip_prefix('<').and_then(|iri| iri.strip_suffix('>'));
                // Without brackets, `RDFS:label` is rather a prefix than a scheme.
                if inner.is_none() && !is_full_iri(iri) {
                    return None;
                }
                let iri = inner.unwrap_or(iri);
                if !is_absolute_iri(iri) {
                    return None;
                }
                iri.to_owned()
            }
        };
        let lang = match lang.map(|l| l.trim().to_lowercase()) {
            None => NameLang::Untagged,
            Some(lang) if lang == "project" => NameLang::Project,
            Some(lang) if lang == "interface" => NameLang::Interface,
            Some(lang) if lang == "system" => NameLang::System,
            Some(lang) if lang == "*" => NameLang::Any,
            Some(lang) if is_language_tag(&lang) => NameLang::Tag(lang),
            Some(_) => return None,
        };
        Some(NameSource::Annotation { property, lang })
    }

    /// The source as an entry of the settings, which [`parse`](NameSource::parse) reads.
    pub fn written(&self) -> String {
        let (property, lang) = match self {
            NameSource::Fragment => return "fragment".to_owned(),
            NameSource::Prefixed => return "prefixed".to_owned(),
            NameSource::Iri => return "iri".to_owned(),
            NameSource::Annotation { property, lang } => (property.as_str(), lang),
        };
        let property = match property {
            RDFS_LABEL => "rdfs:label".to_owned(),
            SKOS_PREF_LABEL => "skos:prefLabel".to_owned(),
            // The brackets tell an `@` of the IRI from the one before the language, and a scheme from a prefix.
            iri if iri.contains('@') || !is_full_iri(iri) => format!("<{iri}>"),
            iri => iri.to_owned(),
        };
        match lang {
            NameLang::Untagged => property,
            NameLang::Tag(tag) => format!("{property}@{tag}"),
            NameLang::Project => format!("{property}@project"),
            NameLang::Interface => format!("{property}@interface"),
            NameLang::System => format!("{property}@system"),
            NameLang::Any => format!("{property}@*"),
        }
    }
}

/// Gives each entry of `new` that names the same source as one of `old` the spelling it has there.
pub(crate) fn keep_spelling(old: &[String], new: &mut [String]) {
    let mut old: Vec<(&String, NameSource)> = old
        .iter()
        .filter_map(|entry| Some((entry, NameSource::parse(entry)?)))
        .collect();
    for entry in new {
        let source = NameSource::parse(entry);
        if let Some(at) = old.iter().position(|(_, of)| Some(of) == source.as_ref()) {
            entry.clone_from(old.remove(at).0);
        }
    }
}

/// How entities are named (setting „Ontologies › Rendering“).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rendering {
    /// The sources, in their order.
    pub sources: Vec<NameSource>,
    /// An annotation property without a label shows its short name before the fragment: `skos:definition`, which says
    /// whose it is. So with the default list; a list of one's own counts as it stands.
    pub prefixed_properties: bool,
    /// Two entities with the same name take the next source that tells them apart.
    pub disambiguate: bool,
    /// The name they share follows in parentheses.
    pub show_ambiguous: bool,
}

impl Default for Rendering {
    /// The rendering without settings: the schema's default of each option.
    fn default() -> Rendering {
        Rendering::from_settings(&settings::Settings::default())
    }
}

impl Rendering {
    /// The rendering `settings` give. Entries that name no source are left out (the settings file shows them as
    /// problems); none left is the default list.
    pub fn from_settings(settings: &settings::Settings) -> Rendering {
        use settings::options::{
            RENDERING_DISAMBIGUATE, RENDERING_NAMES, RENDERING_SHOW_AMBIGUOUS,
        };
        let parse = |entries: Vec<String>| -> Vec<NameSource> {
            entries
                .iter()
                .filter_map(|entry| NameSource::parse(entry))
                .collect()
        };
        let mut sources = parse(settings.get(&RENDERING_NAMES));
        let default = parse(RENDERING_NAMES.default_value());
        if sources.is_empty() {
            sources.clone_from(&default);
        }
        Rendering {
            prefixed_properties: sources == default,
            sources,
            disambiguate: settings.get(&RENDERING_DISAMBIGUATE),
            show_ambiguous: settings.get(&RENDERING_SHOW_AMBIGUOUS),
        }
    }
}

/// One source with the languages known: what an annotation source takes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Annotation {
        /// The place of the property in [`Names::properties`].
        property: usize,
        /// `None`: any; `Some(None)`: without a tag; `Some(Some(tag))`: that tag, lower case.
        lang: Option<Option<String>>,
    },
    /// The short name of an annotation property, if it has a prefix to show.
    PrefixedProperty,
    Fragment,
    Prefixed,
    Iri,
}

/// A label of an entity as names read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LabelValue {
    /// The place of its property in [`Names::properties`].
    pub(crate) property: usize,
    /// Its tag, lower case.
    pub(crate) lang: Option<String>,
    pub(crate) text: String,
}

/// The short names of entities where they name the entity itself and not its place in one file: for all documents one.
pub(crate) struct ShortNames {
    /// The documents alike for this together, first those that go first.
    documents: Vec<Vec<Arc<Document>>>,
}

impl ShortNames {
    /// The short names with the prefixes of `snapshot`, whose documents import as many others as `imports` says.
    pub(crate) fn new(snapshot: &Snapshot, imports: &ImportCounts) -> ShortNames {
        let mut alike: BTreeMap<(bool, Reverse<usize>), Vec<Arc<Document>>> = BTreeMap::new();
        for document in snapshot.documents() {
            let locked = !document.editable().is_editable();
            let imports = imports.get(&document.id()).copied().unwrap_or(0);
            let documents = alike.entry((locked, Reverse(imports))).or_default();
            documents.push(Arc::clone(document));
        }
        ShortNames {
            documents: alike.into_values().collect(),
        }
    }

    /// The short name of `iri`: with a prefix of a document that can be changed before one that cannot, of these of the
    /// one that imports the most others, so of a document before those it imports, and then of one that declares it before
    /// the others. Of several the alphabetically first, and the default prefix, which leaves only the end of the IRI,
    /// last: so neither the order nor the names of the files count. The IRI in angle brackets if no document has a
    /// prefix for it.
    pub(crate) fn of(&self, iri: &Iri) -> String {
        for documents in &self.documents {
            let (declaring, others): (Vec<_>, Vec<_>) = documents
                .iter()
                .partition(|document| document.store().declarations(iri).next().is_some());
            let first = [declaring, others].into_iter().find_map(|documents| {
                documents
                    .into_iter()
                    .map(|document| tokens::short_name(iri, document.prefixes()))
                    .filter(|short| !short.starts_with('<'))
                    .min_by_key(|short| (!short.contains(':'), short.clone()))
            });
            if let Some(short) = first {
                return short;
            }
        }
        tokens::short_name(iri, &Prefixes::default())
    }
}

/// An entity as its name is made from it.
pub(crate) struct Subject<'a> {
    pub(crate) iri: &'a str,
    /// Its labels in all documents, as [`Names::value`] reads them.
    pub(crate) labels: Vec<&'a LabelValue>,
    /// Its short name ([`ShortNames::of`]).
    pub(crate) short: String,
    /// Whether it is an annotation property ([`is_annotation_property`]).
    pub(crate) annotation_property: bool,
}

/// Whether `iri` names an annotation property: a document declares it as one, or none declares it and one uses it so.
/// One that is a class too still has one name, and it is where annotations are read that the name has to say most.
fn is_annotation_property(snapshot: &Snapshot, iri: &Iri) -> bool {
    let mut declared = snapshot
        .documents()
        .flat_map(|document| document.store().declarations(iri))
        .peekable();
    if declared.peek().is_some() {
        return declared.any(|(kind, _)| kind == EntityKind::AnnotationProperty);
    }
    snapshot.documents().any(|document| {
        let store = document.store();
        store
            .by_iri(iri)
            .filter_map(|key| store.get(key))
            .flat_map(facts::uses_and_literal_datatypes)
            .any(|(kind, used)| kind == EntityKind::AnnotationProperty && used == *iri)
    })
}

/// The rendering with the languages of the project, the interface and the system: what names an entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Names {
    steps: Vec<Step>,
    /// The annotation properties names come from, each once.
    properties: Vec<String>,
    disambiguate: bool,
    show_ambiguous: bool,
}

impl Default for Names {
    fn default() -> Names {
        Names::new(&Rendering::default(), &Languages::default())
    }
}

impl Names {
    /// `rendering` with `languages` put in.
    pub(crate) fn new(rendering: &Rendering, languages: &Languages) -> Names {
        let mut properties: Vec<String> = Vec::new();
        let mut steps: Vec<Step> = Vec::new();
        let mut push = |step: Step| {
            if !steps.contains(&step) {
                steps.push(step);
            }
        };
        for source in &rendering.sources {
            match source {
                NameSource::Annotation { property, lang } => {
                    let at = match properties.iter().position(|p| p == property) {
                        Some(at) => at,
                        None => {
                            properties.push(property.clone());
                            properties.len() - 1
                        }
                    };
                    let tags = |tags: &[String]| {
                        tags.iter()
                            .map(|t| Some(Some(t.to_lowercase())))
                            .collect::<Vec<_>>()
                    };
                    let langs = match lang {
                        NameLang::Untagged => vec![Some(None)],
                        NameLang::Tag(tag) => vec![Some(Some(tag.to_lowercase()))],
                        NameLang::Project => tags(&languages.project),
                        NameLang::Interface => tags(&languages.interface()),
                        NameLang::System => tags(&languages.system()),
                        NameLang::Any => vec![None],
                    };
                    for lang in langs {
                        push(Step::Annotation { property: at, lang });
                    }
                }
                NameSource::Fragment => {
                    if rendering.prefixed_properties {
                        push(Step::PrefixedProperty);
                    }
                    push(Step::Fragment);
                }
                NameSource::Prefixed => push(Step::Prefixed),
                NameSource::Iri => push(Step::Iri),
            }
        }
        Names {
            steps,
            properties,
            disambiguate: rendering.disambiguate,
            show_ambiguous: rendering.show_ambiguous,
        }
    }

    /// The one of `values` (text, language tag) a title shows by the language rule of names: the first
    /// language of the steps that one of them has, the alphabetically first of those; else the
    /// alphabetically first of all.
    pub(crate) fn pick<'a>(&self, values: &'a [(String, Option<String>)]) -> Option<&'a str> {
        let lower = |lang: &Option<String>| lang.as_ref().map(|l| l.to_lowercase());
        for step in &self.steps {
            if let Step::Annotation { lang, .. } = step {
                let best = values
                    .iter()
                    .filter(|(_, l)| lang.as_ref().is_none_or(|lang| lower(l) == *lang))
                    .map(|(text, _)| text.as_str())
                    .min();
                if best.is_some() {
                    return best;
                }
            }
        }
        values.iter().map(|(text, _)| text.as_str()).min()
    }

    /// The annotation properties names come from: what the index reads.
    pub(crate) fn properties(&self) -> Vec<&str> {
        self.properties.iter().map(String::as_str).collect()
    }

    /// The label of `label` as names read it; `None` for a property names do not come from, and for a text without
    /// anything to read, which names nothing: the next source does.
    pub(crate) fn value(
        &self,
        property: &str,
        text: &str,
        lang: Option<&str>,
    ) -> Option<LabelValue> {
        if text.trim().is_empty() {
            return None;
        }
        Some(LabelValue {
            property: self.properties.iter().position(|p| p == property)?,
            lang: lang.map(str::to_lowercase),
            text: text.to_owned(),
        })
    }

    /// What step `at` gives for `subject`: the alphabetically first label it takes, the fragment, the short name, the
    /// IRI.
    fn give(&self, at: usize, subject: &Subject<'_>) -> Option<String> {
        let iri = subject.iri;
        match &self.steps[at] {
            Step::Annotation { property, lang } => subject
                .labels
                .iter()
                .filter(|label| {
                    label.property == *property
                        && lang.as_ref().is_none_or(|lang| label.lang == *lang)
                })
                .map(|label| label.text.as_str())
                .min()
                .map(str::to_owned),
            Step::PrefixedProperty => subject
                .short
                .split_once(':')
                .filter(|(prefix, _)| {
                    subject.annotation_property && !prefix.is_empty() && !prefix.starts_with('<')
                })
                .map(|_| subject.short.clone()),
            Step::Fragment => iri
                .rsplit(['#', '/'])
                .next()
                .filter(|fragment| !fragment.is_empty() && fragment.len() < iri.len())
                .map(str::to_owned),
            Step::Prefixed => Some(subject.short.clone()),
            Step::Iri => Some(iri.to_owned()),
        }
    }

    /// The names `subject` could have, in the order of the steps, each with its step; the IRI if none gives one.
    pub(crate) fn candidates(&self, subject: &Subject<'_>) -> Vec<(usize, String)> {
        let mut out: Vec<(usize, String)> = (0..self.steps.len())
            .filter_map(|at| self.give(at, subject).map(|name| (at, name)))
            .collect();
        if out.is_empty() {
            out.push((usize::MAX, subject.iri.to_owned()));
        }
        out
    }

    /// The first name of `subject`: its step and text.
    pub(crate) fn first(&self, subject: &Subject<'_>) -> (usize, String) {
        (0..self.steps.len())
            .find_map(|at| self.give(at, subject).map(|name| (at, name)))
            .unwrap_or_else(|| (usize::MAX, subject.iri.to_owned()))
    }

    /// Whether names that two entities share are told apart.
    pub(crate) fn disambiguate(&self) -> bool {
        self.disambiguate
    }

    /// The name shown for `name` from step `at`, which tells apart the entities that share `ambiguous`.
    pub(crate) fn dto(
        &self,
        at: usize,
        name: &str,
        shorts: &ShortNames,
        ambiguous: Option<&str>,
    ) -> NameDto {
        let text = match ambiguous {
            Some(shared) if self.show_ambiguous && shared != name => format!("{name} ({shared})"),
            _ => name.to_owned(),
        };
        NameDto {
            text,
            source: self.source(at, name, shorts),
            ambiguous: ambiguous.map(str::to_owned),
        }
    }

    /// Where step `at` comes from, for the tooltip.
    fn source(&self, at: usize, name: &str, shorts: &ShortNames) -> Message {
        match self.steps.get(at) {
            Some(Step::Annotation { property, lang }) => {
                let iri = self.properties[*property].as_str();
                let property = match iri {
                    RDFS_LABEL => "rdfs:label".to_owned(),
                    SKOS_PREF_LABEL => "skos:prefLabel".to_owned(),
                    other => shorts.of(&model::iri(other)),
                };
                match lang {
                    Some(Some(tag)) => msg!(
                        "name-from-property-tag",
                        property = text(property),
                        tag = text(tag.to_string())
                    ),
                    _ => msg!("name-from-property", property = text(property)),
                }
            }
            Some(Step::Fragment) => msg!("name-from-fragment"),
            Some(Step::Prefixed | Step::PrefixedProperty) => match name.split_once(':') {
                Some(("", _)) => msg!("name-from-default-prefix"),
                Some((prefix, _)) if !name.starts_with('<') => {
                    msg!("name-from-prefix", prefix = text(prefix.to_owned()))
                }
                _ => msg!("name-from-iri"),
            },
            Some(Step::Iri) | None => msg!("name-from-iri"),
        }
    }
}

/// The name of `iri` from all documents of `snapshot`, without telling it apart from others (that takes the index).
pub(crate) fn name_of(
    snapshot: &Snapshot,
    iri: &str,
    names: &Names,
    shorts: &ShortNames,
) -> NameDto {
    let (at, name) = first_of(snapshot, iri, names, shorts);
    names.dto(at, &name, shorts, None)
}

#[cfg(test)]
thread_local! {
    /// How often this thread read the labels of an entity from all that mentions it.
    pub(crate) static LABELS_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The first name of `iri` from the labels in all documents of `snapshot`: its step and text.
fn first_of(snapshot: &Snapshot, iri: &str, names: &Names, shorts: &ShortNames) -> (usize, String) {
    #[cfg(test)]
    LABELS_READ.with(|read| read.set(read.get() + 1));
    let subject: Iri = model::iri(iri);
    let properties = names.properties();
    let values: Vec<LabelValue> = snapshot
        .documents()
        .flat_map(|document| {
            labels_of(document.store(), &subject, &properties)
                .filter_map(|label| names.value(label.property, label.text, label.lang))
                .collect::<Vec<_>>()
        })
        .collect();
    names.first(&Subject {
        iri,
        labels: values.iter().collect(),
        short: shorts.of(&subject),
        annotation_property: is_annotation_property(snapshot, &subject),
    })
}

/// The names of the entities of one snapshot as the settings give them: from the entity index where there is one that
/// fits, else each by itself, not told apart from others. A name outside the index costs a look at every component that
/// mentions the entity: many texts are named with [`KnownNames`].
pub(crate) struct Naming {
    shorts: ShortNames,
    snapshot: Snapshot,
    names: Arc<Names>,
    index: Option<Arc<EntityIndex>>,
}

/// A naming that finds each name once.
pub(crate) struct KnownNames {
    naming: Naming,
    made: HashMap<SharedStr, KnownName>,
}

/// How texts have one entity.
pub(crate) struct KnownName {
    /// Its name, if it has one of its own.
    own: Option<String>,
    /// Its short form.
    pub(crate) short: String,
}

impl KnownName {
    /// What it shows in a message: its name, else its short form.
    pub(crate) fn shown(&self) -> &str {
        self.own.as_ref().unwrap_or(&self.short)
    }
}

impl KnownNames {
    pub(crate) fn new(naming: Naming) -> KnownNames {
        KnownNames {
            naming,
            made: HashMap::new(),
        }
    }

    pub(crate) fn of(&mut self, iri: &str) -> &KnownName {
        let naming = &self.naming;
        self.made
            .entry(iri.to_owned().into())
            .or_insert_with(|| KnownName {
                own: naming.name(iri).map(|name| name.text),
                short: naming.short(iri),
            })
    }

    /// The axiom of `tokens` as rows show it, with the names of its entities.
    pub(crate) fn words(&mut self, tokens: &[tokens::Token]) -> String {
        tokens
            .iter()
            .map(|token| match token {
                tokens::Token::Entity { iri, .. } | tokens::Token::Iri { iri, .. } => {
                    let own = self.of(iri).own.clone();
                    own.unwrap_or_else(|| token.text())
                }
                _ => token.text(),
            })
            .collect()
    }
}

/// See [`Naming::key`].
#[derive(PartialEq, Eq)]
pub(crate) struct NamingKey {
    revision: model::Revision,
    names: Arc<Names>,
    settled: bool,
}

impl Naming {
    /// The names of `snapshot` after `names`; `index` fits both.
    pub(crate) fn new(
        snapshot: Snapshot,
        names: Arc<Names>,
        imports: &ImportCounts,
        index: Option<Arc<EntityIndex>>,
    ) -> Naming {
        Naming {
            shorts: ShortNames::new(&snapshot, imports),
            snapshot,
            names,
            index,
        }
    }

    /// Whether shared names are told apart.
    pub(crate) fn settled(&self) -> bool {
        self.index.is_some()
    }

    /// The name of `iri`; `None` for one that no document declares and no label names.
    pub(crate) fn name(&self, iri: &str) -> Option<NameDto> {
        if let Some(name) = self.index.as_ref().and_then(|index| index.name(iri)) {
            return Some(name);
        }
        let entity = model::iri(iri);
        let declared = self
            .snapshot
            .documents()
            .any(|document| document.store().declarations(&entity).next().is_some());
        // Every component that uses it would be looked at for a label the vocabularies do not have.
        if !declared && analysis::names::is_built_in(iri) {
            return None;
        }
        let (at, name) = first_of(&self.snapshot, iri, &self.names, &self.shorts);
        let labelled = matches!(self.names.steps.get(at), Some(Step::Annotation { .. }));
        (declared || labelled).then(|| self.names.dto(at, &name, &self.shorts, None))
    }

    /// The name of `iri` for a window, which has to show something in any case.
    pub(crate) fn shown(&self, iri: &str) -> EntityName {
        let short = self.short(iri);
        match self.name(iri) {
            Some(name) => EntityName {
                text: name.text,
                short,
                shared: name.ambiguous,
                own: true,
            },
            None => EntityName {
                text: short.clone(),
                short,
                shared: None,
                own: false,
            },
        }
    }

    /// What its names depend on: equal for namings that name every entity alike.
    pub(crate) fn key(&self) -> NamingKey {
        NamingKey {
            revision: self.snapshot.revision(),
            names: Arc::clone(&self.names),
            settled: self.settled(),
        }
    }

    /// The short form of `iri`.
    pub(crate) fn short(&self, iri: &str) -> String {
        self.shorts.of(&model::iri(iri))
    }

    /// The names of `entities` for a list in which no two may read alike: one that no document declares has the name
    /// its view shows, and those that share a name although all sources are used up, or not looked at yet, have their
    /// short name, else their IRI.
    pub(crate) fn each_apart(&self, entities: &[SharedStr]) -> Vec<String> {
        let mut out: Vec<String> = entities
            .iter()
            .map(|iri| {
                self.name(iri)
                    .unwrap_or_else(|| name_of(&self.snapshot, iri, &self.names, &self.shorts))
                    .text
            })
            .collect();
        let others: [fn(&Naming, &str) -> String; 2] = [Naming::short, |_, iri| iri.to_owned()];
        for other in others {
            let mut uses: HashMap<String, usize> = HashMap::new();
            for name in &out {
                *uses.entry(name.clone()).or_default() += 1;
            }
            for (name, iri) in out.iter_mut().zip(entities) {
                if uses.get(name).is_some_and(|uses| *uses > 1) {
                    *name = other(self, iri);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_languages_expand_to_primary() {
        let system = ["de-DE".to_owned(), "en-US".to_owned(), "de".to_owned()];
        let project = [" EN ", "de-CH", "en", "de-ch"].map(str::to_owned);
        let languages = Languages::new(Some(project.to_vec()), &system);
        assert_eq!(languages.system(), ["de-de", "de", "en-us", "en"]);
        // As spelt, for what is written; names compare without case.
        assert_eq!(languages.project, ["EN", "de-CH"]);
        let source = NameSource::Annotation {
            property: RDFS_LABEL.to_owned(),
            lang: NameLang::Project,
        };
        let rendering = Rendering {
            sources: vec![source],
            ..Rendering::default()
        };
        let langs: Vec<_> = Names::new(&rendering, &languages)
            .steps
            .into_iter()
            .map(|step| match step {
                Step::Annotation { lang, .. } => lang.flatten().unwrap_or_default(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(langs, ["en", "de-ch"]);
    }

    #[test]
    fn sources_read_from_settings() {
        assert_eq!(NameSource::parse(" Fragment "), Some(NameSource::Fragment));
        assert_eq!(
            NameSource::parse("rdfs:label@DE"),
            Some(NameSource::Annotation {
                property: RDFS_LABEL.to_owned(),
                lang: NameLang::Tag("de".to_owned())
            })
        );
        assert_eq!(
            NameSource::parse("<http://e/p>@system"),
            Some(NameSource::Annotation {
                property: "http://e/p".to_owned(),
                lang: NameLang::System
            })
        );
        assert_eq!(
            NameSource::parse("http://e/x@y.org/p"),
            Some(NameSource::Annotation {
                property: "http://e/x@y.org/p".to_owned(),
                lang: NameLang::Untagged
            })
        );
        for none in [
            "label",
            "rdfs:label@",
            "rdfs:label@d",
            "http://e/a b",
            "<http://e/a>b@en",
            "RDFS:label@de",
            "e:p",
            "<e>",
        ] {
            assert_eq!(NameSource::parse(none), None, "{none}");
        }
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = camino::Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        std::fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(
            root.join(settings::PROJECT_SETTINGS),
            "[rendering]\nnames = [\"nonsense\"]\ndisambiguate = false\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let settings = crate::project::read_settings(None, Some(&root));
        let rendering = Rendering::from_settings(&settings);
        assert_eq!(rendering.sources, Rendering::default().sources);
        assert!(!rendering.disambiguate && rendering.show_ambiguous);
        assert!(
            settings
                .problems()
                .any(|p| p.wrong == settings::Wrong::NoNameSource("nonsense".to_owned())),
            "the entry is a problem of the file"
        );
        let mut expected = Vec::new();
        for property in [RDFS_LABEL, SKOS_PREF_LABEL] {
            for lang in [
                NameLang::Project,
                NameLang::Untagged,
                NameLang::Interface,
                NameLang::System,
                NameLang::Tag("en".to_owned()),
            ] {
                expected.push(NameSource::Annotation {
                    property: property.to_owned(),
                    lang,
                });
            }
        }
        expected.extend([NameSource::Fragment, NameSource::Prefixed]);
        assert_eq!(Rendering::default().sources, expected);
    }

    #[test]
    fn every_name_source_reads_back_as_written() {
        let mut sources = vec![NameSource::Fragment, NameSource::Prefixed, NameSource::Iri];
        for property in [
            RDFS_LABEL,
            SKOS_PREF_LABEL,
            "http://e/p",
            "urn:e:p",
            "http://e/a@b",
            "http://u@e/p",
            "http://e/𝔘#名",
            "tag:example.org,2020:label",
            "e:p",
        ] {
            for lang in [
                NameLang::Untagged,
                NameLang::Tag("de-ch".to_owned()),
                NameLang::Project,
                NameLang::Interface,
                NameLang::System,
                NameLang::Any,
            ] {
                let property = property.to_owned();
                sources.push(NameSource::Annotation { property, lang });
            }
        }
        for source in sources {
            let written = source.written();
            assert_eq!(NameSource::parse(&written), Some(source), "{written}");
        }
    }

    #[test]
    fn steps_put_the_languages_in() {
        let languages = Languages::new(Some(vec!["de".to_owned()]), &["en-US".to_owned()]);
        let names = Names::new(&Rendering::default(), &languages);
        let value = |lang: Option<&str>, text: &str| LabelValue {
            property: 0,
            lang: lang.map(str::to_owned),
            text: text.to_owned(),
        };
        let pick = |labels: &[LabelValue]| {
            let subject = Subject {
                iri: "http://e/A",
                labels: labels.iter().collect(),
                short: "<http://e/A>".to_owned(),
                annotation_property: false,
            };
            names.first(&subject).1
        };
        // The project's language first, then none, then the system's, then English.
        assert_eq!(
            pick(&[
                value(Some("en"), "cell"),
                value(None, "plain"),
                value(Some("de"), "Zelle")
            ]),
            "Zelle"
        );
        assert_eq!(
            pick(&[value(Some("en"), "cell"), value(None, "plain")]),
            "plain"
        );
        assert_eq!(
            pick(&[value(Some("en"), "cell"), value(Some("en"), "a cell")]),
            "a cell"
        );
        // Other languages do not count: the fragment.
        assert_eq!(pick(&[value(Some("fr"), "cellule")]), "A");
    }
}
