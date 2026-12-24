//! What the syntax layer adds to a file beside the model: byte order mark and line ends of a canonical rewrite,
//! and the namespaces of an RDF/XML document as its prefixes.

use std::collections::HashMap;

use model::{Format, LineEnd, LoadError, LoadOptions, ParsedOntology};
use quick_xml::events::Event;

use crate::xml::{XmlProblem, dtd_entities, unescape};

/// UTF-8 encoding of U+FEFF.
const BOM: &[u8] = b"\xEF\xBB\xBF";

/// Reads a document without its source text: [`model::load()`], plus for RDF/XML the namespaces declared on the
/// root element as its prefixes, which Horned-OWL's reader does not report. Its writer then abbreviates with them
/// (`rdfs:subClassOf` instead of a namespace declaration on every element).
pub fn load(bytes: &[u8], options: &LoadOptions<'_>) -> Result<ParsedOntology, LoadError> {
    let mut parsed = model::load(bytes, options)?;
    if parsed.format == Format::RdfXml && parsed.prefixes.is_none() {
        parsed.prefixes = Some(rdf_xml_prefixes(bytes));
    }
    Ok(parsed)
}

/// The namespaces declared on the root element of the XML document `bytes`, as `(name, namespace)` in document
/// order; the default namespace has the name `""`. Entities of the internal DTD subset are resolved
/// (`xmlns:owl="&owl;"`); a declaration whose value does not resolve is left out. Empty if the document does not
/// read up to its root element.
pub(crate) fn rdf_xml_prefixes(bytes: &[u8]) -> Vec<(String, String)> {
    let body = bytes.strip_prefix(BOM).unwrap_or(bytes);
    let mut reader = quick_xml::Reader::from_reader(body);
    let mut entities: HashMap<String, String> = HashMap::new();
    loop {
        match reader.read_event() {
            Ok(Event::DocType(doctype)) => {
                entities = dtd_entities(&String::from_utf8_lossy(&doctype));
            }
            Ok(Event::Start(root) | Event::Empty(root)) => {
                let mut prefixes = Vec::new();
                for attr in root.attributes().flatten() {
                    let key = attr.key.as_ref();
                    let name = match key.strip_prefix(b"xmlns") {
                        Some(b"") => "",
                        Some(rest) => match rest.strip_prefix(b":").map(std::str::from_utf8) {
                            Some(Ok(name)) => name,
                            _ => continue,
                        },
                        None => continue,
                    };
                    let value = std::str::from_utf8(&attr.value)
                        .map_err(|err| XmlProblem::Reader(err.to_string()))
                        .and_then(|raw| unescape(raw, &entities));
                    match value {
                        Ok(namespace) => prefixes.push((name.to_owned(), namespace)),
                        Err(err) => tracing::debug!(name, %err, "namespace declaration left out"),
                    }
                }
                return prefixes;
            }
            Ok(Event::Eof) | Err(_) => return Vec::new(),
            Ok(_) => {}
        }
    }
}

/// `bytes`, as Horned-OWL writes a document in `format` (UTF-8 without byte order mark, `\n`), with the byte order
/// mark and line end of the file.
///
/// XML: line breaks in markup and in the white space between elements, not in text, CDATA, or the white space that is
/// all of an element's content: their value would change for a reader that does not normalize line ends. OBO: every
/// line break, as OBO escapes line breaks in values.
/// Functional Syntax: only outside string literals. Turtle and Manchester Syntax are written with
/// the file's line end (the source text, or `write_new`); their line breaks are left as they are.
pub fn apply_file_format(bytes: &[u8], format: Format, bom: bool, line_end: LineEnd) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + bytes.len() / 32 + BOM.len());
    let body = bytes.strip_prefix(BOM).unwrap_or(bytes);
    if bom {
        out.extend_from_slice(BOM);
    }
    let convert = line_end == LineEnd::CrLf;
    match format {
        Format::RdfXml | Format::OwlXml if convert => push_xml_crlf(&mut out, body),
        Format::Obo if convert => {
            push_crlf(&mut out, body, |_| true);
        }
        Format::Functional if convert => {
            let mut in_literal = false;
            let mut escaped = false;
            push_crlf(&mut out, body, |byte| {
                if in_literal {
                    match byte {
                        _ if escaped => escaped = false,
                        b'\\' => escaped = true,
                        b'"' => in_literal = false,
                        _ => {}
                    }
                } else if byte == b'"' {
                    in_literal = true;
                }
                !in_literal
            });
        }
        _ => out.extend_from_slice(body),
    }
    out
}

