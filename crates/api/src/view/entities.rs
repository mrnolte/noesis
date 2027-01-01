//! The Entities tool window: every declared entity of the loaded
//! documents by kind, with the asserted named hierarchy below each kind. The index is built once per revision on
//! a task; the UI asks only for what shows (one level, a page of it, or the matches of a filter). Entities are named
//! after the rendering: sorted by the name, found by it and by their short name.
//! Only the index sees all names, so it tells apart entities that would share one.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::ptr;
use std::sync::{Arc, Weak};
use std::thread;

use commands::ChangeSet;
use model::hierarchy::{
    declared_entities, equivalent_parents, indexed, indexed_change, named_equivalents,
    sub_relations,
};
use model::label::labels;
use model::{AxiomId, Comp, DocId, Document, EntityKind, Iri, Revision, Snapshot};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dto::{DocIdDto, RevisionDto};
use crate::imports::ImportCounts;
use crate::message::msg;
use crate::view::EntityKindDto;
use crate::view::name::{LabelValue, NameDto, Names, ShortNames, Subject};

/// The kinds in the order the tool window shows them.
pub const KINDS: [EntityKind; 6] = [
    EntityKind::Class,
    EntityKind::ObjectProperty,
    EntityKind::DataProperty,
    EntityKind::AnnotationProperty,
    EntityKind::NamedIndividual,
    EntityKind::Datatype,
];

/// The root of the class hierarchy: every class without a named superclass is its child.
pub use model::vocab::OWL_THING;

/// The tops of the property hierarchies: left out, their subproperties are roots.
const TOPS: [&str; 2] = [
    model::owl!("topObjectProperty"),
    model::owl!("topDataProperty"),
];

/// Whether the change `set` from `before` to `after` leaves the index `index` as it is: no
/// document came or went, no prefix changed, and no component it touched is one the index reads. A component that
/// cannot be found counts as read.
pub(crate) fn untouched(
    index: &EntityIndex,
    before: &Snapshot,
    after: &Snapshot,
    set: &ChangeSet,
) -> bool {
    let names = index.names.properties();
    if !set.documents_added.is_empty()
        || !set.documents_removed.is_empty()
        || !set.prefixes.is_empty()
    {
        return false;
    }
    let unread = |snapshot: &Snapshot, id: &AxiomId| {
        comp(snapshot, id).is_some_and(|comp| !indexed(comp, &names))
    };
    // Only the annotations of an axiom changed: the index reads none.
    let kept = |id: &AxiomId| match (comp(before, id), comp(after, id)) {
        (Some(old), Some(new)) => !indexed_change(old, new, &names),
        _ => false,
    };
    set.added.iter().all(|id| unread(after, id))
        && set.removed.iter().all(|id| unread(before, id))
        && set.replaced.iter().all(kept)
}

/// The component `id` in `snapshot`.
fn comp<'a>(snapshot: &'a Snapshot, id: &AxiomId) -> Option<&'a Comp> {
    snapshot
        .document(id.doc)
        .and_then(|document| document.store().get(id.key))
}

/// Which documents' entities a tree lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum ScopeMode {
    /// Every entity that occurs anywhere.
    #[default]
    All,
    /// The entities declared in the import closure of the current ontology.
    Closure,
    /// The entities declared in the current ontology.
    Current,
    /// The entities declared in ontologies the user chose.
    Chosen,
}

/// What a tree lists and which ontology it reads the origin of entities from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct EntityScope {
    /// Which entities to list.
    pub mode: ScopeMode,
    /// The current ontology: what bold and italic and the modes `Closure` and `Current` refer to.
    pub current: Option<DocIdDto>,
    /// The ontologies of the mode `Chosen`.
    pub chosen: Vec<DocIdDto>,
}

/// Where an entity is declared, seen from the current ontology.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum EntityOrigin {
    /// Declared in the current ontology: bold.
    Current,
    /// Declared in its import closure, not in itself.
    Closure,
    /// Declared in no ontology of the closure: italic.
    Outside,
}

/// The documents an origin is read from.
#[derive(Clone, Debug, Default)]
pub(crate) struct Focus {
    current: Option<DocId>,
    closure: FxSet<DocId>,
}

impl Focus {
    /// The focus on `current`, whose import closure is `closure`.
    pub(crate) fn new(current: Option<DocId>, closure: &[DocId]) -> Focus {
        Focus {
            current,
            closure: closure.iter().copied().collect(),
        }
    }

