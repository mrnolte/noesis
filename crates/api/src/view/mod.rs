//! Rendered view data. The core owns OWL interpretation; rows carry axiom identity,
//! provenance and tokens, and views identify the revision they describe.

mod derived;
mod entities;
mod entity;
mod link;
mod name;
mod ontology;
mod order;
pub(crate) use ontology::cached as cached_copy;
mod patch;
mod reference;

use std::collections::{BTreeSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};

use model::annotation::{self as ann, ValueType};
use model::{
    Annotation, AxiomId, Comp, DocId, Document, EntityKind, Prefixes, Snapshot, Token, tokens,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use syntax::Sources;

use crate::dto::{AxiomIdDto, DocIdDto};
use crate::literal::{LiteralText, Literals, TextBlock, TextRun};
use crate::message::Message;
use crate::project::ProjectState;

pub(crate) use derived::{DerivedCache, DocDerived, DocFigures, Follow};
pub(crate) use entities::{EntityIndex, Focus, untouched};
pub use entities::{
    EntityKindCount, EntityKinds, EntityMatches, EntityNode, EntityOrigin, EntityPage, EntityPath,
    EntityScope, KINDS, OWL_THING, ScopeMode,
};
pub use entity::EntityView;
pub(crate) use entity::{
    PlaceCache, characteristic_title, entity_rows, entity_scope_of, group_slot, slot_title,
    view_entity, view_entity_paged, view_entity_rows,
};
pub(crate) use link::link_target;
pub use link::{LinkTarget, is_web_link};
pub use name::{Languages, NameDto, NameLang, NameSource, Rendering};
pub(crate) use name::{Names, keep_spelling, name_of};
pub use ontology::{
    CachedCopy, FIRST, ImportInfo, ImportRow, ImportSource, IndirectImport, LONG, MAX_PATHS,
    Metric, OntologyHeader, OntologyView, PrefixRow, Reorder, RowsView,
};
pub(crate) use ontology::{attempt, general_class_axiom_rows, view_ontology};
pub(crate) use order::{Order, property as ordered_property};
pub use patch::{EntityPatch, GroupOrder, OntologyPatch, SectionOrder};
pub(crate) use patch::{entity_patch, ontology_patch};
pub use reference::{
    DocumentView, ImportPathsView, NamespaceView, PathStep, PopupAxiom, ReferenceView,
};
pub(crate) use reference::{view_document, view_import_paths, view_namespace, view_reference};

/// How deep axiom annotations nest in a view.
pub const MAX_ANNOTATION_DEPTH: usize = 3;

/// A section of a view, e.g. „Description“.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Section {
    /// A stable id, e.g. `description`.
    pub id: String,
    /// The title, e.g. „Description“.
    pub title: Message,
    /// The groups.
    pub groups: Vec<Group>,
}

/// A group of rows, e.g. „SubClass Of“; a view lists the groups of an entity's kinds even when empty, so the UI
/// can offer to add to them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Group {
    /// A stable id, e.g. `class.subClassOf`.
    pub id: String,
    /// The title.
    pub title: Message,
    /// What the add row of the group takes; `None` if nothing can be added here (no editable current ontology,
    /// or a group without a form to type in). The core decides.
    pub add: Option<FieldKind>,
    /// The ids of all its rows, in order.
    pub ids: Vec<AxiomIdDto>,
    /// The rows: all of them, or of the first [`FIRST`] if there are more than [`LONG`]; the UI asks for the others as
    /// they come into sight (`view_rows`).
    pub rows: Vec<Row>,
}

/// A view whose rows the UI asks for (`view_rows`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum ViewRef {
    /// The view of an ontology document: its general class axioms.
    Ontology {
        /// The document.
        doc: DocIdDto,
    },
    /// The view of an entity: the rows of its groups.
    Entity {
        /// Its IRI.
        iri: crate::dto::SharedStr,
    },
}

/// One axiom as a view shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Row {
    /// The axiom.
    pub id: AxiomIdDto,
    /// Where it comes from.
    pub provenance: Provenance,
    /// What the row shows.
    pub tokens: Vec<TokenDto>,
    /// The axiom is stale: its block in the source text has an error.
    pub stale: Option<Stale>,
    /// What can be edited in place, with the text the field starts with; empty for read-only rows and rows without
    /// a form to type in. The core decides.
    pub fields: Vec<Field>,
    /// Property and value, if the row is an annotation (annotation assertion, ontology annotation).
    pub annotation: Option<AnnotationCell>,
    /// The annotations of the axiom, nested up to [`MAX_ANNOTATION_DEPTH`], in the order they show.
    pub annotations: Vec<NestedAnnotation>,
    /// Where the axiom is edited, if the row is a usage (column „Edit in“): the entities whose
    /// views hold it, or a part of the ontology view; empty in other groups and for a usage without owner.
    pub owners: Vec<OwnerDto>,
}

