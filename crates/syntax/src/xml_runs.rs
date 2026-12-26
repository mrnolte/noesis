//! Highlighting of XML (RDF/XML, OWL/XML): runs of a part of the text, lexed from a point where the text is
//! between markup (the start of a node element, or the start of the text). Capture names are those of the
//! tree-sitter queries, so that a view colors them alike.

use std::ops::Range;

use crate::Highlight;

/// Local names of attributes whose value is an IRI (RDF/XML, OWL/XML, `xml:base`).
const IRI_ATTRIBUTES: [&str; 8] = [
    "about",
    "resource",
    "datatype",
    "ID",
    "IRI",
    "ontologyIRI",
    "versionIRI",
    "base",
];

/// Whether the attribute `name` holds an IRI: by its local name, or as a namespace declaration.
fn is_iri_attribute(name: &str) -> bool {
    let local = name.rsplit(':').next().unwrap_or(name);
    name == "xmlns" || name.starts_with("xmlns:") || IRI_ATTRIBUTES.contains(&local)
}

/// The runs of `text`, which starts between markup at byte `base` of the whole text, that overlap `range` (bytes of
/// the whole text), in text order. Lexing stops at the first construct that ends after `text`; a `<` inside an
/// unfinished tag starts the next tag.
pub(crate) fn runs(text: &str, base: usize, range: &Range<usize>) -> Vec<Highlight> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut at = 0;
    let push = |out: &mut Vec<Highlight>, r: Range<usize>, capture: &'static str| {
        let r = r.start + base..r.end + base;
        if r.start < r.end && r.start < range.end && range.start < r.end {
            out.push(Highlight { range: r, capture });
        }
    };
    while at < bytes.len() && at + base < range.end {
        match bytes[at] {
            b'<' => {
                let (end, kind) = markup(text, at);
                let Some(end) = end else {
                    match (kind, text[at + 1..].find('<')) {
                        (Kind::Tag, Some(next)) => {
                            at += 1 + next;
                            continue;
                        }
                        _ => break,
                    }
                };
                match kind {
                    Kind::Comment => push(&mut out, at..end, "comment"),
                    Kind::Cdata => {
                        push(&mut out, at..at + 9, "punctuation.bracket");
                        push(&mut out, at + 9..end - 3, "string");
                        push(&mut out, end - 3..end, "punctuation.bracket");
                    }
                    Kind::Pi | Kind::Declaration => push(&mut out, at..end, "keyword"),
                    Kind::Tag => tag(text, at..end, &mut |r, c| push(&mut out, r, c)),
                }
                at = end;
            }
            b'&' => {
                // A reference is a name up to `;`; any other delimiter ends it.
                let stop = text[at + 1..]
                    .find(|c: char| matches!(c, ';' | '<' | '&') || c.is_ascii_whitespace())
                    .map_or(bytes.len(), |e| at + 1 + e);
                if bytes.get(stop) == Some(&b';') {
                    push(&mut out, at..stop + 1, "constant");
                    at = stop + 1;
                } else {
                    at = stop;
                }
            }
            _ => {
                // Text content, up to the next markup or reference.
                at = text[at..].find(['<', '&']).map_or(bytes.len(), |e| at + e);
            }
        }
    }
    out
}

/// The kind of the markup that starts with the `<` at `at`, and its end if it has one.
fn markup(text: &str, at: usize) -> (Option<usize>, Kind) {
    let rest = &text[at..];
    if rest.starts_with("<!--") {
        (find(text, at + 4, "-->").map(|e| e + 3), Kind::Comment)
    } else if rest.starts_with("<![CDATA[") {
        (find(text, at + 9, "]]>").map(|e| e + 3), Kind::Cdata)
    } else if rest.starts_with("<?") {
        (find(text, at + 2, "?>").map(|e| e + 2), Kind::Pi)
    } else if rest.starts_with("<!") {
        (declaration_end(text, at), Kind::Declaration)
    } else {
        (tag_end(text, at), Kind::Tag)
    }
}