    fn origin(&self, docs: &[DocId]) -> EntityOrigin {
        let Some(current) = self.current else {
            return EntityOrigin::Closure;
        };
        if docs.contains(&current) {
            EntityOrigin::Current
        } else if docs.iter().any(|doc| self.closure.contains(doc)) {
            EntityOrigin::Closure
        } else {
            EntityOrigin::Outside
        }
    }
}

/// The number of entities of each kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntityKinds {
    /// The revision counted.
    pub revision: RevisionDto,
    /// One entry per kind, in the order of the Entities window, also when there are none.
    pub kinds: Vec<EntityKindCount>,
}

/// The number of entities of one kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntityKindCount {
    /// The kind.
    pub kind: EntityKindDto,
    /// How many entities of the kind are declared; `owl:Thing` is not counted.
    pub count: u32,
}

/// One entity in the tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntityNode {
    /// Its IRI.
    pub iri: String,
    /// Its short name.
    pub name: String,
    /// The name it shows.
    pub shown: NameDto,
    /// The kind it is listed under.
    pub kind: EntityKindDto,
    /// No editable document declares it: a lock.
    pub imported: bool,
    /// Where it is declared, seen from the current ontology: bold, italic or plain.
    pub origin: EntityOrigin,
    /// The number of its children; 0 for a leaf.
    pub children: u32,
}

/// A page of the children of a node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntityPage {
    /// The revision of the index.
    pub revision: RevisionDto,
    /// How many children the node has in all.
    pub total: u32,
    /// The first child on the page.
    pub offset: u32,
    /// The children from `offset` on, at most as many as asked for.
    pub nodes: Vec<EntityNode>,
}

/// The entities whose names contain a text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntityMatches {
    /// The revision of the index.
    pub revision: RevisionDto,
    /// How many entities match in all.
    pub total: u32,
    /// The first matches, by kind in the order of the Entities window, then the exact names, the names that start with
    /// the text and the others, each by the name shown.
    pub nodes: Vec<EntityNode>,
}

/// Where an entity is in the tree („Select in Entities Window“): under which kind, and the IRIs from the top
/// of the kind down to it (for classes from `owl:Thing`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntityPath {
    /// The kind it is listed under.
    pub kind: EntityKindDto,
    /// The IRIs from the top down to the entity, which is the last.
    pub path: Vec<String>,
    /// The place of each among the children of the one before (the first among the top of the kind), for loading
    /// the page that holds it.
    pub places: Vec<u32>,
}

/// The entities of one revision.
#[derive(Debug)]
pub(crate) struct EntityIndex {
    revision: Revision,
    kinds: Arc<Vec<KindIndex>>,
    /// The documents it was built from: a later revision with the same ones (a source text arrived) needs no new
    /// index. Weak, so that it does not keep replaced documents alive.
    documents: Vec<Weak<Document>>,
    /// How it names entities.
    names: Arc<Names>,
    /// How many others each document imports: its short names depend on it.
    imports: Arc<ImportCounts>,
}

/// The entities of one kind; an entity's id is its place in the order of the names shown.
#[derive(Debug, Default)]
struct KindIndex {
    entities: Vec<Entry>,
    by_iri: FxMap<Iri, u32>,
    roots: Vec<u32>,
    children: FxMap<u32, Vec<u32>>,
}

/// What one document declares and its named hierarchy.
struct Read {
    declared: Vec<(EntityKind, Iri)>,
    subs: Vec<(EntityKind, Iri, Iri)>,
    /// Further parents of classes, which only decide the roots: those of equivalent classes.
    parents: Vec<(Iri, Iri)>,
    /// Classes equivalent to each other, both ways: one shows wherever the other is a child.
    synonyms: Vec<(Iri, Iri)>,
    /// The labels of each IRI in the document that names come from.
    labels: FxMap<Iri, Vec<LabelValue>>,
}

/// What the declarations of one IRI say.
struct Seen {
    /// Whether an editable document declares it.
    editable: bool,
    /// Its kinds, one bit per place in [`KINDS`], by the documents the index reads.
    kinds: u8,
    /// Whether any document declares it as an annotation property.
    annotation_property: bool,
    /// Every document that declares it.
    docs: Vec<DocId>,
}

