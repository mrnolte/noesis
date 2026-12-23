//! Text layout helpers shared by the writers: line ends, columns, removing a block, and
//! rebuilding a list (properties, objects, sections, entries) from its old pieces and new ones.

use std::ops::Range;

use model::Document;

use crate::text::Text;

/// The line end of new text in `doc`: the one its file uses most, as saving keeps it.
pub(crate) fn eol(doc: &Document) -> &'static str {
    doc.file().line_end.as_str()
}

/// The start of the line that holds `pos`.
pub(crate) fn line_start(text: &Text, pos: usize) -> usize {
    text.line_start(pos)
}

/// The column of `pos`: characters since the start of its line.
pub(crate) fn column(text: &Text, pos: usize) -> usize {
    text.slice(line_start(text, pos)..pos).chars().count()
}

/// The column at the end of `text`, when it starts at column `start`.
pub(crate) fn end_column(start: usize, text: &str) -> usize {
    match text.rfind('\n') {
        Some(i) => text[i + 1..].chars().count(),
        None => start + text.chars().count(),
    }
}

/// `n` spaces.
pub(crate) fn spaces(n: usize) -> String {
    " ".repeat(n)
}

/// Whether `s` holds only spaces and tabs.
fn is_blank(s: &str) -> bool {
    s.chars().all(|c| c == ' ' || c == '\t')
}

/// The range that removes the block `range` from `text` with its line: from the block start (from the start of
/// its line if only blanks precede it) over trailing blanks and one line end, plus one blank line if the block
/// stood between blank lines. `banner`: a comment line directly above the block that belongs to it (`###  <IRI>`
/// in OWL API Turtle) goes too.
pub(crate) fn deletion_range(
    text: &Text,
    range: Range<usize>,
    banner: Option<&str>,
) -> Range<usize> {
    let mut start = range.start;
    let ls = line_start(text, start);
    if is_blank(&text.slice(ls..start)) {
        start = ls;
    }
    if let Some(banner) = banner
        && start > 0
        && start == line_start(text, start)
    {
        let previous = line_start(text, start - 1);
        let line = text.slice(previous..start);
        if line.trim_end_matches(['\n', '\r']).trim_end() == banner {
            start = previous;
        }
    }
    let mut end = range.end;
    while matches!(text.byte(end), Some(b' ' | b'\t')) {
        end += 1;
    }
    if text.byte(end) == Some(b'\r') && text.byte(end + 1) == Some(b'\n') {
        end += 2;
    } else if text.byte(end) == Some(b'\n') {
        end += 1;
    }
    let blank_before = start == 0 || ends_with_blank_line(text, start);
    if blank_before && start == line_start(text, start) {
        let line_end = text.line_end(end);
        let next_end = (line_end < text.len()).then_some(line_end + 1);
        match next_end {
            Some(next_end)
                if is_blank(text.slice(end..next_end).trim_end_matches(['\n', '\r'])) =>
            {
                end = next_end;
            }
            None if end == text.len() && start > 0 => {
                // The last block: drop the blank line before it instead.
                let cut = if start >= 2 && text.byte(start - 2) == Some(b'\r') {
                    2
                } else {
                    1
                };
                if ends_with_blank_line(text, start) {
                    start -= cut;
                }
            }
            _ => {}
        }
    }
    start..end
}

/// Whether the text before `end` ends with an empty (or blank) line, i.e. its last two line ends have only blanks
/// between them.
fn ends_with_blank_line(text: &Text, end: usize) -> bool {
    let stripped =
        if end >= 2 && text.byte(end - 2) == Some(b'\r') && text.byte(end - 1) == Some(b'\n') {
            end - 2
        } else if end >= 1 && text.byte(end - 1) == Some(b'\n') {
            end - 1
        } else {
            return false;
        };
    // The start of the last line before the stripped line end.
    let start = line_start(text, stripped);
    is_blank(text.slice(start..stripped).trim_end_matches('\r')) && (start > 0 || stripped == 0)
}

/// The asides of a language: the comments that stand between the items of a list with white space and separators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asides {
    /// `# …` up to the line end; `;` and `,` separate items.
    Hash,
    /// `<!-- … -->` and `<? … ?>`.
    Xml,
}

const LINE_END: [char; 2] = ['\n', '\r'];

