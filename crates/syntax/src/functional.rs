//! Functional-Style Syntax: the blocks of a text, found lexically, and their components, read independently by
//! Horned-OWL for loading, span mapping and input.
//!
//! A block is a prefix declaration, the ontology header (`Ontology(`, its IRIs, imports and annotations) or one
//! axiom at depth 1 inside `Ontology(…)`. The scan follows only what can hide a parenthesis: strings, full IRIs and
//! comments. An axiom keyword deeper than depth 1 starts a new axiom, and `Prefix(` or `Ontology(` inside an open
//! prefix declaration ends it: axioms and declarations never nest, so in a valid text this never happens, and an
//! unclosed parenthesis costs only the block that has it. An unclosed string runs to the end of the text, as for
//! every reader: a string may hold line breaks and keywords.
//!
//! A block alone is no document, so it is read in a small one: the prefix declarations that read, `Ontology(`, the
//! block and `)`. Functional Syntax names the kind of every entity in its keywords, so no further context is needed.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use model::{Comp, Format, LoadOptions, load};

use crate::blocks::{Block, BlockKind};
use crate::text::Text;
use crate::tree::{SyntaxError, SyntaxErrorKind};
use crate::{SyntaxLanguage, SyntaxTree};

/// The keywords that open an axiom.
pub(crate) const AXIOMS: [&str; 38] = [
    "Declaration",
    "SubClassOf",
    "EquivalentClasses",
    "DisjointClasses",
    "DisjointUnion",
    "SubObjectPropertyOf",
    "EquivalentObjectProperties",
    "DisjointObjectProperties",
    "InverseObjectProperties",
    "ObjectPropertyDomain",
    "ObjectPropertyRange",
    "FunctionalObjectProperty",
    "InverseFunctionalObjectProperty",
    "ReflexiveObjectProperty",
    "IrreflexiveObjectProperty",
    "SymmetricObjectProperty",
    "AsymmetricObjectProperty",
    "TransitiveObjectProperty",
    "SubDataPropertyOf",
    "EquivalentDataProperties",
    "DisjointDataProperties",
    "DataPropertyDomain",
    "DataPropertyRange",
    "FunctionalDataProperty",
    "DatatypeDefinition",
    "HasKey",
    "SameIndividual",
    "DifferentIndividuals",
    "ClassAssertion",
    "ObjectPropertyAssertion",
    "NegativeObjectPropertyAssertion",
    "DataPropertyAssertion",
    "NegativeDataPropertyAssertion",
    "AnnotationAssertion",
    "SubAnnotationPropertyOf",
    "AnnotationPropertyDomain",
    "AnnotationPropertyRange",
    "DLSafeRule",
];

/// The keywords of the parts of the header after the IRIs.
const HEADER_PARTS: [&str; 2] = ["Import", "Annotation"];

/// The longest keyword; a longer word is none.
pub(crate) const LONGEST: usize = 31;

/// What the scanner is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lexical {
    Code,
    /// In a string; after a backslash if `true`.
    String(bool),
    Iri,
    Comment,
}

/// The block being scanned.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    None,
    Prefix(usize),
    /// A part of the header after `Ontology(` (an import or an annotation).
    HeaderPart,
    Axiom(usize),
}

/// A token of code: where it starts, where the token before it ended, and its bytes (`?` once it cannot be a
/// keyword).
struct Word {
    start: usize,
    after: usize,
    bytes: Vec<u8>,
}

/// The blocks of a Functional-Style text from a scan from the start.
struct Scanner {
    state: Lexical,
    depth: usize,
    /// The current token of code, if it can still be a keyword.
    word: Option<Word>,
    /// The last word, if only white space and comments followed it: a keyword when `(` comes next.
    keyword: Option<Word>,
    /// The end of the last token (not white space, not a comment).
    last_end: usize,
    open: Open,
    /// The start and current end of the header, while it may grow.
    header: Option<Range<usize>>,
    in_ontology: bool,
    /// The ontology was closed: a document has one, and nothing after it is a block.
    ontology_done: bool,
    seen_axiom: bool,
    blocks: Vec<Block>,
}

