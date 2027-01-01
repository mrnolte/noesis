//! How the imports of the loaded documents resolved, and the graph of imports between the documents of a snapshot.
//! Every question „where does this import lead“ goes through [`Resolutions`]; nothing searches the resolver's list
//! itself.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use camino::{Utf8Path, Utf8PathBuf};
use model::{AxiomKey, Component, ComponentKind, DocId, Snapshot};
use resolver::{Import, Resolution};

/// Every import of every loaded document and how it resolved while loading, as the resolver found them, with the
/// graph of the snapshots read with them.
#[derive(Default)]
pub(crate) struct Resolutions {
    /// In the order the resolver found them.
    all: Vec<Import>,
    /// The index in `all` of each import, by importing file, then IRI.
    by_edge: HashMap<Utf8PathBuf, HashMap<String, usize>>,
    /// The snapshot asked last and its graph; the resolutions do not change, the snapshot does.
    graph: Mutex<Option<(Snapshot, Arc<ImportGraph>)>>,
}

impl Resolutions {
    /// The resolutions `all`; of two for the same file and IRI the first counts.
    pub(crate) fn new(all: Vec<Import>) -> Resolutions {
        let mut by_edge: HashMap<Utf8PathBuf, HashMap<String, usize>> = HashMap::new();
        for (index, import) in all.iter().enumerate() {
            by_edge
                .entry(import.from.clone())
                .or_default()
                .entry(import.iri.clone())
                .or_insert(index);
        }
        Resolutions {
            all,
            by_edge,
            graph: Mutex::new(None),
        }
    }

    /// Every import, in the order the resolver found them.
    pub(crate) fn iter(&self) -> std::slice::Iter<'_, Import> {
        self.all.iter()
    }

    /// How the import of `iri` in the file `from` resolved; `None` for one added since loading.
    pub(crate) fn of(&self, from: &Utf8Path, iri: &str) -> Option<&Resolution> {
        self.import(from, iri).map(|import| &import.resolution)
    }

    /// The import of `iri` in the file `from`; `None` for one added since loading.
    pub(crate) fn import(&self, from: &Utf8Path, iri: &str) -> Option<&Import> {
        self.all.get(*self.by_edge.get(from)?.get(iri)?)
    }

    /// The first import that resolved to the file `file`.
    pub(crate) fn leading_to(&self, file: &Utf8Path) -> Option<&Import> {
        self.all.iter().find(|i| i.resolution.file() == Some(file))
    }

    /// The first import of `iri`.
    pub(crate) fn of_iri(&self, iri: &str) -> Option<&Import> {
        self.all.iter().find(|i| i.iri == iri)
    }

    /// The first import from the web that resolved to the file `file` in the cache.
    pub(crate) fn web_leading_to(&self, file: &Utf8Path) -> Option<&Import> {
        self.all.iter().find(
            |i| matches!(&i.resolution, Resolution::Web { file: cached, .. } if cached == file),
        )
    }

    /// Whether an import was fetched from the web at `address`.
    pub(crate) fn fetches(&self, address: &str) -> bool {
        self.all
            .iter()
            .any(|i| matches!(&i.resolution, Resolution::Web { fetch, .. } if fetch == address))
    }

    /// Whether these are the resolutions of exactly the imports of `snapshot`: none was added or removed since.
    pub(crate) fn fit(&self, snapshot: &Snapshot) -> bool {
        let graph = self.graph(snapshot);
        let mut model: Vec<(&Utf8Path, &str)> = snapshot
            .documents()
            .flat_map(|document| {
                graph
                    .edges(document.id())
                    .iter()
                    .map(move |edge| (document.path(), edge.iri.as_str()))
            })
            .collect();
        model.sort_unstable();
        model.dedup();
        let resolved = self.by_edge.values().map(HashMap::len).sum::<usize>();
        model.len() == resolved && model.iter().all(|(from, iri)| self.of(from, iri).is_some())
    }

    /// The imports between the documents of `snapshot`, kept for the snapshot asked last.
    pub(crate) fn graph(&self, snapshot: &Snapshot) -> Arc<ImportGraph> {
        let kept = self
            .graph
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|(kept, _)| kept.same_documents(snapshot))
            .map(|(_, graph)| Arc::clone(graph));
        if let Some(graph) = kept {
            return graph;
        }
        let graph = Arc::new(ImportGraph::new(self, snapshot));
        *self.graph.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((snapshot.clone(), Arc::clone(&graph)));
        graph
    }
}

impl Clone for Resolutions {
    /// The same resolutions; the graph is built again when asked.
    fn clone(&self) -> Resolutions {
        Resolutions::new(self.all.clone())
    }
}

