//! Helpers shared by the integration tests of `model`.

#![allow(dead_code)]

use model::{LoadOptions, ParsedOntology, load};

/// The namespace of the ontologies the tests write.
pub const EX: &str = "http://example.org/";

/// `text` loaded with the default options; panics with the error.
pub fn parse(text: &str) -> ParsedOntology {
    match load(text.as_bytes(), &LoadOptions::default()) {
        Ok(parsed) => parsed,
        Err(err) => panic!("{err}"),
    }
}
