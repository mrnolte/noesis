//! Syntax trees: parsing, incremental reparsing after text edits, and error nodes.
//!
//! Turtle, Manchester and Functional Syntax have tree-sitter trees, one per segment of the text (see
//! [`crate::segments`]); RDF/XML has an index of XML events instead.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use model::rdf;
use thiserror::Error;
use tree_sitter::{Node, Parser, Point, Tree};

use crate::OWL;
use crate::SyntaxLanguage;
use crate::blocks::BlockKind;
use crate::input::LoadingTree;
use crate::segments::{self, Segment, SegmentSyntax};
use crate::spans::RdfIndex;
use crate::text::Text;
use crate::xml::{PlacedPart, XmlIndex};
use model::vocab::{OWL_IMPORTS, OWL_ONTOLOGY, OWL_VERSION_IRI, RDF_TYPE};

/// A position in a text: zero-based line and byte column within the line.
///
/// Lines end at `\n`; a `\r` before it belongs to the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    /// Zero-based line.
    pub line: usize,
    /// Zero-based byte offset within the line.
    pub column: usize,
}

impl Position {
    /// The line counted from 1, as messages name it.
    pub fn line_number(&self) -> usize {
        self.line + 1
    }
}

/// The line of the start of `node`, counted from 1.
pub(crate) fn start_line(node: Node<'_>) -> usize {
    Position::from(node.start_position()).line_number()
}

impl From<Point> for Position {
    fn from(point: Point) -> Self {
        Position {
            line: point.row,
            column: point.column,
        }
    }
}

/// What a [`SyntaxError`] is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SyntaxErrorKind {
    /// Text the grammar cannot place (an `ERROR` node).
    Error,
    /// A token or node the grammar expected but did not find (a `MISSING` node, zero width), with its kind.
    Missing(String),
}

/// A syntax error in a [`SyntaxTree`]: an error node or a missing node.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SyntaxError {
    /// The byte range in the text; empty for [`SyntaxErrorKind::Missing`].
    pub range: Range<usize>,
    /// Where the range starts.
    pub start: Position,
    /// What kind of error.
    pub kind: SyntaxErrorKind,
}

/// Why parsing failed. A text with syntax errors still parses; these are failures of the parser itself.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum ParseError {
    /// The grammar does not fit the linked tree-sitter version (ABI mismatch).
    #[error("the {language} grammar does not fit the tree-sitter library: {message}")]
    IncompatibleGrammar {
        /// The language.
        language: SyntaxLanguage,
        /// The message from tree-sitter.
        message: String,
    },
    /// tree-sitter returned no tree.
    #[error("the {language} parser returned no tree")]
    NoTree {
        /// The language.
        language: SyntaxLanguage,
    },
}

/// Why a text edit was rejected. The tree stays unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum EditError {
    /// The range does not lie within the text.
    #[error("edit range {start}..{end} is outside the text of {len} bytes")]
    OutOfBounds {
        /// Start of the range.
        start: usize,
        /// End of the range.
        end: usize,
        /// Length of the text.
        len: usize,
    },
    /// A range bound splits a UTF-8 character.
    #[error("edit range bound {offset} is not on a character boundary")]
    NotCharBoundary {
        /// The offending bound.
        offset: usize,
    },
    /// Reparsing failed; the text is unchanged.
    #[error(transparent)]
    Parse(#[from] ParseError),
}

/// A text and its syntax tree.
///
/// The tree always belongs to the current text: [`SyntaxTree::edit`] changes both together.
#[derive(Clone)]
pub struct SyntaxTree {
    syntax: SegmentSyntax,
    text: Text,
    /// The text in segments, so that a large text never parses as one, nor holds its trees all at once.
    segments: Vec<Segment>,
    /// RDF/XML: the index of the text, made of the head of the text and the parts its segments read.
    xml: Option<Box<XmlIndex>>,
}

/// Parses `text` as `language`.
///
/// Syntax errors do not fail the parse; they become error nodes (see [`SyntaxTree::errors`]). RDF/XML is not
/// error-tolerant: an ill-formed document has one error, its first.
pub fn parse(language: SyntaxLanguage, text: impl Into<String>) -> Result<SyntaxTree, ParseError> {
    parse_text(language, Text::new(&text.into()))
}

