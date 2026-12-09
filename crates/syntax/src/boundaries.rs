//! Block boundaries before the whole parse: where the blocks of a text start, found by a lexical scan from the start
//! that follows exactly what can hide a boundary (strings, IRIs, comments; XML markup and depth). The scan runs in
//! windows and resumes at the last start it found, where the text is between blocks; what it found stays with the
//! text. A part of the text, cut at boundaries, parses alone as it does in the whole: its colors are those of the
//! whole tree.

use std::ops::Range;

use crate::blocks::{BlockKind, FrameKind};
use crate::text::Text;
use crate::xml_runs::{declaration_end, find, tag_end};
use crate::{Highlight, SyntaxLanguage, functional, parse};

/// The first window of a scan, in bytes; it doubles while it finds no further start.
const WINDOW: usize = 1024 * 1024;

/// The longest part parsed for provisional decorations, in bytes: the parse runs where the request is answered.
pub const MAX_PART: usize = 256 * 1024;

/// The block starts of a text found so far.
#[derive(Clone, Debug)]
pub struct Boundaries {
    language: SyntaxLanguage,
    /// Block starts with their kinds, in text order.
    starts: Vec<(usize, BlockKind)>,
    /// Whether the scan reached the end of the text.
    done: bool,
    /// The first window of a scan.
    window: usize,
}

/// The decorations of a part of a text not parsed as a whole yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Provisional {
    /// The highlighted ranges that overlap the part, as [`crate::SyntaxTree::highlights_in`] gives them.
    pub highlights: Vec<Highlight>,
    /// The foldable ranges that overlap the part; none for RDF/XML.
    pub folds: Vec<Range<usize>>,
}

impl Boundaries {
    /// No starts found yet for a text in `language`.
    pub fn new(language: SyntaxLanguage) -> Boundaries {
        Boundaries {
            language,
            starts: Vec::new(),
            done: false,
            window: WINDOW,
        }
    }

    /// Scans in windows of `window` bytes, so that the tests resume scans often.
    #[doc(hidden)]
    pub fn with_window(language: SyntaxLanguage, window: usize) -> Boundaries {
        Boundaries {
            window: window.max(1),
            ..Boundaries::new(language)
        }
    }

    /// The starts found so far, with their kinds.
    pub fn starts(&self) -> &[(usize, BlockKind)] {
        &self.starts
    }

    /// How many bytes of the text before `offset` the scan has not passed yet; none once it reached the end.
    pub fn unscanned_before(&self, offset: usize) -> usize {
        if self.done {
            return 0;
        }
        offset.saturating_sub(self.starts.last().map_or(0, |(at, _)| *at))
    }

    /// Scans all of `text`; `false` if `stop` said so between two windows.
    pub fn scan_all(&mut self, text: &Text, stop: &dyn Fn() -> bool) -> bool {
        // No start lies after the end of the text: the scan goes on until it reaches the end.
        self.scan_to(text, text.len() + 1, stop)
    }

    /// Scans `text` until a start at or after `offset` is known or the text ends; `false` if `stop` said so between
    /// two windows (the text is no longer needed).
    pub fn scan_to(&mut self, text: &Text, offset: usize, stop: &dyn Fn() -> bool) -> bool {
        let mut window = self.window;
        while !self.done && self.starts.last().is_none_or(|(at, _)| *at < offset) {
            if stop() {
                return false;
            }
            let (resume, kind) = match self.starts.last() {
                Some(&(at, kind)) => (at, Some(kind)),
                None => (0, None),
            };
            let end = text.floor_char_boundary(resume.saturating_add(window).min(text.len()));
            let part = text.slice(resume..end);
            let found = scan(self.language, &part, resume, kind, end == text.len());
            let before = self.starts.len();
            // The start it resumed at comes again with the rest; a keyword the window cut off may not.
            let kept = self.starts.partition_point(|(at, _)| *at < resume);
            self.starts.truncate(kept);
            self.starts.extend(found);
            if end == text.len() {
                self.done = true;
            } else if self.starts.len() <= before {
                // No start after the one it resumed at: the block is longer than the window.
                window *= 2;
            }
        }
        true
    }

