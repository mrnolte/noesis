//! Prefix changes in Turtle and Manchester text (`SetPrefix`, `RemovePrefix`).
//!
//! A new prefix gets a declaration after the last one, or in its place if that one is removed. A changed or removed prefix changes or loses its
//! declaration, and every name written with it is written out as a full IRI, so that the text keeps meaning
//! the same IRIs. A prefix declared more than once is not changed.

use std::collections::HashMap;
use std::ops::Range;

use model::Document;
use tree_sitter::Node;

use crate::blocks::{BlockKind, BlockNodes, children};
use crate::source::SourceText;
use crate::spans::RdfIndex;
use crate::turtle::unescape_local;
use crate::write::NoForm;
use crate::write::layout::{deletion_range, eol};
use crate::write::serialize::full_iri;
use crate::write::{NotWritable, PrefixChange, TextEdit};
use crate::{SyntaxLanguage, SyntaxTree};

/// One prefix declaration of the text.
pub(crate) struct Declaration {
    pub(crate) name: String,
    namespace: String,
    /// The block of the declaration.
    pub(crate) block: Range<usize>,
    /// The namespace IRI token.
    iri: Range<usize>,
    /// Turtle: `@prefix` (else `PREFIX`).
    turtle_style: bool,
}

/// The edits for `changes` in the text of `source`, the text of `doc`.
pub(crate) fn plan(
    source: &SourceText,
    doc: &Document,
    changes: &[PrefixChange],
) -> Result<Vec<TextEdit>, NotWritable> {
    let tree = source.tree();
    if tree.language() == SyntaxLanguage::RdfXml {
        return Err(NotWritable::NoForm(NoForm::RdfXmlPrefix));
    }
    let text = tree.text();
    let declarations = declarations(tree);
    let eol = eol(doc);
    let mut edits = Vec::new();
    // The new declarations; and whether the last one of the text goes, whose place they take then: written after it, they
    // would stand in what its removal deletes.
    let mut added: Vec<String> = Vec::new();
    let last = declarations.last();
    let mut last_goes = false;
    for change in changes {
        let own: Vec<&Declaration> = declarations
            .iter()
            .filter(|d| d.name == change.name)
            .collect();
        if own.len() > 1 {
            return Err(NotWritable::AmbiguousPrefix(change.name.clone()));
        }
        match (own.first(), &change.new) {
            (None, None) => {}
            (None, Some(namespace)) => added.push(declaration_text(
                tree.language(),
                &declarations,
                &change.name,
                namespace,
            )),
            (Some(declaration), new) => {
                if new.as_deref() == Some(declaration.namespace.as_str()) {
                    continue;
                }
                match new {
                    Some(namespace) => edits.push(TextEdit {
                        range: declaration.iri.clone(),
                        text: full_iri(namespace),
                    }),
                    None if last.is_some_and(|last| last.block == declaration.block) => {
                        last_goes = true;
                    }
                    None => edits.push(TextEdit {
                        range: deletion_range(text, declaration.block.clone(), None),
                        text: String::new(),
                    }),
                }
                edits.extend(expansions(tree, declaration));
            }
        }
    }
    let lines = added.join(eol);
    match last {
        Some(last) if last_goes && added.is_empty() => edits.push(TextEdit {
            range: deletion_range(text, last.block.clone(), None),
            text: String::new(),
        }),
        Some(last) if last_goes => edits.push(TextEdit {
            range: last.block.clone(),
            text: lines,
        }),
        _ if added.is_empty() => {}
        Some(last) => edits.push(TextEdit {
            range: last.block.end..last.block.end,
            text: format!("{eol}{lines}"),
        }),
        None => edits.push(TextEdit {
            range: 0..0,
            text: format!("{lines}{eol}"),
        }),
    }
    Ok(edits)
}

/// The text of a new declaration, in the style of the existing ones.
fn declaration_text(
    language: SyntaxLanguage,
    declarations: &[Declaration],
    name: &str,
    namespace: &str,
) -> String {
    match language {
        SyntaxLanguage::Turtle => {
            if declarations.is_empty() || declarations.iter().any(|d| d.turtle_style) {
                format!("@prefix {name}: {} .", full_iri(namespace))
            } else {
                format!("PREFIX {name}: {}", full_iri(namespace))
            }
        }
        SyntaxLanguage::Manchester => format!("Prefix: {name}: <{namespace}>"),
        SyntaxLanguage::Functional => format!("Prefix({name}:=<{namespace}>)"),
        SyntaxLanguage::RdfXml => format!("xmlns:{name}=\"{namespace}\""),
    }
}