/// Where a usage is edited.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum OwnerDto {
    /// The view of an entity.
    Entity {
        /// Its IRI.
        iri: String,
        /// What it is; `None` for an IRI no document declares.
        kind: Option<EntityKindDto>,
        /// Its short name (references in rows are short names).
        text: String,
    },
    /// A part of the view of a document.
    Document {
        /// The document holding the axiom.
        doc: DocIdDto,
        /// Its short name, for „mfg › General Class Axioms“.
        name: String,
        /// The part.
        part: DocumentPart,
    },
}

/// A part of the ontology view that owns axioms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum DocumentPart {
    /// The general class axioms.
    GeneralClassAxioms,
    /// The header with the ontology annotations.
    Header,
}

/// The owners of `comp` in `document` as the column „Edit in“ shows them.
pub(crate) fn owner_dtos(
    comp: &Comp,
    document: &Document,
    literals: &Literals<'_>,
) -> Vec<OwnerDto> {
    model::frame::owners(comp)
        .into_iter()
        .map(|owner| match owner {
            model::frame::Owner::Entity { iri, kind } => {
                let iri = iri.to_string();
                OwnerDto::Entity {
                    kind: kind.or_else(|| literals.kind_of(&iri)).map(Into::into),
                    text: tokens::short_name(&iri, document.prefixes()),
                    iri,
                }
            }
            model::frame::Owner::GeneralClassAxioms => OwnerDto::Document {
                doc: document.id().into(),
                name: document_name(document),
                part: DocumentPart::GeneralClassAxioms,
            },
            model::frame::Owner::Header => OwnerDto::Document {
                doc: document.id().into(),
                name: document_name(document),
                part: DocumentPart::Header,
            },
        })
        .collect()
}

/// What a field of the inline editor takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum FieldKind {
    /// A Manchester expression, as the row shows it.
    Expression,
    /// An annotation: property, value as raw text, value type.
    Annotation,
    /// An IRI: an import, the ontology IRI, the version IRI.
    Iri,
    /// A characteristic of a property, on or off.
    Characteristic,
    /// A prefix: name and namespace.
    Prefix,
}

/// An editable field of a row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Field {
    /// What it takes.
    pub kind: FieldKind,
    /// The text it starts with when editing begins.
    pub text: String,
}

/// An annotation as a row shows it: the property grey, the value below or beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct AnnotationCell {
    /// The annotation property.
    pub property: TokenDto,
    /// The value.
    pub value: ValueCell,
}

/// The value of an annotation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ValueCell {
    /// The raw text: the lexical form of a literal, the IRI, the id of an anonymous individual.
    pub text: String,
    /// The value type.
    pub value_type: ValueTypeDto,
    /// The label of the value type tag: `@en`, `xsd:integer`, `IRI`, or empty for a plain literal.
    pub type_label: String,
    /// The value as shown: Markdown and references interpreted.
    pub display: LiteralText,
}

/// The type of an annotation value: the value type tag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum ValueTypeDto {
    /// A literal without language and datatype.
    Plain,
    /// A literal with a language tag.
    Language {
        /// The tag, e.g. `en`.
        tag: String,
    },
    /// A literal with a datatype.
    Datatype {
        /// The datatype IRI.
        iri: String,
    },
    /// An IRI.
    Iri,
    /// An anonymous individual.
    Anonymous,
}

impl From<&ValueType> for ValueTypeDto {
    fn from(value_type: &ValueType) -> ValueTypeDto {
        match value_type {
            ValueType::Plain => ValueTypeDto::Plain,
            ValueType::Language(tag) => ValueTypeDto::Language { tag: tag.clone() },
            ValueType::Datatype(iri) => ValueTypeDto::Datatype { iri: iri.clone() },
            ValueType::Iri => ValueTypeDto::Iri,
            ValueType::Anonymous => ValueTypeDto::Anonymous,
        }
    }
}

