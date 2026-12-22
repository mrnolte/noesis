//! owl-fn (OWL 2 Functional-Style Syntax) language support for the [tree-sitter] parsing library.
//!
//! Vendored from `janekx21/owl-ms-language-server` with this binding and local grammar changes; see `UPSTREAM.md`.
//!
//! [tree-sitter]: https://tree-sitter.github.io/

#![deny(missing_docs)]
// The only unsafe code is the declaration of the generated C parser.
#![deny(unsafe_code)]

use tree_sitter_language::LanguageFn;

#[allow(unsafe_code)]
unsafe extern "C" {
    fn tree_sitter_owl_fn() -> *const ();
}

/// The tree-sitter [`LanguageFn`] for this grammar.
#[allow(unsafe_code)]
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_owl_fn) };

/// The content of the grammar's `node-types.json`.
pub const NODE_TYPES: &str = include_str!("node-types.json");

/// The content of the grammar's `grammar.json`.
pub const GRAMMAR: &str = include_str!("grammar.json");

/// The highlighting query.
pub const HIGHLIGHTS_QUERY: &str = include_str!("../queries/highlights.scm");

/// The folding query.
pub const FOLDS_QUERY: &str = include_str!("../queries/folds.scm");

/// The indentation query.
pub const INDENTS_QUERY: &str = include_str!("../queries/indents.scm");
