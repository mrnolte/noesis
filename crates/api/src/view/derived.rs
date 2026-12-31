//! State derived from a document that a command changes only in part: the figures of
//! the ontology view, the order of its general class axioms and the usages of its prefixes. Built once per document
//! when a view asks for it, then carried along by the writer from the `ChangeSet` of each command, so a patch does not
//! visit the 1.5 million components of go-base or sort the 43 000 general class axioms of ChEBI again. Loading,
//! reloading and a diff build anew. Persistent structures, so that a snapshot shares the rest.
//! The order of the general class axioms in the text of a Turtle or
//! RDF/XML document follows the source text, not the `ChangeSet`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use commands::ChangeSet;
use model::frame::is_general_class_axiom;
use model::{
    AxiomId, AxiomKey, Comp, ComponentKind, DocId, Document, EntityKind, Iri, Kinded, Revision,
    Snapshot, component_iris, declared, is_logical, kind_name, tokens,
};
use syntax::{Fingerprint, SourceText, Sources, TextOrderKey};

use crate::stats::{Counts, ENTITY_KINDS};

/// State derived from one document of a snapshot.
pub(crate) trait Derived: Clone {
    /// The state of `doc` in `snapshot`, built from all its components.
    fn build(snapshot: &Snapshot, doc: DocId) -> Self;
    /// The state of `doc` after `change` turned `old` into `new`, from the state of `old`: removed and replaced
    /// components are read from `old`, added ones and the new values from `new`.
    fn apply(&mut self, change: &ChangeSet, old: &Snapshot, new: &Snapshot, doc: DocId);
}

/// Components of a document with their keys.
type Keyed<'a> = Vec<(AxiomKey, &'a Comp)>;

/// The components of `doc` that `change` removed or gave a new value (in `old`), and added or gave a new value (in
/// `new`).
fn changed<'a>(
    change: &'a ChangeSet,
    old: &'a Snapshot,
    new: &'a Snapshot,
    doc: DocId,
) -> (Keyed<'a>, Keyed<'a>) {
    let mine = move |id: &&AxiomId| id.doc == doc;
    let before = old.document(doc).map(|d| d.store());
    let after = new.document(doc).map(|d| d.store());
    let gone = change
        .removed
        .iter()
        .chain(&change.replaced)
        .filter(mine)
        .filter_map(|id| Some((id.key, before?.get(id.key)?)))
        .collect();
    let came = change
        .added
        .iter()
        .chain(&change.replaced)
        .filter(mine)
        .filter_map(|id| Some((id.key, after?.get(id.key)?)))
        .collect();
    (gone, came)
}

/// The figures of a document: components per kind and declared entities per kind. An entity counts while
/// a declaration of it is there, so puns count once per kind and an entity declared twice once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DocFigures {
    components: usize,
    by_kind: BTreeMap<ComponentKind, usize>,
    /// The declarations of each entity, by IRI and kind.
    declarations: imbl::HashMap<(Iri, EntityKind), usize>,
    /// The entities with at least one declaration, by kind.
    entities: BTreeMap<EntityKind, usize>,
}

impl DocFigures {
    fn add(&mut self, comp: &Comp) {
        self.components += 1;
        *self.by_kind.entry(comp.kind()).or_default() += 1;
        if let Some((kind, iri)) = declared(&comp.component) {
            let n = self.declarations.entry((iri.clone(), kind)).or_default();
            *n += 1;
            if *n == 1 {
                *self.entities.entry(kind).or_default() += 1;
            }
        }
    }

