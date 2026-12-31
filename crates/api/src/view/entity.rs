//! The view of one entity: declarations, annotations, characteristics,
//! description and usages over all loaded documents. Rows outside the current ontology's import closure are
//! marked separately. Every component that mentions the entity is in exactly one group.

use std::collections::{BTreeMap, BTreeSet};

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use model::frame::{Characteristic, Slot, operands, place, section_keyword};
use model::{AxiomId, AxiomKey, Comp, DocId, EntityKind, Prefixes, Snapshot, tokens};
use serde::Serialize;
use specta::Type;
use syntax::Sources;

use super::ontology::{FIRST, LONG};
use super::order::Place as Rank;
use super::{
    DocRef, EntityKindDto, Field, FieldKind, Group, ImportedFrom, Imports, NameDto, Row, Section,
    annotation_cell, annotation_field, name_of, owner_dtos, row, with_annotations,
};
use crate::dto::{AxiomIdDto, DocIdDto, RevisionDto};
use crate::error::ApiError;
use crate::literal::Literals;
use crate::message::{Message, kind_case, msg};
use crate::project::ProjectState;

/// The view of an entity, as its editor tab shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntityView {
    /// The revision it shows.
    pub revision: RevisionDto,
    /// Whether a document it reads has no source text yet, which follows after opening: source order,
    /// stale marks and source lines are missing until a `ModelChanged` names its text.
    pub partial: bool,
    /// The entity's IRI.
    pub iri: String,
    /// Its short name.
    pub name: String,
    /// The name it shows in the tab and the bar above the content.
    pub shown: NameDto,
    /// What it is: the declared kinds and those its axioms imply; several for a pun, none for an IRI that is only
    /// used.
    pub kinds: Vec<EntityKindDto>,
    /// Whether an editable document declares it; its IRI can be changed then.
    pub editable: bool,
    /// The read-only ontology it comes from, if only read-only documents declare it.
    pub imported_from: Option<ImportedFrom>,
    /// The import closure, followed by other loaded documents that mention the entity.
    pub documents: Vec<DocRef>,
    /// Those of `documents` outside the import closure of the current ontology: all their rows are
    /// ([`Provenance::outside`](super::Provenance::outside)), also the ones whose content is still to come.
    pub outside: Vec<DocIdDto>,
    /// Declarations, Annotations, Characteristics (properties only), Description, Usages.
    pub sections: Vec<Section>,
}

/// A group of the description: its slot and id.
type GroupSpec = (Slot, &'static str, Shown);

/// When a group is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// Always, so the UI can offer to add to it.
    Always,
    /// Only with rows: rare axioms.
    IfAny,
}

/// The description groups of each kind, in the order the entity tab shows them.
fn description_groups(kind: EntityKind) -> &'static [GroupSpec] {
    use Shown::{Always, IfAny};
    match kind {
        EntityKind::Class => &[
            (Slot::EquivalentTo, "equivalentTo", Always),
            (Slot::SubClassOf, "subClassOf", Always),
            (Slot::GeneralClassAxiom, "generalClassAxioms", Always),
            (Slot::HasKey, "hasKey", Always),
            (Slot::DisjointWith, "disjointWith", Always),
            (Slot::DisjointUnionOf, "disjointUnionOf", IfAny),
        ],
        EntityKind::ObjectProperty => &[
            (Slot::EquivalentTo, "equivalentTo", Always),
            (Slot::SubPropertyOf, "subPropertyOf", Always),
            (Slot::PropertyChain, "propertyChains", IfAny),
            (Slot::InverseOf, "inverseOf", Always),
            (Slot::Domain, "domains", Always),
            (Slot::Range, "ranges", Always),
            (Slot::DisjointWith, "disjointWith", Always),
        ],
        EntityKind::DataProperty => &[
            (Slot::EquivalentTo, "equivalentTo", Always),
            (Slot::SubPropertyOf, "subPropertyOf", Always),
            (Slot::Domain, "domains", Always),
            (Slot::Range, "ranges", Always),
            (Slot::DisjointWith, "disjointWith", Always),
        ],
        EntityKind::AnnotationProperty => &[
            (Slot::SubPropertyOf, "subPropertyOf", Always),
            (Slot::Domain, "domains", Always),
            (Slot::Range, "ranges", Always),
        ],
        EntityKind::NamedIndividual => &[
            (Slot::Type, "types", Always),
            (Slot::SameAs, "sameAs", Always),
            (Slot::DifferentFrom, "differentFrom", Always),
            (
                Slot::ObjectPropertyAssertion,
                "objectPropertyAssertions",
                Always,
            ),
            (
                Slot::DataPropertyAssertion,
                "dataPropertyAssertions",
                Always,
            ),
            (
                Slot::NegativeObjectPropertyAssertion,
                "negativeObjectPropertyAssertions",
                IfAny,
            ),
            (
                Slot::NegativeDataPropertyAssertion,
                "negativeDataPropertyAssertions",
                IfAny,
            ),
        ],
        EntityKind::Datatype => &[(Slot::EquivalentTo, "equivalentTo", Always)],
    }
}

