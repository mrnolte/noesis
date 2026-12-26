//! What is wrong when a change does not go into a text ([`NotWritable`](super::NotWritable)).

use std::ops::Range;

use model::{Format, LoadError};

use crate::tree::{EditError, ParseError};

/// What has no exact place in the text.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoPlace {
    /// A component or an item that can be moved, as it is written.
    #[error("{0}")]
    Named(String),
    /// The block in this line, counted from 1.
    #[error("the block in line {0}")]
    Block(usize),
    /// The header.
    #[error("the ontology header")]
    Header,
    /// An entry of a list.
    #[error("an entry of a statement")]
    Entry,
}

/// What has no form in the syntax of a document.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoForm {
    /// A component.
    #[error("{0}")]
    Component(String),
    /// A component the writer rejects.
    #[error("{component}: {why}")]
    Rejected {
        /// The component.
        component: String,
        /// The writer's message.
        why: String,
    },
    /// A component RDF has no triples for, with the writer's message.
    #[error("Horned-OWL cannot write the component as RDF: {0}")]
    Rdf(String),
    /// Anything: the document has no source text.
    #[error("the document has no source text")]
    NoSource,
    /// Anything: a document in the format has no source text.
    #[error("{0} has no source text")]
    NoSourceIn(Format),
    /// A part of the header, or what follows it: the text has none the change can go to.
    #[error("the text has no complete ontology header")]
    NoHeader,
    /// A prefix in N-Triples.
    #[error("N-Triples has no prefixes")]
    NTriplesPrefix,
    /// A prefix in RDF/XML.
    #[error("prefix changes in RDF/XML are not written yet")]
    RdfXmlPrefix,
    /// Anything: the RDF/XML text has no root to write into.
    #[error("the document has no rdf:RDF element with content")]
    NoRdfElement,
    /// A character XML does not allow.
    #[error("the character U+{:04X} has no form in XML", u32::from(*.0))]
    Character(char),
    /// An IRI that ends in nothing an XML element can be named.
    #[error("<{0}> has no qualified name for an XML element")]
    ElementName(String),
}

/// Where a change touches only part of a nested structure, or moves something between structures.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OnlyPart {
    /// In the statement, frame or element of this line, counted from 1.
    #[error("line {0}")]
    Line(usize),
    /// A move in a transaction with typed text.
    #[error("a move together with input")]
    MoveWithInput,
    /// A move to an item of another group.
    #[error("the two items belong to different groups")]
    OtherGroup,
    /// A move to an item in another structure.
    #[error("the two items stand in different places")]
    OtherPlace,
    /// A move of an item written inside another entry.
    #[error("{0} is not an entry of its own")]
    NoEntry(String),
    /// A move of an item to the front of the header it is not in.
    #[error("{0} is not in the ontology header")]
    NotInHeader(String),
    /// A section or statement without entries.
    #[error("an entry without content")]
    EmptyEntry,
    /// An entry the grammar continues after its objects.
    #[error("an entry with text after its objects")]
    TextAfterObjects,
}

/// How the written text differs from the model, or why that cannot be told.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Mismatch {
    /// The edits do not fit the text or each other.
    #[error(transparent)]
    Edits(#[from] EditsError),
    /// The edit does not fit the syntax tree.
    #[error(transparent)]
    Tree(#[from] EditError),
    /// The parser failed.
    #[error(transparent)]
    Parse(#[from] ParseError),
    /// The text does not load.
    #[error(transparent)]
    Load(#[from] LoadError),
    /// Input in an RDF/XML text.
    #[error("input in the RDF/XML source text is not supported")]
    RdfXmlInput,
    /// A range the input rejects is no statement.
    #[error("a rejected range is no statement of the text")]
    NoRejectedStatement,
    /// No statement starts in this line, counted from 1.
    #[error("no statement in line {0}")]
    NoStatement(usize),
    /// The text has no XML structure.
    #[error("not an RDF/XML text")]
    NotRdfXml,
    /// The XML does not read.
    #[error(transparent)]
    Xml(#[from] crate::xml::XmlProblem),
    /// This component of the model is not in the text.
    #[error("not in the text: {0}")]
    Missing(String),
    /// This component of the text is not in the model.
    #[error("the text has a component the model has not: {0}")]
    Unknown(String),
    /// This removed component is still in the text.
    #[error("still in the text after removing: {0}")]
    StillThere(String),
}

/// Why several edits do not make one.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EditsError {
    /// The edit of this range does not fit the text.
    #[error("edit {}..{} does not fit the text", .0.start, .0.end)]
    Outside(Range<usize>),
    /// The edit of this range overlaps the one before it or is out of order.
    #[error("edit {}..{} overlaps the one before or is out of order", .0.start, .0.end)]
    OutOfOrder(Range<usize>),
    /// The edits do not follow one another.
    #[error("the edits do not compose")]
    NotComposed,
}

impl From<crate::input::ReadError> for Mismatch {
    fn from(err: crate::input::ReadError) -> Mismatch {
        match err {
            crate::input::ReadError::Parse(err) => Mismatch::Parse(err),
            crate::input::ReadError::Load(err) => Mismatch::Load(err),
        }
    }
}