impl std::fmt::Debug for Resolutions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(&self.all).finish()
    }
}

/// One import component of a document and where it leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edge {
    /// The import component.
    pub(crate) key: AxiomKey,
    /// The imported IRI.
    pub(crate) iri: String,
    /// The loaded document it resolved to.
    pub(crate) target: Option<DocId>,
}

/// How many documents import each document, directly or indirectly, without being imported by it in turn: fewer for a
/// document than for any it imports.
pub(crate) type Importers = BTreeMap<DocId, usize>;

/// The import components of each document of one snapshot and the documents they resolved to.
#[derive(Debug)]
pub(crate) struct ImportGraph {
    /// Each document's imports in key order.
    edges: HashMap<DocId, Vec<Edge>>,
    /// Counted when first asked for.
    importers: OnceLock<Arc<Importers>>,
}

impl ImportGraph {
    fn new(resolutions: &Resolutions, snapshot: &Snapshot) -> ImportGraph {
        let by_path: HashMap<&Utf8Path, DocId> = snapshot
            .documents()
            .map(|document| (document.path(), document.id()))
            .collect();
        let edges = snapshot
            .documents()
            .map(|document| {
                let store = document.store();
                let edges = store
                    .by_kind(ComponentKind::Import)
                    .filter_map(|key| match &store.get(key)?.component {
                        Component::Import(import) => Some((key, import.0.to_string())),
                        _ => None,
                    })
                    .map(|(key, iri)| {
                        let target = resolutions
                            .of(document.path(), &iri)
                            .and_then(Resolution::file)
                            .and_then(|file| by_path.get(file).copied());
                        Edge { key, iri, target }
                    })
                    .collect();
                (document.id(), edges)
            })
            .collect();
        ImportGraph {
            edges,
            importers: OnceLock::new(),
        }
    }

    /// The imports of `doc` in key order; none for a document the snapshot does not have.
    pub(crate) fn edges(&self, doc: DocId) -> &[Edge] {
        self.edges.get(&doc).map_or(&[], Vec::as_slice)
    }

    /// How many documents import each one.
    pub(crate) fn importers(&self) -> &Arc<Importers> {
        self.importers.get_or_init(|| {
            let closures: HashMap<DocId, BTreeSet<DocId>> = self
                .edges
                .keys()
                .map(|doc| {
                    let targets = |doc| self.edges(doc).iter().filter_map(|e| e.target).collect();
                    (*doc, closure(*doc, targets).into_iter().collect())
                })
                .collect();
            let mut importers: Importers = self.edges.keys().map(|doc| (*doc, 0)).collect();
            for (doc, closure) in &closures {
                for imported in closure {
                    if closures
                        .get(imported)
                        .is_some_and(|back| !back.contains(doc))
                    {
                        *importers.entry(*imported).or_default() += 1;
                    }
                }
            }
            Arc::new(importers)
        })
    }
}

