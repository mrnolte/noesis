//! Diagnostics: one structure for every problem, with rule id, severity, places, message and quick
//! fixes.
//!
//! They come from the syntax layer (broken regions), from loading and the resolver (imports, catalogs) and from the
//! rules of `analysis`: `analysis` finds problems on the level of the model, this module
//! places them in the source texts ([`locate`]), says what they mean and how to fix them, rule by rule ([`telling`]),
//! and plans the quick fixes ([`fixes`]).

pub(crate) mod cache;
pub(crate) mod context;
pub(crate) mod external;
pub mod fixes;
pub(crate) mod language;
pub(crate) mod locate;
pub(crate) mod project;
pub(crate) mod rejection;
pub(crate) mod render;
pub(crate) mod residual;
pub(crate) mod rule_words;
pub mod settings;
pub(crate) mod suppress;
pub(crate) mod telling;
pub mod view;
pub(crate) mod web;

use std::ops::Range;
use std::sync::{Arc, LazyLock};

use camino::{Utf8Path, Utf8PathBuf};
use model::{AxiomId, DocId};
use serde::{Deserialize, Serialize};
use specta::Type;
use syntax::Text;

use crate::dto::{AxiomIdDto, DocIdDto, SharedStr};
use crate::edit::HeaderField;
use crate::message::Message;
#[cfg(test)]
use crate::message::msg;
use crate::view::ViewRef;

/// The rule ids.
pub use analysis::ids as rules;
pub use fixes::{ChangeRow, InputKind, QuickFix, QuickFixKind, QuickFixPreview};
pub use suppress::{SuppressScope, SuppressionDto};

/// How severe a problem is.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
pub enum Severity {
    /// Wrong; `noesis check` fails.
    Error,
    /// Probably wrong.
    Warning,
    /// Worth a look.
    WeakWarning,
    /// For information.
    Info,
}

impl From<analysis::Severity> for Severity {
    fn from(severity: analysis::Severity) -> Severity {
        match severity {
            analysis::Severity::Error => Severity::Error,
            analysis::Severity::Warning => Severity::Warning,
            analysis::Severity::WeakWarning => Severity::WeakWarning,
            analysis::Severity::Info => Severity::Info,
        }
    }
}

impl Severity {
    /// The name as in the specification.
    pub fn name(self) -> &'static str {
        match self {
            Severity::Error => "Error",
            Severity::Warning => "Warning",
            Severity::WeakWarning => "WeakWarning",
            Severity::Info => "Info",
        }
    }
}

/// Where a problem is: the smallest element known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Location {
    /// The file.
    #[serde(serialize_with = "crate::dto::shared_path")]
    #[specta(type = Utf8PathBuf)]
    pub file: Arc<Utf8Path>,
    /// The line, counted from 1.
    pub line: Option<usize>,
    /// The column of the first character, counted from 1 in characters.
    pub column: Option<usize>,
    /// The byte range in the file.
    pub range: Option<Range<usize>>,
    /// The document, if the file is a loaded one.
    #[serde(serialize_with = "crate::dto::opt_doc_id")]
    #[specta(type = Option<DocIdDto>)]
    pub doc: Option<DocId>,
    /// The axiom, if the problem belongs to one.
    #[serde(serialize_with = "crate::dto::opt_axiom_id")]
    #[specta(type = Option<AxiomIdDto>)]
    pub axiom: Option<AxiomId>,
    /// What the place is in a view; `None` for places without a model target.
    pub anchor: Option<Anchor>,
    /// The view the place is edited in; `None`: the UI opens the file as text at `line`.
    pub view: Option<ViewRef>,
}

/// What a place is in a view.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum Anchor {
    /// A row; with `iri`, every token of that IRI in it, with `literal`, the literal token of that lexical form
    /// (also inside the row's nested annotations); with neither, the whole row.
    Row {
        /// The axiom.
        axiom: AxiomIdDto,
        /// The IRI whose tokens are meant.
        iri: Option<SharedStr>,
        /// The lexical form of the literal meant.
        literal: Option<SharedStr>,
    },
    /// The prefix declaration `name`.
    Prefix {
        /// The document.
        doc: DocIdDto,
        /// The prefix name.
        name: String,
    },
    /// A field of the ontology header.
    Header {
        /// The document.
        doc: DocIdDto,
        /// The field.
        field: HeaderField,
    },
    /// The IRI line of the entity's view and its declaration pill of `doc`.
    Entity {
        /// The document.
        doc: DocIdDto,
        /// The entity.
        iri: SharedStr,
    },
    /// The ontology tab of `doc` as a whole: no mark, counted in its pills.
    Document {
        /// The document.
        doc: DocIdDto,
    },
}

