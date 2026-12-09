//! The source view: the text of a document, highlighting, folding and
//! broken regions of its visible part, and input. Positions cross the bridge in UTF-16 code units (JavaScript
//! strings); the source text converts them ([`syntax::Text::to_byte`], [`syntax::Text::to_utf16`]).
//!
//! The source of an entity tab is a virtual Manchester frame over the closure, currently read-only (it spans several
//! documents).

use std::ops::Range;

use model::{DocId, Snapshot};
use serde::{Deserialize, Serialize};
use specta::Type;
use syntax::{Broken, Highlight, SourceText, Sources, SyntaxLanguage, Text, TextEdit};

use crate::diagnostic::Severity;
use crate::diagnostic::view::{DiagnosticIndex, MAX_STRIPE_MARKS, ProblemMark, StripeMark};
use crate::dto::{DocIdDto, RevisionDto};
use crate::edit::RangeDto;
use crate::error::ApiError;
use crate::view::DocRef;

/// The source text of a document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SourceView {
    /// The revision of the text; input names it as its base.
    pub revision: RevisionDto,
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
    /// From, in UTF-16 units.
    pub from: usize,
    /// To, in UTF-16 units.
    pub to: usize,
    /// The capture name of the highlighting query, e.g. `keyword` or `string.special.url`.
    pub capture: String,
}

/// A region that does not read, underlined in the source view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct BrokenDto {
    /// The range of the first error in it, in UTF-16 units.
    pub range: RangeDto,
    /// The whole region, in UTF-16 units.
    pub region: RangeDto,
    /// The line of the first error, from 1.
    pub line: usize,
    /// What is wrong.
    pub message: String,
}

/// Highlighting, folding and broken regions of a part of a source text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SourceDecorations {
    /// The revision of the text they belong to.
    pub revision: RevisionDto,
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

/// One edit of the editor text, in UTF-16 units of the text before the edits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct TextEditDto {
    /// From.
    pub from: usize,
    /// To.
    pub to: usize,
    /// The new text.
    pub text: String,
}

/// Input in the source view: debounced by the editor, numbered, based on a revision of the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct InputDto {
    /// The document.
    pub doc: DocIdDto,
    /// The number of the input; the answer and the event name it.
    pub seq: u64,
    /// The revision of the text the edits refer to: the last text the core sent the editor.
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
    /// The revision of the text after it; the base of the next input. Input not taken leaves the base as it was.
    pub revision: RevisionDto,
    /// Whether the input was taken.
    pub applied: bool,
    /// The text of the core when the editor must take it: editor and core no longer mean the same text (an older
    /// base, edits that do not fit or cannot be moved, RDF/XML). Input refused for what it says comes without: the
    /// editor keeps its text.
    pub resync: Option<String>,
    /// Why the input was not taken.
    pub message: Option<String>,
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
            revision: snapshot.revision().into(),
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
            revision: snapshot.revision().into(),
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
    let reason = if language == SyntaxLanguage::RdfXml {
        Some(RDF_XML_READ_ONLY.to_owned())
    } else if !doc_ref.editable {
        Some("The document is read-only".to_owned())
    } else {
        None
    };
    Ok(SourceView {
        revision: snapshot.revision().into(),
        partial: false,
        editable: reason.is_none(),
        reason,
        doc: doc_ref,
        format,
        language: Some(language_name(language).to_owned()),
        text: source.text().to_string(),
    })
}

/// The decorations of the UTF-16 range `from..to` of the text of `doc`.
pub(crate) fn decorations(
    revision: model::Revision,
    doc: DocId,
    source: &SourceText,
    from: usize,
    to: usize,
) -> SourceDecorations {
    let text = source.text();
    let Range { start, end } = byte_range(text, from, to);
    let range = |r: &Range<usize>| RangeDto {
        from: text.to_utf16(r.start),
        to: text.to_utf16(r.end),
    };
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
        revision: revision.into(),
        doc: doc.into(),
        highlights,
        folds,
        broken,
        problems: Vec::new(),
        provisional: false,
    }
}

/// The provisional decorations of the UTF-16 range `from..to` of `text`, the pending text of `doc` (see
/// [`SourceDecorations::provisional`]).
pub(crate) fn provisional_decorations(
    revision: model::Revision,
    doc: DocId,
    text: &Text,
    provisional: &syntax::Provisional,
) -> SourceDecorations {
    SourceDecorations {
        revision: revision.into(),
        doc: doc.into(),
        highlights: provisional
            .highlights
            .iter()
            .map(|h| highlight(text, h))
            .collect(),
        folds: provisional
            .folds
            .iter()
            .map(|r| RangeDto {
                from: text.to_utf16(r.start),
                to: text.to_utf16(r.end),
            })
            .collect(),
        broken: Vec::new(),
        problems: Vec::new(),
        provisional: true,
    }
}

/// The byte range of the UTF-16 range `from..to` of `text`, clamped to it.
pub(crate) fn byte_range(text: &Text, from: usize, to: usize) -> Range<usize> {
    let start = text.to_byte(from.min(text.len_utf16())).unwrap_or(0);
    let end = text
        .to_byte(to.min(text.len_utf16()))
        .unwrap_or(text.len())
        .max(start);
    start..end
}

/// The ranges with problems overlapping the UTF-16 range `from..to` of `source`, in text order.
pub(crate) fn problem_marks(
    index: &DiagnosticIndex,
    doc: DocId,
    source: &SourceText,
    from: usize,
    to: usize,
) -> Vec<ProblemMark> {
    let text = source.text();
    let Range { start, end } = byte_range(text, from, to);
    let within = (from != 0 || to != usize::MAX).then_some((start, end));
    index
        .marks(doc, within)
        .into_iter()
        .map(|m| ProblemMark {
            from: text.to_utf16(m.start.min(text.len())),
            to: text.to_utf16(m.end.min(text.len())),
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
        from: text.to_utf16(h.range.start),
        to: text.to_utf16(h.range.end),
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

/// The byte edits of `edits` (UTF-16 units of `text`), sorted; `None` if one does not fit.
pub(crate) fn byte_edits(text: &Text, edits: &[TextEditDto]) -> Option<Vec<TextEdit>> {
    let mut out: Vec<TextEdit> = Vec::with_capacity(edits.len());
    for edit in edits {
        let start = text.to_byte(edit.from)?;
        let end = text.to_byte(edit.to)?;
        if end < start || out.last().is_some_and(|last| last.range.end > start) {
            return None;
        }
        out.push(TextEdit {
            range: start..end,
            text: edit.text.clone(),
        });
    }
    Some(out)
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
        .map(|r| RangeDto {
            from: text.to_utf16(r.start),
            to: text.to_utf16(r.end),
        })
        .collect();
    (highlights, folds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(range: Range<usize>, text: &str) -> TextEdit {
        TextEdit {
            range,
            text: text.to_owned(),
        }
    }

    #[test]
    fn utf16_edits_become_byte_edits() {
        let text = &Text::new("ä😀b");
        let edits = byte_edits(
            text,
            &[TextEditDto {
                from: 3,
                to: 4,
                text: "c".to_owned(),
            }],
        );
        assert_eq!(edits, Some(vec![edit(6..7, "c")]));
        let inside = byte_edits(
            text,
            &[TextEditDto {
                from: 2,
                to: 2,
                text: String::new(),
            }],
        );
        assert_eq!(inside, None, "inside a surrogate pair");
    }
}
