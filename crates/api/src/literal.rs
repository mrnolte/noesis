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
use std::convert::Infallible;
use std::ops::Range;

use model::{Document, EntityKind, Prefixes, Snapshot, tokens};
use serde::Serialize;
use specta::Type;

use crate::markdown::{self, Reading, push_text};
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

/// A block of a literal or of a Markdown file. Leaf blocks carry `gap`: the lines of the source text between the leaf before and this one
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
        /// What a link within the document names it by, as on GitHub; `None` in a literal.
        anchor: Option<String>,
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
    /// A table; in files only, a literal shows its text.
    Table {
        /// Lines before it, see [`TextBlock`].
        gap: u32,
        /// How each column is aligned.
        align: Vec<ColumnAlign>,
        /// The cells of the head, one per column.
        head: Vec<Vec<TextRun>>,
        /// The rows below it, each with one cell per column.
        rows: Vec<Vec<Vec<TextRun>>>,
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

/// How a column of a table is aligned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum ColumnAlign {
    /// Not said.
    None,
    /// To the left.
    Left,
    /// Centered.
    Center,
    /// To the right.
    Right,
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
    /// An image of the project; in files only, a literal shows its text. One from the web is a [`TextRun::Link`].
    Image {
        /// What stands for it while it does not show.
        alt: String,
        /// Where it is, as written.
        src: String,
        /// The target of the link around it, as written.
        href: Option<String>,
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
        let reading = LiteralReading {
            literals: self,
            prefixes,
        };
        let Ok(blocks) = markdown::read(value, &reading, |_| Ok::<_, Infallible>(()));
        blocks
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

/// The Markdown of a literal: its words and links can name entities.
struct LiteralReading<'a, 'd> {
    literals: &'a Literals<'d>,
    prefixes: &'a Prefixes,
}

impl Reading for LiteralReading<'_, '_> {
    const DOCUMENT: bool = false;

    fn text(&self, text: &str, bold: bool, italic: bool, runs: &mut Vec<TextRun>) {
        self.literals
            .references(text, bold, italic, self.prefixes, runs);
    }

    fn link(&self, text: String, href: String) -> TextRun {
        match self.literals.resolve(&href, self.prefixes) {
            Some((kind, iri)) => TextRun::Entity {
                kind: kind.into(),
                iri,
                text,
                own_text: true,
            },
            None => TextRun::Link { text, href },
        }
    }
}

/// Whether `b` ends a word for references: white space, brackets, quotes and separators.
fn is_delimiter(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b'<' | b'>' | b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'"' | b'\'' | b',' | b';'
        )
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
                    | TextBlock::Table { gap, .. }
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
                    TextRun::Image { .. } => panic!("a literal has no images"),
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
                    TextBlock::Heading {
                        gap, level, runs, ..
                    } => {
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
                    TextBlock::Table { .. } => panic!("a literal has no tables"),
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
    fn tables_show_in_files_and_not_in_literals() {
        let value = "| a | b |\n|---|---|\n| 1 | 2 |\n\n# Title";
        let literal = blocks(value);
        assert!(
            matches!(literal.as_slice(), [TextBlock::Paragraph { runs, .. }, TextBlock::Heading { anchor: None, .. }]
                if matches!(runs.as_slice(), [TextRun::Text { text, .. }] if text == "| a | b |\n|---|---|\n| 1 | 2 |")),
            "{literal:?}"
        );
        let Ok(file) = markdown::read(value, &markdown::FileReading, |_| Ok::<_, Infallible>(()));
        assert!(
            matches!(file.as_slice(), [TextBlock::Table { .. }, TextBlock::Heading { anchor: Some(anchor), .. }] if anchor == "title"),
            "{file:?}"
        );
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
    fn deep_markdown_keeps_the_literal_as_text() {
        let value = format!("{}text", ">".repeat(64));
        let result = blocks(&value);
        assert!(matches!(result.as_slice(), [TextBlock::Paragraph { .. }]));
        assert!(serde_json::to_string(&result).unwrap().contains(&value));
    }

    #[test]
    fn markdown_blocks_nest() {
        let value = "# Title\n\nSome **bold** and *it*.\n\n1. one\n   - a\n   - b\n\n   more of one\n2. two\n\n> quoted\n> - in a quote\n\n```ttl\n:A a owl:Class .\n```\n\n---\n\n## Sub";
        insta::assert_snapshot!(outline(&blocks(value)));
    }

    #[test]
    fn a_mail_address_in_a_literal_links_to_the_mail_program() {
        let value = blocks("<a@b.de>");
        assert!(
            matches!(value.as_slice(), [TextBlock::Paragraph { runs, .. }]
            if matches!(runs.as_slice(), [TextRun::Link { text, href }]
                if text == "a@b.de" && href == "mailto:a@b.de"))
        );
    }

    #[test]
    fn a_literal_counts_lines_from_the_image_text() {
        assert_eq!(gaps("![alt](\nimg.png)\n\nEnd"), [0, 2]);
        assert_eq!(gaps("![two\nlines](img.png)\n\nEnd"), [0, 1]);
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
