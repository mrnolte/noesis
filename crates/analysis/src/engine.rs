//! The findings of a workspace, kept up to date from the changes.
//!
//! Each finding belongs to one scope: an IRI, a document, a component, a label or a cycle. An update collects the
//! scopes a change touches (the IRIs of the changed components, their documents, the components themselves, the
//! labels they give or take) and computes only those again. What is counted per document (its IRIs, those of each
//! import, names per convention) follows the same IRIs: what an IRI contributes before and after the change.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use model::facts;
use model::{AxiomId, Comp, DocId, Iri, Snapshot};

use crate::context::Context;
use crate::finding::{Finding, FindingId};
use crate::index::{Index, LabelKey, label_keys, name_key};
use crate::{names, rules};

/// A change between two snapshots, as `api` builds it from a `ChangeSet`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Delta {
    /// Components of the old snapshot that are gone or replaced (for a removed document: all of its components).
    pub removed: Vec<AxiomId>,
    /// Components of the new snapshot that are new or replace others (for a new document: all of its components).
    pub added: Vec<AxiomId>,
    /// Documents whose prefixes changed.
    pub prefixes: BTreeSet<DocId>,
}

impl Delta {
    /// The delta that adds every component of `snapshot`: a build from nothing.
    pub fn everything(snapshot: &Snapshot) -> Delta {
        Delta {
            removed: Vec::new(),
            added: snapshot
                .documents()
                .flat_map(|doc| {
                    let id = doc.id();
                    doc.store()
                        .iter()
                        .map(move |(key, _)| AxiomId { doc: id, key })
                })
                .collect(),
            prefixes: snapshot.documents().map(|d| d.id()).collect(),
        }
    }
}

/// `found` as held: a list of its own, since collecting in place would keep the larger buffer of the findings.
fn shared(found: Vec<Finding>) -> Vec<Arc<Finding>> {
    let mut out = Vec::with_capacity(found.len());
    out.extend(found.into_iter().map(Arc::new));
    out
}

/// What an update changed, by finding id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// New findings.
    pub added: Vec<FindingId>,
    /// Findings that are gone.
    pub removed: Vec<FindingId>,
    /// Findings with the same id and new content (places, data).
    pub changed: Vec<FindingId>,
}

impl Changes {
    /// Whether nothing changed.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }
}

/// Entities and documents of open tabs, which the build checks first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Entities: their own findings and those of the components that mention them.
    pub iris: HashSet<Iri>,
    /// Documents: their own findings (header, prefixes, imports).
    pub docs: BTreeSet<DocId>,
    /// Single components.
    pub comps: HashSet<AxiomId>,
}

impl Wanted {
    fn wants(&self, scope: &Scope) -> bool {
        match scope {
            Scope::Iri(iri) | Scope::Subject(iri) => self.iris.contains(iri),
            Scope::Doc(doc) => self.docs.contains(doc),
            Scope::Comp(id) => self.comps.contains(id),
            Scope::Label(_) | Scope::Cycle(_) => false,
        }
    }
}

/// The phase of a long build, for its progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Indexing the components: what they say, what they touch.
    Index,
    /// Running the rules over the scopes.
    Check,
}

/// What a change touches, gathered before the index follows it.
#[derive(Default)]
struct Touched {
    /// The removed components that existed.
    removed: Vec<AxiomId>,
    /// The added components that exist.
    added: Vec<AxiomId>,
    iris: HashSet<Iri>,
    docs: BTreeSet<DocId>,
    comps: BTreeSet<AxiomId>,
    labels: BTreeSet<LabelKey>,
    /// Subjects of annotation assertions.
    subjects: BTreeSet<Iri>,
    /// An ontology header changed: the namespace owners are computed again.
    rebuild_owners: bool,
    /// A sub-property of an annotation property changed: which properties hold text may differ.
    text_properties_changed: bool,
    /// Kinds of entities declared or undeclared in a project document.
    declared_kinds: BTreeSet<model::EntityKind>,
    /// Classes whose named superclasses, or the axioms that state them, changed.
    edges: BTreeSet<Iri>,
}

/// What a change of the context touches besides the components of the affected documents.
#[derive(Default)]
struct ContextChange {
    /// The project documents before the change.
    project: BTreeSet<DocId>,
    /// Properties with a domain or range in a document that some project document now sees, or no longer sees.
    properties: HashSet<Iri>,
}

/// The progress of indexing a change, told per component and weighted by the relative cost of the steps (facts 1,
/// what they touch 3, the index 2).
struct IndexProgress {
    done: usize,
    total: usize,
    step: usize,
    next: usize,
}