    /// The highlighting and folds of `range` of `text` from a parse of the blocks around it alone; none if those
    /// blocks are longer than [`MAX_PART`] (one huge element or statement), or if `stop` ends the scan: the whole
    /// parse brings them. The starts belong to one text: after an edit a new `Boundaries` is needed.
    pub fn decorations(
        &mut self,
        text: &Text,
        range: Range<usize>,
        stop: &dyn Fn() -> bool,
    ) -> Provisional {
        let start = text.floor_char_boundary(range.start.min(text.len()));
        let range = start
            ..text
                .floor_char_boundary(range.end.min(text.len()))
                .max(start);
        if !self.scan_to(text, range.end, stop) {
            return Provisional::default();
        }
        let before = self.starts.partition_point(|(at, _)| *at <= range.start);
        let (start, kind) = before
            .checked_sub(1)
            .map_or((0, None), |i| (self.starts[i].0, Some(self.starts[i].1)));
        let end = self
            .starts
            .get(self.starts.partition_point(|(at, _)| *at < range.end))
            .map_or(text.len(), |(at, _)| *at)
            .max(range.end);
        if end - start > MAX_PART {
            return Provisional::default();
        }
        let part = text.slice(start..end);
        if self.language == SyntaxLanguage::RdfXml {
            return Provisional {
                highlights: crate::xml_runs::runs(&part, start, &range),
                folds: Vec::new(),
            };
        }
        // A frame or axiom parses as one inside the ontology it stands in.
        let before_part = match (self.language, kind) {
            (SyntaxLanguage::Manchester, Some(BlockKind::Frame(_) | BlockKind::Misc)) => {
                "Ontology:\n"
            }
            (SyntaxLanguage::Functional, Some(BlockKind::Axiom)) => "Ontology(\n",
            _ => "",
        };
        let Ok(tree) = parse(self.language, format!("{before_part}{part}")) else {
            return Provisional::default();
        };
        let shift = |r: &Range<usize>| {
            (r.start >= before_part.len())
                .then(|| r.start - before_part.len() + start..r.end - before_part.len() + start)
        };
        let within = |r: &Range<usize>| r.start < range.end && range.start < r.end && r.end <= end;
        let local = range.start - start + before_part.len()..range.end - start + before_part.len();
        Provisional {
            highlights: tree
                .highlights_in(local.clone())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|h| {
                    let r = shift(&h.range)?;
                    within(&r).then_some(Highlight {
                        range: r,
                        capture: h.capture,
                    })
                })
                .collect(),
            folds: tree
                .folds_in(local)
                .unwrap_or_default()
                .iter()
                .filter_map(shift)
                .filter(within)
                .collect(),
        }
    }
}

/// The block starts in `text`, which begins at byte `base` with a block of `kind` (`None`: the start of the text);
/// `complete`: `text` ends where the whole text does, else a token at its end may go on.
fn scan(
    language: SyntaxLanguage,
    text: &str,
    base: usize,
    kind: Option<BlockKind>,
    complete: bool,
) -> Vec<(usize, BlockKind)> {
    // A byte order mark is no token.
    let (text, base) = match text.strip_prefix('\u{FEFF}') {
        Some(rest) if base == 0 => (rest, '\u{FEFF}'.len_utf8()),
        _ => (text, base),
    };
    match language {
        SyntaxLanguage::Turtle => turtle(text, base),
        SyntaxLanguage::Manchester => manchester(text, base, complete),
        SyntaxLanguage::RdfXml => xml(text, base, kind),
        SyntaxLanguage::Functional => functional::blocks_from(text, base, kind)
            .into_iter()
            .map(|b| (b.range.start, b.kind))
            .collect(),
    }
}