#[derive(Clone, Debug)]
struct Entry {
    iri: Iri,
    /// The short name.
    name: String,
    shown: NameDto,
    /// The documents that declare it.
    docs: Box<[DocId]>,
    /// The name shown, lower case.
    lower: String,
    /// The short name, lower case, if another name shows: the filter finds both.
    short: Option<String>,
    imported: bool,
}

impl Entry {
    /// The name shown.
    fn shown(&self) -> &str {
        &self.shown.text
    }
}

impl EntityIndex {
    /// The index of `snapshot`, whose documents import as many others as `imports` says, its entities named after
    /// `names`. The documents are read and the names made on several threads: the GO closure declares about 90 000 entities.
    pub(crate) fn build(
        snapshot: &Snapshot,
        names: &Arc<Names>,
        imports: &Arc<ImportCounts>,
        only: Option<&[DocId]>,
    ) -> EntityIndex {
        let only: Option<FxSet<DocId>> = only.map(|docs| docs.iter().copied().collect());
        let documents: Vec<_> = snapshot.documents().collect();
        // The documents whose declarations and hierarchy the index reads.
        let read_doc = |at: usize| {
            only.as_ref()
                .is_none_or(|only| only.contains(&documents[at].id()))
        };
        let properties = names.properties();
        // Per document on a thread of its own: what it declares, and its named hierarchy.
        let read: Vec<Read> = in_parallel(&documents, |document| {
            let store = document.store();
            Read {
                declared: declared_entities(store)
                    .filter(|(kind, iri)| !left_out(*kind, iri))
                    .map(|(kind, iri)| (kind, iri.clone()))
                    .collect(),
                subs: sub_relations(store)
                    .map(|(kind, sub, sup)| (kind, sub.clone(), sup.clone()))
                    .collect(),
                parents: equivalent_parents(store)
                    .map(|(sub, sup)| (sub.clone(), sup.clone()))
                    .collect(),
                synonyms: named_equivalents(store)
                    .map(|(a, b)| (a.clone(), b.clone()))
                    .collect(),
                labels: {
                    let mut by_iri: FxMap<Iri, Vec<LabelValue>> = FxMap::default();
                    for label in labels(store, &properties) {
                        if let Some(value) = names.value(label.property, label.text, label.lang) {
                            by_iri.entry(label.subject.clone()).or_default().push(value);
                        }
                    }
                    by_iri
                },
            }
        });
        // Each IRI once: any editable document that declares it makes it editable.
        let mut seen: FxMap<Iri, Seen> = FxMap::default();
        let mut listed: FxSet<Iri> = FxSet::default();
        for (at, read) in read.iter().enumerate() {
            let editable = documents[at].editable().is_editable();
            let id = documents[at].id();
            for (kind, iri) in &read.declared {
                let entry = seen.entry(iri.clone()).or_insert(Seen {
                    editable: false,
                    kinds: 0,
                    annotation_property: false,
                    docs: Vec::new(),
                });
                entry.editable |= editable;
                entry.annotation_property |= *kind == EntityKind::AnnotationProperty;
                if !entry.docs.contains(&id) {
                    entry.docs.push(id);
                }
                if read_doc(at) {
                    listed.insert(iri.clone());
                    entry.kinds |= 1 << slot(*kind);
                }
            }
        }
        // An entity no document of the scope declares is not listed.
        let seen: Vec<(Iri, Seen)> = seen
            .into_iter()
            .filter(|(iri, _)| listed.contains(iri))
            .collect();
        let labels_of = |iri: &Iri| -> Vec<&LabelValue> {
            read.iter()
                .filter_map(|read| read.labels.get(iri))
                .flatten()
                .collect()
        };
        let shorts = ShortNames::new(snapshot, imports);
        // Each entity with its first name and the step that gives it.
        let first: Vec<(Subject<'_>, (usize, String))> =
            in_parallel_chunks(&seen, |(iri, info)| {
                let subject = Subject {
                    iri: iri.as_ref(),
                    labels: labels_of(iri),
                    short: shorts.of(iri),
                    annotation_property: info.annotation_property,
                };
                let first = names.first(&subject);
                (subject, first)
            });
        // Names that several entities would share: each takes the next of its sources that no other of them
        // could have.
        let mut told: FxMap<usize, (usize, String, String)> = FxMap::default();
        if names.disambiguate() {
            let mut sharing: FxMap<&str, Vec<usize>> = FxMap::default();
            for (at, (_, (_, name))) in first.iter().enumerate() {
                sharing.entry(name.as_str()).or_default().push(at);
            }
            for (shared, group) in sharing.into_iter().filter(|(_, group)| group.len() > 1) {
                let all: Vec<Vec<(usize, String)>> = group
                    .iter()
                    .map(|at| names.candidates(&first[*at].0))
                    .collect();
                for (k, at) in group.iter().enumerate() {
                    let apart = all[k].iter().skip(1).find(|(_, name)| {
                        all.iter()
                            .enumerate()
                            .all(|(j, other)| j == k || other.iter().all(|(_, n)| n != name))
                    });
                    let (step, name) = apart.cloned().unwrap_or_else(|| first[*at].1.clone());
                    told.insert(*at, (step, name, shared.to_owned()));
                }
            }
        }
        let named: Vec<Entry> = seen
            .iter()
            .zip(&first)
            .enumerate()
            .map(|(at, ((iri, info), (subject, (step, name))))| {
                let shown = match told.get(&at) {
                    Some((step, name, shared)) => names.dto(*step, name, &shorts, Some(shared)),
                    None => names.dto(*step, name, &shorts, None),
                };
                let lower = shown.text.to_lowercase();
                let short_lower = subject.short.to_lowercase();
                Entry {
                    iri: iri.clone(),
                    short: (short_lower != lower).then_some(short_lower),
                    name: subject.short.clone(),
                    shown,
                    docs: info.docs.clone().into_boxed_slice(),
                    lower,
                    imported: !info.editable,
                }
            })
            .collect();
        let mut kinds: Vec<KindIndex> = (0..KINDS.len())
            .map(|k| {
                let mut entities: Vec<Entry> = seen
                    .iter()
                    .zip(&named)
                    .filter(|((_, info), _)| info.kinds & (1 << k) != 0)
                    .map(|(_, entry)| entry.clone())
                    .collect();
                // By the name shown; the children of a node keep this order.
                entities.sort_unstable_by(|a, b| {
                    (&a.lower, a.shown(), &a.name, a.iri.as_ref()).cmp(&(
                        &b.lower,
                        b.shown(),
                        &b.name,
                        b.iri.as_ref(),
                    ))
                });
                let by_iri = entities
                    .iter()
                    .zip(0..)
                    .map(|(entry, id)| (entry.iri.clone(), id))
                    .collect();
                KindIndex {
                    entities,
                    by_iri,
                    ..KindIndex::default()
                }
            })
            .collect();
        let mut edges: Vec<FxSet<(u32, u32)>> = vec![FxSet::default(); KINDS.len()];
        let hierarchy = || {
            read.iter()
                .enumerate()
                .filter(|(at, _)| read_doc(*at))
                .map(|(_, read)| read)
        };
        for (kind, sub, sup) in hierarchy().flat_map(|read| &read.subs) {
            let index = &kinds[slot(*kind)];
            if let (Some(sub), Some(sup)) = (index.by_iri.get(sub), index.by_iri.get(sup))
                && sub != sup
            {
                edges[slot(*kind)].insert((*sub, *sup));
            }
        }
        // The parents that decide the roots (Protégé's `ParentClassExtractor`): the tree's own, and for classes those
        // of equivalent classes.
        let class = slot(EntityKind::Class);
        let mut parents: Vec<FxSet<(u32, u32)>> = edges.clone();
        let ids = |iri: &Iri| kinds[class].by_iri.get(iri).copied();
        for (sub, sup) in hierarchy().flat_map(|read| &read.parents) {
            if let (Some(sub), Some(sup)) = (ids(sub), ids(sup))
                && sub != sup
            {
                parents[class].insert((sub, sup));
            }
        }
        // A class shows wherever one of its named equivalents is a child (Protégé's synonyms).
        let mut synonyms: FxMap<u32, Vec<u32>> = FxMap::default();
        for (a, b) in hierarchy().flat_map(|read| &read.synonyms) {
            if let (Some(a), Some(b)) = (ids(a), ids(b))
                && a != b
            {
                synonyms.entry(a).or_default().push(b);
            }
        }
        let expanded: Vec<(u32, u32)> = edges[class]
            .iter()
            .flat_map(|(sub, sup)| {
                synonyms
                    .get(sub)
                    .into_iter()
                    .flatten()
                    .filter(move |s| *s != sup)
                    .map(move |s| (*s, *sup))
            })
            .collect();
        edges[class].extend(expanded);
        for ((index, edges), parents) in kinds.iter_mut().zip(edges).zip(parents) {
            let n = index.entities.len();
            for (sub, sup) in edges {
                index.children.entry(sup).or_default().push(sub);
            }
            for children in index.children.values_mut() {
                children.sort_unstable();
            }
            // Roots, as Protégé's `TerminalElementFinder` finds them: entities whose parents are all in a cycle with
            // themselves, or that have none; all members of a cycle without other parents are roots.
            let mut up: Vec<Vec<u32>> = vec![Vec::new(); n];
            for (sub, sup) in parents {
                up[sub as usize].push(sup);
            }
            let cycle = model::graph::strongly_connected(&up);
            index.roots = (0..count(n))
                .filter(|id| {
                    up[*id as usize]
                        .iter()
                        .all(|sup| cycle[*sup as usize] == cycle[*id as usize])
                })
                .collect();
            // Whatever no root reaches still shows: the first of each such part becomes a root.
            let mut reached = vec![false; n];
            let reach = |from: u32, reached: &mut Vec<bool>| {
                let mut stack = vec![from];
                while let Some(id) = stack.pop() {
                    if !std::mem::replace(&mut reached[id as usize], true) {
                        stack.extend(index.children.get(&id).into_iter().flatten());
                    }
                }
            };
            for root in &index.roots {
                reach(*root, &mut reached);
            }
            let mut extra = Vec::new();
            for id in 0..count(n) {
                if !reached[id as usize] {
                    extra.push(id);
                    reach(id, &mut reached);
                }
            }
            if !extra.is_empty() {
                index.roots.extend(extra);
                index.roots.sort_unstable();
            }
        }
        EntityIndex {
            revision: snapshot.revision(),
            kinds: Arc::new(kinds),
            documents: documents.iter().map(|d| Arc::downgrade(d)).collect(),
            names: Arc::clone(names),
            imports: Arc::clone(imports),
        }
    }

    /// The name `iri` shows, told apart from others; `None` if it is no listed entity.
    pub(crate) fn name(&self, iri: &str) -> Option<NameDto> {
        let iri = model::iri(iri);
        self.kinds.iter().find_map(|index| {
            let id = index.by_iri.get(&iri)?;
            Some(index.entities[*id as usize].shown.clone())
        })
    }

    /// Whether the index names entities as `names` does where the documents of the revision `at` import as many others as
    /// `imports` says; an index of a later revision has the counts of that.
    pub(crate) fn names_as(&self, names: &Names, imports: &ImportCounts, at: Revision) -> bool {
        *self.names == *names && (self.revision > at || *self.imports == *imports)
    }

    /// Whether `snapshot` has the same documents as the index: only source texts or the revision differ.
    pub(crate) fn fits(&self, snapshot: &Snapshot) -> bool {
        let mut documents = snapshot.documents();
        self.documents.iter().all(|old| {
            documents
                .next()
                .is_some_and(|now| ptr::eq(old.as_ptr(), Arc::as_ptr(now)))
        }) && documents.next().is_none()
    }

    /// The same index for the later `revision` of the same documents.
    pub(crate) fn at(&self, revision: Revision) -> EntityIndex {
        EntityIndex {
            revision,
            kinds: Arc::clone(&self.kinds),
            documents: self.documents.clone(),
            names: Arc::clone(&self.names),
            imports: Arc::clone(&self.imports),
        }
    }

    /// The same index for `after`, the snapshot after a change that left it as it is ([`untouched`]).
    pub(crate) fn moved_to(&self, after: &Snapshot) -> EntityIndex {
        EntityIndex {
            revision: after.revision(),
            kinds: Arc::clone(&self.kinds),
            documents: after.documents().map(Arc::downgrade).collect(),
            names: Arc::clone(&self.names),
            imports: Arc::clone(&self.imports),
        }
    }

    /// The revision the index is of.
    pub(crate) fn revision(&self) -> Revision {
        self.revision
    }

    /// The number of entities per kind.
    pub(crate) fn kinds(&self) -> EntityKinds {
        EntityKinds {
            revision: self.revision.into(),
            kinds: KINDS
                .iter()
                .zip(self.kinds.iter())
                .map(|(kind, index)| EntityKindCount {
                    kind: (*kind).into(),
                    count: count(index.entities.len()),
                })
                .collect(),
        }
    }

    /// The children of `parent` of `kind`, `limit` of them from `offset` on. Without a parent: the top of the
    /// kind, which for classes is `owl:Thing` alone. An unknown parent (gone meanwhile) has none.
    pub(crate) fn children(
        &self,
        kind: EntityKind,
        parent: Option<&str>,
        offset: u32,
        limit: u32,
        focus: &Focus,
    ) -> EntityPage {
        let index = &self.kinds[slot(kind)];
        let page = |ids: &[u32]| {
            let nodes = ids
                .iter()
                .skip(offset as usize)
                .take(limit as usize)
                .map(|id| node(kind, index, *id, focus))
                .collect();
            EntityPage {
                revision: self.revision.into(),
                total: count(ids.len()),
                offset,
                nodes,
            }
        };
        match parent {
            None if kind == EntityKind::Class => EntityPage {
                revision: self.revision.into(),
                total: 1,
                offset,
                nodes: if offset == 0 && limit > 0 {
                    vec![EntityNode {
                        iri: OWL_THING.to_owned(),
                        name: "owl:Thing".to_owned(),
                        shown: NameDto {
                            text: "owl:Thing".to_owned(),
                            source: msg!("name-from-prefix", prefix = text("owl")),
                            ambiguous: None,
                        },
                        kind: kind.into(),
                        imported: false,
                        origin: EntityOrigin::Closure,
                        children: count(index.roots.len()),
                    }]
                } else {
                    Vec::new()
                },
            },
            Some(OWL_THING) if kind == EntityKind::Class => page(&index.roots),
            None => page(&index.roots),
            Some(parent) => match index.by_iri.get(&model::iri(parent)) {
                Some(id) => page(index.children.get(id).map_or(&[], Vec::as_slice)),
                None => page(&[]),
            },
        }
    }

    /// The first place of `iri` in the tree, in the order the tree shows (depth first, children by name): under its
    /// first kind in the order of the Entities window, or as `only`. `None` if it is no listed entity.
    pub(crate) fn path(&self, iri: &str, only: Option<EntityKind>) -> Option<EntityPath> {
        let iri = model::iri(iri);
        let (kind, index) = KINDS
            .iter()
            .zip(self.kinds.iter())
            .filter(|(kind, _)| only.is_none_or(|only| **kind == only))
            .find(|(_, index)| index.by_iri.contains_key(&iri))?;
        let wanted = *index.by_iri.get(&iri)?;
        // Depth first from the roots in order; the first visit of `wanted` gives the path. An entity under several
        // parents is queued once per parent; its parent is the one it is first visited under, not the first that
        // queued it.
        let mut parent: FxMap<u32, u32> = FxMap::default();
        let mut seen: FxSet<u32> = FxSet::default();
        let mut stack: Vec<(u32, Option<u32>)> =
            index.roots.iter().rev().map(|id| (*id, None)).collect();
        let mut found = false;
        while let Some((id, from)) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            if let Some(from) = from {
                parent.insert(id, from);
            }
            if id == wanted {
                found = true;
                break;
            }
            for child in index.children.get(&id).into_iter().flatten().rev() {
                if !seen.contains(child) {
                    stack.push((*child, Some(id)));
                }
            }
        }
        if !found {
            return None;
        }
        let mut ids = vec![wanted];
        while let Some(up) = parent.get(ids.last()?) {
            ids.push(*up);
        }
        ids.reverse();
        let mut path: Vec<String> = ids
            .iter()
            .map(|id| index.entities[*id as usize].iri.to_string())
            .collect();
        let place =
            |among: &[u32], id: u32| count(among.iter().position(|c| *c == id).unwrap_or(0));
        let mut places: Vec<u32> = Vec::with_capacity(ids.len() + 1);
        places.push(place(&index.roots, ids[0]));
        for pair in ids.windows(2) {
            let children = index.children.get(&pair[0]).map_or(&[][..], Vec::as_slice);
            places.push(place(children, pair[1]));
        }
        if *kind == EntityKind::Class {
            path.insert(0, OWL_THING.to_owned());
            places.insert(0, 0);
        }
        Some(EntityPath {
            kind: (*kind).into(),
            path,
            places,
        })
    }