impl IndexProgress {
    fn new(delta: &Delta) -> IndexProgress {
        let total = 6 * (delta.removed.len() + delta.added.len());
        IndexProgress {
            done: 0,
            total,
            step: (total / 200).max(1),
            next: 0,
        }
    }

    /// Counts `weight` more units, telling the progress now and then; whether `hooks` stops the work.
    fn tick(&mut self, hooks: &mut Hooks<'_>, weight: usize) -> bool {
        let stop = if self.done >= self.next {
            self.next = self.done + self.step;
            (hooks.progress)(Phase::Index, self.done, self.total);
            (hooks.stop)()
        } else {
            false
        };
        self.done += weight;
        stop
    }

    fn finish(&self, hooks: &mut Hooks<'_>) {
        (hooks.progress)(Phase::Index, self.total, self.total);
    }
}

/// What a long build tells and is told: how far it is, what to check first, and a call with the findings of what was
/// checked first, before the rest.
pub struct Hooks<'a> {
    /// Called with the phase, the units of it done and the units there are.
    pub progress: &'a mut dyn FnMut(Phase, usize, usize),
    /// What to check first: called at the start and again from time to time during the check; `Some` when it changed
    /// since the last call (a tab was opened), `None` when not. What is newly wanted and not yet checked goes first,
    /// and its findings are told right after.
    pub wanted: &'a mut dyn FnMut() -> Option<Wanted>,
    /// Called once the wanted scopes are done, and again from time to time, with the findings so far; returns how long
    /// to wait before the next call.
    pub early: &'a mut dyn FnMut(&Analysis) -> std::time::Duration,
    /// Asked whenever the progress is told; `true` ends the build there (the project was closed). The analysis is
    /// incomplete then and must be dropped.
    pub stop: &'a mut dyn FnMut() -> bool,
}

/// Whether `finding` reads declarations of the project beyond its scope, of one of the entity kinds `kinds`: an
/// undeclared entity suggests declared ones of its kind with a similar name. A change of such a declaration computes
/// its scope again.
fn depends_on_declarations(finding: &Finding, kinds: &BTreeSet<model::EntityKind>) -> bool {
    match &finding.kind {
        crate::FindingKind::Undeclared { kind, .. } => kinds.contains(kind),
        _ => false,
    }
}

/// The scope a finding is computed in.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Scope {
    Iri(Iri),
    Doc(DocId),
    Comp(AxiomId),
    Label(LabelKey),
    Subject(Iri),
    Cycle(Vec<Iri>),
}

/// Counters of a project document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DocCounts {
    /// The IRIs of the document, in order: those below a prefix are neighbors.
    pub iris: BTreeSet<Iri>,
    /// Distinct IRIs of the document declared in the closure of each import (by imported IRI).
    pub imports: HashMap<String, u32>,
    /// Entities declared in the document by naming convention (P22).
    pub conventions: BTreeMap<&'static str, BTreeSet<Iri>>,
}

impl DocCounts {
    /// Whether an IRI of the document starts with `namespace`, wherever that ends (`…/obo/GO_`, `urn:example:`).
    pub fn uses_namespace(&self, namespace: &str) -> bool {
        self.iris
            .range(model::iri(namespace)..)
            .next()
            .is_some_and(|iri| iri.starts_with(namespace))
    }
}

/// What one IRI contributes to the counters of one document.
#[derive(Default, PartialEq, Eq)]
struct Contribution {
    present: bool,
    imports: Vec<String>,
    convention: Option<&'static str>,
}

/// The findings of a workspace.
#[derive(Debug, Default)]
pub struct Analysis {
    context: Context,
    pub(crate) closures: HashMap<DocId, Vec<DocId>>,
    pub(crate) index: Index,
    pub(crate) counts: HashMap<DocId, DocCounts>,
    /// Namespaces of the ontologies by their IRI (`<iri>#`, `<iri>/`), for P40.
    pub(crate) owners: HashMap<String, DocId>,
    /// Shared: holders of a finding need no copy of it.
    findings: HashMap<Scope, Vec<Arc<Finding>>>,
    ids: HashMap<FindingId, Scope>,
    /// The cycle found from each class that is on one.
    cycle_of: HashMap<Iri, Vec<Iri>>,
    /// The cycles of `cycle_of` by member.
    cycles: HashMap<Iri, BTreeSet<Vec<Iri>>>,
}

impl Analysis {
    /// The findings of `snapshot` in `context`, built from nothing.
    pub fn new(context: Context, snapshot: &Snapshot) -> Analysis {
        Analysis::with_progress(
            context,
            snapshot,
            &mut Hooks {
                progress: &mut |_, _, _| {},
                wanted: &mut || None,
                early: &mut |_| std::time::Duration::MAX,
                stop: &mut || false,
            },
        )
    }