/// The title of the description group of `slot`; `None` for slots outside the description.
fn slot_words(slot: Slot) -> Option<Message> {
    Some(match slot {
        Slot::EquivalentTo => msg!("slot-equivalent-to"),
        Slot::SubClassOf => msg!("slot-subclass-of"),
        Slot::GeneralClassAxiom => msg!("slot-general-class-axioms"),
        Slot::DisjointWith => msg!("slot-disjoint-with"),
        Slot::DisjointUnionOf => msg!("slot-disjoint-union-of"),
        Slot::HasKey => msg!("slot-has-key"),
        Slot::SubPropertyOf => msg!("slot-subproperty-of"),
        Slot::PropertyChain => msg!("slot-subproperty-chains"),
        Slot::InverseOf => msg!("slot-inverse-of"),
        Slot::Domain => msg!("slot-domains"),
        Slot::Range => msg!("slot-ranges"),
        Slot::Type => msg!("slot-types"),
        Slot::SameAs => msg!("slot-same-as"),
        Slot::DifferentFrom => msg!("slot-different-from"),
        Slot::ObjectPropertyAssertion => msg!("slot-object-property-assertions"),
        Slot::DataPropertyAssertion => msg!("slot-data-property-assertions"),
        Slot::NegativeObjectPropertyAssertion => {
            msg!("slot-negative-object-property-assertions")
        }
        Slot::NegativeDataPropertyAssertion => msg!("slot-negative-data-property-assertions"),
        Slot::Declaration | Slot::Annotation | Slot::Characteristic(_) | Slot::Usage => {
            return None;
        }
    })
}

fn characteristics(kind: EntityKind) -> &'static [Characteristic] {
    match kind {
        EntityKind::ObjectProperty => &Characteristic::OBJECT_PROPERTY,
        EntityKind::DataProperty => &Characteristic::DATA_PROPERTY,
        _ => &[],
    }
}

/// The id of `characteristic` in the ids of groups.
fn characteristic_id(characteristic: Characteristic) -> &'static str {
    match characteristic {
        Characteristic::Functional => "functional",
        Characteristic::InverseFunctional => "inverseFunctional",
        Characteristic::Transitive => "transitive",
        Characteristic::Symmetric => "symmetric",
        Characteristic::Asymmetric => "asymmetric",
        Characteristic::Reflexive => "reflexive",
        Characteristic::Irreflexive => "irreflexive",
    }
}

/// The name of `characteristic` in titles.
pub(crate) fn characteristic_title(characteristic: Characteristic) -> Message {
    match characteristic {
        Characteristic::Functional => msg!("characteristic-functional"),
        Characteristic::InverseFunctional => msg!("characteristic-inverse-functional"),
        Characteristic::Transitive => msg!("characteristic-transitive"),
        Characteristic::Symmetric => msg!("characteristic-symmetric"),
        Characteristic::Asymmetric => msg!("characteristic-asymmetric"),
        Characteristic::Reflexive => msg!("characteristic-reflexive"),
        Characteristic::Irreflexive => msg!("characteristic-irreflexive"),
    }
}

/// The id prefix of a kind's groups.
fn kind_id(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Class => "class",
        EntityKind::ObjectProperty => "objectProperty",
        EntityKind::DataProperty => "dataProperty",
        EntityKind::AnnotationProperty => "annotationProperty",
        EntityKind::NamedIndividual => "individual",
        EntityKind::Datatype => "datatype",
    }
}

