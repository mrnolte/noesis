//! Writing a whole document through Horned-OWL's writers, and the check every whole-document writer ends in.
//!
//! Byte order mark and line ends are the syntax layer's business (`syntax::apply_file_format`); Horned-OWL writes
//! UTF-8 without byte order mark and with `\n`. Turtle and Manchester Syntax have no writer here; the syntax layer
//! writes them.
//!
//! Whatever writes a whole document hands its bytes to [`read_back`]: an independent reader of the format reads them,
//! and every component of the document must come back; the names of anonymous individuals count only within one text
//! and may be others. Only that makes a [`Written`], and saving a rewritten
//! document or another format takes only a [`Written`], so no writer can skip the check.

use std::panic::{AssertUnwindSafe, catch_unwind};

use horned_owl::curie::PrefixMapping;
use horned_owl::model::ArcAnnotatedComponent;
use horned_owl::ontology::component_mapped::ComponentMappedOntology;

use crate::wellformed::{self, Malformed};
use crate::{ArcStr, Comp, Component, Document, Format, LoadOptions, ParsedOntology, Prefixes};

/// How many lost components an error names.
const NAMED: usize = 5;

/// Why a document could not be written.
#[derive(Debug, thiserror::Error)]
pub enum SerializeError {
    /// Documents in this format are saved from their source text.
    #[error("{0} documents are saved from their source text, not rewritten")]
    NoWriter(Format),
    /// The writer failed.
    #[error("Horned-OWL cannot write the document as {format}: {message}")]
    Write {
        /// The format to write.
        format: Format,
        /// The writer's message.
        message: String,
    },
    /// A malformed component that the format cannot preserve. Correct or delete it before saving.
    #[error("{component} cannot be saved as {format} ({reason}); correct or delete it")]
    NotWritable {
        /// The format to write.
        format: Format,
        /// The component in Functional Syntax, abbreviated with the document's prefixes.
        component: String,
        /// The first structural rule it violates.
        reason: Malformed,
    },
    /// Components the written bytes do not hold: the format cannot express them, or the writer lost them.
    #[error(
        "{format} cannot hold {}{}",
        components.join(", "),
        if *more > 0 { format!(" and {more} more") } else { String::new() }
    )]
    Lost {
        /// The format written.
        format: Format,
        /// The first lost components in Functional Syntax, abbreviated with the document's prefixes.
        components: Vec<String>,
        /// How many more were lost.
        more: usize,
    },
    /// The written bytes do not read back.
    #[error("the {format} written does not read back: {message}")]
    Unreadable {
        /// The format written.
        format: Format,
        /// The reader's message.
        message: String,
    },
}

/// The bytes of a whole document that read back to all of its components. Only [`read_back`] makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written(Vec<u8>);

/// Whether the bytes of a whole document written anew are read back before they count as written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReadBack {
    /// A reader of the format reads them, and every component must come back ([`read_back`]).
    #[default]
    Check,
    /// They count as written as they are: the user turned the check off, and a lost component or text that does
    /// not read goes unnoticed.
    Skip,
}

impl Written {
    /// `bytes` as written, not read back ([`ReadBack::Skip`]).
    pub fn unchecked(bytes: Vec<u8>) -> Written {
        Written(bytes)
    }