/// The path of places without a file, shared by all of them.
pub(crate) fn no_file() -> Arc<Utf8Path> {
    static NO_FILE: LazyLock<Arc<Utf8Path>> = LazyLock::new(|| Arc::from(Utf8Path::new("")));
    Arc::clone(&NO_FILE)
}

impl Location {
    /// A place without a file.
    pub fn nowhere() -> Location {
        Location::file(no_file())
    }

    /// The whole file `file`.
    pub fn file(file: impl Into<Arc<Utf8Path>>) -> Location {
        Location {
            file: file.into(),
            line: None,
            column: None,
            range: None,
            doc: None,
            axiom: None,
            anchor: None,
            view: None,
        }
    }

    /// `range` of `text`, the content of `file`, with line and column.
    pub fn in_text(file: impl Into<Arc<Utf8Path>>, text: &str, range: Range<usize>) -> Location {
        let (line, column) = position(text, range.start);
        Location {
            line: Some(line),
            column: Some(column),
            range: Some(range),
            ..Location::file(file)
        }
    }

    /// Like [`Location::in_text`], for a source text: no scan from the start of the text.
    pub fn in_source(file: impl Into<Arc<Utf8Path>>, text: &Text, range: Range<usize>) -> Location {
        let offset = text.floor_char_boundary(range.start);
        let column = text.slice(text.line_start(offset)..offset).chars().count() + 1;
        Location {
            line: Some(text.line_number(offset)),
            column: Some(column),
            range: Some(range),
            ..Location::file(file)
        }
    }
}

/// The line and column (both from 1; the column in characters) of byte `offset` in `text`.
pub fn position(text: &str, offset: usize) -> (usize, usize) {
    let offset = text.floor_char_boundary(offset);
    let before = &text[..offset];
    let line = before.matches('\n').count() + 1;
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    (line, before[start..].chars().count() + 1)
}

/// Sorts problems by the file, line and column of their main place, then rule and id.
pub(crate) fn sort(out: &mut [Diagnostic]) {
    // Computed once per problem: the message and the id are copied, not borrowed.
    out.sort_by_cached_key(|d| {
        let l = d.location();
        (
            l.map_or_else(no_file, |l| Arc::clone(&l.file)),
            l.and_then(|l| l.line).unwrap_or(0),
            l.and_then(|l| l.column).unwrap_or(0),
            d.rule,
            // Before the id, which holds the path: the order is the same wherever the project lies.
            d.message.clone(),
            d.id.clone(),
        )
    });
}

/// One problem.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Diagnostic {
    /// Identifies the problem as long as it exists; quick fixes refer to it.
    pub id: String,
    /// The rule id, e.g. `import.unresolved`.
    pub rule: &'static str,
    /// How severe.
    pub severity: Severity,
    /// Where it is shown: the first is the main place, every one is marked. Never empty.
    pub locations: Vec<Location>,
    /// What is wrong, in one sentence.
    pub message: Message,
    /// More about it.
    pub detail: Option<Message>,
    /// Other places that belong to the problem, named but not marked.
    pub related: Vec<Location>,
    /// The quick fixes, the most relevant first: the first is the default (Alt+Shift+Enter).
    pub fixes: Vec<QuickFix>,
    /// Whether its main place has a persistent key for “Suppress Here” in `suppressions.toml`.
    pub suppressible: bool,
    /// What its quick fixes are planned from; `fixes` is filled from it where problems are handed out.
    #[serde(skip)]
    #[specta(skip)]
    pub(crate) origin: Origin,
}

/// What the quick fixes of a problem are planned from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Origin {
    /// Its rule and place: problems of the resolver, the catalogs and the syntax.
    #[default]
    Place,
    /// A finding, shared with the analysis.
    Finding(Arc<analysis::Finding>),
    /// Fixes known when the problem was found.
    Fixed(Vec<fixes::Planned>),
}

impl Diagnostic {
    /// A diagnostic at one place without quick fixes; its id comes from rule, place and message.
    pub fn new(
        rule: &'static str,
        severity: Severity,
        location: Location,
        message: Message,
        detail: Option<Message>,
    ) -> Diagnostic {
        let place = location
            .axiom
            .map(|id| format!("{id:?}"))
            .unwrap_or_else(|| format!("{:?}|{:?}", location.line, location.column));
        let key = format!("{}|{place}|{}", location.file, message.key());
        Diagnostic {
            id: format!("{:016x}", analysis::FindingId::of(rule, &key).0),
            rule,
            severity,
            locations: vec![location],
            message,
            detail,
            related: Vec::new(),
            fixes: Vec::new(),
            suppressible: false,
            origin: Origin::Place,
        }
    }