    fn remove(&mut self, comp: &Comp) {
        self.components = self.components.saturating_sub(1);
        let kind = comp.kind();
        if let Some(n) = self.by_kind.get_mut(&kind) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                self.by_kind.remove(&kind);
            }
        }
        if let Some((kind, iri)) = declared(&comp.component) {
            let key = (iri.clone(), kind);
            let Some(n) = self.declarations.get_mut(&key) else {
                return;
            };
            *n = n.saturating_sub(1);
            if *n == 0 {
                self.declarations.remove(&key);
                if let Some(e) = self.entities.get_mut(&kind) {
                    *e = e.saturating_sub(1);
                    if *e == 0 {
                        self.entities.remove(&kind);
                    }
                }
            }
        }
    }

    /// The declared entities of `kind`.
    pub(crate) fn entities(&self, kind: EntityKind) -> usize {
        self.entities.get(&kind).copied().unwrap_or(0)
    }

    /// The figures as `noesis stats` shows them.
    pub(crate) fn counts(&self) -> Counts {
        Counts {
            components: self.components,
            logical_axioms: self
                .by_kind
                .iter()
                .filter(|(kind, _)| is_logical(**kind))
                .map(|(_, n)| n)
                .sum(),
            by_kind: ComponentKind::all_kinds()
                .into_iter()
                .filter_map(|kind| self.by_kind.get(&kind).map(|&n| (kind_name(kind), n)))
                .collect(),
            entities: ENTITY_KINDS
                .iter()
                .filter_map(|kind| self.entities.get(kind).map(|&n| (format!("{kind:?}"), n)))
                .collect(),
        }
    }

    /// The figures of `document`, from the indexes of its store: visiting each of the 1.5 million components of
    /// go-base took 0.4 s.
    pub(crate) fn of(document: &Document) -> DocFigures {
        let store = document.store();
        let by_kind: BTreeMap<ComponentKind, usize> = ComponentKind::all_kinds()
            .into_iter()
            .map(|kind| (kind, store.count(kind)))
            .filter(|(_, n)| *n > 0)
            .collect();
        let mut declarations = imbl::HashMap::new();
        let mut entities: BTreeMap<EntityKind, usize> = BTreeMap::new();
        for (kind, iri) in store.declared_iris() {
            let n = store.declarations(iri).filter(|(k, _)| *k == kind).count();
            declarations.insert((iri.clone(), kind), n);
            *entities.entry(kind).or_default() += 1;
        }
        DocFigures {
            components: store.len(),
            by_kind,
            declarations,
            entities,
        }
    }
}

impl Derived for DocFigures {
    fn build(snapshot: &Snapshot, doc: DocId) -> Self {
        snapshot
            .document(doc)
            .map(|document| DocFigures::of(document))
            .unwrap_or_default()
    }

    fn apply(&mut self, change: &ChangeSet, old: &Snapshot, new: &Snapshot, doc: DocId) {
        let (gone, came) = changed(change, old, new, doc);
        for (_, comp) in gone {
            self.remove(comp);
        }
        for (_, comp) in came {
            self.add(comp);
        }
    }
}

/// The general class axioms of a document in the order the ontology view shows them: by their text,
/// equal texts by id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GcaOrder {
    order: imbl::OrdSet<(Arc<str>, AxiomId)>,
    /// The text of each, to find it in `order` when it goes.
    texts: imbl::HashMap<AxiomKey, Arc<str>>,
}

impl GcaOrder {
    /// The axioms, in order.
    pub(crate) fn ids(&self) -> impl ExactSizeIterator<Item = AxiomId> + '_ {
        self.order.iter().map(|(_, id)| *id)
    }

    fn remove(&mut self, key: AxiomKey, doc: DocId) {
        if let Some(text) = self.texts.remove(&key) {
            self.order.remove(&(text, AxiomId { doc, key }));
        }
    }

    fn insert(&mut self, id: AxiomId, comp: &Comp, document: &Document) {
        if !is_general_class_axiom(&comp.component) {
            return;
        }
        let text: Arc<str> = tokens::plain(&tokens::component(comp, document.prefixes())).into();
        self.texts.insert(id.key, Arc::clone(&text));
        self.order.insert((text, id));
    }
}

impl Derived for GcaOrder {
    fn build(snapshot: &Snapshot, doc: DocId) -> Self {
        let mut out = GcaOrder::default();
        let Some(document) = snapshot.document(doc) else {
            return out;
        };
        let store = document.store();
        // The two kinds a general class axiom can have, not every component.
        for kind in [ComponentKind::SubClassOf, ComponentKind::EquivalentClasses] {
            for key in store.by_kind(kind) {
                if let Some(comp) = store.get(key) {
                    out.insert(AxiomId { doc, key }, comp, document);
                }
            }
        }
        out
    }

    fn apply(&mut self, change: &ChangeSet, old: &Snapshot, new: &Snapshot, doc: DocId) {
        let Some(document) = new.document(doc) else {
            *self = GcaOrder::default();
            return;
        };
        let (gone, came) = changed(change, old, new, doc);
        for (key, _) in &gone {
            self.remove(*key, doc);
        }
        let came_keys: HashSet<AxiomKey> = came.iter().map(|(key, _)| *key).collect();
        for (key, comp) in came {
            self.insert(AxiomId { doc, key }, comp, document);
        }
        // Changed prefixes write the IRIs of their namespaces otherwise: the axioms with such an IRI read anew.
        let names: Vec<&str> = change
            .prefixes
            .iter()
            .filter(|(d, _)| *d == doc)
            .map(|(_, name)| name.as_str())
            .collect();
        if names.is_empty() {
            return;
        }
        let Some(before) = old.document(doc) else {
            *self = GcaOrder::build(new, doc);
            return;
        };
        let namespaces =
            model::tokens::namespaces_changed(before.prefixes(), document.prefixes(), names);
        let store = document.store();
        let affected: HashSet<AxiomKey> = store
            .iris()
            .filter(|iri| namespaces.iter().any(|ns| iri.starts_with(ns.as_str())))
            .flat_map(|iri| store.by_iri(iri))
            .filter(|key| self.texts.contains_key(key) && !came_keys.contains(key))
            .collect();
        for key in affected {
            self.remove(key, doc);
            if let Some(comp) = store.get(key) {
                self.insert(AxiomId { doc, key }, comp, document);
            }
        }
    }
}

