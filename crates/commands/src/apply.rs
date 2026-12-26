//! Checking and applying single commands, with their inverses.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use model::prefixes;
use model::wellformed::{self, Malformed, is_absolute_iri};
use model::{AxiomId, Change, Comp, Component, DocId, Document, OntologyId, Snapshot, StoreError};
use syntax::TextItem;

use crate::{ChangeSet, Command, Touch, ViolationKind};

/// What applying the commands of a transaction has done so far.
#[derive(Default)]
pub(crate) struct Progress {
    /// The inverse of each step, in the order of the steps; reversed, they undo the transaction.
    pub(crate) inverse: Vec<Command>,
    /// The ids added by `AddComponent`, `MoveComponents` and `CopyComponents`.
    pub(crate) created: Vec<AxiomId>,
    /// Every component a step changed.
    components: BTreeSet<AxiomId>,
    /// Every prefix a step changed.
    prefixes: BTreeSet<(DocId, String)>,
    /// The moves of `MoveInText`, in command order; the writer applies them to the source texts after the model
    /// commands.
    pub(crate) moves: Vec<Move>,
}

/// A move of `MoveInText`: the document, the item and the item it goes before.
pub(crate) type Move = (DocId, TextItem, Option<TextItem>);

/// The parts of the workspace `command` depends on: a change to one of them since the transaction's expected
/// revision is a conflict. `AddComponent` depends on nothing; a component added meanwhile that equals
/// it makes it a duplicate.
pub(crate) fn footprint(command: &Command) -> Vec<Touch> {
    match command {
        Command::AddComponent { .. } | Command::SetCurrentOntology { .. } => vec![],
        Command::RestoreComponent { id, .. }
        | Command::RemoveComponent { id }
        | Command::ReplaceComponent { id, .. }
        | Command::SetAxiomAnnotations { id, .. } => vec![Touch::Component(*id)],
        Command::SetOntologyIri { doc, .. } | Command::SetVersionIri { doc, .. } => {
            vec![Touch::Header(*doc)]
        }
        Command::SetPrefix { doc, prefix, .. } | Command::RemovePrefix { doc, prefix } => {
            vec![Touch::Prefix(*doc, prefix.clone())]
        }
        Command::MoveComponents { ids, .. } | Command::CopyComponents { ids, .. } => {
            ids.iter().copied().map(Touch::Component).collect()
        }
        Command::ApplyTextEdits { doc, .. } => vec![Touch::Text(*doc)],
        Command::MoveInText { doc, item, before } => [Some(item), before.as_ref()]
            .into_iter()
            .flatten()
            .map(|item| match item {
                TextItem::Component(key) => Touch::Component(AxiomId {
                    doc: *doc,
                    key: *key,
                }),
                TextItem::Prefix(name) => Touch::Prefix(*doc, name.clone()),
            })
            .collect(),
    }
}

/// The violations of the commands of `tx` that show without applying them, each with the index of its command:
/// what the writer checks before it applies anything. Components and prefixes of the documents in `input` come from
/// their source text and are not checked. A preview asks the same, so that it never shows as
/// possible what applying rejects; with fewer `input` documents it is at most stricter.
pub fn static_violations(
    tx: &crate::Transaction,
    base: &Snapshot,
    input: &BTreeSet<DocId>,
) -> Vec<crate::Violation> {
    tx.commands
        .iter()
        .enumerate()
        .flat_map(|(command, cmd)| {
            check_static(cmd, base, input)
                .into_iter()
                .map(move |kind| crate::Violation { command, kind })
        })
        .collect()
}