/// A placed component with its row.
struct Placed {
    kind: Option<EntityKind>,
    slot: Slot,
    row: Row,
    text: Arc<str>,
    /// Where the settings put it before the text decides.
    rank: Rank,
}

/// A cached place: the component it is for, kind, slot and sort text.
type Place = (Arc<Comp>, Option<EntityKind>, Slot, Arc<str>);

/// Where the components of recent entity views go, with their sort text, while component and prefixes are the
/// same: a patch then places only the changed components, not all 10 000.
#[derive(Default)]
pub(crate) struct PlaceCache {
    /// By entity IRI, the most recent last.
    views: VecDeque<(String, HashMap<DocId, DocPlaces>)>,
}

/// The places of the components of one document in the view of one entity.
struct DocPlaces {
    prefixes: Prefixes,
    places: HashMap<AxiomKey, Place>,
}

/// How many entity views the cache keeps.
const CACHED_VIEWS: usize = 8;

impl PlaceCache {
    /// The places of entity `iri`, the most recent view now.
    fn view(&mut self, iri: &str) -> &mut HashMap<DocId, DocPlaces> {
        let entry = match self.views.iter().position(|(i, _)| i == iri) {
            Some(at) => self.views.remove(at),
            None => None,
        };
        let entry = entry.unwrap_or_else(|| (iri.to_owned(), HashMap::new()));
        self.views.push_back(entry);
        while self.views.len() > CACHED_VIEWS {
            self.views.pop_front();
        }
        let last = self.views.len() - 1;
        &mut self.views[last].1
    }
}

/// The documents an entity view collects from: the import closure of the current ontology, or all documents if
/// there is none.
fn entity_scope(state: &ProjectState, snapshot: &Snapshot, sources: &Sources) -> Vec<DocId> {
    match snapshot.current_ontology() {
        Some(current) => Imports::new(state, snapshot, sources).closure(current),
        None => snapshot.documents().map(|document| document.id()).collect(),
    }
}

/// The documents the view of entity `iri` collects from: the import closure of the current ontology; if
/// none of them mentions `iri`, all documents. The entities tree lists the entities of every document, and each of
/// them opens.
pub(crate) fn entity_scope_of(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    iri: &model::Iri,
) -> Vec<DocId> {
    let scope = entity_scope(state, snapshot, sources);
    let mentions = |doc: &DocId| {
        snapshot
            .document(*doc)
            .is_some_and(|document| document.store().by_iri(iri).next().is_some())
    };
    if scope.iter().any(mentions) {
        return scope;
    }
    snapshot.documents().map(|document| document.id()).collect()
}

/// The documents the view of entity `iri` shows rows of: every loaded document,
/// those of the import closure of the current ontology first; with the closure, to grey the rows outside it. A row
/// outside is shown, never left out: a problem there must have a place in the view it leads to. The axiom filter of
/// the editor hides them on request.
pub(crate) fn entity_view_scope(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
) -> (Vec<DocId>, BTreeSet<DocId>) {
    let closure = entity_scope(state, snapshot, sources);
    let inside: BTreeSet<DocId> = closure.iter().copied().collect();
    let mut all = closure;
    all.extend(
        snapshot
            .documents()
            .map(|document| document.id())
            .filter(|doc| !inside.contains(doc)),
    );
    (all, inside)
}

/// Whether new axioms can be added: the current ontology exists and is editable.
fn can_add(snapshot: &Snapshot) -> bool {
    snapshot
        .current_ontology()
        .and_then(|doc| snapshot.document(doc))
        .is_some_and(|document| document.editable().is_editable())
}

/// The view of the entity `iri` in `snapshot`.
pub(crate) fn view_entity(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    iri_text: &str,
) -> Result<EntityView, ApiError> {
    view_entity_rows(state, snapshot, sources, iri_text, None, None)
}