/// Like [`parse`], for loading ([`crate::read_loading_pending`]): a Turtle text is also evaluated for Horned-OWL
/// while it is parsed, segment by segment, so that loading does not go over the trees once more.
pub fn parse_for_loading(
    language: SyntaxLanguage,
    text: impl Into<String>,
) -> Result<LoadingTree, ParseError> {
    if language != SyntaxLanguage::Turtle {
        return Ok(LoadingTree::new(parse(language, text)?, None));
    }
    let text = logging::span!("turtle_load_text").in_scope(|| Text::new(&text.into()));
    let mut loading = crate::turtle::LoadingEvaluation::new(&text);
    let syntax = SegmentSyntax::Turtle;
    let segments = segments::parse_visiting(syntax, &text, &mut |segments, trees| {
        loading.visit(segments, trees);
    })?;
    let _finish = logging::span!("turtle_load_finish").entered();
    let evaluated = loading.finish();
    Ok(LoadingTree::new(
        segmented(syntax, text, segments),
        Some(evaluated),
    ))
}

/// The text `text` of `syntax` in its `segments`.
fn segmented(syntax: SegmentSyntax, text: Text, segments: Vec<Segment>) -> SyntaxTree {
    let xml = segments::head_of(&segments).map(|head| {
        let parts = segments
            .iter()
            .filter_map(|s| Some(PlacedPart::new(Arc::clone(s.xml.as_ref()?), s.range.start)))
            .collect();
        Box::new(XmlIndex::of_parts(head, parts))
    });
    SyntaxTree {
        syntax,
        text,
        segments,
        xml,
    }
}

/// Like [`parse`], for a text held as a rope.
pub(crate) fn parse_text(language: SyntaxLanguage, text: Text) -> Result<SyntaxTree, ParseError> {
    let syntax = SegmentSyntax::of(language);
    let segments = segments::parse(syntax, &text)?;
    Ok(segmented(syntax, text, segments))
}

/// The error and missing nodes of `text` parsed as `language` by tree-sitter alone in one piece, without the
/// corrections of [`SyntaxTree::errors`].
pub(crate) fn raw_errors(
    language: SyntaxLanguage,
    text: impl Into<String>,
) -> Result<Vec<SyntaxError>, ParseError> {
    let text = Text::new(&text.into());
    let tree = run_parser(language, &text)?;
    let mut errors = Vec::new();
    collect_errors(tree.root_node(), &mut errors);
    Ok(errors)
}

fn run_parser(language: SyntaxLanguage, text: &Text) -> Result<Tree, ParseError> {
    let Some(grammar) = language.grammar() else {
        return Err(ParseError::NoTree { language });
    };
    let mut parser = Parser::new();
    parser
        .set_language(&grammar)
        .map_err(|err| ParseError::IncompatibleGrammar {
            language,
            message: err.to_string(),
        })?;
    parser
        .parse_with_options(&mut |offset, _| text.input_at(offset), None, None)
        .ok_or(ParseError::NoTree { language })
}

impl SyntaxTree {
    /// The language of the text.
    pub fn language(&self) -> SyntaxLanguage {
        self.syntax.language()
    }

    /// The text.
    pub fn text(&self) -> &Text {
        &self.text
    }

    /// Replaces the bytes in `range` with `new_text` and reparses incrementally, reusing the unchanged parts of
    /// the old tree.
    pub fn edit(&mut self, range: Range<usize>, new_text: &str) -> Result<(), EditError> {
        *self = self.edited(range, new_text)?;
        Ok(())
    }

    /// The tree of the text with the bytes in `range` replaced by `new_text`, with the segments the edit touches
    /// parsed again; this tree stays as it is. Shifted cached trees share nodes with the original trees.
    pub fn edited(&self, range: Range<usize>, new_text: &str) -> Result<SyntaxTree, EditError> {
        let len = self.text.len();
        if range.start > range.end || range.end > len {
            return Err(EditError::OutOfBounds {
                start: range.start,
                end: range.end,
                len,
            });
        }
        for offset in [range.start, range.end] {
            if !self.text.is_char_boundary(offset) {
                return Err(EditError::NotCharBoundary { offset });
            }
        }
        let text = self.text.edited(range.clone(), new_text);
        let segments = segments::edit(
            self.syntax,
            &self.segments,
            &self.text,
            &text,
            range,
            new_text.len(),
        )?;
        Ok(segmented(self.syntax, text, segments))
    }