impl Scanner {
    fn new() -> Scanner {
        Scanner {
            state: Lexical::Code,
            depth: 0,
            word: None,
            keyword: None,
            last_end: 0,
            open: Open::None,
            header: None,
            in_ontology: false,
            ontology_done: false,
            seen_axiom: false,
            blocks: Vec::new(),
        }
    }

    fn push(&mut self, kind: BlockKind, range: Range<usize>) {
        if !range.is_empty() {
            self.blocks.push(Block {
                kind,
                range,
                subject: None,
            });
        }
    }

    /// The header ends: no part of it follows.
    fn close_header(&mut self) {
        if let Some(header) = self.header.take() {
            self.push(BlockKind::Header, header);
        }
    }

    fn end_word(&mut self) {
        if let Some(word) = self.word.take() {
            self.keyword = Some(word);
        }
    }

    /// One byte at `at`.
    fn byte(&mut self, at: usize, b: u8) {
        match self.state {
            Lexical::String(escaped) => {
                self.state = match (escaped, b) {
                    (true, _) => Lexical::String(false),
                    (false, b'\\') => Lexical::String(true),
                    (false, b'"') => {
                        self.token_end(at + 1);
                        Lexical::Code
                    }
                    (false, _) => Lexical::String(false),
                };
            }
            Lexical::Iri => {
                if b == b'>' {
                    self.token_end(at + 1);
                    self.state = Lexical::Code;
                } else if b.is_ascii_whitespace() {
                    // An IRI has no white space: an unclosed one ends here.
                    self.state = Lexical::Code;
                }
            }
            Lexical::Comment => {
                if b == b'\n' || b == b'\r' {
                    self.state = Lexical::Code;
                }
            }
            Lexical::Code => self.code(at, b),
        }
    }

    fn code(&mut self, at: usize, b: u8) {
        match b {
            b' ' | b'\t' | b'\n' | b'\r' => self.end_word(),
            b'#' => {
                self.end_word();
                self.state = Lexical::Comment;
            }
            b'"' => {
                self.word = None;
                self.keyword = None;
                self.state = Lexical::String(false);
            }
            b'<' => {
                self.word = None;
                self.keyword = None;
                self.state = Lexical::Iri;
            }
            b'(' => {
                self.end_word();
                let keyword = self.keyword.take();
                self.open_paren(at, keyword);
                self.last_end = at + 1;
            }
            b')' => {
                self.word = None;
                self.keyword = None;
                self.close_paren(at);
                self.last_end = at + 1;
            }
            _ => {
                self.keyword = None;
                match &mut self.word {
                    Some(word) => {
                        if word.bytes.len() <= LONGEST && b.is_ascii_alphanumeric() {
                            word.bytes.push(b);
                        } else {
                            word.bytes.clear();
                            word.bytes.push(b'?');
                        }
                    }
                    None => {
                        let bytes = if b.is_ascii_alphabetic() {
                            vec![b]
                        } else {
                            vec![b'?']
                        };
                        self.word = Some(Word {
                            start: at,
                            after: self.last_end,
                            bytes,
                        });
                    }
                }
                self.token_end(at + 1);
            }
        }
    }

    /// A token ends at `end`; the header grows over an IRI right after `Ontology(`.
    fn token_end(&mut self, end: usize) {
        self.last_end = end;
        if self.in_ontology
            && self.depth == 1
            && self.open == Open::None
            && !self.seen_axiom
            && let Some(header) = &mut self.header
        {
            header.end = end;
        }
    }