/// The view of the entity `iri` as the UI gets it: a group with more than [`LONG`]
/// rows has the content of its first [`FIRST`] only, the ids of all; the UI asks for the others with
/// [`entity_rows`] as they come into sight. Short views are built in one pass.
pub(crate) fn view_entity_paged(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    iri_text: &str,
    cache: &Mutex<PlaceCache>,
) -> Result<EntityView, ApiError> {
    let iri = model::iri(iri_text);
    let (scope, _) = entity_view_scope(state, snapshot, sources);
    let mentions: usize = scope
        .iter()
        .filter_map(|doc| snapshot.document(*doc))
        .map(|document| document.store().by_iri(&iri).count())
        .sum();
    if mentions <= LONG {
        return view_entity_rows(state, snapshot, sources, iri_text, None, Some(cache));
    }
    // The order first, with places and sort texts only, then the content of the rows that come with the view.
    let order = view_entity_rows(
        state,
        snapshot,
        sources,
        iri_text,
        Some(&BTreeSet::new()),
        Some(cache),
    )?;
    let wanted: BTreeSet<AxiomIdDto> = order
        .sections
        .iter()
        .flat_map(|s| &s.groups)
        .flat_map(|g| g.rows.iter().take(shown(g.rows.len())).map(|row| row.id))
        .collect();
    let mut view = view_entity_rows(
        state,
        snapshot,
        sources,
        iri_text,
        Some(&wanted),
        Some(cache),
    )?;
    for group in view.sections.iter_mut().flat_map(|s| &mut s.groups) {
        group.rows.truncate(shown(group.rows.len()));
    }
    Ok(view)
}

/// How many rows of a group of `n` come with the view.
fn shown(n: usize) -> usize {
    if n > LONG { FIRST } else { n }
}

/// The rows `ids` of the view of entity `iri`, in the order asked for; ids the view does not have are left out.
pub(crate) fn entity_rows(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    iri_text: &str,
    ids: &[AxiomIdDto],
    cache: &Mutex<PlaceCache>,
) -> Result<Vec<Row>, ApiError> {
    let wanted: BTreeSet<AxiomIdDto> = ids.iter().copied().collect();
    let view = view_entity_rows(
        state,
        snapshot,
        sources,
        iri_text,
        Some(&wanted),
        Some(cache),
    )?;
    let mut rows: HashMap<AxiomIdDto, Row> = view
        .sections
        .into_iter()
        .flat_map(|s| s.groups)
        .flat_map(|g| g.rows)
        .filter(|row| wanted.contains(&row.id))
        .map(|row| (row.id, row))
        .collect();
    Ok(ids.iter().filter_map(|id| rows.remove(id)).collect())
}

