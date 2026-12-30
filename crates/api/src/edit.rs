//! Inline editing: the UI sends „field X of row Y has the text T“, never a whole
//! axiom. The core reads T in its context (expressions in Manchester Syntax, as shown) and plans the commands:
//! `ReplaceComponent` for a changed row (the id and the axiom annotations stay), `AddComponent` into the
//! current ontology for an add row, `SetAxiomAnnotations` for nested annotations. Text that reads
//! as the axiom the row already has plans nothing: no transaction, no event.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use model::annotation::{self as ann, ValueType};
use model::frame::{Slot, characteristic_axiom, is_general_class_axiom, place};
use model::manchester::{EntryContext, read_entry, read_general_class_axiom};
use model::wellformed::{is_absolute_iri, is_full_iri};
use model::{
    Annotation, AxiomId, Comp, ComponentKind, DocId, Document, Snapshot, declared, tokens,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use syntax::{Sources, Utf16Index};

use commands::{Command, Transaction};

use crate::dto::{AxiomIdDto, DocIdDto, RevisionDto};
use crate::error::ApiError;
use crate::message::{Message, msg};
use crate::project::ProjectState;
use crate::view::{ValueTypeDto, annotation_mark, entity_scope_of, group_slot};

/// An edit of one field (sent when the field is confirmed with Enter or by leaving it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct FieldEditDto {
    /// Which field.
    pub target: FieldTarget,
    /// Its new value.
    pub value: FieldValueDto,
    /// The revision the UI showed the field at: if the row changed since, the edit is a conflict.
    pub expected: RevisionDto,
}

/// Which field an edit is for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum FieldTarget {
    /// A field of an existing row, or of one of its nested annotations.
    Row {
        /// The row's axiom.
        id: AxiomIdDto,
        /// The mark of a nested annotation ([`NestedAnnotation::mark`](crate::view::NestedAnnotation::mark)); `None`
        /// for the row itself. An annotation the axiom does not have any more is not edited, nor is the one in its
        /// place.
        annotation: Option<String>,
        /// The entity of the view; expressions are read in its frame. `None` in an ontology view.
        subject: Option<String>,
    },
    /// The add row of a group of an entity view: a new component in an ontology.
    AddToEntity {
        /// The ontology that was the current one when the row was filled in; `None` if there was none.
        doc: Option<DocIdDto>,
        /// The entity.
        iri: String,
        /// The group, e.g. `class.subClassOf`.
        group: String,
    },
    /// The add row of an ontology view: a new component in that document (an explicit choice).
    AddToOntology {
        /// The document.
        doc: DocIdDto,
        /// Which add row.
        group: OntologyGroup,
    },
    /// A new annotation of an axiom, or of its nested annotation `annotation`.
    AddAnnotation {
        /// The axiom.
        id: AxiomIdDto,
        /// The mark of the annotated annotation; `None` for the axiom.
        annotation: Option<String>,
    },
    /// The ontology IRI or the version IRI of a document.
    Header {
        /// The document.
        doc: DocIdDto,
        /// Which one.
        field: HeaderField,
    },
    /// A prefix of a document.
    Prefix {
        /// The document.
        doc: DocIdDto,
        /// The prefix name before the edit; `None` adds a prefix.
        name: Option<String>,
    },
}

/// The add rows of an ontology view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum OntologyGroup {
    /// The ontology annotations.
    Annotations,
    /// The direct imports.
    Imports,
    /// General class axioms.
    GeneralClassAxioms,
}

/// A field of the ontology header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub enum HeaderField {
    /// The ontology IRI.
    OntologyIri,
    /// The version IRI.
    VersionIri,
}

/// The new value of a field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum FieldValueDto {
    /// The text of an expression or IRI field.
    Text {
        /// The text.
        text: String,
    },
    /// An annotation: the property as prefixed name or `<IRI>`, the value as raw text, the value type. A part that
    /// is `None` stays as the annotation the edit is for has it, whatever the view showed beside the field.
    Annotation {
        /// The property; a new annotation needs one.
        property: Option<String>,
        /// The value; empty for a new annotation without one.
        value: Option<String>,
        /// The value type; plain for a new annotation without one.
        value_type: Option<ValueTypeDto>,
    },
    /// A characteristic on or off.
    Toggle {
        /// On.
        on: bool,
    },
    /// A prefix name and namespace. A part that is `None` stays as the prefix has it; a new one needs both.
    Prefix {
        /// The name; `""` is the default prefix.
        name: Option<String>,
        /// The namespace IRI.
        namespace: Option<String>,
    },
    /// Remove the row, nested annotation or prefix.
    Delete,
}

/// Which part of a field an error is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum FieldPart {
    /// The text of an expression or IRI field, the value of an annotation.
    Text,
    /// The property of an annotation.
    Property,
    /// The value type of an annotation.
    ValueType,
    /// The name of a prefix.
    Name,
    /// The namespace of a prefix.
    Namespace,
    /// The field as a whole: it no longer exists, or nothing can be added there.
    Field,
}

/// Why a field edit cannot be planned: shown at the field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, thiserror::Error)]
#[error("{message}")]
pub struct FieldError {
    /// What is wrong, in one sentence.
    pub message: Message,
    /// Where in the text of the part, in UTF-16 code units.
    pub range: Option<RangeDto>,
    /// Which part of the field.
    pub part: FieldPart,
}

/// A range of UTF-16 code units (JavaScript string positions); in a source text editor positions, which count each
/// line break as one unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RangeDto {
    /// The first unit.
    pub from: usize,
    /// The unit after the last.
    pub to: usize,
}

impl RangeDto {
    /// The editor range of byte range `bytes` of source text `text`.
    pub(crate) fn of(text: &syntax::Text, bytes: &Range<usize>) -> RangeDto {
        RangeDto {
            from: text.to_editor(bytes.start),
            to: text.to_editor(bytes.end),
        }
    }
}

