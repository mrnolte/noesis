//! The text of a source document as a rope: an edit makes a new text that shares everything
//! but the edited chunks with the old one, so neither edit nor snapshot copies the text. Positions are byte
//! offsets as everywhere in this crate; lines end at a line feed only, as in [`crate::Position`].

use std::borrow::Cow;
use std::fmt;
use std::ops::Range;

use ropey::Rope;

use crate::tree::Position;

/// A text, cheap to clone and to edit.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Text(Rope);

impl Text {
    /// The text of `text`.
    pub fn new(text: &str) -> Text {
        Text(Rope::from_str(text))
    }

    /// Its length in bytes.
    pub fn len(&self) -> usize {
        self.0.len_bytes()
    }

    /// Whether it is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The bytes in `range`; borrowed where they lie in one chunk. `None` if `range` is out of bounds or splits a
    /// character.
    pub fn get(&self, range: Range<usize>) -> Option<Cow<'_, str>> {
        if range.start > range.end || !self.is_char_boundary(range.start) {
            return None;
        }
        if !self.is_char_boundary(range.end) {
            return None;
        }
        self.0.get_byte_slice(range).map(Cow::from)
    }

    /// The bytes in `range`, like [`Text::get`]; empty if `range` does not fit (callers pass ranges of the text's
    /// own nodes and blocks).
    pub fn slice(&self, range: Range<usize>) -> Cow<'_, str> {
        self.get(range).unwrap_or(Cow::Borrowed(""))
    }

    /// The byte at `offset`, if there is one.
    pub fn byte(&self, offset: usize) -> Option<u8> {
        self.0.get_byte(offset)
    }

    /// Whether `offset` is the start or end of a character (or the end of the text).
    pub fn is_char_boundary(&self, offset: usize) -> bool {
        if offset == self.len() {
            return true;
        }
        match self.0.get_chunk_at_byte(offset) {
            Some((chunk, start, _, _)) => chunk.is_char_boundary(offset - start),
            None => false,
        }
    }

    /// The chunk that holds byte `offset` and the offset where it starts; `None` at or past the end.
    fn chunk_at(&self, offset: usize) -> Option<(&str, usize)> {
        if offset >= self.len() {
            return None;
        }
        self.0
            .get_chunk_at_byte(offset)
            .map(|(chunk, start, _, _)| (chunk, start))
    }

    /// The chunks, in order.
    pub fn chunks(&self) -> impl Iterator<Item = &str> {
        self.0.chunks()
    }

    /// The chunks of `range` (which must fit), in order.
    pub fn chunks_in(&self, range: Range<usize>) -> impl Iterator<Item = &str> {
        self.0
            .get_byte_slice(range)
            .into_iter()
            .flat_map(|slice| slice.chunks())
    }

    /// The zero-based line and byte column of `offset`, clamped to the end of the text.
    pub fn position(&self, offset: usize) -> Position {
        let offset = offset.min(self.len());
        let line = self.0.byte_to_line(offset);
        Position {
            line,
            column: offset - self.0.line_to_byte(line),
        }
    }

    /// The start of the line that holds `offset`.
    pub fn line_start(&self, offset: usize) -> usize {
        let offset = offset.min(self.len());
        self.0.line_to_byte(self.0.byte_to_line(offset))
    }

    /// The end of the line that holds `offset`: the offset of its line feed, or the end of the text.
    pub fn line_end(&self, offset: usize) -> usize {
        let line = self.line_of(offset);
        if line + 1 < self.0.len_lines() {
            self.0.line_to_byte(line + 1) - 1
        } else {
            self.len()
        }
    }

    /// Its length in UTF-16 code units, as JavaScript strings count them (the bridge sends UTF-16 positions).
    pub fn len_utf16(&self) -> usize {
        self.0.len_utf16_cu()
    }

    /// The UTF-16 offset of byte `byte`; a byte inside a character counts as the start of that character, a byte
    /// beyond the end as the end. The rope keeps the counts, so this takes no scan.
    pub fn to_utf16(&self, byte: usize) -> usize {
        self.0
            .char_to_utf16_cu(self.0.byte_to_char(byte.min(self.len())))
    }

    /// The byte offset of UTF-16 offset `unit`; `None` inside a surrogate pair or beyond the end.
    pub fn to_byte(&self, unit: usize) -> Option<usize> {
        if unit > self.len_utf16() {
            return None;
        }
        let char = self.0.utf16_cu_to_char(unit);
        (self.0.char_to_utf16_cu(char) == unit).then(|| self.0.char_to_byte(char))
    }

    /// The tree-sitter input of the text: the bytes from `offset` to the end of their chunk.
    pub(crate) fn input_at(&self, offset: usize) -> &[u8] {
        match self.chunk_at(offset) {
            Some((chunk, start)) => &chunk.as_bytes()[offset - start..],
            None => &[],
        }
    }

    /// The number of line feeds before `offset`.
    pub fn line_of(&self, offset: usize) -> usize {
        self.0.byte_to_line(offset.min(self.len()))
    }

    /// The line of `offset` counted from 1, as messages name it; an offset inside a character counts as its start.
    pub fn line_number(&self, offset: usize) -> usize {
        self.line_of(self.floor_char_boundary(offset)) + 1
    }

    /// The text with `range` replaced by `new`; the old text stays. The range must fit and lie on character
    /// boundaries; [`crate::SyntaxTree::edited`] validates untrusted edits before calling this.
    pub fn edited(&self, range: Range<usize>, new: &str) -> Text {
        let mut rope = self.0.clone();
        let start = rope.byte_to_char(range.start);
        let end = rope.byte_to_char(range.end);
        rope.remove(start..end);
        rope.insert(start, new);
        Text(rope)
    }

    /// The largest character boundary at or before `offset`, at most the length.
    pub fn floor_char_boundary(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.len());
        while !self.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    /// The smallest character boundary at or after `offset`, at most the length.
    pub fn ceil_char_boundary(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.len());
        while !self.is_char_boundary(offset) {
            offset += 1;
        }
        offset
    }

    /// The offset of the first `needle` among the characters that lie wholly in `range`, if any; `needle` must not
    /// be empty. A bound inside a character leaves that character out, so a search limit or a retry one byte on
    /// needs no care for character boundaries. Searches chunk by chunk without copying the range.
    pub fn find_in(&self, range: Range<usize>, needle: &str) -> Option<usize> {
        let range = self.ceil_char_boundary(range.start)..self.floor_char_boundary(range.end);
        if range.start > range.end {
            return None;
        }
        let pattern = needle;
        let needle = needle.as_bytes();
        let mut at = range.start;
        let keep = needle.len() - 1;
        // The last bytes of the chunks before, for a needle across chunk borders, and those with the next chunk's
        // first; reused, as a search goes over thousands of chunks.
        let mut tail: Vec<u8> = Vec::with_capacity(keep);
        let mut seam: Vec<u8> = Vec::with_capacity(2 * keep);
        for chunk in self.chunks_in(range) {
            let bytes = chunk.as_bytes();
            if !tail.is_empty() {
                seam.clear();
                seam.extend_from_slice(&tail);
                seam.extend_from_slice(&bytes[..bytes.len().min(keep)]);
                if let Some(i) = position(&seam, needle) {
                    return Some(at - tail.len() + i);
                }
            }
            if let Some(i) = chunk.find(pattern) {
                return Some(at + i);
            }
            if bytes.len() >= keep {
                tail.clear();
                tail.extend_from_slice(&bytes[bytes.len() - keep..]);
            } else {
                tail.extend_from_slice(bytes);
                tail.drain(..tail.len().saturating_sub(keep));
            }
            at += bytes.len();
        }
        None
    }

    /// The offset of the last `needle` in `range` (which must fit), if any; `needle` must not be empty. Searches
    /// backwards from the end in growing windows, so a needle near the end is found without copying the range.
    pub fn rfind_in(&self, range: Range<usize>, needle: &str) -> Option<usize> {
        let mut size = 256;
        loop {
            let start = self.floor_char_boundary(range.end.saturating_sub(size).max(range.start));
            if let Some(i) = self.get(start..range.end)?.rfind(needle) {
                return Some(start + i);
            }
            if start <= range.start {
                return None;
            }
            size *= 4;
        }
    }

    /// `offset`, clamped to the text, with preceding ASCII spaces, tabs, CR and LF skipped.
    pub fn trim_space_before(&self, offset: usize) -> usize {
        let mut at = offset.min(self.len());
        while at > 0 && matches!(self.byte(at - 1), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            at -= 1;
        }
        at
    }

    /// The lines that start at or after `from` and before the end, in order, each with its offset and its head: its
    /// first `max` bytes before its line feed, cut back to a character boundary. Walks the chunks once instead of
    /// looking each line up in the rope; a head is borrowed unless it crosses a chunk border.
    pub(crate) fn line_heads(&self, from: usize, max: usize) -> LineHeads<'_> {
        let from = from.min(self.len());
        let (mut chunks, chunk_start, _, _) = self.0.chunks_at_byte(from);
        let chunk = chunks.next().unwrap_or_default();
        let starts_line = from == 0 || self.byte(from - 1) == Some(b'\n');
        LineHeads {
            text: self,
            max,
            chunks,
            chunk,
            chunk_start,
            pending: starts_line.then_some(from),
            searched: from,
        }
    }

    /// The whole text as one string; borrowed if it fits in one chunk, copied otherwise.
    pub fn to_contiguous(&self) -> Cow<'_, str> {
        Cow::from(self.0.slice(..))
    }
}

