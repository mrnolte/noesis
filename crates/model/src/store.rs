//! The components of one document with their keys and indexes.
//!
//! Unlike Horned-OWL's indexes, these return stable keys, preserve puns after removal and share components
//! through `Arc`. Persistent maps keep snapshot clones cheap.

use std::borrow::Borrow;
use std::collections::HashSet;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use horned_owl::model::{
    AnnotationProperty, Class, DataProperty, Datatype, DeclareAnnotationProperty, DeclareClass,
    DeclareDataProperty, DeclareDatatype, DeclareNamedIndividual, DeclareObjectProperty, Kinded,
    NamedIndividual, ObjectProperty,
};
use horned_owl::visitor::immutable::Walk;
use horned_owl::visitor::immutable::entity::IRIExtract;
use imbl::hashmap::Entry;
use imbl::{HashMap, OrdMap};

use crate::keyset::KeySet;
use crate::{AxiomKey, Comp, Component, ComponentKind, EntityKind, Iri, OntologyId};

/// Why a change to a [`ComponentStore`] was refused. The store is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    /// A structurally equal component (same annotations) is stored under this key already.
    #[error("an equal component is stored already under {0:?}")]
    Duplicate(AxiomKey),
    /// No component is stored under this key.
    #[error("no component under {0:?}")]
    UnknownKey(AxiomKey),
    /// `restore` on a key that holds a component.
    #[error("{0:?} holds a component already")]
    KeyInUse(AxiomKey),
    /// `restore` on a key this store never issued.
    #[error("{0:?} was never issued by this store")]
    KeyNotIssued(AxiomKey),
}

/// From this many components on, [`ComponentStore::from_components`] builds the indexes in parallel.
const PARALLEL_FROM: usize = 16_384;

/// An index does not match a rebuild from the stored components; a bug in the store.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("component store inconsistent: {0}")]
pub struct InvariantError(String);

/// Components indexed by structure, kind, declared entity, contained IRI and logical equality.
///
/// Structurally equal components occur once per document. Keys are never reissued; iteration follows key order.
#[derive(Clone, Default)]
pub struct ComponentStore {
    next: u64,
    comps: OrdMap<AxiomKey, Arc<Comp>>,
    index: Indexes,
}

impl ComponentStore {
    /// An empty store.
    pub fn new() -> ComponentStore {
        ComponentStore::default()
    }

    /// Builds from input order and returns omitted duplicates. Large inputs build indexes in parallel.
    pub fn from_components<C: Into<Arc<Comp>>>(
        comps: impl IntoIterator<Item = C>,
    ) -> (ComponentStore, Vec<Arc<Comp>>) {
        let entries: Vec<(AxiomKey, Arc<Comp>)> = comps
            .into_iter()
            .zip(0..)
            .map(|(comp, raw)| (AxiomKey::from_raw(raw), comp.into()))
            .collect();
        if entries.len() >= PARALLEL_FROM {
            let (comps, index) = std::thread::scope(|scope| {
                let comps = scope.spawn(|| {
                    entries
                        .iter()
                        .map(|(key, comp)| (*key, Arc::clone(comp)))
                        .collect::<OrdMap<_, _>>()
                });
                let index = Indexes::build(&entries);
                (join(comps), index)
            });
            // Equal components collapse in the structure index; then the other indexes are wrong.
            if index.by_comp.len() == entries.len() {
                let next = entries.last().map_or(0, |(key, _)| key.raw() + 1);
                return (ComponentStore { next, comps, index }, Vec::new());
            }
        }
        let mut store = ComponentStore::new();
        let mut duplicates = Vec::new();
        for (_, comp) in entries {
            if store.insert(Arc::clone(&comp)).is_err() {
                duplicates.push(comp);
            }
        }
        (store, duplicates)
    }

    /// Number of components.
    pub fn len(&self) -> usize {
        self.comps.len()
    }

    /// Whether the store holds no component.
    pub fn is_empty(&self) -> bool {
        self.comps.is_empty()
    }

    /// The component under `key`.
    pub fn get(&self, key: AxiomKey) -> Option<&Comp> {
        self.comps.get(&key).map(|comp| &**comp)
    }