impl FieldError {
    fn new(part: FieldPart, message: Message) -> FieldError {
        FieldError {
            message,
            range: None,
            part,
        }
    }
}

impl From<FieldError> for ApiError {
    fn from(error: FieldError) -> ApiError {
        ApiError::Field(error)
    }
}

/// What an edit gave another name: an annotation of an axiom, whose mark follows what it says, what those in it say and
/// those it is in, or a prefix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Renamed {
    /// The axiom of the annotation; `None` for a prefix.
    pub axiom: Option<AxiomIdDto>,
    /// The mark or prefix name before the edit.
    pub before: String,
    /// The one after it.
    pub after: String,
}

/// What `commands` give another name.
fn renamed(snapshot: &Snapshot, commands: &[Command]) -> Vec<Renamed> {
    let mut out = Vec::new();
    for command in commands {
        let (id, new) = match command {
            Command::ReplaceComponent { id, component } => (*id, component.clone()),
            Command::SetAxiomAnnotations { id, annotations } => {
                let Some(old) = snapshot.component(*id) else {
                    continue;
                };
                let component = old.component.clone();
                let ann = annotations.clone();
                (*id, Comp { component, ann }.into())
            }
            Command::RemovePrefix { prefix, .. } => {
                let mut set = commands.iter().filter_map(|command| match command {
                    Command::SetPrefix { prefix, .. } => Some(prefix.clone()),
                    _ => None,
                });
                let before = prefix.clone();
                out.extend(set.next().map(|after| Renamed {
                    axiom: None,
                    before,
                    after,
                }));
                continue;
            }
            _ => continue,
        };
        let (Some(document), Some(old)) = (snapshot.document(id.doc), snapshot.component(id))
        else {
            continue;
        };
        let new = model::reading::shared_as_read(document.format(), &new);
        out.extend(renamed_in(id, old, &new));
    }
    out
}

/// What the change of the axioms `replaced` between `before` and `after` gave another name: undoing or redoing an edit
/// makes an annotation the one it was.
pub(crate) fn renamed_between(
    before: &Snapshot,
    after: &Snapshot,
    replaced: &BTreeSet<AxiomId>,
) -> Vec<Renamed> {
    let changed = replaced
        .iter()
        .filter_map(|id| Some((*id, before.component(*id)?, after.component(*id)?)));
    changed
        .flat_map(|(id, old, new)| renamed_in(id, old, new))
        .collect()
}

/// The annotations of the axiom `id` with another mark in `new` than in `old`.
fn renamed_in(id: AxiomId, old: &Comp, new: &Comp) -> Vec<Renamed> {
    let mut marks = Vec::new();
    let (old, new) = (ann::row_annotations(old), ann::row_annotations(new));
    changed_marks(("", old), ("", new), &mut marks);
    let axiom = Some(id.into());
    marks
        .into_iter()
        .map(|(before, after)| Renamed {
            axiom,
            before,
            after,
        })
        .collect()
}

/// The marks before and after of the annotations `old` that are `new`, each with the mark of the one they are in. An edit
/// changes at most one annotation of a set: the one only `old` has became the one only `new` has.
fn changed_marks(
    (old_parent, old): (&str, &model::Annotations),
    (new_parent, new): (&str, &model::Annotations),
    out: &mut Vec<(String, String)>,
) {
    let mut gone = old.iter().filter(|annotation| !new.contains(*annotation));
    let mut came = new.iter().filter(|annotation| !old.contains(*annotation));
    let edited = match (gone.next(), gone.next(), came.next(), came.next()) {
        (Some(before), None, Some(after), None) => Some((before, after)),
        _ => None,
    };
    let kept = old.iter().filter(|annotation| new.contains(*annotation));
    for (a, b) in kept
        .map(|annotation| (annotation, annotation))
        .chain(edited)
    {
        let (before, after) = (
            annotation_mark(old_parent, a),
            annotation_mark(new_parent, b),
        );
        if before != after {
            let (inner, inner_after) = (ann::nested(a), ann::nested(b));
            changed_marks((&before, inner), (&after, inner_after), out);
            out.push((before, after));
        }
    }
}

/// The transaction of `edit` on `snapshot` and what it renames; `None` if the field keeps its value.
pub(crate) fn plan_edit(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    edit: &FieldEditDto,
) -> Result<Option<(Transaction, Vec<Renamed>)>, ApiError> {
    let planned = match &edit.target {
        FieldTarget::Row {
            id,
            annotation,
            subject,
        } => {
            let id = AxiomId::from(*id);
            match annotation {
                None => edit_row(
                    state,
                    snapshot,
                    sources,
                    id,
                    subject.as_deref(),
                    &edit.value,
                )?,
                Some(mark) => edit_nested(snapshot, id, mark, &edit.value)?,
            }
        }
        FieldTarget::AddToEntity { doc, iri, group } => {
            let doc = doc.ok_or_else(no_current)?;
            let target = document(snapshot, doc.into())?;
            add_to_entity(state, snapshot, sources, (target, iri), group, &edit.value)?
        }
        FieldTarget::AddToOntology { doc, group } => {
            add_to_ontology(state, snapshot, sources, (*doc).into(), *group, &edit.value)?
        }
        FieldTarget::AddAnnotation { id, annotation } => {
            add_annotation(snapshot, (*id).into(), annotation.as_deref(), &edit.value)?
        }
        FieldTarget::Header { doc, field } => header(snapshot, (*doc).into(), *field, &edit.value)?,
        FieldTarget::Prefix { doc, name } => prefix(snapshot, (*doc).into(), name, &edit.value)?,
    };
    Ok(planned.map(|(label, commands)| {
        let renamed = renamed(snapshot, &commands);
        let transaction = Transaction {
            label: label.into(),
            commands,
            expected: edit.expected.into(),
        };
        (transaction, renamed)
    }))
}

