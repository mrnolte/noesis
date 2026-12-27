//! Why the writer refused a transaction.

use std::fmt;
use std::sync::Arc;

use logging::LogValue;
use model::wellformed::Malformed;
use model::{AxiomId, Comp, DocId, ReadOnly, Revision};

/// Why a transaction was not applied. The workspace is unchanged.
///
/// Checked in this order: the expected revision, unknown documents, read-only documents, documents whose source text
/// is still being mapped, conflicts with changes since the expected revision, source input and malformed
/// payloads. Commands then apply in order; the first failure rejects the transaction.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Rejection {
    /// The transaction changes read-only documents: each document once, ordered by id, with all reasons.
    #[error("read-only: {}", list(.0))]
    ReadOnly(Vec<ReadOnly>),
    /// The workspace changed since the expected revision in a way that touches the transaction.
    #[error("conflict: based on {expected}, now at {current}: {cause}")]
    Conflict {
        /// The revision the transaction was planned on.
        expected: Revision,
        /// The latest revision.
        current: Revision,
        /// What collides.
        cause: ConflictCause,
    },
    /// The expected revision is newer than the latest one; the sender's state cannot exist.
    #[error("expected revision {expected} does not exist yet (now at {current})")]
    UnknownRevision {
        /// The revision the transaction names.
        expected: Revision,
        /// The latest revision.
        current: Revision,
    },
    /// The transaction changes a document whose source text is still being mapped after loading; the
    /// API waits for the mapping, so only a command sent past it meets this.
    #[error("the source text of {0} is still being mapped")]
    SourcePending(DocId),
    /// Commands are invalid. The static checks report all violations; while applying, only the first, except that
    /// components a text would read back as others are reported for every document of the transaction.
    #[error("invalid: {}", list(.0))]
    Invalid(Vec<Violation>),
}

/// A part of a transaction the text of `doc` cannot hold as it is: RDF reads `components` back as `reads_as`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadBack {
    /// The document.
    pub doc: DocId,
    /// The components the text cannot hold.
    pub components: Vec<Arc<Comp>>,
    /// What the text reads them as.
    pub reads_as: Vec<Arc<Comp>>,
}

impl ReadBack {
    /// Whether this is the reading back of `components` as `reads_as` in `doc`.
    pub fn is(&self, doc: DocId, components: &[Arc<Comp>], reads_as: &[Arc<Comp>]) -> bool {
        self.doc == doc && self.components == components && self.reads_as == reads_as
    }
}

/// What a transaction takes of what the texts read back as other components than it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Accept {
    /// Nothing: the rejection names every reading back of the transaction.
    Nothing,
    /// Exactly these, as a rejection named them and the user agreed to.
    These(Vec<ReadBack>),
    /// All of them.
    All,
}

impl Rejection {
    /// Every reading back the rejection names, in the order the documents were written; none for any other
    /// rejection.
    pub fn read_backs(&self) -> Vec<ReadBack> {
        let Rejection::Invalid(violations) = self else {
            return Vec::new();
        };
        violations
            .iter()
            .filter_map(|v| match &v.kind {
                ViolationKind::NotWritable {
                    doc,
                    reason:
                        syntax::NotWritable::ReadsDifferently {
                            components,
                            reads_as,
                        },
                } => Some(ReadBack {
                    doc: *doc,
                    components: components.clone(),
                    reads_as: reads_as.clone(),
                }),
                _ => None,
            })
            .collect()
    }
}

/// What makes a transaction conflict with changes made since its expected revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConflictCause {
    /// These parts were changed meanwhile, ordered.
    Overlap(Vec<Touch>),
    /// The expected revision is older than the change history the writer keeps ([`HISTORY`](crate::HISTORY)),
    /// so overlaps cannot be ruled out.
    HistoryExpired,
}

impl fmt::Display for ConflictCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConflictCause::Overlap(touches) => write!(f, "changed meanwhile: {}", list(touches)),
            ConflictCause::HistoryExpired => f.write_str("history no longer available"),
        }
    }
}

/// A part of the workspace a transaction depends on or a change touched.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Touch {
    /// A component.
    Component(AxiomId),
    /// The ontology IRI and version IRI of a document.
    Header(DocId),
    /// One prefix of a document.
    Prefix(DocId, String),
    /// The source text of a document: any change of the document changes it.
    Text(DocId),
}

impl Touch {
    /// The document the touched part belongs to.
    pub fn doc(&self) -> DocId {
        match self {
            Touch::Component(id) => id.doc,
            Touch::Header(doc) | Touch::Prefix(doc, _) | Touch::Text(doc) => *doc,
        }
    }
}

impl fmt::Display for Touch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Touch::Component(id) => write!(f, "{id:?}"),
            Touch::Header(doc) => write!(f, "header of {doc}"),
            Touch::Prefix(doc, prefix) => write!(f, "prefix `{prefix}:` of {doc}"),
            Touch::Text(doc) => write!(f, "text of {doc}"),
        }
    }
}

/// One invalid command of a transaction.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("command {command}: {kind}")]
pub struct Violation {
    /// The index of the command in the transaction.
    pub command: usize,
    /// What is wrong.
    pub kind: ViolationKind,
}

