//! Annotation values as display blocks and runs.
//!
//! The file keeps the literal as it is; Markdown and references are interpretation. Literals of the Markdown
//! properties (`rdfs:comment`, `skos:definition`, `skos:note`, `skos:example`, `dcterms:description` and their
//! sub-properties in the closure) are read as CommonMark with `pulldown-cmark`: bold, italic, code, links,
//! paragraphs, headings, lists, quotes, code blocks and rules, nested as written; HTML stays text. Code blocks are
//! colored as the source view colors the language that reads them best; `$…$` and `$$…$$` are formulas. In every literal,
//! references to entities become entity runs: `<IRI>`, CURIEs with a known prefix (`SOMA:Plate`, also
//! `<SOMA:Plate>`), Markdown links to IRIs, and bare IRIs that are entities of the closure.

use std::collections::HashSet;
use std::ops::Range;

use model::{Document, EntityKind, Prefixes, Snapshot, tokens};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde::Serialize;
use specta::Type;

use crate::source::HighlightDto;
use crate::view::EntityKindDto;

/// The properties whose values are Markdown (default setting).
pub const MARKDOWN_PROPERTIES: [&str; 5] = [
    model::rdfs!("comment"),
    "http://www.w3.org/2004/02/skos/core#definition",
    "http://www.w3.org/2004/02/skos/core#note",
    "http://www.w3.org/2004/02/skos/core#example",
    "http://purl.org/dc/terms/description",
];

/// A literal as text blocks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
pub struct LiteralText {
    /// Whether the value was read as Markdown; the editor then shows the formatting bar.
    pub markdown: bool,
    /// The blocks, in order.
    pub blocks: Vec<TextBlock>,
}

/// A block of a literal. Leaf blocks carry `gap`: the lines of the source text between the leaf before and this one
/// (blank lines, code fences, list markers on lines of their own). The view keeps their room, so that the raw text in
/// the editor is as high as the rendered one. Containers (lists, items, quotes) nest and have no gap of their own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum TextBlock {
    /// A paragraph; a plain literal is one, with its line breaks in the runs.
    Paragraph {
        /// Lines before it, see [`TextBlock`].
        gap: u32,
        /// The runs of the paragraph.
        runs: Vec<TextRun>,
    },
    /// A heading.
    Heading {
        /// Lines before it, see [`TextBlock`].
        gap: u32,
        /// Its level, 1 to 6.
        level: u8,
        /// The runs of the heading.
        runs: Vec<TextRun>,
    },
    /// A code block, as written; references in it are not recognized.
    Code {
        /// Lines before it, see [`TextBlock`].
        gap: u32,
        /// The language its fence names (` ```ttl `), if any.
        lang: Option<String>,
        /// The text, with its line breaks.
        text: String,
        /// Its highlighting as the source view highlights the language that reads it best
        /// ([`syntax::highlight_snippet`]), in UTF-16 units of `text`; empty for a language that is not colored and
        /// for text no candidate reads well.
        highlights: Vec<HighlightDto>,
    },
    /// A thematic break (`---`).
    Rule {
        /// Lines before it, see [`TextBlock`].
        gap: u32,
    },
    /// A list.
    List {
        /// The number of the first item of an ordered list; `None` for bullets.
        start: Option<u64>,
        /// The items, each its blocks: text, then nested lists and the paragraphs that continue it.
        items: Vec<Vec<TextBlock>>,
    },
    /// A block quote.
    Quote {
        /// Its blocks.
        blocks: Vec<TextBlock>,
    },
}

/// A run of text with one look.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum TextRun {
    /// Text.
    Text {
        /// The text.
        text: String,
        /// Bold.
        bold: bool,
        /// Italic.
        italic: bool,
    },
    /// Inline code; references in it are not recognized.
    Code {
        /// Uninterpreted code text.
        text: String,
    },
    /// A link to something that is no entity.
    Link {
        /// The link text.
        text: String,
        /// The target.
        href: String,
    },
    /// A formula, `$…$` or (`display`) `$$…$$`; the view typesets it, or shows `tex` as written if it cannot.
    Math {
        /// A formula of its own line (`$$…$$`).
        display: bool,
        /// The TeX between the dollars.
        tex: String,
    },
    /// A reference to an entity: colored, monospace, context popup, Ctrl+click.
    Entity {
        /// What it is.
        kind: EntityKindDto,
        /// Its IRI.
        iri: String,
        /// The text as written.
        text: String,
        /// Whether the author chose the text (that of a link): it shows as it is, not as the name of the entity.
        own_text: bool,
    },
}