    fn open_paren(&mut self, at: usize, keyword: Option<Word>) {
        let named = |names: &[&str]| {
            keyword
                .as_ref()
                .is_some_and(|w| names.iter().any(|n| n.as_bytes() == w.bytes.as_slice()))
        };
        let start = keyword.as_ref().map_or(at, |w| w.start);
        // An unclosed prefix declaration ends where the next declaration or the ontology starts.
        if let Open::Prefix(open) = self.open
            && named(&["Prefix", "Ontology"])
        {
            let end = keyword.as_ref().map_or(start, |w| w.after);
            self.push(BlockKind::Prefix, open..end);
            self.open = Open::None;
            self.depth = 0;
        }
        // A word right after the IRIs grew the header (it may be an abbreviated ontology IRI); as a keyword it is not
        // part of the IRIs.
        if self.depth == 1
            && let (Some(header), Some(word)) = (&mut self.header, &keyword)
            && header.end > word.start
        {
            header.end = word.after.max(header.start);
        }
        match (self.depth, self.in_ontology) {
            (0, false) if !self.ontology_done && named(&["Prefix"]) => {
                self.open = Open::Prefix(start);
            }
            (0, false) if !self.ontology_done && named(&["Ontology"]) => {
                self.in_ontology = true;
                self.header = Some(start..at + 1);
            }
            (1, true) if !self.seen_axiom && named(&HEADER_PARTS) => self.open = Open::HeaderPart,
            (1, true) => {
                self.close_header();
                self.seen_axiom = true;
                self.open = Open::Axiom(start);
            }
            (depth, true) if depth >= 2 && named(&AXIOMS) => {
                // An axiom inside an axiom: the one before lacks a closing parenthesis.
                if let Open::Axiom(open) = self.open {
                    let end = keyword.as_ref().map_or(start, |w| w.after);
                    self.push(BlockKind::Axiom, open..end);
                }
                self.close_header();
                self.seen_axiom = true;
                self.open = Open::Axiom(start);
                self.depth = 2;
                return;
            }
            _ => {}
        }
        self.depth += 1;
    }

    fn close_paren(&mut self, at: usize) {
        match (self.depth, self.open) {
            (0, _) => return,
            (1, Open::Prefix(start)) => {
                self.push(BlockKind::Prefix, start..at + 1);
                self.open = Open::None;
            }
            (1, _) if self.in_ontology => {
                self.close_header();
                self.in_ontology = false;
                self.ontology_done = true;
            }
            (2, Open::Axiom(start)) => {
                self.push(BlockKind::Axiom, start..at + 1);
                self.open = Open::None;
            }
            (2, Open::HeaderPart) => {
                if let Some(header) = &mut self.header {
                    header.end = at + 1;
                }
                self.open = Open::None;
            }
            _ => {}
        }
        self.depth -= 1;
    }

    /// The text ends: open blocks end with their last token.
    fn finish(mut self) -> Vec<Block> {
        let end = self.last_end;
        match self.open {
            Open::Prefix(start) => self.push(BlockKind::Prefix, start..end),
            Open::Axiom(start) => self.push(BlockKind::Axiom, start..end),
            Open::HeaderPart | Open::None => {}
        }
        self.close_header();
        self.blocks.sort_by_key(|b| b.range.start);
        self.blocks
    }
}

/// The blocks of `text`, a part of a Functional-Style text from byte `base` on that starts with a block of `kind`
/// (or at the start of the text), in text order; the last may be cut off where `text` ends.
pub(crate) fn blocks_from(text: &str, base: usize, kind: Option<BlockKind>) -> Vec<Block> {
    let mut scanner = Scanner::new();
    if kind == Some(BlockKind::Axiom) {
        scanner.depth = 1;
        scanner.in_ontology = true;
        scanner.seen_axiom = true;
    }
    for (i, b) in text.bytes().enumerate() {
        scanner.byte(base + i, b);
    }
    scanner.finish()
}

/// The blocks of the Functional-Style text `text`, in text order.
pub(crate) fn blocks(text: &Text) -> Vec<Block> {
    let mut scanner = Scanner::new();
    // A byte order mark is no token.
    let skip = if text.slice(0..text.len().min(3)).starts_with('\u{FEFF}') {
        3
    } else {
        0
    };
    let mut offset = 0;
    for chunk in text.chunks() {
        for (i, b) in chunk.bytes().enumerate() {
            if offset + i >= skip {
                scanner.byte(offset + i, b);
            }
        }
        offset += chunk.len();
    }
    scanner.finish()
}