/// What is wrong with a command.
///
/// Typed rather than a `Diagnostic`: `commands` cannot depend on `analysis`.
/// The API maps these to diagnostics with rule ids.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ViolationKind {
    /// The workspace has no such document.
    #[error("no document {0}")]
    UnknownDocument(DocId),
    /// The document has no component under this id.
    #[error("no component {0:?}")]
    UnknownComponent(AxiomId),
    /// `RestoreComponent` on an id that holds a component.
    #[error("{0:?} holds a component already")]
    KeyInUse(AxiomId),
    /// `RestoreComponent` on an id the document never issued.
    #[error("{0:?} was never issued")]
    KeyNotIssued(AxiomId),
    /// The document holds an equal component (annotations included) already.
    #[error("an equal component exists as {existing:?}")]
    Duplicate {
        /// The equal component.
        existing: AxiomId,
    },
    /// The component violates an OWL 2 structural rule. Changing a component reports only violations it did not
    /// have before, and `RestoreComponent` brings back a former state unchecked, so undo always works.
    #[error("{0}")]
    Malformed(Malformed),
    /// The document would get a second ontology id (header).
    #[error("the document has an ontology id already ({existing:?})")]
    SeveralOntologyIds {
        /// An ontology id of the document.
        existing: AxiomId,
    },
    /// An ontology id cannot be moved to another document.
    #[error("{0:?} is an ontology id and cannot be moved")]
    OntologyIdNotMovable(AxiomId),
    /// `MoveComponents` or `CopyComponents` names a component that is in the target document already.
    #[error("{0:?} is in the target document already")]
    SameDocument(AxiomId),
    /// Not a valid prefix name.
    #[error("`{0}` is not a valid prefix name")]
    InvalidPrefixName(String),
    /// A namespace that is not an absolute IRI.
    #[error("<{0}> is not an absolute IRI")]
    InvalidNamespace(String),
    /// The change cannot be written into the source text of the document; model and text
    /// stay as they were.
    #[error("cannot write the change into the text of {doc}: {reason}")]
    NotWritable {
        /// The document.
        doc: DocId,
        /// Why.
        reason: syntax::NotWritable,
    },
    /// `ApplyTextEdits` on a document without source text (OWL/XML, OFN, OBO).
    #[error("{0} has no source text")]
    NoSourceText(DocId),
    /// `ApplyTextEdits` on a document whose source text does not take input yet: RDF/XML follows every change from
    /// the structured editor but is read-only as text.
    #[error("input in the {language} source text of {doc} is not supported")]
    InputNotSupported {
        /// The document.
        doc: DocId,
        /// The language of its source text.
        language: syntax::SyntaxLanguage,
    },
    /// The edits of `ApplyTextEdits` do not fit the text, are out of order or overlap.
    #[error("invalid text edits for {doc}: {reason}")]
    InvalidTextEdits {
        /// The document.
        doc: DocId,
        /// Why.
        reason: syntax::EditsError,
    },
    /// The format of the document needs declarations of entities the change uses that neither the document nor its
    /// import closure has: its text would not read back to the change. Adding them to the transaction resolves it.
    #[error("{format} needs declarations of {} in {doc}", list_iris(entities))]
    MissingDeclarations {
        /// The document.
        doc: DocId,
        /// Its format.
        format: model::Format,
        /// The entities, sorted.
        entities: Vec<(model::EntityKind, model::Iri)>,
    },
    /// The change removes declarations that components of `doc`, the document or one importing it, still need in
    /// its format: its text would no longer read back to them.
    #[error(
        "{format} needs the declarations of {} that the change removes, in {doc}",
        list_iris(entities)
    )]
    DeclarationStillUsed {
        /// The document that needs them.
        doc: DocId,
        /// Its format.
        format: model::Format,
        /// The entities, sorted.
        entities: Vec<(model::EntityKind, model::Iri)>,
    },
    /// `RemovePrefix` on a prefix the document does not declare.
    #[error("{doc} declares no prefix `{prefix}:`")]
    UnknownPrefix {
        /// The document.
        doc: DocId,
        /// The prefix name.
        prefix: String,
    },
}

/// The IRIs of `entities` in angle brackets, separated by `, `.
fn list_iris(entities: &[(model::EntityKind, model::Iri)]) -> String {
    entities
        .iter()
        .map(|(_, iri)| format!("<{iri}>"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `items` separated by `; `.
fn list<T: fmt::Display>(items: &[T]) -> String {
    items
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Not what the commands hold: the documents, the revisions and how many violations there are.
impl LogValue for Rejection {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Rejection::ReadOnly(docs) => {
                f.write_str("read-only ")?;
                docs.iter().map(|doc| doc.doc).collect::<Vec<_>>().log(f)
            }
            Rejection::Conflict {
                expected, current, ..
            } => write!(f, "conflict, based on {expected}, now at {current}"),
            Rejection::UnknownRevision { expected, current } => {
                write!(f, "no revision {expected} yet, now at {current}")
            }
            Rejection::SourcePending(doc) => {
                write!(f, "the source text of {doc} is still being mapped")
            }
            Rejection::Invalid(violations) => write!(f, "invalid, {} violations", violations.len()),
        }
    }
}
