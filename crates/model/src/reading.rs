//! How a document of a format reads what is written into it: a component that other formats hold alike in several
//! spellings and RDF in one is added in that one, so that the text says exactly what the document holds.

use std::borrow::Cow;
use std::sync::Arc;

use horned_owl::model::Literal;
use horned_owl::visitor::immutable::{Visit, Walk};
use horned_owl::visitor::mutable::{VisitMut, WalkMut};

use crate::format::Format;
use crate::vocab::XSD_STRING;
use crate::{ArcStr, Comp};

/// Makes `tag` a language tag as RDF reads it: in small letters (RDF 1.1: tags compare without case).
pub(crate) fn rdf_tag(tag: &mut str) {
    tag.make_ascii_lowercase();
}

/// Whether RDF reads `literal` as another one.
fn differs(literal: &Literal<ArcStr>) -> bool {
    match literal {
        Literal::Simple { .. } => false,
        Literal::Language { lang, .. } => lang.bytes().any(|b| b.is_ascii_uppercase()),
        Literal::Datatype { datatype_iri, .. } => datatype_iri.as_ref() == XSD_STRING,
    }
}

/// `comp` as a document of `format` reads it once it is written there; `None` if it is that already. RDF reads language
/// tags in small letters and a text of the type `xsd:string` as one without type.
pub fn as_read(format: Format, comp: &Comp) -> Option<Comp> {
    #[derive(Default)]
    struct Find(bool);
    impl Visit<ArcStr> for Find {
        fn visit_literal(&mut self, literal: &Literal<ArcStr>) {
            self.0 |= differs(literal);
        }
    }
    struct Read;
    impl VisitMut<ArcStr> for Read {
        fn visit_literal(&mut self, literal: &mut Literal<ArcStr>) {
            match literal {
                Literal::Language { lang, .. } => rdf_tag(lang),
                Literal::Datatype {
                    literal: text,
                    datatype_iri,
                } if datatype_iri.as_ref() == XSD_STRING => {
                    *literal = Literal::Simple {
                        literal: std::mem::take(text),
                    };
                }
                Literal::Simple { .. } | Literal::Datatype { .. } => {}
            }
        }
    }
    if !format.is_rdf() {
        return None;
    }
    let mut find = Walk::new(Find::default());
    find.annotated_component(comp);
    if !find.into_visit().0 {
        return None;
    }
    let mut out = comp.clone();
    WalkMut::new(Read).annotated_component(&mut out);
    Some(out)
}

/// [`as_read`] with `comp` itself if it stays as it is.
pub fn read_as(format: Format, comp: &Comp) -> Cow<'_, Comp> {
    as_read(format, comp).map_or(Cow::Borrowed(comp), Cow::Owned)
}

/// [`as_read`] for a shared component: the same one if it stays as it is.
pub fn shared_as_read(format: Format, comp: &Arc<Comp>) -> Arc<Comp> {
    as_read(format, comp).map_or_else(|| Arc::clone(comp), Arc::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LoadOptions, load};

    fn components(text: &str) -> Vec<Arc<Comp>> {
        let text = format!(
            "Prefix(:=<http://e/>)\nPrefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\nOntology(<http://e/o>\n{text}\n)\n"
        );
        load(text.as_bytes(), &LoadOptions::default())
            .unwrap_or_else(|e| panic!("{e}"))
            .components
    }

    #[test]
    fn rdf_reads_literals_everywhere_in_one_spelling() {
        let axioms = |tag: &str, typed: &str| {
            format!(
                "AnnotationAssertion(Annotation(Annotation(:n \"x\"@{tag}) :p \"x\"@{tag}) :p :A \"X y\"@{tag})\n\
                 AnnotationAssertion(:p :A \"x\"{typed})\n\
                 SubClassOf(:A DataHasValue(:d \"X\"@{tag}))\n\
                 DataPropertyAssertion(:d :i \"X\"{typed})\n\
                 DataPropertyRange(:d DataOneOf(\"X\"@{tag} \"1\"^^xsd:integer))"
            )
        };
        let written = components(&axioms("de-CH-1901", "^^xsd:string"));
        let mut read = components(&axioms("de-ch-1901", ""));
        for format in [Format::Turtle, Format::NTriples, Format::RdfXml] {
            let mut found: Vec<_> = written.iter().map(|c| shared_as_read(format, c)).collect();
            found.sort();
            read.sort();
            assert_eq!(found, read, "{format}");
            assert!(read.iter().all(|c| as_read(format, c).is_none()));
        }
        for format in [Format::Functional, Format::OwlXml, Format::Manchester] {
            assert!(written.iter().all(|c| as_read(format, c).is_none()));
        }
    }
}