    /// Shared component; unchanged versions retain the same `Arc` for cache identity checks.
    pub fn get_shared(&self, key: AxiomKey) -> Option<&Arc<Comp>> {
        self.comps.get(&key)
    }

    /// Compares components and keys, skipping shared map branches.
    pub fn same_components(&self, other: &ComponentStore) -> bool {
        self.comps == other.comps
    }

    /// Changes to reach `newer`: `(component, true)` for additions, `false` for removals. Skips shared branches.
    pub fn changes<'a>(&'a self, newer: &'a ComponentStore) -> Vec<(&'a Arc<Comp>, bool)> {
        let mut out = Vec::new();
        for item in self.comps.diff(&newer.comps) {
            match item {
                imbl::ordmap::DiffItem::Add(_, comp) => out.push((comp, true)),
                imbl::ordmap::DiffItem::Remove(_, comp) => out.push((comp, false)),
                imbl::ordmap::DiffItem::Update { old, new } => {
                    out.push((old.1, false));
                    out.push((new.1, true));
                }
            }
        }
        out
    }

    /// All components in key order.
    pub fn iter(&self) -> impl Iterator<Item = (AxiomKey, &Comp)> {
        self.comps.iter().map(|(key, comp)| (*key, &**comp))
    }

    /// The number of components of `kind`, from the index (without visiting them).
    pub fn count(&self, kind: ComponentKind) -> usize {
        self.index.by_kind.get(&kind).map_or(0, KeySet::len)
    }

    /// The keys of all components of `kind`, in key order.
    pub fn by_kind(&self, kind: ComponentKind) -> impl Iterator<Item = AxiomKey> {
        self.index
            .by_kind
            .get(&kind)
            .into_iter()
            .flat_map(KeySet::iter)
            .copied()
    }

    /// The key of the import of `iri`; of an IRI imported twice, the first in key order.
    pub fn import_of(&self, iri: &str) -> Option<AxiomKey> {
        self.by_kind(ComponentKind::Import).find(|key| {
            self.get(*key).is_some_and(
                |comp| matches!(&comp.component, Component::Import(import) if &*import.0 == iri),
            )
        })
    }

    /// The declarations of `iri`: one entry per declaring component, several kinds when the IRI is punned.
    pub fn declarations<'a>(
        &'a self,
        iri: &Iri,
    ) -> impl Iterator<Item = (EntityKind, AxiomKey)> + use<'a> {
        self.index
            .declarations
            .get(iri)
            .into_iter()
            .flat_map(KeySet::iter)
            .copied()
    }

    /// Every declared IRI with its kinds, each pair once (a punned IRI once per kind), from the index.
    pub fn declared_iris(&self) -> impl Iterator<Item = (EntityKind, &Iri)> {
        self.index.declarations.iter().flat_map(|(iri, set)| {
            let mut kinds: Vec<EntityKind> = set.iter().map(|(kind, _)| *kind).collect();
            kinds.dedup();
            kinds.into_iter().map(move |kind| (kind, iri))
        })
    }

    /// The keys of all components that contain `iri` anywhere, annotations included, in key order.
    pub fn by_iri<'a>(&'a self, iri: &Iri) -> impl Iterator<Item = AxiomKey> + use<'a> {
        self.index
            .by_iri
            .get(iri)
            .into_iter()
            .flat_map(KeySet::iter)
            .copied()
    }

    /// Every IRI the components contain, annotations included, each once, in no particular order (from the index).
    pub fn iris(&self) -> impl Iterator<Item = &Iri> {
        self.index.by_iri.keys()
    }

    /// Whether a component contains `iri`.
    pub fn mentions(&self, iri: &Iri) -> bool {
        self.index.by_iri.contains_key(iri)
    }

    /// The keys of all components with the anonymous individual of the blank node `label`
    /// ([`crate::rdf::anonymous_label`]), annotations included, in key order.
    pub fn by_anonymous<'a>(&'a self, label: &str) -> impl Iterator<Item = AxiomKey> + use<'a> {
        self.index
            .by_anonymous
            .get(label)
            .into_iter()
            .flat_map(KeySet::iter)
            .copied()
    }

    /// The labels of the blank nodes of all anonymous individuals, each once, in no order.
    pub fn anonymous_labels(&self) -> impl Iterator<Item = &Arc<str>> {
        self.index.by_anonymous.keys()
    }

    /// Whether a component has the anonymous individual of the blank node `label`: whether the blank node is an
    /// individual rather than structure.
    pub fn has_anonymous(&self, label: &str) -> bool {
        self.index.by_anonymous.contains_key(label)
    }

    /// The key of the component structurally equal to `comp` (annotations included).
    pub fn find(&self, comp: &Comp) -> Option<AxiomKey> {
        self.index.by_comp.get(comp).copied()
    }

    /// The keys of all components equal to `component` when annotations are ignored, in key order.
    pub fn logically_equal<'a>(
        &'a self,
        component: &Component,
    ) -> impl Iterator<Item = AxiomKey> + use<'a> {
        self.index
            .logical
            .get(component)
            .into_iter()
            .flat_map(KeySet::iter)
            .copied()
    }

    /// All shared components in key order.
    pub(crate) fn iter_shared(&self) -> impl Iterator<Item = (AxiomKey, &Arc<Comp>)> {
        self.comps.iter().map(|(key, comp)| (*key, comp))
    }

    /// The number of keys issued so far; every key is below it.
    pub(crate) fn issued(&self) -> u64 {
        self.next
    }

    /// The ontology ids (ontology IRI and version IRI) with their keys; a valid document has at most one.
    pub fn ontology_ids(&self) -> impl Iterator<Item = (AxiomKey, &OntologyId)> {
        self.by_kind(ComponentKind::OntologyID).filter_map(|key| {
            match &self.comps.get(&key)?.component {
                Component::OntologyID(id) => Some((key, id)),
                _ => None,
            }
        })
    }

    /// Stores `comp` under a new key.
    pub fn insert(&mut self, comp: impl Into<Arc<Comp>>) -> Result<AxiomKey, StoreError> {
        let comp = comp.into();
        if let Some(existing) = self.find(&comp) {
            return Err(StoreError::Duplicate(existing));
        }
        let key = AxiomKey::from_raw(self.next);
        self.next += 1;
        self.index.add(key, &comp);
        self.comps.insert(key, comp);
        Ok(key)
    }

    /// Removes the component under `key` and returns it. The key is not issued again.
    pub fn remove(&mut self, key: AxiomKey) -> Result<Arc<Comp>, StoreError> {
        let comp = self.comps.remove(&key).ok_or(StoreError::UnknownKey(key))?;
        self.index.remove(key, &comp, &self.comps);
        Ok(comp)
    }

    /// Replaces the component under `key`, which keeps its key, and returns the old one.
    ///
    /// Replacing a component with an equal one changes nothing.
    pub fn replace(
        &mut self,
        key: AxiomKey,
        comp: impl Into<Arc<Comp>>,
    ) -> Result<Arc<Comp>, StoreError> {
        let comp = comp.into();
        let old = match self.comps.get(&key) {
            Some(old) => Arc::clone(old),
            None => return Err(StoreError::UnknownKey(key)),
        };
        match self.find(&comp) {
            Some(existing) if existing == key => return Ok(old),
            Some(existing) => return Err(StoreError::Duplicate(existing)),
            None => {}
        }
        self.comps.insert(key, Arc::clone(&comp));
        self.index.remove(key, &old, &self.comps);
        self.index.add(key, &comp);
        Ok(old)
    }

    /// Stores `comp` under `key` again, which was issued by this store and has been removed (undo of
    /// [`remove`](Self::remove)).
    pub fn restore(&mut self, key: AxiomKey, comp: impl Into<Arc<Comp>>) -> Result<(), StoreError> {
        if self.comps.contains_key(&key) {
            return Err(StoreError::KeyInUse(key));
        }
        if key.raw() >= self.next {
            return Err(StoreError::KeyNotIssued(key));
        }
        let comp = comp.into();
        if let Some(existing) = self.find(&comp) {
            return Err(StoreError::Duplicate(existing));
        }
        self.index.add(key, &comp);
        self.comps.insert(key, comp);
        Ok(())
    }

    /// Rebuilds all indexes from the stored components and compares them with the maintained ones. For tests.
    pub fn check_invariants(&self) -> Result<(), InvariantError> {
        if let Some((last, _)) = self.comps.get_max()
            && last.raw() >= self.next
        {
            return Err(InvariantError(format!(
                "{last:?} was not issued (next {})",
                self.next
            )));
        }
        let mut rebuilt = Indexes::default();
        for (key, comp) in &self.comps {
            rebuilt.add(*key, comp);
        }
        let Indexes {
            by_comp,
            by_kind,
            declarations,
            by_iri,
            by_anonymous,
            logical,
        } = &self.index;
        let mismatch = [
            ("structure", *by_comp == rebuilt.by_comp),
            ("kind", *by_kind == rebuilt.by_kind),
            ("declarations", *declarations == rebuilt.declarations),
            ("IRI", *by_iri == rebuilt.by_iri),
            (
                "anonymous individual",
                *by_anonymous == rebuilt.by_anonymous,
            ),
            ("logical equality", *logical == rebuilt.logical),
        ]
        .into_iter()
        .filter(|(_, equal)| !equal)
        .map(|(name, _)| name)
        .collect::<Vec<_>>();
        if mismatch.is_empty() {
            Ok(())
        } else {
            Err(InvariantError(format!(
                "index {} differs from a rebuild",
                mismatch.join(", ")
            )))
        }
    }
}