/// Copies `bytes` to `out` and writes each `\n` not preceded by `\r` as `\r\n` where `outside(byte)` says so;
/// `outside` sees every byte in order.
fn push_crlf(out: &mut Vec<u8>, bytes: &[u8], mut outside: impl FnMut(u8) -> bool) {
    let mut previous = 0;
    for &byte in bytes {
        let convert = outside(byte);
        if byte == b'\n' && previous != b'\r' && convert {
            out.push(b'\r');
        }
        out.push(byte);
        previous = byte;
    }
}

/// What a piece of XML markup is, for telling the white space between elements from content.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Markup {
    StartTag,
    EndTag,
    EmptyTag,
    /// Character data: CDATA.
    Data,
    /// Comments, processing instructions, the document type declaration.
    Other,
}

/// Whether `byte` is XML white space.
fn is_xml_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

/// The end of the markup starting with `<` at `at`, and what it is; the end of `body` if it does not end.
fn markup(body: &[u8], at: usize) -> (usize, Markup) {
    let find = |from: usize, end: &[u8]| {
        body[from..]
            .windows(end.len())
            .position(|w| w == end)
            .map_or(body.len(), |i| from + i + end.len())
    };
    let rest = &body[at..];
    if rest.starts_with(b"<!--") {
        return (find(at, b"-->"), Markup::Other);
    }
    if rest.starts_with(b"<![CDATA[") {
        return (find(at, b"]]>"), Markup::Data);
    }
    if rest.starts_with(b"<?") {
        return (find(at, b"?>"), Markup::Other);
    }
    // A tag or the document type declaration: `>` ends it outside quotes, comments and the internal subset.
    let mut quote = None;
    let mut depth = 0usize;
    let mut i = at;
    while i < body.len() {
        let byte = body[i];
        match quote {
            Some(q) if byte == q => quote = None,
            Some(_) => {}
            None if body[i..].starts_with(b"<!--") && i > at => {
                i = find(i + 4, b"-->");
                continue;
            }
            None => match byte {
                b'"' | b'\'' => quote = Some(byte),
                b'[' => depth += 1,
                b']' => depth = depth.saturating_sub(1),
                b'>' if depth == 0 => {
                    let kind = if rest.starts_with(b"</") {
                        Markup::EndTag
                    } else if rest.starts_with(b"<!") {
                        Markup::Other
                    } else if body[..i].ends_with(b"/") {
                        Markup::EmptyTag
                    } else {
                        Markup::StartTag
                    };
                    return (i + 1, kind);
                }
                _ => {}
            },
        }
        i += 1;
    }
    (body.len(), Markup::Other)
}