impl From<&ValueTypeDto> for ValueType {
    fn from(value_type: &ValueTypeDto) -> ValueType {
        match value_type {
            ValueTypeDto::Plain => ValueType::Plain,
            ValueTypeDto::Language { tag } => ValueType::Language(tag.clone()),
            ValueTypeDto::Datatype { iri } => ValueType::Datatype(iri.clone()),
            ValueTypeDto::Iri => ValueType::Iri,
            ValueTypeDto::Anonymous => ValueType::Anonymous,
        }
    }
}

/// An annotation of an axiom or of another annotation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct NestedAnnotation {
    /// The indexes from the axiom's annotations down to this one: its place in the axiom, which another annotation takes
    /// when one before it comes or goes. Not its place among those shown, which the settings order.
    pub path: Vec<u32>,
    /// What an edit names it by, with the axiom's id: the same as long as the annotation is, wherever it stands
    /// ([`annotation_mark`]).
    pub mark: String,
    /// Property and value.
    pub cell: AnnotationCell,
    /// The field, if it can be edited.
    pub fields: Vec<Field>,
    /// Its own annotations.
    pub annotations: Vec<NestedAnnotation>,
}

/// Where an axiom comes from: the UI derives lock symbol, ontology tag and grey display from it alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Provenance {
    /// The document holding it.
    pub doc: DocIdDto,
    /// Inferred by a reasoner rather than asserted; always `false` until the reasoner.
    pub inferred: bool,
    /// Whether it may be changed.
    pub editable: bool,
    /// Its document lies outside the import closure of the current ontology (shown grey).
    pub outside: bool,
}

/// A stale axiom: „Source text has an error in line n“.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Stale {
    /// The line of the first error, counted from 1.
    pub line: usize,
}

/// A loaded document as views name it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct DocRef {
    /// Its id.
    pub id: DocIdDto,
    /// A short name for tags: the file name without extension.
    pub name: String,
    /// The file.
    pub path: crate::paths::ShownPath,
    /// Whether it may be changed.
    pub editable: bool,
    /// Whether it has unsaved changes, or its file is gone and only a save would keep it (the tab marker).
    pub dirty: bool,
    /// Whether its file is gone: another program deleted it while a tab showed the document or it had changes of its
    /// own.
    pub gone: bool,
}

impl DocRef {
    pub(crate) fn of(state: &ProjectState, document: &Document) -> DocRef {
        DocRef {
            id: document.id().into(),
            name: document_name(document),
            path: state.shown(document.path()),
            editable: document.editable().is_editable(),
            dirty: document.dirty(),
            gone: document.gone(),
        }
    }
}

/// `vann:preferredNamespacePrefix`.
const PREFERRED_PREFIX: &str = "http://purl.org/vocab/vann/preferredNamespacePrefix";

/// The short name of a document for tabs and ontology tags: its `vann:preferredNamespacePrefix`,
/// else the last segment of its ontology IRI without extension, else the file name without extension.
pub(crate) fn document_name(document: &Document) -> String {
    let store = document.store();
    if let Some(prefix) =
        ann::ontology_values(store, PREFERRED_PREFIX).find(|p| !p.trim().is_empty())
    {
        return prefix.trim().to_owned();
    }
    let iri = store
        .ontology_ids()
        .next()
        .and_then(|(_, id)| id.iri.as_ref().map(ToString::to_string));
    if let Some(iri) = iri {
        let trimmed = iri.trim_end_matches(['/', '#']);
        let segment = trimmed.rsplit(['/', '#', ':']).next().unwrap_or(trimmed);
        let segment = match segment.rsplit_once('.') {
            Some((stem, ext)) if model::Format::from_extension(ext).is_some() => stem,
            _ => segment,
        };
        if !segment.is_empty() {
            return segment.to_owned();
        }
    }
    document
        .path()
        .file_stem()
        .unwrap_or(document.path().as_str())
        .to_owned()
}

/// The origin shown when only read-only documents declare an entity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ImportedFrom {
    /// The declaring document.
    pub doc: DocRef,
    /// Its title (`dcterms:title` …), else its short name.
    pub title: String,
}

impl ImportedFrom {
    pub(crate) fn of(state: &ProjectState, document: &Document) -> ImportedFrom {
        ImportedFrom {
            doc: DocRef::of(state, document),
            title: ontology::title(state, document).unwrap_or_else(|| document_name(document)),
        }
    }
}