/// What literals are read with: the entities and Markdown properties of the documents a view collects from.
pub(crate) struct Literals<'a> {
    docs: Vec<&'a Document>,
    markdown: HashSet<String>,
}

impl<'a> Literals<'a> {
    /// The context of the documents `scope` of `snapshot`.
    pub(crate) fn new(snapshot: &'a Snapshot, scope: &[model::DocId]) -> Literals<'a> {
        let docs: Vec<&Document> = scope
            .iter()
            .filter_map(|d| snapshot.document(*d).map(|d| &**d))
            .collect();
        let mut markdown: HashSet<String> = MARKDOWN_PROPERTIES
            .iter()
            .map(|p| (*p).to_owned())
            .collect();
        let subs: Vec<(String, String)> = docs
            .iter()
            .flat_map(|d| {
                let store = d.store();
                store
                    .by_kind(model::ComponentKind::SubAnnotationPropertyOf)
                    .filter_map(move |key| {
                        model::annotation::sub_property_of(&store.get(key)?.component)
                    })
            })
            .collect();
        // Sub-properties of sub-properties too.
        loop {
            let before = markdown.len();
            for (sub, sup) in &subs {
                if markdown.contains(sup) {
                    markdown.insert(sub.clone());
                }
            }
            if markdown.len() == before {
                break;
            }
        }
        Literals { docs, markdown }
    }

    /// The kind of the entity `iri` in the documents: the first declared one.
    pub(crate) fn kind_of(&self, iri: &str) -> Option<EntityKind> {
        let iri = model::iri(iri);
        self.docs
            .iter()
            .find_map(|d| d.store().declarations(&iri).next().map(|(kind, _)| kind))
    }

    /// The literal `value` of an annotation with property `property`, in a document with `prefixes`.
    pub(crate) fn text(&self, value: &str, property: &str, prefixes: &Prefixes) -> LiteralText {
        if self.markdown.contains(property) {
            LiteralText {
                markdown: true,
                blocks: self.markdown(value, prefixes),
            }
        } else {
            let mut runs = Vec::new();
            self.references(value, false, false, prefixes, &mut runs);
            LiteralText {
                markdown: false,
                blocks: vec![TextBlock::Paragraph { gap: 0, runs }],
            }
        }
    }

    fn markdown(&self, value: &str, prefixes: &Prefixes) -> Vec<TextBlock> {
        let mut tree = Tree {
            value,
            root: Vec::new(),
            open: Vec::new(),
            runs: Vec::new(),
            heading: None,
            code: None,
            start: None,
            end: 0,
            before: None,
        };
        let (mut bold, mut italic) = (0u32, 0u32);
        let mut link: Option<(String, String)> = None;
        for (event, range) in Parser::new_ext(value, Options::ENABLE_MATH).into_offset_iter() {
            if matches!(
                event,
                Event::Text(_)
                    | Event::Code(_)
                    | Event::InlineMath(_)
                    | Event::DisplayMath(_)
                    | Event::Html(_)
                    | Event::InlineHtml(_)
                    | Event::Start(Tag::Link { .. })
            ) {
                if tree.start.is_none() {
                    tree.start = Some(range.start);
                }
                // Block HTML and code text run to their line end; a block ends at its last character, so that the
                // lines to the next block count as in the raw text.
                let text = &value[range.clone()];
                let end = match event {
                    Event::Html(_) => range.start + text.trim_end_matches(['\r', '\n']).len(),
                    _ => range.end,
                };
                tree.end = tree.end.max(end);
            }
            match event {
                Event::Start(Tag::Paragraph | Tag::HtmlBlock) => tree.flush(),
                Event::End(TagEnd::Paragraph) => tree.flush(),
                Event::End(TagEnd::HtmlBlock) => {
                    // Its text ends with the line end of its last line, which is no line of the block.
                    if let Some(TextRun::Text { text, .. }) = tree.runs.last_mut() {
                        let kept = text.trim_end_matches(['\r', '\n']).len();
                        text.truncate(kept);
                    }
                    tree.flush();
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    tree.flush();
                    tree.heading = Some(level as u8);
                }
                Event::End(TagEnd::Heading(_)) => {
                    tree.flush();
                    tree.heading = None;
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    tree.flush();
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => info
                            .split_whitespace()
                            .next()
                            .map(str::to_owned)
                            .filter(|lang| !lang.is_empty()),
                        CodeBlockKind::Indented => None,
                    };
                    tree.code = Some((lang, String::new()));
                }
                Event::End(TagEnd::CodeBlock) => tree.close_code(),
                Event::Rule => {
                    tree.flush();
                    // The rule's line, without its line end: the next block counts its lines from there.
                    tree.start = Some(range.start);
                    tree.end = range.start + value[range.clone()].trim_end().len();
                    let gap = tree.gap();
                    tree.target().push(TextBlock::Rule { gap });
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    tree.flush();
                    tree.open.push(Open::Quote(Vec::new()));
                }
                Event::Start(Tag::List(start)) => {
                    tree.flush();
                    tree.open.push(Open::List {
                        start,
                        items: Vec::new(),
                    });
                }
                Event::Start(Tag::Item) => {
                    tree.flush();
                    tree.open.push(Open::Item(Vec::new()));
                }
                Event::End(TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item) => tree.close(),
                Event::Start(Tag::Strong) => bold += 1,
                Event::End(TagEnd::Strong) => bold = bold.saturating_sub(1),
                Event::Start(Tag::Emphasis) => italic += 1,
                Event::End(TagEnd::Emphasis) => italic = italic.saturating_sub(1),
                Event::Start(Tag::Link { dest_url, .. }) => {
                    link = Some((dest_url.to_string(), String::new()));
                }
                Event::End(TagEnd::Link) => {
                    if let Some((href, text)) = link.take() {
                        let target = self.resolve(&href, prefixes);
                        tree.runs.push(match target {
                            Some((kind, iri)) => TextRun::Entity {
                                kind: kind.into(),
                                iri,
                                text,
                                own_text: true,
                            },
                            None => TextRun::Link { text, href },
                        });
                    }
                }
                Event::Code(code) => match &mut link {
                    Some((_, text)) => text.push_str(&code),
                    None => tree.runs.push(TextRun::Code {
                        text: code.to_string(),
                    }),
                },
                // A closing `$` right before a digit is a price, not a formula (`US$5 and US$6`): text as written.
                Event::InlineMath(_)
                    if value[range.end..].starts_with(|c: char| c.is_ascii_digit()) =>
                {
                    let written = &value[range.clone()];
                    match &mut link {
                        Some((_, text)) => text.push_str(written),
                        None => {
                            self.references(
                                written,
                                bold > 0,
                                italic > 0,
                                prefixes,
                                &mut tree.runs,
                            );
                        }
                    }
                }
                Event::InlineMath(ref tex) | Event::DisplayMath(ref tex) => {
                    let display = matches!(event, Event::DisplayMath(_));
                    match &mut link {
                        // In a link text the formula is its text, as written.
                        Some((_, text)) => text.push_str(&value[range.clone()]),
                        None => tree.runs.push(TextRun::Math {
                            display,
                            tex: tex.to_string(),
                        }),
                    }
                }
                Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                    if let Some((_, code)) = &mut tree.code {
                        code.push_str(&text.replace("\r\n", "\n"));
                        continue;
                    }
                    match &mut link {
                        Some((_, link_text)) => link_text.push_str(&text),
                        None => {
                            self.references(&text, bold > 0, italic > 0, prefixes, &mut tree.runs);
                        }
                    }
                }
                Event::SoftBreak | Event::HardBreak => match &mut link {
                    Some((_, text)) => text.push(' '),
                    None => push_text(&mut tree.runs, "\n", bold > 0, italic > 0),
                },
                _ => {}
            }
        }
        tree.flush();
        while !tree.open.is_empty() {
            tree.close();
        }
        tree.root
    }

    /// The entity `target` names: an IRI or a CURIE with a known prefix, with or without angle brackets.
    fn resolve(&self, target: &str, prefixes: &Prefixes) -> Option<(EntityKind, String)> {
        let inner = target
            .strip_prefix('<')
            .and_then(|t| t.strip_suffix('>'))
            .unwrap_or(target);
        let mut candidates = vec![inner.to_owned()];
        if let Some((prefix, local)) = inner.split_once(':')
            && !local.starts_with("//")
            && prefixes.get(prefix).is_some()
            && let Some(iri) = tokens::expand(inner, prefixes)
        {
            candidates.insert(0, iri);
        }
        candidates
            .into_iter()
            .find_map(|iri| self.kind_of(&iri).map(|kind| (kind, iri)))
    }

    /// `text` as runs, with its references to entities as entity runs.
    fn references(
        &self,
        text: &str,
        bold: bool,
        italic: bool,
        prefixes: &Prefixes,
        runs: &mut Vec<TextRun>,
    ) {
        let mut at = 0;
        for (range, kind, iri) in self.find_references(text, prefixes) {
            push_text(runs, &text[at..range.start], bold, italic);
            runs.push(TextRun::Entity {
                kind: kind.into(),
                iri,
                text: text[range.clone()].to_owned(),
                own_text: false,
            });
            at = range.end;
        }
        push_text(runs, &text[at..], bold, italic);
    }

    /// The references in `text` that resolve to entities, in text order.
    fn find_references(
        &self,
        text: &str,
        prefixes: &Prefixes,
    ) -> Vec<(Range<usize>, EntityKind, String)> {
        let mut out = Vec::new();
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let c = bytes[i];
            if c == b'<'
                && let Some(len) = text[i + 1..].find(|c: char| c == '>' || c.is_whitespace())
                && text[i + 1 + len..].starts_with('>')
                && len > 0
            {
                let range = i..i + len + 2;
                if let Some((kind, iri)) = self.resolve(&text[range.clone()], prefixes) {
                    out.push((range.clone(), kind, iri));
                    i = range.end;
                    continue;
                }
            }
            let word_start = i == 0 || is_delimiter(bytes[i - 1]);
            if word_start && !is_delimiter(c) {
                let end = text[i..]
                    .find(|c: char| c.is_ascii() && is_delimiter(c as u8))
                    .map_or(text.len(), |n| i + n);
                let mut word = &text[i..end];
                while let Some(stripped) = word.strip_suffix(['.', ',', ':', ';', '!', '?']) {
                    word = stripped;
                }
                if word.contains(':')
                    && let Some((kind, iri)) = self.resolve(word, prefixes)
                {
                    out.push((i..i + word.len(), kind, iri));
                }
                i = end.max(i + 1);
                continue;
            }
            i += 1;
        }
        out
    }
}