    /// Like [`Analysis::new`], telling `progress` how many of the scopes to check are done (`done`, `total`) as it goes.
    pub fn with_progress(context: Context, snapshot: &Snapshot, hooks: &mut Hooks<'_>) -> Analysis {
        let mut analysis = Analysis {
            index: Index {
                label_properties: context.labels.clone(),
                ..Index::default()
            },
            context,
            ..Analysis::default()
        };
        analysis.closures = analysis
            .context
            .imports
            .keys()
            .chain(&analysis.context.project)
            .map(|doc| (*doc, analysis.context.closure(*doc)))
            .collect();
        analysis.update_with(
            &Snapshot::default(),
            snapshot,
            &Delta::everything(snapshot),
            hooks,
        );
        analysis
    }

    /// The context.
    pub fn context(&self) -> &Context {
        &self.context
    }

    /// Reconciles a reload or import/settings change. Unchanged documents retain their index
    /// entries; only changed components and documents whose checking context changed are revisited.
    pub fn reconcile(&mut self, context: Context, old: &Snapshot, new: &Snapshot) -> Changes {
        self.reconcile_with(
            context,
            old,
            new,
            &mut Hooks {
                progress: &mut |_, _, _| {},
                wanted: &mut || None,
                early: &mut |_| std::time::Duration::MAX,
                stop: &mut || false,
            },
        )
    }

    /// Like [`Analysis::reconcile`], telling `progress` how many of the scopes to check are done as it goes.
    pub fn reconcile_with(
        &mut self,
        context: Context,
        old: &Snapshot,
        new: &Snapshot,
        hooks: &mut Hooks<'_>,
    ) -> Changes {
        if self.context.labels != context.labels {
            // Which properties give labels decides the index entries of every annotation: built anew.
            let before: BTreeSet<FindingId> = self.ids.keys().cloned().collect();
            *self = Analysis::with_progress(context, new, hooks);
            let after: BTreeSet<FindingId> = self.ids.keys().cloned().collect();
            return Changes {
                added: after.difference(&before).cloned().collect(),
                removed: before.difference(&after).cloned().collect(),
                changed: after.intersection(&before).cloned().collect(),
            };
        }
        let docs: BTreeSet<_> = old
            .documents()
            .chain(new.documents())
            .map(|d| d.id())
            .collect();
        let closures: HashMap<DocId, Vec<DocId>> = docs
            .iter()
            .map(|doc| (*doc, context.closure(*doc)))
            .collect();
        let same_closure = |doc: &DocId| self.closure(*doc) == closure_in(&closures, *doc);
        let affected: BTreeSet<_> = docs
            .iter()
            .copied()
            .filter(|doc| {
                self.context.project.contains(doc) != context.project.contains(doc)
                    || self.context.imports.get(doc) != context.imports.get(doc)
                    || !same_closure(doc)
                    // The same documents may be reached through another import.
                    || context
                        .imports
                        .get(doc)
                        .into_iter()
                        .flatten()
                        .filter_map(|import| import.doc)
                        .any(|target| !same_closure(&target))
                    || ((self.context.languages != context.languages
                        || self.context.unused_empty_prefix != context.unused_empty_prefix)
                        && (self.context.project.contains(doc) || context.project.contains(doc)))
            })
            .collect();
        // Documents a project document sees now and did not, or the other way round.
        let mut sight_changed: HashSet<DocId> = HashSet::new();
        for doc in &affected {
            let seen = |project: &BTreeSet<DocId>, closure: Vec<DocId>| -> HashSet<DocId> {
                if project.contains(doc) {
                    closure.into_iter().collect()
                } else {
                    HashSet::new()
                }
            };
            let before = seen(&self.context.project, self.closure(*doc));
            let after = seen(&context.project, closure_in(&closures, *doc));
            sight_changed.extend(before.symmetric_difference(&after));
        }
        let properties = self
            .index
            .properties
            .iter()
            .filter(|(_, property)| {
                property
                    .domains
                    .keys()
                    .chain(property.ranges.keys())
                    .any(|id| sight_changed.contains(&id.doc))
            })
            .map(|(iri, _)| iri.clone())
            .collect();
        let former = std::mem::replace(&mut self.context, context);
        self.closures = closures;
        // The old counters under the new import context, before following the actual model delta.
        for doc in &affected {
            self.counts.remove(doc);
            if self.context.project.contains(doc)
                && let Some(document) = old.document(*doc)
            {
                for iri in document.store().iris() {
                    let contribution = self.contribution(old, *doc, iri);
                    self.count(*doc, iri, &contribution, true);
                }
            }
        }
        let mut delta = Delta::default();
        for doc in docs {
            let before = old.document(doc);
            let after = new.document(doc);
            if !affected.contains(&doc)
                && before
                    .zip(after)
                    .is_some_and(|(a, b)| std::sync::Arc::ptr_eq(a, b))
            {
                continue;
            }
            delta.prefixes.insert(doc);
            if let Some(before) = before {
                for (key, comp) in before.store().iter() {
                    if affected.contains(&doc)
                        || after.and_then(|d| d.store().get(key)) != Some(comp)
                    {
                        delta.removed.push(AxiomId { doc, key });
                    }
                }
            }
            if let Some(after) = after {
                for (key, comp) in after.store().iter() {
                    if affected.contains(&doc)
                        || before.and_then(|d| d.store().get(key)) != Some(comp)
                    {
                        delta.added.push(AxiomId { doc, key });
                    }
                }
            }
        }
        let change = ContextChange {
            project: former.project,
            properties,
        };
        self.follow(old, new, &delta, change, hooks)
    }

