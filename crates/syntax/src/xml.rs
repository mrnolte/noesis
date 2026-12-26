//! RDF/XML as quick-xml events with byte offsets.
//!
//! The index retains internal DTD entities, root context and node-element blocks. Each block becomes a small
//! [`Element`] tree on demand. Edits inside `rdf:RDF` rescan the touched blocks and their surrounding gaps;
//! edits to the root context or outside the root trigger a full scan.
//!
//! Indexing stops at the first detected XML error. RDF/XML evaluation validates blocks separately.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use crate::segments::Ending;
use crate::shift::Delta;
use crate::text::{Src, Text};

use quick_xml::events::Event;

pub(crate) use model::vocab::{RDF, XML, XMLNS};

/// UTF-8 encoding of U+FEFF.
const BOM: &str = "\u{feff}";

/// What is wrong in an XML text.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum XmlProblem {
    /// No root element.
    #[error("the document has no root element")]
    NoRoot,
    /// Something before the root element.
    #[error("content before the root element")]
    BeforeRoot,
    /// Something after the root element.
    #[error("content after the root element")]
    AfterRoot,
    /// The root element ends within a part of the text read alone.
    #[error("the root element is cut")]
    RootCut,
    /// The end tag of the root is missing.
    #[error("the root element is not closed")]
    RootNotClosed,
    /// The end tag of an element is missing.
    #[error("the element is not closed")]
    NotClosed,
    /// An end tag closes nothing.
    #[error("end tag without start tag")]
    EndTag,
    /// Text between the elements of `rdf:RDF`.
    #[error("text directly inside rdf:RDF")]
    TextInRdf,
    /// An XML or document type declaration inside the document.
    #[error("misplaced declaration")]
    Declaration,
    /// An attribute without `=` and a value.
    #[error("attribute without value")]
    NoValue,
    /// An attribute value without quotes.
    #[error("attribute value without quotes")]
    NoQuotes,
    /// An attribute value without its closing quote.
    #[error("attribute value not closed")]
    ValueNotClosed,
    /// A `<` in an attribute value.
    #[error("`<` in an attribute value")]
    LessThan,
    /// An attribute twice in a tag.
    #[error("duplicate attribute")]
    DuplicateAttribute,
    /// A value of `xml:lang` that is no language tag.
    #[error("invalid language tag `{0}`")]
    Language(String),
    /// A prefix without a namespace in force.
    #[error("undeclared prefix `{0}`")]
    UndeclaredPrefix(String),
    /// A character XML does not allow.
    #[error("the character U+{:04X} is not allowed in XML", u32::from(*.0))]
    Character(char),
    /// A `&` that starts no reference.
    #[error("`&` without `;`")]
    Ampersand,
    /// A reference (`#…`) to no character.
    #[error("invalid character reference `&{0};`")]
    CharacterReference(String),
    /// A reference to an entity the document does not define.
    #[error("undefined entity `&{0};`")]
    Entity(String),
    /// Anything else the XML reader says, in its words.
    #[error("{0}")]
    Reader(String),
}

/// The first well-formedness error of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct XmlError {
    /// Where the error is.
    pub(crate) offset: usize,
    /// What is wrong.
    pub(crate) problem: XmlProblem,
    /// Whether the input ends inside something (an element, comment, tag): more text may close it.
    pub(crate) open: bool,
}

/// An attribute of a start tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Attr {
    /// From the name to the closing quote.
    pub(crate) range: Range<usize>,
    /// The qualified name.
    pub(crate) name: Range<usize>,
    /// The value between the quotes, not unescaped.
    pub(crate) value: Range<usize>,
}

/// The start tag of the root element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Root {
    /// The whole start tag, from `<` to `>`.
    pub(crate) tag: Range<usize>,
    /// The qualified name.
    pub(crate) name: Range<usize>,
    /// The attributes.
    pub(crate) attrs: Vec<Attr>,
    /// Whether the root element is `rdf:RDF`; otherwise it is a node element of its own (one block).
    pub(crate) rdf: bool,
}

/// An element directly below `rdf:RDF`: a node element, with positions in the text its part was read from; read
/// through [`XmlBlockRef`], which moves them to where they are now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct XmlBlock {
    /// The element, from `<` of its start tag to `>` of its end tag.
    range: Range<usize>,
    /// The value of `rdf:about`, `rdf:ID` or `rdf:nodeID` of the element, between the quotes.
    subject: Option<Range<usize>>,
    /// The subject IRI from `rdf:about` or `rdf:ID`, resolved.
    subject_iri: Option<Box<str>>,
    /// Candidate node IDs from attributes ending in `:nodeID`, used for conservative block grouping.
    node_ids: Box<[Box<str>]>,
    /// The IRIs of the `rdf:ID`s in the element, resolved, in text order, each with the range of its value.
    ids: Box<[(Box<str>, Range<usize>)]>,
}

/// A node element where it is now in the text.
#[derive(Clone, Copy)]
pub(crate) struct XmlBlockRef<'a> {
    block: &'a XmlBlock,
    shift: Delta,
}

impl<'a> XmlBlockRef<'a> {
    /// The element, from `<` of its start tag to `>` of its end tag.
    pub(crate) fn range(&self) -> Range<usize> {
        self.shift.apply_range(&self.block.range)
    }

    /// The value of `rdf:about`, `rdf:ID` or `rdf:nodeID` of the element, between the quotes.
    pub(crate) fn subject(&self) -> Option<Range<usize>> {
        self.block
            .subject
            .as_ref()
            .map(|r| self.shift.apply_range(r))
    }

    /// The subject IRI from `rdf:about` or `rdf:ID`, resolved.
    pub(crate) fn subject_iri(&self) -> Option<&'a str> {
        self.block.subject_iri.as_deref()
    }

    /// Candidate node IDs from attributes ending in `:nodeID`, sorted, without repeats.
    pub(crate) fn node_ids(&self) -> &'a [Box<str>] {
        &self.block.node_ids
    }

    /// The IRIs of the `rdf:ID`s in the element, resolved, in text order, each with the range of its value.
    pub(crate) fn ids(&self) -> impl Iterator<Item = (&'a str, Range<usize>)> + 'a {
        let shift = self.shift;
        self.block
            .ids
            .iter()
            .map(move |(iri, value)| (&**iri, shift.apply_range(value)))
    }
}

impl PartialEq for XmlBlockRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.range() == other.range()
            && self.subject() == other.subject()
            && self.block.subject_iri == other.block.subject_iri
            && self.block.node_ids == other.block.node_ids
            && self.ids().eq(other.ids())
    }
}

impl std::fmt::Debug for XmlBlockRef<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XmlBlock")
            .field("range", &self.range())
            .field("subject", &self.subject())
            .field("subject_iri", &self.subject_iri())
            .field("node_ids", &self.node_ids())
            .field("ids", &self.ids().collect::<Vec<_>>())
            .finish()
    }
}

/// What a part of an RDF/XML text holds ([`XmlHead::read_part`]), with positions in the text it was read from. An
/// edit before it does not change it: [`PlacedPart`] moves its positions to where the part is now.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct XmlPart {
    /// The node elements that start in it, in text order.
    blocks: Vec<XmlBlock>,
    /// The end tag of the root element, if the root ends in it.
    end: Option<Range<usize>>,
    /// The first well-formedness error in it; only the part that ends the text has one.
    error: Option<XmlError>,
    /// Where the part started in the text it was read from.
    read_at: usize,
    /// The indices of the blocks with an `rdf:ID`, which few have.
    with_ids: Vec<usize>,
}

impl XmlPart {
    /// The part read at `read_at` with `blocks`, the root's end tag `end` and the error `error`.
    fn new(
        read_at: usize,
        blocks: Vec<XmlBlock>,
        end: Option<Range<usize>>,
        error: Option<XmlError>,
    ) -> XmlPart {
        let with_ids = (0..blocks.len())
            .filter(|&b| !blocks[b].ids.is_empty())
            .collect();
        XmlPart {
            blocks,
            end,
            error,
            read_at,
            with_ids,
        }
    }

    /// Whether the part has an error: a part without one, if it ends cleanly, ends where a fresh cut would.
    pub(crate) fn has_error(&self) -> bool {
        self.error.is_some()
    }
}

/// A part of an RDF/XML text where it is now: the part as read, moved by the edits before it since.
#[derive(Clone)]
pub(crate) struct PlacedPart {
    part: Arc<XmlPart>,
    shift: Delta,
}

impl PlacedPart {
    /// `part` where it starts at `at` now.
    pub(crate) fn new(part: Arc<XmlPart>, at: usize) -> PlacedPart {
        let shift = Delta::of(part.read_at, at);
        PlacedPart { part, shift }
    }

    /// The node elements that start in it, in text order.
    pub(crate) fn blocks(&self) -> impl ExactSizeIterator<Item = XmlBlockRef<'_>> + '_ {
        self.part.blocks.iter().map(|block| XmlBlockRef {
            block,
            shift: self.shift,
        })
    }

    fn block(&self, i: usize) -> Option<XmlBlockRef<'_>> {
        self.part.blocks.get(i).map(|block| XmlBlockRef {
            block,
            shift: self.shift,
        })
    }

    fn len(&self) -> usize {
        self.part.blocks.len()
    }

    /// The end tag of the root element, if the root ends in it.
    fn end(&self) -> Option<Range<usize>> {
        self.part.end.as_ref().map(|r| self.shift.apply_range(r))
    }

    /// The first well-formedness error in it; one in the head, before the part, stays where it is.
    fn error(&self) -> Option<XmlError> {
        self.part.error.as_ref().map(|e| XmlError {
            offset: if e.offset < self.part.read_at {
                e.offset
            } else {
                self.shift.apply(e.offset)
            },
            problem: e.problem.clone(),
            open: e.open,
        })
    }
}