    /// The tree of the text with each of `edits` (byte ranges of this text, sorted and apart, with their new
    /// text) applied, each reparsed incrementally on its own, last first: the text between distant edits is not
    /// parsed again.
    pub fn edited_all<'a>(
        &self,
        edits: impl DoubleEndedIterator<Item = (Range<usize>, &'a str)>,
    ) -> Result<SyntaxTree, EditError> {
        let mut tree: Option<SyntaxTree> = None;
        for (range, text) in edits.rev() {
            let next = tree.as_ref().unwrap_or(self).edited(range, text)?;
            tree = Some(next);
        }
        Ok(tree.unwrap_or_else(|| self.clone()))
    }

    /// The error and missing nodes, in text order. Nodes inside an error node are covered by it and not listed.
    ///
    /// Manchester Syntax: a lone carriage return ends a line (and a comment) for Horned-OWL's reader, but the
    /// grammar's comments run to the next line feed; the rest of such a comment line is reported as an error, as
    /// Horned-OWL reads it as code. The Turtle grammar ends a comment there itself.
    ///
    /// RDF/XML: the first error that keeps the text from being read, if any (see [`SyntaxTree::unreadable`]); else
    /// each `rdf:ID` value that repeats an earlier one.
    ///
    /// Functional Syntax: each block an error touches is parsed again alone, so that an error covers only the
    /// blocks that have one themselves (see [`crate::blocks`]).
    pub fn errors(&self) -> Vec<SyntaxError> {
        if let Some(index) = &self.xml {
            if let Some(error) = self.unreadable() {
                return vec![error];
            }
            return index
                .repeated_ids()
                .map(|range| SyntaxError {
                    start: point_at(&self.text, range.start).into(),
                    range,
                    kind: SyntaxErrorKind::Error,
                })
                .collect();
        }
        let mut errors: Vec<SyntaxError> = self
            .segments
            .iter()
            .flat_map(|s| s.errors.iter().cloned())
            .collect();
        match self.language() {
            SyntaxLanguage::Manchester => self.lone_carriage_returns(&mut errors),
            SyntaxLanguage::Functional if !errors.is_empty() => {
                errors = crate::functional::errors_by_block(self, errors);
            }
            _ => {}
        }
        errors
    }

    /// The rest of each comment after a carriage return that no line feed follows.
    fn lone_carriage_returns(&self, errors: &mut Vec<SyntaxError>) {
        let text = &self.text;
        let mut found = false;
        let mut lone: Vec<usize> = Vec::new();
        let mut offset = 0;
        for chunk in text.chunks() {
            lone.extend(
                chunk
                    .bytes()
                    .enumerate()
                    .filter(|(_, b)| *b == b'\r')
                    .map(|(i, _)| offset + i),
            );
            offset += chunk.len();
        }
        for at in lone {
            if text.byte(at + 1) == Some(b'\n') {
                continue;
            }
            let mut comment = None;
            self.for_each_tree_in(&(at..at + 1), |tree, own| {
                if own.contains(&at)
                    && let Some(node) = tree.root_node().descendant_for_byte_range(at, at + 1)
                    && node.kind() == "comment"
                {
                    comment = Some(node.end_byte());
                }
            });
            let Some(end) = comment else {
                continue;
            };
            let mut rest = at + 1..end;
            // The carriage return of the line's end is white space.
            while rest.end > rest.start && text.byte(rest.end - 1) == Some(b'\r') {
                rest.end -= 1;
            }
            if !rest.is_empty() {
                errors.push(SyntaxError {
                    start: point_at(&self.text, rest.start).into(),
                    range: rest,
                    kind: SyntaxErrorKind::Error,
                });
                found = true;
            }
        }
        if found {
            errors.sort_by_key(|e| (e.range.start, e.range.end));
        }
    }

    /// The tree as an S-expression (named nodes only, no positions); for tests and debugging. RDF/XML: the blocks.
    pub fn to_sexp(&self) -> String {
        match &self.xml {
            None => {
                let mut parts = Vec::new();
                self.for_each_tree(|tree, _| parts.push(tree.root_node().to_sexp()));
                parts.join(" ")
            }
            Some(index) if index.error.is_some() => "(ERROR)".to_owned(),
            Some(_) => {
                let blocks: Vec<String> = self
                    .blocks()
                    .iter()
                    .map(|b| format!(" ({:?})", b.kind))
                    .collect();
                format!("(rdf_xml{})", blocks.concat())
            }
        }
    }

