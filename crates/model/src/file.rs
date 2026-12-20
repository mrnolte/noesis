//! What the model knows about the file of a document: content hash, byte order mark, line ends and encoding.

use std::fmt;

/// UTF-8 encoding of U+FEFF.
const BOM: &[u8] = b"\xEF\xBB\xBF";

/// A BLAKE3 hash of the bytes of a file.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ContentHash([u8; 32]);

impl ContentHash {
    /// The hash of `bytes`.
    pub fn of(bytes: &[u8]) -> ContentHash {
        ContentHash(*blake3::hash(bytes).as_bytes())
    }

    /// The hash written as by its [`Display`](fmt::Display): 64 lowercase hex digits; `None` for anything else.
    pub fn parse(text: &str) -> Option<ContentHash> {
        let digit = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        };
        if text.len() != 64 {
            return None;
        }
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(text.as_bytes().chunks(2)) {
            *byte = digit(pair[0])? << 4 | digit(pair[1])?;
        }
        Some(ContentHash(bytes))
    }

    /// The 32 bytes of the hash.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ContentHash({self})")
    }
}

/// The line end a file uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineEnd {
    /// `\n`; also for a file without any line break.
    #[default]
    Lf,
    /// `\r\n`.
    CrLf,
}

impl LineEnd {
    /// The line end used by most line breaks of `bytes`; [`LineEnd::Lf`] on a tie or without line breaks.
    pub fn of(bytes: &[u8]) -> LineEnd {
        let mut count = LineEndCount::default();
        count.feed(bytes);
        count.line_end()
    }

    /// The characters of the line end.
    pub fn as_str(self) -> &'static str {
        match self {
            LineEnd::Lf => "\n",
            LineEnd::CrLf => "\r\n",
        }
    }
}

/// Counts line breaks over bytes given in pieces; a `\r\n` may span two pieces.
#[derive(Default)]
struct LineEndCount {
    lf: usize,
    crlf: usize,
    last: Option<u8>,
}

impl LineEndCount {
    fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if b == b'\n' {
                self.lf += 1;
                if self.last == Some(b'\r') {
                    self.crlf += 1;
                }
            }
            self.last = Some(b);
        }
    }

    fn line_end(&self) -> LineEnd {
        if self.crlf > self.lf - self.crlf {
            LineEnd::CrLf
        } else {
            LineEnd::Lf
        }
    }
}

/// The character encoding of a file.
///
/// Saving supports only UTF-8, with or without a byte order mark. Other encodings are recorded so saving can
/// refuse them rather than silently converting the file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Encoding {
    /// UTF-8.
    #[default]
    Utf8,
    /// ASCII, as an XML declaration names it: read as UTF-8, of which it is a part, but a file holds no other byte.
    Ascii,
    /// UTF-16, little endian.
    Utf16Le,
    /// UTF-16, big endian.
    Utf16Be,
    /// An XML declaration names this encoding, which is neither UTF-8 nor ASCII.
    Declared(String),
    /// An XML declaration starts but does not end within the first [`DECLARATION_LIMIT`] bytes.
    Unknown,
}

impl Encoding {
    /// The encoding of `bytes`: a UTF-16 byte order mark, UTF-16 text starting with `<`, or the encoding of an
    /// XML declaration at the start; UTF-8 otherwise.
    pub fn of(bytes: &[u8]) -> Encoding {
        let mut scan = EncodingScan::default();
        scan.feed(bytes);
        scan.finish()
    }

    /// Whether Noesis can save a file in this encoding.
    pub fn is_supported(&self) -> bool {
        matches!(self, Encoding::Utf8 | Encoding::Ascii)
    }

    /// Whether the UTF-8 `bytes` hold only what the encoding they declare themselves can: a declared ASCII holds no
    /// byte beyond it after a byte order mark. Other declarations are not checked here; saving refuses a file
    /// loaded in them before.
    pub fn check_declared(bytes: &[u8]) -> Result<(), OutsideEncoding> {
        let encoding = Encoding::of(bytes);
        if encoding != Encoding::Ascii {
            return Ok(());
        }
        let body = bytes.strip_prefix(BOM).unwrap_or(bytes);
        match body.iter().position(|b| !b.is_ascii()) {
            None => Ok(()),
            Some(at) => Err(OutsideEncoding {
                character: String::from_utf8_lossy(&body[at..])
                    .chars()
                    .next()
                    .unwrap_or(char::REPLACEMENT_CHARACTER),
                encoding,
            }),
        }
    }
}