/// The prefixes Functional and Manchester Syntax predefine (OWL 2 Structural Specification, section 2.4).
pub(crate) const PREDEFINED: [(&str, &str); 4] = model::vocab::STANDARD_PREFIXES;

/// How many different IRIs of a document lie in the namespace of each of its prefixes, the predefined ones included
/// (column „Usages“ of the prefix table): 8 to 18 ms in go-base when counted on every patch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PrefixUsages {
    usages: HashMap<String, usize>,
}

impl PrefixUsages {
    /// The IRIs in `namespace`; 0 for a namespace of no prefix.
    pub(crate) fn of(&self, namespace: &str) -> usize {
        self.usages.get(namespace).copied().unwrap_or(0)
    }

    fn adjust(&mut self, iri: &str, by: isize) {
        for (namespace, n) in &mut self.usages {
            if !namespace.is_empty() && iri.starts_with(namespace.as_str()) {
                *n = n.saturating_add_signed(by);
            }
        }
    }
}

impl Derived for PrefixUsages {
    fn build(snapshot: &Snapshot, doc: DocId) -> Self {
        let Some(document) = snapshot.document(doc) else {
            return PrefixUsages::default();
        };
        let mut usages: HashMap<String, usize> = document
            .prefixes()
            .iter()
            .map(|(_, namespace)| (namespace.to_owned(), 0))
            .chain(PREDEFINED.iter().map(|(_, ns)| ((*ns).to_owned(), 0)))
            .collect();
        let namespaces: Vec<String> = usages.keys().filter(|ns| !ns.is_empty()).cloned().collect();
        let mut counts = vec![0usize; namespaces.len()];
        for iri in document.store().iris() {
            let text: &str = iri.as_ref();
            for (count, namespace) in counts.iter_mut().zip(&namespaces) {
                if text.starts_with(namespace.as_str()) {
                    *count += 1;
                }
            }
        }
        for (namespace, count) in namespaces.into_iter().zip(counts) {
            usages.insert(namespace, count);
        }
        PrefixUsages { usages }
    }

    fn apply(&mut self, change: &ChangeSet, old: &Snapshot, new: &Snapshot, doc: DocId) {
        if change.prefixes.iter().any(|(d, _)| *d == doc) {
            *self = PrefixUsages::build(new, doc);
            return;
        }
        let (gone, came) = changed(change, old, new, doc);
        let iris: HashSet<Iri> = gone
            .into_iter()
            .chain(came)
            .flat_map(|(_, comp)| component_iris(comp))
            .collect();
        let before = old.document(doc).map(|d| d.store());
        let after = new.document(doc).map(|d| d.store());
        for iri in iris {
            let was = before.is_some_and(|s| s.mentions(&iri));
            let is = after.is_some_and(|s| s.mentions(&iri));
            if was != is {
                self.adjust(iri.as_ref(), if is { 1 } else { -1 });
            }
        }
    }
}

/// The general class axioms of a Turtle or RDF/XML document in the order of its source text, for the
/// text of one [`Fingerprint`]. Sorting them on every view cost two thirds of the
/// ontology view of ChEBI (43 000 axioms); kept here, a change places again only the axioms in the blocks it changed.
/// Axioms without a place in the text are not here; the view shows them after the others, in the order of
/// [`GcaOrder`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GcaTextOrder {
    /// The text it is for.
    fingerprint: Fingerprint,
    order: imbl::OrdSet<(TextOrderKey, AxiomKey)>,
    /// The place of each, to find it in `order` when it moves or goes.
    places: imbl::HashMap<AxiomKey, TextOrderKey>,
}