impl std::fmt::Debug for PlacedPart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XmlPart")
            .field("blocks", &self.blocks().collect::<Vec<_>>())
            .field("end", &self.end())
            .field("error", &self.error())
            .finish()
    }
}

/// The node elements of an RDF/XML text over all its parts, indexed and searched as one list in text order.
#[derive(Clone, Copy, Debug)]
pub(crate) struct XmlBlocks<'a> {
    parts: &'a [PlacedPart],
    /// The index of the first block of each part.
    starts: &'a [usize],
    len: usize,
}

impl<'a> XmlBlocks<'a> {
    /// The number of node elements.
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// The node element `i`.
    pub(crate) fn get(&self, i: usize) -> Option<XmlBlockRef<'a>> {
        let part = self.starts.partition_point(|s| *s <= i).checked_sub(1)?;
        self.parts.get(part)?.block(i - self.starts[part])
    }

    /// The node elements of `text` with `needle` (not empty) in them, in text order.
    pub(crate) fn with(
        &self,
        text: &Text,
        needle: &str,
    ) -> impl Iterator<Item = XmlBlockRef<'a>> + 'a {
        let blocks = *self;
        text.ranges_with(
            self.len,
            |i| blocks.get(i).map_or(0..0, |b| b.range()),
            needle,
        )
        .into_iter()
        .filter_map(move |i| blocks.get(i))
    }

    /// The node elements in text order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = XmlBlockRef<'a>> + 'a {
        self.parts
            .iter()
            .flat_map(|part: &'a PlacedPart| part.blocks())
    }

    /// The node elements from `i` on, in text order.
    pub(crate) fn iter_from(&self, i: usize) -> impl Iterator<Item = XmlBlockRef<'a>> + 'a {
        let part = self.starts.partition_point(|s| *s <= i).saturating_sub(1);
        let skip = i.saturating_sub(self.starts.get(part).copied().unwrap_or(0));
        self.parts
            .get(part..)
            .unwrap_or_default()
            .iter()
            .flat_map(|part: &'a PlacedPart| part.blocks())
            .skip(skip)
    }

    /// The index of the first node element for which `pred` does not hold, `pred` holding for a prefix of them.
    pub(crate) fn partition_point(&self, pred: impl Fn(XmlBlockRef<'a>) -> bool) -> usize {
        let parts: &'a [PlacedPart] = self.parts;
        let part = first_not(parts.len(), |p| {
            let part = &parts[p];
            part.len()
                .checked_sub(1)
                .and_then(|i| part.block(i))
                .is_none_or(&pred)
        });
        match parts.get(part) {
            Some(found) => {
                self.starts[part] + first_not(found.len(), |b| found.block(b).is_some_and(&pred))
            }
            None => self.len,
        }
    }
}

/// The first of `0..n` for which `holds` does not, `holds` holding for a prefix of them.
fn first_not(n: usize, holds: impl Fn(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if holds(mid) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

/// What an RDF/XML text states before its node elements, which they are all read with: the entities of the internal
/// DTD subset and the root start tag.
#[derive(Clone, Debug, Default)]
pub(crate) struct XmlHead {
    /// The entities of the internal DTD subset, resolved.
    pub(crate) entities: Arc<HashMap<String, String>>,
    /// The root start tag.
    pub(crate) root: Option<Root>,
    /// The namespaces declared on the root element, in order (`""` for the default namespace).
    pub(crate) namespaces: Vec<(String, String)>,
    /// The unescaped `xml:base` of the root element, if present.
    pub(crate) base: Option<String>,
    /// The base IRI, parsed.
    pub(crate) base_iri: Option<oxiri::Iri<String>>,
    /// The language of the root element (`xml:lang`).
    pub(crate) lang: Option<String>,
    /// Whether the root start tag is empty (`<rdf:RDF/>`): the root ends with it.
    empty: bool,
    /// The qualified name of the root element, which its end tag repeats.
    root_name: String,
    /// The indentation of the line of the first element after the root start tag, if it starts a line: where the
    /// node elements stand, for cutting the text between them.
    pub(crate) indent: Option<usize>,
    /// The first well-formedness error up to the end of the root start tag.
    error: Option<XmlError>,
    /// The first invalid attribute of the root start tag: an undeclared prefix, an unknown entity in an `xml:` value
    /// or a language tag that is none. The node elements are still indexed, for folding and colors; reading and
    /// writing treat the text as unreadable.
    invalid: Option<XmlError>,
}

/// The index of an RDF/XML text: its head and its node elements, in parts.
#[derive(Clone, Debug)]
pub(crate) struct XmlIndex {
    head: Arc<XmlHead>,
    /// The node elements, in parts.
    parts: Vec<PlacedPart>,
    /// The index of the first node element of each part.
    starts: Vec<usize>,
    /// The number of node elements.
    len: usize,
    /// The end tag of the root element.
    pub(crate) end: Option<Range<usize>>,
    /// The first error that keeps the text from being read: a well-formedness error, else an invalid value of the
    /// root start tag.
    pub(crate) error: Option<XmlError>,
    /// The values of the `rdf:ID`s that repeat an earlier one, with the index of their block.
    repeated: Vec<(usize, Range<usize>)>,
}

impl std::ops::Deref for XmlIndex {
    type Target = XmlHead;

    fn deref(&self) -> &XmlHead {
        &self.head
    }
}

/// Whether the start tag `tag` of `text` names `rdf:RDF`, its namespace resolved as the index resolves the root's,
/// with the entities of `doctype`, the document type declaration before it.
pub(crate) fn is_rdf_root(text: &str, tag: Range<usize>, doctype: Option<&str>) -> bool {
    let src = Src::whole(text);
    let entities = doctype.map(dtd_entities).unwrap_or_default();
    let Ok(parsed) = parse_tag(&src, tag) else {
        return false;
    };
    let mut scope = Scope::default();
    if scope.push(&src, &parsed.attrs, &entities).is_err() {
        return false;
    }
    matches!(scope.resolve(&src, parsed.name, true), Ok((ns, local)) if ns == RDF && local == "RDF")
}

impl XmlIndex {
    /// The node elements.
    pub(crate) fn blocks(&self) -> XmlBlocks<'_> {
        XmlBlocks {
            parts: &self.parts,
            starts: &self.starts,
            len: self.len,
        }
    }

    /// Sets the node elements to `parts`, in text order.
    fn set_parts(&mut self, parts: Vec<PlacedPart>) {
        let mut starts = Vec::with_capacity(parts.len());
        let mut len = 0;
        for part in &parts {
            starts.push(len);
            len += part.len();
        }
        self.parts = parts;
        self.starts = starts;
        self.len = len;
        self.repeated = repeated_ids(&self.parts, &self.starts);
    }

    /// Where lexing for highlighting `range` of a text of `len` bytes starts and ends: from the start of the node
    /// element at or before `range.start` (the start of the text before the first one), to the end of the element
    /// that holds `range.end`, else to the start of the next one (after the last: the end of the text if the root
    /// ends, `range.end` if it does not). The text is between markup at both.
    pub(crate) fn lexable_around(&self, range: &Range<usize>, len: usize) -> (usize, usize) {
        let blocks = self.blocks();
        let before = blocks
            .partition_point(|b| b.range().start <= range.start)
            .checked_sub(1);
        let start = before
            .and_then(|i| blocks.get(i))
            .map_or(0, |b| b.range().start);
        let holder = blocks
            .partition_point(|b| b.range().start < range.end)
            .checked_sub(1)
            .and_then(|i| blocks.get(i))
            .map(|b| b.range())
            .filter(|b| range.end <= b.end);
        let next = blocks
            .get(blocks.partition_point(|b| b.range().start < range.end))
            .map(|b| b.range().start)
            .or(self.end.as_ref().map(|_| len))
            .unwrap_or(range.end);
        let end = holder.map_or(next, |b| b.end).clamp(start, len);
        (start, end)
    }
}

/// One event of a scan, with its byte range in the text.
type Located<'a> = (Event<'a>, Range<usize>);

/// Reads `text[range]` event by event; positions are offsets into `text`.
struct Scanner<'a> {
    reader: quick_xml::Reader<&'a [u8]>,
    offset: usize,
}

impl<'a> Scanner<'a> {
    fn new(text: &'a Src<'_>, range: Range<usize>) -> Scanner<'a> {
        let mut reader = quick_xml::Reader::from_str(&text[range.clone()]);
        let config = reader.config_mut();
        config.trim_text(false);
        config.check_end_names = true;
        config.expand_empty_elements = false;
        Scanner {
            reader,
            offset: range.start,
        }
    }

    /// A scan of `opened` ([`Src::opened`]) past the start tag it opens with.
    fn past_opening(opened: &'a Src<'_>) -> Result<Scanner<'a>, XmlError> {
        let mut scanner = Scanner::new(opened, opened.start()..opened.len());
        scanner.next()?;
        Ok(scanner)
    }

    fn next(&mut self) -> Result<Option<Located<'a>>, XmlError> {
        let start = self.offset + self.reader.buffer_position() as usize;
        match self.reader.read_event() {
            Ok(Event::Eof) => Ok(None),
            Ok(event) => {
                let end = self.offset + self.reader.buffer_position() as usize;
                Ok(Some((event, start..end)))
            }
            Err(err) => Err(XmlError {
                offset: self.offset + self.reader.error_position() as usize,
                problem: XmlProblem::Reader(err.to_string()),
                open: matches!(err, quick_xml::Error::Syntax(_)),
            }),
        }
    }
}