/// `doc` and every document it imports directly or indirectly, breadth first; `next` gives the ones of one document.
pub(crate) fn closure(doc: DocId, next: impl Fn(DocId) -> Vec<DocId>) -> Vec<DocId> {
    let mut seen = BTreeSet::from([doc]);
    let mut order = vec![doc];
    let mut queue = VecDeque::from([doc]);
    while let Some(current) = queue.pop_front() {
        for target in next(current) {
            if seen.insert(target) {
                order.push(target);
                queue.push_back(target);
            }
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acme() -> (tempfile::TempDir, crate::Project) {
        let root = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join("acme-mfg"))
            .unwrap_or_else(|p| panic!("{}", p.display()));
        let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let options = crate::OpenOptions {
            offline: true,
            cache: Some(
                Utf8PathBuf::from_path_buf(cache.path().to_owned())
                    .unwrap_or_else(|p| panic!("{}", p.display())),
            ),
            ..crate::OpenOptions::default()
        };
        let project = crate::Project::open(&root, &options).unwrap_or_else(|e| panic!("{e}"));
        (cache, project)
    }

    /// For every import component of acme-mfg: the graph and `of` give what a search through the resolver's list
    /// gives.
    #[test]
    fn import_graph_lists_each_import_with_its_target() {
        let (_cache, project) = acme();
        let snapshot = project.writer.snapshots().latest();
        let resolutions = &project.state.imports;
        let graph = resolutions.graph(&snapshot);
        let (mut edges, mut targets) = (0, 0);
        for document in snapshot.documents() {
            let found = graph.edges(document.id());
            let store = document.store();
            let keys: Vec<AxiomKey> = store.by_kind(ComponentKind::Import).collect();
            assert_eq!(found.len(), keys.len(), "{}", document.path());
            for edge in found {
                let linear = resolutions
                    .iter()
                    .find(|i| i.from == document.path() && i.iri == edge.iri)
                    .map(|i| &i.resolution);
                assert_eq!(resolutions.of(document.path(), &edge.iri), linear);
                let target = linear.and_then(Resolution::file).and_then(|file| {
                    snapshot
                        .documents()
                        .find(|d| d.path() == file)
                        .map(|d| d.id())
                });
                assert_eq!(edge.target, target, "{}", edge.iri);
                edges += 1;
                targets += usize::from(target.is_some());
            }
        }
        assert!(
            edges > 3 && targets > 1,
            "acme-mfg imports between its files: {edges} imports, {targets} loaded"
        );
        // The same snapshot asks once.
        assert!(Arc::ptr_eq(&graph, &resolutions.graph(&snapshot)));
    }

    /// Two states a transaction goes through have one revision; each has its own graph.
    #[test]
    fn a_state_of_a_transaction_has_its_own_graph() {
        let resolutions = Resolutions::default();
        let parsed = model::load(
            b"Ontology(<http://example.org/o>)",
            &model::LoadOptions::default(),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let mut workspace = model::Workspace::new();
        let mut change = workspace.change();
        let doc = change.add_document("o.ofn".into(), model::Editable::default(), parsed);
        let before = change.preview();
        assert!(resolutions.graph(&before).edges(doc).is_empty());
        let import = Arc::new(model::annotation::import("http://example.org/new").into());
        change
            .document_mut(doc)
            .unwrap_or_else(|| panic!("no document"))
            .store_mut()
            .insert(import)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let after = change.preview();
        assert_eq!(before.revision(), after.revision());
        assert_eq!(resolutions.graph(&after).edges(doc).len(), 1);
    }

    /// An import added by an edit is in the graph of the next revision, unresolved until the next reload.
    #[test]
    fn an_edited_import_is_in_the_graph_of_the_next_revision() {
        let (_cache, mut project) = acme();
        let before = project.writer.snapshots().latest();
        let doc = before
            .documents()
            .next()
            .map(|d| d.id())
            .unwrap_or_else(|| panic!("no document"));
        let old = project.state.imports.graph(&before);
        assert!(project.state.imports.fit(&before));
        let iri = "http://example.org/new";
        project
            .writer
            .apply(commands::Transaction {
                label: "Import".into(),
                commands: vec![commands::Command::AddComponent {
                    doc,
                    component: Arc::new(model::annotation::import(iri).into()),
                }],
                expected: before.revision(),
            })
            .unwrap_or_else(|e| panic!("{e:?}"));
        let after = project.writer.snapshots().latest();
        let new = project.state.imports.graph(&after);
        assert!(!Arc::ptr_eq(&old, &new));
        let edge = new
            .edges(doc)
            .iter()
            .find(|edge| edge.iri == iri)
            .unwrap_or_else(|| panic!("no edge"));
        assert_eq!(edge.target, None);
        assert!(!project.state.imports.fit(&after));
    }

    /// A document counts fewer importers than any it imports, also through others; documents that import each other
    /// count the same.
    #[test]
    fn importers_are_counted_without_those_imported_in_turn() {
        let (_cache, project) = acme();
        let snapshot = project.writer.snapshot();
        let graph = project.state.imports.graph(&snapshot);
        let count = |file: &str| {
            let document = snapshot
                .documents()
                .find(|d| d.path().file_name() == Some(file))
                .unwrap_or_else(|| panic!("{file}"));
            graph.importers()[&document.id()]
        };
        assert_eq!(count("mfg-de.ttl"), 0);
        assert_eq!(count("mfg.ttl"), 1);
        assert_eq!(count("bfo-2020.owl"), 2);

        // The first imports the second, which imports the third and is imported by it.
        let ids: Vec<DocId> = snapshot.documents().map(|d| d.id()).take(3).collect();
        let key = graph.edges.values().flatten().next().map(|edge| edge.key);
        let key = key.unwrap_or_else(|| panic!("no import"));
        let edge = |target: usize| Edge {
            key,
            iri: String::new(),
            target: Some(ids[target]),
        };
        let circle = ImportGraph {
            edges: [
                (ids[0], vec![edge(1)]),
                (ids[1], vec![edge(2)]),
                (ids[2], vec![edge(1)]),
            ]
            .into(),
            importers: OnceLock::new(),
        };
        let counts: Vec<usize> = ids.iter().map(|id| circle.importers()[id]).collect();
        assert_eq!(counts, [0, 1, 1]);
    }
}