impl GcaTextOrder {
    /// The order of `document` in `source`, if its format keeps an order of its own.
    pub(crate) fn build(document: &Document, source: &SourceText) -> Option<GcaTextOrder> {
        if syntax::reorder_text(source).is_err() {
            return None;
        }
        let mut out = GcaTextOrder {
            fingerprint: source.fingerprint(),
            order: imbl::OrdSet::new(),
            places: imbl::HashMap::new(),
        };
        let store = document.store();
        for kind in [ComponentKind::SubClassOf, ComponentKind::EquivalentClasses] {
            for key in store.by_kind(kind) {
                out.place(key, document, source);
            }
        }
        Some(out)
    }

    /// Whether it is the order of `source`.
    pub(crate) fn fits(&self, source: &SourceText) -> bool {
        self.fingerprint == source.fingerprint()
    }

    /// Puts `key` where `source` has it, if it is a general class axiom of `document` with a place.
    fn place(&mut self, key: AxiomKey, document: &Document, source: &SourceText) {
        if let Some(old) = self.places.remove(&key) {
            self.order.remove(&(old, key));
        }
        let general = document
            .store()
            .get(key)
            .is_some_and(|comp| is_general_class_axiom(&comp.component));
        if !general {
            return;
        }
        if let Some(at) = source.order_key(key) {
            self.places.insert(key, at);
            self.order.insert((at, key));
        }
    }

    /// The order of `document` in `new`, from this one of `old`: the axioms `changed` names (added, removed or
    /// replaced) and those in blocks `new` changed are placed again.
    fn follow(
        &mut self,
        document: &Document,
        old: &SourceText,
        new: &SourceText,
        changed: impl IntoIterator<Item = AxiomKey>,
    ) {
        let mut keys = new.changed_keys(old);
        keys.extend(changed);
        for key in keys {
            self.place(key, document, new);
        }
        self.fingerprint = new.fingerprint();
    }

    /// The general class axioms of `doc` in the order of the text, then those `gcas` has that the text does not
    /// place.
    pub(crate) fn ids(&self, doc: DocId, gcas: &GcaOrder) -> Vec<AxiomId> {
        let mut out = Vec::with_capacity(gcas.ids().len());
        out.extend(self.order.iter().map(|(_, key)| AxiomId { doc, key: *key }));
        // Both hold the general class axioms of the same document: as many places as axioms leave none without.
        if self.places.len() < gcas.ids().len() {
            out.extend(gcas.ids().filter(|id| !self.places.contains_key(&id.key)));
        }
        out
    }
}

/// The derived state of one document.
#[derive(Clone, Debug)]
pub(crate) struct DocDerived {
    /// The document it is for: it holds for another version with the same components and prefixes.
    document: Arc<Document>,
    /// The revision it was built or carried along for.
    revision: Revision,
    /// The figures.
    pub(crate) figures: DocFigures,
    /// The order of the general class axioms.
    pub(crate) gcas: GcaOrder,
    /// The usages of the prefixes.
    pub(crate) prefixes: PrefixUsages,
    /// The order of the general class axioms in the source text (Turtle, RDF/XML); `None` without one, or until a
    /// view asks for it again.
    pub(crate) text: Option<GcaTextOrder>,
}

impl DocDerived {
    fn build(snapshot: &Snapshot, sources: &Sources, doc: DocId) -> Option<DocDerived> {
        let document = snapshot.document(doc)?;
        Some(DocDerived {
            document: Arc::clone(document),
            revision: snapshot.revision(),
            figures: DocFigures::build(snapshot, doc),
            gcas: GcaOrder::build(snapshot, doc),
            prefixes: PrefixUsages::build(snapshot, doc),
            text: sources
                .get(doc)
                .and_then(|source| GcaTextOrder::build(document, source)),
        })
    }

    /// Whether the state holds for `document`.
    fn fits(&self, document: &Document) -> bool {
        self.document.store().same_components(document.store())
            && self.document.prefixes() == document.prefixes()
    }

    /// Whether the order in the text holds for the source text of `doc` in `sources` (also when there is none to
    /// keep).
    fn text_fits(&self, sources: &Sources, doc: DocId) -> bool {
        let source = sources.get(doc).filter(|s| syntax::reorder_text(s).is_ok());
        match (&self.text, source) {
            (Some(text), Some(source)) => text.fits(source),
            (None, None) => true,
            _ => false,
        }
    }

    /// Carries the order in the text from `old` to `new`, the source texts of the document before and after
    /// `change`; without the order of `old`, it is built again when a view asks.
    fn follow_text(
        &mut self,
        change: &ChangeSet,
        doc: DocId,
        old: Option<&Arc<SourceText>>,
        new: Option<&Arc<SourceText>>,
    ) {
        let new = new.filter(|s| syntax::reorder_text(s).is_ok());
        let Some(mut text) = self.text.take() else {
            return;
        };
        let mine: Vec<AxiomKey> = change
            .added
            .iter()
            .chain(&change.removed)
            .chain(&change.replaced)
            .filter(|id| id.doc == doc)
            .map(|id| id.key)
            .collect();
        self.text = match (old, new) {
            (_, None) => None,
            (_, Some(new)) if text.fits(new) && mine.is_empty() => Some(text),
            (Some(old), Some(new)) if text.fits(old) => {
                text.follow(&self.document, old, new, mine);
                Some(text)
            }
            _ => None,
        };
    }
}