/// The syntax errors of `tree` with each block an error touches parsed again on its own: tree-sitter's recovery
/// can stretch an error from a broken axiom over the valid ones after it, and a block counts as broken only if it
/// has an error itself. The text between the blocks is checked the same way: the text with every axiom blanked out
/// (line breaks kept) is parsed, and its errors outside the prefix declarations and the header are those between the
/// blocks (stray text, an unclosed `Ontology(`). `errors` are those of the trees of all segments.
pub(crate) fn errors_by_block(tree: &SyntaxTree, errors: Vec<SyntaxError>) -> Vec<SyntaxError> {
    let text = tree.text();
    let blocks = blocks(text);
    let mut out = Vec::new();
    let mut skeleton = text.to_string().into_bytes();
    for block in blocks.iter().filter(|b| b.kind == BlockKind::Axiom) {
        for byte in &mut skeleton[block.range.clone()] {
            if *byte != b'\n' && *byte != b'\r' {
                *byte = b' ';
            }
        }
    }
    // Blocks lie on character boundaries; whole characters became spaces.
    let skeleton = String::from_utf8_lossy(&skeleton).into_owned();
    // Within a prefix declaration or the header (parsed alone below); a missing token at its edge, like the `)` of an
    // unclosed `Ontology(`, is between the blocks.
    let headed = |e: &SyntaxError| {
        blocks
            .iter()
            .filter(|b| b.kind != BlockKind::Axiom)
            .any(|b| {
                b.range.start < e.range.end.max(e.range.start + 1) && e.range.start < b.range.end
            })
    };
    if let Ok(between) = crate::tree::raw_errors(SyntaxLanguage::Functional, skeleton) {
        out.extend(
            between
                .into_iter()
                .filter(|e| !headed(e))
                .map(|e| text_error(text, e.range, &e.kind)),
        );
    }
    for block in &blocks {
        if !errors
            .iter()
            .any(|e| crate::blocks::error_touches(&e.range, &block.range))
        {
            continue;
        }
        let body = text.slice(block.range.clone());
        let (before, after) = match block.kind {
            BlockKind::Prefix => ("", "\nOntology()\n"),
            BlockKind::Header => ("", ")\n"),
            _ => ("Ontology(\n", "\n)\n"),
        };
        let Ok(alone) =
            crate::tree::raw_errors(SyntaxLanguage::Functional, format!("{before}{body}{after}"))
        else {
            continue;
        };
        let piece = before.len()..before.len() + body.len();
        // An error in the wrapper (the `)` an unclosed block took from it) is the block's, at its edge.
        for e in alone {
            let start = e.range.start.clamp(piece.start, piece.end);
            let end = e.range.end.clamp(piece.start, piece.end);
            let to_text = |offset: usize| offset + block.range.start - piece.start;
            out.push(text_error(text, to_text(start)..to_text(end), &e.kind));
        }
    }
    out.sort_by_key(|e| (e.range.start, e.range.end));
    let mut seen = HashSet::new();
    out.retain(|e| seen.insert(e.clone()));
    out
}

fn text_error(text: &Text, range: Range<usize>, kind: &SyntaxErrorKind) -> SyntaxError {
    SyntaxError {
        start: text.position(range.start),
        range,
        kind: kind.clone(),
    }
}

/// Reads blocks of one Functional-Style text.
pub(crate) struct Reader<'t> {
    text: &'t Text,
    blocks: &'t [Block],
    prefixes: String,
    /// What the wrapper of a block reads to alone: the empty ontology.
    wrapper: HashSet<Arc<Comp>>,
}