    /// Calls `f` with each tree-sitter tree of the text whose part overlaps `range`, in text order, holding one at
    /// a time, and the part of the text it is the tree of: the trees of the segments (parsed again if the tree cache
    /// dropped them), none for RDF/XML. Nodes outside its part are in no text: the wrapper a segment is parsed in.
    pub(crate) fn for_each_tree_in(
        &self,
        range: &Range<usize>,
        mut f: impl FnMut(&Tree, &Range<usize>),
    ) {
        if !self.syntax.has_trees() {
            return;
        }
        for segment in self
            .segments
            .iter()
            .filter(|s| s.range.start <= range.end && range.start <= s.range.end)
        {
            if let Some(tree) = self.segment_tree(segment) {
                f(&tree, &segment.range);
            }
        }
    }

    /// Calls `f` with each tree-sitter tree of the text in text order (see [`SyntaxTree::for_each_tree_in`]).
    pub(crate) fn for_each_tree(&self, f: impl FnMut(&Tree, &Range<usize>)) {
        self.for_each_tree_in(&(0..self.text.len()), f);
    }

    /// `f` of the root of the tree that starts the text, which holds its prefix declarations and header; `None` for
    /// RDF/XML.
    pub(crate) fn with_first_tree<R>(&self, f: impl FnOnce(Node<'_>) -> R) -> Option<R> {
        if !self.syntax.has_trees() {
            return None;
        }
        let tree = self.segment_tree(self.segments.first()?)?;
        Some(f(tree.root_node()))
    }

    /// The tree of `segment`, one of the segments of this text; `None` (logged) if it does not parse, which a
    /// text whose segments parsed does not do.
    pub(crate) fn segment_tree(&self, segment: &Segment) -> Option<Tree> {
        segment
            .tree(&self.text)
            .inspect_err(|err| logging::error!("a segment does not parse again", why = err))
            .ok()
    }

    /// The segments of the text.
    pub(crate) fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// The segment syntax of the text.
    pub(crate) fn segment_syntax(&self) -> SegmentSyntax {
        self.syntax
    }

    /// RDF/XML: the first error that keeps the whole text from being read, from it to the end of its line: the XML
    /// is ill-formed, or a value of the root start tag is invalid. Other errors leave the rest of the text readable.
    pub(crate) fn unreadable(&self) -> Option<SyntaxError> {
        let error = self.xml()?.error.as_ref()?;
        let start = error.offset.min(self.text.len());
        Some(SyntaxError {
            range: start..self.text.line_end(start),
            start: point_at(&self.text, start).into(),
            kind: SyntaxErrorKind::Error,
        })
    }

    /// The XML index of an RDF/XML text.
    pub(crate) fn xml(&self) -> Option<&XmlIndex> {
        self.xml.as_deref()
    }
}

impl fmt::Debug for SyntaxTree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyntaxTree")
            .field("language", &self.language())
            .field("text_len", &self.text.len())
            .finish_non_exhaustive()
    }
}

/// The tree-sitter point of byte `offset` in `text`: row and byte column.
fn point_at(text: &Text, offset: usize) -> Point {
    let position = text.position(offset);
    Point::new(position.line, position.column)
}

/// Whether `node` lies in `own`, the part of the text its tree is of (see [`SyntaxTree::for_each_tree_in`]), and is
/// no part of the wrapper around it.
pub(crate) fn within(node: Node<'_>, own: &Range<usize>) -> bool {
    own.start <= node.start_byte() && node.end_byte() <= own.end
}

pub(crate) fn collect_errors(node: Node<'_>, errors: &mut Vec<SyntaxError>) {
    if node.is_error() || node.is_missing() {
        errors.push(SyntaxError {
            range: node.byte_range(),
            start: node.start_position().into(),
            kind: if node.is_missing() {
                SyntaxErrorKind::Missing(node.kind().to_owned())
            } else {
                SyntaxErrorKind::Error
            },
        });
        return;
    }
    if !node.has_error() {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_errors(child, errors);
    }
}

/// The ontology header of a text as the syntax tree states it, before the document loads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// The ontology IRI: the subject typed `owl:Ontology`.
    pub ontology: Option<String>,
    /// The version IRI of the ontology.
    pub version: Option<String>,
    /// The imported IRIs (`owl:imports`), in text order and without duplicates.
    pub imports: Vec<String>,
}

