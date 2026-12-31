//! The problems of one view: which diagnostics have a place in the view, in the order
//! the view shows it, and whether they count.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};
use model::{AxiomId, DocId};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::diagnostic::{Anchor, Diagnostic, Location, Severity};
use crate::dto::{DocIdDto, RevisionDto, SharedStr};
use crate::edit::HeaderField;
use crate::message::{Language, Message, Segment, msg, plain, shown};
use crate::view::{Naming, NamingKey};

/// One place of one diagnostic in a view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ViewProblem {
    /// The diagnostic.
    pub id: String,
    /// Its rule id.
    pub rule: &'static str,
    /// Its severity.
    pub severity: Severity,
    /// What is meant in the view.
    pub anchor: Anchor,
    /// For a value type, the path from the axiom to the annotation. Empty for the axiom itself.
    pub value_type_path: Option<Vec<u32>>,
    /// Counted in the pill: false in the usages of an entity. F2 visits those counted, except information.
    pub counted: bool,
}

/// The problems of one view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ViewProblems {
    /// The revision checked.
    pub revision: RevisionDto,
    /// Whether source texts are still being mapped after opening: the list may be incomplete.
    pub partial: bool,
    /// The problems in the order of the view; one per diagnostic and place.
    pub problems: Vec<ViewProblem>,
}

/// One place in a plain text editor, including places of project-wide problems.
#[derive(Clone, Debug, Serialize, Type)]
pub struct TextProblem {
    /// The diagnostic to show at this place.
    pub id: String,
    /// Its rule.
    pub rule: &'static str,
    /// Its severity.
    pub severity: Severity,
    /// A one-based line if known.
    pub line: Option<usize>,
    /// The exact range in editor units, if known.
    pub range: Option<crate::edit::RangeDto>,
}

/// The places a text editor can mark in an unchanged file.
#[derive(Clone, Debug, Serialize, Type)]
pub struct TextProblems {
    /// The revision checked.
    pub revision: RevisionDto,
    /// Whether the check is still running.
    pub partial: bool,
    /// The hash of the text used to map the places, absent when there were no places.
    pub hash: Option<String>,
    /// All marked places in this file, in text order.
    pub problems: Vec<TextProblem>,
}

/// Which problems the Problems window lists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Type)]
pub struct ProblemFilter {
    /// The severities shown; empty: all.
    pub severities: Vec<Severity>,
    /// Only the problems of the files of these ontologies, as the trees filter entities; the group `Project` stays.
    /// `None`: all.
    #[serde(default)]
    pub scope: Option<crate::view::EntityScope>,
    /// Only the problems whose message, rule, file or place in the model contain this text, ignoring case.
    /// `None` or empty: all.
    #[serde(default)]
    pub text: Option<String>,
    /// The language the window words the problems in, which `text` is looked for in.
    #[serde(default)]
    pub language: Language,
}

impl ProblemFilter {
    fn allows(&self, severity: Severity) -> bool {
        self.severities.is_empty() || self.severities.contains(&severity)
    }

    /// The text searched for, in lower case; `None` when there is none.
    fn needle(&self) -> Option<String> {
        self.text
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_lowercase)
    }
}

/// What the search of the Problems window looks in, for all diagnostics of an index.
struct Searched {
    language: Language,
    names: NamingKey,
    /// Per diagnostic, in lower case.
    texts: Vec<String>,
    /// Another number for other texts: the lists found with them are others then.
    stand: u64,
}

/// The names of entities as the search finds them, each made once: a project has far more problems than entities.
struct SearchedNames<'a> {
    naming: &'a Naming<'a>,
    made: HashMap<SharedStr, (String, String)>,
}

impl SearchedNames<'_> {
    /// The name `iri` shows and its short form.
    fn of(&mut self, iri: &str) -> &(String, String) {
        let naming = self.naming;
        self.made
            .entry(iri.to_owned().into())
            .or_insert_with(|| (naming.shown(iri).text, naming.short(iri)))
    }
}

/// What the search looks in for `d`, in lower case: the message in `language`, the rule, the file names and the places
/// in the model of its places; entities by the name they show, by their short form and by their IRI.
fn searchable(d: &Diagnostic, language: Language, names: &mut SearchedNames<'_>) -> String {
    let place = |message: Message| message.plain(language, |path| path.to_string());
    let file = |path: &Utf8Path| path.file_name().unwrap_or_default().to_owned();
    let segments = d.message.segments(language);
    let mut out = plain(&segments, file);
    if segments
        .iter()
        .any(|segment| matches!(segment, Segment::Entity(_)))
    {
        out.push(' ');
        out.push_str(&shown(&segments, file, |iri| names.of(iri).0.clone()));
        out.push(' ');
        out.push_str(&shown(&segments, file, |iri| names.of(iri).1.clone()));
    }
    out.push(' ');
    out.push_str(d.rule);
    let mut entity = |out: &mut String, iri: &str| {
        let (name, short) = names.of(iri);
        for text in [iri, name, short] {
            out.push(' ');
            out.push_str(text);
        }
    };
    for l in &d.locations {
        out.push(' ');
        out.push_str(l.file.file_name().unwrap_or_default());
        match &l.anchor {
            Some(Anchor::Prefix { name, .. }) => {
                out.push(' ');
                out.push_str(&place(msg!(
                    "place-prefix",
                    prefix = text(format!("{name}:"))
                )));
            }
            Some(Anchor::Header { field, .. }) => {
                out.push(' ');
                out.push_str(&place(match field {
                    crate::edit::HeaderField::OntologyIri => msg!("prompt-ontology-iri"),
                    crate::edit::HeaderField::VersionIri => msg!("prompt-version-iri"),
                }));
            }
            Some(Anchor::Entity { iri, .. }) => entity(&mut out, iri),
            Some(Anchor::Row { iri, .. }) => {
                if let Some(crate::view::ViewRef::Entity { iri }) = &l.view {
                    entity(&mut out, iri);
                }
                if let Some(iri) = iri {
                    entity(&mut out, iri);
                }
            }
            Some(Anchor::Document { .. }) => {
                out.push(' ');
                out.push_str(&place(msg!("place-ontology")));
            }
            None => {}
        }
    }
    out.to_lowercase()
}