/// The violations of `command` that show without applying it: malformed payloads, prefixes and namespaces, and
/// moves into the same document. `base` is the state before the transaction. Components and prefixes of the
/// documents in `input` come from their source text, which may say what it likes, as when loading: they are not
/// checked.
pub(crate) fn check_static(
    command: &Command,
    base: &Snapshot,
    input: &BTreeSet<DocId>,
) -> Vec<ViolationKind> {
    match command {
        Command::AddComponent { doc, .. } if input.contains(doc) => vec![],
        Command::ReplaceComponent { id, .. } if input.contains(&id.doc) => vec![],
        Command::SetPrefix { doc, .. } if input.contains(doc) => vec![],
        Command::AddComponent { component, .. } => malformed(component, None),
        Command::ReplaceComponent { id, component } => malformed(component, base.component(*id)),
        Command::SetOntologyIri { iri: Some(iri), .. }
        | Command::SetVersionIri { iri: Some(iri), .. }
            if !is_absolute_iri(iri) =>
        {
            vec![ViolationKind::Malformed(Malformed::NotAbsoluteIri(
                iri.clone(),
            ))]
        }
        Command::SetPrefix {
            doc,
            prefix,
            namespace,
        } => {
            let Some(format) = base.document(*doc).map(|d| d.format()) else {
                return vec![ViolationKind::UnknownDocument(*doc)];
            };
            let mut found = Vec::new();
            if !prefixes::name_fits(format, prefix, namespace) {
                found.push(ViolationKind::InvalidPrefixName(prefix.clone()));
            }
            if !prefixes::namespace_fits(format, prefix, namespace) {
                found.push(ViolationKind::InvalidNamespace(namespace.clone()));
            }
            found
        }
        Command::MoveComponents { ids, to } | Command::CopyComponents { ids, to } => ids
            .iter()
            .filter(|id| id.doc == *to)
            .map(|id| ViolationKind::SameDocument(*id))
            .collect(),
        _ => vec![],
    }
}

/// The structural violations of `new` that `old` does not have already: a component loaded with a violation can
/// still be edited.
fn malformed(new: &Comp, old: Option<&Comp>) -> Vec<ViolationKind> {
    let before = old.map(wellformed::check).unwrap_or_default();
    wellformed::check(new)
        .into_iter()
        .filter(|m| !before.contains(m))
        .map(ViolationKind::Malformed)
        .collect()
}

/// What applying a command needs to know beyond the model.
pub(crate) struct Context<'a> {
    /// The documents with input in the transaction: their components come from their source text as they are.
    pub(crate) input: &'a BTreeSet<DocId>,
    /// Whether the source text of a document writes a blank node label ([`syntax::SourceText::writes_blank_label`]).
    pub(crate) writes_label: &'a dyn Fn(DocId, &str) -> bool,
}

/// Applies `command` to `change`; the static checks have passed and all documents exist and are editable.
pub(crate) fn apply(
    change: &mut Change<'_>,
    command: &Command,
    progress: &mut Progress,
    ctx: &Context<'_>,
) -> Result<(), ViolationKind> {
    match command {
        Command::AddComponent { doc, component } => {
            let component = entering(change, ctx, *doc, component);
            let id = add(change, *doc, &component, progress)?;
            progress.created.push(id);
        }
        Command::RestoreComponent { id, component } => {
            let document = document_mut(change, id.doc)?;
            if is_ontology_id(component) {
                single_ontology_id(document, None)?;
            }
            document
                .store_mut()
                .restore(id.key, Arc::clone(component))
                .map_err(|err| store_error(id.doc, err))?;
            progress.components.insert(*id);
            progress.inverse.push(Command::RemoveComponent { id: *id });
        }
        Command::RemoveComponent { id } => {
            remove(change, *id, progress)?;
        }
        Command::ReplaceComponent { id, component } => {
            let component = &entering(change, ctx, id.doc, component);
            let old = replace(change, *id, Arc::clone(component), progress)?;
            push_inverse(progress, *id, old, component, |old| {
                Command::ReplaceComponent {
                    id: *id,
                    component: old,
                }
            });
        }
        Command::SetAxiomAnnotations { id, annotations } => {
            let old = component(change, *id)?;
            let new = Comp {
                component: old.component.clone(),
                ann: annotations.clone(),
            };
            let new = read_there(change, ctx, id.doc, new.into());
            first(malformed(&new, Some(&old)))?;
            let old = replace(change, *id, Arc::clone(&new), progress)?;
            push_inverse(progress, *id, old, &new, |old| {
                Command::SetAxiomAnnotations {
                    id: *id,
                    annotations: old.ann.clone(),
                }
            });
        }
        Command::SetOntologyIri { doc, iri } => {
            set_header(change, *doc, progress, |id| id.iri = iri.clone())?;
        }
        Command::SetVersionIri { doc, iri } => {
            set_header(change, *doc, progress, |id| id.viri = iri.clone())?;
        }
        Command::SetPrefix {
            doc,
            prefix,
            namespace,
        } => {
            let old = document_mut(change, *doc)?
                .prefixes_mut()
                .set(prefix.clone(), namespace.clone());
            progress.prefixes.insert((*doc, prefix.clone()));
            progress.inverse.push(match old {
                Some(namespace) => Command::SetPrefix {
                    doc: *doc,
                    prefix: prefix.clone(),
                    namespace,
                },
                None => Command::RemovePrefix {
                    doc: *doc,
                    prefix: prefix.clone(),
                },
            });
        }
        Command::RemovePrefix { doc, prefix } => {
            let Some(namespace) = document_mut(change, *doc)?.prefixes_mut().remove(prefix) else {
                return Err(ViolationKind::UnknownPrefix {
                    doc: *doc,
                    prefix: prefix.clone(),
                });
            };
            progress.prefixes.insert((*doc, prefix.clone()));
            progress.inverse.push(Command::SetPrefix {
                doc: *doc,
                prefix: prefix.clone(),
                namespace,
            });
        }
        Command::MoveComponents { ids, to } | Command::CopyComponents { ids, to } => {
            let labels = moved_labels(change, ctx, ids, *to)?;
            for id in ids {
                let is_header = change
                    .document(id.doc)
                    .and_then(|doc| doc.store().get(id.key))
                    .map(is_ontology_id)
                    .ok_or(ViolationKind::UnknownComponent(*id))?;
                if is_header {
                    return Err(ViolationKind::OntologyIdNotMovable(*id));
                }
                let comp = if matches!(command, Command::MoveComponents { .. }) {
                    remove(change, *id, progress)?
                } else {
                    Arc::new(component(change, *id)?)
                };
                let rename = |l: &str| labels.get(&(id.doc, l.to_owned())).cloned();
                let comp = match model::rdf::rename_anonymous(&comp, &rename) {
                    Some(renamed) => Arc::new(renamed),
                    None => comp,
                };
                let comp = read_there(change, ctx, *to, comp);
                let moved = add(change, *to, &comp, progress)?;
                progress.created.push(moved);
            }
        }
        Command::SetCurrentOntology { doc } => {
            progress.inverse.push(Command::SetCurrentOntology {
                doc: change.current_ontology(),
            });
            change.set_current_ontology(*doc);
        }
        // The writer has combined the edits of each document already and applies them to the source texts.
        Command::ApplyTextEdits { .. } => {}
        Command::MoveInText { doc, item, before } => {
            document_mut(change, *doc)?;
            progress.moves.push((*doc, item.clone(), before.clone()));
        }
    }
    Ok(())
}