/// How a change came about, for [`DerivedCache::follow`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Follow {
    /// A command, undo or redo, input: the state is carried along.
    Carry,
    /// Loading, reloading, a diff, a merge: the documents it changed are built anew when a view asks.
    Rebuild,
}

/// The derived state of the documents views asked for, of the latest revision, next to the entity index.
#[derive(Default)]
pub(crate) struct DerivedCache {
    docs: Mutex<HashMap<DocId, Arc<DocDerived>>>,
}

impl DerivedCache {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<DocId, Arc<DocDerived>>> {
        self.docs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The state of `doc` in `snapshot` with the source texts `sources` of the same revision: the one carried along if
    /// it fits, else built now (outside the lock, so the writer does not wait for it) and kept. A state that fits but
    /// has no order in the text for this text gets one.
    pub(crate) fn get(
        &self,
        snapshot: &Snapshot,
        sources: &Sources,
        doc: DocId,
    ) -> Option<Arc<DocDerived>> {
        let document = snapshot.document(doc)?;
        let found = self
            .lock()
            .get(&doc)
            .filter(|found| found.fits(document))
            .cloned();
        if let Some(found) = &found
            && found.text_fits(sources, doc)
        {
            return Some(Arc::clone(found));
        }
        let built = Arc::new(match found {
            Some(found) => {
                let mut state = (*found).clone();
                state.text = sources
                    .get(doc)
                    .and_then(|source| GcaTextOrder::build(document, source));
                state
            }
            None => DocDerived::build(snapshot, sources, doc)?,
        });
        let mut docs = self.lock();
        // A newer revision may have been carried along meanwhile; this one is kept only if there is none.
        let keep = docs
            .get(&doc)
            .is_none_or(|old| old.revision <= snapshot.revision());
        if keep {
            docs.insert(doc, Arc::clone(&built));
        }
        Some(built)
    }

    /// The writer turned `old` into `new` with `change` (on the writer thread, before the event); `old_sources` and
    /// `new_sources` are the source texts of the two revisions.
    pub(crate) fn follow(
        &self,
        change: &ChangeSet,
        (old, old_sources): (&Snapshot, &Sources),
        (new, new_sources): (&Snapshot, &Sources),
        how: Follow,
    ) {
        let mut docs = self.lock();
        docs.retain(|doc, derived| {
            let Some(document) = new.document(*doc) else {
                return false;
            };
            if derived.fits(document) {
                let state = Arc::make_mut(derived);
                state.document = Arc::clone(document);
                state.revision = new.revision();
                if how == Follow::Carry {
                    state.follow_text(change, *doc, old_sources.get(*doc), new_sources.get(*doc));
                } else {
                    state.text = None;
                }
                return true;
            }
            let carry = how == Follow::Carry
                && old
                    .document(*doc)
                    .is_some_and(|before| derived.fits(before));
            if !carry {
                return false;
            }
            let state = Arc::make_mut(derived);
            state.figures.apply(change, old, new, *doc);
            state.gcas.apply(change, old, new, *doc);
            state.prefixes.apply(change, old, new, *doc);
            state.document = Arc::clone(document);
            state.revision = new.revision();
            state.follow_text(change, *doc, old_sources.get(*doc), new_sources.get(*doc));
            true
        });
    }

    /// Forgets everything (closing, reloading a project).
    pub(crate) fn clear(&self) {
        self.lock().clear();
    }
}

#[cfg(test)]
mod tests {
    use camino::Utf8PathBuf;
    use commands::{Command, Transaction, Writer};
    use model::{Editable, Format, LoadOptions};
    use proptest::prelude::*;
    use syntax::SyntaxLanguage;

    use super::*;

    impl DerivedCache {
        /// The state of `doc` carried along, if it fits `snapshot`, without building it.
        fn carried(&self, snapshot: &Snapshot, doc: DocId) -> Option<Arc<DocDerived>> {
            let document = snapshot.document(doc)?;
            self.lock()
                .get(&doc)
                .filter(|found| found.fits(document))
                .cloned()
        }
    }