/// What a filter lets through of one index: its severities, and its text with what that is looked for in.
pub(crate) struct Sieve<'a> {
    filter: &'a ProblemFilter,
    search: Option<(String, Arc<Searched>)>,
}

impl Sieve<'_> {
    /// Whether everything passes.
    fn open(&self) -> bool {
        self.filter.severities.is_empty() && self.search.is_none()
    }

    /// Whether the text of the filter is in what is searched for diagnostic `i`.
    fn finds(&self, i: usize) -> bool {
        self.search.as_ref().is_none_or(|(needle, searched)| {
            searched
                .texts
                .get(i)
                .is_some_and(|text| text.contains(needle))
        })
    }
}

/// Whether a group of the Problems window passes the ontology filter: the project's own, and files of `docs`.
fn group_in(key: &ProblemGroupKey, docs: Option<&std::collections::HashSet<DocId>>) -> bool {
    match (key, docs) {
        (ProblemGroupKey::File { doc, .. }, Some(docs)) => {
            doc.is_some_and(|d| docs.contains(&DocId::from(d)))
        }
        _ => true,
    }
}

/// What a group of the Problems window is.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum ProblemGroupKey {
    /// The problems of the project itself: `project.*` rules.
    Project,
    /// The problems whose main place is in a file.
    File {
        /// The file.
        path: Utf8PathBuf,
        /// The document, if the file is a loaded one.
        doc: Option<DocIdDto>,
    },
}

/// How many problems of each severity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Type)]
pub struct SeverityCounts {
    /// Errors.
    pub error: usize,
    /// Warnings.
    pub warning: usize,
    /// Weak warnings.
    pub weak_warning: usize,
    /// Information.
    pub info: usize,
}

impl SeverityCounts {
    fn add(&mut self, severity: Severity) {
        match severity {
            Severity::Error => self.error += 1,
            Severity::Warning => self.warning += 1,
            Severity::WeakWarning => self.weak_warning += 1,
            Severity::Info => self.info += 1,
        }
    }
}

/// A group of the Problems window with its counts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProblemGroup {
    /// What it is.
    pub key: ProblemGroupKey,
    /// The path of the file relative to the project folder; empty for the group of the project.
    pub title: String,
    /// The problems in it, by severity.
    pub counts: SeverityCounts,
}

/// The groups of the Problems window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProblemSummary {
    /// The latest revision.
    pub revision: RevisionDto,
    /// Whether that revision is still being checked: the problems are those of an older one, or what was found so far.
    pub partial: bool,
    /// Project first, then the files by path; groups without a problem the filter lets through are left out.
    pub groups: Vec<ProblemGroup>,
    /// Source texts are still being mapped after opening: the rules already run, the places follow.
    pub mapping: bool,
    /// Whether the problems have their places in the source texts (line, column); without, they have their place in the
    /// model only, which the views need.
    pub positioned: bool,
    /// Why the check of this revision failed, if it did (an error or a panic of the build); `retry_check` tries again.
    pub failed: Option<Message>,
    /// The fingerprint of the lists its groups come from; see [`ProblemPage::stand`].
    pub stand: u64,
}

/// The group of the Problems window of a tab in the foreground: the problems its view counts, under the filter of the
/// window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ViewProblemGroup {
    /// The latest revision.
    pub revision: RevisionDto,
    /// As [`ProblemSummary::partial`].
    pub partial: bool,
    /// The problems listed, by severity.
    pub counts: SeverityCounts,
    /// The problems the view counts that the filter lets through, once each, in the order of the view.
    pub items: Vec<Diagnostic>,
}

/// A part of [`ProblemFilter`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum ProblemFilterPart {
    /// The severities.
    Severities,
    /// The ontologies.
    Scope,
    /// The search text.
    Text,
}

/// Where the Problems window has a problem.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum ProblemSpot {
    /// It lists the problem.
    Listed {
        /// The problem.
        id: String,
        /// Its group.
        group: ProblemGroupKey,
        /// Its index among the problems of the group under the filter, as the pages count them.
        index: usize,
    },
    /// The filter leaves the problem out.
    Hidden {
        /// The parts of the filter that do so.
        by: Vec<ProblemFilterPart>,
    },
    /// There is no such problem any more.
    Gone,
}