/// The kind of an entity.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
pub enum EntityKindDto {
    /// A class.
    Class,
    /// An object property.
    ObjectProperty,
    /// A data property.
    DataProperty,
    /// An annotation property.
    AnnotationProperty,
    /// A named individual.
    NamedIndividual,
    /// A datatype.
    Datatype,
}

impl From<EntityKind> for EntityKindDto {
    fn from(kind: EntityKind) -> EntityKindDto {
        match kind {
            EntityKind::Class => EntityKindDto::Class,
            EntityKind::ObjectProperty => EntityKindDto::ObjectProperty,
            EntityKind::DataProperty => EntityKindDto::DataProperty,
            EntityKind::AnnotationProperty => EntityKindDto::AnnotationProperty,
            EntityKind::NamedIndividual => EntityKindDto::NamedIndividual,
            EntityKind::Datatype => EntityKindDto::Datatype,
        }
    }
}

impl From<EntityKindDto> for EntityKind {
    fn from(kind: EntityKindDto) -> EntityKind {
        match kind {
            EntityKindDto::Class => EntityKind::Class,
            EntityKindDto::ObjectProperty => EntityKind::ObjectProperty,
            EntityKindDto::DataProperty => EntityKind::DataProperty,
            EntityKindDto::AnnotationProperty => EntityKind::AnnotationProperty,
            EntityKindDto::NamedIndividual => EntityKind::NamedIndividual,
            EntityKindDto::Datatype => EntityKind::Datatype,
        }
    }
}

/// One token of a row ([`model::Token`]); every token has the text it shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum TokenDto {
    /// A keyword: `some`, `SubClassOf`.
    Keyword {
        /// The text.
        text: String,
    },
    /// A named entity; Ctrl+click follows it.
    Entity {
        /// What it is.
        kind: EntityKindDto,
        /// Its IRI.
        iri: String,
        /// The short name.
        text: String,
    },
    /// An IRI that is no entity in its place.
    Iri {
        /// The IRI.
        iri: String,
        /// The short form.
        text: String,
    },
    /// An anonymous individual.
    Anonymous {
        /// The text.
        text: String,
    },
    /// A literal.
    Literal {
        /// The lexical form.
        value: String,
        /// The language tag.
        lang: Option<String>,
        /// The datatype IRI.
        datatype: Option<String>,
        /// The text, quoted.
        text: String,
    },
    /// A number of a cardinality.
    Number {
        /// The text.
        text: String,
    },
    /// Punctuation.
    Punct {
        /// The text.
        text: String,
    },
    /// One space.
    Space {
        /// The text, `" "`.
        text: String,
    },
    /// A component without a Manchester form, in OWL Functional Syntax.
    Functional {
        /// The text.
        text: String,
    },
}

impl TokenDto {
    /// The text the token shows.
    pub fn text(&self) -> &str {
        match self {
            TokenDto::Keyword { text }
            | TokenDto::Entity { text, .. }
            | TokenDto::Iri { text, .. }
            | TokenDto::Anonymous { text }
            | TokenDto::Literal { text, .. }
            | TokenDto::Number { text }
            | TokenDto::Punct { text }
            | TokenDto::Space { text }
            | TokenDto::Functional { text } => text,
        }
    }
}

impl From<Token> for TokenDto {
    fn from(token: Token) -> TokenDto {
        let text = token.text();
        match token {
            Token::Keyword(_) => TokenDto::Keyword { text },
            Token::Entity { kind, iri, text } => TokenDto::Entity {
                kind: kind.into(),
                iri,
                text,
            },
            Token::Iri { iri, text } => TokenDto::Iri { iri, text },
            Token::Anonymous(_) => TokenDto::Anonymous { text },
            Token::Literal {
                value,
                lang,
                datatype,
                text,
            } => TokenDto::Literal {
                value,
                lang,
                datatype,
                text,
            },
            Token::Number(_) => TokenDto::Number { text },
            Token::Punct(_) => TokenDto::Punct { text },
            Token::Space => TokenDto::Space { text },
            Token::Functional(_) => TokenDto::Functional { text },
        }
    }
}

pub(crate) fn token_dtos(tokens: Vec<Token>) -> Vec<TokenDto> {
    tokens.into_iter().map(TokenDto::from).collect()
}