/// The line starts of a text with their heads ([`Text::line_heads`]).
pub(crate) struct LineHeads<'a> {
    text: &'a Text,
    max: usize,
    chunks: ropey::iter::Chunks<'a>,
    /// The chunk that holds `searched`, or the last one.
    chunk: &'a str,
    chunk_start: usize,
    /// The next line start to give, once found.
    pending: Option<usize>,
    /// Where the search for the next line feed goes on.
    searched: usize,
}

impl<'a> LineHeads<'a> {
    /// Moves to the chunk that holds `offset`; `false` if there is none (`offset` is at or past the end).
    fn reach(&mut self, offset: usize) -> bool {
        while offset >= self.chunk_start + self.chunk.len() {
            let Some(next) = self.chunks.next() else {
                return false;
            };
            self.chunk_start += self.chunk.len();
            self.chunk = next;
        }
        true
    }

    /// The head of the line that starts at `at`, which `self.chunk` holds.
    fn head(&self, at: usize) -> Cow<'a, str> {
        let local = at - self.chunk_start;
        let bytes = &self.chunk.as_bytes()[local..];
        let limit = bytes.len().min(self.max);
        let end = match self.chunk[local..].find('\n').filter(|&lf| lf < limit) {
            Some(lf) => lf,
            // The head ends in this chunk: it has `max` bytes, or the chunk ends the text.
            None if limit == self.max
                || (limit == bytes.len()
                    && self.chunk_start + self.chunk.len() == self.text.len()) =>
            {
                limit
            }
            // The head crosses into the next chunks: taken from them, without asking the rope for lines.
            None => {
                let mut head = String::from(&self.chunk[local..]);
                let mut next = self.chunks.clone();
                while head.len() < self.max {
                    let Some(chunk) = next.next() else {
                        break;
                    };
                    match chunk.find('\n') {
                        Some(lf) => {
                            head.push_str(&chunk[..lf]);
                            break;
                        }
                        None => head.push_str(chunk),
                    }
                }
                let mut end = head.len().min(self.max);
                while !head.is_char_boundary(end) {
                    end -= 1;
                }
                head.truncate(end);
                return Cow::Owned(head);
            }
        };
        let mut end = local + end;
        while !self.chunk.is_char_boundary(end) {
            end -= 1;
        }
        Cow::Borrowed(&self.chunk[local..end])
    }
}

