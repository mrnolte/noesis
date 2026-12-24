//! Persistent keys for open axiom rows: project-relative document path, `#`, [`component_key`],
//! and `~n` for annotation variants ordered by [`annotated_key`]. Session-local `AxiomId`s
//! cannot be persisted. Keys that no longer resolve are dropped.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use model::{
    AxiomId, AxiomKey, ComponentStore, DocId, Document, Snapshot, annotated_key, component_key,
};
use tasks::{Task, TaskCtx, TaskError, TaskKind};

use crate::message::msg;
use crate::project::ProjectState;

/// The components of a document by key, equal ones in the order of [`order`].
pub(crate) type Keyed = HashMap<String, Vec<AxiomKey>>;

/// The keyed components of one version of a document.
type Version = (Weak<Document>, Arc<Keyed>);

/// The keyed components of the documents asked for, as long as the document is the same.
#[derive(Default)]
pub(crate) struct KeyCache {
    docs: Mutex<HashMap<DocId, Version>>,
}

impl KeyCache {
    /// The keyed components of `document`, if they were computed for this version of it.
    pub(crate) fn get(&self, doc: DocId, document: &Arc<Document>) -> Option<Arc<Keyed>> {
        let docs = self.docs.lock().unwrap_or_else(PoisonError::into_inner);
        let (version, keyed) = docs.get(&doc)?;
        std::ptr::eq(version.as_ptr(), Arc::as_ptr(document)).then(|| Arc::clone(keyed))
    }

    /// Whether no document has keyed components.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.docs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }

    /// Keeps the keyed components of `document`.
    pub(crate) fn put(&self, doc: DocId, document: &Arc<Document>, keyed: Arc<Keyed>) {
        self.docs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(doc, (Arc::downgrade(document), keyed));
    }
}

/// The file that names `doc` in a key.
pub(crate) fn doc_path(state: &ProjectState, doc: DocId) -> Option<settings::FileKey> {
    let info = state.documents.iter().find(|d| d.id == doc)?;
    Some(settings::FileKey::of(&state.root, &info.path))
}

/// A persistent key of an axiom: written `path#hash`, or `path#hash~n` for the `n`-th of equal components in
/// [`order`]. The path may contain `#` itself; the hash never does, so the key is read from its last `#`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StableKey {
    /// The document as [`doc_path`] names it.
    pub(crate) path: String,
    /// The [`component_key`] of the component.
    pub(crate) hash: String,
    /// Which of the equal components, from 0.
    pub(crate) n: usize,
}

impl StableKey {
    /// The key written in `key`; `None` if it is none.
    pub(crate) fn parse(key: &str) -> Option<StableKey> {
        let (path, rest) = key.rsplit_once('#')?;
        let (hash, n) = match rest.split_once('~') {
            Some((hash, n)) => (hash, n.parse().ok()?),
            None => (rest, 0),
        };
        Some(StableKey {
            path: path.to_owned(),
            hash: hash.to_owned(),
            n,
        })
    }
}

impl std::fmt::Display for StableKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}#{}", self.path, self.hash)?;
        if self.n > 0 {
            write!(f, "~{}", self.n)?;
        }
        Ok(())
    }
}

/// The key of axiom `id`, if it names a component.
pub(crate) fn key_of(state: &ProjectState, snapshot: &Snapshot, id: AxiomId) -> Option<StableKey> {
    let document = snapshot.document(id.doc)?;
    let comp = document.store().get(id.key)?;
    let path = doc_path(state, id.doc)?.to_string();
    let hash = component_key(&comp.component);
    let equal: Vec<AxiomKey> = document.store().logically_equal(&comp.component).collect();
    let n = order(document.store(), equal)
        .iter()
        .position(|key| *key == id.key)?;
    Some(StableKey { path, hash, n })
}

/// `keys` of equal components in the same order in every session: by their text with annotations, then by key.
fn order(store: &ComponentStore, keys: Vec<AxiomKey>) -> Vec<AxiomKey> {
    if keys.len() < 2 {
        return keys;
    }
    let mut ranked: Vec<(String, AxiomKey)> = keys
        .into_iter()
        .map(|key| (store.get(key).map(annotated_key).unwrap_or_default(), key))
        .collect();
    ranked.sort();
    ranked.into_iter().map(|(_, key)| key).collect()
}

/// Computing the keys of all components of a document: hundreds of thousands in GO.
pub(crate) struct Keying {
    pub(crate) document: Arc<Document>,
}

impl Task for Keying {
    type Output = Keyed;

    fn title(&self) -> tasks::Words {
        msg!(
            "task-index-axioms",
            file = text(crate::names::file_label(&self.document))
        )
        .into()
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Index
    }

    fn cancellable(&self) -> bool {
        false
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<Self::Output, TaskError> {
        ctx.indeterminate();
        let store = self.document.store();
        let mut keyed = Keyed::new();
        for (key, comp) in store.iter() {
            keyed
                .entry(component_key(&comp.component))
                .or_default()
                .push(key);
        }
        for keys in keyed.values_mut() {
            if keys.len() > 1 {
                *keys = order(store, std::mem::take(keys));
            }
        }
        Ok(keyed)
    }
}

#[cfg(test)]
mod tests {
    use super::StableKey;

    #[test]
    fn stable_key_reads_what_it_writes() {
        for (path, n) in [
            ("main.ttl", 0),
            ("main#part.ttl", 0),
            ("a#b#c.ttl", 3),
            ("C:/data/out of project#1.owl", 1),
            ("/abs/x~y.ttl", 2),
        ] {
            let key = StableKey {
                path: path.to_owned(),
                hash: "0123abcd".to_owned(),
                n,
            };
            let written = key.to_string();
            assert_eq!(StableKey::parse(&written), Some(key), "{written}");
        }
        assert_eq!(StableKey::parse("no-hash"), None);
        assert_eq!(StableKey::parse("a.ttl#h~x"), None);
    }
}
