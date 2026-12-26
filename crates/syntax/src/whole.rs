//! Writing a whole document in a format: the one way to new file contents from a model, for saving a document
//! without source text, `noesis format` and new files.

use std::borrow::Cow;
use std::collections::HashSet;

use model::{
    Document, EntityKind, Format, Iri, LineEnd, MissingDeclarations, ParsedOntology, ReadBack,
    SerializeError,
};

use crate::write::NotWritable;
use crate::{SyntaxLanguage, apply_file_format, write_new};

/// Why a document could not be written as a whole.
#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    /// The syntax layer cannot write it in the format.
    #[error(transparent)]
    NotWritable(#[from] NotWritable),
    /// Horned-OWL cannot write it, or what was written does not read back to the document.
    #[error(transparent)]
    Serialize(#[from] SerializeError),
    /// The format needs declarations of entities that neither the document nor its imports declare.
    #[error("{format} needs declarations of {}", describe(entities))]
    MissingDeclarations {
        /// The format.
        format: Format,
        /// The entities, sorted.
        entities: Vec<(EntityKind, Iri)>,
    },
}

/// `entities` for a message: the first few IRIs, and how many more.
fn describe(entities: &[(EntityKind, Iri)]) -> String {
    const NAMED: usize = 3;
    let named: Vec<String> = entities
        .iter()
        .take(NAMED)
        .map(|(_, iri)| format!("<{iri}>"))
        .collect();
    match entities.len().saturating_sub(NAMED) {
        0 => named.join(", "),
        more => format!("{} and {more} more", named.join(", ")),
    }
}

/// `document` written anew as `format`: Turtle, Manchester Syntax and RDF/XML in Noesis' style by the syntax layer,
/// the other formats by Horned-OWL; with a byte order mark if `bom`, line breaks `line_end`. With [`ReadBack::Check`]
/// the bytes are read back as a whole ([`model::read_back`]) with the declarations of `imports`, the documents of the
/// import closure: the one check that the text holds the document. Declarations the format needs that neither the
/// document nor `imports` have are added with [`MissingDeclarations::Add`], else the document is not written. Literals
/// are written as `format` reads them ([`model::reading::as_read`]).
pub fn write_whole(
    document: &Document,
    format: Format,
    bom: bool,
    line_end: LineEnd,
    imports: &[&ParsedOntology],
    missing: MissingDeclarations,
    check: ReadBack,
) -> Result<model::Written, WriteError> {
    let document = as_read(document, format);
    let document = with_declarations(document.as_ref(), format, imports, missing)?;
    let document = document.as_ref();
    let bytes = match SyntaxLanguage::for_format(format) {
        Some(_) => write_new(document, format, line_end)?.into_bytes(),
        None => model::serialize(document, format)?,
    };
    let bytes = apply_file_format(&bytes, format, bom, line_end);
    match check {
        ReadBack::Check => Ok(model::read_back(format, bytes, document, imports)?),
        ReadBack::Skip => Ok(model::Written::unchecked(bytes)),
    }
}

/// `document` with its literals as `format` reads them; components that are the same there become one.
fn as_read(document: &Document, format: Format) -> Cow<'_, Document> {
    let store = document.store();
    let read: Vec<_> = store
        .iter()
        .filter_map(|(key, comp)| Some((key, model::reading::as_read(format, comp)?)))
        .collect();
    if read.is_empty() {
        return Cow::Borrowed(document);
    }
    let mut document = document.clone();
    let store = document.store_mut();
    for (key, comp) in read {
        // Neither fails but for an equal component in the store, which is what is wanted.
        let _ = store.remove(key);
        let _ = store.insert(comp);
    }
    Cow::Owned(document)
}

/// `document` with the declarations `format` needs that neither it nor `imports` have, as `missing` says.
fn with_declarations<'a>(
    document: &'a Document,
    format: Format,
    imports: &[&ParsedOntology],
    missing: MissingDeclarations,
) -> Result<Cow<'a, Document>, WriteError> {
    let store = document.store();
    let imported: HashSet<(EntityKind, &Iri)> = imports
        .iter()
        .flat_map(|import| &import.components)
        .filter_map(|comp| model::declared(&comp.component))
        .collect();
    let entities =
        model::missing_declarations(format, store.iter().map(|(_, comp)| comp), |kind, iri| {
            store.declarations(iri).any(|(k, _)| k == kind) || imported.contains(&(kind, iri))
        });
    if entities.is_empty() {
        return Ok(Cow::Borrowed(document));
    }
    if missing == MissingDeclarations::Reject {
        return Err(WriteError::MissingDeclarations { format, entities });
    }
    let mut document = document.clone();
    for declaration in model::declarations::declarations(&entities) {
        // Inserting fails only for an equal component in the store, which is what is wanted.
        let _ = document.store_mut().insert(declaration);
    }
    Ok(Cow::Owned(document))
}