impl<'t> Reader<'t> {
    /// A reader for the blocks `blocks` of `text`; it needs no syntax tree.
    pub(crate) fn new(text: &'t Text, blocks: &'t [Block]) -> Reader<'t> {
        let prefixes = context(text, blocks);
        let wrapper = read(&format!("{prefixes}Ontology()\n"))
            .into_iter()
            .collect();
        Reader {
            text,
            blocks,
            prefixes,
            wrapper,
        }
    }

    /// The components of block `index`, or `None` if Horned-OWL does not read it.
    pub(crate) fn try_block(&self, index: usize) -> Option<Vec<Arc<Comp>>> {
        let block = &self.blocks[index];
        let body = &*self.text.slice(block.range.clone());
        match block.kind {
            BlockKind::Prefix => prefix_reads(body).then(Vec::new),
            BlockKind::Header => try_read(&format!("{}{body})\n", self.prefixes)),
            _ => {
                let comps = try_read(&format!("{}Ontology(\n{body}\n)\n", self.prefixes))?;
                Some(
                    comps
                        .into_iter()
                        .filter(|c| !self.wrapper.contains(c))
                        .collect(),
                )
            }
        }
    }
}

/// A prefix declaration of the tree: the ranges of the declaration, its name (with the colon) and its full IRI.
pub(crate) struct PrefixNodes {
    pub(crate) block: Range<usize>,
    pub(crate) name: Range<usize>,
    pub(crate) iri: Range<usize>,
}