/// A character bytes hold that the encoding they declare cannot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideEncoding {
    /// The encoding the bytes declare.
    pub encoding: Encoding,
    /// The first character it cannot hold.
    pub character: char,
}

impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Encoding::Utf8 => f.write_str("UTF-8"),
            Encoding::Ascii => f.write_str("US-ASCII"),
            Encoding::Utf16Le => f.write_str("UTF-16LE"),
            Encoding::Utf16Be => f.write_str("UTF-16BE"),
            Encoding::Declared(name) => f.write_str(name),
            Encoding::Unknown => f.write_str("unknown"),
        }
    }
}

/// The bytes at the start of a file that an XML declaration may span.
const DECLARATION_LIMIT: usize = 4096;

/// Detects the encoding of bytes given in pieces. It keeps at most [`DECLARATION_LIMIT`] bytes and decides as soon
/// as they suffice, so the result does not depend on how the bytes are cut.
#[derive(Default)]
struct EncodingScan {
    head: Vec<u8>,
    decided: Option<Encoding>,
}

impl EncodingScan {
    fn feed(&mut self, bytes: &[u8]) {
        if self.decided.is_some() {
            return;
        }
        let take = bytes.len().min(DECLARATION_LIMIT - self.head.len());
        self.head.extend_from_slice(&bytes[..take]);
        self.decided = decide(&self.head, false);
    }

    fn finish(self) -> Encoding {
        self.decided
            .or_else(|| decide(&self.head, true))
            .unwrap_or_default()
    }
}

/// The encoding that `head`, the start of a file, determines; `None` while more bytes could change it. `at_end`:
/// the file has no more bytes.
fn decide(head: &[u8], at_end: bool) -> Option<Encoding> {
    // The start may still grow into one of `marks`.
    let open = |marks: &[&[u8]]| {
        !at_end
            && marks
                .iter()
                .any(|mark| head.len() < mark.len() && mark.starts_with(head))
    };
    match head {
        [0xFF, 0xFE, ..] | [b'<', 0, ..] => return Some(Encoding::Utf16Le),
        [0xFE, 0xFF, ..] | [0, b'<', ..] => return Some(Encoding::Utf16Be),
        _ if open(&[b"\xFF\xFE", b"\xFE\xFF", b"<\0", b"\0<", BOM]) => return None,
        _ => {}
    }
    let body = head.strip_prefix(BOM).unwrap_or(head);
    if !at_end && body.len() < b"<?xml".len() && b"<?xml".starts_with(body) {
        return None;
    }
    let Some(declaration) = body.strip_prefix(b"<?xml") else {
        return Some(Encoding::Utf8);
    };
    match declaration.windows(2).position(|w| w == b"?>") {
        Some(end) => Some(match declared_encoding(&declaration[..end]) {
            Some(name) if is_ascii_name(&name) => Encoding::Ascii,
            Some(name) if !is_utf8_name(&name) => Encoding::Declared(name),
            _ => Encoding::Utf8,
        }),
        None if head.len() >= DECLARATION_LIMIT => Some(Encoding::Unknown),
        // An unfinished declaration at the end of the file declares nothing.
        None if at_end => Some(Encoding::Utf8),
        None => None,
    }
}

/// The value of `encoding="…"` in the pseudo-attributes of an XML declaration.
fn declared_encoding(declaration: &[u8]) -> Option<String> {
    let decl = std::str::from_utf8(declaration).ok()?;
    let after = &decl[decl.find("encoding")? + "encoding".len()..];
    let after = after.trim_start().strip_prefix('=')?.trim_start();
    let quote = after.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let value = &after[1..];
    Some(value[..value.find(quote)?].to_owned())
}

fn is_utf8_name(name: &str) -> bool {
    ["utf-8", "utf8"]
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
}

/// Whether `name` names ASCII.
fn is_ascii_name(name: &str) -> bool {
    ["us-ascii", "ascii"]
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
}