/// A container of blocks under construction.
enum Open {
    Quote(Vec<TextBlock>),
    List {
        start: Option<u64>,
        items: Vec<Vec<TextBlock>>,
    },
    Item(Vec<TextBlock>),
}

/// The blocks of a Markdown literal as they are built from the parser's events: the containers open around the text
/// that comes, and the text of the leaf block being read with where it lies in the literal.
struct Tree<'v> {
    value: &'v str,
    root: Vec<TextBlock>,
    open: Vec<Open>,
    /// The runs of the open paragraph or heading.
    runs: Vec<TextRun>,
    /// The level of the open heading.
    heading: Option<u8>,
    /// The language and text of the open code block.
    code: Option<(Option<String>, String)>,
    /// Where the text of the open leaf starts, where the last text ended, and where the leaf before ended.
    start: Option<usize>,
    end: usize,
    before: Option<usize>,
}

impl Tree<'_> {
    /// Where a finished leaf goes: the innermost open container, else the top.
    fn target(&mut self) -> &mut Vec<TextBlock> {
        match self.open.last_mut() {
            Some(Open::Quote(blocks) | Open::Item(blocks)) => blocks,
            // Text directly in a list (none in CommonMark) goes into an item of its own.
            Some(Open::List { items, .. }) => {
                if items.is_empty() {
                    items.push(Vec::new());
                }
                let last = items.len() - 1;
                &mut items[last]
            }
            None => &mut self.root,
        }
    }

    /// The lines between the leaf before and the one ending now; the next leaf counts from here.
    fn gap(&mut self) -> u32 {
        let from = self.start.take();
        let gap = match (self.before, from) {
            (Some(before), Some(from)) => lines_between(self.value, before, from),
            _ => 0,
        };
        self.before = Some(self.end);
        gap
    }

    /// Ends the open paragraph or heading, if it has text.
    fn flush(&mut self) {
        if self.runs.is_empty() {
            self.start = None;
            return;
        }
        let gap = self.gap();
        let runs = std::mem::take(&mut self.runs);
        let block = match self.heading {
            Some(level) => TextBlock::Heading { gap, level, runs },
            None => TextBlock::Paragraph { gap, runs },
        };
        self.target().push(block);
    }

    /// Ends the open code block.
    fn close_code(&mut self) {
        let Some((lang, mut text)) = self.code.take() else {
            return;
        };
        // The text ends with the line end before the closing fence; without it the fence counts as a line before
        // the next block, as it takes one in the raw text.
        if text.ends_with('\n') {
            text.pop();
            self.end = self.end.saturating_sub(1);
        }
        let gap = self.gap();
        let highlights = code_highlights(&text, lang.as_deref());
        self.target().push(TextBlock::Code {
            gap,
            lang,
            text,
            highlights,
        });
    }

    /// Ends the innermost open container, with the text still open in it.
    fn close(&mut self) {
        self.flush();
        let Some(open) = self.open.pop() else {
            return;
        };
        match open {
            Open::Quote(blocks) => self.target().push(TextBlock::Quote { blocks }),
            Open::List { start, items } => self.target().push(TextBlock::List { start, items }),
            Open::Item(blocks) => {
                if let Some(Open::List { items, .. }) = self.open.last_mut() {
                    items.push(blocks);
                } else {
                    // An item outside a list (none in CommonMark) keeps its blocks.
                    self.target().extend(blocks);
                }
            }
        }
    }
}