/// The answer to where a problem is in the Problems window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProblemPlace {
    /// The latest revision.
    pub revision: RevisionDto,
    /// As [`ProblemPage::stand`]: the index counts in these lists.
    pub stand: u64,
    /// Where it is.
    pub spot: ProblemSpot,
}

/// One page of a group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProblemPage {
    /// The latest revision.
    pub revision: RevisionDto,
    /// How many problems the group has under the filter.
    pub total: usize,
    /// The problems from `offset`, by severity, then line and column.
    pub items: Vec<Diagnostic>,
    /// The lists the page comes from: equal for two answers whose groups hold the same problems in the same order with
    /// the same lines and columns, else different, also within one revision (the places in the texts come after the
    /// check). Pages of different stands do not join. At most 2^53 − 1, so that it stays exact as a JavaScript number.
    pub stand: u64,
}

/// Problems to group; several sources together have each problem once.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "type")]
pub enum ProblemSource {
    /// All the Problems window lists under the filter.
    All,
    /// One of its groups.
    Group {
        /// The group.
        key: ProblemGroupKey,
    },
    /// The group of the file of a document.
    File {
        /// The document.
        doc: DocIdDto,
    },
    /// These problems, in this order, whatever the filter; those that are gone are left out.
    Ids {
        /// Their ids.
        ids: Vec<String>,
    },
}

/// What problems are grouped by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Type)]
pub enum ProblemOrder {
    /// By nothing: one group, in the order of the sources.
    Given,
    /// Their severity, the most severe first.
    Severity,
    /// The entity whose view has their main place, by the names shown.
    Entity,
}

/// What a group of [`ProblemGroups`] holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum ListedGroupKey {
    /// All problems of the sources.
    All,
    /// Those of a severity.
    Severity {
        /// The severity.
        severity: Severity,
    },
    /// Those of an entity.
    Entity {
        /// Its IRI; `None` for the problems that are of no entity.
        iri: Option<SharedStr>,
    },
}

/// A group of problems, which the window loads by their ids as they come into sight.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ListedGroup {
    /// What it holds.
    pub key: ListedGroupKey,
    /// The name its entity shows, unlike that of every other group. Its text alone: there can be ten thousands.
    pub entity: Option<String>,
    /// The problems in it, by severity.
    pub counts: SeverityCounts,
    /// Their ids, in the order of the sources.
    pub ids: Vec<String>,
}

/// Problems in groups other than by file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProblemGroups {
    /// The latest revision.
    pub revision: RevisionDto,
    /// As [`ProblemSummary::partial`].
    pub partial: bool,
    /// As [`ProblemPage::stand`].
    pub stand: u64,
    /// The groups with a problem.
    pub groups: Vec<ListedGroup>,
}

/// A range of a source text with problems, in editor positions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProblemMark {
    /// From.
    pub from: usize,
    /// To.
    pub to: usize,
    /// The highest severity of its problems; never information.
    pub severity: Severity,
    /// The diagnostics there.
    pub ids: Vec<String>,
}

/// Where a problem is in the text of a source editor, in editor positions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum SourcePlace {
    /// In the text of `version`.
    At {
        /// The version of the text of the document, as an opened source names it.
        version: RevisionDto,
        /// From.
        from: usize,
        /// To.
        to: usize,
    },
    /// The problems are not found in the latest text yet; the window is told once they are.
    Later,
    /// The problem is gone, or has no such place in a source text.
    Gone,
}

/// A mark on the scroll bar of a source text.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct StripeMark {
    /// Where it is, from 0 to 1.
    pub at: f32,
    /// The highest severity of the problems in its part of the file.
    pub severity: Severity,
    /// The first line of those problems, from 1.
    pub line: usize,
}

/// The most marks a scroll bar gets.
pub const MAX_STRIPE_MARKS: usize = 400;

/// A range of a source text with problems, in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ByteMark {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) severity: Severity,
    pub(crate) ids: Vec<String>,
    pub(crate) line: usize,
}

/// A group in the index: its diagnostics by severity, line and column.
struct Group {
    key: ProblemGroupKey,
    title: String,
    items: Vec<usize>,
}

/// The file and document of a group of problems in a file; `None` in its place is the project.
type FileGroup = (Arc<Utf8Path>, Option<DocIdDto>);

/// A place of a diagnostic: the diagnostic and which of its locations.
#[derive(Clone, Copy)]
struct Hit {
    diagnostic: usize,
    location: usize,
}

/// The diagnostics of one revision with the indexes the views ask by: never a scan over all
/// diagnostics, go-base has about 147 000.
#[derive(Default)]
pub(crate) struct DiagnosticIndex {
    diagnostics: Vec<Diagnostic>,
    by_id: HashMap<String, usize>,
    /// The Problems window groups project diagnostics together even across several files.
    by_file: HashMap<Arc<Utf8Path>, Vec<Hit>>,
    by_axiom: HashMap<AxiomId, Vec<Hit>>,
    by_doc: HashMap<DocId, Vec<Hit>>,
    by_entity: HashMap<SharedStr, Vec<Hit>>,
    /// Per document the places with a range, without information, by start.
    ranges: HashMap<DocId, Vec<RangeHit>>,
    groups: Vec<Group>,
    /// The source texts the places were found in, `None` without them.
    texts: Option<TextsKey>,
    /// What the search looks in, as the last search made it.
    searched: std::sync::Mutex<Option<Arc<Searched>>>,
    /// The stand of the lists: see [`ProblemPage::stand`].
    stand: u64,
}

