//! Highlighting and folding as tree-sitter queries, compiled once per language.

use std::ops::Range;
use std::sync::LazyLock;

use thiserror::Error;
use tree_sitter::{Query, QueryCursor, StreamingIterator};

use crate::tree::within;
use crate::{SyntaxLanguage, SyntaxTree};

/// How much further than the range an XML text is lexed for highlighting, at most: from the node element before the
/// range, which an ill-formed text or one large element puts far away; a request for a part of a large text never
/// lexes the whole.
pub(crate) const MAX_UNANCHORED: usize = 4 * 1024 * 1024;

/// Folding query for Turtle; Noesis' own, since upstream has none.
const TURTLE_FOLDS: &str = include_str!("../queries/turtle/folds.scm");
/// Folding query for Functional Syntax; Noesis' own, since upstream's is empty.
const FUNCTIONAL_FOLDS: &str = include_str!("../queries/owl-fn/folds.scm");

/// Which query of a language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QueryKind {
    /// Highlighting (`highlights.scm`).
    Highlights,
    /// Folding (`folds.scm`).
    Folds,
}

/// A query that does not compile against its grammar.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("the {kind:?} query of {language} does not compile: {message}")]
pub struct QueryError {
    /// The language.
    pub language: SyntaxLanguage,
    /// The query.
    pub kind: QueryKind,
    /// The message from tree-sitter, with row and column in the query source.
    pub message: String,
}

/// The compiled queries of one language.
pub struct Queries {
    highlights: Query,
    folds: Query,
}

impl Queries {
    fn compile(language: SyntaxLanguage) -> Result<Queries, QueryError> {
        let no_queries = || QueryError {
            language,
            kind: QueryKind::Highlights,
            message: "RDF/XML has no tree-sitter grammar".to_owned(),
        };
        let (highlights, folds) = match language {
            SyntaxLanguage::Turtle => (tree_sitter_turtle::HIGHLIGHTS_QUERY, TURTLE_FOLDS),
            SyntaxLanguage::Manchester => (
                tree_sitter_owl_ms::HIGHLIGHTS_QUERY,
                tree_sitter_owl_ms::FOLDS_QUERY,
            ),
            SyntaxLanguage::Functional => (tree_sitter_owl_fn::HIGHLIGHTS_QUERY, FUNCTIONAL_FOLDS),
            SyntaxLanguage::RdfXml => return Err(no_queries()),
        };
        let grammar = language.grammar().ok_or_else(no_queries)?;
        let compile = |kind, source| {
            Query::new(&grammar, source).map_err(|err| QueryError {
                language,
                kind,
                message: err.to_string(),
            })
        };
        Ok(Queries {
            highlights: compile(QueryKind::Highlights, highlights)?,
            folds: compile(QueryKind::Folds, folds)?,
        })
    }
}

static TURTLE: LazyLock<Result<Queries, QueryError>> =
    LazyLock::new(|| Queries::compile(SyntaxLanguage::Turtle));
static MANCHESTER: LazyLock<Result<Queries, QueryError>> =
    LazyLock::new(|| Queries::compile(SyntaxLanguage::Manchester));
static FUNCTIONAL: LazyLock<Result<Queries, QueryError>> =
    LazyLock::new(|| Queries::compile(SyntaxLanguage::Functional));
static RDF_XML: LazyLock<Result<Queries, QueryError>> =
    LazyLock::new(|| Queries::compile(SyntaxLanguage::RdfXml));

/// The queries of `language`, compiled on first use.
pub fn queries(language: SyntaxLanguage) -> Result<&'static Queries, QueryError> {
    let compiled = match language {
        SyntaxLanguage::Turtle => &*TURTLE,
        SyntaxLanguage::Manchester => &*MANCHESTER,
        SyntaxLanguage::Functional => &*FUNCTIONAL,
        SyntaxLanguage::RdfXml => &*RDF_XML,
    };
    compiled.as_ref().map_err(Clone::clone)
}

/// A highlighted range of the text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Highlight {
    /// The byte range.
    pub range: Range<usize>,
    /// The capture name, e.g. `keyword` or `comment.line`.
    pub capture: &'static str,
}

impl SyntaxTree {
    /// The highlighted ranges in text order. Overlapping captures are all listed; the later one is the more
    /// specific (queries are ordered general to specific). RDF/XML: runs of its markup, lexed from the node element
    /// before the range; a range whose node element before it lies more than 4 MiB away (an
    /// ill-formed text, or one large element) stays plain.
    pub fn highlights(&self) -> Result<Vec<Highlight>, QueryError> {
        self.highlights_in(0..self.text().len())
    }

    /// The highlighted ranges that overlap `range` (bytes), like [`SyntaxTree::highlights`]: what a view shows of
    /// its visible part.
    pub fn highlights_in(&self, range: Range<usize>) -> Result<Vec<Highlight>, QueryError> {
        if let Some(index) = self.xml() {
            let (start, end) = index.lexable_around(&range, self.text().len());
            if end - start > range.len() + MAX_UNANCHORED {
                return Ok(Vec::new());
            }
            let part = self.text().slice(start..end);
            return Ok(crate::xml_runs::runs(&part, start, &range));
        }
        let query = &queries(self.language())?.highlights;
        let names = query.capture_names();
        let mut out = Vec::new();
        self.for_each_tree_in(&range, |tree, own| {
            let root = tree.root_node();
            let mut cursor = QueryCursor::new();
            cursor.set_byte_range(range.clone());
            let mut captures = cursor.captures(query, root, self.text());
            while let Some((found, index)) = captures.next() {
                let capture = found.captures()[*index];
                if !within(capture.node, own) {
                    continue;
                }
                if let Some(name) = names.get(capture.index as usize) {
                    out.push(Highlight {
                        range: capture.node.byte_range(),
                        capture: name,
                    });
                }
            }
        });
        Ok(out)
    }