impl Asides {
    /// The asides of `gap`, a text between two items.
    fn find(self, gap: &str) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut at = 0;
        loop {
            let rest = &gap[at..];
            let found = match self {
                Asides::Hash => rest.find('#').map(|start| {
                    let end = rest[start..].find(LINE_END);
                    start..end.map_or(rest.len(), |end| start + end)
                }),
                Asides::Xml => {
                    let closed = |open: &str, close: &str| {
                        let start = rest.find(open)?;
                        let end = rest[start + open.len()..].find(close);
                        Some(
                            start
                                ..end.map_or(rest.len(), |end| {
                                    start + open.len() + end + close.len()
                                }),
                        )
                    };
                    [closed("<!--", "-->"), closed("<?", "?>")]
                        .into_iter()
                        .flatten()
                        .min_by_key(|range| range.start)
                }
            };
            let Some(found) = found else {
                return out;
            };
            out.push(at + found.start..at + found.end);
            at += found.end;
        }
    }

    /// `gap` without its asides, as the gap before a new item: separators and white space.
    pub(crate) fn white(self, gap: &str) -> String {
        let mut out = String::new();
        let mut at = 0;
        for aside in self.find(gap) {
            out.push_str(&gap[at..aside.start]);
            // One side of the aside stays: the one before it, unless only the one after it has a line end.
            let kept = out.trim_end().len();
            let after = gap.len() - gap[aside.end..].trim_start().len();
            let (left, right) = (&out[kept..], &gap[aside.end..after]);
            if !left.contains(LINE_END) && (right.contains(LINE_END) || left.is_empty()) {
                out.truncate(kept);
                at = aside.end;
            } else {
                at = after;
            }
        }
        out.push_str(&gap[at..]);
        out
    }

    /// `text`, a part of a gap, without separators.
    fn unseparated(self, text: &str) -> String {
        if self == Asides::Xml {
            return text.to_owned();
        }
        let mut out = String::new();
        let mut at = 0;
        let white = |part: &str, out: &mut String| {
            for c in part.chars() {
                if matches!(c, ';' | ',') {
                    out.truncate(out.trim_end_matches([' ', '\t']).len());
                } else {
                    out.push(c);
                }
            }
        };
        for aside in self.find(text) {
            white(&text[at..aside.start], &mut out);
            out.push_str(&text[aside.clone()]);
            at = aside.end;
        }
        white(&text[at..], &mut out);
        out
    }

    /// The asides of `gap` with the white space up to its end, without separators.
    fn above(self, gap: &str) -> String {
        self.find(gap)
            .first()
            .map_or_else(String::new, |aside| self.unseparated(&gap[aside.start..]))
    }

    /// How much of `gap` belongs to what stands before it: up to the last aside on the same line. In XML an aside
    /// with the next item on its line belongs to that; `last`: no item follows `gap`.
    fn beside(self, gap: &str, last: bool) -> usize {
        let mut end = 0;
        for aside in self.find(gap) {
            if gap[end..aside.start].contains(LINE_END) {
                break;
            }
            end = aside.end;
        }
        let rest = &gap[end..];
        let white = &rest[..rest.len() - rest.trim_start().len()];
        if self == Asides::Hash || last || white.contains(LINE_END) {
            end
        } else {
            0
        }
    }
}

/// An item of a list being rebuilt, with the asides that go with it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Item {
    /// The list and the index it had in it; `None` for a new item.
    pub(crate) old: Option<(usize, usize)>,
    pub(crate) text: String,
    /// The gap before it in the old text; for the first item what the list began with.
    gap: String,
    /// The asides above it, up to its start.
    above: String,
    /// `above` holds asides of removed items too.
    carries: bool,
    /// The asides after it on its line, with the blanks before them.
    beside: String,
}

impl Item {
    /// A new item.
    pub(crate) fn new(text: String) -> Item {
        Item {
            text,
            ..Item::default()
        }
    }

    /// The item in place of `around`, a list item that had only it after `lead`: with the asides of both.
    pub(crate) fn instead_of(mut self, around: &Item, lead: &str) -> Item {
        let above = format!("{}{}", around.above, Asides::Hash.above(lead));
        if !above.is_empty() {
            self.above.insert_str(0, &above);
            self.carries = true;
        }
        self.beside.push_str(&around.beside);
        self
    }

    /// The item with new text; its asides stay.
    pub(crate) fn with_text(&self, text: String) -> Item {
        Item {
            text,
            ..self.clone()
        }
    }
}