/// The net changes of the steps in `progress`: `base` is the state before, `change` the state after.
pub(crate) fn net_changes(base: &Snapshot, change: &Change<'_>, progress: &Progress) -> ChangeSet {
    let mut changed = ChangeSet::default();
    for id in &progress.components {
        let old = base.component(*id);
        let new = change
            .document(id.doc)
            .and_then(|doc| doc.store().get(id.key));
        let set = match (old, new) {
            (None, Some(_)) => &mut changed.added,
            (Some(_), None) => &mut changed.removed,
            (Some(old), Some(new)) if !std::ptr::eq(old, new) && old != new => {
                &mut changed.replaced
            }
            _ => continue,
        };
        set.insert(*id);
        if old.into_iter().chain(new).any(is_ontology_id) {
            changed.headers.insert(id.doc);
        }
    }
    for (doc, prefix) in &progress.prefixes {
        let old = base.document(*doc).and_then(|d| d.prefixes().get(prefix));
        let new = change.document(*doc).and_then(|d| d.prefixes().get(prefix));
        if old != new {
            changed.prefixes.insert((*doc, prefix.clone()));
        }
    }
    changed.current_ontology = base.current_ontology() != change.current_ontology();
    changed
}

/// `component` with its literals as `doc` reads them once they are written ([`model::reading::as_read`]); as it is for
/// a document with input, whose text says what it holds.
fn read_there(
    change: &Change<'_>,
    ctx: &Context<'_>,
    doc: DocId,
    component: Arc<Comp>,
) -> Arc<Comp> {
    match change.document(doc) {
        Some(document) if !ctx.input.contains(&doc) => {
            model::reading::shared_as_read(document.format(), &component)
        }
        _ => component,
    }
}