    /// The foldable byte ranges that span more than one line, in text order, without duplicates. RDF/XML: its node
    /// elements.
    pub fn folds(&self) -> Result<Vec<Range<usize>>, QueryError> {
        self.folds_in(0..self.text().len())
    }

    /// The foldable ranges that overlap `range` (bytes), like [`SyntaxTree::folds`].
    pub fn folds_in(&self, range: Range<usize>) -> Result<Vec<Range<usize>>, QueryError> {
        if let Some(index) = self.xml() {
            let text = self.text();
            let first = index
                .blocks()
                .partition_point(|b| b.range().end <= range.start);
            return Ok(index
                .blocks()
                .iter_from(first)
                .take_while(|b| b.range().start < range.end)
                .map(|b| b.range())
                .filter(|r| text.line_of(r.start) < text.line_of(r.end))
                .collect());
        }
        let query = &queries(self.language())?.folds;
        let text = self.text();
        let mut out: Vec<Range<usize>> = Vec::new();
        self.for_each_tree_in(&range, |tree, own| {
            let root = tree.root_node();
            let mut cursor = QueryCursor::new();
            cursor.set_byte_range(range.clone());
            let mut captures = cursor.captures(query, root, self.text());
            while let Some((found, index)) = captures.next() {
                let node = found.captures()[*index].node;
                // The ontology of Manchester holds the whole text, which is in segments; its header folds.
                let fold = if node.kind() == "ontology" {
                    match crate::blocks::manchester_header(node) {
                        Some(header) => header,
                        None => continue,
                    }
                } else {
                    node.byte_range()
                };
                // The header may lie outside `range` while the ontology overlaps it.
                let overlaps =
                    fold.start < range.end.max(range.start + 1) && range.start < fold.end;
                if within(node, own)
                    && overlaps
                    && text.line_of(fold.start) < text.line_of(fold.end)
                    && out.last() != Some(&fold)
                {
                    out.push(fold);
                }
            }
        });
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    #[test]
    fn highlight_and_fold_queries_compile() {
        for language in [
            SyntaxLanguage::Turtle,
            SyntaxLanguage::Manchester,
            SyntaxLanguage::Functional,
        ] {
            let queries = queries(language).unwrap();
            assert!(!queries.highlights.capture_names().is_empty(), "{language}");
            assert_eq!(queries.folds.capture_names(), ["fold"], "{language}");
        }
        assert!(queries(SyntaxLanguage::RdfXml).is_err());
    }

    /// Every multi-line node of `block_kinds` in the corpus file `path` has a fold with the same range.
    fn folds_cover_blocks(path: &str, language: SyntaxLanguage, block_kinds: &[&str]) {
        let text = String::from_utf8(testkit::entry(path).read()).unwrap();
        let tree = parse(language, text).unwrap();
        let folds = tree.folds().unwrap();
        let mut blocks = 0;
        let mut trees = Vec::new();
        tree.for_each_tree(|t, _| trees.push(t.clone()));
        let roots: Vec<_> = trees.iter().map(|t| t.root_node()).collect();
        let mut top = Vec::new();
        for root in &roots {
            let mut cursor = root.walk();
            top.extend(root.named_children(&mut cursor));
        }
        for node in top {
            // Manchester nests frames inside `ontology`; Turtle lists blocks at the top.
            let mut inner = node.walk();
            let children: Vec<_> = if node.kind() == "ontology" {
                node.named_children(&mut inner).collect()
            } else {
                vec![node]
            };
            for block in children {
                if !block_kinds.contains(&block.kind())
                    || block.start_position().row == block.end_position().row
                {
                    continue;
                }
                blocks += 1;
                assert!(
                    folds.contains(&block.byte_range()),
                    "{path}: no fold for the {} at line {}",
                    block.kind(),
                    crate::tree::start_line(block)
                );
            }
        }
        assert!(blocks > 0, "{path}: no multi-line blocks found");
    }

    #[test]
    fn turtle_folds_cover_multiline_statements() {
        folds_cover_blocks("pizza/pizza.ttl", SyntaxLanguage::Turtle, &["triple"]);
        folds_cover_blocks(
            "edge-cases/ttl/blank-node-lists.ttl",
            SyntaxLanguage::Turtle,
            &["triple"],
        );
    }

    #[test]
    fn manchester_folds_cover_multiline_frames() {
        let frames = [
            "class_frame",
            "datatype_frame",
            "object_property_frame",
            "data_property_frame",
            "annotation_property_frame",
            "individual_frame",
        ];
        folds_cover_blocks("pizza/pizza.omn", SyntaxLanguage::Manchester, &frames);
        folds_cover_blocks(
            "edge-cases/omn/expressions.omn",
            SyntaxLanguage::Manchester,
            &frames,
        );
    }

    #[test]
    fn highlights_mark_comments_and_keywords() {
        let tree = parse(
            SyntaxLanguage::Manchester,
            "# note\nOntology: <http://example.org/o>\nClass: <http://example.org/o#A>\n",
        )
        .unwrap();
        let highlights = tree.highlights().unwrap();
        let text = tree.text();
        assert!(
            highlights.iter().any(
                |h| h.capture.starts_with("comment") && text.slice(h.range.clone()) == "# note"
            ),
            "{highlights:?}"
        );
        assert!(
            highlights.iter().any(|h| h.capture.starts_with("keyword")
                && text.slice(h.range.clone()).starts_with("Class")),
            "{highlights:?}"
        );
    }
}
