//! Positions in UTF-16 code units, as JavaScript strings count them, and in UTF-8 bytes, as the syntax layer counts
//! them. The bridge sends UTF-16 positions; everything behind it works with bytes.

/// Minimum byte distance between checkpoints; each checkpoint lies on a character boundary.
const STRIDE: usize = 1024;

/// Converts offsets in one unchanged string using a binary search of checkpoints followed by a scan of
/// roughly one kilobyte. Use [`crate::Text`] for rope-backed source documents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Utf16Index {
    /// `(byte, utf16)` at char boundaries, ascending; the first is `(0, 0)`.
    checkpoints: Vec<(usize, usize)>,
    len: usize,
    len_utf16: usize,
}

impl Utf16Index {
    /// The index of `text`.
    pub fn new(text: &str) -> Utf16Index {
        let mut checkpoints = vec![(0, 0)];
        let mut utf16 = 0;
        let mut next = STRIDE;
        for (byte, c) in text.char_indices() {
            if byte >= next {
                checkpoints.push((byte, utf16));
                next = byte + STRIDE;
            }
            utf16 += c.len_utf16();
        }
        Utf16Index {
            checkpoints,
            len: text.len(),
            len_utf16: utf16,
        }
    }

    /// The length of the text in UTF-16 code units.
    pub fn len_utf16(&self) -> usize {
        self.len_utf16
    }

    /// The UTF-16 offset of byte `byte` of `text` (the text of the index); a byte inside a character counts as the
    /// start of that character, a byte beyond the end as the end.
    pub fn to_utf16(&self, text: &str, byte: usize) -> usize {
        let byte = byte.min(self.len);
        let i = self.checkpoints.partition_point(|(b, _)| *b <= byte) - 1;
        let (mut at, mut utf16) = self.checkpoints[i];
        for c in text[at..].chars() {
            if at + c.len_utf8() > byte {
                break;
            }
            at += c.len_utf8();
            utf16 += c.len_utf16();
        }
        utf16
    }

    /// The byte offset of UTF-16 offset `unit` of `text` (the unchanged text of this index); `None` inside a
    /// surrogate pair or beyond the end.
    pub fn to_byte(&self, text: &str, unit: usize) -> Option<usize> {
        if unit > self.len_utf16 {
            return None;
        }
        let i = self.checkpoints.partition_point(|(_, u)| *u <= unit) - 1;
        let (mut at, mut utf16) = self.checkpoints[i];
        for c in text[at..].chars() {
            if utf16 >= unit {
                break;
            }
            at += c.len_utf8();
            utf16 += c.len_utf16();
        }
        (utf16 == unit).then_some(at)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn check(text: &str) {
        let index = Utf16Index::new(text);
        assert_eq!(index.len_utf16(), text.encode_utf16().count());
        for (byte, c) in text.char_indices().chain([(text.len(), ' ')]) {
            let utf16 = text[..byte].encode_utf16().count();
            assert_eq!(index.to_utf16(text, byte), utf16, "byte {byte}");
            assert_eq!(index.to_byte(text, utf16), Some(byte), "unit {utf16}");
            if c.len_utf16() == 2 && byte < text.len() {
                assert_eq!(index.to_byte(text, utf16 + 1), None, "inside a pair");
            }
            for inner in 1..c.len_utf8().min(text.len() - byte.min(text.len())) {
                assert_eq!(index.to_utf16(text, byte + inner), utf16, "inside a char");
            }
        }
        assert_eq!(index.to_byte(text, index.len_utf16() + 1), None);
    }

    #[test]
    fn umlauts_emoji_and_crlf() {
        check("");
        check("Größe\r\nMaß 😀 ok\r\n");
        check(&"äöü😀\r\nx".repeat(600));
    }

    proptest! {
        #[test]
        fn utf16_and_bytes_are_inverse(text in "[a-zäöüß😀🧪\r\n \"<>:]{0,1500}") {
            check(&text);
        }
    }
}