/// The row of `id` in `document` showing `shown`, without fields and annotations.
pub(crate) fn row(document: &Document, sources: &Sources, id: AxiomId, shown: Vec<Token>) -> Row {
    Row {
        id: id.into(),
        provenance: Provenance {
            doc: document.id().into(),
            inferred: false,
            editable: document.editable().is_editable(),
            outside: false,
        },
        tokens: token_dtos(shown),
        stale: sources.get(id.doc).and_then(|source| {
            source.stale(id.key).map(|broken| Stale {
                line: broken.line(source.text()),
            })
        }),
        fields: Vec::new(),
        annotation: None,
        annotations: Vec::new(),
        owners: Vec::new(),
    }
}

/// `row` with the annotations of its axiom `comp`, editable with its document, in the order `order`.
pub(crate) fn with_annotations(
    mut row: Row,
    comp: &Comp,
    prefixes: &Prefixes,
    literals: &Literals<'_>,
    order: &Order,
) -> Row {
    row.annotations = nested(
        ann::row_annotations(comp),
        &[],
        "",
        row.provenance.editable,
        prefixes,
        literals,
        order,
    );
    row
}

/// The mark of `annotation` under the annotation marked `parent` (empty: under the axiom): it stands for both with all
/// they say, their own annotations too.
pub(crate) fn annotation_mark(parent: &str, annotation: &Annotation) -> String {
    let mut hasher = DefaultHasher::new();
    (parent, annotation).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// The annotations `set` at `path`, of the annotation marked `parent`, as nested annotations, down to
/// [`MAX_ANNOTATION_DEPTH`]. `order` only decides where each shows: its path stays its place in `set`. In the order of
/// the document they stand as in `set`, as no text says where a single one is.
#[allow(clippy::too_many_arguments)]
fn nested(
    set: &model::Annotations,
    path: &[u32],
    parent: &str,
    editable: bool,
    prefixes: &Prefixes,
    literals: &Literals<'_>,
    order: &Order,
) -> Vec<NestedAnnotation> {
    if path.len() >= MAX_ANNOTATION_DEPTH {
        return Vec::new();
    }
    let mut set: Vec<(&Annotation, u32)> = set.iter().zip(0u32..).collect();
    if !order.follows_document() {
        set.sort_by_cached_key(|(annotation, _)| {
            let text = tokens::plain(&tokens::annotation(annotation, prefixes));
            (order.rank(annotation), text)
        });
    }
    set.into_iter()
        .map(|(annotation, i)| {
            let mut path = path.to_vec();
            path.push(i);
            let cell = annotation_cell(annotation, prefixes, literals);
            let mark = annotation_mark(parent, annotation);
            NestedAnnotation {
                fields: annotation_field(&cell)
                    .filter(|_| editable)
                    .into_iter()
                    .collect(),
                annotations: nested(
                    ann::nested(annotation),
                    &path,
                    &mark,
                    editable,
                    prefixes,
                    literals,
                    order,
                ),
                path,
                mark,
                cell,
            }
        })
        .collect()
}

/// The field of an annotation: its raw value; `None` for an anonymous individual, which cannot be typed in.
pub(crate) fn annotation_field(cell: &AnnotationCell) -> Option<Field> {
    (cell.value.value_type != ValueTypeDto::Anonymous).then(|| Field {
        kind: FieldKind::Annotation,
        text: cell.value.text.clone(),
    })
}

/// `annotation` as a cell: property token and value, read with `literals`.
pub(crate) fn annotation_cell(
    annotation: &Annotation,
    prefixes: &Prefixes,
    literals: &Literals<'_>,
) -> AnnotationCell {
    let parts = ann::parts(annotation);
    let property = TokenDto::Entity {
        kind: EntityKindDto::AnnotationProperty,
        text: tokens::short_name(&parts.property, prefixes),
        iri: parts.property.clone(),
    };
    let paragraph = |run: TextRun| LiteralText {
        markdown: false,
        blocks: vec![TextBlock::Paragraph {
            gap: 0,
            runs: vec![run],
        }],
    };
    let (type_label, display) = match &parts.value_type {
        ValueType::Iri => {
            let text = tokens::short_name(&parts.value, prefixes);
            let run = match literals.kind_of(&parts.value) {
                Some(kind) => TextRun::Entity {
                    kind: kind.into(),
                    iri: parts.value.clone(),
                    text,
                },
                None => TextRun::Link {
                    text,
                    href: parts.value.clone(),
                },
            };
            ("IRI".to_owned(), paragraph(run))
        }
        ValueType::Datatype(iri)
            if iri == model::xsd!("anyURI")
                && (parts.value.starts_with("http://") || parts.value.starts_with("https://")) =>
        {
            (
                tokens::short_name(iri, prefixes),
                paragraph(TextRun::Link {
                    text: parts.value.clone(),
                    href: parts.value.clone(),
                }),
            )
        }
        ValueType::Anonymous => (
            String::new(),
            paragraph(TextRun::Text {
                text: parts.value.clone(),
                bold: false,
                italic: false,
            }),
        ),
        literal => (
            match literal {
                ValueType::Language(tag) => format!("@{tag}"),
                ValueType::Datatype(iri) => tokens::short_name(iri, prefixes),
                _ => String::new(),
            },
            literals.text(&parts.value, &parts.property, prefixes),
        ),
    };
    AnnotationCell {
        property,
        value: ValueCell {
            text: parts.value,
            value_type: (&parts.value_type).into(),
            type_label,
            display,
        },
    }
}

/// One import of a document and the document it resolved to.
pub(crate) struct ImportEdge<'a> {
    /// The import component.
    pub(crate) id: AxiomId,
    /// The imported IRI.
    pub(crate) iri: String,
    /// How the resolver resolved it while loading; `None` for an import added since.
    pub(crate) resolution: Option<&'a resolver::Resolution>,
    /// The loaded document it resolved to.
    pub(crate) target: Option<DocId>,
}

