//! Text layout helpers shared by the Turtle and Manchester writers: line ends, columns, removing a block, and
//! rebuilding a list (properties, objects, sections, entries) from its old pieces and new ones.

use std::borrow::Cow;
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

/// One piece of a rebuilt list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    /// The old item at this index, unchanged.
    Keep(usize),
    /// The old item at this index, with new text.
    Replace(usize, String),
    /// A new item.
    New(String),
}

/// The text of a list rebuilt from `pieces`, replacing `text[slots[0].start..slots.last().end]` (the whole list
/// from its first to its last old item). Between two old items stands the gap the text had before the second;
/// before a new item stands `new_gap`, after it the gap before the next old item. Without old items the result is
/// the new items joined by `new_gap`.
pub(crate) fn splice(
    text: &Text,
    slots: &[Range<usize>],
    pieces: &[Piece],
    new_gap: &str,
) -> String {
    let gap_before = |index: usize| -> Cow<'_, str> {
        if index == 0 {
            Cow::Borrowed(new_gap)
        } else {
            text.slice(slots[index - 1].end..slots[index].start)
        }
    };
    let mut out = String::new();
    let mut first = true;
    for piece in pieces {
        let (gap, body): (Cow<'_, str>, Cow<'_, str>) = match piece {
            Piece::Keep(i) => (gap_before(*i), text.slice(slots[*i].clone())),
            Piece::Replace(i, new) => (gap_before(*i), Cow::Borrowed(new)),
            Piece::New(new) => (Cow::Borrowed(new_gap), Cow::Borrowed(new)),
        };
        if !first {
            out.push_str(&gap);
        }
        out.push_str(&body);
        first = false;
    }
    out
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

    #[test]
    fn splice_keeps_gaps_of_old_items() {
        let raw = "p1 ;\n  p2 ;  # c\n  p3";
        let text = Text::new(raw);
        let slots = [0..2, 7..9, 19..21];
        assert_eq!(&raw[slots[2].clone()], "p3");
        let out = splice(
            &text,
            &slots,
            &[Piece::Keep(0), Piece::Keep(2), Piece::New("p4".into())],
            " ;\n  ",
        );
        assert_eq!(out, "p1 ;  # c\n  p3 ;\n  p4");
        let out = splice(
            &text,
            &slots,
            &[Piece::Replace(1, "q".into()), Piece::Keep(2)],
            " ;\n  ",
        );
        assert_eq!(out, "q ;  # c\n  p3");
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