    /// Calls `part` with the name of each part of the findings and a function that copies the part, to measure its
    /// memory: what the copy allocates is about what the data of the part holds besides the IRIs it shares. Only
    /// the parts named here are measured; a new field needs its line.
    #[doc(hidden)]
    pub fn parts(&self, part: &mut crate::PartProbe<'_>) {
        fn copy<K: Clone + Eq + std::hash::Hash + 'static, V: Clone + 'static>(
            map: &HashMap<K, V>,
        ) -> Box<dyn std::any::Any> {
            Box::new(
                map.iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect::<HashMap<K, V>>(),
            )
        }
        part("closures", &|| copy(&self.closures));
        part("counts", &|| copy(&self.counts));
        part("owners", &|| copy(&self.owners));
        // The findings themselves, not only the shared handles.
        part("findings", &|| {
            Box::new(
                self.findings
                    .values()
                    .map(|found| found.iter().map(|f| Finding::clone(f)).collect::<Vec<_>>())
                    .collect::<Vec<_>>(),
            )
        });
        part("finding ids", &|| copy(&self.ids));
        part("cycle of", &|| copy(&self.cycle_of));
        part("cycles", &|| copy(&self.cycles));
        let index = &self.index;
        part("index: namespaces", &|| copy(&index.namespaces));
        part("index: supers", &|| copy(&index.supers));
        part("index: equivalent", &|| copy(&index.equivalent));
        part("index: properties", &|| copy(&index.properties));
        part("index: annotations", &|| copy(&index.annotations));
        part("index: logical", &|| copy(&index.logical));
        part("index: labels", &|| copy(&index.labels));
        part("index: domain of", &|| copy(&index.domain_of));
        part("index: sub annotation", &|| copy(&index.sub_annotation));
    }

    /// All findings, in no particular order.
    pub fn findings(&self) -> impl Iterator<Item = &Arc<Finding>> {
        self.findings.values().flatten()
    }

    /// The finding `id`.
    pub fn finding(&self, id: FindingId) -> Option<&Arc<Finding>> {
        let scope = self.ids.get(&id)?;
        self.findings.get(scope)?.iter().find(|f| f.id() == id)
    }

    /// Follows the change `delta` from `old` to `new`.
    pub fn update(&mut self, old: &Snapshot, new: &Snapshot, delta: &Delta) -> Changes {
        self.update_with(
            old,
            new,
            delta,
            &mut Hooks {
                progress: &mut |_, _, _| {},
                wanted: &mut || None,
                early: &mut |_| std::time::Duration::MAX,
                stop: &mut || false,
            },
        )
    }

    /// Like [`Analysis::update`], telling `progress` how many of the scopes to check are done as it goes.
    pub fn update_with(
        &mut self,
        old: &Snapshot,
        new: &Snapshot,
        delta: &Delta,
        hooks: &mut Hooks<'_>,
    ) -> Changes {
        self.follow(old, new, delta, ContextChange::default(), hooks)
    }

    /// Follows `delta` and `change`. The steps: what they touch, the index and counters after it, the scopes to
    /// check again, and checking them.
    fn follow(
        &mut self,
        old: &Snapshot,
        new: &Snapshot,
        delta: &Delta,
        change: ContextChange,
        hooks: &mut Hooks<'_>,
    ) -> Changes {
        let mut progress = IndexProgress::new(delta);
        let Some(mut touched) =
            self.touched(old, new, delta, &change.project, hooks, &mut progress)
        else {
            return Changes::default();
        };
        touched.iris.extend(change.properties);
        if !self.recount(old, new, &mut touched, hooks, &mut progress) {
            return Changes::default();
        }
        let edges = std::mem::take(&mut touched.edges);
        let scopes = self.scopes(new, touched);
        let Some(mut changes) = self.check(new, scopes, hooks) else {
            return Changes::default();
        };
        self.follow_cycles(&edges, &mut changes);
        normalize(&mut changes);
        changes
    }

