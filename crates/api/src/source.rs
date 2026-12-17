//! The source view: the text of a document, highlighting, folding and
//! broken regions of its visible part, and input. Positions cross the bridge as editor positions (UTF-16 code
//! units, each line break one); only the source text converts them ([`syntax::Text::to_editor`],
//! [`syntax::Text::from_editor`]).
//!
//! The source of an entity tab is a virtual Manchester frame over the closure, currently read-only (it spans several
//! documents).

use std::ops::Range;

use model::{DocId, Snapshot};
use serde::{Deserialize, Serialize};
use specta::Type;
use syntax::{Broken, Highlight, SourceText, Sources, SyntaxLanguage, Text};

use crate::diagnostic::Severity;
use crate::diagnostic::view::{DiagnosticIndex, MAX_STRIPE_MARKS, ProblemMark, StripeMark};
use crate::dto::{DocIdDto, RevisionDto};
use crate::edit::RangeDto;
use crate::error::ApiError;
use crate::view::DocRef;

/// A source editor, for its session: its input has a base of its own.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(transparent)]
pub struct EditorId(pub u64);

/// An input of a source editor: the editor and the number it gave the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct InputRef {
    /// The editor.
    pub editor: EditorId,
    /// The number of the input in that editor.
    pub seq: u64,
}

/// The source text of a document for an editor, which bases its input on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct OpenedSource {
    /// The editor.
    pub editor: EditorId,
    /// The text.
    pub view: SourceView,
}

/// The source text of a document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SourceView {
    /// The version of the text: it changes when the text of this document changes, not when another one does.
    pub version: RevisionDto,
    /// Whether source mapping is pending. The original text can already be shown, but source order,
    /// stale marks and source lines are missing until a `ModelChanged` names its mapped text.
    pub partial: bool,
    /// The document.
    pub doc: DocRef,
    /// The format of the file, e.g. „Turtle“.
    pub format: String,
    /// The language of the highlighting: `turtle`, `manchester`, `rdfxml`; `None` without source text.
    pub language: Option<String>,
    /// The text; empty without source text.
    pub text: String,
    /// Whether input is taken.
    pub editable: bool,
    /// Why not, for the bar at the top of the tab.
    pub reason: Option<String>,
}

/// One highlighted range.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct HighlightDto {
    /// From, in editor positions.
    pub from: usize,
    /// To, in editor positions.
    pub to: usize,
    /// The capture name of the highlighting query, e.g. `keyword` or `string.special.url`.
    pub capture: String,
}

/// A region that does not read, underlined in the source view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct BrokenDto {
    /// The range of the first error in it, in editor positions.
    pub range: RangeDto,
    /// The whole region, in editor positions.
    pub region: RangeDto,
    /// The line of the first error, from 1.
    pub line: usize,
    /// What is wrong.
    pub message: String,
}

/// Highlighting, folding and broken regions of a part of a source text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SourceDecorations {
    /// The version of the text they belong to ([`SourceView::version`]).
    pub version: RevisionDto,
    /// The document.
    pub doc: DocIdDto,
    /// Highlighted ranges overlapping the part, in text order; later ones are more specific.
    pub highlights: Vec<HighlightDto>,
    /// Foldable ranges overlapping the part.
    pub folds: Vec<RangeDto>,
    /// Broken regions overlapping the part.
    pub broken: Vec<BrokenDto>,
    /// Ranges with problems overlapping the part, without information.
    pub problems: Vec<ProblemMark>,
    /// The text is still being mapped: colors and folds come from the blocks around the part parsed alone, without
    /// broken regions and problems; the mapped text brings the final ones.
    pub provisional: bool,
}

/// One edit of the editor text, in editor positions of the text before the edits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct TextEditDto {
    /// From.
    pub from: usize,
    /// To.
    pub to: usize,
    /// The new text.
    pub text: String,
}

/// Input in the source view: debounced by the editor, numbered, based on a version of the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct InputDto {
    /// The editor; its document is the one it was opened on.
    pub editor: EditorId,
    /// The number of the input in the editor; the answer and the event name it.
    pub seq: u64,
    /// The version of the text the edits refer to: the last text the core sent the editor.
    pub base: RevisionDto,
    /// The edits, sorted and not overlapping, in the text of `base`.
    pub edits: Vec<TextEditDto>,
}

/// The answer to an input.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct InputResult {
    /// Response-only diagnostics for input the writer rejected.
    pub diagnostics: Vec<crate::Diagnostic>,
    /// The number of the input.
    pub seq: u64,
    /// The version of the text after it; the base of the next input. Input not taken leaves the base as it was.
    pub version: RevisionDto,
    /// Whether the input was taken, all of it or all but its drafts.
    pub applied: bool,
    /// The text of the core when the editor must take it: editor and core no longer mean the same text (drafts, an
    /// older base, edits that do not fit, a read-only document). Input refused for what it says comes without: the
    /// editor keeps its text.
    pub resync: Option<String>,
    /// What was typed that the core did not place in its text, as drafts at their place in `resync`'s text, in
    /// order; `None` with a resync if nothing could be placed: the editor keeps its whole text as a draft.
    pub drafts: Option<Vec<DraftDto>>,
    /// Where input taken joined a carriage return and a line feed into one `\r\n`: editor positions of the editor's
    /// text after the input, ascending, at each of which the editor has one line break the core has not.
    pub joined: Vec<usize>,
    /// Why the input was not taken.
    pub message: Option<String>,
}

