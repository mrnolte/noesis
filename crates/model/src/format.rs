//! Ontology file formats and content-first detection.

use std::fmt;

use horned_owl::io::{ResourceType, detect_format};
use oxrdfio::RdfFormat;

/// A serialization format Noesis reads through Horned-OWL.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// Turtle (`.ttl`).
    Turtle,
    /// N-Triples (`.nt`): Turtle without abbreviations, one triple per line.
    NTriples,
    /// RDF/XML (`.owl`, `.rdf`).
    RdfXml,
    /// Manchester Syntax (`.omn`).
    Manchester,
    /// Functional Syntax (`.ofn`).
    Functional,
    /// OWL/XML (`.owx`).
    OwlXml,
    /// OBO flat file (`.obo`).
    Obo,
}

/// What Noesis knows of a format by name.
struct Entry {
    format: Format,
    /// The name for messages and views.
    name: &'static str,
    /// The file extensions, the usual one first.
    extensions: &'static [&'static str],
    /// Further names a user may call it by (the command line), in lower case.
    names: &'static [&'static str],
    /// The media types a server names it with.
    media_types: &'static [&'static str],
}

/// Every format, in the order of the enum: the one table of what Noesis reads by name.
const FORMATS: [Entry; 7] = [
    Entry {
        format: Format::Turtle,
        name: "Turtle",
        extensions: &["ttl"],
        names: &["turtle"],
        media_types: &["text/turtle", "application/x-turtle"],
    },
    Entry {
        format: Format::NTriples,
        name: "N-Triples",
        extensions: &["nt"],
        names: &["ntriples", "n-triples"],
        media_types: &["application/n-triples"],
    },
    Entry {
        format: Format::RdfXml,
        name: "RDF/XML",
        extensions: &["owl", "rdf"],
        names: &["rdfxml"],
        media_types: &["application/rdf+xml"],
    },
    Entry {
        format: Format::Manchester,
        name: "Manchester Syntax",
        extensions: &["omn"],
        names: &["manchester"],
        media_types: &["text/owl-manchester"],
    },
    Entry {
        format: Format::Functional,
        name: "Functional Syntax",
        extensions: &["ofn"],
        names: &["functional"],
        media_types: &["text/owl-functional"],
    },
    Entry {
        format: Format::OwlXml,
        name: "OWL/XML",
        extensions: &["owx"],
        names: &["owlxml"],
        media_types: &["application/owl+xml"],
    },
    Entry {
        format: Format::Obo,
        name: "OBO",
        extensions: &["obo"],
        names: &[],
        media_types: &[],
    },
];