impl fmt::Debug for ComponentStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ComponentStore")
            .field("len", &self.comps.len())
            .field("next", &self.next)
            .finish_non_exhaustive()
    }
}

/// The keys of the components by something they have in common.
type KeysBy<K> = HashMap<K, KeySet<AxiomKey>>;

/// The indexes of a store. Sets are never empty: an entry goes with its last key.
#[derive(Clone, Default, PartialEq)]
struct Indexes {
    by_comp: HashMap<Arc<Comp>, AxiomKey>,
    by_kind: KeysBy<ComponentKind>,
    declarations: HashMap<Iri, KeySet<(EntityKind, AxiomKey)>>,
    by_iri: KeysBy<Iri>,
    /// By the label of the blank node of each anonymous individual.
    by_anonymous: KeysBy<Arc<str>>,
    logical: KeysBy<Logical>,
}

impl Indexes {
    fn add(&mut self, key: AxiomKey, comp: &Arc<Comp>) {
        self.by_comp.insert(Arc::clone(comp), key);
        add_kind_and_declaration(&mut self.by_kind, &mut self.declarations, key, comp);
        let Mentions { iris, anonymous } = mentions(comp);
        for iri in iris {
            add_to(&mut self.by_iri, iri, key);
        }
        for label in anonymous {
            add_to(&mut self.by_anonymous, label, key);
        }
        add_logical(&mut self.logical, key, comp);
    }