/// The transaction that gives the values of the annotations `ids` the type `value_type`, all or none, and what it
/// renames; `None` if all have it. Two that say the same then become one, as an axiom is stated once.
pub(crate) fn plan_value_types(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    ids: &[AxiomIdDto],
    value_type: &ValueTypeDto,
    expected: RevisionDto,
) -> Result<Option<(Transaction, Vec<Renamed>)>, ApiError> {
    let value = FieldValueDto::Annotation {
        property: None,
        value: None,
        value_type: Some(value_type.clone()),
    };
    let mut commands: Vec<Command> = Vec::new();
    for id in ids {
        let of_node = component(snapshot, (*id).into())?;
        if ann::of_component(&of_node.component)
            .is_some_and(|a| ann::parts(a).value_type == ValueType::Anonymous)
        {
            // Its label is no text: as a literal the link to the node would be lost.
            return Err(FieldError::new(FieldPart::ValueType, msg!("field-anonymous-type")).into());
        }
        let Some((_, planned)) = edit_row(state, snapshot, sources, (*id).into(), None, &value)?
        else {
            continue;
        };
        for command in planned {
            let command = match command {
                Command::ReplaceComponent { id, component }
                    if snapshot
                        .document(id.doc)
                        .is_some_and(|d| d.store().find(&component).is_some())
                        || commands.iter().any(|other| {
                            matches!(other, Command::ReplaceComponent { id: of, component: there }
                                if of.doc == id.doc && *there == component)
                        }) =>
                {
                    Command::RemoveComponent { id }
                }
                command => command,
            };
            commands.push(command);
        }
    }
    if commands.is_empty() {
        return Ok(None);
    }
    let renamed = renamed(snapshot, &commands);
    let transaction = Transaction {
        label: msg!("undo-change-value-types", count = number(commands.len())).into(),
        commands,
        expected: expected.into(),
    };
    Ok(Some((transaction, renamed)))
}

/// A label and the commands of a planned edit.
type Planned = Option<(Message, Vec<Command>)>;

fn document(snapshot: &Snapshot, doc: DocId) -> Result<&Document, FieldError> {
    snapshot
        .document(doc)
        .map(|d| &**d)
        .ok_or_else(|| FieldError::new(FieldPart::Field, msg!("field-document-gone")))
}

fn component(snapshot: &Snapshot, id: AxiomId) -> Result<&Comp, FieldError> {
    snapshot
        .component(id)
        .ok_or_else(|| FieldError::new(FieldPart::Field, msg!("field-row-gone")))
}

fn text_of(value: &FieldValueDto) -> Result<&str, FieldError> {
    match value {
        FieldValueDto::Text { text } => Ok(text),
        _ => Err(FieldError::new(FieldPart::Field, msg!("field-takes-text"))),
    }
}

/// The data properties and datatypes declared in `scope`, for reading expressions (as stubs).
fn stubs(snapshot: &Snapshot, scope: &[DocId]) -> (Vec<String>, Vec<String>) {
    let mut data_properties = BTreeSet::new();
    let mut datatypes = BTreeSet::new();
    for document in scope.iter().filter_map(|d| snapshot.document(*d)) {
        let store = document.store();
        for (kind, out) in [
            (ComponentKind::DeclareDataProperty, &mut data_properties),
            (ComponentKind::DeclareDatatype, &mut datatypes),
        ] {
            for key in store.by_kind(kind) {
                if let Some(comp) = store.get(key)
                    && let Some((_, iri)) = declared(&comp.component)
                {
                    out.insert(iri.to_string());
                }
            }
        }
    }
    (
        data_properties.into_iter().collect(),
        datatypes.into_iter().collect(),
    )
}

/// An entry to read: the text typed into a field of `slot` in the frame of `subject` of `kind`.
struct Entry<'a> {
    subject: &'a str,
    kind: model::EntityKind,
    slot: Slot,
    text: &'a str,
}

fn read(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    document: &Document,
    entry: &Entry<'_>,
) -> Result<model::Component, FieldError> {
    let Entry {
        subject,
        kind,
        slot,
        text,
    } = *entry;
    let mut scope = entity_scope_of(state, snapshot, sources, &model::iri(subject));
    if !scope.contains(&document.id()) {
        scope.push(document.id());
    }
    let (data_properties, datatypes) = stubs(snapshot, &scope);
    let context = EntryContext {
        prefixes: document.prefixes(),
        data_properties: &data_properties,
        datatypes: &datatypes,
    };
    read_entry(kind, &model::iri(subject), slot, text, &context).map_err(|err| FieldError {
        range: err.range.map(|range| utf16_range(text, range)),
        message: crate::refusal::entry(&err.problem),
        part: FieldPart::Text,
    })
}

/// The general class axiom `text` says in `document`.
fn read_general(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    document: &Document,
    text: &str,
) -> Result<model::Component, FieldError> {
    let scope = crate::view::Imports::new(state, snapshot, sources).closure(document.id());
    let (data_properties, datatypes) = stubs(snapshot, &scope);
    let context = EntryContext {
        prefixes: document.prefixes(),
        data_properties: &data_properties,
        datatypes: &datatypes,
    };
    read_general_class_axiom(text, &context).map_err(|err| FieldError {
        range: err.range.map(|range| utf16_range(text, range)),
        message: crate::refusal::entry(&err.problem),
        part: FieldPart::Text,
    })
}

/// The UTF-16 range of byte range `range` of a field text, which counts line breaks as JavaScript strings do.
fn utf16_range(text: &str, range: Range<usize>) -> RangeDto {
    let index = Utf16Index::new(text);
    RangeDto {
        from: index.to_utf16(text, range.start),
        to: index.to_utf16(text, range.end),
    }
}