    /// One step of a random run, with indexes into the components of the document and the pool.
    #[derive(Clone, Debug)]
    enum Step {
        Add(usize),
        Remove(usize),
        Replace(usize, usize),
        /// Sets the nth prefix name to the mth namespace.
        SetPrefix(usize, usize),
        /// Removes the nth prefix name.
        RemovePrefix(usize),
        /// Moves the nth general class axiom in the text before the mth.
        Move(usize, usize),
        Undo,
        Redo,
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            3 => any::<usize>().prop_map(Step::Add),
            3 => any::<usize>().prop_map(Step::Remove),
            2 => (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Step::Replace(a, b)),
            2 => (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Step::SetPrefix(a, b)),
            1 => any::<usize>().prop_map(Step::RemovePrefix),
            2 => (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Step::Move(a, b)),
            2 => Just(Step::Undo),
            1 => Just(Step::Redo),
        ]
    }

    /// The writer with `file` of the corpus loaded with its source text.
    fn loaded(file: &str) -> (Writer, DocId) {
        let text = std::fs::read_to_string(testkit::corpus_dir().join(file))
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        let (parsed, source) = syntax::read_tolerant(SyntaxLanguage::Turtle, text, &[])
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        let mut writer = Writer::new();
        let doc = writer.add_document_with_source(file.into(), Editable::default(), parsed, source);
        (writer, doc)
    }