/// What a part of an RDF/XML text read to ([`XmlHead::read_part`]), and how it ends.
pub(crate) struct PartRead {
    pub(crate) part: XmlPart,
    pub(crate) ending: Ending,
}

impl XmlIndex {
    /// Indexes `text` in one part.
    #[cfg(test)]
    pub(crate) fn new(text: &str) -> XmlIndex {
        let src = Src::whole(text);
        let head = Arc::new(XmlHead::read(&src));
        let part = head.read_part(&src, 0..text.len(), text.len()).part;
        XmlIndex::of_parts(head, vec![PlacedPart::new(Arc::new(part), 0)])
    }

    /// The index of a text with the head `head` and the parts `parts`, read in text order over all of it. An
    /// ill-formed text has no node elements, unless all that is wrong is that its root is not closed: what is read
    /// of it, such as its colors, anchors at them. An invalid value of the root start tag keeps them too.
    pub(crate) fn of_parts(head: Arc<XmlHead>, parts: Vec<PlacedPart>) -> XmlIndex {
        let ill_formed = head
            .error
            .clone()
            .or_else(|| parts.iter().find_map(PlacedPart::error));
        let parts = if ill_formed
            .as_ref()
            .is_none_or(|e| *e == root_not_closed(e.offset))
        {
            parts
        } else {
            Vec::new()
        };
        let error = ill_formed.or_else(|| head.invalid.clone());
        let end = parts.iter().find_map(PlacedPart::end);
        let mut index = XmlIndex {
            head,
            parts: Vec::new(),
            starts: Vec::new(),
            len: 0,
            end,
            error,
            repeated: Vec::new(),
        };
        index.set_parts(parts);
        index
    }
}

impl XmlHead {
    /// The head of `text`, an RDF/XML text from its start: read up to the end of the root start tag. Its error, if
    /// any, makes the text ill-formed; an invalid value of the root start tag only keeps it from being read.
    pub(crate) fn read(text: &Src<'_>) -> XmlHead {
        let mut head = XmlHead::default();
        if let Err(error) = head.read_root(text) {
            head.error = Some(error);
        }
        if let Some(root) = &head.root {
            head.indent = first_indent(text, root.tag.end);
        }
        head
    }

    /// The head of the rope `text`, read from a window of its start that grows until the root start tag is in it.
    pub(crate) fn of_text(text: &Text) -> XmlHead {
        let mut size = 64 * 1024;
        loop {
            let end = text.floor_char_boundary(size.min(text.len()));
            let window = text.window(0..end);
            let head = XmlHead::read(&window);
            if head.root.is_some() || end == text.len() {
                return head;
            }
            size *= 4;
        }
    }

    /// Where the head ends: after the root start tag.
    pub(crate) fn end(&self) -> Option<usize> {
        self.root.as_ref().map(|root| root.tag.end)
    }

    /// The prefixes whose namespace came, went or changed from `old` to this head: a node element reads as before
    /// unless its text has `prefix:` for one of them. `None` if anything else a node element is read with differs
    /// (the entities, the root element's name, kind, base or language, where node elements stand, an error) or the
    /// default namespace, on which every name depends.
    pub(crate) fn changed_prefixes(&self, old: &XmlHead) -> Option<Vec<String>> {
        let same = self.error.is_none()
            && old.error.is_none()
            && self.root.as_ref().map(|r| r.rdf) == old.root.as_ref().map(|r| r.rdf)
            && self.root_name == old.root_name
            && self.empty == old.empty
            && self.indent == old.indent
            && self.entities == old.entities
            && self.base == old.base
            && self.lang == old.lang;
        if !same {
            return None;
        }
        let namespace = |head: &XmlHead, name: &str| {
            head.namespaces
                .iter()
                .rev()
                .find(|(n, _)| n == name)
                .map(|(_, ns)| ns.clone())
        };
        let mut names: Vec<String> = old
            .namespaces
            .iter()
            .chain(&self.namespaces)
            .map(|(name, _)| name.clone())
            .filter(|name| namespace(old, name) != namespace(self, name))
            .collect();
        names.sort();
        names.dedup();
        if names.iter().any(String::is_empty) {
            return None;
        }
        Some(names)
    }

    fn read_root(&mut self, text: &Src<'_>) -> Result<(), XmlError> {
        let start = if text.starts_with(BOM) { BOM.len() } else { 0 };
        let mut scanner = Scanner::new(text, start..text.len());
        let (tag_range, empty) = loop {
            let Some((event, range)) = scanner.next()? else {
                return Err(error(text.len(), XmlProblem::NoRoot));
            };
            match event {
                Event::DocType(doctype) => {
                    let raw = String::from_utf8_lossy(&doctype);
                    self.entities = Arc::new(dtd_entities(&raw));
                }
                Event::Start(_) | Event::Empty(_) => {
                    let empty = matches!(event, Event::Empty(_));
                    break (range, empty);
                }
                Event::Text(t) if is_space(&t) => {}
                Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(error(range.start, XmlProblem::BeforeRoot)),
            }
        };
        let tag = parse_tag(text, tag_range.clone())?;
        let mut scope = Scope::default();
        scope.push(text, &tag.attrs, &self.entities)?;
        // Whether the root is `rdf:RDF` decides what the text holds; its attributes only what it says.
        let (ns, local) = scope.resolve(text, tag.name.clone(), true)?;
        let rdf = ns == RDF && local == "RDF";
        let mut invalid = Vec::new();
        self.namespaces = scope.bindings.clone();
        for attr in &tag.attrs {
            let (ns, local) = match scope.resolve(text, attr.name.clone(), false) {
                Ok(resolved) => resolved,
                Err(err) => {
                    invalid.push(err);
                    continue;
                }
            };
            if ns != XML {
                continue;
            }
            let value = match unescape(&text[attr.value.clone()], &self.entities) {
                Ok(value) => value,
                Err(problem) => {
                    invalid.push(error(attr.value.start, problem));
                    continue;
                }
            };
            match local {
                "base" => self.base = Some(value),
                "lang" if !is_xml_lang(&value) => {
                    invalid.push(error(attr.value.start, XmlProblem::Language(value)))
                }
                "lang" => self.lang = Some(value),
                _ => {}
            }
        }
        self.invalid = invalid.into_iter().min_by_key(|err| err.offset);
        self.base_iri = self
            .base
            .as_ref()
            .and_then(|base| oxiri::Iri::parse(base.clone()).ok());
        self.root_name = text[tag.name.clone()].to_owned();
        self.root = Some(Root {
            tag: tag_range,
            name: tag.name,
            attrs: tag.attrs,
            rdf,
        });
        self.empty = empty;
        Ok(())
    }

    /// What `range` of `text`, an RDF/XML text of `len` bytes with this head, holds: the node elements that start in
    /// it, the end of the root if it ends in it, and the first error. `range` starts at the start of the text or
    /// at a cut between node elements; it ends cleanly if it ends between node elements without an error. A range
    /// that does not end the text and does not end cleanly has no error: it is no part of the text, it is cut wrong.
    pub(crate) fn read_part(&self, text: &Src<'_>, range: Range<usize>, len: usize) -> PartRead {
        let last = range.end >= len;
        // An error that more text may close leaves the part open; any other one is in the text whatever follows,
        // and the text is ill-formed from it to its end.
        let failed = |error: XmlError, blocks: Vec<XmlBlock>| PartRead {
            ending: if error.open {
                Ending::Open
            } else {
                Ending::Broken
            },
            part: XmlPart::new(
                range.start,
                if last { blocks } else { Vec::new() },
                None,
                last.then_some(error),
            ),
        };
        if let Some(error) = &self.error {
            return failed(error.clone(), Vec::new());
        }
        let Some(root) = &self.root else {
            return failed(error(len, XmlProblem::NoRoot), Vec::new());
        };
        if range.start < root.tag.end && (range.start > 0 || range.end < root.tag.end) {
            return failed(unclosed(range.end), Vec::new());
        }
        let start = range.start.max(root.tag.end);
        if !root.rdf || self.empty {
            // The root ends in the first part: as a node element of its own (the document is one block), or with
            // its start tag; nothing but the epilog follows, so the text is not cut.
            if range.start > 0 || !last {
                return failed(error(range.end, XmlProblem::RootCut), Vec::new());
            }
            // From the root start tag on, which the scan reads first.
            let mut scanner = Scanner::new(text, root.tag.start..range.end);
            let read = scanner.next().and_then(|_| {
                if root.rdf {
                    Ok((Vec::new(), root.tag.end..root.tag.end))
                } else {
                    self.root_element(text, &mut scanner, root, len)
                        .map(|block| (vec![block], root.tag.end..root.tag.end))
                }
            });
            return match read.and_then(|read| epilog(&mut scanner).map(|()| read)) {
                Ok((blocks, end)) => PartRead {
                    part: XmlPart::new(range.start, blocks, root.rdf.then_some(end), None),
                    ending: Ending::Clean,
                },
                Err(err) => failed(err, Vec::new()),
            };
        }
        // The content of the root, read after `<root>` as a scan from the start would.
        let opened = Src::opened(&format!("<{}>", self.root_name), text, start..range.end);
        let mut scanner = match Scanner::past_opening(&opened) {
            Ok(scanner) => scanner,
            Err(err) => return failed(err, Vec::new()),
        };
        let scope = Scope {
            bindings: self.namespaces.clone(),
        };
        let mut blocks = Vec::new();
        match self.children(&opened, &mut scanner, &scope, &mut blocks) {
            Ok(Some(end)) => match epilog(&mut scanner) {
                // Nothing but the epilog follows the root: the part ends the text.
                Ok(()) if last => PartRead {
                    part: XmlPart::new(range.start, blocks, Some(end), None),
                    ending: Ending::Clean,
                },
                Ok(()) => failed(error(end.end, XmlProblem::RootCut), blocks),
                Err(err) => failed(err, blocks),
            },
            Ok(None) if last => failed(root_not_closed(len), blocks),
            Ok(None) => PartRead {
                part: XmlPart::new(range.start, blocks, None, None),
                ending: Ending::Clean,
            },
            Err(err) => failed(err, blocks),
        }
    }