impl SyntaxTree {
    /// The ontology header of the text, as loading reads it: read before the document loads, so that the resolver
    /// knows the imports and the RDF reader gets the import closure. Only the blocks that may name `owl:Ontology`,
    /// `owl:imports` or `owl:versionIRI` are evaluated (see [`may_name_header`]); blocks with syntax errors do not
    /// count. Empty for Manchester and Functional Syntax, whose readers need no imports: their header comes from the
    /// components.
    pub fn header(&self) -> Header {
        if self.language().reads_blocks() {
            return Header::default();
        }
        // A namespace that ends inside a header name (`o:` for `owl:Onto`) splits the name across the text.
        let split = self
            .prefixes()
            .iter()
            .any(|(_, namespace)| splits_header_name(namespace));
        let blocks = self.blocks();
        let all: Vec<usize> = (0..blocks.len()).collect();
        let only: Vec<usize> = crate::parallel::map_chunks(&all, |chunk| {
            chunk
                .iter()
                .copied()
                .filter(|&i| {
                    let b = &blocks[i];
                    matches!(b.kind, BlockKind::Statement | BlockKind::Element)
                        && (split || may_name_header(self, &self.text().slice(b.range.clone())))
                })
                .collect()
        });
        if only.is_empty() {
            return Header::default();
        }
        let index = RdfIndex::of_blocks(self, &blocks, &[], &only);
        let triples = || index.located.iter().map(|t| &t.triple);
        // As Horned-OWL reads the header (OWL 2 Mapping to RDF, table 4): with several subjects typed
        // `owl:Ontology` the last one counts; a version IRI only if it follows the type of that subject.
        let mut ontology: Option<String> = None;
        let mut version: Option<String> = None;
        for t in triples() {
            match (&t.subject, &t.object) {
                (rdf::Term::Iri(s), rdf::Term::Iri(o))
                    if *t.predicate == *RDF_TYPE && **o == *OWL_ONTOLOGY =>
                {
                    ontology = Some(s.to_string());
                }
                (rdf::Term::Iri(s), rdf::Term::Iri(o))
                    if *t.predicate == *OWL_VERSION_IRI && ontology.as_deref() == Some(&**s) =>
                {
                    version = Some(o.to_string());
                }
                _ => {}
            }
        }
        // Imports count on every IRI typed `owl:Ontology`, as the reader has it; without one, on a blank node typed
        // `owl:Ontology`.
        let typed = |named: bool| -> HashSet<&rdf::Term> {
            triples()
                .filter(|t| {
                    matches!(t.subject, rdf::Term::Iri(_)) == named
                        && *t.predicate == *RDF_TYPE
                        && matches!(&t.object, rdf::Term::Iri(o) if **o == *OWL_ONTOLOGY)
                })
                .map(|t| &t.subject)
                .collect()
        };
        let mut ontologies = typed(true);
        if ontologies.is_empty() {
            ontologies = typed(false);
        }
        let mut seen = HashSet::new();
        let imports = triples()
            .filter(|t| *t.predicate == *OWL_IMPORTS && ontologies.contains(&t.subject))
            .filter_map(|t| match &t.object {
                rdf::Term::Iri(iri) => Some(iri.to_string()),
                _ => None,
            })
            .filter(|iri| seen.insert(iri.clone()))
            .collect();
        Header {
            ontology,
            version,
            imports,
        }
    }
}

/// The local names of the header in the OWL namespace.
const HEADER_NAMES: [&str; 3] = ["Ontology", "imports", "versionIRI"];

/// Whether `namespace` is the OWL namespace followed by a header name or its start, so that a name in it holds only
/// the rest of the header name, or nothing.
fn splits_header_name(namespace: &str) -> bool {
    namespace.strip_prefix(OWL).is_some_and(|part| {
        !part.is_empty() && HEADER_NAMES.iter().any(|name| name.starts_with(part))
    })
}

/// Whether the text of a block of `tree` may name `owl:Ontology`, `owl:imports` or `owl:versionIRI` once read,
/// unless a namespace of the whole text splits the name. Turtle: the text spells the name out or has an escape
/// (`\u`, `\U`; the letters of a name have no other). RDF/XML: the text, with its entity and character references
/// resolved, spells the name out or declares a namespace that splits it.
fn may_name_header(tree: &SyntaxTree, text: &str) -> bool {
    let spelled = |text: &str| HEADER_NAMES.iter().any(|name| text.contains(name));
    let Some(index) = tree.xml() else {
        return spelled(text) || text.contains("\\u") || text.contains("\\U");
    };
    /// The longest resolved block text the filter builds; a longer one is a candidate.
    const MAX_RESOLVED: usize = 4 * 1024 * 1024;
    let resolved: Cow<'_, str> = if text.contains('&') {
        // The size is known from the entities before anything is built.
        let size = text.len()
            + text
                .split('&')
                .skip(1)
                .filter_map(|after| index.entities.get(&after[..after.find(';')?]))
                .map(String::len)
                .sum::<usize>();
        if size > MAX_RESOLVED {
            return true;
        }
        match crate::xml::char_data(text, &index.entities) {
            Ok(resolved) => Cow::Owned(resolved),
            // A reference that does not resolve (also `&` in CDATA or a comment): the evaluation decides.
            Err(_) => return true,
        }
    } else {
        Cow::Borrowed(text)
    };
    // A namespace declared in the block is an attribute value: the OWL namespace and part of a name, then a quote.
    spelled(&resolved)
        || resolved.match_indices(OWL).any(|(at, _)| {
            let rest = &resolved[at + OWL.len()..];
            let end = rest
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(rest.len());
            rest[end..].starts_with(['"', '\''])
                && splits_header_name(&resolved[at..at + OWL.len() + end])
        })
}

