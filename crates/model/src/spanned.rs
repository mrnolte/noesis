//! Reading Functional and Manchester Syntax in pieces with the byte range of each component's element: a text cut at
//! block boundaries is read piece by piece, each piece as a document of its own, and each component goes to the
//! block its element lies in.

use std::io::{BufReader, Read};
use std::ops::{ControlFlow, Range};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use horned_owl::error::{HornedError, Location};
use horned_owl::io::omn::reader::Declarations;
use horned_owl::io::{ParserConfiguration, StreamComponent};
use horned_owl::model::{ArcStr, Build};

use crate::Comp;
use crate::format::Format;
use crate::load::panic_message;

/// The data properties and datatypes a Manchester text declares: a reader of a part of the text reads its
/// restrictions with them as in the whole text.
#[derive(Clone, Debug)]
pub struct ManchesterDeclarations(Declarations<ArcStr>);

impl ManchesterDeclarations {
    /// The declarations of the `DataProperty:` and `Datatype:` frames of `document`, a Manchester text; it may be
    /// only the prefix declarations and the heads of these frames.
    pub fn of(document: &str) -> ManchesterDeclarations {
        let build = Build::new_arc();
        ManchesterDeclarations(horned_owl::io::omn::reader::declarations(document, &build))
    }
}

/// Why a reading in pieces stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PieceError {
    /// The byte offset in the input the reader names, if it names one.
    pub offset: Option<usize>,
    /// The reader's message.
    pub message: String,
}

/// Reads `pieces`, one document in Functional or Manchester Syntax given as byte pieces one after the other, and
/// calls `each` with every component and the byte range of the input its element takes (Functional: a prefix
/// declaration, the ontology IRIs, an import, an ontology annotation or an axiom; Manchester: the header, a frame
/// or a misc axiom, which may give several components). The components of one reading share their IRIs.
///
/// Stops at the first error, the components before it given, or once `each` breaks. Manchester reads its
/// restrictions with `declarations` if given, else with those of the frames read so far. Another format is an error
/// at once.
pub fn read_spanned<'a>(
    format: Format,
    pieces: impl Iterator<Item = &'a [u8]>,
    declarations: Option<&ManchesterDeclarations>,
    mut each: impl FnMut(Range<usize>, Arc<Comp>) -> ControlFlow<()>,
) -> Result<(), PieceError> {
    let input = BufReader::new(Concat {
        rest: pieces,
        current: &[],
    });
    let build = Build::new_arc();
    let config = ParserConfiguration::new(&build);
    let mut give = |item: Result<(Range<usize>, StreamComponent<Comp>), HornedError>| match item {
        Ok((span, StreamComponent::Component(comp))) => Ok(each(span, Arc::new(comp))),
        Ok((_, StreamComponent::Prefix(..))) => Ok(ControlFlow::Continue(())),
        Err(err) => Err(piece_error(&err)),
    };
    let read = catch_unwind(AssertUnwindSafe(|| -> Result<(), PieceError> {
        match format {
            Format::Functional => {
                let mut reader = horned_owl::io::ofn::reader::Reader::new(input, config);
                while let Some(item) = reader.next_spanned() {
                    if give(item)?.is_break() {
                        break;
                    }
                }
            }
            Format::Manchester => {
                let mut reader = horned_owl::io::omn::reader::Reader::new(input, config);
                if let Some(declarations) = declarations {
                    reader = reader.with_declarations(declarations.0.clone());
                }
                while let Some(item) = reader.next_spanned() {
                    if give(item)?.is_break() {
                        break;
                    }
                }
            }
            _ => {
                return Err(PieceError {
                    offset: None,
                    message: format!("{format} is not read in pieces"),
                });
            }
        }
        Ok(())
    }));
    read.unwrap_or_else(|payload| {
        Err(PieceError {
            offset: None,
            message: panic_message(payload.as_ref()),
        })
    })
}

fn piece_error(err: &HornedError) -> PieceError {
    let offset = match err {
        HornedError::ParserError(_, location) | HornedError::ValidityError(_, location) => {
            match location {
                Location::BytePosition(pos) => usize::try_from(*pos).ok(),
                Location::ByteSpan(span) => usize::try_from(span.start).ok(),
                Location::Unknown => None,
            }
        }
        _ => None,
    };
    PieceError {
        offset,
        message: err.to_string(),
    }
}

/// Byte pieces read one after the other.
struct Concat<'a, I: Iterator<Item = &'a [u8]>> {
    rest: I,
    current: &'a [u8],
}