/// The IRI `text` names: `<IRI>`, a prefixed name with a known prefix, a bare name of the default prefix, or an
/// absolute IRI as it is.
pub(crate) fn iri_text(text: &str, prefixes: &model::Prefixes) -> Option<String> {
    let text = text.trim();
    let bracketed = text.starts_with('<');
    let known = text
        .split_once(':')
        .map_or(prefixes.get("").is_some(), |(name, _)| {
            tokens::expand(&format!("{name}:"), prefixes).is_some()
        });
    if bracketed || known {
        tokens::expand(text, prefixes).filter(|iri| is_absolute_iri(iri))
    } else if is_full_iri(text) {
        Some(text.to_owned()).filter(|iri| is_absolute_iri(iri))
    } else {
        None
    }
}

/// Whether `text` is a name without prefix and without brackets.
fn is_bare_name(text: &str) -> bool {
    let text = text.trim();
    !text.starts_with('<') && !text.contains(':')
}

/// The annotation a field edit describes, with the prefixes of `document`; `old`: the one it changes, which gives the
/// parts the edit does not name and its own annotations.
fn annotation_of(
    document: &Document,
    value: &FieldValueDto,
    old: Option<&Annotation>,
) -> Result<Annotation, FieldError> {
    let FieldValueDto::Annotation {
        property,
        value,
        value_type,
    } = value
    else {
        return Err(FieldError::new(
            FieldPart::Field,
            msg!("field-takes-annotation"),
        ));
    };
    let nested = old.map(|old| ann::nested(old).clone()).unwrap_or_default();
    let old = old.map(ann::parts);
    let iri = match (property, &old) {
        (None, Some(old)) => Some(old.property.clone()),
        // An empty text would be the default prefix alone.
        (text, _) => text
            .as_deref()
            .filter(|text| !text.trim().is_empty())
            .and_then(|text| iri_text(text, document.prefixes())),
    }
    .ok_or_else(|| FieldError::new(FieldPart::Property, msg!("field-property-unknown")))?;
    let same_value = value.is_none() && value_type.is_none();
    let (old_value, old_type) = old.map_or((String::new(), ValueType::Plain), |old| {
        (old.value, old.value_type)
    });
    let value = value.as_ref().unwrap_or(&old_value);
    let value_type = value_type.as_ref().map_or(old_type, ValueType::from);
    match &value_type {
        ValueType::Language(tag) if !ann::is_language_tag(tag) => {
            return Err(FieldError::new(
                FieldPart::ValueType,
                msg!("field-no-language-tag", tag = code(tag.clone())),
            ));
        }
        ValueType::Datatype(datatype) if !is_absolute_iri(datatype) => {
            return Err(FieldError::new(
                FieldPart::ValueType,
                msg!(
                    "field-datatype-not-absolute",
                    datatype = code(datatype.clone())
                ),
            ));
        }
        ValueType::Anonymous => {
            return Err(FieldError::new(
                FieldPart::ValueType,
                msg!("field-anonymous"),
            ));
        }
        _ => {}
    }
    let text = match value_type {
        _ if same_value => value.clone(),
        // A value needs to name its IRI itself: a bare name such as `0.2` (a literal before the type changed) is no
        // IRI here, it would only become one through the default prefix.
        ValueType::Iri if is_bare_name(value) => {
            return Err(FieldError::new(
                FieldPart::Text,
                msg!("field-iri-invalid", text = code(value.trim().to_owned())),
            ));
        }
        ValueType::Iri => iri_text(value, document.prefixes())
            .ok_or_else(|| FieldError::new(FieldPart::Text, msg!("field-type-iri")))?,
        _ => value.clone(),
    };
    Ok(ann::with_nested(
        &ann::build(&iri, &text, &value_type),
        nested,
    ))
}

fn edit_row(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    id: AxiomId,
    subject: Option<&str>,
    value: &FieldValueDto,
) -> Result<Planned, ApiError> {
    let document = document(snapshot, id.doc)?;
    let comp = component(snapshot, id)?;
    if matches!(value, FieldValueDto::Delete) {
        return Ok(Some((
            msg!("undo-delete-row"),
            vec![Command::RemoveComponent { id }],
        )));
    }
    let new = if let Some(annotation) = ann::of_component(&comp.component) {
        let annotation = annotation_of(document, value, Some(annotation))?;
        let label = msg!(
            "undo-edit",
            name = text(tokens::short_name(
                &ann::parts(&annotation).property,
                document.prefixes()
            ))
        );
        ann::with_annotation(&comp.component, annotation).map(|new| (label, new))
    } else if ann::imported(&comp.component).is_some() {
        let iri = import_iri(text_of(value)?)?;
        Some((
            msg!("undo-edit-import", iri = ontology(iri.clone())),
            ann::import(&iri),
        ))
    } else if subject.is_none() && is_general_class_axiom(&comp.component) {
        // In the ontology view, whole and of no entity.
        let text = text_of(value)?;
        let new = read_general(state, snapshot, sources, document, text)?;
        Some((msg!("undo-edit", name = text(text.trim().to_owned())), new))
    } else {
        let text = text_of(value)?;
        let subject =
            subject.ok_or_else(|| FieldError::new(FieldPart::Field, msg!("field-not-in-place")))?;
        let placed = place(comp, &model::iri(subject), document.prefixes());
        let kind = placed
            .kind
            .ok_or_else(|| FieldError::new(FieldPart::Field, msg!("field-not-in-place")))?;
        let entry = Entry {
            subject,
            kind,
            slot: placed.slot,
            text,
        };
        let new = read(state, snapshot, sources, document, &entry)?;
        Some((msg!("undo-edit", name = text(text.trim().to_owned())), new))
    };
    let Some((label, new)) = new else {
        return Err(FieldError::new(FieldPart::Field, msg!("field-not-in-place")).into());
    };
    let new = ann::annotated(new, comp.ann.clone());
    let new = model::reading::as_read(document.format(), &new).unwrap_or(new);
    if model::frame::same_axiom(&new.component, &comp.component) {
        return Ok(None);
    }
    Ok(Some((
        label,
        vec![Command::ReplaceComponent {
            id,
            component: new.into(),
        }],
    )))
}