    /// What `delta` touches: its components that exist, and the IRIs, documents, labels and subjects they name, with
    /// `former` the project documents before a change of the context; `None` if `hooks` stopped it.
    fn touched(
        &self,
        old: &Snapshot,
        new: &Snapshot,
        delta: &Delta,
        former: &BTreeSet<DocId>,
        hooks: &mut Hooks<'_>,
        progress: &mut IndexProgress,
    ) -> Option<Touched> {
        // Retain component IDs rather than facts: the facts of a large closure take hundreds of MB.
        let mut removed: Vec<AxiomId> = Vec::with_capacity(delta.removed.len());
        for id in &delta.removed {
            if progress.tick(hooks, 1) {
                return None;
            }
            if old.component(*id).is_some() {
                removed.push(*id);
            }
        }
        let mut added: Vec<AxiomId> = Vec::with_capacity(delta.added.len());
        for id in &delta.added {
            if progress.tick(hooks, 1) {
                return None;
            }
            if new.component(*id).is_some() {
                added.push(*id);
            }
        }
        let mut touched = Touched {
            docs: delta.prefixes.clone(),
            ..Touched::default()
        };
        for (snapshot, list) in [(old, &removed), (new, &added)] {
            for id in list.iter() {
                if progress.tick(hooks, 3) {
                    return None;
                }
                let Some(comp) = snapshot.component(*id) else {
                    continue;
                };
                let facts = &facts::facts(comp);
                touched.docs.insert(id.doc);
                touched.comps.insert(*id);
                touched.iris.extend(model::component_iris(comp));
                for (key, _) in label_keys(facts, &self.context.labels) {
                    touched.labels.insert(key);
                }
                match &facts.shape {
                    model::facts::Shape::AnnotationAssertion {
                        subject: Some(subject),
                        ..
                    } => {
                        touched.subjects.insert(subject.clone());
                    }
                    model::facts::Shape::OntologyId { .. } => touched.rebuild_owners = true,
                    model::facts::Shape::Declaration => {
                        if (self.context.project.contains(&id.doc) || former.contains(&id.doc))
                            && let Some((kind, _)) = model::store::declared(&comp.component)
                        {
                            touched.declared_kinds.insert(kind);
                        }
                    }
                    model::facts::Shape::SubClassOf { sub, sup } => {
                        if let (Some(sub), Some(_)) = (&sub.named, &sup.named) {
                            touched.edges.insert(sub.clone());
                        }
                    }
                    model::facts::Shape::SubPropertyOf {
                        kind: model::EntityKind::AnnotationProperty,
                        ..
                    } => touched.text_properties_changed = true,
                    _ => {}
                }
            }
        }
        touched.removed = removed;
        touched.added = added;
        Some(touched)
    }

