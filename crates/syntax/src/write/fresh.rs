//! Writing a whole document anew for `noesis format` and format conversion.
//!
//! The document's prefixes and components are written into an empty text of the language as one change, through
//! the same planners and component-mapping checks as command output; unsupported changes are [`NotWritable`].

use std::sync::Arc;

use model::owlapi::{OrderKey, order_key};
use model::prefixes::{name_fits, namespace_fits};
use model::{Comp, Document, Editable, FileState, Format, LineEnd, ParsedOntology, Unmapped};

use crate::write::{DocChange, NotWritable, PrefixChange, write_text};
use crate::{SyntaxLanguage, parse, read_tree};

/// The text an empty document of `language` with the line end `eol` starts from; `prefixes` tells whether prefix
/// declarations will precede it.
fn skeleton(language: SyntaxLanguage, prefixes: bool, eol: &str) -> String {
    match language {
        SyntaxLanguage::RdfXml => format!(
            "<?xml version=\"1.0\"?>{eol}<rdf:RDF xmlns:rdf=\"{}\">{eol}</rdf:RDF>{eol}",
            model::vocab::RDF
        ),
        // The grammar needs the header; the ontology id fills it in. A blank line after the prefixes, as Protégé
        // writes it.
        SyntaxLanguage::Manchester if prefixes => format!("{eol}Ontology:{eol}"),
        SyntaxLanguage::Manchester => format!("Ontology:{eol}"),
        // Axioms go before the closing parenthesis.
        SyntaxLanguage::Functional if prefixes => format!("{eol}Ontology({eol}){eol}"),
        SyntaxLanguage::Functional => format!("Ontology({eol}){eol}"),
        SyntaxLanguage::Turtle => String::new(),
    }
}

/// The text of `document` in `format`, a format with a source text, written from scratch: the prefixes the format
/// allows, sorted by name (N-Triples has none), then the components in the order the OWL API writes them, so that the
/// text depends only on the content. Comments and the layout of the document's own text are not kept. Line breaks of the text are
/// `line_end`, those inside literals part of their value; the text has no byte order mark. Whether the text reads to
/// the document is not checked here: [`crate::write_whole`] reads it back as a whole.
pub fn write_new(
    document: &Document,
    format: Format,
    line_end: LineEnd,
) -> Result<String, NotWritable> {
    let mut components: Vec<(OrderKey, Arc<Comp>)> = document
        .store()
        .iter()
        .map(|(_, comp)| (order_key(comp), Arc::new(comp.clone())))
        .collect();
    components.sort();
    let components: Vec<Arc<Comp>> = components.into_iter().map(|(_, comp)| comp).collect();
    let mut prefixes: Vec<(String, String)> = if format == Format::NTriples {
        Vec::new()
    } else {
        document
            .prefixes()
            .iter()
            .filter(|(name, namespace)| {
                name_fits(format, name, namespace) && namespace_fits(format, name, namespace)
            })
            .map(|(name, namespace)| (name.to_owned(), namespace.to_owned()))
            .collect()
    };
    prefixes.sort();
    let (text, implicit) = write_with(document, format, line_end, &components, &prefixes)?;
    if implicit.is_empty() {
        return Ok(text);
    }
    // The text declared prefixes of its own (RDF/XML: namespaces of element names); once more with them in order.
    prefixes.extend(implicit);
    prefixes.sort();
    Ok(write_with(document, format, line_end, &components, &prefixes)?.0)
}

/// The text of `components` with `prefixes` in an empty text of `format`, and the prefixes the text declared on its
/// own.
fn write_with(
    document: &Document,
    format: Format,
    line_end: LineEnd,
    components: &[Arc<Comp>],
    prefixes: &[(String, String)],
) -> Result<(String, Vec<(String, String)>), NotWritable> {
    let check = |message: String| NotWritable::Check(message);
    let language = SyntaxLanguage::for_format(format)
        .ok_or_else(|| NotWritable::NoForm(format!("{format} has no source text")))?;
    let tree = parse(
        language,
        skeleton(language, !prefixes.is_empty(), line_end.as_str()),
    )
    .map_err(|err| check(err.to_string()))?;
    let (parsed, loaded) = read_tree(tree, &[]).map_err(|err| check(err.to_string()))?;
    let source = loaded.into_source_text(&[], |_| None);
    let empty = |components: Vec<Arc<Comp>>, prefixes: Vec<(String, String)>| {
        Document::from_parsed(
            document.id(),
            document.path().to_owned(),
            Editable::default(),
            ParsedOntology {
                format,
                components,
                prefixes: Some(prefixes),
                unmapped: Unmapped::default(),
                file: FileState {
                    line_end,
                    ..FileState::of(b"")
                },
            },
        )
    };
    let before_prefixes = parsed.prefixes.unwrap_or_default();
    let before = empty(Vec::new(), before_prefixes.clone());
    let after = empty(components.to_vec(), prefixes.to_vec());
    let changed_prefixes = prefixes
        .iter()
        .filter_map(|(name, namespace)| {
            let old = before_prefixes
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, ns)| ns.clone());
            (old.as_deref() != Some(namespace)).then(|| PrefixChange {
                name: name.clone(),
                old,
                new: Some(namespace.clone()),
            })
        })
        .collect();
    let change = DocChange {
        removed: Vec::new(),
        added: after
            .store()
            .iter()
            .map(|(key, comp)| (key, Arc::new(comp.clone())))
            .collect(),
        prefixes: changed_prefixes,
    };
    write_text(&source, &before, &after, &change)
}