    /// The entities whose label or short name contains `text`, ignoring case: at most `limit` of them, and how many
    /// in all.
    pub(crate) fn filter(
        &self,
        text: &str,
        limit: u32,
        only: Option<EntityKind>,
        focus: &Focus,
    ) -> EntityMatches {
        let needle = text.trim().to_lowercase();
        let mut total = 0u32;
        let mut nodes = Vec::new();
        for (kind, index) in KINDS.iter().zip(self.kinds.iter()) {
            if only.is_some_and(|only| only != *kind) {
                continue;
            }
            // Exact names first, then names that start with the text, then the rest; each in name order.
            let mut tiers: [Vec<u32>; 3] = Default::default();
            for (entry, id) in index.entities.iter().zip(0..) {
                let tier = |name: &str| {
                    if name == needle {
                        Some(0)
                    } else if name.starts_with(&needle) {
                        Some(1)
                    } else if name.contains(&needle) {
                        Some(2)
                    } else {
                        None
                    }
                };
                let best = match (tier(&entry.lower), entry.short.as_deref().and_then(tier)) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
                if let Some(best) = best {
                    tiers[best].push(id);
                }
            }
            for id in tiers.iter().flatten() {
                total += 1;
                if nodes.len() < limit as usize {
                    nodes.push(node(*kind, index, *id, focus));
                }
            }
        }
        EntityMatches {
            revision: self.revision.into(),
            total,
            nodes,
        }
    }
}