impl logging::LogValue for ParseError {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::IncompatibleGrammar { language, .. } => {
                write!(f, "the {language} grammar does not fit the parser")
            }
            ParseError::NoTree { language } => write!(f, "the {language} parser gave no tree"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_at_counts_lines_and_byte_columns() {
        let text = &Text::new("ab\r\nä\nc");
        assert_eq!(point_at(text, 0), Point::new(0, 0));
        assert_eq!(point_at(text, 3), Point::new(0, 3));
        assert_eq!(point_at(text, 4), Point::new(1, 0));
        assert_eq!(point_at(text, 6), Point::new(1, 2));
        assert_eq!(point_at(text, 7), Point::new(2, 0));
        assert_eq!(point_at(text, text.len()), Point::new(2, 1));
    }

    #[test]
    fn edit_rejects_bad_ranges_and_keeps_the_tree() {
        let mut tree = parse(SyntaxLanguage::Turtle, "<a> <b> \"ä\" .\n").unwrap();
        let before = tree.to_sexp();
        assert_eq!(
            tree.edit(3..20, ""),
            Err(EditError::OutOfBounds {
                start: 3,
                end: 20,
                len: 15
            })
        );
        assert_eq!(
            tree.edit(9..10, ""),
            Err(EditError::NotCharBoundary { offset: 10 })
        );
        assert_eq!(tree.to_sexp(), before);
        assert_eq!(tree.text(), "<a> <b> \"ä\" .\n");
    }

    #[test]
    fn edit_updates_text_and_errors() {
        let mut tree = parse(SyntaxLanguage::Turtle, "<a> <b> <c> .\n").unwrap();
        assert!(tree.errors().is_empty());
        tree.edit(12..13, "").unwrap();
        assert_eq!(tree.text(), "<a> <b> <c> \n");
        assert!(!tree.errors().is_empty());
        tree.edit(12..12, ".").unwrap();
        assert!(tree.errors().is_empty());
    }

    #[test]
    fn lone_carriage_return_ends_a_turtle_comment() {
        // `a` follows a carriage return without line feed: for Turtle it is on a line of its own.
        let tree = parse(SyntaxLanguage::Turtle, "# c\ra\r\n<a> <b> <c> .\r\n").unwrap();
        let errors = tree.errors();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].range, 4..5);
        let tree = parse(SyntaxLanguage::Turtle, "# c\r\n<a> <b> <c> .\r\n").unwrap();
        assert!(tree.errors().is_empty());
    }

    #[test]
    fn lone_carriage_return_ends_a_manchester_comment() {
        // Horned-OWL's Manchester reader ends a comment at a carriage return too.
        let tree = parse(
            SyntaxLanguage::Manchester,
            "# c\rClass: :X\nPrefix: : <http://e/>\r\nOntology: <http://o>\r\n",
        )
        .unwrap();
        let errors = tree.errors();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].range, 4..13);
        let tree = parse(
            SyntaxLanguage::Manchester,
            "# c\r\nPrefix: : <http://e/>\r\nOntology: <http://o>\r\n",
        )
        .unwrap();
        assert!(tree.errors().is_empty());
    }

    #[test]
    fn missing_node_has_kind_and_empty_range() {
        let tree = parse(SyntaxLanguage::Turtle, "<a> <b> <c>\n").unwrap();
        let errors = tree.errors();
        assert!(
            errors
                .iter()
                .any(|e| e.kind == SyntaxErrorKind::Missing(".".to_owned()) && e.range.is_empty()),
            "{errors:?}"
        );
    }
}
