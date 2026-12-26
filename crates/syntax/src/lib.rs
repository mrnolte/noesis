//! Syntax layer: tree-sitter syntax trees, source positions, text edits and format-preserving writing.
//!
//! Horned-OWL supplies semantics; [`map_spans`] links model components to source blocks. This crate owns
//! tree-sitter and its grammars; RDF/XML uses an XML event index instead.

// Offsets move only through `shift::Delta`; a signed cast of a position is a bug there.
#![deny(clippy::cast_possible_wrap, clippy::cast_sign_loss)]

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

mod block_read;
mod block_table;
mod blocks;
mod boundaries;
mod catalog;
mod comments;
mod crlf;
mod duplicates;
mod facts;
mod file_format;
mod frame_text;
mod functional;
mod input;
mod iri_path;
mod language;
mod manchester;
mod parallel;
mod prefixes;
mod queries;
mod rdf_xml;
mod segments;
mod shift;
mod snippet;
mod source;
mod spans;
mod text;
mod tree;
mod triples;
mod turtle;
mod utf16;
mod whole;
mod write;
mod xml;
mod xml_facts;
mod xml_runs;

use model::vocab::OWL;

pub use block_table::Fingerprint;
pub use blocks::{Block, BlockKind, FrameKind};
pub use boundaries::{Boundaries, Provisional};
pub use catalog::{
    Catalog, CatalogEdit, CatalogEntry, CatalogEntryKind, CatalogError, CatalogProblem,
    edit_catalog, read_catalog,
};
pub use comments::comments;
pub use duplicates::DuplicateStatement;
pub use file_format::{apply_file_format, load};
pub use frame_text::{EntityFrame, FramePart, FrameText, OTHER_FRAMES, frame_text};
pub use input::{
    DocumentInput, InputPlan, LoadingTree, ReadError, ReparseError, Reparsed, input_document,
    read_functional_pending, read_loading_pending, read_tolerant, read_tree, read_tree_pending,
    readable_text, reparse,
};
pub use iri_path::{file_iri, file_path};
pub use language::SyntaxLanguage;
pub use queries::{Highlight, Queries, QueryError, QueryKind, queries};
pub use segments::{set_segmenting, set_tree_budget};
pub use shift::Rebased;
pub use snippet::{Snippet, SnippetHint, highlight_snippet};
pub use source::{
    Broken, LoadedSource, PendingSource, ResidualTriple, SourceText, Sources, StaleMarks,
    TextOrderKey,
};
pub use spans::{Location, Span, SpanMap, SpanQuality, map_spans};
pub use text::{Text, editor_text};
pub use tree::{
    EditError, Header, ParseError, Position, SyntaxError, SyntaxErrorKind, SyntaxTree, parse,
    parse_for_loading,
};
pub use utf16::Utf16Index;
pub use whole::{WriteError, write_whole};
pub use write::{
    DocChange, EditsError, Mismatch, NoForm, NoOwnOrder, NoPlace, NotWritable, OnlyPart, Place,
    PrefixChange, TextEdit, TextGroup, TextItem, Written, describe, group_items, group_of,
    move_before, move_in_text, position, reorder, reorder_text, replay_document, write_document,
    write_new,
};
pub use xml::XmlProblem;