/// The view of the entity `iri` with full rows only for `wanted` (all if `None`); the other rows have their id and
/// place but no tokens, fields or annotations. A patch needs the order of all rows but the content of few:
/// reading the literals of 10 000 rows would take longer than an event may.
pub(crate) fn view_entity_rows(
    state: &ProjectState,
    snapshot: &Snapshot,
    sources: &Sources,
    iri_text: &str,
    wanted: Option<&BTreeSet<AxiomIdDto>>,
    cache: Option<&Mutex<PlaceCache>>,
) -> Result<EntityView, ApiError> {
    let mut cache = cache.map(|c| c.lock().unwrap_or_else(PoisonError::into_inner));
    let mut views = cache.as_deref_mut().map(|c| c.view(iri_text));
    let iri = model::iri(iri_text);
    let (scope, inside) = entity_view_scope(state, snapshot, sources);
    let literals = Literals::new(snapshot, &scope);
    let order = state.order();
    let mut placed = Vec::new();
    let mut documents = Vec::new();
    let mut outside = Vec::new();
    for (nth, doc) in scope.iter().enumerate() {
        let Some(document) = snapshot.document(*doc) else {
            continue;
        };
        // A document outside the closure is named only if it says something about the entity.
        if !inside.contains(doc) && document.store().by_iri(&iri).next().is_none() {
            continue;
        }
        documents.push(DocRef::of(state, document));
        if !inside.contains(doc) {
            outside.push((*doc).into());
        }
        let store = document.store();
        let prefixes = document.prefixes();
        let source = sources.get(*doc).map(|source| source.as_ref());
        let mut places = views.as_deref_mut().map(|views| {
            let places = views.entry(*doc).or_insert_with(|| DocPlaces {
                prefixes: prefixes.clone(),
                places: HashMap::new(),
            });
            if places.prefixes != *prefixes {
                places.prefixes = prefixes.clone();
                places.places.clear();
            }
            places
        });
        for key in store.by_iri(&iri) {
            let Some(shared) = store.get_shared(key) else {
                continue;
            };
            let comp: &Comp = shared;
            let id = AxiomId { doc: *doc, key };
            let rank = order.place(nth, source, key, &comp.component);
            if wanted.is_some_and(|wanted| !wanted.contains(&id.into())) {
                // Only the place and the sort text: from the cache if the component is the same.
                let hit = places
                    .as_deref()
                    .and_then(|p| p.places.get(&key))
                    .filter(|(cached, ..)| Arc::ptr_eq(cached, shared))
                    .map(|(_, kind, slot, text)| (*kind, *slot, Arc::clone(text)));
                let (kind, slot, text) = hit.unwrap_or_else(|| {
                    let placement = place(comp, &iri, prefixes);
                    let text: Arc<str> = tokens::plain(&placement.tokens).into();
                    if let Some(places) = places.as_deref_mut() {
                        let entry = (
                            Arc::clone(shared),
                            placement.kind,
                            placement.slot,
                            Arc::clone(&text),
                        );
                        places.places.insert(key, entry);
                    }
                    (placement.kind, placement.slot, text)
                });
                let mut row = row(document, sources, id, Vec::new());
                row.provenance.outside = !inside.contains(doc);
                placed.push(Placed {
                    kind,
                    slot,
                    row,
                    text,
                    rank,
                });
                continue;
            }
            let placement = place(comp, &iri, prefixes);
            let text: Arc<str> = tokens::plain(&placement.tokens).into();
            if let Some(places) = places.as_deref_mut() {
                let entry = (
                    Arc::clone(shared),
                    placement.kind,
                    placement.slot,
                    Arc::clone(&text),
                );
                places.places.insert(key, entry);
            }
            let mut row = with_annotations(
                row(document, sources, id, placement.tokens.clone()),
                comp,
                prefixes,
                &literals,
                &order,
            );
            row.provenance.outside = !inside.contains(doc);
            let editable = row.provenance.editable;
            if placement.slot == Slot::Usage {
                row.owners = owner_dtos(comp, document, &literals);
            }
            if placement.slot == Slot::Annotation
                && let Some(annotation) = model::annotation::of_component(&comp.component)
            {
                let cell = annotation_cell(annotation, prefixes, &literals);
                if editable {
                    row.fields.extend(annotation_field(&cell));
                }
                row.annotation = Some(cell);
            } else if editable
                && let Some(kind) = placement.kind
                && section_keyword(kind, placement.slot).is_some()
                && operands(&comp.component).is_none_or(|n| n <= 2)
            {
                row.fields.push(Field {
                    kind: FieldKind::Expression,
                    text: text.to_string(),
                });
            }
            placed.push(Placed {
                kind: placement.kind,
                slot: placement.slot,
                row,
                text,
                rank,
            });
        }
    }
    if placed.is_empty() {
        return Err(ApiError::UnknownEntity(iri_text.to_owned()));
    }
    // By text first: which declaration names the entity does not depend on the order shown. The id keeps equal texts
    // apart.
    placed.sort_unstable_by(|a, b| (&a.text, a.row.id).cmp(&(&b.text, b.row.id)));

    let kinds: BTreeSet<EntityKind> = placed.iter().filter_map(|p| p.kind).collect();
    // The name as the closure declares it, if it does.
    let declaring = placed
        .iter()
        .filter(|p| p.slot == Slot::Declaration)
        .min_by_key(|p| p.row.provenance.outside)
        .or(placed.first())
        .and_then(|p| snapshot.document(p.row.id.doc.into()));
    let name = declaring.map_or_else(
        || format!("<{iri_text}>"),
        |document| tokens::short_name(iri_text, document.prefixes()),
    );
    let editable = placed
        .iter()
        .any(|p| p.slot == Slot::Declaration && p.row.provenance.editable);
    let imported_from = placed
        .iter()
        .find(|p| p.slot == Slot::Declaration)
        .filter(|_| !editable)
        .and_then(|p| snapshot.document(p.row.id.doc.into()))
        .map(|document| ImportedFrom::of(state, document));

    // Rows of the same place stay in the order of their texts.
    placed.sort_by_key(|p| p.rank);
    let mut buckets: BTreeMap<(Option<EntityKind>, Slot), Vec<Row>> = BTreeMap::new();
    for p in placed {
        buckets.entry((p.kind, p.slot)).or_default().push(p.row);
    }
    let mut take =
        |kind: Option<EntityKind>, slot: Slot| buckets.remove(&(kind, slot)).unwrap_or_default();
    let punned = kinds.len() > 1;
    let title = |title: Message, kind: EntityKind| {
        if punned {
            msg!(
                "group-of-kind",
                group = message(title),
                kind = case(kind_case(kind))
            )
        } else {
            title
        }
    };

    let mut declarations = Vec::new();
    for kind in &kinds {
        declarations.extend(take(Some(*kind), Slot::Declaration));
    }
    if !order.follows_document() {
        declarations.sort_by_key(|row| (row.provenance.doc, row.id));
    }
    let adding = can_add(snapshot);
    let add = |kind: FieldKind| adding.then_some(kind);
    let mut sections = vec![
        section(
            "declarations",
            msg!("section-declarations"),
            vec![group(
                "declarations",
                msg!("section-declarations"),
                None,
                declarations,
            )],
        ),
        section(
            "annotations",
            msg!("section-annotations"),
            vec![group(
                "annotations",
                msg!("section-annotations"),
                add(FieldKind::Annotation),
                take(None, Slot::Annotation),
            )],
        ),
    ];

    let mut characteristic_groups = Vec::new();
    for kind in &kinds {
        let prefix = kind_id(*kind);
        for characteristic in characteristics(*kind) {
            let id = characteristic_id(*characteristic);
            characteristic_groups.push(group(
                &format!("{prefix}.{id}"),
                title(characteristic_title(*characteristic), *kind),
                add(FieldKind::Characteristic),
                take(Some(*kind), Slot::Characteristic(*characteristic)),
            ));
        }
    }
    if !characteristic_groups.is_empty() {
        sections.push(section(
            "characteristics",
            msg!("section-characteristics"),
            characteristic_groups,
        ));
    }

    let mut description = Vec::new();
    for kind in &kinds {
        let prefix = kind_id(*kind);
        for (slot, id, shown) in description_groups(*kind) {
            let rows = take(Some(*kind), *slot);
            if (*shown == Shown::Always || !rows.is_empty())
                && let Some(name) = slot_words(*slot)
            {
                let field = section_keyword(*kind, *slot).and_then(|_| add(FieldKind::Expression));
                description.push(group(
                    &format!("{prefix}.{id}"),
                    title(name, *kind),
                    field,
                    rows,
                ));
            }
        }
    }
    sections.push(section(
        "description",
        msg!("section-description"),
        description,
    ));

    let mut usages = take(None, Slot::Usage);
    // Keep any unrecognized kind/slot visible once.
    for rows in buckets.into_values() {
        usages.extend(rows);
    }
    sections.push(section(
        "usages",
        msg!("section-usages"),
        vec![group("usages", msg!("section-usages"), None, usages)],
    ));

    Ok(EntityView {
        partial: false,
        revision: snapshot.revision().into(),
        iri: iri_text.to_owned(),
        name,
        shown: name_of(
            snapshot,
            iri_text,
            &state.names,
            &declaring.map(|d| d.prefixes().clone()).unwrap_or_default(),
        ),
        kinds: kinds.into_iter().map(EntityKindDto::from).collect(),
        editable,
        imported_from,
        documents,
        outside,
        sections,
    })
}