    /// The root element of a text whose root is a node element, from its start tag on: one block.
    fn root_element(
        &self,
        text: &Src<'_>,
        scanner: &mut Scanner<'_>,
        root: &Root,
        len: usize,
    ) -> Result<XmlBlock, XmlError> {
        let end = if self.empty {
            root.tag.end
        } else {
            let mut depth = 1usize;
            loop {
                let Some((event, range)) = scanner.next()? else {
                    return Err(root_not_closed(len));
                };
                match event {
                    Event::Start(_) => depth += 1,
                    Event::End(_) => {
                        depth -= 1;
                        if depth == 0 {
                            break range.end;
                        }
                    }
                    _ => {}
                }
            }
        };
        self.block(text, root.tag.start..end, &Scope::default())
    }

    /// Reads the blocks `scanner` finds inside the root element into `blocks`, also those before an error, and
    /// gives the end tag of the root if the scan reaches it.
    fn children(
        &self,
        text: &Src<'_>,
        scanner: &mut Scanner<'_>,
        scope: &Scope,
        blocks: &mut Vec<XmlBlock>,
    ) -> Result<Option<Range<usize>>, XmlError> {
        let mut depth = 0usize;
        let mut open = 0usize;
        while let Some((event, range)) = scanner.next()? {
            match event {
                Event::Start(_) => {
                    if depth == 0 {
                        open = range.start;
                    }
                    depth += 1;
                }
                Event::Empty(_) if depth == 0 => blocks.push(self.block(text, range, scope)?),
                Event::End(_) if depth == 0 => return Ok(Some(range)),
                Event::End(_) => {
                    depth -= 1;
                    if depth == 0 {
                        blocks.push(self.block(text, open..range.end, scope)?);
                    }
                }
                Event::Text(t) if depth == 0 && !is_space(&t) => {
                    return Err(error(range.start, XmlProblem::TextInRdf));
                }
                Event::CData(_) | Event::GeneralRef(_) if depth == 0 => {
                    return Err(error(range.start, XmlProblem::TextInRdf));
                }
                Event::DocType(_) | Event::Decl(_) => {
                    return Err(error(range.start, XmlProblem::Declaration));
                }
                _ => {}
            }
        }
        if depth > 0 {
            return Err(unclosed(open));
        }
        Ok(None)
    }

    /// The block of the element at `range`; `outer` is the namespace scope of the root element.
    fn block(
        &self,
        text: &Src<'_>,
        range: Range<usize>,
        outer: &Scope,
    ) -> Result<XmlBlock, XmlError> {
        let tag_end = tag_end(text, range.start);
        let tag = parse_tag(text, range.start..tag_end)?;
        let own;
        let scope = if tag
            .attrs
            .iter()
            .any(|a| text[a.name.clone()].starts_with("xmlns"))
        {
            let mut inner = outer.clone();
            inner.push(text, &tag.attrs, &self.entities)?;
            own = inner;
            &own
        } else {
            outer
        };
        let mut subject = None;
        let mut subject_iri = None;
        for attr in &tag.attrs {
            let (ns, local) = scope.resolve(text, attr.name.clone(), false)?;
            if ns != RDF {
                continue;
            }
            match local {
                "about" | "ID" | "nodeID" => {
                    subject = Some(attr.value.clone());
                    if local != "nodeID"
                        && let Ok(value) = unescape(&text[attr.value.clone()], &self.entities)
                    {
                        let own_base = tag
                            .attrs
                            .iter()
                            .any(|a| &text[a.name.clone()] == "xml:base");
                        subject_iri = if own_base {
                            let base =
                                scope.base(text, &tag.attrs, &self.entities, self.base.clone());
                            resolve(base.as_deref(), local, &value)
                        } else {
                            resolve_with(self.base_iri.as_ref(), local, &value)
                        }
                        .map(String::into);
                    }
                }
                _ => {}
            }
        }
        let body = &text[range.clone()];
        // An attribute `rdf:ID` or `rdf:nodeID` is qualified; one parse serves both.
        let element = if body.contains(":ID") || body.contains(":nodeID") {
            Some(parse_element(text, range.clone())?)
        } else {
            None
        };
        let node_ids = match &element {
            Some(element) if body.contains(":nodeID") => {
                let mut ids = Vec::new();
                element.node_ids(text, &self.entities, &mut ids);
                ids.sort();
                ids.dedup();
                ids.into_iter().map(String::into_boxed_str).collect()
            }
            _ => Box::default(),
        };
        let ids = match &element {
            Some(element) => {
                let mut ids = Vec::new();
                element.rdf_ids(text, &self.entities, outer, self.base.clone(), &mut ids);
                ids.into_iter()
                    .map(|(iri, range)| (iri.into_boxed_str(), range))
                    .collect()
            }
            None => Box::default(),
        };
        Ok(XmlBlock {
            range,
            subject,
            subject_iri,
            node_ids,
            ids,
        })
    }
}

impl XmlIndex {
    /// The values of the `rdf:ID`s that repeat an earlier one.
    pub(crate) fn repeated_ids(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        self.repeated.iter().map(|(_, value)| value.clone())
    }

    /// The blocks with an `rdf:ID` that repeats an earlier one; they do not evaluate.
    pub(crate) fn blocks_with_repeated_ids(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self.repeated.iter().map(|(b, _)| *b).collect();
        out.dedup();
        out
    }

    /// `blocks` and every block that shares an `rdf:nodeID` with one of them, transitively, sorted.
    pub(crate) fn node_id_closure(&self, blocks: &[usize]) -> Vec<usize> {
        let mut out: HashSet<usize> = blocks.iter().copied().collect();
        let mut ids: HashSet<&str> = HashSet::new();
        let mut todo: Vec<usize> = blocks.to_vec();
        while let Some(b) = todo.pop() {
            let Some(block) = self.blocks().get(b) else {
                continue;
            };
            let fresh: Vec<&str> = block
                .node_ids()
                .iter()
                .map(|id| &**id)
                .filter(|id| ids.insert(id))
                .collect();
            if fresh.is_empty() {
                continue;
            }
            for (other, block) in self.blocks().iter().enumerate() {
                if !out.contains(&other) && block.node_ids().iter().any(|id| fresh.contains(&&**id))
                {
                    out.insert(other);
                    todo.push(other);
                }
            }
        }
        let mut out: Vec<usize> = out.into_iter().collect();
        out.sort_unstable();
        out
    }
}

/// The root element of a well-formed XML document with the entities of its internal DTD subset: for small
/// documents read as a whole (catalogs).
pub(crate) fn document_element(
    text: &Src<'_>,
) -> Result<(Element, HashMap<String, String>), XmlError> {
    let start = if text.starts_with(BOM) { BOM.len() } else { 0 };
    let mut scanner = Scanner::new(text, start..text.len());
    let mut entities = HashMap::new();
    let root = loop {
        let Some((event, range)) = scanner.next()? else {
            return Err(error(text.len(), XmlProblem::NoRoot));
        };
        match event {
            Event::DocType(doctype) => entities = dtd_entities(&String::from_utf8_lossy(&doctype)),
            Event::Start(_) | Event::Empty(_) => break range.start,
            Event::Text(t) if is_space(&t) => {}
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
            _ => return Err(error(range.start, XmlProblem::BeforeRoot)),
        }
    };
    let element = parse_element(text, root..text.len())?;
    let mut rest = Scanner::new(text, element.range.end..text.len());
    epilog(&mut rest)?;
    Ok((element, entities))
}

/// Reads to the end of the document: only comments, processing instructions and white space may follow the root.
fn epilog(scanner: &mut Scanner<'_>) -> Result<(), XmlError> {
    while let Some((event, range)) = scanner.next()? {
        match event {
            Event::Comment(_) | Event::PI(_) => {}
            Event::Text(t) if is_space(&t) => {}
            _ => return Err(error(range.start, XmlProblem::AfterRoot)),
        }
    }
    Ok(())
}

/// Whether `value` may stand in `xml:lang`: a language tag, or empty to drop the inherited one.
fn is_xml_lang(value: &str) -> bool {
    value.is_empty() || model::annotation::is_language_tag(value)
}

fn error(offset: usize, problem: XmlProblem) -> XmlError {
    XmlError {
        offset,
        problem,
        open: false,
    }
}

/// The indentation of the first line after `from` in `text` that starts with an element's start tag, within the
/// first lines after it.
fn first_indent(text: &Src<'_>, from: usize) -> Option<usize> {
    let rest = &text[from..text.len().min(from + 64 * 1024)];
    rest.split('\n').skip(1).find_map(|line| {
        let tag = line.trim_start_matches([' ', '\t']);
        let mut chars = tag.chars();
        (chars.next() == Some('<')
            && chars
                .next()
                .is_some_and(|c| c.is_alphabetic() || c == '_' || c == ':'))
        .then(|| line.len() - tag.len())
    })
}