    /// Follows the touched components in the index, the namespace owners and the counters, and adds to `touched` the
    /// IRIs that depend on them; `false` if `hooks` stopped it.
    fn recount(
        &mut self,
        old: &Snapshot,
        new: &Snapshot,
        touched: &mut Touched,
        hooks: &mut Hooks<'_>,
        progress: &mut IndexProgress,
    ) -> bool {
        let facts_of =
            |snapshot: &Snapshot, id: &AxiomId| snapshot.component(*id).map(facts::facts);
        // Properties whose inverse or equivalent changed are touched too.
        let neighbors = |index: &Index, iris: &HashSet<Iri>| -> Vec<Iri> {
            iris.iter()
                .filter_map(|iri| index.properties.get(iri))
                .flat_map(|p| p.neighbors().cloned())
                .collect()
        };
        let before_neighbors = neighbors(&self.index, &touched.iris);
        let iris_vec: Vec<Iri> = touched.iris.iter().cloned().collect();

        // Counters: what the touched IRIs contribute before the change.
        let project: Vec<DocId> = self.context.project.iter().copied().collect();
        let mut before: Vec<(DocId, Iri, Contribution)> = Vec::new();
        for doc in &project {
            if new.document(*doc).is_none() && old.document(*doc).is_none() {
                continue;
            }
            for iri in &iris_vec {
                before.push((*doc, iri.clone(), self.contribution(old, *doc, iri)));
            }
        }

        // The index.
        for id in &touched.removed {
            if progress.tick(hooks, 2) {
                return false;
            }
            if let Some(facts) = facts_of(old, id) {
                self.index.apply(*id, &facts, false);
            }
        }
        for id in &touched.added {
            if progress.tick(hooks, 2) {
                return false;
            }
            if let Some(facts) = facts_of(new, id) {
                self.index.apply(*id, &facts, true);
            }
        }
        progress.finish(hooks);
        if touched.rebuild_owners || self.owners.is_empty() {
            let owners = owners(new);
            for namespace in self.owners.keys().chain(owners.keys()) {
                if self.owners.get(namespace) != owners.get(namespace)
                    && let Some(members) = self.index.namespaces.get(namespace)
                {
                    touched.iris.extend(members.keys().cloned());
                }
            }
            self.owners = owners;
        }
        // Ontology and version IRIs are compared across the project documents.
        if touched.rebuild_owners {
            touched.docs.extend(self.context.project.iter().copied());
        }

        for (doc, iri, old_contribution) in before {
            let new_contribution = self.contribution(new, doc, &iri);
            if new_contribution != old_contribution {
                touched.docs.insert(doc);
                self.count(doc, &iri, &old_contribution, false);
                self.count(doc, &iri, &new_contribution, true);
            }
        }
        for doc in &project {
            if new.document(*doc).is_none() {
                self.counts.remove(doc);
            }
        }

        touched.iris.extend(before_neighbors);
        // Properties whose domain or range class changed (its equivalences) are touched too.
        let properties: Vec<Iri> = touched
            .iris
            .iter()
            .filter_map(|iri| self.index.domain_of.get(iri))
            .flat_map(|m| m.keys().cloned())
            .collect();
        touched.iris.extend(properties);
        let more = neighbors(&self.index, &touched.iris);
        touched.iris.extend(more);
        true
    }

    /// The label keys of `iri` in `new`, whose index is current: from its label assertions and, if declared, its
    /// local name. Derived, so that they cannot drift from [`Index::labels`]; the keys of removed labels and
    /// declarations come from the removed components.
    fn label_keys_of(&self, new: &Snapshot, iri: &Iri) -> Vec<LabelKey> {
        let mut keys = Vec::new();
        if let Some(annotations) = self.index.annotations.get(iri) {
            for id in annotations.labels.keys() {
                if let Some(comp) = new.component(*id) {
                    keys.extend(
                        label_keys(&facts::facts(comp), &self.context.labels)
                            .into_iter()
                            .filter(|(_, subject)| subject == iri)
                            .map(|(key, _)| key),
                    );
                }
            }
        }
        if new
            .documents()
            .any(|doc| doc.store().declarations(iri).next().is_some())
        {
            keys.extend(name_key(iri));
        }
        keys
    }

    /// The scopes to compute again for `touched`.
    fn scopes(&self, new: &Snapshot, touched: Touched) -> BTreeSet<Scope> {
        let Touched {
            iris,
            docs,
            mut comps,
            mut labels,
            subjects,
            text_properties_changed,
            declared_kinds,
            ..
        } = touched;
        let mut scopes: BTreeSet<Scope> = BTreeSet::new();
        for iri in &iris {
            // Labels depend on the declarations and equivalences of their members.
            labels.extend(self.label_keys_of(new, iri));
            if !names::is_built_in(iri) {
                scopes.insert(Scope::Iri(iri.clone()));
            }
        }
        scopes.extend(docs.into_iter().map(Scope::Doc));
        if text_properties_changed {
            for doc in &self.context.project {
                if let Some(document) = new.document(*doc) {
                    for (key, comp) in document.store().iter() {
                        if is_annotation(comp) {
                            comps.insert(AxiomId { doc: *doc, key });
                        }
                    }
                }
            }
        }
        if !declared_kinds.is_empty() {
            scopes.extend(
                self.findings
                    .iter()
                    .filter(|(_, findings)| {
                        findings
                            .iter()
                            .any(|f| depends_on_declarations(f, &declared_kinds))
                    })
                    .map(|(scope, _)| scope.clone()),
            );
        }
        scopes.extend(comps.into_iter().map(Scope::Comp));
        scopes.extend(labels.into_iter().map(Scope::Label));
        scopes.extend(subjects.into_iter().map(Scope::Subject));
        scopes
    }