    /// The indexes of `entries`, which are free of duplicates; each index is built on its own thread.
    fn build(entries: &[(AxiomKey, Arc<Comp>)]) -> Indexes {
        std::thread::scope(|scope| {
            let by_comp = scope.spawn(|| {
                entries
                    .iter()
                    .map(|(key, comp)| (Arc::clone(comp), *key))
                    .collect::<HashMap<_, _>>()
            });
            let kind = scope.spawn(|| {
                let (mut by_kind, mut declarations) = (HashMap::new(), HashMap::new());
                for (key, comp) in entries {
                    add_kind_and_declaration(&mut by_kind, &mut declarations, *key, comp);
                }
                (by_kind, declarations)
            });
            let mentioned = scope.spawn(|| mention_index(entries));
            let mut logical = HashMap::new();
            for (key, comp) in entries {
                add_logical(&mut logical, *key, comp);
            }
            let (by_kind, declarations) = join(kind);
            let (by_iri, by_anonymous) = join(mentioned);
            Indexes {
                by_comp: join(by_comp),
                by_kind,
                declarations,
                by_iri,
                by_anonymous,
                logical,
            }
        })
    }

    /// Removes `comp`, formerly under `key`; `comps` are the components still stored.
    fn remove(&mut self, key: AxiomKey, comp: &Arc<Comp>, comps: &OrdMap<AxiomKey, Arc<Comp>>) {
        self.by_comp.remove(&**comp);
        remove_from(&mut self.by_kind, &comp.kind(), &key);
        if let Some((kind, iri)) = declared(&comp.component) {
            remove_from(&mut self.declarations, iri, &(kind, key));
        }
        let Mentions { iris, anonymous } = mentions(comp);
        for iri in iris {
            remove_from(&mut self.by_iri, &iri, &key);
        }
        for label in anonymous {
            remove_from(&mut self.by_anonymous, &label, &key);
        }
        self.remove_logical(key, comp, comps);
    }