/// The error of a text whose root element is not closed where it ends, at `len`.
fn root_not_closed(len: usize) -> XmlError {
    error(len, XmlProblem::RootNotClosed)
}

/// The error of an element open where the input ends, which more text may close.
fn unclosed(offset: usize) -> XmlError {
    XmlError {
        open: true,
        ..error(offset, XmlProblem::NotClosed)
    }
}

fn is_space(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
}

/// The end of the tag that starts at `start` (after its `>`), outside quoted attribute values.
fn tag_end(text: &Src<'_>, start: usize) -> usize {
    let base = text.start();
    let bytes = text[base..text.len()].as_bytes();
    let mut quote = None;
    for (i, &b) in bytes.iter().enumerate().skip(start - base) {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return base + i + 1,
            None => {}
        }
    }
    text.len()
}

/// A parsed start tag.
pub(crate) struct Tag {
    /// The qualified name.
    pub(crate) name: Range<usize>,
    /// The attributes.
    pub(crate) attrs: Vec<Attr>,
}

/// Parses the start tag (or empty-element tag) at `range`.
pub(crate) fn parse_tag(text: &Src<'_>, range: Range<usize>) -> Result<Tag, XmlError> {
    let base = range.start;
    let bytes = text[range.clone()].as_bytes();
    let mut end = range.end;
    if bytes.get(end - 1 - base) == Some(&b'>') {
        end -= 1;
    }
    if end > range.start && bytes[end - 1 - base] == b'/' {
        end -= 1;
    }
    let mut at = range.start + 1;
    let name_start = at;
    while at < end && !is_xml_space(bytes[at - base]) {
        at += 1;
    }
    let name = name_start..at;
    let mut attrs: Vec<Attr> = Vec::new();
    loop {
        while at < end && is_xml_space(bytes[at - base]) {
            at += 1;
        }
        if at >= end {
            break;
        }
        let start = at;
        while at < end && !is_xml_space(bytes[at - base]) && bytes[at - base] != b'=' {
            at += 1;
        }
        let attr_name = start..at;
        while at < end && is_xml_space(bytes[at - base]) {
            at += 1;
        }
        if at >= end || bytes[at - base] != b'=' {
            return Err(error(start, XmlProblem::NoValue));
        }
        at += 1;
        while at < end && is_xml_space(bytes[at - base]) {
            at += 1;
        }
        let quote = bytes
            .get(at - base)
            .copied()
            .filter(|q| *q == b'"' || *q == b'\'');
        let Some(quote) = quote.filter(|_| at < end) else {
            return Err(error(at, XmlProblem::NoQuotes));
        };
        let value_start = at + 1;
        let Some(len) = text[value_start..end].find(quote as char) else {
            return Err(error(at, XmlProblem::ValueNotClosed));
        };
        let value = value_start..value_start + len;
        if text[value.clone()].contains('<') {
            return Err(error(value.start, XmlProblem::LessThan));
        }
        at = value.end + 1;
        if attrs
            .iter()
            .any(|a| text[a.name.clone()] == text[attr_name.clone()])
        {
            return Err(error(start, XmlProblem::DuplicateAttribute));
        }
        attrs.push(Attr {
            range: start..at,
            name: attr_name,
            value,
        });
    }
    Ok(Tag { name, attrs })
}

fn is_xml_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

/// Namespace bindings in scope, innermost last.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    /// `(prefix, namespace)`; `""` is the default namespace.
    pub(crate) bindings: Vec<(String, String)>,
}

/// What an element takes from the elements around it: the namespaces in scope, the base IRI and the language.
/// Reading and writing RDF/XML enter elements through it alike, so that new text means there what it is read as.
#[derive(Clone, Debug, Default)]
pub(crate) struct XmlContext {
    pub(crate) scope: Scope,
    pub(crate) base: Option<oxiri::Iri<String>>,
    /// Never empty: `xml:lang=""` takes the language away.
    pub(crate) lang: Option<String>,
}

/// What [`XmlContext::enter`] changed, for [`XmlContext::leave`].
pub(crate) struct Saved {
    bindings: usize,
    base: Option<Option<oxiri::Iri<String>>>,
    lang: Option<Option<String>>,
}

impl XmlContext {
    /// The context of the children of the root element.
    pub(crate) fn of_root(index: &XmlIndex) -> XmlContext {
        XmlContext {
            scope: Scope {
                bindings: index.namespaces.clone(),
            },
            base: index.base_iri.clone(),
            lang: index.lang.clone().filter(|lang| !lang.is_empty()),
        }
    }

    /// Takes the namespace declarations, `xml:base` and `xml:lang` among `attrs` into the context; `None` if one
    /// does not resolve, with the context as it was.
    pub(crate) fn enter(
        &mut self,
        text: &Src<'_>,
        attrs: &[Attr],
        entities: &HashMap<String, String>,
    ) -> Option<Saved> {
        let mut saved = Saved {
            bindings: self.scope.bindings.len(),
            base: None,
            lang: None,
        };
        if attrs
            .iter()
            .any(|a| text[a.name.clone()].starts_with("xmlns"))
            && self.scope.push(text, attrs, entities).is_err()
        {
            self.leave(saved);
            return None;
        }
        for attr in attrs {
            let name = &text[attr.name.clone()];
            if name != "xml:base" && name != "xml:lang" {
                continue;
            }
            let Ok(value) = unescape(&text[attr.value.clone()], entities) else {
                self.leave(saved);
                return None;
            };
            if name == "xml:base" {
                let base = match &self.base {
                    Some(base) => base.resolve(&value).ok(),
                    None => oxiri::Iri::parse(value).ok(),
                };
                let Some(base) = base else {
                    self.leave(saved);
                    return None;
                };
                let outer = self.base.replace(base);
                saved.base.get_or_insert(outer);
            } else {
                if !is_xml_lang(&value) {
                    self.leave(saved);
                    return None;
                }
                let lang = Some(value).filter(|lang| !lang.is_empty());
                let outer = std::mem::replace(&mut self.lang, lang);
                saved.lang.get_or_insert(outer);
            }
        }
        Some(saved)
    }

    /// Undoes what [`XmlContext::enter`] took in.
    pub(crate) fn leave(&mut self, saved: Saved) {
        self.scope.bindings.truncate(saved.bindings);
        if let Some(base) = saved.base {
            self.base = base;
        }
        if let Some(lang) = saved.lang {
            self.lang = lang;
        }
    }

    /// `reference` resolved against the base IRI.
    pub(crate) fn resolve(&self, reference: &str) -> Option<String> {
        match &self.base {
            Some(base) => base.resolve(reference).ok().map(|iri| iri.into_inner()),
            None => oxiri::Iri::parse(reference.to_owned())
                .ok()
                .map(|iri| iri.into_inner()),
        }
    }
}

impl Scope {
    /// Adds the namespace declarations among `attrs`.
    pub(crate) fn push(
        &mut self,
        text: &Src<'_>,
        attrs: &[Attr],
        entities: &HashMap<String, String>,
    ) -> Result<(), XmlError> {
        for attr in attrs {
            let name = &text[attr.name.clone()];
            let prefix = match name.strip_prefix("xmlns") {
                Some("") => "",
                Some(rest) => match rest.strip_prefix(':') {
                    Some(prefix) => prefix,
                    None => continue,
                },
                None => continue,
            };
            let namespace = unescape(&text[attr.value.clone()], entities)
                .map_err(|problem| error(attr.value.start, problem))?;
            self.bindings.push((prefix.to_owned(), namespace));
        }
        Ok(())
    }

    /// The namespace of `prefix`, if bound.
    pub(crate) fn namespace(&self, prefix: &str) -> Option<&str> {
        self.bindings
            .iter()
            .rev()
            .find(|(p, _)| p == prefix)
            .map(|(_, ns)| ns.as_str())
    }

    /// Resolves the qualified `name` in `text`, using its start for a namespace error. Unprefixed element names
    /// are in the default namespace and unprefixed attribute names in none.
    pub(crate) fn resolve<'q>(
        &self,
        text: &'q Src<'_>,
        name: Range<usize>,
        element: bool,
    ) -> Result<(String, &'q str), XmlError> {
        let start = name.start;
        let qname = &text[name];
        match qname.split_once(':') {
            Some(("xml", local)) => Ok((XML.to_owned(), local)),
            Some(("xmlns", local)) => Ok((XMLNS.to_owned(), local)),
            Some((prefix, local)) => match self.namespace(prefix) {
                Some(ns) => Ok((ns.to_owned(), local)),
                None => Err(error(
                    start,
                    XmlProblem::UndeclaredPrefix(prefix.to_owned()),
                )),
            },
            None if element => Ok((self.namespace("").unwrap_or_default().to_owned(), qname)),
            None => Ok((String::new(), qname)),
        }
    }

    /// The base IRI after the `xml:base` among `attrs`, given the base `outer` around them.
    fn base(
        &self,
        text: &Src<'_>,
        attrs: &[Attr],
        entities: &HashMap<String, String>,
        outer: Option<String>,
    ) -> Option<String> {
        for attr in attrs {
            if &text[attr.name.clone()] == "xml:base"
                && let Ok(value) = unescape(&text[attr.value.clone()], entities)
            {
                return match &outer {
                    Some(outer) => oxiri::Iri::parse(outer.as_str())
                        .ok()
                        .and_then(|base| base.resolve(&value).ok())
                        .map(|iri| iri.into_inner()),
                    None => oxiri::Iri::parse(value).ok().map(|iri| iri.into_inner()),
                };
            }
        }
        outer
    }
}