fn section(id: &str, title: Message, groups: Vec<Group>) -> Section {
    Section {
        id: id.to_owned(),
        title,
        groups,
    }
}

fn group(id: &str, title: Message, add: Option<FieldKind>, rows: Vec<Row>) -> Group {
    Group {
        id: id.to_owned(),
        title,
        add,
        ids: rows.iter().map(|row| row.id).collect(),
        rows,
    }
}

/// The place and title of the description group of `slot` for an entity of `kind`, e.g. „SubClass Of“; `None` for
/// slots outside the description.
pub(crate) fn slot_title(kind: EntityKind, slot: Slot) -> Option<(usize, Message)> {
    description_groups(kind)
        .iter()
        .position(|(s, ..)| *s == slot)
        .and_then(|at| Some((at, slot_words(slot)?)))
}

/// The kind and slot of the group `id` of an entity view (`class.subClassOf`, `annotations`,
/// `objectProperty.functional`): what its add row adds. `None` for groups without one.
pub(crate) fn group_slot(id: &str) -> Option<(Option<EntityKind>, Slot)> {
    if id == "annotations" {
        return Some((None, Slot::Annotation));
    }
    let (prefix, name) = id.split_once('.')?;
    let kind = [
        EntityKind::Class,
        EntityKind::ObjectProperty,
        EntityKind::DataProperty,
        EntityKind::AnnotationProperty,
        EntityKind::NamedIndividual,
        EntityKind::Datatype,
    ]
    .into_iter()
    .find(|kind| kind_id(*kind) == prefix)?;
    for characteristic in characteristics(kind) {
        if characteristic_id(*characteristic) == name {
            return Some((Some(kind), Slot::Characteristic(*characteristic)));
        }
    }
    description_groups(kind)
        .iter()
        .find(|(_, group, _)| *group == name)
        .map(|(slot, _, _)| (Some(kind), *slot))
}