/// Typed input the core did not place in its text: it stays with the editor until applied again, copied or
/// discarded, and never goes out by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct DraftDto {
    /// Where it would go, in editor positions.
    pub at: usize,
    /// What was typed.
    pub text: String,
    /// What it deleted.
    pub deleted: String,
}

/// The source of an entity tab: the virtual Manchester frame, currently read-only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntitySourceView {
    /// The revision.
    pub revision: RevisionDto,
    /// The entity.
    pub iri: String,
    /// The text.
    pub text: String,
    /// Where each line comes from.
    pub lines: Vec<LineOrigin>,
    /// The highlighting of the whole text.
    pub highlights: Vec<HighlightDto>,
    /// The foldable ranges.
    pub folds: Vec<RangeDto>,
    /// The documents the lines come from.
    pub documents: Vec<DocRef>,
}

/// The document of a line of an entity's source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub struct LineOrigin {
    /// The document; `None` for structure lines (head, section keywords, separator).
    pub doc: Option<DocIdDto>,
    /// Whether the line's document is editable; read-only lines get a lock and a darker background.
    pub editable: bool,
}

/// The name of the language for the UI.
pub(crate) fn language_name(language: SyntaxLanguage) -> &'static str {
    match language {
        SyntaxLanguage::Turtle => "turtle",
        SyntaxLanguage::Manchester => "manchester",
        SyntaxLanguage::RdfXml => "rdfxml",
        SyntaxLanguage::Functional => "functional",
    }
}

/// Why an RDF/XML text cannot be edited, for the bar at the top of the tab.
const RDF_XML_READ_ONLY: &str = "RDF/XML is read-only in the source view; edit it in the structured editor, and \
     the text follows";

/// Why the source text of `document`, in `language`, takes no input now; `None` if it does.
pub(crate) fn input_blocked(
    document: &model::Document,
    language: SyntaxLanguage,
) -> Option<&'static str> {
    if language == SyntaxLanguage::RdfXml {
        Some(RDF_XML_READ_ONLY)
    } else if !document.editable().is_editable() {
        Some("The document is read-only")
    } else {
        None
    }
}

/// The source view of `doc`, showing pending text read-only until its mapping is attached.
pub(crate) fn view_source(
    state: &crate::project::ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    doc: DocId,
    pending: Option<(Text, SyntaxLanguage)>,
) -> Result<SourceView, ApiError> {
    let document = snapshot
        .document(doc)
        .ok_or(ApiError::UnknownDocument(doc))?;
    let format = document.format().name().to_owned();
    let doc_ref = DocRef::of(state, document);
    // Still being mapped: the text as it was read, read-only until the mapping is done.
    if sources.get(doc).is_none()
        && let Some((text, language)) = pending
    {
        return Ok(SourceView {
            version: snapshot.revision().into(),
            partial: true,
            doc: doc_ref,
            reason: Some(if language == SyntaxLanguage::RdfXml {
                RDF_XML_READ_ONLY.to_owned()
            } else {
                "The source text is being mapped; you can edit it once that is done".to_owned()
            }),
            format,
            language: Some(language_name(language).to_owned()),
            text: text.to_string(),
            editable: false,
        });
    }
    let Some(source) = sources.get(doc) else {
        return Ok(SourceView {
            version: snapshot.revision().into(),
            partial: false,
            doc: doc_ref,
            reason: Some(format!(
                "{format} files have no source text in Noesis; they are written anew when saved"
            )),
            format,
            language: None,
            text: String::new(),
            editable: false,
        });
    };
    let language = source.tree().language();
    let reason = input_blocked(document, language).map(str::to_owned);
    Ok(SourceView {
        version: snapshot.revision().into(),
        partial: false,
        editable: reason.is_none(),
        reason,
        doc: doc_ref,
        format,
        language: Some(language_name(language).to_owned()),
        text: source.text().to_string(),
    })
}