/// The IRI of `rdf:about` (an IRI reference) or `rdf:ID` (a fragment) with the value `value` against `base`.
pub(crate) fn resolve(base: Option<&str>, attribute: &str, value: &str) -> Option<String> {
    let reference = if attribute == "ID" {
        format!("#{value}")
    } else {
        value.to_owned()
    };
    match base {
        Some(base) => oxiri::Iri::parse(base)
            .ok()?
            .resolve(&reference)
            .ok()
            .map(|iri| iri.into_inner()),
        None => oxiri::Iri::parse(reference)
            .ok()
            .map(|iri| iri.into_inner()),
    }
}

/// Like [`resolve`], with the base parsed.
pub(crate) fn resolve_with(
    base: Option<&oxiri::Iri<String>>,
    attribute: &str,
    value: &str,
) -> Option<String> {
    match (base, attribute) {
        (Some(base), "ID") => base
            .resolve(&format!("#{value}"))
            .ok()
            .map(|iri| iri.into_inner()),
        (Some(base), _) => base.resolve(value).ok().map(|iri| iri.into_inner()),
        (None, _) => resolve(None, attribute, value),
    }
}

/// The values of the `rdf:ID`s in `parts` that repeat an earlier one, with the index of their block (`starts` holds
/// the index of the first block of each part): RDF/XML allows each IRI once.
fn repeated_ids(parts: &[PlacedPart], starts: &[usize]) -> Vec<(usize, Range<usize>)> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    for (part, start) in parts.iter().zip(starts) {
        for &b in &part.part.with_ids {
            let Some(block) = part.block(b) else {
                continue;
            };
            for (iri, value) in block.ids() {
                if !seen.insert(iri) {
                    out.push((start + b, value));
                }
            }
        }
    }
    out
}

/// Whether XML allows `c` in a document (production `Char`).
pub(crate) fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

/// The attribute value `raw` as XML reads it: line ends normalized, then tabs and line breaks as spaces, also in the
/// text of entity references, and then the references resolved: the predefined entities, `entities`, `&#…;`; a
/// character reference stays the character it names. An error if a reference is unknown or the result has a
/// character XML does not allow.
pub(crate) fn unescape(
    raw: &str,
    entities: &HashMap<String, String>,
) -> Result<String, XmlProblem> {
    read_value(raw, entities, true)
}

/// The character data `raw` as XML reads it: every line end (`\r\n`, `\r`) as `\n`, and the references resolved as
/// in [`unescape`].
pub(crate) fn char_data(
    raw: &str,
    entities: &HashMap<String, String>,
) -> Result<String, XmlProblem> {
    read_value(raw, entities, false)
}

/// `raw` with every line end (`\r\n`, `\r`) as `\n`, as XML reads a document.
pub(crate) fn normalize_line_ends(raw: &str) -> Cow<'_, str> {
    if raw.contains('\r') {
        Cow::Owned(raw.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(raw)
    }
}

fn read_value(
    raw: &str,
    entities: &HashMap<String, String>,
    attribute: bool,
) -> Result<String, XmlProblem> {
    let out = resolve_references(&normalize_line_ends(raw), entities, attribute)?;
    match out.chars().find(|c| !is_xml_char(*c)) {
        Some(c) => Err(XmlProblem::Character(c)),
        None => Ok(out),
    }
}

/// `raw` with its references resolved; for an `attribute` value, tabs and line breaks of `raw` and of entity texts as
/// spaces.
fn resolve_references(
    raw: &str,
    entities: &HashMap<String, String>,
    attribute: bool,
) -> Result<String, XmlProblem> {
    let push = |out: &mut String, text: &str| {
        if attribute && text.contains(['\t', '\n', '\r']) {
            out.extend(text.chars().map(|c| match c {
                '\t' | '\n' | '\r' => ' ',
                c => c,
            }));
        } else {
            out.push_str(text);
        }
    };
    if !raw.contains('&') {
        let mut out = String::with_capacity(raw.len());
        push(&mut out, raw);
        return Ok(out);
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        push(&mut out, &rest[..at]);
        let after = &rest[at + 1..];
        let Some(end) = after.find(';') else {
            return Err(XmlProblem::Ampersand);
        };
        let name = &after[..end];
        match name {
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "amp" => out.push('&'),
            "apos" => out.push('\''),
            "quot" => out.push('"'),
            _ => {
                if let Some(code) = name.strip_prefix('#') {
                    match referenced_character(code) {
                        Some(c) => out.push(c),
                        None => return Err(XmlProblem::CharacterReference(name.to_owned())),
                    }
                } else {
                    match entities.get(name) {
                        Some(value) => push(&mut out, value),
                        None => return Err(XmlProblem::Entity(name.to_owned())),
                    }
                }
            }
        }
        rest = &after[end + 1..];
    }
    push(&mut out, rest);
    Ok(out)
}

/// The general entities `<!ENTITY name "value">` of a DTD internal subset, with the references in their values
/// expanded. An entity reference in a value is expanded where the entity is used, so it may name an entity declared
/// later; the first declaration of a name is binding. An entity that refers to itself, to an undeclared entity, or
/// whose expansion is longer than [`MAX_ENTITY_SIZE`], chains deeper than [`MAX_ENTITY_DEPTH`] or brings all
/// expansions over [`MAX_ENTITIES_SIZE`] is left out, so using it is an error.
pub(crate) fn dtd_entities(doctype: &str) -> HashMap<String, String> {
    let declared = declared_entities(&normalize_line_ends(doctype));
    let position: HashMap<&str, usize> = declared
        .iter()
        .enumerate()
        .map(|(i, (name, _))| (name.as_str(), i))
        .collect();
    // Each entity is expanded once all it refers to is: in dependency order, without recursion, and among the
    // ready ones in declaration order, so that the limits always leave out the same entities.
    let mut waiting: HashMap<&str, usize> = HashMap::new();
    let mut dependents: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut ready: BTreeSet<usize> = BTreeSet::new();
    for (i, (name, value)) in declared.iter().enumerate() {
        let mut references: Vec<&str> = entity_references(value)
            .filter(|r| !is_predefined_entity(r))
            .collect();
        references.sort_unstable();
        references.dedup();
        for reference in &references {
            dependents.entry(reference).or_default().push(name);
        }
        if references.is_empty() {
            ready.insert(i);
        }
        waiting.insert(name, references.len());
    }
    let mut expanded: HashMap<String, String> = HashMap::new();
    let mut depth: HashMap<&str, usize> = HashMap::new();
    let mut total = 0;
    while let Some(i) = ready.pop_first() {
        let (name, value) = &declared[i];
        let name = name.as_str();
        let references: Vec<&str> = entity_references(value)
            .filter(|r| !is_predefined_entity(r))
            .collect();
        // The size is known before the text is built: the value plus what each reference stands for.
        let all_known = references.iter().all(|r| expanded.contains_key(*r));
        let size = value.len()
            + references
                .iter()
                .map(|r| expanded.get(*r).map_or(0, String::len))
                .sum::<usize>();
        let own_depth = 1 + references
            .iter()
            .map(|r| depth.get(r).copied().unwrap_or(0))
            .max()
            .unwrap_or(0);
        if all_known
            && size <= MAX_ENTITY_SIZE
            && total + size <= MAX_ENTITIES_SIZE
            && own_depth <= MAX_ENTITY_DEPTH
            && let Ok(text) = resolve_references(value, &expanded, false)
        {
            total += text.len();
            expanded.insert(name.to_owned(), text);
            depth.insert(name, own_depth);
        }
        // Dependents of an entity left out are left out too: they wait on it no more, but miss it.
        for dependent in dependents.get(name).into_iter().flatten() {
            if let Some(count) = waiting.get_mut(dependent) {
                *count -= 1;
                if *count == 0
                    && let Some(&j) = position.get(dependent)
                {
                    ready.insert(j);
                }
            }
        }
    }
    expanded
}

/// The longest replacement text of an entity.
const MAX_ENTITY_SIZE: usize = 1024 * 1024;
/// The longest replacement texts of all entities of a DTD together, against exponential expansion.
const MAX_ENTITIES_SIZE: usize = 16 * 1024 * 1024;
/// The longest chain of entities referring to each other.
const MAX_ENTITY_DEPTH: usize = 64;

fn is_predefined_entity(name: &str) -> bool {
    matches!(name, "lt" | "gt" | "amp" | "apos" | "quot")
}

/// The names of the entity references (`&name;`, not character references) in `value`.
fn entity_references(value: &str) -> impl Iterator<Item = &str> {
    value.split('&').skip(1).filter_map(|after| {
        let name = &after[..after.find(';')?];
        (!name.starts_with('#')).then_some(name)
    })
}

/// The character of the reference `&#code;` (`code` decimal or `x` and hexadecimal).
fn referenced_character(code: &str) -> Option<char> {
    let number = match code.strip_prefix('x') {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => code.parse::<u32>(),
    };
    number.ok().and_then(char::from_u32)
}

