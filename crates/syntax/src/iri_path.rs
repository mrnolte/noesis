//! File paths as IRIs and back: one table of the characters an IRI does not take as they are.

/// What text becomes part of an IRI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Encoding {
    /// A file path: `%`, `#` and `?` are characters of a name.
    Path,
    /// A reference in a catalog, written by hand or by a tool: `%` with two hex digits is an escape already, a lone
    /// `%` a character. In a relative or `file:` reference `#`, `?`, `[` and `]` are characters of a name (a file has
    /// no fragment or query), in a reference of another scheme they are delimiters (an IPv6 host). A Windows drive
    /// (`C:\…`) is a path.
    Reference,
}

/// `text` with the characters an IRI does not take as they are percent-encoded, as `encoding` says. Backslashes
/// are path separators on Windows and in references and become `/`.
pub(crate) fn encode(text: &str, encoding: Encoding) -> String {
    match encoding {
        Encoding::Path => escape(
            text,
            Rules {
                escapes: false,
                names: true,
                separator: cfg!(windows),
            },
        ),
        Encoding::Reference if drive(text) => {
            let path = escape(
                text,
                Rules {
                    escapes: true,
                    names: true,
                    separator: true,
                },
            );
            format!("file:///{path}")
        }
        Encoding::Reference => escape(
            text,
            Rules {
                escapes: true,
                // A one-letter scheme without a separator after it (`c:x`) is a scheme, not a drive.
                names: scheme(text).is_none_or(|s| s.eq_ignore_ascii_case("file")),
                separator: true,
            },
        ),
    }
}

/// How [`escape`] treats the characters that differ between paths and references.
struct Rules {
    /// `%` with two hex digits is an escape already.
    escapes: bool,
    /// `#`, `?`, `[` and `]` are characters of a name, not delimiters of the IRI.
    names: bool,
    /// A backslash separates path segments.
    separator: bool,
}

fn escape(text: &str, rules: Rules) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        match c {
            '\\' if rules.separator => out.push('/'),
            '%' if rules.escapes
                && bytes.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                && bytes.get(i + 2).is_some_and(u8::is_ascii_hexdigit) =>
            {
                out.push('%');
            }
            '#' | '?' | '[' | ']' if !rules.names => out.push(c),
            ' ' | '"' | '%' | '#' | '<' | '>' | '?' | '[' | '\\' | ']' | '^' | '`' | '{' | '|'
            | '}' => {
                out.push_str(&format!("%{:02X}", u32::from(c)));
            }
            _ => out.push(c),
        }
    }
    out
}

/// The `file:` IRI of the absolute path `path`.
pub fn file_iri(path: &str) -> String {
    let encoded = encode(path, Encoding::Path);
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

/// The path of a `file:` IRI (local host only), with the separators of the platform; `None` for other IRIs and for
/// an escape that is no UTF-8.
pub fn file_path(iri: &str) -> Option<String> {
    let rest = iri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let decoded = percent_decode(rest)?;
    // `/C:…` is a Windows drive.
    let bytes = decoded.as_bytes();
    let path = if bytes.len() >= 3 && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
        decoded[1..].to_owned()
    } else {
        decoded
    };
    Some(if cfg!(windows) {
        path.replace('/', "\\")
    } else {
        path
    })
}

/// Whether `text` starts with a Windows drive: a letter, `:` and a separator.
fn drive(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
}

/// The scheme of `text` if it is an absolute IRI reference.
fn scheme(text: &str) -> Option<&str> {
    let (scheme, _) = text.split_once(':')?;
    let mut chars = scheme.chars();
    (chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
    .then_some(scheme)
}

/// `text` with its escapes decoded; `None` if a `%` lacks two hex digits or the bytes are no UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            if !hex.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(text.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An absolute path of the platform from `names`.
    fn path_of(names: &[String]) -> String {
        if cfg!(windows) {
            format!("C:\\{}", names.join("\\"))
        } else {
            format!("/{}", names.join("/"))
        }
    }

    proptest::proptest! {
        #[test]
        fn file_path_reads_back_file_iri(
            names in proptest::collection::vec("[a-z %#?\\[\\]{}^`|\"<>ä😀]{1,8}", 1..4),
        ) {
            let path = path_of(&names);
            let iri = file_iri(&path);
            proptest::prop_assert!(oxiri::Iri::parse(iri.as_str()).is_ok(), "{}", iri);
            proptest::prop_assert_eq!(file_path(&iri), Some(path));
        }
    }

    #[test]
    fn file_iri_encodes_what_a_name_may_hold() {
        let path = path_of(&["a b".into(), "100%#1?.ttl".into()]);
        let iri = file_iri(&path);
        assert!(iri.ends_with("/a%20b/100%25%231%3F.ttl"), "{iri}");
    }

    #[test]
    fn a_backslash_is_a_separator_only_on_windows() {
        let iri = file_iri("/p/a\\b.ttl");
        if cfg!(windows) {
            assert_eq!(iri, "file:///p/a/b.ttl");
        } else {
            assert_eq!(iri, "file:///p/a%5Cb.ttl");
            assert_eq!(file_path(&iri).as_deref(), Some("/p/a\\b.ttl"));
        }
    }

    #[test]
    fn file_path_is_none_for_other_iris() {
        assert_eq!(file_path("http://e/a.ttl"), None);
        assert_eq!(file_path("file://host/a.ttl"), None);
        assert_eq!(file_path("file:///a%ZZ.ttl"), None);
    }
}