/// The declarations of `document`, as an imported document for reading another (the RDF reader needs them to map
/// constructs that use imported entities).
pub(crate) fn declarations(document: &model::Document) -> model::ParsedOntology {
    model::ParsedOntology {
        format: document.format(),
        components: document
            .store()
            .iter()
            .filter(|(_, comp)| model::declared(&comp.component).is_some())
            .map(|(_, comp)| std::sync::Arc::new(comp.clone()))
            .collect(),
        prefixes: None,
        unmapped: model::Unmapped::default(),
        file: document.file().clone(),
    }
}

/// The imports between the loaded documents: the import components of the snapshot, resolved as while loading.
pub(crate) struct Imports<'a> {
    state: &'a ProjectState,
    snapshot: &'a Snapshot,
    sources: &'a Sources,
    graph: std::sync::Arc<crate::imports::ImportGraph>,
}

impl<'a> Imports<'a> {
    pub(crate) fn new(
        state: &'a ProjectState,
        snapshot: &'a Snapshot,
        sources: &'a Sources,
    ) -> Imports<'a> {
        Imports {
            state,
            snapshot,
            sources,
            graph: state.imports.graph(snapshot),
        }
    }

    /// The imports of `doc` in the order of its file where it has a source text, else by IRI.
    pub(crate) fn of(&self, doc: DocId) -> Vec<ImportEdge<'a>> {
        let Some(path) = self.snapshot.document(doc).map(|d| d.path()) else {
            return Vec::new();
        };
        let source = self.sources.get(doc);
        let position = |key| source.and_then(|source| syntax::position(source, key));
        let mut edges: Vec<ImportEdge<'a>> = self
            .graph
            .edges(doc)
            .iter()
            .map(|edge| ImportEdge {
                id: AxiomId { doc, key: edge.key },
                iri: edge.iri.clone(),
                resolution: self.state.imports.of(path, &edge.iri),
                target: edge.target,
            })
            .collect();
        edges.sort_by_cached_key(|e| {
            (
                position(e.id.key).unwrap_or((usize::MAX, usize::MAX)),
                e.iri.clone(),
            )
        });
        edges
    }

    /// `doc` and every document it imports directly or indirectly, in breadth-first order.
    pub(crate) fn closure(&self, doc: DocId) -> Vec<DocId> {
        let mut seen = BTreeSet::from([doc]);
        let mut order = vec![doc];
        let mut queue = VecDeque::from([doc]);
        while let Some(current) = queue.pop_front() {
            for edge in self.of(current) {
                if let Some(target) = edge.target
                    && seen.insert(target)
                {
                    order.push(target);
                    queue.push_back(target);
                }
            }
        }
        order
    }

    /// `doc` and its import closure with their versions in the snapshot, `doc` first: what a language is computed
    /// from.
    pub(crate) fn closure_documents(&self, doc: DocId) -> crate::language::key::Closure {
        self.closure(doc)
            .into_iter()
            .filter_map(|d| Some((d, std::sync::Arc::clone(self.snapshot.document(d)?))))
            .collect()
    }
}