/// `raw` with its character references resolved; entity references are bypassed, as in an entity value. A reference
/// to no character stays as written, so using the entity fails.
fn resolve_character_references(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find("&#") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let resolved = after
            .find(';')
            .and_then(|end| Some((referenced_character(&after[..end])?, end)));
        match resolved {
            Some((c, end)) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str("&#");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The declared general entities in order, the first declaration of each name, with the character references in
/// their values resolved and their entity references kept. What a comment or processing instruction holds declares
/// nothing.
fn declared_entities(doctype: &str) -> Vec<(String, String)> {
    let mut entities: Vec<(String, String)> = Vec::new();
    let mut names: HashSet<String> = HashSet::new();
    let mut rest = doctype;
    while let Some(start) = rest
        .find("<!ENTITY")
        .into_iter()
        .chain(rest.find("<!--"))
        .chain(rest.find("<?"))
        .min()
    {
        rest = &rest[start..];
        let skipped = [("<!--", "-->"), ("<?", "?>")]
            .into_iter()
            .find_map(|(open, close)| Some((rest.strip_prefix(open)?, close)));
        if let Some((inside, close)) = skipped {
            let Some((_, after)) = inside.split_once(close) else {
                break;
            };
            rest = after;
            continue;
        }
        rest = &rest["<!ENTITY".len()..];
        let declaration = rest.trim_start();
        // Parameter entities (`<!ENTITY % name …>`) never appear in attribute values or content.
        let parameter = declaration.strip_prefix('%');
        let declaration = parameter.map_or(declaration, str::trim_start);
        let name_end = declaration
            .find(|c: char| c.is_whitespace())
            .unwrap_or(declaration.len());
        let (name, after) = declaration.split_at(name_end);
        let after = after.trim_start();
        let Some(quote) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            continue;
        };
        if let Some(end) = after[1..].find(quote) {
            let raw = &after[1..1 + end];
            rest = &after[1 + end + 1..];
            if parameter.is_none() && names.insert(name.to_owned()) {
                entities.push((name.to_owned(), resolve_character_references(raw)));
            }
        }
    }
    entities
}

/// An element with its byte ranges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Element {
    /// From `<` of the start tag to `>` of the end tag.
    pub(crate) range: Range<usize>,
    /// The start tag (or empty-element tag).
    pub(crate) tag: Range<usize>,
    /// The qualified name.
    pub(crate) name: Range<usize>,
    /// The attributes.
    pub(crate) attrs: Vec<Attr>,
    /// The end tag; `None` for an empty-element tag.
    pub(crate) end_tag: Option<Range<usize>>,
    /// The content in order.
    pub(crate) items: Vec<Item>,
}

/// One piece of the content of an element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    /// A child element.
    Element(Element),
    /// Character data, not unescaped.
    Text(Range<usize>),
    /// The content of a CDATA section.
    CData(Range<usize>),
    /// A comment or processing instruction.
    Other(Range<usize>),
}

impl Element {
    /// The child elements.
    pub(crate) fn children(&self) -> impl Iterator<Item = &Element> {
        self.items.iter().filter_map(|item| match item {
            Item::Element(e) => Some(e),
            _ => None,
        })
    }

    /// Whether the element holds character data other than white space.
    pub(crate) fn has_text(&self, text: &Src<'_>) -> bool {
        self.items.iter().any(|item| match item {
            Item::Text(r) => !is_space(text[r.clone()].as_bytes()),
            Item::CData(_) => true,
            _ => false,
        })
    }

    /// The character data of the element, unescaped.
    pub(crate) fn text_value(
        &self,
        text: &Src<'_>,
        entities: &HashMap<String, String>,
    ) -> Result<String, XmlProblem> {
        let mut out = String::new();
        for item in &self.items {
            match item {
                Item::Text(r) => out.push_str(&char_data(&text[r.clone()], entities)?),
                Item::CData(r) => out.push_str(&normalize_line_ends(&text[r.clone()])),
                _ => {}
            }
        }
        Ok(out)
    }

    /// The `rdf:ID`s of this element and the elements in it, resolved against the base in scope; `outer` and `base`
    /// are the namespaces and the base around it. The content of an XML literal holds none.
    fn rdf_ids(
        &self,
        text: &Src<'_>,
        entities: &HashMap<String, String>,
        outer: &Scope,
        base: Option<String>,
        out: &mut Vec<(String, Range<usize>)>,
    ) {
        let mut scope = outer.clone();
        if scope.push(text, &self.attrs, entities).is_err() {
            return;
        }
        let base = scope.base(text, &self.attrs, entities, base);
        let mut literal = false;
        for attr in &self.attrs {
            let Ok((namespace, local)) = scope.resolve(text, attr.name.clone(), false) else {
                continue;
            };
            if namespace != RDF {
                continue;
            }
            let Ok(value) = unescape(&text[attr.value.clone()], entities) else {
                continue;
            };
            match local {
                "ID" => {
                    if let Some(iri) = resolve(base.as_deref(), "ID", &value) {
                        out.push((iri, attr.value.clone()));
                    }
                }
                // Any parse type but these two makes the content a literal.
                "parseType" => literal = !matches!(value.as_str(), "Resource" | "Collection"),
                _ => {}
            }
        }
        if !literal {
            for child in self.children() {
                child.rdf_ids(text, entities, &scope, base.clone(), out);
            }
        }
    }

    fn node_ids(&self, text: &Src<'_>, entities: &HashMap<String, String>, out: &mut Vec<String>) {
        for attr in &self.attrs {
            let name = &text[attr.name.clone()];
            if name.ends_with(":nodeID")
                && let Ok(value) = unescape(&text[attr.value.clone()], entities)
            {
                out.push(value);
            }
        }
        for child in self.children() {
            child.node_ids(text, entities, out);
        }
    }
}