    fn remove_logical(
        &mut self,
        key: AxiomKey,
        comp: &Arc<Comp>,
        comps: &OrdMap<AxiomKey, Arc<Comp>>,
    ) {
        let Some((stored, mut keys)) = self.logical.remove_with_key(&comp.component) else {
            return;
        };
        if keys.remove(&key) {
            return;
        }
        // The map key points to one member; if that was `comp`, re-key with a remaining one so the removed
        // component is not kept alive.
        let stored = if Arc::ptr_eq(&stored.0, comp) {
            match keys.first().and_then(|k| comps.get(k)) {
                Some(other) => Logical(Arc::clone(other)),
                None => return,
            }
        } else {
            stored
        };
        self.logical.insert(stored, keys);
    }
}

fn join<T>(handle: std::thread::ScopedJoinHandle<'_, T>) -> T {
    handle
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

fn add_kind_and_declaration(
    by_kind: &mut KeysBy<ComponentKind>,
    declarations: &mut HashMap<Iri, KeySet<(EntityKind, AxiomKey)>>,
    key: AxiomKey,
    comp: &Comp,
) {
    add_to(by_kind, comp.kind(), key);
    if let Some((kind, iri)) = declared(&comp.component) {
        add_to(declarations, iri.clone(), (kind, key));
    }
}

/// The IRI and anonymous individual indexes of `entries`: what the components mention is collected on several
/// threads, then each IRI or label goes into the persistent map once with all its keys.
fn mention_index(entries: &[(AxiomKey, Arc<Comp>)]) -> (KeysBy<Iri>, KeysBy<Arc<str>>) {
    type Part = (
        std::collections::HashMap<Iri, Vec<AxiomKey>>,
        std::collections::HashMap<Arc<str>, Vec<AxiomKey>>,
    );
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let size = entries.len().div_ceil(threads).max(PARALLEL_FROM / 4);
    let collect = |chunk: &[(AxiomKey, Arc<Comp>)]| {
        let mut part: Part = Default::default();
        for (key, comp) in chunk {
            let Mentions { iris, anonymous } = mentions(comp);
            for iri in iris {
                part.0.entry(iri).or_default().push(*key);
            }
            for label in anonymous {
                part.1.entry(label).or_default().push(*key);
            }
        }
        part
    };
    let parts: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = entries
            .chunks(size)
            .map(|chunk| scope.spawn(move || collect(chunk)))
            .collect();
        handles.into_iter().map(join).collect()
    });
    // In chunk order, so that the keys of each IRI and label stay sorted.
    let mut parts = parts.into_iter();
    let (mut iris, mut labels) = parts.next().unwrap_or_default();
    for (part_iris, part_labels) in parts {
        for (iri, keys) in part_iris {
            iris.entry(iri).or_default().extend(keys);
        }
        for (label, keys) in part_labels {
            labels.entry(label).or_default().extend(keys);
        }
    }
    (
        iris.into_iter()
            .filter_map(|(iri, keys)| Some((iri, KeySet::from_sorted(keys)?)))
            .collect(),
        labels
            .into_iter()
            .filter_map(|(label, keys)| Some((label, KeySet::from_sorted(keys)?)))
            .collect(),
    )
}

/// What a component mentions: its IRIs and the labels of the blank nodes of its anonymous individuals.
#[derive(Default)]
struct Mentions {
    iris: HashSet<Iri>,
    anonymous: HashSet<Arc<str>>,
}

impl horned_owl::visitor::immutable::Visit<crate::ArcStr> for Mentions {
    fn visit_iri(&mut self, iri: &Iri) {
        self.iris.insert(iri.clone());
    }

    fn visit_anonymous_individual(
        &mut self,
        anon: &horned_owl::model::AnonymousIndividual<crate::ArcStr>,
    ) {
        self.anonymous
            .insert(Arc::from(crate::rdf::anonymous_label(&anon.0)));
    }
}