/// `component` as `doc` holds it: its literals as the text reads ([`read_there`]), its anonymous individuals under
/// labels the text of `doc` can write. One `doc` has already is that individual; one whose label the format does
/// not allow, or that the text uses for structure, gets its [`portable_label`](model::rdf::portable_label), which names
/// the same individual each time. As it is for a document with input, whose text says what it holds.
fn entering(
    change: &Change<'_>,
    ctx: &Context<'_>,
    doc: DocId,
    component: &Arc<Comp>,
) -> Arc<Comp> {
    let Some(document) = change.document(doc) else {
        return Arc::clone(component);
    };
    if ctx.input.contains(&doc) {
        return Arc::clone(component);
    }
    let store = document.store();
    let format = document.format();
    let component = &read_there(change, ctx, doc, Arc::clone(component));
    let rename = |label: &str| -> Option<String> {
        if store.has_anonymous(label)
            || (model::rdf::label_fits(format, label) && !(ctx.writes_label)(doc, label))
        {
            return None;
        }
        let base = model::rdf::portable_label(label);
        if store.has_anonymous(&base) || !(ctx.writes_label)(doc, &base) {
            return Some(base);
        }
        let taken =
            |candidate: &str| store.has_anonymous(candidate) || (ctx.writes_label)(doc, candidate);
        Some(model::rdf::free_label(&base, &taken))
    };
    match model::rdf::rename_anonymous(component, &rename) {
        Some(renamed) => Arc::new(renamed),
        None => Arc::clone(component),
    }
}