/// Parses the element at `range` of `text`.
pub(crate) fn parse_element(text: &Src<'_>, range: Range<usize>) -> Result<Element, XmlError> {
    let mut scanner = Scanner::new(text, range.clone());
    let mut stack: Vec<Element> = Vec::new();
    while let Some((event, at)) = scanner.next()? {
        match event {
            Event::Start(_) | Event::Empty(_) => {
                let tag = parse_tag(text, at.clone())?;
                let element = Element {
                    range: at.clone(),
                    tag: at.clone(),
                    name: tag.name,
                    attrs: tag.attrs,
                    end_tag: None,
                    items: Vec::new(),
                };
                if matches!(event, Event::Start(_)) {
                    stack.push(element);
                } else {
                    match stack.last_mut() {
                        Some(parent) => parent.items.push(Item::Element(element)),
                        None => return Ok(element),
                    }
                }
            }
            Event::End(_) => {
                let Some(mut element) = stack.pop() else {
                    return Err(error(at.start, XmlProblem::EndTag));
                };
                element.range = element.tag.start..at.end;
                element.end_tag = Some(at);
                match stack.last_mut() {
                    Some(parent) => parent.items.push(Item::Element(element)),
                    None => return Ok(element),
                }
            }
            // A reference is character data like the text around it, which quick-xml reports apart.
            Event::Text(_) | Event::GeneralRef(_) => {
                if let Some(parent) = stack.last_mut() {
                    parent.items.push(Item::Text(at));
                }
            }
            Event::CData(_) => {
                if let Some(parent) = stack.last_mut() {
                    parent.items.push(Item::CData(
                        at.start + "<![CDATA[".len()..at.end - "]]>".len(),
                    ));
                }
            }
            Event::Comment(_) | Event::PI(_) => {
                if let Some(parent) = stack.last_mut() {
                    parent.items.push(Item::Other(at));
                }
            }
            Event::Decl(_) | Event::DocType(_) => {
                return Err(error(at.start, XmlProblem::Declaration));
            }
            Event::Eof => break,
        }
    }
    Err(error(range.end, XmlProblem::NotClosed))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "\u{feff}<?xml version=\"1.0\"?>\n<!DOCTYPE rdf:RDF [\n  <!ENTITY ex \"http://e/x#\" >\n]>\n\
        <rdf:RDF xmlns=\"http://e/x#\" xml:base=\"http://e/x\"\n     \
        xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:owl='http://www.w3.org/2002/07/owl#'>\n\
        <owl:Class rdf:about=\"&ex;A\"/>\n    <!-- c -->\n    <owl:Class rdf:ID=\"B\">\n        \
        <rdf:type rdf:nodeID=\"n1\"/>\n    </owl:Class>\n</rdf:RDF>\n<!-- end -->\n";

    /// The context after entering the start tag `tag` from `ctx`, and what entering returned.
    fn entered(ctx: &mut XmlContext, tag: &str) -> Option<Saved> {
        let text = format!("{tag}</e>");
        let src = Src::whole(&text);
        let element = parse_element(&src, 0..text.len()).unwrap();
        ctx.enter(&src, &element.attrs, &HashMap::new())
    }

    #[test]
    fn a_commented_entity_declares_nothing() {
        let old = "<!ENTITY ex \"http://old/\">";
        let new = "<!ENTITY ex \"http://new/\">";
        let expected = vec![("ex".to_owned(), "http://new/".to_owned())];
        for doctype in [
            format!("<!DOCTYPE r [<!-- {old} --> {new}]>"),
            format!("<!DOCTYPE r [{new} <!-- {old} -->]>"),
            format!("<!DOCTYPE r [<?p {old} ?> {new}]>"),
            // In a value, neither starts a comment nor an instruction.
            format!("<!DOCTYPE r [<!ENTITY % c \"<!--\"> {new}]>"),
        ] {
            assert_eq!(declared_entities(&doctype), expected, "{doctype}");
        }
    }

    /// The context as comparable values.
    fn state(ctx: &XmlContext) -> (Vec<(String, String)>, Option<String>, Option<String>) {
        (
            ctx.scope.bindings.clone(),
            ctx.base.as_ref().map(|b| b.as_str().to_owned()),
            ctx.lang.clone(),
        )
    }

    fn outer() -> XmlContext {
        XmlContext {
            scope: Scope {
                bindings: vec![("p".to_owned(), "http://e/p#".to_owned())],
            },
            base: oxiri::Iri::parse("http://e/o".to_owned()).ok(),
            lang: Some("en".to_owned()),
        }
    }

    #[test]
    fn context_enters_and_leaves_an_element() {
        let mut ctx = outer();
        let before = state(&ctx);
        let saved = entered(
            &mut ctx,
            "<e xmlns:p=\"http://e/q#\" xml:base=\"sub/\" xml:lang=\"\">",
        )
        .unwrap();
        assert_eq!(ctx.scope.namespace("p"), Some("http://e/q#"));
        assert_eq!(ctx.base.as_ref().map(|b| b.as_str()), Some("http://e/sub/"));
        assert_eq!(ctx.lang, None);
        ctx.leave(saved);
        assert_eq!(state(&ctx), before);
    }

    #[test]
    fn failed_enter_leaves_the_context_as_it_was() {
        for tag in [
            "<e xml:lang=\"de\" xml:base=\"http://[\">",
            "<e xml:base=\"http://a/\" xml:lang=\"&undefined;\">",
            "<e xmlns:q=\"&undefined;\" xml:lang=\"de\">",
        ] {
            let mut ctx = outer();
            let before = state(&ctx);
            assert!(entered(&mut ctx, tag).is_none(), "{tag}");
            assert_eq!(state(&ctx), before, "{tag}");
        }
    }

    #[test]
    fn undeclared_prefix_is_reported_at_the_name() {
        for text in [
            "<?xml version='1.0'?>\n<bad:RDF/>",
            "<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>\n  \
             <rdf:Description bad:about='http://e/a'/>\n</rdf:RDF>",
        ] {
            let err = XmlIndex::new(text).error.unwrap();
            assert_eq!(err.offset, text.find("bad:").unwrap());
            assert_eq!(err.problem, XmlProblem::UndeclaredPrefix("bad".to_owned()));
        }
    }

    #[test]
    fn invalid_root_language_tag_is_reported_at_its_value() {
        let root = |lang: &str| {
            format!(
                "<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#' xml:lang='{lang}'>\n</rdf:RDF>"
            )
        };
        let text = root("p.t");
        let err = XmlIndex::new(&text).error.unwrap();
        assert_eq!(err.offset, text.find("p.t").unwrap());
        assert_eq!(err.problem, XmlProblem::Language("p.t".to_owned()));
        for lang in ["", "pt", "de-CH-1996"] {
            let index = XmlIndex::new(&root(lang));
            assert_eq!(index.error, None, "{lang}");
            assert_eq!(index.lang.as_deref(), Some(lang));
        }
    }

    #[test]
    fn index_finds_root_and_blocks() {
        let index = XmlIndex::new(DOC);
        assert_eq!(index.error, None);
        let root = index.root.as_ref().unwrap();
        assert!(root.rdf);
        assert_eq!(&DOC[root.name.clone()], "rdf:RDF");
        assert_eq!(index.base.as_deref(), Some("http://e/x"));
        assert_eq!(
            index.namespaces[0],
            (String::new(), "http://e/x#".to_owned())
        );
        let blocks = index.blocks();
        assert_eq!(blocks.len(), 2);
        let at = |i| {
            blocks
                .get(i)
                .unwrap_or_else(|| panic!("no node element {i}"))
        };
        assert_eq!(&DOC[at(0).range()], "<owl:Class rdf:about=\"&ex;A\"/>");
        assert_eq!(at(0).subject_iri(), Some("http://e/x#A"));
        assert_eq!(at(1).subject_iri(), Some("http://e/x#B"));
        assert_eq!(at(1).node_ids(), &["n1".into()]);
        assert_eq!(&DOC[index.end.clone().unwrap()], "</rdf:RDF>");
    }

    #[test]
    fn ill_formed_xml_has_an_error() {
        for text in [
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><a></b></rdf:RDF>",
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><a>",
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">x<a/></rdf:RDF>",
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><a b=c/></rdf:RDF>",
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"/><b/>",
            "",
        ] {
            assert!(XmlIndex::new(text).error.is_some(), "{text}");
        }
    }

    #[test]
    fn edited_text_reads_like_a_fresh_one() {
        crate::segments::set_segmenting(0, 1);
        let tree = crate::parse(crate::SyntaxLanguage::RdfXml, DOC).unwrap();
        let at = DOC.find("    <!-- c -->").unwrap();
        let insert = "    <owl:Class rdf:about=\"#C\"/>\n";
        let mut text = DOC.to_owned();
        text.insert_str(at, insert);
        let tree = tree.edited(at..at, insert).unwrap();
        let edited = tree.xml().unwrap();
        let fresh = XmlIndex::new(&text);
        assert_eq!(
            edited.blocks().iter().collect::<Vec<_>>(),
            fresh.blocks().iter().collect::<Vec<_>>()
        );
        assert_eq!(edited.end, fresh.end);
        assert_eq!(edited.blocks().len(), 3);
        // Breaking the nesting is the error of the text.
        let at = text.find("</owl:Class>").unwrap();
        let broken = tree.edited(at..at + 2, "<").unwrap();
        assert!(broken.xml().unwrap().error.is_some());
        crate::segments::set_segmenting(crate::segments::MIN, crate::segments::EVERY);
    }

    #[test]
    fn element_tree_has_ranges() {
        let text = "<a x='1' y=\"&amp;\">t<b/><!-- c --><![CDATA[<d>]]></a>";
        let src = Src::whole(text);
        let e = parse_element(&src, 0..text.len()).unwrap();
        assert_eq!(&text[e.name.clone()], "a");
        assert_eq!(e.attrs.len(), 2);
        assert_eq!(&text[e.attrs[1].value.clone()], "&amp;");
        assert_eq!(e.children().count(), 1);
        assert_eq!(e.text_value(&src, &HashMap::new()).unwrap(), "t<d>");
        assert_eq!(&text[e.end_tag.clone().unwrap()], "</a>");
    }

    #[test]
    fn entities_expand_on_use_in_any_order() {
        let entities = dtd_entities(
            "<!ENTITY a \"&b;-&amp;-&#38;#38;\"><!ENTITY b \"B\"><!ENTITY a \"second\">\
             <!ENTITY self \"&self;\"><!ENTITY x \"&y;\"><!ENTITY y \"&x;\"><!ENTITY u \"&undeclared;\">",
        );
        assert_eq!(entities.get("a").map(String::as_str), Some("B-&-&"));
        for unknown in ["self", "x", "y", "u"] {
            assert!(!entities.contains_key(unknown), "{unknown}");
        }
    }

    #[test]
    fn entity_expansion_is_bounded() {
        // A chain far deeper than any real DTD, and a fan-out that doubles at each step.
        let mut chain = String::from("<!ENTITY e0 \"x\">");
        for i in 1..10_000 {
            chain.push_str(&format!("<!ENTITY e{i} \"&e{};\">", i - 1));
        }
        let entities = dtd_entities(&chain);
        assert!(entities.contains_key("e1"));
        assert!(!entities.contains_key("e9999"));
        let mut fan = String::from("<!ENTITY f0 \"0123456789\">");
        for i in 1..40 {
            fan.push_str(&format!("<!ENTITY f{i} \"&f{0};&f{0};\">", i - 1));
        }
        let entities = dtd_entities(&fan);
        assert!(entities.contains_key("f1"));
        assert!(!entities.contains_key("f39"));
        assert!(entities.values().map(String::len).sum::<usize>() <= 16 * 1024 * 1024);
    }

    #[test]
    fn reference_is_character_data() {
        let rdf = |body: &str| {
            format!(
                "<!DOCTYPE rdf:RDF [<!ENTITY ex \"x\">]>
                 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">{body}</rdf:RDF>"
            )
        };
        let text = "<e>a&amp;b&ex;&#233;c</e>";
        let element = parse_element(&Src::whole(text), 0..text.len()).unwrap();
        let entities = HashMap::from([("ex".to_owned(), "x".to_owned())]);
        assert_eq!(
            element.text_value(&Src::whole(text), &entities).unwrap(),
            "a&bxéc"
        );
        assert!(XmlIndex::new(&rdf("<rdf:Description/>")).error.is_none());
        for body in ["&ex;", "&amp;", "&#65;"] {
            assert!(XmlIndex::new(&rdf(body)).error.is_some(), "{body}");
        }
    }

    #[test]
    fn line_ends_and_attribute_white_space_are_normalized() {
        let entities = HashMap::from([("nl".to_owned(), "x\ny".to_owned())]);
        assert_eq!(
            char_data("a\r\nb\rc\n&#13;&nl;", &entities).unwrap(),
            "a\nb\nc\n\rx\ny"
        );
        assert_eq!(
            unescape("a\r\nb\tc&#10;&#9;&nl;", &entities).unwrap(),
            "a b c\n\tx y"
        );
        let text = "<e>a\r\nb<![CDATA[c\r\nd]]></e>";
        let element = parse_element(&Src::whole(text), 0..text.len()).unwrap();
        assert_eq!(
            element.text_value(&Src::whole(text), &entities).unwrap(),
            "a\nbc\nd"
        );
    }

    #[test]
    fn entity_values_get_normalized_line_ends() {
        let entities = dtd_entities("<!ENTITY e \"a\r\nb\rc\">");
        assert_eq!(char_data("&e;", &entities).unwrap(), "a\nb\nc");
        assert_eq!(unescape("&e;", &entities).unwrap(), "a b c");
    }

    #[test]
    fn unescape_resolves_references() {
        let entities = HashMap::from([("ex".to_owned(), "http://e/".to_owned())]);
        assert_eq!(
            unescape("&ex;A &lt;&#233;&#x1F3ED;", &entities).unwrap(),
            "http://e/A <é🏭"
        );
        assert!(unescape("&nope;", &entities).is_err());
    }
}