    /// Sets an id from a semantic key that stays the same when the source location moves.
    pub(crate) fn set_stable_key(&mut self, key: &str) {
        self.id = format!("{:016x}", analysis::FindingId::of(self.rule, key).0);
    }

    /// The main place.
    pub fn location(&self) -> Option<&Location> {
        self.locations.first()
    }
}

/// Keeps one of each problem seen from two documents (a property of an import both load): same rule, message and
/// places. A place is its file with its range in the text; without the text (before the source texts are mapped) its
/// place in the model, without the document, so that distinct places in one file never fall together.
pub(crate) fn dedupe(diagnostics: &mut Vec<Diagnostic>) {
    fn place(l: &Location) -> String {
        if let Some(range) = &l.range {
            return format!("{}:{range:?}", l.file);
        }
        let anchor = match &l.anchor {
            Some(Anchor::Row {
                axiom,
                iri,
                literal,
            }) => format!("row {} {iri:?} {literal:?}", axiom.key),
            Some(Anchor::Prefix { name, .. }) => format!("prefix {name}"),
            Some(Anchor::Header { field, .. }) => format!("header {field:?}"),
            Some(Anchor::Entity { iri, .. }) => format!("entity {iri}"),
            Some(Anchor::Document { .. }) => "document".to_owned(),
            None => match l.axiom {
                Some(axiom) => format!("axiom {:?}", axiom.key),
                None => String::new(),
            },
        };
        format!("{}:{anchor}", l.file)
    }
    let mut seen = std::collections::HashSet::new();
    diagnostics.retain(|d| {
        let mut places: Vec<String> = d.locations.iter().map(place).collect();
        places.sort();
        seen.insert(format!("{}|{}|{places:?}", d.rule, d.message.key()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_row(doc: u32, key: u64, literal: &str) -> Diagnostic {
        let mut location = Location::file(Utf8Path::new("/p/go.owl"));
        location.anchor = Some(Anchor::Row {
            axiom: AxiomIdDto {
                doc: DocIdDto::from(DocId::from_raw(doc)),
                key,
            },
            iri: None,
            literal: Some(literal.to_owned().into()),
        });
        Diagnostic::new(
            "literal.no-language",
            Severity::WeakWarning,
            location,
            msg!("problem-no-language", property = entity("http://e/p")),
            None,
        )
    }

    #[test]
    fn dedupe_without_texts_keeps_distinct_places() {
        // Same message, same file, no range (texts not mapped yet): two places in the model stay two problems.
        let mut all = vec![at_row(1, 10, "a"), at_row(1, 11, "b"), at_row(1, 12, "a")];
        dedupe(&mut all);
        assert_eq!(all.len(), 3);
        // The same place seen from a second document loading the same file is one problem.
        let mut all = vec![at_row(1, 10, "a"), at_row(2, 10, "a")];
        dedupe(&mut all);
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn places_without_a_file_share_one_path() {
        let (a, b) = (Location::nowhere(), Location::nowhere());
        assert_eq!(a.file.as_str(), "");
        assert!(Arc::ptr_eq(&a.file, &b.file));
    }

    #[test]
    fn problems_are_sorted_by_path_components() {
        let at = |file: &str| {
            Diagnostic::new(
                "syntax.parse-error",
                Severity::Error,
                Location::file(Utf8Path::new(file)),
                msg!("problem-not-owl"),
                None,
            )
        };
        // By components `a` comes before `a.owl`; byte by byte `.` comes before `/`.
        let mut all = vec![at("a.owl"), at("a/b.owl"), at("dir-2/x"), at("dir/x")];
        sort(&mut all);
        let files: Vec<&str> = all
            .iter()
            .filter_map(|d| d.location().map(|l| l.file.as_str()))
            .collect();
        assert_eq!(files, ["a/b.owl", "a.owl", "dir/x", "dir-2/x"]);
    }

    #[test]
    fn position_counts_characters() {
        let text = "ab\nStraße x\n";
        assert_eq!(position(text, 0), (1, 1));
        assert_eq!(position(text, 3), (2, 1));
        let x = text.find('x').expect("x");
        assert_eq!(position(text, x), (2, 8));
        // A source text gives the same, also inside a character.
        let source = Text::new(text);
        for offset in 0..=text.len() + 1 {
            assert_eq!(
                Location::in_source(Utf8Path::new("f"), &source, offset..offset),
                Location::in_text(Utf8Path::new("f"), text, offset..offset),
                "{offset}"
            );
        }
    }
}