    /// The bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// The bytes, taken out.
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// `bytes`, the whole of `document` written as `format`, once a reader of `format` reads every component of the
/// document from them; `imports` are the documents of its import closure, whose declarations the RDF reader needs.
///
/// A component that does not come back fails the check: a malformed one as [`SerializeError::NotWritable`] with the
/// rule it violates, else as [`SerializeError::Lost`].
pub fn read_back(
    format: Format,
    bytes: Vec<u8>,
    document: &Document,
    imports: &[&ParsedOntology],
) -> Result<Written, SerializeError> {
    let options = LoadOptions {
        format: Some(format),
        imports,
        ..LoadOptions::default()
    };
    let prefixes = document.prefixes();
    let mut components: Vec<&Comp> = document.store().iter().map(|(_, comp)| comp).collect();
    // In a fixed order, so that the error names the same component every time.
    components.sort();
    let parsed = match crate::load(&bytes, &options) {
        Ok(parsed) => parsed,
        // A malformed component that does not read back without the others either is the cause.
        Err(err) => {
            let ids = ontology_ids(document);
            let mapping = PrefixMapping::default();
            return Err(components
                .iter()
                .find_map(|comp| {
                    let reason = wellformed::check(comp).into_iter().next()?;
                    (!written_back(format, comp, &ids, &mapping)).then(|| {
                        SerializeError::NotWritable {
                            format,
                            component: describe(comp, prefixes),
                            reason,
                        }
                    })
                })
                .unwrap_or(SerializeError::Unreadable {
                    format,
                    message: err.to_string(),
                }));
        }
    };
    components.retain(|comp| !crate::says_nothing(comp));
    let read: Vec<&Comp> = parsed.components.iter().map(|c| &**c).collect();
    let lost = crate::rdf::missing_from(&components, &read);
    if lost.is_empty() {
        return Ok(Written(bytes));
    }
    if let Some((comp, reason)) = lost
        .iter()
        .find_map(|comp| Some((*comp, wellformed::check(comp).into_iter().next()?)))
    {
        return Err(SerializeError::NotWritable {
            format,
            component: describe(comp, prefixes),
            reason,
        });
    }
    Err(SerializeError::Lost {
        format,
        components: lost
            .iter()
            .take(NAMED)
            .map(|comp| describe(comp, prefixes))
            .collect(),
        more: lost.len().saturating_sub(NAMED),
    })
}

/// The ontology ids of `document`: imports and ontology annotations are written only with one.
fn ontology_ids(document: &Document) -> Vec<Comp> {
    document
        .store()
        .iter()
        .filter(|(_, comp)| matches!(comp.component, Component::OntologyID(_)))
        .map(|(_, comp)| comp.clone())
        .collect()
}

/// The bytes of `document` in `format`, as Horned-OWL writes them, abbreviating IRIs with the document's prefixes;
/// they still have to pass [`read_back`].
///
/// The output is deterministic: writing the same components and prefixes twice gives the same bytes.
pub fn serialize(document: &Document, format: Format) -> Result<Vec<u8>, SerializeError> {
    if matches!(
        format,
        Format::Turtle | Format::NTriples | Format::Manchester
    ) {
        return Err(SerializeError::NoWriter(format));
    }
    let mapping = mapping(document, format);
    let ontology: ComponentMappedOntology<ArcStr, ArcAnnotatedComponent> = document
        .store()
        .iter()
        .map(|(_, comp)| comp.clone())
        .collect();
    write(format, &ontology, &mapping)
}

/// `ontology` written as `format` by Horned-OWL; a panic of the writer is an error too.
fn write(
    format: Format,
    ontology: &ComponentMappedOntology<ArcStr, ArcAnnotatedComponent>,
    mapping: &PrefixMapping,
) -> Result<Vec<u8>, SerializeError> {
    let written = catch_unwind(AssertUnwindSafe(|| {
        let out = Vec::new();
        match format {
            Format::RdfXml => horned_owl::io::rdf::writer::write(out, ontology, Some(mapping)),
            Format::Functional => horned_owl::io::ofn::writer::write(out, ontology, Some(mapping)),
            Format::OwlXml => horned_owl::io::owx::writer::write(out, ontology, Some(mapping)),
            Format::Obo => horned_owl::io::obo::writer::write(out, ontology, Some(mapping)),
            Format::Turtle | Format::NTriples | Format::Manchester => Ok(Vec::new()),
        }
    }));
    match written {
        Ok(Ok(bytes)) => Ok(bytes),
        Ok(Err(err)) => Err(SerializeError::Write {
            format,
            message: err.to_string(),
        }),
        Err(payload) => Err(SerializeError::Write {
            format,
            message: format!(
                "the writer failed unexpectedly: {}",
                crate::load::panic_message(payload.as_ref())
            ),
        }),
    }
}

/// Whether `comp`, written as `format` next to the ontology ids `ids`, reads back as itself.
fn written_back(format: Format, comp: &Comp, ids: &[Comp], mapping: &PrefixMapping) -> bool {
    let ontology: ComponentMappedOntology<ArcStr, ArcAnnotatedComponent> =
        ids.iter().chain(std::iter::once(comp)).cloned().collect();
    let Ok(bytes) = write(format, &ontology, mapping) else {
        return false;
    };
    let options = LoadOptions {
        format: Some(format),
        ..LoadOptions::default()
    };
    crate::load(&bytes, &options).is_ok_and(|parsed| {
        let read: Vec<&Comp> = parsed.components.iter().map(|c| &**c).collect();
        crate::rdf::missing_from(&[comp], &read).is_empty()
    })
}

/// `comp` for a message: in Functional Syntax if that shows it as it is, else as Horned-OWL's value (the writer
/// leaves out or simplifies some malformed components, e.g. `ObjectIntersectionOf` with one operand).
pub fn describe(comp: &Comp, prefixes: &Prefixes) -> String {
    let mapping = prefix_mapping(prefixes);
    if written_back(Format::Functional, comp, &[], &mapping) {
        functional(comp, prefixes)
    } else {
        format!("{:?}", comp.component)
    }
}

/// One component in Functional Syntax, as Horned-OWL writes it, with IRIs abbreviated by `prefixes`: how
/// `noesis diff` shows components. The ontology id is written as `Ontology(<iri> <version>)`.
pub fn functional(comp: &Comp, prefixes: &Prefixes) -> String {
    if let Component::OntologyID(id) = &comp.component {
        let iris: Vec<String> = [&id.iri, &id.viri]
            .into_iter()
            .flatten()
            .map(|iri| format!("<{iri}>"))
            .collect();
        return format!("Ontology({})", iris.join(" "));
    }
    match functional_text(comp, prefixes) {
        Ok(text) => {
            let lines: Vec<&str> = text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            lines.join(" ")
        }
        Err(err) => format!("{:?} (not writable: {err})", comp.component),
    }
}

/// A component other than the ontology id as Horned-OWL writes it into a Functional Syntax document, with IRIs
/// abbreviated by `prefixes`, or why it cannot: the text the syntax layer puts into a document. Line breaks in
/// literals stay; the ontology id has no such text, it is the head of the header.
pub fn functional_text(comp: &Comp, prefixes: &Prefixes) -> Result<String, String> {
    if matches!(comp.component, Component::OntologyID(_)) {
        return Err("the ontology id is the head of the header".to_owned());
    }
    let mapping = prefix_mapping(prefixes);
    let ontology: ComponentMappedOntology<ArcStr, ArcAnnotatedComponent> =
        std::iter::once(comp.clone()).collect();
    let mut out = Vec::new();
    horned_owl::io::ofn::writer::write(&mut out, &ontology, Some(&mapping))
        .map_err(|err| err.to_string())?;
    let text = String::from_utf8_lossy(&out);
    // The component stands between `Ontology(` and the closing `)`.
    let body = text
        .find("Ontology(")
        .map(|start| &text[start + "Ontology(".len()..])
        .and_then(|rest| rest.rfind(')').map(|end| &rest[..end]))
        .unwrap_or(&text);
    Ok(body.trim().to_owned())
}

/// `prefixes` as Horned-OWL's mapping; prefixes it does not accept are left out.
fn prefix_mapping(prefixes: &Prefixes) -> PrefixMapping {
    let mut mapping = PrefixMapping::default();
    for (name, namespace) in prefixes.iter() {
        let _ = mapping.add_prefix(name, namespace);
    }
    mapping
}

/// The prefixes of `document` as Horned-OWL's mapping for writing `format`.
///
/// RDF/XML takes prefixed names only: its writer cannot declare a default namespace and the `xml` prefix is
/// predeclared, so both are left out there.
fn mapping(document: &Document, format: Format) -> PrefixMapping {
    let mut mapping = PrefixMapping::default();
    for (name, namespace) in document.prefixes().iter() {
        let skip = match format {
            Format::RdfXml => name.is_empty() || name == "xml",
            _ => false,
        };
        // Horned-OWL's readers report the default prefix as the name `""` and its writers take it so.
        if !skip && mapping.add_prefix(name, namespace).is_err() {
            tracing::debug!(
                name,
                "prefix not accepted by Horned-OWL; IRIs stay unabbreviated"
            );
        }
    }
    mapping
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LoadOptions, load};

    #[test]
    fn functional_writes_one_component() {
        let text = "@prefix : <http://e/o#> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
            @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
            <http://e/o> a owl:Ontology ; owl:versionIRI <http://e/o/1> .\n\
            :A a owl:Class .\n:B a owl:Class ; rdfs:subClassOf :A .\n";
        let parsed = load(
            text.as_bytes(),
            &LoadOptions {
                format: Some(Format::Turtle),
                ..LoadOptions::default()
            },
        )
        .expect("loads");
        let mut prefixes = Prefixes::default();
        prefixes.set("", "http://e/o#");
        let mut written: Vec<String> = parsed
            .components
            .iter()
            .map(|comp| functional(comp, &prefixes))
            .collect();
        written.sort();
        assert_eq!(
            written,
            vec![
                "Declaration(Class(:A))",
                "Declaration(Class(:B))",
                "Ontology(<http://e/o> <http://e/o/1>)",
                "SubClassOf(:B :A)",
            ]
        );
    }
}