/// The prefix declarations of `tree` that the grammar places, in text order: all in the tree that starts the text,
/// as they come before the first axiom.
pub(crate) fn prefix_nodes(tree: &SyntaxTree) -> Vec<PrefixNodes> {
    tree.with_first_tree(|root| {
        crate::blocks::children(root)
            .into_iter()
            .filter(|node| node.kind() == "prefixDeclaration")
            .filter_map(|node| {
                let parts = crate::blocks::children(node);
                let name = parts.iter().find(|n| n.kind() == "prefixName")?;
                let iri = parts.iter().find(|n| n.kind() == "fullIRI")?;
                Some(PrefixNodes {
                    block: node.byte_range(),
                    name: name.byte_range(),
                    iri: iri.byte_range(),
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

impl Reader<'_> {
    /// What a run of axioms is read in: the prefix declarations and `Ontology(` before it, `)` after it.
    pub(crate) fn wrapper(&self) -> (String, &'static str) {
        (format!("{}Ontology(\n", self.prefixes), "\n)\n")
    }

    /// Whether `comp`, read in the wrapper, is of the block rather than of the wrapper.
    pub(crate) fn keeps(&self, comp: &Arc<Comp>) -> bool {
        !self.wrapper.contains(comp)
    }

    /// The components of `body`, an import or ontology annotation of the header, read on its own.
    pub(crate) fn read_part(&self, body: &str) -> Option<Vec<Arc<Comp>>> {
        let comps = try_read(&format!("{}Ontology(\n{body}\n)\n", self.prefixes))?;
        Some(
            comps
                .into_iter()
                .filter(|c| !self.wrapper.contains(c))
                .collect(),
        )
    }
}

/// The prefix declarations of the text that read, one per line: what every block is read with.
pub(crate) fn context_lines(text: &Text, blocks: &[Block]) -> Vec<String> {
    context(text, blocks).lines().map(str::to_owned).collect()
}

/// The prefix declarations of `text` as `(name, namespace)` in text order, from its prefix blocks alone, as
/// [`SyntaxTree::prefixes`] has them.
pub(crate) fn prefixes_of(text: &Text, blocks: &[Block]) -> Vec<(String, String)> {
    let declarations: String = blocks
        .iter()
        .filter(|b| b.kind == BlockKind::Prefix)
        .map(|b| format!("{}\n", text.slice(b.range.clone())))
        .collect();
    crate::parse(SyntaxLanguage::Functional, declarations)
        .map(|tree| tree.prefixes())
        .unwrap_or_default()
}

/// The prefix declarations that Horned-OWL reads, one after another: what every block is read with. Horned decides,
/// as for every block, so that reading needs no syntax tree; a declaration it does not read is left out and breaks
/// no other block.
fn context(text: &Text, blocks: &[Block]) -> String {
    let lines: Vec<String> = blocks
        .iter()
        .filter(|b| b.kind == BlockKind::Prefix)
        .map(|b| format!("{}\n", text.slice(b.range.clone())))
        .collect();
    let all: String = lines.concat();
    if try_read(&format!("{all}Ontology()\n")).is_some() {
        return all;
    }
    lines
        .into_iter()
        .filter(|line| prefix_reads(line))
        .collect()
}

/// Whether Horned-OWL reads the prefix declaration `line`.
fn prefix_reads(line: &str) -> bool {
    try_read(&format!("{line}\nOntology()\n")).is_some()
}

fn read(document: &str) -> Vec<Arc<Comp>> {
    try_read(document).unwrap_or_default()
}

fn try_read(document: &str) -> Option<Vec<Arc<Comp>>> {
    let options = LoadOptions {
        format: Some(Format::Functional),
        ..LoadOptions::default()
    };
    match load(document.as_bytes(), &options) {
        Ok(parsed) => Some(parsed.components),
        Err(err) => {
            logging::debug!(
                "a Functional-Style block does not read on its own",
                why = err
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds_and_texts(text: &str) -> Vec<(BlockKind, &str)> {
        blocks(&Text::new(text))
            .into_iter()
            .map(|b| (b.kind, &text[b.range]))
            .collect()
    }

    #[test]
    fn blocks_are_prefixes_header_and_axioms() {
        let text = "# c (\nPrefix(:=<http://e/#(>)\nOntology(<http://o> <http://v>\nImport(<http://i>)\n\
                    Annotation(:a \"x)\")\nDeclaration(Class(:A)) # )\nSubClassOf(:A\n  ObjectSomeValuesFrom(:p :B))\n)\n";
        assert_eq!(
            kinds_and_texts(text),
            vec![
                (BlockKind::Prefix, "Prefix(:=<http://e/#(>)"),
                (
                    BlockKind::Header,
                    "Ontology(<http://o> <http://v>\nImport(<http://i>)\nAnnotation(:a \"x)\")"
                ),
                (BlockKind::Axiom, "Declaration(Class(:A))"),
                (
                    BlockKind::Axiom,
                    "SubClassOf(:A\n  ObjectSomeValuesFrom(:p :B))"
                ),
            ]
        );
    }

    #[test]
    fn an_unclosed_axiom_ends_where_the_next_axiom_starts() {
        let text = "Ontology(\nSubClassOf(:A ObjectSomeValuesFrom(:p :B)\nSubClassOff(:B :A)\n\
                    Declaration(Class(:C))\n)\n";
        assert_eq!(
            kinds_and_texts(text),
            vec![
                (BlockKind::Header, "Ontology("),
                (
                    BlockKind::Axiom,
                    "SubClassOf(:A ObjectSomeValuesFrom(:p :B)\nSubClassOff(:B :A)"
                ),
                (BlockKind::Axiom, "Declaration(Class(:C))"),
            ]
        );
    }

    #[test]
    fn nothing_after_the_ontology_is_a_block() {
        let text = "Ontology(\nDeclaration(Class(:A))\n)\nPrefix(:=<http://e/>)\nOntology(<http://o>\n\
                    Declaration(Class(:B))\n)\n";
        assert_eq!(
            kinds_and_texts(text),
            vec![
                (BlockKind::Header, "Ontology("),
                (BlockKind::Axiom, "Declaration(Class(:A))"),
            ]
        );
    }

    #[test]
    fn a_byte_order_mark_is_in_no_block() {
        let text = "\u{FEFF}Prefix(:=<http://e/>)\nOntology()\n";
        assert_eq!(
            kinds_and_texts(text),
            vec![
                (BlockKind::Prefix, "Prefix(:=<http://e/>)"),
                (BlockKind::Header, "Ontology("),
            ]
        );
    }
}