/// The media type of a `Content-Type` header without its parameters, in lower case (media types are
/// case-insensitive): `Text/Turtle; charset=UTF-8` is `text/turtle`.
pub fn media_type(content_type: &str) -> String {
    content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

impl Format {
    fn entry(self) -> &'static Entry {
        &FORMATS[self as usize]
    }

    fn find(matches: impl Fn(&Entry) -> bool) -> Option<Format> {
        FORMATS
            .iter()
            .find(|entry| matches(entry))
            .map(|entry| entry.format)
    }

    /// The format usually stored under `extension` (without the dot, any case), if any.
    ///
    /// `.owl` maps to RDF/XML, its most common content; detection from the content takes precedence.
    pub fn from_extension(extension: &str) -> Option<Format> {
        let extension = extension.to_ascii_lowercase();
        Format::find(|entry| entry.extensions.contains(&extension.as_str()))
    }

    /// The format a user names with `name` (any case): one of its extensions or further names.
    pub fn from_name(name: &str) -> Option<Format> {
        let name = name.to_ascii_lowercase();
        Format::find(|entry| {
            entry.extensions.contains(&name.as_str()) || entry.names.contains(&name.as_str())
        })
    }

    /// Every name a user may call a format by, extensions first, in the order of the table.
    pub fn names() -> impl Iterator<Item = &'static str> {
        Format::extensions().chain(FORMATS.iter().flat_map(|entry| entry.names.iter().copied()))
    }

    /// The format a server names with the `Content-Type` header `content_type` (parameters and case do not matter),
    /// if Noesis reads it.
    pub fn from_media_type(content_type: &str) -> Option<Format> {
        let media = media_type(content_type);
        Format::find(|entry| entry.media_types.contains(&media.as_str()))
    }

    /// The usual file extension of the format.
    pub fn extension(self) -> &'static str {
        self.entry().extensions.first().copied().unwrap_or_default()
    }

    /// Every extension Noesis reads an ontology from, in the order of the table.
    pub fn extensions() -> impl Iterator<Item = &'static str> {
        FORMATS
            .iter()
            .flat_map(|entry| entry.extensions.iter().copied())
    }

    /// The format's name for messages and views.
    pub fn name(self) -> &'static str {
        self.entry().name
    }

    /// Whether Horned-OWL reads this format through its RDF reader.
    pub fn is_rdf(self) -> bool {
        matches!(self, Format::Turtle | Format::NTriples | Format::RdfXml)
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Detects the format of `bytes`.
///
/// The content decides (`horned_owl::io::detect_format`); `extension` (without the dot) is only a hint used
/// when the content gives no answer. When content and extension disagree, the content wins. N-Triples is Turtle as
/// far as the content tells: the extension tells them apart.
pub fn detect(bytes: &[u8], extension: Option<&str>) -> Option<Format> {
    let by_name = extension.and_then(Format::from_extension);
    match from_content(bytes) {
        Some(Format::Turtle) if by_name == Some(Format::NTriples) => by_name,
        Some(format) => Some(format),
        None => by_name,
    }
}

fn from_content(bytes: &[u8]) -> Option<Format> {
    match detect_format(bytes)? {
        (ResourceType::RDF, Some(RdfFormat::RdfXml)) => Some(Format::RdfXml),
        (ResourceType::RDF, Some(RdfFormat::Turtle | RdfFormat::NTriples)) => Some(Format::Turtle),
        (ResourceType::RDF | ResourceType::OML, _) => None,
        (ResourceType::OMN, _) => Some(Format::Manchester),
        (ResourceType::OFN, _) => Some(Format::Functional),
        (ResourceType::OWX, _) => Some(Format::OwlXml),
        (ResourceType::OBO, _) => Some(Format::Obo),
    }
}

impl logging::LogValue for Format {
    fn log(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_types_name_their_format() {
        assert_eq!(Format::from_media_type("text/turtle"), Some(Format::Turtle));
        assert_eq!(Format::from_media_type("Text/Turtle"), Some(Format::Turtle));
        assert_eq!(
            Format::from_media_type(" TEXT/TURTLE ; charset=UTF-8"),
            Some(Format::Turtle)
        );
        assert_eq!(
            Format::from_media_type("application/x-turtle"),
            Some(Format::Turtle)
        );
        assert_eq!(
            Format::from_media_type("application/n-triples"),
            Some(Format::NTriples)
        );
        assert_eq!(
            Format::from_media_type("Application/RDF+XML"),
            Some(Format::RdfXml)
        );
        assert_eq!(Format::from_media_type("text/html"), None);
        assert_eq!(Format::from_media_type(""), None);
    }

    const RDF_XML: &str = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"/>"#;

    #[test]
    fn detect_content_beats_extension() {
        assert_eq!(
            detect(RDF_XML.as_bytes(), Some("ttl")),
            Some(Format::RdfXml)
        );
        assert_eq!(
            detect(b"Prefix(:=<http://ex/>)\nOntology()", Some("owl")),
            Some(Format::Functional)
        );
        assert_eq!(
            detect(b"Ontology: <http://ex/o>", Some("owx")),
            Some(Format::Manchester)
        );
        assert_eq!(
            detect(b"<?xml version=\"1.0\"?>\n<Ontology/>", Some("owl")),
            Some(Format::OwlXml)
        );
        assert_eq!(
            detect(b"@prefix : <http://ex/> .", Some("omn")),
            Some(Format::Turtle)
        );
        assert_eq!(
            detect(b"format-version: 1.4\n[Term]", None),
            Some(Format::Obo)
        );
    }

    #[test]
    fn detect_falls_back_to_extension() {
        // Turtle without directives whose first statement content detection does not recognise.
        let undetected = b"<http://ex/o> a <http://www.w3.org/2002/07/owl#Ontology> .";
        assert_eq!(detect(undetected, None), None);
        assert_eq!(detect(undetected, Some("ttl")), Some(Format::Turtle));
        assert_eq!(detect(undetected, Some("TTL")), Some(Format::Turtle));
        assert_eq!(detect(undetected, Some("txt")), None);
        // The SPARQL form of the directives is recognised by content (horned-owl#327).
        let sparql_style =
            b"PREFIX : <http://ex/>\n<http://ex/o> a <http://www.w3.org/2002/07/owl#Ontology> .";
        assert_eq!(detect(sparql_style, None), Some(Format::Turtle));
    }

    #[test]
    fn detect_skips_bom() {
        assert_eq!(
            detect("\u{feff}@prefix : <http://ex/> .".as_bytes(), None),
            Some(Format::Turtle)
        );
    }

    #[test]
    fn n_triples_is_told_from_turtle_by_its_extension() {
        let text = b"<http://ex/o> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> \
            <http://www.w3.org/2002/07/owl#Ontology> .\n";
        assert_eq!(detect(text, Some("nt")), Some(Format::NTriples));
        assert_eq!(detect(text, Some("ttl")), Some(Format::Turtle));
        assert_eq!(
            detect(b"@prefix : <http://ex/> .", Some("nt")),
            Some(Format::NTriples)
        );
        // Every format is in the table, with an extension that names it again.
        for format in [
            Format::Turtle,
            Format::NTriples,
            Format::RdfXml,
            Format::Manchester,
            Format::Functional,
            Format::OwlXml,
            Format::Obo,
        ] {
            assert_eq!(Format::from_extension(format.extension()), Some(format));
        }
        assert_eq!(Format::NTriples.extension(), "nt");
        assert!(Format::extensions().any(|ext| ext == "nt"));
    }

    #[test]
    fn extensions() {
        for (ext, format) in [
            ("ttl", Format::Turtle),
            ("nt", Format::NTriples),
            ("owl", Format::RdfXml),
            ("rdf", Format::RdfXml),
            ("omn", Format::Manchester),
            ("ofn", Format::Functional),
            ("owx", Format::OwlXml),
            ("obo", Format::Obo),
        ] {
            assert_eq!(Format::from_extension(ext), Some(format), "{ext}");
        }
        assert_eq!(Format::from_extension("xml"), None);
    }

    #[test]
    fn every_format_is_named_by_its_extensions_and_aliases() {
        let cases = [
            ("ttl", Format::Turtle),
            ("Turtle", Format::Turtle),
            ("nt", Format::NTriples),
            ("ntriples", Format::NTriples),
            ("N-Triples", Format::NTriples),
            ("owl", Format::RdfXml),
            ("rdf", Format::RdfXml),
            ("rdfxml", Format::RdfXml),
            ("omn", Format::Manchester),
            ("manchester", Format::Manchester),
            ("ofn", Format::Functional),
            ("functional", Format::Functional),
            ("owx", Format::OwlXml),
            ("owlxml", Format::OwlXml),
            ("obo", Format::Obo),
        ];
        for (name, format) in cases {
            assert_eq!(Format::from_name(name), Some(format), "{name}");
        }
        for extension in Format::extensions() {
            assert!(Format::from_name(extension).is_some(), "{extension}");
        }
        assert_eq!(Format::from_name("xml"), None);
        assert_eq!(Format::from_name(""), None);
    }

    #[test]
    fn every_format_has_its_row_in_the_table() {
        let all = [
            Format::Turtle,
            Format::NTriples,
            Format::RdfXml,
            Format::Manchester,
            Format::Functional,
            Format::OwlXml,
            Format::Obo,
        ];
        for format in all {
            // A new format fails to compile here until it is listed.
            match format {
                Format::Turtle
                | Format::NTriples
                | Format::RdfXml
                | Format::Manchester
                | Format::Functional
                | Format::OwlXml
                | Format::Obo => {}
            }
            assert_eq!(
                FORMATS[format as usize].format, format,
                "{format:?} in its place"
            );
        }
        assert_eq!(FORMATS.len(), all.len());
    }
}