/// The decorations of the editor range `from..to` of the text of `doc`.
pub(crate) fn decorations(
    version: model::Revision,
    doc: DocId,
    source: &SourceText,
    from: usize,
    to: usize,
) -> SourceDecorations {
    let text = source.text();
    let Range { start, end } = text.editor_range(from, to);
    let range = |r: &Range<usize>| RangeDto::of(text, r);
    let tree = source.tree();
    let highlights = tree
        .highlights_in(start..end)
        .unwrap_or_default()
        .iter()
        .map(|h| highlight(text, h))
        .collect();
    let folds = tree
        .folds_in(start..end)
        .unwrap_or_default()
        .iter()
        .map(range)
        .collect();
    let broken = source
        .broken()
        .iter()
        .filter(|b| b.range.start <= end && start <= b.range.end)
        .map(|b| {
            let (first, message) = broken_message(source, b);
            BrokenDto {
                range: range(&first),
                region: range(&b.range),
                line: b.line(source.text()),
                message,
            }
        })
        .collect();
    SourceDecorations {
        version: version.into(),
        doc: doc.into(),
        highlights,
        folds,
        broken,
        problems: Vec::new(),
        provisional: false,
    }
}

/// The provisional decorations of the editor range `from..to` of `text`, the pending text of `doc` (see
/// [`SourceDecorations::provisional`]).
pub(crate) fn provisional_decorations(
    version: model::Revision,
    doc: DocId,
    text: &Text,
    provisional: &syntax::Provisional,
) -> SourceDecorations {
    SourceDecorations {
        version: version.into(),
        doc: doc.into(),
        highlights: provisional
            .highlights
            .iter()
            .map(|h| highlight(text, h))
            .collect(),
        folds: provisional
            .folds
            .iter()
            .map(|r| RangeDto::of(text, r))
            .collect(),
        broken: Vec::new(),
        problems: Vec::new(),
        provisional: true,
    }
}

/// The ranges with problems overlapping the editor range `from..to` of `source`, in text order.
pub(crate) fn problem_marks(
    index: &DiagnosticIndex,
    doc: DocId,
    source: &SourceText,
    from: usize,
    to: usize,
) -> Vec<ProblemMark> {
    let text = source.text();
    let Range { start, end } = text.editor_range(from, to);
    let within = (from != 0 || to != usize::MAX).then_some((start, end));
    index
        .marks(doc, within)
        .into_iter()
        .map(|m| ProblemMark {
            from: text.to_editor(m.start),
            to: text.to_editor(m.end),
            severity: m.severity,
            ids: m.ids,
        })
        .collect()
}

/// The marks of the scroll bar of `source`: the file in at most [`MAX_STRIPE_MARKS`] parts, of each the highest
/// severity and its first line.
pub(crate) fn stripe_marks(
    index: &DiagnosticIndex,
    doc: DocId,
    source: &SourceText,
) -> Vec<StripeMark> {
    let text = source.text();
    let lines = text.line_of(text.len()) + 1;
    let parts = lines.min(MAX_STRIPE_MARKS);
    let mut best: std::collections::BTreeMap<usize, (Severity, usize)> =
        std::collections::BTreeMap::new();
    for mark in index.marks(doc, None) {
        let part = (mark.line.saturating_sub(1) * parts / lines).min(parts - 1);
        let entry = best.entry(part).or_insert((mark.severity, mark.line));
        if mark.severity < entry.0 {
            *entry = (mark.severity, mark.line);
        }
    }
    best.into_values()
        .map(|(severity, line)| StripeMark {
            at: (line - 1) as f32 / lines as f32,
            severity,
            line,
        })
        .collect()
}

fn highlight(text: &Text, h: &Highlight) -> HighlightDto {
    HighlightDto {
        from: text.to_editor(h.range.start),
        to: text.to_editor(h.range.end),
        capture: h.capture.to_owned(),
    }
}

/// The range of the first syntax error in `broken` and what is wrong, as `noesis check` says it.
pub(crate) fn broken_message(source: &SourceText, broken: &Broken) -> (Range<usize>, String) {
    let errors = source.tree().errors();
    let first = errors
        .iter()
        .find(|e| e.range.start >= broken.range.start && e.range.start <= broken.range.end);
    match first {
        Some(error) => {
            let message = match &error.kind {
                syntax::SyntaxErrorKind::Missing(kind) => {
                    format!("Syntax error: `{kind}` expected")
                }
                syntax::SyntaxErrorKind::Error => {
                    "Syntax error: the text cannot be parsed here".to_owned()
                }
            };
            (error.range.clone(), message)
        }
        None => (
            broken.range.clone(),
            "The statement does not read as OWL; Horned-OWL rejects it".to_owned(),
        ),
    }
}

/// The highlighting and folds of a whole text, for the entity source.
pub(crate) fn whole_text(
    text: &str,
    language: SyntaxLanguage,
) -> (Vec<HighlightDto>, Vec<RangeDto>) {
    let Ok(tree) = syntax::parse(language, text) else {
        return (Vec::new(), Vec::new());
    };
    let text = tree.text();
    let highlights = tree
        .highlights()
        .unwrap_or_default()
        .iter()
        .map(|h| highlight(text, h))
        .collect();
    let folds = tree
        .folds()
        .unwrap_or_default()
        .iter()
        .map(|r| RangeDto::of(text, r))
        .collect();
    (highlights, folds)
}