/// The highlighting of code block `text` with fence language `lang`, in UTF-16 units of `text`.
fn code_highlights(text: &str, lang: Option<&str>) -> Vec<HighlightDto> {
    let Some(snippet) = lang
        .and_then(syntax::SnippetHint::of_fence)
        .and_then(|hint| syntax::highlight_snippet(text, hint))
    else {
        return Vec::new();
    };
    // The UTF-16 position of each byte that starts a character, and of the end, in one pass over the text.
    let mut units = vec![0usize; text.len() + 1];
    let mut at = 0;
    for (byte, c) in text.char_indices() {
        units[byte] = at;
        at += c.len_utf16();
    }
    units[text.len()] = at;
    snippet
        .highlights
        .iter()
        // Ranges of the syntax layer start and end at characters; the guard keeps any other out.
        .filter(|h| text.is_char_boundary(h.range.start) && text.is_char_boundary(h.range.end))
        .map(|h| HighlightDto {
            from: units[h.range.start],
            to: units[h.range.end],
            capture: h.capture.to_owned(),
        })
        .collect()
}

/// Whether `b` ends a word for references: white space, brackets, quotes and separators.
fn is_delimiter(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b'<' | b'>' | b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'"' | b'\'' | b',' | b';'
        )
}

/// How many lines of `value` lie wholly between byte offsets `end` (the end of a block) and `start` (where the
/// text of the next block starts): the lines after the one `end` is in and before the one `start` is in.
fn lines_between(value: &str, end: usize, start: usize) -> u32 {
    let between = value.get(end..start).unwrap_or("");
    u32::try_from(between.matches('\n').count().saturating_sub(1)).unwrap_or(u32::MAX)
}