/// The versions of the source texts of the documents: a text that changes is another `Arc`. The weak references keep
/// its address from being given to a newer text.
#[derive(Clone)]
pub(crate) struct TextsKey(Vec<(DocId, std::sync::Weak<syntax::SourceText>)>);

impl PartialEq for TextsKey {
    fn eq(&self, other: &TextsKey) -> bool {
        self.0.len() == other.0.len()
            && self
                .0
                .iter()
                .zip(&other.0)
                .all(|((a, v), (b, w))| a == b && std::sync::Weak::ptr_eq(v, w))
    }
}

/// The key of `sources`.
pub(crate) fn texts_key(sources: &syntax::Sources) -> TextsKey {
    TextsKey(
        sources
            .iter()
            .map(|(doc, text)| (doc, std::sync::Arc::downgrade(text)))
            .collect(),
    )
}

/// A place with a range in a source text.
#[derive(Clone, Copy)]
struct RangeHit {
    start: usize,
    end: usize,
    line: usize,
    diagnostic: usize,
}

impl DiagnosticIndex {
    /// All marked locations of this file, regardless of the diagnostic's main place or group.
    pub(crate) fn file_locations(&self, path: &Utf8Path) -> Vec<(&Diagnostic, &Location)> {
        let hits = self.by_file.get(path).or_else(|| {
            let wanted = crate::paths::Located::of(path);
            self.by_file
                .iter()
                .find(|(file, _)| wanted.same_as(file))
                .map(|(_, hits)| hits)
        });
        hits.into_iter()
            .flatten()
            .map(|hit| {
                let diagnostic = &self.diagnostics[hit.diagnostic];
                (diagnostic, &diagnostic.locations[hit.location])
            })
            .collect()
    }

    /// The group of the problems in the file `path`, by place on the file system: how a text tab finds its group.
    pub(crate) fn group_of_file(&self, path: &Utf8Path) -> Option<ProblemGroupKey> {
        self.groups
            .iter()
            .find(|group| match &group.key {
                ProblemGroupKey::File { path: file, .. } => crate::paths::same_location(file, path),
                ProblemGroupKey::Project => false,
            })
            .map(|group| group.key.clone())
    }

    /// Indexes `diagnostics`.
    pub(crate) fn new(diagnostics: Vec<Diagnostic>, root: &Utf8Path) -> DiagnosticIndex {
        let mut index = DiagnosticIndex::default();
        // By shared path: the owned key of a group is made once per group, not per problem.
        let mut groups: HashMap<Option<FileGroup>, Vec<usize>> = HashMap::new();
        for (i, diagnostic) in diagnostics.iter().enumerate() {
            index.by_id.entry(diagnostic.id.clone()).or_insert(i);
            let key = match diagnostic.location() {
                // Conflicts between files belong to the project; an axiom beyond a target to its file.
                _ if diagnostic.rule.starts_with("project.")
                    && diagnostic.rule != super::rules::PROJECT_PROFILE_EXCEEDED =>
                {
                    None
                }
                Some(l) => Some((Arc::clone(&l.file), l.doc.map(Into::into))),
                None => None,
            };
            groups.entry(key).or_default().push(i);
            for (j, location) in diagnostic.locations.iter().enumerate() {
                if diagnostic.severity != Severity::Info
                    && let (Some(doc), Some(range)) = (location.doc, &location.range)
                {
                    index.ranges.entry(doc).or_default().push(RangeHit {
                        start: range.start,
                        end: range.end,
                        line: location.line.unwrap_or(1),
                        diagnostic: i,
                    });
                }
                let hit = Hit {
                    diagnostic: i,
                    location: j,
                };
                index
                    .by_file
                    .entry(Arc::clone(&location.file))
                    .or_default()
                    .push(hit);
                match &location.anchor {
                    Some(Anchor::Row { axiom, .. }) => {
                        index.by_axiom.entry((*axiom).into()).or_default().push(hit);
                    }
                    Some(
                        Anchor::Prefix { doc, .. }
                        | Anchor::Header { doc, .. }
                        | Anchor::Document { doc },
                    ) => index.by_doc.entry((*doc).into()).or_default().push(hit),
                    Some(Anchor::Entity { iri, .. }) => {
                        index.by_entity.entry(iri.clone()).or_default().push(hit);
                    }
                    None => {}
                }
            }
        }
        for hits in index.ranges.values_mut() {
            hits.sort_by_key(|h| (h.start, h.end, h.diagnostic));
        }
        let place = |d: &Diagnostic| {
            let l = d.location();
            (
                d.severity,
                l.and_then(|l| l.line).unwrap_or(0),
                l.and_then(|l| l.column).unwrap_or(0),
            )
        };
        let mut groups: Vec<Group> = groups
            .into_iter()
            .map(|(key, mut items)| {
                items.sort_by_key(|i| (place(&diagnostics[*i]), *i));
                let key = match key {
                    None => ProblemGroupKey::Project,
                    Some((path, doc)) => ProblemGroupKey::File {
                        path: path.to_path_buf(),
                        doc,
                    },
                };
                let title = match &key {
                    ProblemGroupKey::Project => String::new(),
                    ProblemGroupKey::File { path, .. } => crate::paths::shown(root, path),
                };
                Group { key, title, items }
            })
            .collect();
        groups.sort_by(|a, b| match (&a.key, &b.key) {
            (ProblemGroupKey::Project, ProblemGroupKey::Project) => std::cmp::Ordering::Equal,
            (ProblemGroupKey::Project, _) => std::cmp::Ordering::Less,
            (_, ProblemGroupKey::Project) => std::cmp::Ordering::Greater,
            _ => a.title.cmp(&b.title),
        });
        index.stand = stand_of(&groups, &diagnostics);
        index.groups = groups;
        index.diagnostics = diagnostics;
        index
    }