/// Copies the XML document `body` to `out` with `\r\n` for the line breaks in markup and in the white space that
/// lays out markup: between two pieces of markup other than CDATA, unless it is all between a start tag and its end
/// tag. White space next to a comment inside text with content counts as layout; written OWL has none.
fn push_xml_crlf(out: &mut Vec<u8>, body: &[u8]) {
    let mut at = 0;
    let mut before = Markup::Other;
    while at < body.len() {
        if body[at] == b'<' {
            let (end, kind) = markup(body, at);
            push_crlf(out, &body[at..end], |_| kind != Markup::Data);
            before = kind;
            at = end;
            continue;
        }
        let end = body[at..]
            .iter()
            .position(|&b| b == b'<')
            .map_or(body.len(), |i| at + i);
        let after = (end < body.len()).then(|| markup(body, end).1);
        let layout = body[at..end].iter().all(|&b| is_xml_space(b))
            && before != Markup::Data
            && after != Some(Markup::Data)
            && !(before == Markup::StartTag && after == Some(Markup::EndTag));
        push_crlf(out, &body[at..end], |_| layout);
        at = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ofn_line_ends_skip_literals() {
        let written = b"Prefix(:=<http://ex/>)\nOntology(<http://ex/o>\nAnnotationAssertion(rdfs:comment :A \"line one\nline \\\"two\\\"\nend\")\n)\n";
        let out = apply_file_format(written, Format::Functional, false, LineEnd::CrLf);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "Prefix(:=<http://ex/>)\r\nOntology(<http://ex/o>\r\nAnnotationAssertion(rdfs:comment :A \"line one\nline \\\"two\\\"\nend\")\r\n)\r\n"
        );
    }

    #[test]
    fn xml_converts_line_breaks_outside_text_once() {
        let written = b"<?xml version=\"1.0\"?>\n<!DOCTYPE a [\n<!-- it's -->\n<!ENTITY e \">\">\n]>\n\
            <a\n x=\">\"\n y='1'>\n<!-- > \n -->\n<b>x\ny</b>\r\n<c> \n </c>\n<d><![CDATA[p\nq]]>\n</d>\n\
            <f>\n<![CDATA[r]]></f>\n<e/>\n</a>\n";
        let expected = b"\xEF\xBB\xBF<?xml version=\"1.0\"?>\r\n<!DOCTYPE a [\r\n<!-- it's -->\r\n\
            <!ENTITY e \">\">\r\n]>\r\n<a\r\n x=\">\"\r\n y='1'>\r\n<!-- > \r\n -->\r\n<b>x\ny</b>\r\n\
            <c> \n </c>\r\n<d><![CDATA[p\nq]]>\n</d>\r\n<f>\n<![CDATA[r]]></f>\r\n<e/>\r\n</a>\r\n";
        for format in [Format::RdfXml, Format::OwlXml] {
            let out = apply_file_format(written, format, true, LineEnd::CrLf);
            assert_eq!(
                String::from_utf8_lossy(&out),
                String::from_utf8_lossy(expected)
            );
        }
    }

    #[test]
    fn lf_files_keep_their_bytes() {
        let written = b"Ontology(\n)\n";
        for format in [
            Format::Functional,
            Format::RdfXml,
            Format::OwlXml,
            Format::Obo,
        ] {
            assert_eq!(
                apply_file_format(written, format, false, LineEnd::Lf),
                written
            );
        }
        assert_eq!(
            apply_file_format(
                b"\xEF\xBB\xBFOntology()",
                Format::Functional,
                false,
                LineEnd::Lf
            ),
            b"Ontology()"
        );
    }

    #[test]
    fn rdf_xml_namespaces_become_prefixes() {
        let xml = "\u{feff}<?xml version=\"1.0\"?>\n\
            <!DOCTYPE rdf:RDF [\n  <!ENTITY owl \"http://www.w3.org/2002/07/owl#\" >\n  <!ENTITY % p 'x'>\n]>\n\
            <!-- comment -->\n\
            <rdf:RDF xmlns=\"http://ex/o#\" xml:base=\"http://ex/o\"\n     xmlns:owl=\"&owl;\"\n     \
            xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:bad=\"&unknown;\"\n     \
            xmlns:c=\"http://ex/&#99;&#x1F3ED;#\" xmlns:nul=\"http://ex/&#0;#\">\n\
            <owl:Ontology rdf:about=\"http://ex/o\" xmlns:inner=\"http://ex/inner#\"/>\n</rdf:RDF>\n";
        assert_eq!(
            rdf_xml_prefixes(xml.as_bytes()),
            vec![
                (String::new(), "http://ex/o#".to_owned()),
                (
                    "owl".to_owned(),
                    "http://www.w3.org/2002/07/owl#".to_owned()
                ),
                (
                    "rdf".to_owned(),
                    "http://www.w3.org/1999/02/22-rdf-syntax-ns#".to_owned()
                ),
                ("c".to_owned(), "http://ex/c\u{1F3ED}#".to_owned()),
            ]
        );
        assert!(rdf_xml_prefixes(b"not xml <").is_empty());
    }
}