/// The new labels of the anonymous individuals of the components `ids` moved or copied to `to`, by source document and
/// label: an anonymous individual is one only within its document, so one keeps its label only if it fits, `to` uses it
/// for nothing and no other source document of `ids` has it; the others get free labels. The same label of one source
/// document stays one individual; brought by another command, it becomes another one. Into a document with input, as
/// they are.
fn moved_labels(
    change: &Change<'_>,
    ctx: &Context<'_>,
    ids: &[AxiomId],
    to: DocId,
) -> Result<HashMap<(DocId, String), String>, ViolationKind> {
    let target = change
        .document(to)
        .ok_or(ViolationKind::UnknownDocument(to))?;
    if ctx.input.contains(&to) {
        return Ok(HashMap::new());
    }
    let format = target.format();
    let used = |label: &str| target.store().has_anonymous(label) || (ctx.writes_label)(to, label);
    let mut labels: Vec<(DocId, String)> = Vec::new();
    for id in ids {
        let comp = change
            .document(id.doc)
            .and_then(|doc| doc.store().get(id.key))
            .ok_or(ViolationKind::UnknownComponent(*id))?;
        for name in model::rdf::anonymous_names(comp) {
            let label = (id.doc, model::rdf::anonymous_label(&name).to_owned());
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
    }
    labels.sort_unstable();
    let mut assigned: HashSet<String> = HashSet::new();
    let mut kept: HashSet<(DocId, String)> = HashSet::new();
    for (doc, label) in &labels {
        if model::rdf::label_fits(format, label) && !used(label) && assigned.insert(label.clone()) {
            kept.insert((*doc, label.clone()));
        }
    }
    let mut out = HashMap::new();
    for key in labels {
        if kept.contains(&key) {
            continue;
        }
        let taken = |candidate: &str| used(candidate) || assigned.contains(candidate);
        let new = model::rdf::free_label(&model::rdf::portable_label(&key.1), &taken);
        assigned.insert(new.clone());
        out.insert(key, new);
    }
    Ok(out)
}

fn add(
    change: &mut Change<'_>,
    doc: DocId,
    component: &Arc<Comp>,
    progress: &mut Progress,
) -> Result<AxiomId, ViolationKind> {
    let document = document_mut(change, doc)?;
    if is_ontology_id(component) {
        single_ontology_id(document, None)?;
    }
    let key = document
        .store_mut()
        .insert(Arc::clone(component))
        .map_err(|err| store_error(doc, err))?;
    let id = AxiomId { doc, key };
    progress.components.insert(id);
    progress.inverse.push(Command::RemoveComponent { id });
    Ok(id)
}

/// Removes the component `id` and returns it.
fn remove(
    change: &mut Change<'_>,
    id: AxiomId,
    progress: &mut Progress,
) -> Result<Arc<Comp>, ViolationKind> {
    let old = document_mut(change, id.doc)?
        .store_mut()
        .remove(id.key)
        .map_err(|err| store_error(id.doc, err))?;
    progress.components.insert(id);
    progress.inverse.push(Command::RestoreComponent {
        id,
        component: Arc::clone(&old),
    });
    Ok(old)
}

/// Replaces the component `id` and returns the old one; the caller records the inverse.
fn replace(
    change: &mut Change<'_>,
    id: AxiomId,
    component: Arc<Comp>,
    progress: &mut Progress,
) -> Result<Arc<Comp>, ViolationKind> {
    let document = document_mut(change, id.doc)?;
    if is_ontology_id(&component) {
        single_ontology_id(document, Some(id))?;
    }
    let old = document
        .store_mut()
        .replace(id.key, component)
        .map_err(|err| store_error(id.doc, err))?;
    progress.components.insert(id);
    Ok(old)
}

/// Records the inverse of changing the component `id` from `old` to `new`: normally `inverse(old)`. If `old` has
/// structural violations `new` lacks, the checks would refuse to bring them back, so the inverse removes the
/// component and restores `old` under the same id instead (`RestoreComponent` is unchecked), so its id survives undo.
fn push_inverse(
    progress: &mut Progress,
    id: AxiomId,
    old: Arc<Comp>,
    new: &Comp,
    inverse: impl FnOnce(Arc<Comp>) -> Command,
) {
    if malformed(&old, Some(new)).is_empty() {
        progress.inverse.push(inverse(old));
    } else {
        // The steps are reversed at the end: remove first, then restore.
        progress
            .inverse
            .push(Command::RestoreComponent { id, component: old });
        progress.inverse.push(Command::RemoveComponent { id });
    }
}

/// Changes the ontology id of `doc` with `edit`, creating it if the document has none.
fn set_header(
    change: &mut Change<'_>,
    doc: DocId,
    progress: &mut Progress,
    edit: impl FnOnce(&mut OntologyId),
) -> Result<(), ViolationKind> {
    let document = document_mut(change, doc)?;
    let headers: Vec<AxiomId> = document
        .store()
        .ontology_ids()
        .map(|(key, _)| AxiomId { doc, key })
        .collect();
    match headers[..] {
        [] => {
            let mut header = OntologyId {
                iri: None,
                viri: None,
            };
            edit(&mut header);
            let new: Comp = Component::OntologyID(header).into();
            if model::is_empty_header(&new.component) {
                return Ok(());
            }
            first(malformed(&new, None))?;
            add(change, doc, &Arc::new(new), progress)?;
        }
        [id] => {
            let old = component(change, id)?;
            let Component::OntologyID(mut header) = old.component.clone() else {
                return Err(ViolationKind::UnknownComponent(id));
            };
            edit(&mut header);
            let new = Comp {
                component: Component::OntologyID(header),
                ann: old.ann.clone(),
            };
            first(malformed(&new, Some(&old)))?;
            let new = Arc::new(new);
            let old = replace(change, id, Arc::clone(&new), progress)?;
            push_inverse(progress, id, old, &new, |old| Command::ReplaceComponent {
                id,
                component: old,
            });
        }
        [_, second, ..] => return Err(ViolationKind::SeveralOntologyIds { existing: second }),
    }
    Ok(())
}

/// `Err` if `document` has an ontology id other than `except`.
fn single_ontology_id(document: &Document, except: Option<AxiomId>) -> Result<(), ViolationKind> {
    let doc = document.id();
    match document
        .store()
        .ontology_ids()
        .map(|(key, _)| AxiomId { doc, key })
        .find(|id| Some(*id) != except)
    {
        Some(existing) => Err(ViolationKind::SeveralOntologyIds { existing }),
        None => Ok(()),
    }
}

pub(crate) fn is_ontology_id(comp: &Comp) -> bool {
    matches!(comp.component, Component::OntologyID(_))
}

fn document_mut<'c>(
    change: &'c mut Change<'_>,
    doc: DocId,
) -> Result<&'c mut Document, ViolationKind> {
    change
        .document_mut(doc)
        .ok_or(ViolationKind::UnknownDocument(doc))
}

/// The component `id` as it is now.
fn component(change: &Change<'_>, id: AxiomId) -> Result<Comp, ViolationKind> {
    change
        .document(id.doc)
        .and_then(|doc| doc.store().get(id.key))
        .cloned()
        .ok_or(ViolationKind::UnknownComponent(id))
}

fn first(violations: Vec<ViolationKind>) -> Result<(), ViolationKind> {
    match violations.into_iter().next() {
        Some(violation) => Err(violation),
        None => Ok(()),
    }
}

fn store_error(doc: DocId, err: StoreError) -> ViolationKind {
    let id = |key| AxiomId { doc, key };
    match err {
        StoreError::Duplicate(key) => ViolationKind::Duplicate { existing: id(key) },
        StoreError::UnknownKey(key) => ViolationKind::UnknownComponent(id(key)),
        StoreError::KeyInUse(key) => ViolationKind::KeyInUse(id(key)),
        StoreError::KeyNotIssued(key) => ViolationKind::KeyNotIssued(id(key)),
    }
}