    /// The stand of the lists under `sieve`, which pages and summaries name: another one also when a search finds other
    /// texts, as after a label was renamed.
    pub(crate) fn stand(&self, sieve: Option<&Sieve<'_>>) -> u64 {
        let searched = sieve.and_then(|sieve| sieve.search.as_ref());
        self.stand ^ searched.map_or(0, |(_, searched)| searched.stand)
    }

    /// The index with the problems of `rules` replaced by `new` (settled and sorted like the rest), the rest and
    /// the source texts as they were.
    pub(crate) fn replacing(
        &self,
        rules: &[&str],
        new: Vec<Diagnostic>,
        root: &Utf8Path,
    ) -> DiagnosticIndex {
        let mut all: Vec<Diagnostic> = self
            .diagnostics
            .iter()
            .filter(|d| !rules.contains(&d.rule))
            .cloned()
            .chain(new)
            .collect();
        super::sort(&mut all);
        let mut index = DiagnosticIndex::new(all, root);
        index.texts = self.texts.clone();
        index
    }

    /// The index, made without the source texts, with what `before` knew from them until they are looked at again: the
    /// lines of the problems both have, and of those found only in a text the ones `keep` leaves. So the order of
    /// the lists holds. The ranges are left out: they are of the older text.
    pub(crate) fn with_former_places(
        self,
        before: &DiagnosticIndex,
        keep: impl FnOnce(&mut Vec<Diagnostic>),
        root: &Utf8Path,
    ) -> DiagnosticIndex {
        let mut gone: Vec<Diagnostic> = before
            .diagnostics
            .iter()
            .filter(|d| of_text(d) && !self.by_id.contains_key(&d.id))
            .cloned()
            .map(|mut d| {
                for place in d.locations.iter_mut().chain(&mut d.related) {
                    place.range = None;
                }
                d
            })
            .collect();
        keep(&mut gone);
        let mut all = self.diagnostics;
        for d in &mut all {
            let Some(&i) = before.by_id.get(&d.id) else {
                continue;
            };
            let former = &before.diagnostics[i];
            let places = (d.locations.iter_mut().zip(&former.locations))
                .chain(d.related.iter_mut().zip(&former.related));
            for (place, was) in places {
                if place.line.is_none() && place.file == was.file && place.anchor == was.anchor {
                    place.line = was.line;
                    place.column = was.column;
                }
            }
        }
        all.extend(gone);
        super::sort(&mut all);
        DiagnosticIndex::new(all, root)
    }

    /// Marks the index as made with the source texts `texts` (places in the text).
    pub(crate) fn with_texts(mut self, texts: TextsKey) -> DiagnosticIndex {
        self.texts = Some(texts);
        self
    }

    /// Whether the problems have their places in the source texts.
    pub(crate) fn positioned(&self) -> bool {
        self.texts.is_some()
    }

    /// Whether the problems have their places in exactly the source texts `texts`.
    pub(crate) fn fits_texts(&self, texts: &TextsKey) -> bool {
        self.texts.as_ref() == Some(texts)
    }