/// The comments of `text`, a whole XML text, in text order; those of a DTD are part of its declaration.
pub(crate) fn comments(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = find(text, at, "<") {
        let (end, kind) = markup(text, start);
        let Some(end) = end else {
            at = start + 1;
            continue;
        };
        if matches!(kind, Kind::Comment) {
            out.push(start..end);
        }
        at = end;
    }
    out
}

#[derive(Clone, Copy)]
enum Kind {
    Comment,
    Cdata,
    Pi,
    Declaration,
    Tag,
}

pub(crate) fn find(text: &str, from: usize, needle: &str) -> Option<usize> {
    text.get(from..)?.find(needle).map(|e| from + e)
}

/// The end of a `<!…>` declaration starting at `at`, past an internal subset in brackets, whose comments and
/// processing instructions are skipped whole.
pub(crate) fn declaration_end(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut i = at + 2;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) => {
                if b == q {
                    quote = None;
                }
            }
            None if depth > 0 && bytes[i..].starts_with(b"<!--") => {
                i = find(text, i + 4, "-->")? + 3;
                continue;
            }
            None if depth > 0 && bytes[i..].starts_with(b"<?") => {
                i = find(text, i + 2, "?>")? + 2;
                continue;
            }
            None => match b {
                b'"' | b'\'' => quote = Some(b),
                b'[' => depth += 1,
                b']' => depth = depth.saturating_sub(1),
                b'>' if depth == 0 => return Some(i + 1),
                _ => {}
            },
        }
        i += 1;
    }
    None
}

/// The end of the start or end tag at `at`: the `>` outside quoted attribute values.
pub(crate) fn tag_end(text: &str, at: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (i, b) in text.bytes().enumerate().skip(at + 1) {
        match (quote, b) {
            (Some(q), _) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'>') => return Some(i + 1),
            (None, b'<') => return None,
            _ => {}
        }
    }
    None
}

