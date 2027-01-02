//! Reading Markdown into text blocks: a pure function of the text. What links lead to, what becomes of HTML and
//! whether words of the text are more than words is up to the caller ([`Reading`]).

use std::collections::HashMap;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};

use crate::literal::{ColumnAlign, TextBlock, TextRun};
use crate::source::HighlightDto;

/// What reading Markdown leaves to the caller.
pub(crate) trait Reading {
    /// Whether the text is a document of its own: with tables, and with anchors at its headings.
    const DOCUMENT: bool;

    /// Appends `text` to `runs`.
    fn text(&self, text: &str, bold: bool, italic: bool, runs: &mut Vec<TextRun>) {
        push_text(runs, text, bold, italic);
    }

    /// Appends the HTML `html` to `runs`: as the text it is written as, unless the caller knows better.
    fn html(&self, html: &str, bold: bool, italic: bool, runs: &mut Vec<TextRun>) {
        self.text(html, bold, italic, runs);
    }

    /// The link `text` to `href`, as written.
    fn link(&self, text: String, href: String) -> TextRun {
        TextRun::Link { text, href }
    }
}

// Serialization and drop recurse into nested blocks. Leave room for the surrounding response.
const MAX_OPEN_BLOCKS: usize = 32;

/// Read Markdown, falling back to the full source as plain text for excessive nesting.
/// Between events and at the end, `checkpoint` receives the number of parts of the view. Its error ends the reading.
pub(crate) fn read<R: Reading, E>(
    value: &str,
    reading: &R,
    mut checkpoint: impl FnMut(usize) -> Result<(), E>,
) -> Result<Vec<TextBlock>, E> {
    let mut options = Options::ENABLE_MATH;
    options.set(Options::ENABLE_TABLES, R::DOCUMENT);
    let mut tree = Tree {
        parts: 0,
        value,
        root: Vec::new(),
        open: Vec::new(),
        runs: Vec::new(),
        heading: None,
        code: None,
        table: None,
        anchors: R::DOCUMENT.then(Anchors::default),
        title: String::new(),
        start: None,
        end: 0,
        before: None,
    };
    let (mut bold, mut italic) = (0u32, 0u32);
    let mut link: Option<(String, String)> = None;
    // The image open, with the address and text it has so far, and how many images are open in its text.
    let mut image: Option<(String, String, u32)> = None;
    for (event, range) in Parser::new_ext(value, options).into_offset_iter() {
        checkpoint(tree.parts + tree.runs.len())?;
        if tree.open.len() > MAX_OPEN_BLOCKS {
            let mut runs = Vec::new();
            push_text(&mut runs, value, false, false);
            return Ok(vec![TextBlock::Paragraph { gap: 0, runs }]);
        }
        // A literal shows only the image text. Its lines set the gap, even if the address takes another line.
        if matches!(
            event,
            Event::Text(_)
                | Event::Code(_)
                | Event::InlineMath(_)
                | Event::DisplayMath(_)
                | Event::Html(_)
                | Event::InlineHtml(_)
                | Event::Start(Tag::Link { .. })
        ) || R::DOCUMENT && matches!(event, Event::Start(Tag::Image { .. }))
        {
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
        if let Some((_, alt, within)) = &mut image {
            match event {
                Event::Start(Tag::Image { .. }) => *within += 1,
                Event::End(TagEnd::Image) if *within > 0 => *within -= 1,
                Event::End(TagEnd::Image) => {
                    if let Some((src, alt, _)) = image.take() {
                        push_image(&mut tree.runs, reading, alt, src, &mut link);
                    }
                }
                Event::Text(text)
                | Event::Code(text)
                | Event::InlineMath(text)
                | Event::DisplayMath(text)
                | Event::InlineHtml(text) => alt.push_str(&text),
                Event::SoftBreak | Event::HardBreak => alt.push(' '),
                _ => {}
            }
            continue;
        }
        match event {
            Event::Start(Tag::Image { dest_url, .. }) if R::DOCUMENT => {
                image = Some((dest_url.to_string(), String::new(), 0));
            }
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
                tree.title.clear();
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
            Event::End(TagEnd::CodeBlock) => tree.close_code(R::DOCUMENT),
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
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => {
                let scheme = match link_type {
                    LinkType::Email => "mailto:",
                    _ => "",
                };
                link = Some((format!("{scheme}{dest_url}"), String::new()));
            }
            Event::End(TagEnd::Link) => {
                if let Some((href, text)) = link.take()
                    && !(text.is_empty() && ends_with_image_of(&tree.runs, &href))
                {
                    tree.runs.push(reading.link(text, href));
                }
            }
            Event::Code(code) => {
                tree.title(&code);
                match &mut link {
                    Some((_, text)) => text.push_str(&code),
                    None => tree.runs.push(TextRun::Code {
                        text: code.to_string(),
                    }),
                }
            }
            // A closing `$` right before a digit is a price, not a formula (`US$5 and US$6`): text as written.
            Event::InlineMath(_)
                if value[range.end..].starts_with(|c: char| c.is_ascii_digit()) =>
            {
                let written = &value[range.clone()];
                tree.title(written);
                match &mut link {
                    Some((_, text)) => text.push_str(written),
                    None => {
                        reading.text(written, bold > 0, italic > 0, &mut tree.runs);
                    }
                }
            }
            Event::InlineMath(ref tex) | Event::DisplayMath(ref tex) => {
                let display = matches!(event, Event::DisplayMath(_));
                tree.title(tex);
                match &mut link {
                    // In a link text the formula is its text, as written.
                    Some((_, text)) => text.push_str(&value[range.clone()]),
                    None => tree.runs.push(TextRun::Math {
                        display,
                        tex: tex.to_string(),
                    }),
                }
            }
            Event::Text(text) => {
                if let Some((_, code)) = &mut tree.code {
                    code.push_str(&text.replace("\r\n", "\n"));
                    continue;
                }
                tree.title(&text);
                match &mut link {
                    Some((_, link_text)) => link_text.push_str(&text),
                    None => reading.text(&text, bold > 0, italic > 0, &mut tree.runs),
                }
            }
            Event::Html(html) | Event::InlineHtml(html) => match &mut link {
                Some((_, link_text)) => link_text.push_str(&html),
                None => reading.html(&html, bold > 0, italic > 0, &mut tree.runs),
            },
            Event::Start(Tag::Table(align)) => {
                tree.flush();
                // The whole table is one leaf, also where its first cells are empty.
                tree.start = Some(range.start);
                tree.table = Some(Table {
                    align: align.into_iter().map(ColumnAlign::from).collect(),
                    rows: Vec::new(),
                    end: range.start + value[range.clone()].trim_end().len(),
                });
            }
            Event::Start(Tag::TableHead | Tag::TableRow) => {
                if let Some(table) = &mut tree.table {
                    table.rows.push(Vec::new());
                }
            }
            Event::End(TagEnd::TableCell) => {
                let cell = std::mem::take(&mut tree.runs);
                tree.parts += 1 + cell.len();
                if let Some(row) = tree.table.as_mut().and_then(|table| table.rows.last_mut()) {
                    row.push(cell);
                }
            }
            Event::End(TagEnd::Table) => tree.close_table(),
            Event::SoftBreak | Event::HardBreak => match &mut link {
                Some((_, text)) => text.push(' '),
                None => {
                    // A document is set to the width of its view; a literal keeps the lines it is written in.
                    let space = R::DOCUMENT && event == Event::SoftBreak;
                    let text = if space { " " } else { "\n" };
                    push_text(&mut tree.runs, text, bold > 0, italic > 0);
                }
            },
            _ => {}
        }
    }
    tree.flush();
    while !tree.open.is_empty() {
        tree.close();
    }
    checkpoint(tree.parts)?;
    Ok(tree.root)
}

/// Appends the image `src` to `runs`, with the link around it. One from the web is a link to it: nothing is loaded
/// from there.
fn push_image<R: Reading>(
    runs: &mut Vec<TextRun>,
    reading: &R,
    alt: String,
    src: String,
    link: &mut Option<(String, String)>,
) {
    let web = crate::view::is_web_link(&src);
    match link {
        Some((_, text)) if web => text.push_str(&alt),
        None if web => runs.push(reading.link(alt, src)),
        Some((href, text)) => {
            if !text.is_empty() {
                runs.push(reading.link(std::mem::take(text), href.clone()));
            }
            let href = Some(href.clone());
            runs.push(TextRun::Image { alt, src, href });
        }
        None => runs.push(TextRun::Image {
            alt,
            src,
            href: None,
        }),
    }
}

/// Whether `runs` end with an image in the link to `to`.
fn ends_with_image_of(runs: &[TextRun], to: &str) -> bool {
    matches!(runs.last(), Some(TextRun::Image { href: Some(href), .. }) if href == to)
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

/// A table under construction.
struct Table {
    align: Vec<ColumnAlign>,
    /// The head first.
    rows: Vec<Vec<Vec<TextRun>>>,
    /// Where its last character ends.
    end: usize,
}

/// The blocks of a text as they are built from the parser's events: the containers open around the text that comes,
/// and the text of the leaf block being read with where it lies in the whole text.
struct Tree<'v> {
    /// Finished blocks, table cells and runs. The open runs still belong to `runs`.
    parts: usize,
    value: &'v str,
    root: Vec<TextBlock>,
    open: Vec<Open>,
    /// The runs of the open paragraph or heading.
    runs: Vec<TextRun>,
    /// The level of the open heading.
    heading: Option<u8>,
    /// The language and text of the open code block.
    code: Option<(Option<String>, String)>,
    /// The open table.
    table: Option<Table>,
    /// The anchors given out; `None` where headings have none.
    anchors: Option<Anchors>,
    /// The text of the open heading without HTML, which its anchor is made of.
    title: String,
    /// Where the text of the open leaf starts, where the last text ended, and where the leaf before ended.
    start: Option<usize>,
    end: usize,
    before: Option<usize>,
}

impl Tree<'_> {
    /// Where a finished leaf goes: the innermost open container, else the top.
    fn target(&mut self) -> &mut Vec<TextBlock> {
        self.parts += 1;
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

    /// `text` belongs to the open heading, if there is one.
    fn title(&mut self, text: &str) {
        if self.heading.is_some() {
            self.title.push_str(text);
        }
    }

    /// Ends the open table.
    fn close_table(&mut self) {
        let Some(Table { align, rows, end }) = self.table.take() else {
            return;
        };
        self.end = end;
        let gap = self.gap();
        let mut rows = rows.into_iter();
        let head = rows.next().unwrap_or_default();
        self.target().push(TextBlock::Table {
            gap,
            align,
            head,
            rows: rows.collect(),
        });
    }

    /// Ends the open paragraph or heading, if it has text.
    fn flush(&mut self) {
        if self.runs.is_empty() {
            self.start = None;
            return;
        }
        let gap = self.gap();
        let runs = std::mem::take(&mut self.runs);
        self.parts += runs.len();
        let block = match self.heading {
            Some(level) => TextBlock::Heading {
                gap,
                level,
                anchor: self.anchors.as_mut().map(|given| given.next(&self.title)),
                runs,
            },
            None => TextBlock::Paragraph { gap, runs },
        };
        self.target().push(block);
    }

    /// Ends the open code block.
    fn close_code(&mut self, count_parts: bool) {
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
        if count_parts {
            self.parts += code_parts(&text, &highlights);
        }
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
                // Even an empty list item needs an element of its own.
                self.parts += 1;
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

/// Each distinct highlight boundary can change the colour. Count the pieces before the view merges equal colours.
fn code_parts(text: &str, highlights: &[HighlightDto]) -> usize {
    if text.is_empty() || highlights.is_empty() {
        return usize::from(!text.is_empty());
    }
    let mut boundaries = vec![false; text.encode_utf16().count() + 1];
    for highlight in highlights {
        boundaries[highlight.from] = true;
        boundaries[highlight.to] = true;
    }
    // Both ends of the text are boundaries already. Each interior one adds one piece.
    1 + boundaries[1..boundaries.len() - 1]
        .iter()
        .filter(|&&b| b)
        .count()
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

/// How many lines of `value` lie wholly between byte offsets `end` (the end of a block) and `start` (where the
/// text of the next block starts): the lines after the one `end` is in and before the one `start` is in.
fn lines_between(value: &str, end: usize, start: usize) -> u32 {
    let between = value.get(end..start).unwrap_or("");
    u32::try_from(between.matches('\n').count().saturating_sub(1)).unwrap_or(u32::MAX)
}

/// Appends `text` as a text run, merged into the run before if it looks the same.
pub(crate) fn push_text(runs: &mut Vec<TextRun>, text: &str, bold: bool, italic: bool) {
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

impl From<Alignment> for ColumnAlign {
    fn from(align: Alignment) -> ColumnAlign {
        match align {
            Alignment::None => ColumnAlign::None,
            Alignment::Left => ColumnAlign::Left,
            Alignment::Center => ColumnAlign::Center,
            Alignment::Right => ColumnAlign::Right,
        }
    }
}

/// The anchors of one document: each is there once. The same as those of `github-slugger`, so that links written for
/// GitHub lead to the same headings.
#[derive(Default)]
struct Anchors {
    /// The anchors given out, each with the last number added to it.
    given: HashMap<String, usize>,
}

impl Anchors {
    /// The anchor of the next heading, with the text `title`.
    fn next(&mut self, title: &str) -> String {
        let plain = anchor(title);
        let mut own = plain.clone();
        while self.given.contains_key(&own) {
            let last = self.given.entry(plain.clone()).or_default();
            *last += 1;
            own = format!("{plain}-{last}");
        }
        self.given.insert(own.clone(), 0);
        own
    }
}

/// The anchor of a heading with the text `title`: in lower case, without punctuation, each space a hyphen.
fn anchor(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter(|&c| stays_in_anchor(c))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// Whether `c` stays in an anchor: letters, decimal digits, connectors such as `_`, hyphens, spaces and the marks that
/// belong to a letter.
fn stays_in_anchor(c: char) -> bool {
    let fraction_or_ornament = matches!(c,
        '²' | '³' | '¹' | '¼'..='¾' | '\u{2070}'..='\u{2089}' | '\u{2150}'..='\u{215f}' | '\u{2189}'
        | '\u{2460}'..='\u{24ff}' | '\u{2776}'..='\u{2793}' | '\u{3192}'..='\u{32bf}');
    c.is_alphabetic()
        || (c.is_numeric() && !fraction_or_ornament)
        || matches!(
            c,
            ' ' | '-' | '_' | '\u{203f}' | '\u{2040}' | '\u{2054}' | '\u{ff3f}'
        )
        || is_mark(c)
}

/// Whether `c` is a mark that is no letter by itself, such as an accent after its letter, in the scripts in wide use.
fn is_mark(c: char) -> bool {
    matches!(c,
        // Accents, and the signs that choose the look of an emoji.
        '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1abe}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20f0}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{fe20}'..='\u{fe2f}'
        // Cyrillic, Hebrew and Arabic.
        | '\u{483}'..='\u{489}' | '\u{591}'..='\u{5af}' | '\u{658}' | '\u{6df}' | '\u{6e0}' | '\u{6ea}'..='\u{6ec}'
        // The scripts of India.
        | '\u{93c}' | '\u{94d}' | '\u{951}'..='\u{954}' | '\u{9bc}' | '\u{9cd}' | '\u{a3c}' | '\u{a4d}' | '\u{abc}'
        | '\u{acd}' | '\u{b3c}' | '\u{b4d}' | '\u{bcd}' | '\u{c4d}' | '\u{cbc}' | '\u{ccd}' | '\u{d4d}' | '\u{dca}'
        // Thai, Lao, Burmese, Khmer, Chinese tones, Japanese and Korean.
        | '\u{e47}'..='\u{e4c}' | '\u{e4e}' | '\u{eba}' | '\u{ec8}'..='\u{ecc}' | '\u{1037}' | '\u{1039}' | '\u{103a}'
        | '\u{17c9}'..='\u{17d3}' | '\u{302a}'..='\u{302f}' | '\u{3099}' | '\u{309a}')
}

/// The Markdown text of a file: a document of its own, whose links stay as written.
pub(crate) struct FileReading;

impl Reading for FileReading {
    const DOCUMENT: bool = true;
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use super::*;

    fn blocks(value: &str) -> Vec<TextBlock> {
        let Ok(blocks) = read(value, &FileReading, |_| Ok::<_, Infallible>(()));
        blocks
    }

    fn anchors(value: &str) -> Vec<String> {
        blocks(value)
            .into_iter()
            .filter_map(|block| match block {
                TextBlock::Heading { anchor, .. } => anchor,
                _ => None,
            })
            .collect()
    }

    fn plain(runs: &[TextRun]) -> String {
        runs.iter()
            .map(|run| match run {
                TextRun::Text { text, .. }
                | TextRun::Code { text }
                | TextRun::Link { text, .. } => text.as_str(),
                TextRun::Math { tex, .. } => tex,
                TextRun::Image { alt, .. } => alt,
                TextRun::Entity { .. } => panic!("a file names no entities"),
            })
            .collect()
    }

    #[test]
    fn deep_markdown_keeps_the_whole_file_as_text() {
        for marker in [">", "- "] {
            for depth in [64, 100_000] {
                let value = format!("before\n\n{}middle\n\nafter", marker.repeat(depth));
                let result = blocks(&value);
                let [TextBlock::Paragraph { runs, .. }] = result.as_slice() else {
                    panic!("expected plain text");
                };
                assert_eq!(plain(runs), value);
                serde_json::to_string(&result).unwrap();
            }
        }
    }

    #[test]
    fn headings_have_the_anchors_of_github_slugger() {
        // The expected anchors are those of `github-slugger` 2.0.0.
        let titles = [
            ("Hello, World!", "hello-world"),
            ("Same", "same"),
            ("Same", "same-1"),
            ("Same 1", "same-1-1"),
            ("Same", "same-2"),
            ("A  B — C", "a--b--c"),
            ("snake_case & more", "snake_case--more"),
            ("Über Öl", "über-öl"),
            ("E\u{301}tude", "e\u{301}tude"),
            ("日本語 见", "日本語-见"),
            ("हिन्दी", "हिन्दी"),
            ("10 m² ½", "10-m-"),
            ("`code` and [link](https://e.org)", "code-and-link"),
            ("**Bold** *it*", "bold-it"),
            ("<a name=\"x\"></a>After HTML", "after-html"),
            ("![logo](logo.png) With an image", "-with-an-image"),
            ("???", ""),
            ("!!!", "-1"),
        ];
        let text: String = titles
            .iter()
            .map(|(title, _)| format!("# {title}\n\n"))
            .collect();
        let expected: Vec<&str> = titles.iter().map(|(_, anchor)| *anchor).collect();
        assert_eq!(anchors(&text), expected);
        assert_eq!(
            anchors("Two\nlines\n===\n\n> ## In a quote\n"),
            ["twolines"]
        );
    }

    #[test]
    fn html_in_a_markdown_file_shows_as_text() {
        let value =
            "<div onclick=\"x()\">\n<b>raw</b>\n</div>\n\nSome <i>inline</i> text\n\n<!-- note -->";
        let shown: Vec<String> = blocks(value)
            .iter()
            .map(|block| match block {
                TextBlock::Paragraph { runs, .. } => plain(runs),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            shown,
            [
                "<div onclick=\"x()\">\n<b>raw</b>\n</div>",
                "Some <i>inline</i> text",
                "<!-- note -->"
            ]
        );
    }

    #[test]
    fn a_line_break_within_a_paragraph_of_a_file_is_a_space() {
        let tree = blocks("one\r\ntwo  \nthree\\\nfour\n");
        let [TextBlock::Paragraph { runs, .. }] = tree.as_slice() else {
            panic!("{tree:?}");
        };
        assert_eq!(plain(runs), "one two\nthree\nfour");
    }

    #[test]
    fn a_markdown_file_loads_nothing_from_the_web() {
        let image = |alt: &str, src: &str, href: Option<&str>| TextRun::Image {
            alt: alt.to_owned(),
            src: src.to_owned(),
            href: href.map(str::to_owned),
        };
        let link = |text: &str, href: &str| TextRun::Link {
            text: text.to_owned(),
            href: href.to_owned(),
        };
        for (value, expected) in [
            ("![a *b* `c`](x.png)", vec![image("a b c", "x.png", None)]),
            (
                "[see ![c](y.png)](z.md)",
                vec![link("see ", "z.md"), image("c", "y.png", Some("z.md"))],
            ),
            (
                "![web](HTTPS://e.org/i.png)",
                vec![link("web", "HTTPS://e.org/i.png")],
            ),
            (
                "[![badge](http://e.org/i.svg)](https://e.org)",
                vec![link("badge", "https://e.org")],
            ),
        ] {
            let tree = blocks(value);
            let [TextBlock::Paragraph { runs, .. }] = tree.as_slice() else {
                panic!("{value}: {tree:?}");
            };
            assert_eq!(runs, &expected, "{value}");
        }
    }

    #[test]
    fn a_mail_address_in_brackets_leads_to_the_mail_program() {
        let tree = blocks("<a@e.org> <https://e.org>");
        let [TextBlock::Paragraph { runs, .. }] = tree.as_slice() else {
            panic!("{tree:?}");
        };
        let links: Vec<_> = runs
            .iter()
            .filter_map(|run| match run {
                TextRun::Link { text, href } => Some((text.as_str(), href.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(
            links,
            [
                ("a@e.org", "mailto:a@e.org"),
                ("https://e.org", "https://e.org")
            ]
        );
    }

    #[test]
    fn a_table_keeps_its_columns_rows_and_the_lines_around_it() {
        let tree = blocks(
            "Before\r\n\r\n| a | b | c |\r\n|:--|:-:|--:|\r\n|  | `x\\|y` | **z** |\r\n| 1 |\r\n\r\nAfter",
        );
        let [
            TextBlock::Paragraph { .. },
            TextBlock::Table {
                gap: 1,
                align,
                head,
                rows,
            },
            TextBlock::Paragraph { gap: 1, .. },
        ] = tree.as_slice()
        else {
            panic!("{tree:?}");
        };
        assert_eq!(
            align,
            &[ColumnAlign::Left, ColumnAlign::Center, ColumnAlign::Right]
        );
        let texts = |row: &[Vec<TextRun>]| row.iter().map(|cell| plain(cell)).collect::<Vec<_>>();
        assert_eq!(texts(head), ["a", "b", "c"]);
        assert_eq!(
            rows.iter().map(|row| texts(row)).collect::<Vec<_>>(),
            [["", "x|y", "z"], ["1", "", ""]]
        );
    }

    #[test]
    fn an_error_of_the_caller_ends_the_reading() {
        let mut left = 3;
        let ended = read("# One\n\n# Two\n\n# Three\n", &FileReading, |_| {
            left -= 1;
            if left == 0 { Err("enough") } else { Ok(()) }
        });
        assert_eq!(ended, Err("enough"));
        assert_eq!(left, 0);
    }
}