    /// What `filter` lets through of the index; its text is also looked for in the names `naming` gives entities.
    pub(crate) fn sieve<'f, 'n>(
        &self,
        filter: &'f ProblemFilter,
        naming: impl FnOnce() -> Naming<'n>,
    ) -> Sieve<'f> {
        Sieve {
            filter,
            search: filter
                .needle()
                .map(|needle| (needle, self.searched(filter.language, &naming()))),
        }
    }

    fn searched(&self, language: Language, naming: &Naming<'_>) -> Arc<Searched> {
        use std::hash::{Hash, Hasher};
        let mut kept = self
            .searched
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let names = naming.key();
        if let Some(kept) = &*kept
            && kept.language == language
            && kept.names == names
        {
            return Arc::clone(kept);
        }
        let mut made = SearchedNames {
            naming,
            made: HashMap::new(),
        };
        let texts: Vec<String> = self
            .diagnostics
            .iter()
            .map(|d| searchable(d, language, &mut made))
            .collect();
        let mut hasher = std::hash::DefaultHasher::new();
        texts.hash(&mut hasher);
        let searched = Arc::new(Searched {
            language,
            names,
            texts,
            stand: exact(hasher.finish()),
        });
        *kept = Some(Arc::clone(&searched));
        searched
    }

    /// Whether diagnostic `i` passes `sieve`, which is of this index.
    fn passes(&self, i: usize, sieve: &Sieve<'_>) -> bool {
        sieve.filter.allows(self.diagnostics[i].severity) && sieve.finds(i)
    }

    /// The groups of the Problems window under `sieve`.
    pub(crate) fn groups(
        &self,
        sieve: &Sieve<'_>,
        docs: Option<&std::collections::HashSet<DocId>>,
    ) -> Vec<ProblemGroup> {
        self.groups
            .iter()
            .filter(|g| group_in(&g.key, docs))
            .filter_map(|g| {
                let mut counts = SeverityCounts::default();
                for i in &g.items {
                    if self.passes(*i, sieve) {
                        counts.add(self.diagnostics[*i].severity);
                    }
                }
                (counts != SeverityCounts::default()).then(|| ProblemGroup {
                    key: g.key.clone(),
                    title: g.title.clone(),
                    counts,
                })
            })
            .collect()
    }

    /// `limit` diagnostics of group `key` under `sieve`, from `offset`, and how many there are.
    pub(crate) fn page(
        &self,
        key: &ProblemGroupKey,
        sieve: &Sieve<'_>,
        docs: Option<&std::collections::HashSet<DocId>>,
        offset: usize,
        limit: usize,
    ) -> (usize, Vec<Diagnostic>) {
        let Some(group) = self
            .groups
            .iter()
            .find(|g| &g.key == key && group_in(&g.key, docs))
        else {
            return (0, Vec::new());
        };
        if sieve.open() {
            let items = group.items.iter().skip(offset).take(limit);
            return (
                group.items.len(),
                items.map(|i| self.diagnostics[*i].clone()).collect(),
            );
        }
        let all: Vec<usize> = group
            .items
            .iter()
            .copied()
            .filter(|i| self.passes(*i, sieve))
            .collect();
        let items = all.iter().skip(offset).take(limit);
        (
            all.len(),
            items.map(|i| self.diagnostics[*i].clone()).collect(),
        )
    }

    /// The problems of `sources` that `sieve` lets through, in the files of `docs`, once each and in their order.
    pub(crate) fn of_sources(
        &self,
        sources: &[ProblemSource],
        sieve: &Sieve<'_>,
        docs: Option<&HashSet<DocId>>,
    ) -> Vec<usize> {
        let mut out = Vec::new();
        let mut taken = vec![false; self.diagnostics.len()];
        let mut take = |i: usize| {
            if !std::mem::replace(&mut taken[i], true) {
                out.push(i);
            }
        };
        for source in sources {
            let only: Box<dyn Fn(&ProblemGroupKey) -> bool> = match source {
                ProblemSource::Ids { ids } => {
                    ids.iter()
                        .filter_map(|id| self.by_id.get(id))
                        .for_each(|i| take(*i));
                    continue;
                }
                ProblemSource::All => Box::new(|_| true),
                ProblemSource::Group { key } => Box::new(move |group| group == key),
                ProblemSource::File { doc: of } => Box::new(
                    move |group| matches!(group, ProblemGroupKey::File { doc: Some(doc), .. } if doc == of),
                ),
            };
            for group in &self.groups {
                if !only(&group.key) || !group_in(&group.key, docs) {
                    continue;
                }
                group
                    .items
                    .iter()
                    .filter(|i| self.passes(**i, sieve))
                    .for_each(|i| take(*i));
            }
        }
        out
    }

    /// The problems `items` in groups by `order`; `name` names an entity, given a document that has a problem of it.
    pub(crate) fn grouped(
        &self,
        items: &[usize],
        order: ProblemOrder,
        name: impl Fn(&[(SharedStr, Option<DocId>)]) -> Vec<String>,
    ) -> Vec<ListedGroup> {
        let group = |key, entity, items: &[usize]| {
            let mut counts = SeverityCounts::default();
            for i in items {
                counts.add(self.diagnostics[*i].severity);
            }
            ListedGroup {
                key,
                entity,
                counts,
                ids: items
                    .iter()
                    .map(|i| self.diagnostics[*i].id.clone())
                    .collect(),
            }
        };
        match order {
            ProblemOrder::Given if items.is_empty() => Vec::new(),
            ProblemOrder::Given => vec![group(ListedGroupKey::All, None, items)],
            ProblemOrder::Severity => {
                let mut by: BTreeMap<Severity, Vec<usize>> = BTreeMap::new();
                for i in items {
                    by.entry(self.diagnostics[*i].severity)
                        .or_default()
                        .push(*i);
                }
                by.into_iter()
                    .map(|(severity, items)| {
                        group(ListedGroupKey::Severity { severity }, None, &items)
                    })
                    .collect()
            }
            ProblemOrder::Entity => {
                let mut none = Vec::new();
                let mut by: HashMap<&SharedStr, (Option<DocId>, Vec<usize>)> = HashMap::new();
                for i in items {
                    let place = self.diagnostics[*i].location();
                    match place.and_then(|place| place.view.as_ref()) {
                        Some(crate::view::ViewRef::Entity { iri }) => by
                            .entry(iri)
                            .or_insert_with(|| (place.and_then(|place| place.doc), Vec::new()))
                            .1
                            .push(*i),
                        _ => none.push(*i),
                    }
                }
                let (entities, lists): (Vec<_>, Vec<_>) = by
                    .into_iter()
                    .map(|(iri, (doc, items))| ((iri.clone(), doc), items))
                    .unzip();
                let mut groups: Vec<(String, ListedGroup)> = name(&entities)
                    .into_iter()
                    .zip(entities)
                    .zip(&lists)
                    .map(|((shown, (iri, _)), items)| {
                        let sorted = shown.to_lowercase();
                        let key = ListedGroupKey::Entity { iri: Some(iri) };
                        (sorted, group(key, Some(shown), items))
                    })
                    .collect();
                groups.sort_by(|(a, x), (b, y)| {
                    let iri = |group: &ListedGroup| match &group.key {
                        ListedGroupKey::Entity { iri } => iri.clone(),
                        _ => None,
                    };
                    a.cmp(b).then_with(|| iri(x).cmp(&iri(y)))
                });
                let mut groups: Vec<ListedGroup> =
                    groups.into_iter().map(|(_, group)| group).collect();
                if !none.is_empty() {
                    groups.push(group(ListedGroupKey::Entity { iri: None }, None, &none));
                }
                groups
            }
        }
    }

    /// Where the first of the problems `ids` that `sieve` lets through is listed; without one, what hides the first
    /// there is.
    pub(crate) fn spot(
        &self,
        ids: &[String],
        sieve: &Sieve<'_>,
        docs: Option<&HashSet<DocId>>,
    ) -> ProblemSpot {
        // Once for all ids: a text can have ten thousands of problems.
        let mut group_of: Vec<Option<&Group>> = vec![None; self.diagnostics.len()];
        for group in &self.groups {
            for i in &group.items {
                group_of[*i] = Some(group);
            }
        }
        let mut hidden: Option<ProblemSpot> = None;
        for id in ids {
            let Some(&i) = self.by_id.get(id) else {
                continue;
            };
            let passes = self.passes(i, sieve);
            if !passes && hidden.is_some() {
                continue;
            }
            let Some(group) = group_of.get(i).copied().flatten() else {
                continue;
            };
            let inside = group_in(&group.key, docs);
            if inside && passes {
                let index = group
                    .items
                    .iter()
                    .take_while(|other| **other != i)
                    .filter(|other| self.passes(**other, sieve))
                    .count();
                return ProblemSpot::Listed {
                    id: id.clone(),
                    group: group.key.clone(),
                    index,
                };
            }
            hidden.get_or_insert_with(|| {
                let mut by = Vec::new();
                if !sieve.filter.allows(self.diagnostics[i].severity) {
                    by.push(ProblemFilterPart::Severities);
                }
                if !inside {
                    by.push(ProblemFilterPart::Scope);
                }
                if !sieve.finds(i) {
                    by.push(ProblemFilterPart::Text);
                }
                ProblemSpot::Hidden { by }
            });
        }
        hidden.unwrap_or(ProblemSpot::Gone)
    }

    /// The ranges of `doc` with problems overlapping `within` (all if `None`), places with the same range joined,
    /// in text order.
    pub(crate) fn marks(&self, doc: DocId, within: Option<(usize, usize)>) -> Vec<ByteMark> {
        let Some(hits) = self.ranges.get(&doc) else {
            return Vec::new();
        };
        let upto = within.map_or(hits.len(), |(_, end)| {
            hits.partition_point(|h| h.start <= end)
        });
        let mut out: Vec<ByteMark> = Vec::new();
        for hit in &hits[..upto] {
            if within.is_some_and(|(start, _)| hit.end < start) {
                continue;
            }
            let diagnostic = &self.diagnostics[hit.diagnostic];
            match out.last_mut() {
                Some(last) if last.start == hit.start && last.end == hit.end => {
                    last.severity = last.severity.min(diagnostic.severity);
                    if !last.ids.contains(&diagnostic.id) {
                        last.ids.push(diagnostic.id.clone());
                    }
                }
                _ => out.push(ByteMark {
                    start: hit.start,
                    end: hit.end,
                    severity: diagnostic.severity,
                    ids: vec![diagnostic.id.clone()],
                    line: hit.line,
                }),
            }
        }
        out
    }

    /// The problems of a view that the Problems window lists for its tab: those of `problems` that count, once each and
    /// in their order, that pass the severities and the search of `sieve` as a group of the window does. The
    /// ontology filter does not apply: the tab shows what it shows.
    pub(crate) fn listed(
        &self,
        problems: &[ViewProblem],
        sieve: &Sieve<'_>,
    ) -> (SeverityCounts, Vec<Diagnostic>) {
        let mut seen = HashSet::new();
        let mut counts = SeverityCounts::default();
        let mut items = Vec::new();
        for p in problems.iter().filter(|p| p.counted) {
            if !seen.insert(p.id.as_str()) {
                continue;
            }
            let Some(&i) = self.by_id.get(&p.id) else {
                continue;
            };
            if self.passes(i, sieve) {
                counts.add(self.diagnostics[i].severity);
                items.push(self.diagnostics[i].clone());
            }
        }
        (counts, items)
    }

    /// The diagnostics with `ids`, in that order; unknown ids are left out.
    pub(crate) fn by_ids(&self, ids: &[String]) -> Vec<Diagnostic> {
        ids.iter()
            .filter_map(|id| self.by_id.get(id))
            .map(|i| self.diagnostics[*i].clone())
            .collect()
    }

    /// The place of the problem `id`: where it is, or the `related` place it names; `None` if it has none.
    pub(crate) fn place(&self, id: &str, related: Option<usize>) -> Option<&Location> {
        let diagnostic = &self.diagnostics[*self.by_id.get(id)?];
        match related {
            None => diagnostic.location(),
            Some(n) => diagnostic.related.get(n),
        }
    }

    /// The problems of an ontology view in its order: the document as a whole, the header fields, the ontology
    /// annotations, the imports, the prefixes, the general class axioms.
    pub(crate) fn of_ontology(
        &self,
        doc: DocId,
        annotations: &[AxiomId],
        imports: &[AxiomId],
        prefixes: &[String],
        general_class_axioms: &[AxiomId],
    ) -> Vec<ViewProblem> {
        let mut out = Collector::default();
        let own = self.by_doc.get(&doc).map(Vec::as_slice).unwrap_or_default();
        let wanted =
            |hit: &&Hit, keep: &dyn Fn(&Anchor) -> bool| self.anchor(**hit).is_some_and(keep);
        let select = |keep: &dyn Fn(&Anchor) -> bool| -> Vec<Hit> {
            own.iter().filter(|h| wanted(h, keep)).copied().collect()
        };
        self.push(
            &mut out,
            &select(&|a| matches!(a, Anchor::Document { .. })),
            true,
        );
        for field in [HeaderField::OntologyIri, HeaderField::VersionIri] {
            self.push(
                &mut out,
                &select(&|a| matches!(a, Anchor::Header { field: f, .. } if *f == field)),
                true,
            );
        }
        for axiom in annotations.iter().chain(imports) {
            self.push_axiom(&mut out, *axiom, true);
        }
        for name in prefixes {
            self.push(
                &mut out,
                &select(&|a| matches!(a, Anchor::Prefix { name: n, .. } if n == name)),
                true,
            );
        }
        for axiom in general_class_axioms {
            self.push_axiom(&mut out, *axiom, true);
        }
        out.problems
    }

    /// The problems of an entity view in its order: the IRI line, then the rows of the sections; `rows` has each
    /// row with whether it counts (not in the usages).
    pub(crate) fn of_entity(&self, iri: &str, rows: &[(AxiomId, bool)]) -> Vec<ViewProblem> {
        let mut out = Collector::default();
        if let Some(hits) = self.by_entity.get(iri) {
            self.push(&mut out, hits, true);
        }
        for (axiom, counted) in rows {
            self.push_axiom(&mut out, *axiom, *counted);
        }
        out.problems
    }

    fn anchor(&self, hit: Hit) -> Option<&Anchor> {
        self.diagnostics[hit.diagnostic].locations[hit.location]
            .anchor
            .as_ref()
    }

    fn push_axiom(&self, out: &mut Collector, axiom: AxiomId, counted: bool) {
        if let Some(hits) = self.by_axiom.get(&axiom) {
            self.push(out, hits, counted);
        }
    }

    /// Adds `hits` in the order of their places in the text; a diagnostic counts once per anchor.
    fn push(&self, out: &mut Collector, hits: &[Hit], counted: bool) {
        let mut hits = hits.to_vec();
        hits.sort_by_key(|h| {
            let start = self.diagnostics[h.diagnostic].locations[h.location]
                .range
                .as_ref()
                .map_or(0, |r| r.start);
            (start, h.diagnostic)
        });
        for hit in hits {
            let diagnostic = &self.diagnostics[hit.diagnostic];
            let Some(anchor) = self.anchor(hit) else {
                continue;
            };
            if !out.seen.insert((hit.diagnostic, anchor.clone())) {
                continue;
            }
            out.problems.push(ViewProblem {
                id: diagnostic.id.clone(),
                rule: diagnostic.rule,
                severity: diagnostic.severity,
                anchor: anchor.clone(),
                value_type_path: match &diagnostic.origin {
                    super::Origin::Finding(finding) => match &finding.kind {
                        analysis::FindingKind::NoLanguage { path, .. } => Some(path.clone()),
                        _ => None,
                    },
                    _ => None,
                },
                counted,
            });
        }
    }
}

#[derive(Default)]
struct Collector {
    problems: Vec<ViewProblem>,
    seen: HashSet<(usize, Anchor)>,
}

/// Whether `d` is found in the source text alone: a syntax error, a repeated statement, or a statement that is no axiom.
fn of_text(d: &Diagnostic) -> bool {
    d.rule == super::rules::SYNTAX_PARSE_ERROR
        || d.rule == super::rules::SYNTAX_DUPLICATE_STATEMENT
        || matches!(&d.origin, super::Origin::Finding(f) if f.key.starts_with(super::residual::KEY))
}

/// The stand of `groups`: a fingerprint of each group's problems in their order, with their places.
fn stand_of(groups: &[Group], diagnostics: &[Diagnostic]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    for group in groups {
        group.title.hash(&mut hasher);
        for &i in &group.items {
            let d = &diagnostics[i];
            d.id.hash(&mut hasher);
            d.location().map(|l| (l.line, l.column)).hash(&mut hasher);
        }
    }
    exact(hasher.finish())
}

/// As much of `hash` as a JavaScript number holds exactly.
fn exact(hash: u64) -> u64 {
    hash & ((1 << 53) - 1)
}