/// The end of the string at `at` (`"`, `'`, or their tripled forms), past escapes; `None` if it does not end.
fn string_end(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let quote = bytes[at];
    let long = bytes.get(at + 1) == Some(&quote) && bytes.get(at + 2) == Some(&quote);
    let mut i = at + if long { 3 } else { 1 };
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b if b == quote => {
                if !long {
                    return Some(i + 1);
                }
                if bytes.get(i + 1) == Some(&quote) && bytes.get(i + 2) == Some(&quote) {
                    return Some(i + 3);
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

/// The end of the line at `at` (the byte after its `\n`, or the end of `text`).
fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |e| at + e + 1)
}

/// Turtle: each statement starts at its first token after white space and comments between statements; a statement
/// ends at a `.` followed by white space, a comment or the end, outside strings and IRIs. A SPARQL `PREFIX` or `BASE`
/// ends with its IRI.
fn turtle(text: &str, base: usize) -> Vec<(usize, BlockKind)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    'statements: loop {
        while i < bytes.len() {
            match bytes[i] {
                b' ' | b'\t' | b'\r' | b'\n' => i += 1,
                b'#' => i = line_end(text, i),
                _ => break,
            }
        }
        if i >= bytes.len() {
            break;
        }
        let word_end = text[i..]
            .find(|c: char| !c.is_ascii_alphabetic())
            .map_or(text.len(), |e| i + e);
        let word = &text[i..word_end];
        let sparql = (word.eq_ignore_ascii_case("prefix") || word.eq_ignore_ascii_case("base"))
            && bytes.get(word_end).is_some_and(u8::is_ascii_whitespace);
        let directive = sparql || bytes[i] == b'@';
        out.push((
            base + i,
            if directive {
                BlockKind::Directive
            } else {
                BlockKind::Statement
            },
        ));
        while i < bytes.len() {
            match bytes[i] {
                b'"' | b'\'' => match string_end(text, i) {
                    Some(end) => i = end,
                    None => break 'statements,
                },
                b'<' => match text[i..].find('>') {
                    Some(e) => {
                        i += e + 1;
                        if sparql {
                            continue 'statements;
                        }
                    }
                    None => break 'statements,
                },
                b'#' => i = line_end(text, i),
                // An escape in a name (`ex:a\.b`).
                b'\\' => i += 2,
                b'.' if bytes
                    .get(i + 1)
                    .is_none_or(|b| b.is_ascii_whitespace() || *b == b'#') =>
                {
                    i += 1;
                    continue 'statements;
                }
                _ => i += 1,
            }
        }
        break;
    }
    out
}

/// The longest keyword that opens a Manchester block, in bytes.
pub(crate) const MANCHESTER_LONGEST: usize = "DifferentIndividuals:".len();

/// The kind of the Manchester block a keyword opens.
pub(crate) fn manchester_block(keyword: &str) -> Option<BlockKind> {
    Some(match keyword {
        "Prefix:" => BlockKind::Prefix,
        "Ontology:" => BlockKind::Header,
        "Class:" => BlockKind::Frame(FrameKind::Class),
        "ObjectProperty:" => BlockKind::Frame(FrameKind::ObjectProperty),
        "DataProperty:" => BlockKind::Frame(FrameKind::DataProperty),
        "AnnotationProperty:" => BlockKind::Frame(FrameKind::AnnotationProperty),
        "Individual:" => BlockKind::Frame(FrameKind::Individual),
        "Datatype:" => BlockKind::Frame(FrameKind::Datatype),
        "EquivalentClasses:"
        | "DisjointClasses:"
        | "EquivalentProperties:"
        | "DisjointProperties:"
        | "SameIndividual:"
        | "DifferentIndividuals:" => BlockKind::Misc,
        _ => return None,
    })
}

/// Manchester: a block starts at the keyword of a prefix declaration, the header, a frame or a misc axiom, outside
/// strings, IRIs and comments; the name after `Prefix:` is no keyword.
fn manchester(text: &str, base: usize, complete: bool) -> Vec<(usize, BlockKind)> {
    let bytes = text.as_bytes();
    let delimiter = |b: u8| {
        b.is_ascii_whitespace() || matches!(b, b'(' | b')' | b'[' | b']' | b'{' | b'}' | b',')
    };
    let mut out = Vec::new();
    let mut prefix_name = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b if delimiter(b) => i += 1,
            b'#' => i = line_end(text, i),
            b'"' => match string_end(text, i) {
                Some(end) => i = end,
                None => break,
            },
            // A full IRI has no white space; `<` and `<=` before white space are facet operators.
            b'<' => match text[i..].find(|c: char| c == '>' || c.is_ascii_whitespace()) {
                Some(e) if bytes[i + e] == b'>' => i += e + 1,
                Some(_) => i += 1,
                None if complete => i += 1,
                None => break,
            },
            _ => {
                let end = (i..bytes.len())
                    .find(|&j| delimiter(bytes[j]) || matches!(bytes[j], b'"' | b'<' | b'#'))
                    .unwrap_or(bytes.len());
                // A keyword ends at a byte no name goes on with (`Class:<…>` too; `Class:A` is a name); at the end
                // of the window it may go on.
                if end < bytes.len() || complete {
                    let token = &text[i..end];
                    if prefix_name {
                        prefix_name = false;
                    } else if let Some(kind) = manchester_block(token) {
                        out.push((base + i, kind));
                        prefix_name = kind == BlockKind::Prefix;
                    }
                }
                i = end;
            }
        }
    }
    out
}

