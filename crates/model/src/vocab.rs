//! The RDF, RDFS, OWL and XSD vocabularies: the only place their namespaces are spelled out.
//!
//! `owl!("Thing")` is the IRI of a term as a string literal, so it serves in constants, `match` patterns and
//! `concat!`; `owl!()` is the namespace. `rdf!`, `rdfs!` and `xsd!` work alike.

/// An IRI of the OWL vocabulary as a literal: `owl!("Thing")`; `owl!()` is the namespace.
#[macro_export]
macro_rules! owl {
    () => {
        "http://www.w3.org/2002/07/owl#"
    };
    ($local:literal) => {
        concat!("http://www.w3.org/2002/07/owl#", $local)
    };
}

/// An IRI of the RDF vocabulary as a literal: `rdf!("type")`; `rdf!()` is the namespace.
#[macro_export]
macro_rules! rdf {
    () => {
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#"
    };
    ($local:literal) => {
        concat!("http://www.w3.org/1999/02/22-rdf-syntax-ns#", $local)
    };
}

/// An IRI of the RDFS vocabulary as a literal: `rdfs!("label")`; `rdfs!()` is the namespace.
#[macro_export]
macro_rules! rdfs {
    () => {
        "http://www.w3.org/2000/01/rdf-schema#"
    };
    ($local:literal) => {
        concat!("http://www.w3.org/2000/01/rdf-schema#", $local)
    };
}

/// An IRI of the XSD datatypes as a literal: `xsd!("string")`; `xsd!()` is the namespace.
#[macro_export]
macro_rules! xsd {
    () => {
        "http://www.w3.org/2001/XMLSchema#"
    };
    ($local:literal) => {
        concat!("http://www.w3.org/2001/XMLSchema#", $local)
    };
}

/// The OWL namespace.
pub const OWL: &str = owl!();
/// The RDF namespace.
pub const RDF: &str = rdf!();
/// The RDFS namespace.
pub const RDFS: &str = rdfs!();
/// The XSD namespace.
pub const XSD: &str = xsd!();

/// The namespace of `xml:` attributes and names (`xml:lang`), reserved like the four above.
pub const XML: &str = "http://www.w3.org/XML/1998/namespace";
/// The namespace of `xmlns` attributes; no prefix can stand for it.
pub const XMLNS: &str = "http://www.w3.org/2000/xmlns/";

/// The usual prefixes of the four vocabularies with their namespaces. Which of them a caller offers, and in which
/// order, is its own rule.
pub const STANDARD_PREFIXES: [(&str, &str); 4] =
    [("owl", OWL), ("rdf", RDF), ("rdfs", RDFS), ("xsd", XSD)];

/// `rdf:type`.
pub const RDF_TYPE: &str = rdf!("type");
/// `rdf:first`.
pub const RDF_FIRST: &str = rdf!("first");
/// `rdf:rest`.
pub const RDF_REST: &str = rdf!("rest");
/// `rdf:nil`.
pub const RDF_NIL: &str = rdf!("nil");
/// `rdf:Description`.
pub const RDF_DESCRIPTION: &str = rdf!("Description");
/// `rdf:langString`, the datatype of a literal with a language tag (RDF 1.1).
pub const RDF_LANG_STRING: &str = rdf!("langString");
/// `rdfs:Datatype`.
pub const RDFS_DATATYPE: &str = rdfs!("Datatype");
/// `rdfs:label`.
pub const RDFS_LABEL: &str = rdfs!("label");
/// `xsd:string`, the datatype of a literal without language and datatype (RDF 1.1).
pub const XSD_STRING: &str = xsd!("string");
/// `owl:Thing`.
pub const OWL_THING: &str = owl!("Thing");
/// `owl:Ontology`.
pub const OWL_ONTOLOGY: &str = owl!("Ontology");
/// `owl:imports`.
pub const OWL_IMPORTS: &str = owl!("imports");
/// `owl:versionIRI`.
pub const OWL_VERSION_IRI: &str = owl!("versionIRI");
/// `owl:versionInfo`.
pub const OWL_VERSION_INFO: &str = owl!("versionInfo");
/// `owl:deprecated`.
pub const OWL_DEPRECATED: &str = owl!("deprecated");
/// `owl:Axiom`, the node of a reified axiom.
pub const OWL_AXIOM: &str = owl!("Axiom");
/// `owl:annotatedSource`.
pub const OWL_ANNOTATED_SOURCE: &str = owl!("annotatedSource");
/// `owl:annotatedProperty`.
pub const OWL_ANNOTATED_PROPERTY: &str = owl!("annotatedProperty");
/// `owl:annotatedTarget`.
pub const OWL_ANNOTATED_TARGET: &str = owl!("annotatedTarget");
/// `owl:members`.
pub const OWL_MEMBERS: &str = owl!("members");
/// `owl:distinctMembers`, the OWL 1 name of `owl:members` in `owl:AllDifferent`; Horned-OWL reads both but writes
/// `owl:members`.
pub const OWL_DISTINCT_MEMBERS: &str = owl!("distinctMembers");

/// `dcterms:creator`.
pub const DCTERMS_CREATOR: &str = "http://purl.org/dc/terms/creator";
/// `dcterms:created`.
pub const DCTERMS_CREATED: &str = "http://purl.org/dc/terms/created";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_lie_in_their_namespace() {
        assert_eq!(owl!("Thing"), format!("{OWL}Thing"));
        assert_eq!(rdf!("type"), format!("{RDF}type"));
        assert_eq!(rdfs!("label"), format!("{RDFS}label"));
        assert_eq!(xsd!("string"), format!("{XSD}string"));
        for (prefix, namespace) in STANDARD_PREFIXES {
            assert!(namespace.ends_with('#'), "{prefix}");
            assert!(namespace.starts_with("http://www.w3.org/"), "{prefix}");
        }
    }
}