/// The IRIs and anonymous individuals of `comp`, in one walk.
fn mentions(comp: &Comp) -> Mentions {
    let mut walk = Walk::new(Mentions::default());
    walk.annotated_component(comp);
    walk.into_visit()
}

fn add_logical(logical: &mut KeysBy<Logical>, key: AxiomKey, comp: &Arc<Comp>) {
    match logical.get_mut(&comp.component) {
        Some(keys) => keys.insert(key),
        None => {
            logical.insert(Logical(Arc::clone(comp)), KeySet::One(key));
        }
    }
}

fn add_to<K, V>(map: &mut HashMap<K, KeySet<V>>, key: K, value: V)
where
    K: Hash + Eq + Clone,
    V: Ord + Clone,
{
    match map.entry(key) {
        Entry::Occupied(mut entry) => entry.get_mut().insert(value),
        Entry::Vacant(entry) => {
            entry.insert(KeySet::One(value));
        }
    }
}

/// Removes `value` from the set under `key`, and the set when it becomes empty.
fn remove_from<K, Q, V>(map: &mut HashMap<K, KeySet<V>>, key: &Q, value: &V)
where
    K: Borrow<Q> + Hash + Eq + Clone,
    Q: ?Sized + Hash + Eq,
    V: Ord + Clone,
{
    if let Some(set) = map.get_mut(key)
        && set.remove(value)
    {
        map.remove(key);
    }
}

/// A stored component compared and hashed without its annotations.
#[derive(Clone, Debug)]
struct Logical(Arc<Comp>);

impl PartialEq for Logical {
    fn eq(&self, other: &Logical) -> bool {
        self.0.component == other.0.component
    }
}

impl Eq for Logical {}

impl Hash for Logical {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.component.hash(state);
    }
}

impl Borrow<Component> for Logical {
    fn borrow(&self) -> &Component {
        &self.0.component
    }
}

/// The entity a declaration declares; `None` for a component that is no declaration.
pub fn declared(component: &Component) -> Option<(EntityKind, &Iri)> {
    match component {
        Component::DeclareClass(DeclareClass(Class(iri))) => Some((EntityKind::Class, iri)),
        Component::DeclareObjectProperty(DeclareObjectProperty(ObjectProperty(iri))) => {
            Some((EntityKind::ObjectProperty, iri))
        }
        Component::DeclareDataProperty(DeclareDataProperty(DataProperty(iri))) => {
            Some((EntityKind::DataProperty, iri))
        }
        Component::DeclareAnnotationProperty(DeclareAnnotationProperty(AnnotationProperty(
            iri,
        ))) => Some((EntityKind::AnnotationProperty, iri)),
        Component::DeclareNamedIndividual(DeclareNamedIndividual(NamedIndividual(iri))) => {
            Some((EntityKind::NamedIndividual, iri))
        }
        Component::DeclareDatatype(DeclareDatatype(Datatype(iri))) => {
            Some((EntityKind::Datatype, iri))
        }
        _ => None,
    }
}

/// All IRIs in `comp`, annotations included: what the IRI index of a store and the changed IRIs of an event
/// are built from.
pub fn component_iris(comp: &Comp) -> HashSet<Iri> {
    let mut walk = Walk::new(IRIExtract::default());
    walk.annotated_component(comp);
    walk.into_visit().into_set()
}

/// A persistent component key: the first 16 BLAKE3 bytes, as hex, of its `Debug` text without annotations.
/// A Horned-OWL update that changes that text changes the key.
pub fn component_key(component: &Component) -> String {
    debug_key(component)
}

/// Like [`component_key`], but over the component with its annotations: it orders equal components the same way in
/// every session.
pub fn annotated_key(comp: &Comp) -> String {
    debug_key(comp)
}

/// 16 bytes of BLAKE3, as hex, over the `Debug` text of `value`.
fn debug_key(value: &impl std::fmt::Debug) -> String {
    struct Feed(blake3::Hasher);
    impl std::fmt::Write for Feed {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            self.0.update(text.as_bytes());
            Ok(())
        }
    }
    let mut feed = Feed(blake3::Hasher::new());
    let _ = std::fmt::write(&mut feed, format_args!("{value:?}"));
    let hash = feed.0.finalize();
    hash.as_bytes()[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