/// One piece of a list rebuilt with [`List::splice`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    /// The old item at this index, unchanged.
    Keep(usize),
    /// The old item at this index, with new text.
    Replace(usize, String),
    /// The old item at this index goes, but the asides in it ([`List::asides`]) stay.
    Drop(usize, String),
    /// A new item.
    New(String),
}

/// A list of the text (properties, objects, sections, entries, property elements) to be rebuilt.
#[derive(Clone, Debug)]
pub(crate) struct List {
    pub(crate) items: Vec<Item>,
    /// What the rebuilt text replaces: from the gap before the first item to the asides beside the last one.
    pub(crate) range: Range<usize>,
    /// The asides beside what stands before the list; they stay outside of `range`.
    head: String,
    kind: Asides,
    eol: &'static str,
}

impl List {
    /// The list of the items at `slots`, with the asides in `within` before and after them.
    pub(crate) fn read(
        text: &Text,
        within: Range<usize>,
        slots: &[Range<usize>],
        kind: Asides,
        eol: &'static str,
    ) -> List {
        let (Some(first), Some(last)) = (slots.first(), slots.last()) else {
            return List {
                items: Vec::new(),
                range: within,
                head: String::new(),
                kind,
                eol,
            };
        };
        let lead = text.slice(within.start..first.start);
        let start = within.start + kind.beside(&lead, false);
        let head = text.slice(within.start..start).into_owned();
        let mut before = start;
        let mut items: Vec<Item> = Vec::with_capacity(slots.len());
        for (i, slot) in slots.iter().enumerate() {
            let gap = text.slice(before..slot.start).into_owned();
            let beside = kind.beside(&gap, false);
            if let Some(previous) = items.last_mut() {
                previous.beside = kind.unseparated(&gap[..beside]);
            }
            let above = kind.above(&gap[beside..]);
            items.push(Item {
                old: Some((0, i)),
                text: text.slice(slot.clone()).into_owned(),
                gap,
                above,
                ..Item::default()
            });
            before = slot.end;
        }
        let tail = text.slice(last.end..within.end);
        let beside = kind.beside(&tail, true);
        if let Some(last) = items.last_mut() {
            last.beside = tail[..beside].to_owned();
        }
        List {
            items,
            range: start..last.end + beside,
            head,
            kind,
            eol,
        }
    }

    /// The list with its items known as those of list `list`.
    pub(crate) fn numbered(mut self, list: usize) -> List {
        for (number, _) in self.items.iter_mut().filter_map(|item| item.old.as_mut()) {
            *number = list;
        }
        self
    }

    /// The white space that begins a new line, as `gap` has it.
    fn line(&self, gap: &str) -> String {
        let white = &gap[gap.trim_end().len()..];
        if white.contains(LINE_END) {
            white.to_owned()
        } else {
            format!("{}    ", self.eol)
        }
    }

    /// The asides of the list on lines of their own, for [`Piece::Drop`] if the whole list goes. `gap`: as for
    /// [`splice`](List::splice).
    pub(crate) fn asides(&self, gap: &str) -> String {
        let line = self.line(&self.kind.white(gap));
        let mut out = String::new();
        let beside = |beside: &str, out: &mut String| {
            if !beside.is_empty() {
                out.push_str(beside.trim_start());
                out.push_str(&line);
            }
        };
        beside(&self.head, &mut out);
        for item in &self.items {
            out.push_str(&item.above);
            beside(&item.beside, &mut out);
        }
        out
    }