pub(crate) fn import_iri(text: &str) -> Result<String, FieldError> {
    let text = text.trim();
    let iri = text
        .strip_prefix('<')
        .and_then(|t| t.strip_suffix('>'))
        .unwrap_or(text);
    if is_absolute_iri(iri) {
        Ok(iri.to_owned())
    } else {
        Err(FieldError::new(
            FieldPart::Text,
            msg!("field-type-absolute-iri"),
        ))
    }
}

/// What to do at the end of a path of nested annotations.
enum NestedOp {
    Replace(FieldValueDto),
    Remove,
    Add(FieldValueDto),
}

/// `set` with `op` applied to the annotation at `path`; `document` gives the prefixes.
fn apply_nested(
    document: &Document,
    set: &model::Annotations,
    path: &[u32],
    op: &NestedOp,
) -> Result<model::Annotations, FieldError> {
    let gone = || FieldError::new(FieldPart::Field, msg!("field-annotation-gone"));
    let Some((first, rest)) = path.split_first() else {
        let NestedOp::Add(value) = op else {
            return Err(gone());
        };
        let mut out = set.clone();
        out.insert(annotation_of(document, value, None)?);
        return Ok(out);
    };
    let at = set
        .iter()
        .nth(usize::try_from(*first).unwrap_or(usize::MAX))
        .ok_or_else(gone)?;
    let mut out = set.clone();
    out.remove(at);
    if rest.is_empty() {
        match op {
            NestedOp::Replace(value) => {
                out.insert(annotation_of(document, value, Some(at))?);
            }
            NestedOp::Remove => {}
            NestedOp::Add(_) => {
                let inner = apply_nested(document, ann::nested(at), rest, op)?;
                out.insert(ann::with_nested(at, inner));
            }
        }
    } else {
        let inner = apply_nested(document, ann::nested(at), rest, op)?;
        out.insert(ann::with_nested(at, inner));
    }
    Ok(out)
}

/// The path to the annotation marked `mark` in `set`, the annotations under the one marked `parent`.
fn path_to(set: &model::Annotations, parent: &str, mark: &str) -> Option<Vec<u32>> {
    set.iter().zip(0u32..).find_map(|(annotation, i)| {
        let here = annotation_mark(parent, annotation);
        if here == mark {
            return Some(vec![i]);
        }
        let mut path = path_to(ann::nested(annotation), &here, mark)?;
        path.insert(0, i);
        Some(path)
    })
}

/// `op` at the annotation marked `mark`, wherever it stands now; without a mark at the axiom.
fn set_annotations(
    snapshot: &Snapshot,
    id: AxiomId,
    mark: Option<&str>,
    op: NestedOp,
    label: Message,
) -> Result<Planned, ApiError> {
    let document = document(snapshot, id.doc)?;
    let comp = component(snapshot, id)?;
    let own = ann::row_annotations(comp);
    let path = match mark {
        None => Vec::new(),
        Some(mark) => path_to(own, "", mark)
            .ok_or_else(|| FieldError::new(FieldPart::Field, msg!("field-annotation-gone")))?,
    };
    if matches!(op, NestedOp::Add(_)) && path.len() >= crate::view::MAX_ANNOTATION_DEPTH {
        return Err(FieldError::new(FieldPart::Field, msg!("field-nesting")).into());
    }
    Ok(annotation_command(document, id, comp, &path, &op)?.map(|command| (label, vec![command])))
}

/// Apply a language quick fix to the same nested annotation as editing its type tag.
pub(crate) fn tag_nested(
    snapshot: &Snapshot,
    id: AxiomId,
    path: &[u32],
    tag: String,
) -> Option<Command> {
    let op = NestedOp::Replace(FieldValueDto::Annotation {
        property: None,
        value: None,
        value_type: Some(ValueTypeDto::Language { tag }),
    });
    annotation_command(
        snapshot.document(id.doc)?,
        id,
        snapshot.component(id)?,
        path,
        &op,
    )
    .ok()?
}

fn annotation_command(
    document: &Document,
    id: AxiomId,
    comp: &Comp,
    path: &[u32],
    op: &NestedOp,
) -> Result<Option<Command>, FieldError> {
    let own = ann::row_annotations(comp);
    let annotations = apply_nested(document, own, path, op)?;
    if annotations == *own {
        return Ok(None);
    }
    // An ontology annotation is annotated inside its annotation.
    let command = match ann::with_row_annotations(comp, annotations.clone()) {
        Some(component) => Command::ReplaceComponent {
            id,
            component: component.into(),
        },
        None => Command::SetAxiomAnnotations { id, annotations },
    };
    Ok(Some(command))
}

fn edit_nested(
    snapshot: &Snapshot,
    id: AxiomId,
    mark: &str,
    value: &FieldValueDto,
) -> Result<Planned, ApiError> {
    let op = match value {
        FieldValueDto::Delete => NestedOp::Remove,
        other => NestedOp::Replace(other.clone()),
    };
    let label = if matches!(op, NestedOp::Remove) {
        msg!("undo-delete-annotation")
    } else {
        msg!("undo-edit-annotation")
    };
    set_annotations(snapshot, id, Some(mark), op, label)
}

fn add_annotation(
    snapshot: &Snapshot,
    id: AxiomId,
    mark: Option<&str>,
    value: &FieldValueDto,
) -> Result<Planned, ApiError> {
    set_annotations(
        snapshot,
        id,
        mark,
        NestedOp::Add(value.clone()),
        msg!("undo-add-annotation"),
    )
}