/// Appends `text` as a text run, merged into the run before if it looks the same.
fn push_text(runs: &mut Vec<TextRun>, text: &str, bold: bool, italic: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(TextRun::Text {
        text: last,
        bold: b,
        italic: i,
    }) = runs.last_mut()
        && *b == bold
        && *i == italic
    {
        last.push_str(text);
        return;
    }
    runs.push(TextRun::Text {
        text: text.to_owned(),
        bold,
        italic,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMENT: &str = "http://www.w3.org/2000/01/rdf-schema#comment";

    fn blocks(value: &str) -> Vec<TextBlock> {
        let snapshot = Snapshot::default();
        let literals = Literals::new(&snapshot, &[]);
        literals.text(value, COMMENT, &Prefixes::default()).blocks
    }

    /// The gaps of the leaf blocks, in reading order.
    fn gaps(value: &str) -> Vec<u32> {
        fn walk(blocks: &[TextBlock], out: &mut Vec<u32>) {
            for block in blocks {
                match block {
                    TextBlock::Paragraph { gap, .. }
                    | TextBlock::Heading { gap, .. }
                    | TextBlock::Code { gap, .. }
                    | TextBlock::Rule { gap } => out.push(*gap),
                    TextBlock::List { items, .. } => {
                        items.iter().for_each(|item| walk(item, out));
                    }
                    TextBlock::Quote { blocks } => walk(blocks, out),
                }
            }
        }
        let mut out = Vec::new();
        walk(&blocks(value), &mut out);
        out
    }

    /// The blocks as an indented outline: kind, gap and text.
    fn outline(blocks: &[TextBlock]) -> String {
        fn text(runs: &[TextRun]) -> String {
            runs.iter()
                .map(|run| match run {
                    TextRun::Text { text, bold, italic } => match (bold, italic) {
                        (true, _) => format!("**{text}**"),
                        (_, true) => format!("*{text}*"),
                        _ => text.clone(),
                    },
                    TextRun::Code { text } => format!("`{text}`"),
                    TextRun::Math { display: true, tex } => format!("⟦display {tex}⟧"),
                    TextRun::Math {
                        display: false,
                        tex,
                    } => format!("⟦math {tex}⟧"),
                    TextRun::Link { text, href } => format!("[{text}]({href})"),
                    TextRun::Entity { text, .. } => format!("<{text}>"),
                })
                .collect::<String>()
                .replace('\n', "⏎")
        }
        fn walk(blocks: &[TextBlock], depth: usize, out: &mut String) {
            let pad = "  ".repeat(depth);
            for block in blocks {
                let line = match block {
                    TextBlock::Paragraph { gap, runs } => format!("p +{gap} {}", text(runs)),
                    TextBlock::Heading { gap, level, runs } => {
                        format!("h{level} +{gap} {}", text(runs))
                    }
                    TextBlock::Code {
                        gap, lang, text, ..
                    } => format!(
                        "code {} +{gap} {}",
                        lang.as_deref().unwrap_or("-"),
                        text.replace('\n', "⏎")
                    ),
                    TextBlock::Rule { gap } => format!("rule +{gap}"),
                    TextBlock::List { start, items } => {
                        out.push_str(&format!(
                            "{pad}list {}\n",
                            start.map_or("•".to_owned(), |n| n.to_string())
                        ));
                        for item in items {
                            out.push_str(&format!("{pad}  item\n"));
                            walk(item, depth + 2, out);
                        }
                        continue;
                    }
                    TextBlock::Quote { blocks } => {
                        out.push_str(&format!("{pad}quote\n"));
                        walk(blocks, depth + 1, out);
                        continue;
                    }
                };
                out.push_str(&format!("{pad}{line}\n"));
            }
        }
        let mut out = String::new();
        walk(blocks, 0, &mut out);
        out
    }

    #[test]
    fn outer_item_continues_after_nested_list() {
        let tree = blocks("- outer\n  - inner\n\n  outer continued\n- next");
        let [TextBlock::List { items, .. }] = tree.as_slice() else {
            panic!("{tree:?}");
        };
        assert_eq!(items.len(), 2, "{tree:?}");
        // The continuation belongs to the outer item, after its nested list.
        assert!(
            matches!(items[0].as_slice(), [TextBlock::Paragraph { .. }, TextBlock::List { .. }, TextBlock::Paragraph { runs, .. }]
                if matches!(runs.as_slice(), [TextRun::Text { text, .. }] if text == "outer continued")),
            "{tree:?}"
        );
    }

    #[test]
    fn markdown_blocks_nest() {
        let value = "# Title\n\nSome **bold** and *it*.\n\n1. one\n   - a\n   - b\n\n   more of one\n2. two\n\n> quoted\n> - in a quote\n\n```ttl\n:A a owl:Class .\n```\n\n---\n\n## Sub";
        insta::assert_snapshot!(outline(&blocks(value)));
    }

    #[test]
    fn blocks_keep_the_lines_between_them() {
        // A list right after a paragraph: no line between, as in the raw text.
        assert_eq!(gaps("Covers:\n- a\n- b"), [0, 0, 0]);
        assert_eq!(gaps("One\n\nTwo"), [0, 1]);
        assert_eq!(gaps("One\n\n\n\nTwo\n\n1. a\n2. b"), [0, 3, 1, 0]);
        // A loose list: its items stand a line apart.
        assert_eq!(gaps("- a\n\n- b"), [0, 1]);
        // Soft breaks stay in the runs, they are no gap.
        assert_eq!(gaps("one\ntwo\n\nthree"), [0, 1]);
        // A heading and a rule take their own line; a code block's fences count as lines before and after.
        assert_eq!(gaps("# A\nText\n\n---\n\nEnd"), [0, 0, 1, 1]);
        assert_eq!(gaps("Before\n```\ncode\n```\nAfter"), [0, 1, 1]);
        // An HTML block ends at its last character, not after its line end.
        assert_eq!(gaps("<div>\n\nText"), [0, 1]);
        assert_eq!(gaps("Text\n\n<div>x</div>\n\nMore"), [0, 1, 1]);
        // CRLF counts as one line end, and a code block keeps no line end of its own.
        assert_eq!(
            gaps("Before\r\n```\r\ncode\r\nmore\r\n```\r\nAfter"),
            [0, 1, 1]
        );
        assert!(matches!(
            blocks("```\r\ncode\r\nmore\r\n```").as_slice(),
            [TextBlock::Code { text, .. }] if text == "code\nmore"
        ));
        // A plain literal is one paragraph.
        let snapshot = Snapshot::default();
        let literals = Literals::new(&snapshot, &[]);
        let plain = literals.text("a\n\nb", "http://example.org/p", &Prefixes::default());
        assert!(matches!(
            plain.blocks.as_slice(),
            [TextBlock::Paragraph { gap: 0, .. }]
        ));
    }

    /// Each code block of `value`: its language and its highlighted pieces as `capture text`, one per line.
    fn colored(value: &str) -> String {
        let mut out = String::new();
        for block in blocks(value) {
            let TextBlock::Code {
                lang,
                text,
                highlights,
                ..
            } = block
            else {
                continue;
            };
            out.push_str(&format!("```{}\n", lang.as_deref().unwrap_or("")));
            let units: Vec<u16> = text.encode_utf16().collect();
            for h in &highlights {
                let piece = String::from_utf16_lossy(&units[h.from..h.to]);
                out.push_str(&format!("  {} {}\n", h.capture, piece.replace('\n', "⏎")));
            }
        }
        out
    }

    #[test]
    fn code_blocks_are_colored_as_the_source_view_colors_their_language() {
        let value = "```omn\nClass: Pizza\n    SubClassOf: hasTopping some Cheese\n```\n\n\
                     ```ttl\n:Pizza a owl:Class .\n```\n\n\
                     ```owl\nhasTopping some Käse\n```\n\n\
                     ```owl\n:Pizza rdfs:subClassOf :Food .\n```\n\n\
                     ```ofn\nSubClassOf(:Pizza ObjectSomeValuesFrom(:hasTopping :Cheese))\n```\n\n\
                     ```owx\n<SubClassOf><Class IRI=\"#Pizza\"/><Class IRI=\"#Food\"/></SubClassOf>\n```";
        insta::assert_snapshot!(colored(value));
    }

    #[test]
    fn code_blocks_without_a_colored_language_or_that_read_badly_stay_plain() {
        let value = "```\nClass: Pizza\n```\n\n```python\nprint(1)\n```\n\n```obo\n[Term]\n```\n\n\
                     ```owl\nThis is a sentence about pizza, not code at all.\n```";
        assert_eq!(colored(value), "```\n```python\n```obo\n```owl\n");
    }

    #[test]
    fn highlights_are_utf16_positions_of_the_text_also_over_u_ffff_and_after_crlf() {
        let value = "```omn\r\nClass: \u{1F355}Pizza\r\n    SubClassOf: Food\r\n```";
        let tree = blocks(value);
        let [
            TextBlock::Code {
                text, highlights, ..
            },
        ] = tree.as_slice()
        else {
            panic!("{tree:?}");
        };
        assert_eq!(text, "Class: \u{1F355}Pizza\n    SubClassOf: Food");
        let units: Vec<u16> = text.encode_utf16().collect();
        let pieces: Vec<String> = highlights
            .iter()
            .map(|h| String::from_utf16_lossy(&units[h.from..h.to]))
            .collect();
        assert!(pieces.iter().any(|p| p == "\u{1F355}Pizza"), "{pieces:?}");
        assert!(pieces.iter().any(|p| p == "SubClassOf:"), "{pieces:?}");
    }

    #[test]
    fn formulas_in_links_headings_and_items_keep_their_place() {
        let tree = blocks("# Area $A$\n\n- side $a^2$\n\n[the $x$ link](https://e.org)");
        insta::assert_snapshot!(outline(&tree));
    }

    #[test]
    fn formulas_are_runs_of_their_own_and_dollars_in_text_are_not() {
        let tree = blocks(
            "Area $\\pi r^2$ of a circle.\n\n$$\\sum_{i=1}^n i$$\n\nIt costs $5 and $6, not more.\n\n\
             Prices: US$5 and US$6, or 5$ and 6$.",
        );
        insta::assert_snapshot!(outline(&tree));
    }
}