impl<'a> Iterator for LineHeads<'a> {
    type Item = (usize, Cow<'a, str>);

    fn next(&mut self) -> Option<(usize, Cow<'a, str>)> {
        loop {
            if let Some(at) = self.pending.take() {
                if !self.reach(at) {
                    return None;
                }
                self.searched = at;
                return Some((at, self.head(at)));
            }
            if !self.reach(self.searched) {
                return None;
            }
            // The search may start inside a character (`from`); a line feed is never part of one.
            let mut local = self.searched - self.chunk_start;
            while !self.chunk.is_char_boundary(local) {
                local += 1;
            }
            match self.chunk[local..].find('\n') {
                Some(lf) => self.pending = Some(self.chunk_start + local + lf + 1),
                None => self.searched = self.chunk_start + self.chunk.len(),
            }
        }
    }
}

/// The offset of the first `needle` in `haystack`.
fn position(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

impl Text {
    /// The bytes in `range` (which must fit) as a [`Src`]: one string, indexed by offsets into this text.
    pub(crate) fn window(&self, range: Range<usize>) -> Src<'_> {
        Src {
            base: range.start,
            text: self.slice(range),
        }
    }

    /// The indices of the `len` ranges `range(0)`, `range(1)`, … (in text order, not overlapping) in which `needle`
    /// (not empty) starts: one search over the text, not one per range, spread over the cores for a large text. A
    /// `needle` that starts in a range and ends after it counts for it.
    pub(crate) fn ranges_with(
        &self,
        len: usize,
        range: impl Fn(usize) -> Range<usize> + Sync,
        needle: &str,
    ) -> Vec<usize> {
        self.ranges_with_on(crate::parallel::threads(), len, range, needle)
    }

    /// [`Text::ranges_with`] on up to `threads` threads.
    fn ranges_with_on(
        &self,
        threads: usize,
        len: usize,
        range: impl Fn(usize) -> Range<usize> + Sync,
        needle: &str,
    ) -> Vec<usize> {
        debug_assert!(!needle.is_empty(), "an empty needle");
        let Some(last) = len.checked_sub(1) else {
            return Vec::new();
        };
        let (first, end) = (range(0).start, range(last).end);
        if threads <= 1 || end.saturating_sub(first) < PARALLEL_SEARCH {
            return self.ranges_with_in(0..len, &range, needle);
        }
        // Parts of about the same number of bytes, each from the first range that starts at its share on.
        let share = (end - first).div_ceil(threads);
        let mut bounds: Vec<usize> = (0..threads)
            .map(|n| first_where(len, |i| range(i).start >= first + n * share))
            .collect();
        bounds.push(len);
        bounds.dedup();
        let range = &range;
        std::thread::scope(|scope| {
            let handles: Vec<_> = bounds
                .windows(2)
                .map(|w| {
                    let part = w[0]..w[1];
                    (
                        part.clone(),
                        scope.spawn(move || self.ranges_with_in(part, range, needle)),
                    )
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|(part, handle)| {
                    handle
                        .join()
                        .unwrap_or_else(|_| self.ranges_with_in(part, range, needle))
                })
                .collect()
        })
    }

    /// [`Text::ranges_with`] for the ranges `which` (not empty), on this thread.
    fn ranges_with_in(
        &self,
        which: Range<usize>,
        range: &impl Fn(usize) -> Range<usize>,
        needle: &str,
    ) -> Vec<usize> {
        let mut out = Vec::new();
        if which.is_empty() {
            return out;
        }
        let last = range(which.end - 1).end;
        // A needle that starts in the last range ends at most here.
        let reach = (last + needle.len() - 1).min(self.len());
        let mut at = range(which.start).start;
        while let Some(found) = self.find_in(at..reach, needle).filter(|&f| f < last) {
            let i = which.start + first_where(which.len(), |i| range(which.start + i).end > found);
            match (i < which.end).then(|| range(i)) {
                Some(r) if r.start <= found => {
                    out.push(i);
                    at = r.end.max(found + 1);
                }
                _ => at = found + 1,
            }
        }
        out
    }
}

/// Text bytes below which [`Text::ranges_with`] searches on one thread.
const PARALLEL_SEARCH: usize = 4 << 20;

/// The first of `0..len` for which `holds` holds, `holds` holding for a suffix of them; `len` if for none.
fn first_where(len: usize, holds: impl Fn(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (0, len);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if holds(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}

/// A region of a text as one string, indexed by offsets into the whole text: code that reads a region with
/// positions in the text (the XML index, its elements) works on it as on a `&str`. Indexing outside the region
/// panics, like indexing a `&str` out of bounds.
pub(crate) struct Src<'a> {
    base: usize,
    text: Cow<'a, str>,
}

impl<'a> Src<'a> {
    /// All of `text`.
    pub(crate) fn whole(text: &'a str) -> Src<'a> {
        Src {
            base: 0,
            text: Cow::Borrowed(text),
        }
    }

    /// The end of the region.
    pub(crate) fn len(&self) -> usize {
        self.base + self.text.len()
    }

    /// The start of the region.
    pub(crate) fn start(&self) -> usize {
        self.base
    }

    /// Whether the region starts with `prefix`.
    pub(crate) fn starts_with(&self, prefix: &str) -> bool {
        self.text.starts_with(prefix)
    }
}

impl Src<'static> {
    /// The region `range` of `src` with `before` in the bytes right before it, which are not read from `src`: a
    /// reader that needs the text before a region (an open element) sees it there, and positions in the region stay
    /// those of the text. `range` must start at least `before.len()` bytes into the text.
    pub(crate) fn opened(before: &str, src: &Src<'_>, range: Range<usize>) -> Src<'static> {
        Src {
            base: range.start - before.len(),
            text: Cow::Owned(format!("{before}{}", &src[range])),
        }
    }
}

impl std::ops::Index<Range<usize>> for Src<'_> {
    type Output = str;

    fn index(&self, range: Range<usize>) -> &str {
        &self.text[range.start - self.base..range.end - self.base]
    }
}

impl<'a> tree_sitter::TextProvider<&'a [u8]> for &'a Text {
    type I = std::vec::IntoIter<&'a [u8]>;

    fn text(&mut self, node: tree_sitter::Node<'_>) -> Self::I {
        self.chunks_in(node.byte_range())
            .map(str::as_bytes)
            .collect::<Vec<_>>()
            .into_iter()
    }
}

impl From<&str> for Text {
    fn from(text: &str) -> Text {
        Text::new(text)
    }
}

impl From<String> for Text {
    fn from(text: String) -> Text {
        Text::new(&text)
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for chunk in self.chunks() {
            f.write_str(chunk)?;
        }
        Ok(())
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.to_contiguous(), f)
    }
}

impl PartialEq<str> for Text {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for Text {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl PartialEq<String> for Text {
    fn eq(&self, other: &String) -> bool {
        self.0 == other.as_str()
    }
}

impl PartialEq<Text> for &str {
    fn eq(&self, other: &Text) -> bool {
        other == self
    }
}

impl PartialEq<Text> for String {
    fn eq(&self, other: &Text) -> bool {
        other == self
    }
}

/// [`Text::line_number`] for a string that is no [`Text`].
pub(crate) fn line_number_in(text: &str, offset: usize) -> usize {
    text.as_bytes()[..offset.min(text.len())]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    // Above and below the size from which the search is spread over threads, with needles across range and chunk
    // borders and characters over U+FFFF around them.
    #[test]
    fn ranges_with_finds_the_ranges_a_search_in_each_finds() {
        let unit = "<a>ex:b</a>
😀x😀e
";
        for (repeat, steps) in [
            (3, &[7, 13][..]),
            (2 * PARALLEL_SEARCH / unit.len(), &[40, 4096][..]),
        ] {
            let text = Text::new(&format!("{}ex", unit.repeat(repeat)));
            let len = text.len();
            for &step in steps {
                // Ranges of `step` bytes with a gap of one byte after every third.
                let mut ranges = Vec::new();
                let mut at = 0;
                while at < len {
                    let end = text
                        .floor_char_boundary(at + step)
                        .max(text.ceil_char_boundary(at + 1));
                    ranges.push(at..end.min(len));
                    at = text.ceil_char_boundary(end + usize::from(ranges.len() % 3 == 0));
                }
                for needle in ["ex:", "😀e", "x", "absent"] {
                    let found = text.ranges_with_on(4, ranges.len(), |i| ranges[i].clone(), needle);
                    // A needle that starts in the range ends at most this far after it.
                    let reach = |r: &Range<usize>| (r.end + needle.len() - 1).min(len);
                    let each: Vec<usize> = (0..ranges.len())
                        .filter(|&i| {
                            text.find_in(ranges[i].start..reach(&ranges[i]), needle)
                                .is_some_and(|f| f < ranges[i].end)
                        })
                        .collect();
                    assert_eq!(found, each, "{repeat} × unit, step {step}, {needle:?}");
                }
            }
        }
    }

    #[test]
    fn positions_from_rope_match_string() {
        let text = "ab\r\nä\nc";
        let rope = Text::new(text);
        for (offset, line, column) in [
            (0, 0, 0),
            (3, 0, 3),
            (4, 1, 0),
            (6, 1, 2),
            (7, 2, 0),
            (8, 2, 1),
        ] {
            assert_eq!(rope.position(offset), Position { line, column }, "{offset}");
        }
        // A lone carriage return or other Unicode line breaks end no line.
        let rope = Text::new("a\rb\u{2028}c\nd");
        assert_eq!(rope.position(8), Position { line: 1, column: 0 });
    }

    /// The UTF-16 offsets of the rope against counting in the string, as `Utf16Index` is checked.
    fn check_utf16(text: &str) {
        let rope = Text::new(text);
        assert_eq!(rope.len_utf16(), text.encode_utf16().count());
        for (byte, c) in text.char_indices().chain([(text.len(), ' ')]) {
            let utf16 = text[..byte].encode_utf16().count();
            assert_eq!(rope.to_utf16(byte), utf16, "byte {byte}");
            assert_eq!(rope.to_byte(utf16), Some(byte), "unit {utf16}");
            if c.len_utf16() == 2 && byte < text.len() {
                assert_eq!(rope.to_byte(utf16 + 1), None, "inside a pair");
            }
            for inner in 1..c.len_utf8().min(text.len() - byte.min(text.len())) {
                assert_eq!(rope.to_utf16(byte + inner), utf16, "inside a char");
            }
        }
        assert_eq!(rope.to_byte(rope.len_utf16() + 1), None);
    }

    #[test]
    fn utf16_offsets_from_rope_match_string() {
        check_utf16("");
        check_utf16("Größe\r\nMaß 😀 ok\r\n");
        check_utf16(&"äöü😀\r\nx".repeat(600));
    }

    proptest::proptest! {
        #[test]
        fn utf16_offsets_from_rope_match_string_any(text in "[a-zäöüß😀🧪\r\n \"<>:]{0,1500}") {
            check_utf16(&text);
        }
    }

    #[test]
    fn rope_edit_slices_and_boundaries() {
        let text = Text::new("hällo welt");
        assert!(!text.is_char_boundary(2));
        assert_eq!(text.get(1..2), None);
        assert_eq!(text.slice(0..3), "hä");
        // `ä` takes two bytes: `welt` is 7..11.
        let edited = text.edited(7..11, "Rust");
        assert_eq!(edited, "hällo Rust");
        assert_eq!(text, "hällo welt", "the old text stays");
        assert_eq!(edited.find_in(0..edited.len(), "Rust"), Some(7));
    }

    /// The line starts before the end of `raw` at or after `from`, each with its first `max` bytes before its line
    /// feed, cut back to a character boundary.
    fn line_heads_by_hand(raw: &str, from: usize, max: usize) -> Vec<(usize, String)> {
        (from..raw.len())
            .filter(|&at| at == 0 || raw.as_bytes()[at - 1] == b'\n')
            .map(|at| {
                let line_end = raw[at..].find('\n').map_or(raw.len(), |i| at + i);
                let mut end = line_end.min(at + max);
                while !raw.is_char_boundary(end) {
                    end -= 1;
                }
                (at, raw[at..end].to_owned())
            })
            .collect()
    }

    proptest::proptest! {
        #[test]
        fn line_heads_equal_the_lines_cut_by_hand(
            lines in proptest::collection::vec("[a-zä😀\r <>]{0,90}", 0..120),
            from_permille in 0usize..=1000,
            max in 0usize..100,
        ) {
            let raw = lines.join("\n");
            // Built by edits, so the rope has many chunks and lines that cross their borders.
            let mut text = Text::new("");
            for line in &lines {
                let at = text.len();
                text = text.edited(at..at, line);
                let at = text.len();
                text = text.edited(at..at, "\n");
            }
            let text = text.edited(text.len().saturating_sub(1)..text.len(), "");
            proptest::prop_assert_eq!(&text, raw.as_str());
            let from = (raw.len() * from_permille / 1000).min(raw.len());
            let heads: Vec<(usize, String)> = text
                .line_heads(from, max)
                .map(|(at, head)| (at, head.into_owned()))
                .collect();
            proptest::prop_assert_eq!(heads, line_heads_by_hand(&raw, from, max));
        }
    }

    #[test]
    fn line_heads_cross_chunk_borders() {
        let raw: String = (0..1500)
            .map(|i| format!("{}<l😀{i}>\r\n", "ä".repeat(i % 37)))
            .collect();
        let text = Text::new(&raw);
        assert!(
            text.chunks().count() > 20,
            "{} chunks",
            text.chunks().count()
        );
        for max in [1, 7, 64, 256] {
            // Also from inside a character: the emoji of the line at the middle.
            let inside = raw.match_indices('😀').nth(750).map_or(0, |(i, _)| i + 1);
            for from in [0, 1, 999, raw.len() / 2, inside, raw.len() - 1, raw.len()] {
                let heads: Vec<(usize, String)> = text
                    .line_heads(from, max)
                    .map(|(at, head)| (at, head.into_owned()))
                    .collect();
                assert_eq!(heads, line_heads_by_hand(&raw, from, max), "{from} {max}");
            }
        }
    }

    #[test]
    fn line_number_counts_from_one_on_char_boundaries() {
        // `𝄞` takes bytes 3..7; a line feed belongs to the line it ends.
        let raw = "a\r\n𝄞b\nc";
        let text = Text::new(raw);
        for (offset, line) in [(0, 1), (2, 1), (3, 2), (5, 2), (8, 2), (9, 3), (100, 3)] {
            assert_eq!(text.line_number(offset), line, "{offset}");
        }
        for offset in 0..=raw.len() + 1 {
            assert_eq!(
                line_number_in(raw, offset),
                text.line_number(offset),
                "{offset}"
            );
        }
    }
}