/// The current ontology, where new axioms go.
fn current(snapshot: &Snapshot) -> Result<&Document, FieldError> {
    snapshot
        .current_ontology()
        .and_then(|doc| snapshot.document(doc))
        .map(|d| &**d)
        .ok_or_else(no_current)
}

fn no_current() -> FieldError {
    FieldError::new(FieldPart::Field, msg!("check-no-current-ontology"))
}

fn add_to_entity(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    (target, iri): (&Document, &str),
    group: &str,
    value: &FieldValueDto,
) -> Result<Planned, ApiError> {
    let (kind, slot) = group_slot(group)
        .ok_or_else(|| FieldError::new(FieldPart::Field, msg!("field-group-closed")))?;
    // As for its view: an entity nothing names any more is not made again by a row for it.
    let entity = model::iri(iri);
    let named = |document: &Arc<Document>| document.store().by_iri(&entity).next().is_some();
    if !snapshot.documents().any(named) {
        return Err(ApiError::UnknownEntity(iri.to_owned()));
    }
    let doc = target.id();
    let name = tokens::short_name(iri, target.prefixes());
    match (slot, value) {
        (Slot::Annotation, value) => {
            let annotation = annotation_of(target, value, None)?;
            let label = msg!(
                "undo-add-to",
                name = text(tokens::short_name(
                    &ann::parts(&annotation).property,
                    target.prefixes()
                )),
                entity = text(name)
            );
            let component = ann::assertion(iri, annotation);
            Ok(Some((label, vec![add(doc, component)])))
        }
        (Slot::Characteristic(characteristic), FieldValueDto::Toggle { on }) => {
            let kind = kind.ok_or_else(|| {
                FieldError::new(FieldPart::Field, msg!("field-no-characteristic"))
            })?;
            let present: Vec<AxiomId> = entity_scope_of(state, snapshot, sources, &entity)
                .into_iter()
                .filter_map(|d| snapshot.document(d).map(|document| (d, document)))
                .flat_map(|(d, document)| {
                    let store = document.store();
                    store
                        .by_iri(&entity)
                        .filter(|key| {
                            store.get(*key).is_some_and(|comp| {
                                place(comp, &entity, document.prefixes()).slot == slot
                            })
                        })
                        .map(move |key| AxiomId { doc: d, key })
                        .collect::<Vec<_>>()
                })
                .collect();
            let title = crate::view::characteristic_title(characteristic);
            if *on {
                if !present.is_empty() {
                    return Ok(None);
                }
                let component =
                    characteristic_axiom(kind, &entity, characteristic).ok_or_else(|| {
                        FieldError::new(FieldPart::Field, msg!("field-no-characteristic"))
                    })?;
                Ok(Some((
                    msg!(
                        "undo-make-characteristic",
                        entity = text(name),
                        characteristic = message(title)
                    ),
                    vec![add(doc, component)],
                )))
            } else if present.is_empty() {
                Ok(None)
            } else {
                Ok(Some((
                    msg!(
                        "undo-unmake-characteristic",
                        entity = text(name),
                        characteristic = message(title)
                    ),
                    present
                        .into_iter()
                        .map(|id| Command::RemoveComponent { id })
                        .collect(),
                )))
            }
        }
        (slot, value) => {
            let kind = kind
                .ok_or_else(|| FieldError::new(FieldPart::Field, msg!("field-nothing-to-add")))?;
            let text = text_of(value)?;
            let entry = Entry {
                subject: iri,
                kind,
                slot,
                text,
            };
            let component = read(state, snapshot, sources, target, &entry)?;
            Ok(Some((
                msg!("undo-add", name = text(text.trim().to_owned())),
                vec![add(doc, component)],
            )))
        }
    }
}

fn add(doc: DocId, component: model::Component) -> Command {
    Command::AddComponent {
        doc,
        component: Comp::from(component).into(),
    }
}

fn add_to_ontology(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    doc: DocId,
    group: OntologyGroup,
    value: &FieldValueDto,
) -> Result<Planned, ApiError> {
    let document = document(snapshot, doc)?;
    match group {
        OntologyGroup::Annotations => {
            let annotation = annotation_of(document, value, None)?;
            let label = msg!(
                "undo-add",
                name = text(tokens::short_name(
                    &ann::parts(&annotation).property,
                    document.prefixes()
                ))
            );
            Ok(Some((
                label,
                vec![add(doc, ann::ontology_annotation(annotation))],
            )))
        }
        OntologyGroup::Imports => {
            let iri = import_iri(text_of(value)?)?;
            Ok(Some((
                msg!("undo-add-import", iri = ontology(iri.clone())),
                vec![add(doc, ann::import(&iri))],
            )))
        }
        OntologyGroup::GeneralClassAxioms => {
            let component = read_general(state, snapshot, sources, document, text_of(value)?)?;
            Ok(Some((
                msg!("undo-add-general-class-axiom"),
                vec![add(doc, component)],
            )))
        }
    }
}

fn header(
    snapshot: &Snapshot,
    doc: DocId,
    field: HeaderField,
    value: &FieldValueDto,
) -> Result<Planned, ApiError> {
    let document = document(snapshot, doc)?;
    let text = text_of(value)?.trim();
    let iri = if text.is_empty() {
        None
    } else {
        Some(import_iri(text)?)
    };
    let (old_iri, old_version) = document
        .store()
        .ontology_ids()
        .next()
        .map(|(_, id)| {
            (
                id.iri.as_ref().map(ToString::to_string),
                id.viri.as_ref().map(ToString::to_string),
            )
        })
        .unwrap_or_default();
    let (old, label, command) = match field {
        HeaderField::OntologyIri => (
            old_iri,
            msg!("undo-edit-ontology-iri"),
            Command::SetOntologyIri {
                doc,
                iri: iri.as_deref().map(model::iri),
            },
        ),
        HeaderField::VersionIri => (
            old_version,
            msg!("undo-edit-version-iri"),
            Command::SetVersionIri {
                doc,
                iri: iri.as_deref().map(model::iri),
            },
        ),
    };
    if old == iri {
        return Ok(None);
    }
    Ok(Some((label, vec![command])))
}