/// XML: the root's start tag and each element directly below the root, only below `rdf:RDF` (its namespace resolved
/// as the index does), as a root of another name is one block. The root is always [`BlockKind::Namespaces`] here,
/// so that a scan never resumes inside it; the positions are those of the blocks. `kind`: the text starts at an
/// element below the root ([`BlockKind::Element`]), else at the start of the text or the root.
fn xml(text: &str, base: usize, kind: Option<BlockKind>) -> Vec<(usize, BlockKind)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut doctype: Option<&str> = None;
    let mut depth: usize = usize::from(kind == Some(BlockKind::Element));
    let mut rdf_root = kind == Some(BlockKind::Element);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i = text[i..].find('<').map_or(bytes.len(), |e| i + e);
            continue;
        }
        let rest = &text[i..];
        let end = if rest.starts_with("<!--") {
            find(text, i + 4, "-->").map(|e| e + 3)
        } else if rest.starts_with("<![CDATA[") {
            find(text, i + 9, "]]>").map(|e| e + 3)
        } else if rest.starts_with("<?") {
            find(text, i + 2, "?>").map(|e| e + 2)
        } else if rest.starts_with("<!") {
            let end = declaration_end(text, i);
            if let Some(end) = end
                && rest.starts_with("<!DOCTYPE")
            {
                doctype = Some(&text[i..end]);
            }
            end
        } else {
            let Some(end) = tag_end(text, i) else {
                break;
            };
            if rest.starts_with("</") {
                depth = depth.saturating_sub(1);
            } else {
                let empty = text[..end].ends_with("/>");
                if depth == 0 {
                    rdf_root = crate::xml::is_rdf_root(text, i..end, doctype);
                    out.push((base + i, BlockKind::Namespaces));
                } else if depth == 1 && rdf_root {
                    out.push((base + i, BlockKind::Element));
                }
                if !empty {
                    depth += 1;
                }
            }
            Some(end)
        };
        match end {
            Some(end) => i = end,
            None => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starts(language: SyntaxLanguage, text: &str) -> Vec<usize> {
        scan(language, text, 0, None, true)
            .into_iter()
            .map(|(at, _)| at)
            .collect()
    }

    #[test]
    fn turtle_statements_end_at_a_dot_outside_strings_and_iris() {
        let text = "@prefix : <http://e/#.> .\nPREFIX x: <http://x/>\n:a :b \"\"\"x .\ny\"\"\" .\n# c .\n:c :d 1.5, 2. :e :f :g .\n";
        let found: Vec<&str> = starts(SyntaxLanguage::Turtle, text)
            .into_iter()
            .map(|at| &text[at..at + 3])
            .collect();
        assert_eq!(found, ["@pr", "PRE", ":a ", ":c ", ":e "]);
    }

    #[test]
    fn manchester_frames_start_at_their_keywords() {
        let text = "Prefix: Class: <http://e/>\nOntology: <http://o>\nClass: :A\n  Annotations: rdfs:comment \"x\nClass: :B\"\n\
                    DisjointClasses: :A, :B # Class: :C\n";
        let found: Vec<&str> = starts(SyntaxLanguage::Manchester, text)
            .into_iter()
            .map(|at| &text[at..at + 6])
            .collect();
        assert_eq!(found, ["Prefix", "Ontolo", "Class:", "Disjoi"]);
    }

    #[test]
    fn xml_elements_below_rdf_start_blocks() {
        let text = "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n<!-- <a> -->\n<a x=\">\"><b/></a>\n<c/>\n</rdf:RDF>\n";
        let found: Vec<&str> = starts(SyntaxLanguage::RdfXml, text)
            .into_iter()
            .map(|at| &text[at..at + 2])
            .collect();
        assert_eq!(found, ["<r", "<a", "<c"]);
    }
}