/// The prefix declarations of the text in order.
pub(crate) fn declarations(tree: &SyntaxTree) -> Vec<Declaration> {
    let text = tree.text();
    match tree.language() {
        SyntaxLanguage::RdfXml => Vec::new(),
        SyntaxLanguage::Turtle => {
            let index = RdfIndex::new(tree);
            let blocks = tree.blocks();
            let mut nodes = BlockNodes::new(tree);
            index
                .prefixes
                .iter()
                .zip(&index.prefix_blocks)
                .filter_map(|((name, namespace), &b)| {
                    let block = blocks.get(b)?;
                    let node = nodes.node(block)?;
                    let inner = children(node).into_iter().next()?;
                    let iri = children(inner)
                        .into_iter()
                        .find(|n| n.kind() == "iri_reference")?;
                    Some(Declaration {
                        name: name.clone(),
                        namespace: namespace.clone(),
                        block: block.range.clone(),
                        iri: iri.byte_range(),
                        turtle_style: inner.kind() == "prefix_id",
                    })
                })
                .collect()
        }
        SyntaxLanguage::Functional => crate::functional::prefix_nodes(tree)
            .into_iter()
            .map(|p| Declaration {
                name: text.slice(p.name).trim_end_matches(':').to_owned(),
                namespace: text
                    .slice(p.iri.clone())
                    .trim_start_matches('<')
                    .trim_end_matches('>')
                    .to_owned(),
                block: p.block,
                iri: p.iri,
                turtle_style: false,
            })
            .collect(),
        SyntaxLanguage::Manchester => {
            let mut nodes = BlockNodes::new(tree);
            tree.blocks()
                .into_iter()
                .filter(|block| block.kind == BlockKind::Prefix)
                .filter_map(|block| {
                    let node = nodes.node(&block)?;
                    let parts = children(node);
                    let name = parts.iter().find(|n| n.kind() == "prefix_name")?;
                    let iri = parts.iter().find(|n| n.kind() == "full_iri")?;
                    Some(Declaration {
                        name: text
                            .slice(name.byte_range())
                            .trim_end_matches(':')
                            .to_owned(),
                        namespace: text
                            .slice(iri.byte_range())
                            .trim_start_matches('<')
                            .trim_end_matches('>')
                            .to_owned(),
                        block: block.range,
                        iri: iri.byte_range(),
                        turtle_style: false,
                    })
                })
                .collect()
        }
    }
}

/// Edits that write every name using the prefix of `declaration` after it as full IRI.
fn expansions(tree: &SyntaxTree, declaration: &Declaration) -> Vec<TextEdit> {
    let mut out = Vec::new();
    let namespaces: HashMap<&str, &str> =
        HashMap::from([(declaration.name.as_str(), declaration.namespace.as_str())]);
    tree.for_each_tree(|held, own| {
        let mut names: Vec<Node<'_>> = Vec::new();
        collect(held.root_node(), &mut names);
        out.extend(
            names
                .into_iter()
                .filter(|node| crate::tree::within(*node, own))
                .filter_map(|node| expansion(tree, declaration, &namespaces, node)),
        );
    });
    out
}

/// The edit that writes `node`, a name, as full IRI if it uses the prefix of `declaration` after it.
fn expansion(
    tree: &SyntaxTree,
    declaration: &Declaration,
    namespaces: &HashMap<&str, &str>,
    node: Node<'_>,
) -> Option<TextEdit> {
    let text = tree.text();
    if node.start_byte() < declaration.block.end {
        return None;
    }
    let name = text.slice(node.byte_range());
    let name: &str = &name;
    let full = match (tree.language(), node.kind()) {
        (SyntaxLanguage::Turtle, "prefixed_name") => {
            let (prefix, local) = name.split_once(':').unwrap_or((name, ""));
            (prefix == declaration.name)
                .then(|| format!("{}{}", declaration.namespace, unescape_local(local)))
                .map(|iri| full_iri(&iri))
        }
        (SyntaxLanguage::Manchester, "abbreviated_iri")
        | (SyntaxLanguage::Functional, "abbreviatedIRI") => {
            let (prefix, local) = name.split_once(':').unwrap_or((name, ""));
            namespaces
                .get(prefix)
                .map(|namespace| format!("<{namespace}{local}>"))
        }
        (SyntaxLanguage::Manchester, "simple_iri") if declaration.name.is_empty() => {
            Some(format!("<{}{name}>", declaration.namespace))
        }
        _ => None,
    };
    full.map(|full| TextEdit {
        range: node.byte_range(),
        text: full,
    })
}

fn collect<'t>(node: Node<'t>, out: &mut Vec<Node<'t>>) {
    if matches!(
        node.kind(),
        "prefixed_name" | "abbreviated_iri" | "simple_iri" | "abbreviatedIRI"
    ) {
        out.push(node);
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect(child, out);
    }
}