fn prefix(
    snapshot: &Snapshot,
    doc: DocId,
    old: &Option<String>,
    value: &FieldValueDto,
) -> Result<Planned, ApiError> {
    let document = document(snapshot, doc)?;
    match value {
        FieldValueDto::Delete => {
            let Some(name) = old else {
                return Ok(None);
            };
            Ok(Some((
                msg!("undo-delete-prefix", prefix = text(format!("{name}:"))),
                vec![Command::RemovePrefix {
                    doc,
                    prefix: name.clone(),
                }],
            )))
        }
        FieldValueDto::Prefix { name, namespace } => {
            let before = old
                .as_deref()
                .and_then(|old| Some((old, document.prefixes().get(old)?)));
            // Renamed or deleted meanwhile, it is not made anew from the part the edit names.
            if before.is_none() && old.is_some() {
                return Err(FieldError::new(FieldPart::Field, msg!("field-row-gone")).into());
            }
            let (old_name, old_namespace) = before.unwrap_or_default();
            let name = name.as_deref().unwrap_or(old_name);
            let name = name.trim().trim_end_matches(':').to_owned();
            let namespace = namespace.as_deref().unwrap_or(old_namespace);
            let namespace = namespace
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .to_owned();
            // A new prefix needs a name of its own; the default prefix changes only in its row.
            if old.is_none() && name.is_empty() {
                return Err(FieldError::new(FieldPart::Name, msg!("field-type-prefix")).into());
            }
            if old.as_deref() != Some(name.as_str()) && document.prefixes().get(&name).is_some() {
                return Err(FieldError::new(
                    FieldPart::Name,
                    msg!("field-prefix-exists", prefix = code(format!("{name}:"))),
                )
                .into());
            }
            let format = document.format();
            if !model::prefixes::name_fits(format, &name, &namespace) {
                return Err(FieldError::new(
                    FieldPart::Name,
                    msg!("field-prefix-invalid", name = code(name.clone())),
                )
                .into());
            }
            if !is_absolute_iri(&namespace) {
                return Err(
                    FieldError::new(FieldPart::Namespace, msg!("field-type-absolute-iri")).into(),
                );
            }
            if !model::prefixes::namespace_fits(format, &name, &namespace) {
                return Err(FieldError::new(
                    FieldPart::Namespace,
                    msg!("field-namespace-reserved"),
                )
                .into());
            }
            let unchanged = old.as_deref() == Some(name.as_str())
                && document.prefixes().get(&name) == Some(namespace.as_str());
            if unchanged {
                return Ok(None);
            }
            let mut commands = Vec::new();
            if let Some(old) = old
                && *old != name
            {
                commands.push(Command::RemovePrefix {
                    doc,
                    prefix: old.clone(),
                });
            }
            commands.push(Command::SetPrefix {
                doc,
                prefix: name.clone(),
                namespace,
            });
            let label = match old {
                Some(_) => msg!("undo-edit-prefix", prefix = text(format!("{name}:"))),
                None => msg!("undo-add-prefix", prefix = text(format!("{name}:"))),
            };
            Ok(Some((label, commands)))
        }
        _ => Err(FieldError::new(FieldPart::Field, msg!("field-takes-prefix")).into()),
    }
}

/// The transaction that copies the components `ids` into the current ontology („Copy to Current
/// Ontology“ for read-only rows), with their annotations; what it has already is left out. An axiom about an anonymous
/// individual is not: the one of the same label there is another ([`Command::CopyComponents`]).
pub(crate) fn plan_copy(
    snapshot: &Snapshot,
    ids: &[AxiomIdDto],
    expected: RevisionDto,
) -> Result<Transaction, ApiError> {
    let target = current(snapshot)?;
    let mut copied: Vec<AxiomId> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut coming = BTreeSet::new();
    for id in ids {
        let id = AxiomId::from(*id);
        let comp = component(snapshot, id)?;
        let there = model::reading::read_as(target.format(), comp);
        let known = model::rdf::anonymous_names(comp).is_empty()
            && (target.store().find(&there).is_some() || !coming.insert(there));
        if known || id.doc == target.id() || !seen.insert(id) {
            continue;
        }
        copied.push(id);
    }
    if copied.is_empty() {
        return Err(ApiError::Invalid(msg!(
            "error-axioms-there",
            file = text(crate::view::document_name(target)),
            count = number(ids.len())
        )));
    }
    Ok(Transaction {
        label: msg!(
            "undo-copy-axioms",
            count = number(copied.len()),
            file = text(crate::view::document_name(target))
        )
        .into(),
        commands: vec![Command::CopyComponents {
            ids: copied,
            to: target.id(),
        }],
        expected: expected.into(),
    })
}

/// A row whose place in the source text can change: an ontology annotation, an import, a general class
/// axiom, or a prefix declaration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum TextItemDto {
    /// A component of the document.
    Component {
        /// The component.
        id: AxiomIdDto,
    },
    /// A prefix declaration.
    Prefix {
        /// The prefix name; `""` is the default prefix.
        name: String,
    },
}

impl TextItemDto {
    fn item(&self, doc: DocId) -> Result<syntax::TextItem, ApiError> {
        match self {
            TextItemDto::Component { id } => {
                let id: AxiomId = (*id).into();
                if id.doc != doc {
                    return Err(ApiError::UnknownDocument(id.doc));
                }
                Ok(syntax::TextItem::Component(id.key))
            }
            TextItemDto::Prefix { name } => Ok(syntax::TextItem::Prefix(name.clone())),
        }
    }
}