    /// Computes the findings of `scopes` again, those `hooks` wants first; `None` if `hooks` stopped it.
    fn check(
        &mut self,
        new: &Snapshot,
        scopes: BTreeSet<Scope>,
        hooks: &mut Hooks<'_>,
    ) -> Option<Changes> {
        let mut changes = Changes::default();
        // Publish findings for visible scopes before checking the rest.
        let mut wanted = (hooks.wanted)().unwrap_or_default();
        let mut scopes: Vec<Scope> = scopes.into_iter().collect();
        scopes.sort_by_key(|scope| !wanted.wants(scope));
        // Where the wanted scopes end: their findings are told there.
        let mut urgent = Some(
            scopes
                .iter()
                .take_while(|scope| wanted.wants(scope))
                .count(),
        );
        let total = scopes.len();
        let step = (total / 200).max(1);
        let mut told = false;
        // `Duration::MAX` is „never“.
        let later = |wait: std::time::Duration| {
            std::time::Instant::now()
                .checked_add(wait)
                .unwrap_or_else(|| {
                    std::time::Instant::now() + std::time::Duration::from_secs(86_400 * 365)
                })
        };
        let mut next = std::time::Instant::now();
        for done in 0..total {
            if done % step == 0 {
                (hooks.progress)(Phase::Check, done, total);
                if (hooks.stop)() {
                    return None;
                }
                // A tab opened meanwhile: what it shows and is not checked yet goes next, and is told right after.
                if let Some(now) = (hooks.wanted)() {
                    wanted = now;
                    let rest = &mut scopes[done..];
                    rest.sort_by_key(|scope| !wanted.wants(scope));
                    urgent =
                        Some(done + rest.iter().take_while(|scope| wanted.wants(scope)).count());
                }
            }
            if urgent == Some(done) {
                urgent = None;
                told = true;
                next = later((hooks.early)(self));
            } else if told && std::time::Instant::now() >= next {
                next = later((hooks.early)(self));
            }
            let scope = scopes[done].clone();
            let found = match &scope {
                Scope::Iri(iri) => rules::entity(self, new, iri),
                Scope::Doc(doc) => rules::document(self, new, *doc),
                Scope::Comp(id) => rules::component(self, new, *id),
                Scope::Label(key) => rules::label(self, new, key),
                Scope::Subject(iri) => rules::subject(self, new, iri),
                Scope::Cycle(members) => rules::cycle_findings(self, members),
            };
            self.replace(scope, found, &mut changes);
        }
        if !told {
            (hooks.early)(self);
        }
        Some(changes)
    }

    /// Holds `found` as the findings of `scope` instead of those so far.
    fn replace(&mut self, scope: Scope, mut found: Vec<Finding>, changes: &mut Changes) {
        found.sort_by(|a, b| a.key.cmp(&b.key));
        let found = shared(found);
        let former = self.findings.remove(&scope).unwrap_or_default();
        self.record(changes, &former, &found);
        for finding in &former {
            if self.ids.get(&finding.id()) == Some(&scope) {
                self.ids.remove(&finding.id());
            }
        }
        for finding in &found {
            self.ids.insert(finding.id(), scope.clone());
        }
        if !found.is_empty() {
            self.findings.insert(scope, found);
        }
    }

    /// Follows changed superclass edges of the classes `edges` in the cycles. Each class on a cycle reports one, so
    /// a class needs its own again if the cycle it reports loses an edge (its members are those of a cycle through
    /// a changed class) or if it can reach a new edge and come back (it is in one component with a changed class).
    fn follow_cycles(&mut self, edges: &BTreeSet<Iri>, changes: &mut Changes) {
        let mut scopes: BTreeSet<Vec<Iri>> = edges
            .iter()
            .filter_map(|class| self.cycles.get(class))
            .flatten()
            .cloned()
            .collect();
        let mut classes: BTreeSet<Iri> = scopes.iter().flatten().cloned().collect();
        classes.extend(rules::classes_in_cycles(&self.index.supers, edges));
        classes.retain(|class| !names::is_built_in(class));
        for class in classes {
            let cycle = rules::cycle(self, &class);
            if cycle.as_ref() == self.cycle_of.get(&class) {
                continue;
            }
            scopes.extend(cycle.clone());
            scopes.extend(match cycle {
                Some(cycle) => self.cycle_of.insert(class, cycle),
                None => self.cycle_of.remove(&class),
            });
        }
        for members in scopes {
            let reported = members
                .iter()
                .any(|class| self.cycle_of.get(class) == Some(&members));
            for member in &members {
                let through = self.cycles.entry(member.clone()).or_default();
                if reported {
                    through.insert(members.clone());
                } else {
                    through.remove(&members);
                }
                if through.is_empty() {
                    self.cycles.remove(member);
                }
            }
            let found = if reported {
                rules::cycle_findings(self, &members)
            } else {
                Vec::new()
            };
            self.replace(Scope::Cycle(members), found, changes);
        }
    }

    /// The import closure of `doc`, `doc` first.
    pub(crate) fn closure(&self, doc: DocId) -> Vec<DocId> {
        closure_in(&self.closures, doc)
    }