    /// The text of the list rebuilt from `pieces`, which have the old items in their order. Between two old items
    /// that were neighbours stands the gap of the text; else the white space of the gap before the second, and
    /// around a new item that of `gap`. The asides of the old items stay, each once: those of a removed item go to
    /// the piece after it. An empty text if nothing stays.
    pub(crate) fn splice(&self, pieces: &[Piece], gap: &str) -> String {
        let line = self.line(&self.kind.white(gap));
        let old = |piece: &Piece| match piece {
            Piece::Keep(i) | Piece::Replace(i, _) => Some(*i),
            Piece::Drop(..) | Piece::New(_) => None,
        };
        let dropped: Vec<(usize, &str)> = pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Drop(i, asides) => Some((*i, asides.as_str())),
                _ => None,
            })
            .collect();
        let pieces: Vec<&Piece> = pieces
            .iter()
            .filter(|piece| !matches!(piece, Piece::Drop(..)))
            .collect();
        // For each piece the next old item from it on: the items before it are gone.
        let mut next_old = vec![self.items.len(); pieces.len() + 1];
        for (n, piece) in pieces.iter().enumerate().rev() {
            next_old[n] = old(piece).unwrap_or(next_old[n + 1]);
        }
        let mut out: Vec<Item> = Vec::with_capacity(pieces.len());
        let mut next = 0;
        let mut carry = String::new();
        for (n, &until) in next_old.iter().enumerate() {
            for (i, gone) in self.items.iter().enumerate().take(until).skip(next) {
                let inner = dropped
                    .iter()
                    .find(|(d, _)| *d == i)
                    .map_or("", |(_, a)| *a);
                carry.push_str(&gone.above);
                carry.push_str(inner);
                if gone.beside.is_empty() {
                    continue;
                }
                match out.last_mut() {
                    // Its line keeps the comment if only the item goes.
                    Some(previous)
                        if self.kind == Asides::Hash
                            && carry.is_empty()
                            && previous.beside.is_empty()
                            && previous.old.is_some_and(|(_, p)| p + 1 == i) =>
                    {
                        previous.beside.clone_from(&gone.beside);
                    }
                    _ => {
                        carry.push_str(gone.beside.trim_start());
                        carry.push_str(&line);
                    }
                }
            }
            next = next.max(until);
            let Some(piece) = pieces.get(n) else {
                break;
            };
            let mut item = match piece {
                Piece::Keep(i) => self.items[*i].clone(),
                Piece::Replace(i, new) => self.items[*i].with_text(new.clone()),
                Piece::New(new) => Item::new(new.clone()),
                Piece::Drop(..) => continue,
            };
            if !carry.is_empty() {
                item.above.insert_str(0, &std::mem::take(&mut carry));
                item.carries = true;
            }
            if let Some(i) = old(piece) {
                next = i + 1;
            }
            out.push(item);
        }
        let mut text = self.arrange(out, gap);
        if !carry.is_empty() {
            if text.is_empty() {
                text.push_str(&self.kind.white(self.lead()));
            } else {
                text.push_str(&line);
            }
            text.push_str(carry.trim_end());
            if self.kind == Asides::Hash {
                text.push_str(self.eol);
            }
        }
        text
    }

    /// What the list began with.
    fn lead(&self) -> &str {
        self.items.first().map_or("", |item| &item.gap)
    }

    /// The text of `items` in their order, old ones with their asides; gaps as for [`splice`](List::splice).
    pub(crate) fn arrange(&self, mut items: Vec<Item>, gap: &str) -> String {
        let kind = self.kind;
        let gap = kind.white(gap);
        let line = self.line(&gap);
        // What follows the list may stand on the line of its last item: no `#` comment there.
        if kind == Asides::Hash
            && let Some(last) = items.last_mut().filter(|last| !last.beside.is_empty())
        {
            let beside = std::mem::take(&mut last.beside);
            last.above.push_str(beside.trim_start());
            last.above.push_str(&line);
            last.carries = true;
        }
        let mut out = String::new();
        let mut previous: Option<&Item> = None;
        for item in &items {
            let neighbours = match (previous.map(|p| p.old), item.old) {
                (None, Some((_, 0))) => true,
                (Some(Some((l, i))), Some((m, j))) => l == m && i + 1 == j,
                _ => false,
            };
            if neighbours && !item.carries {
                out.push_str(&item.gap);
                out.push_str(&item.text);
                previous = Some(item);
                continue;
            }
            let white = match (previous, item.old) {
                (None, _) => kind.white(self.lead()),
                (Some(_), Some((_, i))) if i > 0 => kind.white(&item.gap),
                _ => gap.clone(),
            };
            let (separator, white) = white.split_at(white.trim_end().len());
            out.push_str(separator);
            let beside = previous.map_or("", |p| &p.beside);
            if kind == Asides::Hash && !beside.is_empty() {
                if !beside.starts_with([' ', '\t']) {
                    out.push(' ');
                }
                out.push_str(beside);
                out.push_str(if white.contains(LINE_END) {
                    white
                } else {
                    &line
                });
            } else {
                out.push_str(beside);
                out.push_str(white);
            }
            out.push_str(&item.above);
            out.push_str(&item.text);
            previous = Some(item);
        }
        if let Some(last) = previous {
            out.push_str(&last.beside);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deletion_takes_the_line_and_one_blank_line() {
        let raw = "a .\n\nb .\n\nc .\n";
        let text = Text::new(raw);
        let b = raw.find('b').unwrap();
        let range = deletion_range(&text, b..b + 3, None);
        let mut out = raw.to_owned();
        out.replace_range(range, "");
        assert_eq!(out, "a .\n\nc .\n");
        let c = raw.find('c').unwrap();
        let range = deletion_range(&text, c..c + 3, None);
        let mut out = raw.to_owned();
        out.replace_range(range, "");
        assert_eq!(out, "a .\n\nb .\n");
    }

    #[test]
    fn deletion_takes_the_banner() {
        let raw = "a .\r\n\r\n###  http://e/b\r\nb .\r\n\r\nc .\r\n";
        let text = Text::new(raw);
        let b = raw.find("b .").unwrap();
        let range = deletion_range(&text, b..b + 3, Some("###  http://e/b"));
        let mut out = raw.to_owned();
        out.replace_range(range, "");
        assert_eq!(out, "a .\r\n\r\nc .\r\n");
    }

    #[test]
    fn blank_line_before_a_position() {
        let text = Text::new("a\n\nb\n  \nc\nd");
        assert!(ends_with_blank_line(&text, 3), "after `a\\n\\n`");
        assert!(ends_with_blank_line(&text, 8), "after `b\\n  \\n`");
        assert!(!ends_with_blank_line(&text, 10), "after `c\\n`");
        assert!(!ends_with_blank_line(&text, 2), "after `a\\n`");
        assert!(!ends_with_blank_line(&text, 1));
    }

    /// The list `raw` with the items at `slots` rebuilt from `pieces`.
    fn spliced(raw: &str, slots: &[&str], kind: Asides, pieces: &[Piece], gap: &str) -> String {
        let slots: Vec<Range<usize>> = slots
            .iter()
            .map(|slot| {
                let at = raw.find(slot).unwrap();
                at..at + slot.len()
            })
            .collect();
        List::read(&Text::new(raw), 0..raw.len(), &slots, kind, "\n").splice(pieces, gap)
    }

    #[test]
    fn splice_keeps_gaps_of_old_items() {
        let raw = "p1 ;\n  p2 ;  # c\n  p3";
        let spliced =
            |pieces: &[Piece]| spliced(raw, &["p1", "p2", "p3"], Asides::Hash, pieces, " ;\n  ");
        assert_eq!(
            spliced(&[Piece::Keep(0), Piece::Keep(2), Piece::New("p4".into())]),
            "p1 ;  # c\n  p3 ;\n  p4"
        );
        assert_eq!(
            spliced(&[Piece::Replace(1, "q".into()), Piece::Keep(2)]),
            "q ;  # c\n  p3"
        );
        assert_eq!(spliced(&[]), "# c\n");
    }

    #[test]
    fn splice_keeps_xml_asides_once() {
        let raw = "\n  <!-- a -->\n  <x/> <!-- x -->\n  <?p?><!-- y\n -->\n  <y/><!-- e -->";
        let gap = " <!-- x -->\n  <?p?><!-- y\n -->\n  ";
        let spliced = |pieces: &[Piece]| spliced(raw, &["<x/>", "<y/>"], Asides::Xml, pieces, gap);
        assert_eq!(spliced(&[Piece::Keep(0), Piece::Keep(1)]), raw);
        assert_eq!(
            spliced(&[Piece::New("<n/>".into()), Piece::Keep(0), Piece::Keep(1)]),
            format!("\n  <n/>{raw}")
        );
        assert_eq!(
            spliced(&[Piece::Keep(0), Piece::New("<n/>".into()), Piece::Keep(1)]),
            raw.replace("<!-- x -->", "<!-- x -->\n  <n/>")
        );
        assert_eq!(spliced(&[Piece::Keep(1)]), raw.replace("<x/> ", ""));
        assert_eq!(
            spliced(&[]),
            "\n  <!-- a -->\n  <!-- x -->\n  <?p?><!-- y\n -->\n  <!-- e -->"
        );
    }

    #[test]
    fn columns_count_characters() {
        let raw = "ä\n  äb";
        let text = Text::new(raw);
        assert_eq!(column(&text, raw.len()), 4);
        assert_eq!(end_column(3, "xy"), 5);
        assert_eq!(end_column(3, "x\n  y"), 3);
    }
}