    /// Components for the run over the classes of `document`: puns, an entity declared twice, general class axioms
    /// of both kinds, and an axiom with a new IRI.
    fn pool(document: &Document) -> Vec<Arc<Comp>> {
        let mut classes: Vec<String> = document
            .store()
            .declared_iris()
            .filter(|(kind, _)| *kind == EntityKind::Class)
            .map(|(_, iri)| format!("<{iri}>"))
            .collect();
        classes.sort();
        let c = |i: usize| classes[i % classes.len()].clone();
        let (a, b, d, e) = (c(0), c(1), c(2), c(3));
        let text = format!(
            "Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<urn:pool>
Declaration(NamedIndividual({a}))
Declaration(ObjectProperty({b}))
Declaration(Annotation(rdfs:comment \"twice\") Class({a}))
Declaration(Class(<urn:pool#New>))
SubClassOf(ObjectIntersectionOf({a} {b}) {d})
SubClassOf(ObjectUnionOf({d} {e}) {a})
EquivalentClasses(ObjectIntersectionOf({b} {d}) ObjectUnionOf({a} {e}))
SubClassOf({a} {b})
SubClassOf(<urn:pool#New> {e})
AnnotationAssertion(rdfs:label {e} \"label\")
)"
        );
        let options = LoadOptions {
            format: Some(Format::Functional),
            ..LoadOptions::default()
        };
        model::load(text.as_bytes(), &options)
            .unwrap_or_else(|e| panic!("{e}"))
            .components
            .into_iter()
            .filter(|comp| !matches!(comp.component, model::Component::OntologyID(_)))
            .collect()
    }

    /// Namespaces for `SetPrefix`: those of IRIs the document has, so the texts of axioms change.
    fn namespaces(document: &Document) -> Vec<String> {
        let mut out: Vec<String> = document
            .store()
            .iris()
            .filter_map(|iri| {
                let text: &str = iri.as_ref();
                let at = text.rfind(['#', '/'])?;
                Some(text[..=at].to_owned())
            })
            .collect();
        out.sort();
        out.dedup();
        out.push("urn:pool#".to_owned());
        out
    }

    /// Runs `steps` on `file`, carrying the derived state along, and compares it with the state built anew after
    /// each step with `same`.
    fn run(file: &str, steps: &[Step], same: impl Fn(&DocDerived, &DocDerived, &Sources)) {
        let (mut writer, doc) = loaded(file);
        let cache = DerivedCache::default();
        let (first, first_sources) = writer.snapshots().latest_with_sources();
        cache.get(&first, &first_sources, doc);
        let document = first.document(doc).unwrap_or_else(|| panic!("document"));
        let pool = pool(document);
        let namespaces = namespaces(document);
        // A new name, the default prefix, built-in ones and those the document declares.
        let mut names: Vec<String> = ["zz", "", "owl", "rdfs"].map(str::to_owned).to_vec();
        names.extend(document.prefixes().iter().map(|(name, _)| name.to_owned()));
        names.sort();
        names.dedup();
        for step in steps {
            let (before, before_sources) = writer.snapshots().latest_with_sources();
            let store = before.document(doc).map(|d| d.store().clone());
            let gcas: Vec<syntax::TextItem> = match (before.document(doc), before_sources.get(doc))
            {
                (Some(document), Some(source)) => {
                    syntax::group_items(document, source, syntax::TextGroup::GeneralClassAxioms)
                }
                _ => Vec::new(),
            };
            let nth = |n: usize| {
                let store = store.as_ref()?;
                let len = store.len();
                (len > 0).then(|| {
                    store
                        .iter()
                        .nth(n % len)
                        .map(|(key, _)| AxiomId { doc, key })
                })?
            };
            let command = match step {
                Step::Add(p) => Some(Command::AddComponent {
                    doc,
                    component: Arc::clone(&pool[p % pool.len()]),
                }),
                Step::Remove(n) => nth(*n).map(|id| Command::RemoveComponent { id }),
                Step::Replace(n, p) => nth(*n).map(|id| Command::ReplaceComponent {
                    id,
                    component: Arc::clone(&pool[p % pool.len()]),
                }),
                Step::SetPrefix(n, m) => Some(Command::SetPrefix {
                    doc,
                    prefix: names[n % names.len()].clone(),
                    namespace: namespaces[m % namespaces.len()].clone(),
                }),
                Step::RemovePrefix(n) => Some(Command::RemovePrefix {
                    doc,
                    prefix: names[n % names.len()].clone(),
                }),
                Step::Move(a, b) if !gcas.is_empty() => Some(Command::MoveInText {
                    doc,
                    item: gcas[a % gcas.len()].clone(),
                    before: (b % (gcas.len() + 1) < gcas.len())
                        .then(|| gcas[b % (gcas.len() + 1)].clone()),
                }),
                Step::Move(..) | Step::Undo | Step::Redo => None,
            };
            let applied = match (step, command) {
                (Step::Undo, _) => writer.undo().ok().flatten(),
                (Step::Redo, _) => writer.redo().ok().flatten(),
                (_, Some(command)) => writer
                    .apply(Transaction {
                        label: format!("{step:?}").into(),
                        commands: vec![command],
                        expected: writer.revision(),
                    })
                    .ok(),
                (_, None) => None,
            };
            let (after, after_sources) = writer.snapshots().latest_with_sources();
            if let Some(applied) = applied
                && !applied.changed.is_empty()
            {
                cache.follow(
                    &applied.changed,
                    (&before, &before_sources),
                    (&after, &after_sources),
                    Follow::Carry,
                );
            }
            let carried = cache
                .carried(&after, doc)
                .unwrap_or_else(|| panic!("carried along after {step:?}"));
            let built = DocDerived::build(&after, &after_sources, doc)
                .unwrap_or_else(|| panic!("document"));
            same(&carried, &built, &after_sources);
        }
    }

    fn same_figures(carried: &DocDerived, built: &DocDerived, _: &Sources) {
        assert_eq!(carried.figures, built.figures);
        assert_eq!(carried.figures.counts(), built.figures.counts());
        let document = &built.document;
        assert_eq!(
            carried.figures.counts(),
            crate::stats::counts(&[document]),
            "as counted anew by `stats::counts`"
        );
        assert_eq!(carried.prefixes, built.prefixes, "usages of the prefixes");
    }

    fn same_order(carried: &DocDerived, built: &DocDerived, sources: &Sources) {
        assert_eq!(
            carried.gcas.ids().collect::<Vec<_>>(),
            built.gcas.ids().collect::<Vec<_>>()
        );
        assert_eq!(carried.gcas, built.gcas);
        // The order in the text, carried along.
        let doc = built.document.id();
        let source = sources.get(doc).unwrap_or_else(|| panic!("source text"));
        let built_text = built
            .text
            .as_ref()
            .unwrap_or_else(|| panic!("order in the text"));
        let carried_text = carried
            .text
            .as_ref()
            .unwrap_or_else(|| panic!("carried along"));
        assert!(carried_text.fits(source), "for the text of this revision");
        assert_eq!(carried_text, built_text);
        // As the ontology view sorted before.
        let mut sorted: Vec<AxiomId> = built.gcas.ids().collect();
        sorted.sort_by_cached_key(|id| {
            syntax::position(source, id.key).unwrap_or((usize::MAX, usize::MAX))
        });
        assert_eq!(built_text.ids(doc, &built.gcas), sorted);
    }

    /// Axioms the text does not place come once, after the others, in the order of their text.
    #[test]
    fn unplaced_general_class_axioms_come_last_once() {
        let text = "@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix : <http://e/> .
<http://e/o> a owl:Ontology .
:p a owl:ObjectProperty .
:A a owl:Class .
:B a owl:Class .
:C a owl:Class .
[ a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :C ] rdfs:subClassOf :A .
[ a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :B ] rdfs:subClassOf :A .
[ a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :A ] rdfs:subClassOf :B .
";
        let (parsed, source) = syntax::read_tolerant(SyntaxLanguage::Turtle, text.to_owned(), &[])
            .unwrap_or_else(|e| panic!("{e}"));
        let mut writer = Writer::new();
        let doc =
            writer.add_document_with_source("o.ttl".into(), Editable::default(), parsed, source);
        let (snapshot, sources) = writer.snapshots().latest_with_sources();
        let built =
            DocDerived::build(&snapshot, &sources, doc).unwrap_or_else(|| panic!("document"));
        let mut order = built.text.unwrap_or_else(|| panic!("order in the text"));
        let placed = order.ids(doc, &built.gcas);
        let by_text: Vec<AxiomId> = built.gcas.ids().collect();
        assert_eq!(placed.len(), 3);
        assert_ne!(placed, by_text);
        for id in &placed[..2] {
            let at = order
                .places
                .remove(&id.key)
                .unwrap_or_else(|| panic!("a place"));
            order.order.remove(&(at, id.key));
        }
        let mut expected = vec![placed[2]];
        expected.extend(by_text.into_iter().filter(|id| *id != placed[2]));
        assert_eq!(order.ids(doc, &built.gcas), expected);
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// The figures and the usages of the prefixes carried along over random commands,
        /// undo and redo equal those built anew, puns and entities declared twice included.
        #[test]
        fn figures_follow_commands_acme(steps in proptest::collection::vec(step(), 1..24)) {
            run("acme-mfg/ontologies/mfg.ttl", &steps, same_figures);
        }

        #[test]
        fn figures_follow_commands_pizza(steps in proptest::collection::vec(step(), 1..24)) {
            run("pizza/pizza.ttl", &steps, same_figures);
        }

        /// The order of the general class axioms carried along equals the one built anew;
        /// so does their order in the text, also after moves in the text.
        #[test]
        fn gca_order_follows_commands_acme(steps in proptest::collection::vec(step(), 1..24)) {
            run("acme-mfg/ontologies/mfg.ttl", &steps, same_order);
        }

        #[test]
        fn gca_order_follows_commands_pizza(steps in proptest::collection::vec(step(), 1..24)) {
            run("pizza/pizza.ttl", &steps, same_order);
        }
    }

    /// The figures of a document with a pun and an entity declared twice: each kind of the pun counts it, the entity
    /// declared twice counts once, and goes only with its last declaration.
    #[test]
    fn figures_count_puns_and_entities_declared_twice() {
        let mut writer = Writer::new();
        let options = LoadOptions {
            format: Some(Format::Functional),
            ..LoadOptions::default()
        };
        let parsed = model::load(
            b"Prefix(:=<http://e/>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<http://e/o>
Declaration(Class(:A))
Declaration(Annotation(rdfs:comment \"again\") Class(:A))
Declaration(NamedIndividual(:A))
)",
            &options,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let doc = writer.add_document(Utf8PathBuf::from("o.ofn"), Editable::default(), parsed);
        let cache = DerivedCache::default();
        let (snapshot, sources) = writer.snapshots().latest_with_sources();
        let derived = cache
            .get(&snapshot, &sources, doc)
            .unwrap_or_else(|| panic!("derived"));
        assert_eq!(derived.figures.entities(EntityKind::Class), 1);
        assert_eq!(derived.figures.entities(EntityKind::NamedIndividual), 1);
        let store = snapshot
            .document(doc)
            .map(|d| d.store().clone())
            .unwrap_or_default();
        let classes: Vec<AxiomId> = store
            .by_kind(ComponentKind::DeclareClass)
            .map(|key| AxiomId { doc, key })
            .collect();
        assert_eq!(classes.len(), 2);
        for (n, id) in classes.into_iter().enumerate() {
            let before = writer.snapshots().latest_with_sources();
            let applied = writer
                .apply(Transaction {
                    label: "Remove".into(),
                    commands: vec![Command::RemoveComponent { id }],
                    expected: writer.revision(),
                })
                .unwrap_or_else(|e| panic!("{e}"));
            let after = writer.snapshots().latest_with_sources();
            cache.follow(
                &applied.changed,
                (&before.0, &before.1),
                (&after.0, &after.1),
                Follow::Carry,
            );
            let after = after.0;
            let derived = cache
                .carried(&after, doc)
                .unwrap_or_else(|| panic!("carried"));
            assert_eq!(derived.figures.entities(EntityKind::Class), 1 - n);
            assert_eq!(derived.figures.entities(EntityKind::NamedIndividual), 1);
        }
    }
}