fn node(kind: EntityKind, index: &KindIndex, id: u32, focus: &Focus) -> EntityNode {
    let entry = &index.entities[id as usize];
    EntityNode {
        iri: entry.iri.to_string(),
        name: entry.name.clone(),
        shown: entry.shown.clone(),
        kind: kind.into(),
        imported: entry.imported,
        origin: focus.origin(&entry.docs),
        children: count(index.children.get(&id).map_or(0, Vec::len)),
    }
}

fn slot(kind: EntityKind) -> usize {
    KINDS.iter().position(|k| *k == kind).unwrap_or_default()
}

/// Whether the tree leaves the entity out: the tops of the hierarchies.
fn left_out(kind: EntityKind, iri: &Iri) -> bool {
    match kind {
        EntityKind::Class => iri.as_ref() == OWL_THING,
        EntityKind::ObjectProperty | EntityKind::DataProperty => TOPS.contains(&iri.as_ref()),
        _ => false,
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// `f` of each item, one thread per item (the documents of a snapshot: few, some large), results in order. An item
/// whose thread panics is done again on the calling thread.
fn in_parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let f = &f;
    thread::scope(|scope| {
        let handles: Vec<_> = items
            .iter()
            .map(|item| (item, scope.spawn(move || f(item))))
            .collect();
        handles
            .into_iter()
            .map(|(item, handle)| handle.join().unwrap_or_else(|_| f(item)))
            .collect()
    })
}

/// `f` of each item, in chunks over the cores, results in order.
fn in_parallel_chunks<'a, T: Sync, R: Send>(
    items: &'a [T],
    f: impl Fn(&'a T) -> R + Sync,
) -> Vec<R> {
    let threads = thread::available_parallelism().map_or(1, |n| n.get());
    let size = items.len().div_ceil(threads).max(4096);
    let chunks: Vec<&'a [T]> = items.chunks(size).collect();
    in_parallel(&chunks, |chunk| (*chunk).iter().map(&f).collect::<Vec<_>>())
        .into_iter()
        .flatten()
        .collect()
}

/// A fast hasher for the many IRIs of an index, the multiply-rotate hash of the Rust compiler (`FxHasher`). The
/// IRIs come from the loaded documents; collisions aimed at it would only slow the index down.
#[derive(Default)]
struct Fx(u64);

impl Fx {
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for word in words {
            self.add(u64::from_le_bytes(*word));
        }
        for byte in rest {
            self.add(u64::from(*byte));
        }
    }

    fn write_u8(&mut self, n: u8) {
        self.add(u64::from(n));
    }

    fn write_u32(&mut self, n: u32) {
        self.add(u64::from(n));
    }

    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;
type FxSet<T> = HashSet<T, BuildHasherDefault<Fx>>;