#[cfg(test)]
mod tests {
    use commands::{Writer, plan_input};
    use syntax::{SyntaxLanguage, TextEdit};

    use super::*;

    const TURTLE: &str = "@prefix : <http://example.org/> .\n\
                          @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                          @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                          \n\
                          <http://example.org/o> a owl:Ontology .\n\
                          \n\
                          :A a owl:Class .\n\
                          \n\
                          :B a owl:Class ;\n    rdfs:subClassOf :A ;\n    rdfs:label \"b\" .\n\
                          \n\
                          :C a owl:Class .\n";

    /// A broken block keeps its components in the model, stale; the view marks their rows with the line of the
    /// error and leaves the other rows alone.
    #[test]
    fn entity_view_marks_stale_rows() {
        let mut writer = Writer::new();
        let (parsed, source) = syntax::read_tolerant(SyntaxLanguage::Turtle, TURTLE, &[])
            .unwrap_or_else(|e| panic!("{e}"));
        let doc =
            writer.add_document_with_source("o.ttl".into(), Default::default(), parsed, source);
        // The block of B loses its final dot.
        let start = TURTLE.find("\"b\" .").unwrap_or_else(|| panic!("text"));
        let edit = TextEdit {
            range: start..start + "\"b\" .".len(),
            text: "\"b\"".to_owned(),
        };
        let (snapshot, sources) = writer.snapshots().latest_with_sources();
        let tx = plan_input(&snapshot, &sources, doc, vec![edit], &[], "Typing")
            .unwrap_or_else(|e| panic!("{e:?}"));
        writer.apply(tx).unwrap_or_else(|e| panic!("{e}"));

        let (snapshot, sources) = writer.snapshots().latest_with_sources();
        let state = ProjectState::default();
        let view = view_entity(&state, &snapshot, &sources, "http://example.org/B")
            .unwrap_or_else(|e| panic!("{e}"));
        let rows: Vec<&Row> = view
            .sections
            .iter()
            .flat_map(|s| &s.groups)
            .flat_map(|g| &g.rows)
            .collect();
        assert!(!rows.is_empty());
        for row in &rows {
            let line = row.stale.map(|s| s.line);
            assert!(
                line.is_some_and(|line| line >= 9),
                "B's block from line 9 is broken: {row:?}"
            );
        }
        let a = view_entity(&state, &snapshot, &sources, "http://example.org/A")
            .unwrap_or_else(|e| panic!("{e}"));
        let declaration = &a.sections[0].groups[0].rows[0];
        assert_eq!(declaration.stale, None, "A's block is fine");
        let usages = a.sections.iter().find(|s| s.id == "usages");
        let usage = &usages.unwrap_or_else(|| panic!("usages")).groups[0].rows[0];
        assert!(
            usage.stale.is_some(),
            "B SubClassOf A, stale, listed under A's usages"
        );
    }
}