impl<'a, I: Iterator<Item = &'a [u8]>> Read for Concat<'a, I> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while self.current.is_empty() {
            match self.rest.next() {
                Some(next) => self.current = next,
                None => return Ok(0),
            }
        }
        let n = self.current.len().min(buf.len());
        buf[..n].copy_from_slice(&self.current[..n]);
        self.current = &self.current[n..];
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Component;

    /// The text of each component's element, in order, read from `doc` cut into pieces of `size` bytes.
    fn elements(format: Format, doc: &str, size: usize) -> Result<Vec<String>, PieceError> {
        let mut out = Vec::new();
        read_spanned(format, doc.as_bytes().chunks(size), None, |span, _| {
            out.push(doc[span].to_owned());
            ControlFlow::Continue(())
        })?;
        Ok(out)
    }

    // Pieces of one byte cut every character of more than one byte; the ranges are still those of the input.
    #[test]
    fn ranges_hold_across_characters_cut_by_pieces() {
        let functional = "Prefix(:=<http://e/>)\nOntology(\nAnnotationAssertion(:l :\u{e4} \"\u{1F600}\")\n\
                          Declaration(Class(:\u{e4}))\n)\n";
        assert_eq!(
            elements(Format::Functional, functional, 1),
            Ok(vec![
                "AnnotationAssertion(:l :\u{e4} \"\u{1F600}\")".to_owned(),
                "Declaration(Class(:\u{e4}))".to_owned(),
            ])
        );
        let manchester = "Prefix: : <http://e/>\nOntology:\n\nClass: :\u{e4}\n    \
                          Annotations: :l \"\u{1F600}\"\n\nClass: :B\n";
        let frame = "Class: :\u{e4}\n    Annotations: :l \"\u{1F600}\"".to_owned();
        let read = elements(Format::Manchester, manchester, 1).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(read.first(), Some(&frame));
        assert_eq!(read.last().map(String::as_str), Some("Class: :B"));
    }

    #[test]
    fn functional_components_come_with_their_elements() {
        let doc = "Prefix(:=<http://e/>)\nOntology(<http://o>\nImport(<http://i>)\n\
                   Declaration(Class(:A)) # c\nSubClassOf(:A :B)\n)\n";
        for size in [1, 3, 1000] {
            assert_eq!(
                elements(Format::Functional, doc, size),
                Ok(vec![
                    "<http://o>".to_owned(),
                    "Import(<http://i>)".to_owned(),
                    "Declaration(Class(:A))".to_owned(),
                    "SubClassOf(:A :B)".to_owned(),
                ]),
                "{size}"
            );
        }
    }

    #[test]
    fn manchester_components_come_with_their_frames() {
        let doc = "Prefix: : <http://e/>\nOntology: <http://o>\n\nClass: :A\n    SubClassOf: :B\n\n\
                   DisjointClasses: :A, :C\n";
        let frame = "Class: :A\n    SubClassOf: :B".to_owned();
        assert_eq!(
            elements(Format::Manchester, doc, 7),
            Ok(vec![
                "Ontology: <http://o>".to_owned(),
                frame.clone(),
                frame,
                "DisjointClasses: :A, :C".to_owned(),
            ])
        );
    }

    #[test]
    fn reading_stops_at_an_error_in_the_broken_element() {
        let doc = "Ontology(\nDeclaration(Class(<http://e/A>))\nSubClassOf(<http://e/A> ,)\n\
                   Declaration(Class(<http://e/B>))\n)\n";
        let mut read = Vec::new();
        let err = read_spanned(
            Format::Functional,
            [doc.as_bytes()].into_iter(),
            None,
            |span, _| {
                read.push(span);
                ControlFlow::Continue(())
            },
        )
        .expect_err("a broken axiom");
        assert_eq!(read.len(), 1);
        let broken = doc.find("SubClassOf").unwrap_or_default();
        let offset = err.offset.unwrap_or_default();
        assert!(
            (broken..broken + "SubClassOf(<http://e/A> ,)".len()).contains(&offset),
            "{err:?}"
        );
    }

    #[test]
    fn manchester_part_reads_with_the_declarations_of_the_whole() {
        let declarations =
            ManchesterDeclarations::of("Prefix: : <http://e/>\nOntology:\nDataProperty: :p\n");
        let part = "Prefix: : <http://e/>\nClass: :A\n    SubClassOf: :p some :D\n";
        let restriction = |declarations: Option<&ManchesterDeclarations>| {
            let mut found = String::new();
            read_spanned(
                Format::Manchester,
                [part.as_bytes()].into_iter(),
                declarations,
                |_, comp| {
                    if let Component::SubClassOf(s) = &comp.component {
                        found = format!("{:?}", s.sup);
                    }
                    ControlFlow::Continue(())
                },
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
            found
        };
        assert!(restriction(None).starts_with("ObjectSomeValuesFrom"));
        assert!(restriction(Some(&declarations)).starts_with("DataSomeValuesFrom"));
    }
}