/// The runs of the tag `text[range]`: brackets, the element name (its prefix as a namespace), attribute names and
/// values.
fn tag(text: &str, range: Range<usize>, push: &mut dyn FnMut(Range<usize>, &'static str)) {
    let bytes = text.as_bytes();
    let is_name =
        |b: u8| !(b.is_ascii_whitespace() || matches!(b, b'=' | b'>' | b'/' | b'"' | b'\''));
    let mut at = range.start + 1;
    if bytes.get(at) == Some(&b'/') {
        at += 1;
    }
    push(range.start..at, "punctuation.bracket");
    let name_end = (at..range.end)
        .find(|&i| !is_name(bytes[i]))
        .unwrap_or(range.end);
    name(text, at..name_end, "tag", push);
    at = name_end;
    let mut attribute = "";
    while at < range.end {
        let b = bytes[at];
        if b.is_ascii_whitespace() {
            at += 1;
        } else if b == b'=' {
            push(at..at + 1, "punctuation.delimiter");
            at += 1;
        } else if b == b'"' || b == b'\'' {
            let end = (at + 1..range.end)
                .find(|&i| bytes[i] == b)
                .map_or(range.end, |e| e + 1);
            let capture = if is_iri_attribute(attribute) {
                "string.special.url"
            } else {
                "string"
            };
            push(at..end, capture);
            at = end;
        } else if b == b'/' || b == b'>' {
            push(at..range.end, "punctuation.bracket");
            break;
        } else {
            let end = (at..range.end)
                .find(|&i| !is_name(bytes[i]))
                .unwrap_or(range.end);
            attribute = &text[at..end];
            name(text, at..end, "attribute", push);
            at = end.max(at + 1);
        }
    }
}

/// A qualified name: its prefix with the colon as a namespace, the rest as `capture`.
fn name(
    text: &str,
    range: Range<usize>,
    capture: &'static str,
    push: &mut dyn FnMut(Range<usize>, &'static str),
) {
    match text[range.clone()].find(':') {
        Some(colon) => {
            push(range.start..range.start + colon + 1, "namespace");
            push(range.start + colon + 1..range.end, capture);
        }
        None => push(range, capture),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colored(text: &str) -> Vec<String> {
        runs(text, 0, &(0..text.len()))
            .into_iter()
            .map(|h| format!("{} {}", h.capture, &text[h.range]))
            .collect()
    }

    fn has(runs: &[String], run: &str) -> bool {
        runs.iter().any(|r| r == run)
    }

    #[test]
    fn xml_runs_mark_names_values_comments_and_references() {
        let text = "<?xml version=\"1.0\"?>\n<!DOCTYPE rdf:RDF [<!ENTITY e \"x>\">]>\n\
                    <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
                    <!-- a > b -->\n<owl:Class rdf:about=\"&e;A\"><rdfs:label>a &amp; <![CDATA[<b>]]></rdfs:label>\
                    </owl:Class>\n</rdf:RDF>\n";
        let runs = colored(text);
        for run in [
            "keyword <?xml version=\"1.0\"?>",
            "keyword <!DOCTYPE rdf:RDF [<!ENTITY e \"x>\">]>",
            "namespace owl:",
            "tag Class",
            "namespace rdf:",
            "attribute about",
            "string.special.url \"&e;A\"",
            "comment <!-- a > b -->",
            "constant &amp;",
            "string <b>",
        ] {
            assert!(has(&runs, run), "{run}: {runs:?}");
        }
    }

    #[test]
    fn runs_stay_in_the_range_and_stop_at_an_unfinished_tag() {
        let text = "<a x=\"1\"/><b y=\"2\"/><c z=\"3";
        let found: Vec<String> = runs(text, 0, &(10..15))
            .into_iter()
            .map(|h| format!("{} {}", h.capture, &text[h.range]))
            .collect();
        assert_eq!(
            found,
            [
                "punctuation.bracket <",
                "tag b",
                "attribute y",
                "punctuation.delimiter ="
            ]
        );
        let all = colored(text);
        assert_eq!(
            all.last().map(String::as_str),
            Some("punctuation.bracket />"),
            "{all:?}"
        );
    }

    #[test]
    fn a_stray_angle_bracket_starts_the_next_tag() {
        let runs = colored("<a x <b y=\"1\"/>");
        assert!(has(&runs, "tag b"), "{runs:?}");
        assert!(has(&runs, "string \"1\""), "{runs:?}");
    }

    #[test]
    fn an_internal_subset_skips_its_comments() {
        let text = "<!DOCTYPE r [<!-- don't ] > --><!ENTITY e \"x\">]><r a=\"&e;\"/>";
        let runs = colored(text);
        assert!(
            has(
                &runs,
                "keyword <!DOCTYPE r [<!-- don't ] > --><!ENTITY e \"x\">]>"
            ),
            "{runs:?}"
        );
        assert!(has(&runs, "tag r"), "{runs:?}");
    }

    #[test]
    fn references_end_at_white_space() {
        let runs = colored("<a>&b\tc; &amp;</a>");
        assert!(!runs.iter().any(|r| r.contains('\t')), "{runs:?}");
        assert!(has(&runs, "constant &amp;"), "{runs:?}");
    }

    #[test]
    fn namespace_declarations_and_version_iris_are_iris() {
        let runs = colored(
            "<Ontology xmlns=\"http://w/\" xmlns:r=\"http://r/\" versionIRI=\"http://v\" r:about=\"x\" a=\"y\"/>",
        );
        for value in ["\"http://w/\"", "\"http://r/\"", "\"http://v\"", "\"x\""] {
            assert!(
                has(&runs, &format!("string.special.url {value}")),
                "{value}: {runs:?}"
            );
        }
        assert!(has(&runs, "string \"y\""), "{runs:?}");
    }
}