/// The transaction that moves `item` right before `before` (`None`: to the end of its group) in the text of `doc`,
/// labelled after the group.
pub(crate) fn plan_move(
    snapshot: &Snapshot,
    doc: DocId,
    item: &TextItemDto,
    before: Option<&TextItemDto>,
    expected: RevisionDto,
) -> Result<Transaction, ApiError> {
    let document = snapshot
        .document(doc)
        .ok_or(ApiError::UnknownDocument(doc))?;
    let moved = item.item(doc)?;
    let target = before.map(|b| b.item(doc)).transpose()?;
    let label = match syntax::group_of(document, &moved) {
        Some(syntax::TextGroup::OntologyAnnotations) => msg!("undo-move-annotation"),
        Some(syntax::TextGroup::Imports) => msg!("undo-move-import"),
        Some(syntax::TextGroup::GeneralClassAxioms) => msg!("undo-move-general-class-axiom"),
        Some(syntax::TextGroup::Prefixes) => msg!("undo-move-prefix"),
        // The writer rejects it with its reason.
        None => msg!("undo-move"),
    };
    Ok(Transaction {
        label: label.into(),
        commands: vec![Command::MoveInText {
            doc,
            item: moved,
            before: target,
        }],
        expected: expected.into(),
    })
}

/// The value types the popover offers for a document: languages of its closure by frequency, then the
/// datatypes of the OWL 2 datatype map and those the closure declares.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ValueTypes {
    /// The revision.
    pub revision: RevisionDto,
    /// Language tags, most used first.
    pub languages: Vec<String>,
    /// Datatypes.
    pub datatypes: Vec<DatatypeRef>,
}

/// A datatype the popover offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct DatatypeRef {
    /// Its IRI.
    pub iri: String,
    /// Its short name in the document.
    pub name: String,
}

/// The datatypes of the OWL 2 datatype map (OWL 2 Structural Specification, section 4).
const DATATYPE_MAP: [&str; 34] = [
    model::xsd!("string"),
    model::rdf!("langString"),
    model::xsd!("boolean"),
    model::xsd!("integer"),
    model::xsd!("decimal"),
    model::xsd!("double"),
    model::xsd!("float"),
    model::xsd!("dateTime"),
    model::xsd!("dateTimeStamp"),
    model::xsd!("anyURI"),
    model::xsd!("nonNegativeInteger"),
    model::xsd!("positiveInteger"),
    model::xsd!("nonPositiveInteger"),
    model::xsd!("negativeInteger"),
    model::xsd!("long"),
    model::xsd!("int"),
    model::xsd!("short"),
    model::xsd!("byte"),
    model::xsd!("unsignedLong"),
    model::xsd!("unsignedInt"),
    model::xsd!("unsignedShort"),
    model::xsd!("unsignedByte"),
    model::xsd!("normalizedString"),
    model::xsd!("token"),
    model::xsd!("language"),
    model::xsd!("Name"),
    model::xsd!("NCName"),
    model::xsd!("NMTOKEN"),
    model::xsd!("hexBinary"),
    model::xsd!("base64Binary"),
    model::owl!("real"),
    model::owl!("rational"),
    model::rdf!("PlainLiteral"),
    model::rdf!("XMLLiteral"),
];

/// The value types for document `doc` and its closure `closure`.
pub(crate) fn value_types(
    snapshot: &Snapshot,
    doc: DocId,
    closure: &[DocId],
    content: &[String],
) -> Result<ValueTypes, ApiError> {
    let document = snapshot
        .document(doc)
        .ok_or(ApiError::UnknownDocument(doc))?;
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut declared_types = BTreeSet::new();
    for d in closure.iter().filter_map(|d| snapshot.document(*d)) {
        let store = d.store();
        for kind in [
            ComponentKind::AnnotationAssertion,
            ComponentKind::OntologyAnnotation,
        ] {
            for key in store.by_kind(kind) {
                if let Some(comp) = store.get(key)
                    && let Some(annotation) = ann::of_component(&comp.component)
                    && let ValueType::Language(tag) = ann::parts(annotation).value_type
                {
                    *counts.entry(tag).or_default() += 1;
                }
            }
        }
        for key in store.by_kind(ComponentKind::DeclareDatatype) {
            if let Some(comp) = store.get(key)
                && let Some((_, iri)) = declared(&comp.component)
            {
                declared_types.insert(iri.to_string());
            }
        }
    }
    // The content languages first, in their order, then by use, then by tag.
    for tag in content {
        if !counts.keys().any(|known| known.eq_ignore_ascii_case(tag)) {
            counts.insert(tag.clone(), 0);
        }
    }
    let rank = |tag: &str| {
        content
            .iter()
            .position(|c| c.eq_ignore_ascii_case(tag))
            .unwrap_or(usize::MAX)
    };
    let mut languages: Vec<(String, usize)> = counts.into_iter().collect();
    languages.sort_by(|a, b| {
        rank(&a.0)
            .cmp(&rank(&b.0))
            .then(b.1.cmp(&a.1))
            .then(a.0.cmp(&b.0))
    });
    let mut datatypes: Vec<String> = DATATYPE_MAP.iter().map(|s| (*s).to_owned()).collect();
    for iri in declared_types {
        if !datatypes.contains(&iri) {
            datatypes.push(iri);
        }
    }
    Ok(ValueTypes {
        revision: snapshot.revision().into(),
        languages: languages.into_iter().map(|(tag, _)| tag).collect(),
        datatypes: datatypes
            .into_iter()
            .map(|iri| DatatypeRef {
                name: tokens::short_name(&iri, document.prefixes()),
                iri,
            })
            .collect(),
    })
}