    fn record(&self, changes: &mut Changes, old: &[Arc<Finding>], new: &[Arc<Finding>]) {
        for finding in new {
            match old.iter().find(|o| o.id() == finding.id()) {
                None => changes.added.push(finding.id()),
                Some(o) if o != finding => changes.changed.push(finding.id()),
                Some(_) => {}
            }
        }
        for finding in old {
            if !new.iter().any(|n| n.id() == finding.id()) {
                changes.removed.push(finding.id());
            }
        }
    }

    fn contribution(&self, snapshot: &Snapshot, doc: DocId, iri: &Iri) -> Contribution {
        let Some(document) = snapshot.document(doc) else {
            return Contribution::default();
        };
        let store = document.store();
        let present = store.mentions(iri);
        let mut imports = Vec::new();
        // An IRI uses an import if the import declares it and the document does not: shared vocabulary that the
        // document declares itself, and the built-in one, need no import.
        let own = store.declarations(iri).next().is_some();
        if present
            && !own
            && !names::is_built_in(iri)
            && let Some(list) = self.context.imports.get(&doc)
        {
            for import in list {
                if let Some(target) = import.doc
                    && self
                        .closure(target)
                        .iter()
                        .filter_map(|d| snapshot.document(*d))
                        .any(|d| d.store().declarations(iri).next().is_some())
                {
                    imports.push(import.iri.clone());
                }
            }
        }
        let convention = if own && !names::is_built_in(iri) {
            names::convention(names::local_name(iri))
        } else {
            None
        };
        Contribution {
            present,
            imports,
            convention,
        }
    }

    fn count(&mut self, doc: DocId, iri: &Iri, contribution: &Contribution, add: bool) {
        let counts = self.counts.entry(doc).or_default();
        let bump = |map: &mut HashMap<String, u32>, key: &str| {
            if add {
                *map.entry(key.to_owned()).or_default() += 1;
            } else if let Some(n) = map.get_mut(key) {
                *n -= 1;
                if *n == 0 {
                    map.remove(key);
                }
            }
        };
        if contribution.present {
            if add {
                counts.iris.insert(iri.clone());
            } else {
                counts.iris.remove(iri);
            }
        }
        for import in &contribution.imports {
            bump(&mut counts.imports, import);
        }
        if let Some(convention) = contribution.convention {
            let set = counts.conventions.entry(convention).or_default();
            if add {
                set.insert(iri.clone());
            } else {
                set.remove(iri);
                if set.is_empty() {
                    counts.conventions.remove(convention);
                }
            }
        }
    }
}

/// The closure of `doc` in `closures`, `doc` alone if it has none there.
fn closure_in(closures: &HashMap<DocId, Vec<DocId>>, doc: DocId) -> Vec<DocId> {
    closures.get(&doc).cloned().unwrap_or_else(|| vec![doc])
}

fn is_annotation(comp: &Comp) -> bool {
    matches!(
        comp.component,
        model::Component::AnnotationAssertion(_) | model::Component::OntologyAnnotation(_)
    )
}

/// Namespaces of the ontologies of `snapshot` by their IRI.
fn owners(snapshot: &Snapshot) -> HashMap<String, DocId> {
    let mut out = HashMap::new();
    for document in snapshot.documents() {
        for (_, id) in document.store().ontology_ids() {
            if let Some(iri) = &id.iri {
                let iri: &str = iri;
                if iri.ends_with('#') || iri.ends_with('/') {
                    out.entry(iri.to_owned()).or_insert(document.id());
                } else {
                    out.entry(format!("{iri}#")).or_insert(document.id());
                    out.entry(format!("{iri}/")).or_insert(document.id());
                }
            }
        }
    }
    out
}

fn normalize(changes: &mut Changes) {
    // A finding that moved between scopes shows up as removed and added: it changed.
    let removed: HashSet<FindingId> = changes.removed.iter().copied().collect();
    let added: HashSet<FindingId> = changes.added.iter().copied().collect();
    let moved: HashSet<FindingId> = removed.intersection(&added).copied().collect();
    changes.added.retain(|id| !moved.contains(id));
    changes.removed.retain(|id| !moved.contains(id));
    changes.changed.extend(moved);
    for list in [
        &mut changes.added,
        &mut changes.removed,
        &mut changes.changed,
    ] {
        list.sort();
        list.dedup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_findings_keep_no_spare_room() {
        let found = vec![Finding {
            rule: crate::ids::META_NO_LICENSE,
            key: "1".to_owned(),
            targets: Vec::new(),
            related: Vec::new(),
            kind: crate::FindingKind::NoLicense,
        }];
        let held = shared(found);
        assert_eq!(held.capacity(), held.len());
    }
}