/// The state of the file of a document as last read or written: what saving must keep and how it
/// recognizes changes by others and its own writes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileState {
    /// The hash of the file's bytes.
    pub hash: ContentHash,
    /// Whether the file starts with a UTF-8 byte order mark.
    pub bom: bool,
    /// The prevailing line end.
    pub line_end: LineEnd,
    /// The character encoding.
    pub encoding: Encoding,
}

impl FileState {
    /// The state of a file holding `bytes`.
    pub fn of(bytes: &[u8]) -> FileState {
        FileState::of_chunks([bytes])
    }

    /// Whether a file holding `bytes` is the file this state describes: the file watcher uses it to tell its own
    /// writes from changes by others.
    pub fn matches(&self, bytes: &[u8]) -> bool {
        self.matches_chunks([bytes])
    }

    /// Like [`FileState::of`], for a file whose bytes are `chunks` one after the other: a text kept in pieces is
    /// not copied (a source text is a rope).
    pub fn of_chunks<'a>(chunks: impl IntoIterator<Item = &'a [u8]>) -> FileState {
        let mut hasher = blake3::Hasher::new();
        let mut start: Vec<u8> = Vec::with_capacity(BOM.len());
        let mut line_ends = LineEndCount::default();
        let mut encoding = EncodingScan::default();
        for chunk in chunks {
            hasher.update(chunk);
            let take = chunk.len().min(BOM.len() - start.len());
            start.extend_from_slice(&chunk[..take]);
            line_ends.feed(chunk);
            encoding.feed(chunk);
        }
        FileState {
            hash: ContentHash(*hasher.finalize().as_bytes()),
            bom: start == BOM,
            line_end: line_ends.line_end(),
            encoding: encoding.finish(),
        }
    }

    /// Like [`FileState::matches`], for bytes in `chunks`.
    pub fn matches_chunks<'a>(&self, chunks: impl IntoIterator<Item = &'a [u8]>) -> bool {
        let mut hasher = blake3::Hasher::new();
        for chunk in chunks {
            hasher.update(chunk);
        }
        ContentHash(*hasher.finalize().as_bytes()) == self.hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_hash_reads_back_from_its_text_only() {
        let hash = ContentHash::of(b"x");
        let text = hash.to_string();
        assert_eq!(ContentHash::parse(&text), Some(hash));
        assert_eq!(ContentHash::parse(&text.to_uppercase()), None);
        assert_eq!(ContentHash::parse(&text[1..]), None);
        assert_eq!(ContentHash::parse(&format!("{}g", &text[1..])), None);
        assert_eq!(ContentHash::parse(&format!("+{}", &text[1..])), None);
        assert_eq!(ContentHash::parse(&"é".repeat(32)), None);
    }

    #[test]
    fn line_end_is_the_prevailing_one() {
        assert_eq!(LineEnd::of(b"a\r\nb\r\nc\n"), LineEnd::CrLf);
        assert_eq!(LineEnd::of(b"a\r\nb\nc\n"), LineEnd::Lf);
        assert_eq!(LineEnd::of(b"a\r\nb\n"), LineEnd::Lf);
        assert_eq!(LineEnd::of(b"no line break"), LineEnd::Lf);
        assert_eq!(LineEnd::of(b""), LineEnd::Lf);
    }

    #[test]
    fn file_state_records_bom() {
        let state = FileState::of(b"\xEF\xBB\xBF@prefix : <http://ex/> .\r\n");
        assert!(state.bom);
        assert_eq!(state.line_end, LineEnd::CrLf);
        assert_eq!(state.encoding, Encoding::Utf8);
        assert!(!FileState::of(b"@prefix : <http://ex/> .\n").bom);
    }

    #[test]
    fn unsupported_encoding_is_recognized() {
        assert_eq!(Encoding::of(b"\xFF\xFE<\0?\0"), Encoding::Utf16Le);
        assert_eq!(Encoding::of(b"\xFE\xFF\0<\0?"), Encoding::Utf16Be);
        assert_eq!(Encoding::of(b"<\0?\0x\0"), Encoding::Utf16Le);
        assert_eq!(
            Encoding::of(b"<?xml version=\"1.0\" encoding='ISO-8859-1'?>\n<Ontology/>"),
            Encoding::Declared("ISO-8859-1".to_owned())
        );
        for utf8 in [
            &b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><a/>"[..],
            b"\xEF\xBB\xBF<?xml version=\"1.0\" encoding = \"utf-8\" ?><a/>",
            b"<?xml version=\"1.0\"?><a/>",
            b"Prefix(:=<http://ex/>)",
            b"",
        ] {
            assert_eq!(Encoding::of(utf8), Encoding::Utf8, "{utf8:?}");
        }
        let ascii = "<?xml version=\"1.0\" encoding=\"US-ASCII\"?><a/>";
        assert_eq!(Encoding::of(ascii.as_bytes()), Encoding::Ascii);
        assert_eq!(Encoding::check_declared(ascii.as_bytes()), Ok(()));
        let bom = [BOM, ascii.as_bytes()].concat();
        assert_eq!(Encoding::of(&bom), Encoding::Ascii);
        assert_eq!(Encoding::check_declared(&bom), Ok(()));
        let other = "<?xml version='1.0' encoding='ascii'?><a>Gr\u{f6}\u{df}e</a>";
        assert_eq!(
            Encoding::check_declared(other.as_bytes()),
            Err(OutsideEncoding {
                encoding: Encoding::Ascii,
                character: '\u{f6}'
            })
        );
        assert_eq!(Encoding::check_declared("<a>\u{f6}</a>".as_bytes()), Ok(()));
        assert!(Encoding::Utf8.is_supported());
        assert!(Encoding::Ascii.is_supported());
        assert!(!Encoding::Utf16Le.is_supported());
    }

    /// A declaration that does not end within the bytes the detection looks at.
    fn overlong_declaration() -> Vec<u8> {
        let mut bytes = b"<?xml version=\"1.0\"".to_vec();
        bytes.resize(bytes.len() + 5000, b' ');
        bytes.extend_from_slice(b"encoding=\"ISO-8859-1\"?>\n<Ontology/>");
        bytes
    }

    #[test]
    fn overlong_declaration_leaves_the_encoding_unknown() {
        let bytes = overlong_declaration();
        assert_eq!(Encoding::of(&bytes), Encoding::Unknown);
        assert_eq!(FileState::of(&bytes).encoding, Encoding::Unknown);
        assert_eq!(
            FileState::of_chunks(bytes.chunks(7)).encoding,
            Encoding::Unknown
        );
        assert!(!Encoding::Unknown.is_supported());
    }

    fn content() -> impl Strategy<Value = Vec<u8>> {
        let start = prop_oneof![
            Just(Vec::new()),
            Just(BOM.to_vec()),
            Just(b"\xFF\xFE<\0".to_vec()),
            Just(b"<?xml version=\"1.0\" encoding='ISO-8859-1'?>".to_vec()),
            Just(b"\xEF\xBB\xBF<?xml version=\"1.0\" encoding=\"UTF-8\"?>".to_vec()),
            Just(b"<?xml version=\"1.0\"".to_vec()),
            Just(overlong_declaration()),
        ];
        (
            start,
            proptest::collection::vec(
                prop_oneof![Just(b'\r'), Just(b'\n'), Just(b'a'), any::<u8>()],
                0..64,
            ),
        )
            .prop_map(|(mut start, rest)| {
                start.extend(rest);
                start
            })
    }

    proptest! {
        #[test]
        fn file_state_does_not_depend_on_chunking(
            bytes in content(),
            cuts in proptest::collection::vec(any::<prop::sample::Index>(), 0..6),
        ) {
            let mut cuts: Vec<usize> = cuts.iter().map(|c| c.index(bytes.len() + 1)).collect();
            cuts.sort_unstable();
            let mut chunks = Vec::new();
            let mut from = 0;
            for cut in cuts {
                chunks.push(&bytes[from..cut]);
                from = cut;
            }
            chunks.push(&bytes[from..]);
            prop_assert_eq!(FileState::of_chunks(chunks), FileState::of(&bytes));
        }
    }

    #[test]
    fn state_matches_its_bytes_only() {
        let state = FileState::of(b"Ontology()");
        assert!(state.matches(b"Ontology()"));
        assert!(!state.matches(b"Ontology( )"));
        assert_eq!(state.hash.to_string().len(), 64);
    }
}
