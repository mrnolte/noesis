//! Merging a file changed on disk into its document with unsaved changes („Merge“ in the conflict dialog):
//! three-way on the level of components, with the version last read or written as the base.
//!
//! In two steps, so that the writer does not compute the diff: [`External::new`] compares the base with the file
//! read again (on a task), [`Writer::merge_external`](crate::Writer::merge_external) maps that onto the document
//! as it is then and applies it as one transaction. Components are matched by value, not by key; where the
//! document changed or removed what the file changed or removed, the document wins and the merge counts a
//! conflict.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use model::{AxiomId, Comp, DocDiff, DocId, Document, FileState, ParsedOntology, Revision};

use crate::Command;

/// The label of the transaction a merge applies.
pub const LABEL: &str = "Merge External Changes";

/// The version of a document last read or written, as the writer keeps it: the base of a merge. Each time a
/// document is saved, reloaded or merged it gets a new base, even with the same content; only the writer makes one.
#[derive(Clone, Debug)]
pub struct Base {
    pub(crate) version: Arc<Document>,
    /// The first revision with this base. Each base comes with a revision of its own, so it tells the bases of a
    /// document apart, and whether something made at a revision started from this one.
    pub(crate) since: Revision,
}

impl Base {
    /// The version of the document.
    pub fn version(&self) -> &Arc<Document> {
        &self.version
    }
}

/// What changed in a file against the version of its document last read or written: the external side of a merge.
#[derive(Debug)]
pub struct External {
    /// The document.
    pub doc: DocId,
    /// The base the diff starts from; the merge is refused if it is not the writer's base any more (the document
    /// was saved or reloaded meanwhile).
    pub base: Base,
    /// The components of the file against `base`.
    pub diff: DocDiff,
    /// The prefixes of the file, if its reader reports them.
    pub prefixes: Option<Vec<(String, String)>>,
    /// The state of the file as read.
    pub file: FileState,
}

impl External {
    /// The file read again as `theirs`, compared with `base` (the first two stages of the diff). Takes time on a large
    /// document: call it on a task.
    pub fn new(base: Base, theirs: ParsedOntology) -> External {
        let diff = model::diff(base.version.store(), theirs.components);
        External {
            doc: base.version.id(),
            base,
            diff,
            prefixes: theirs.prefixes,
            file: theirs.file,
        }
    }

    /// The file as a version of the document: `base` with the diff applied, the file's prefixes and state. It is
    /// the base of the next merge.
    pub(crate) fn theirs(&self) -> Document {
        let mut theirs = (*self.base.version).clone();
        if self.diff.apply(theirs.store_mut()).is_err() {
            // The diff was computed on this store, so it fits; a version without it only costs a dirty flag.
            tracing::warn!(doc = %self.doc, "cannot rebuild the file's version for the merge base");
        }
        if let Some(prefixes) = &self.prefixes {
            *theirs.prefixes_mut() = prefixes.iter().cloned().collect();
        }
        theirs.set_file(self.file.clone());
        theirs.set_dirty(false);
        theirs
    }

    /// The commands that bring the changes of the file into `mine`, and the number of conflicts, where `mine`
    /// changed or removed what the file changed or removed in another way and is kept.
    pub(crate) fn commands(&self, mine: &Document) -> (Vec<Command>, usize) {
        let doc = self.doc;
        let store = mine.store();
        let id = |key| AxiomId { doc, key };
        let mut conflicts = 0;
        let mut removed = Vec::new();
        let mut replaced = Vec::new();
        let mut added = Vec::new();
        // Values added in `mine` by this merge: a file may change two components into one.
        let mut adding: HashSet<&Comp> = HashSet::new();
        // Whether `mine` holds a variant of `comp` (logically equal, other annotations) of its own: one the base did
        // not have. A variant from the base is no change of `mine` and competes with nothing.
        let base = self.base.version.store();
        let own_variant = |comp: &Comp| {
            store.logically_equal(&comp.component).any(|key| {
                store
                    .get(key)
                    .is_some_and(|mine| mine != comp && base.find(mine).is_none())
            })
        };
        for (_, old) in &self.diff.removed {
            match store.find(old) {
                Some(key) => removed.push(Command::RemoveComponent { id: id(key) }),
                // Changed in `mine` (only its annotations, else it would not be found logically): kept.
                None if own_variant(old) => conflicts += 1,
                // Removed in both.
                None => {}
            }
        }
        for changed in &self.diff.changed {
            match (store.find(&changed.old), store.find(&changed.new)) {
                (Some(key), None) if adding.insert(&changed.new) => {
                    replaced.push(Command::ReplaceComponent {
                        id: id(key),
                        component: Arc::clone(&changed.new),
                    });
                }
                (Some(key), _) => removed.push(Command::RemoveComponent { id: id(key) }),
                // Changed alike in both.
                (None, Some(_)) => {}
                // Changed otherwise or removed in `mine`: kept.
                (None, None) => conflicts += 1,
            }
        }
        for new in &self.diff.added {
            if store.find(new).is_some() || adding.contains(&**new) {
                continue;
            }
            if own_variant(new) {
                // Added in both with other annotations: `mine` is kept.
                conflicts += 1;
                continue;
            }
            adding.insert(new);
            added.push(Command::AddComponent {
                doc,
                component: Arc::clone(new),
            });
        }
        let mut prefixes = Vec::new();
        if let Some(theirs) = &self.prefixes {
            let theirs: model::Prefixes = theirs.iter().cloned().collect();
            let base = self.base.version.prefixes();
            let names: BTreeSet<&str> = base.iter().chain(theirs.iter()).map(|(n, _)| n).collect();
            for name in names {
                let (old, new) = (base.get(name), theirs.get(name));
                let now = mine.prefixes().get(name);
                if old == new || now == new {
                    continue;
                }
                if now != old {
                    conflicts += 1;
                    continue;
                }
                prefixes.push(match new {
                    Some(namespace) => Command::SetPrefix {
                        doc,
                        prefix: name.to_owned(),
                        namespace: namespace.to_owned(),
                    },
                    None => Command::RemovePrefix {
                        doc,
                        prefix: name.to_owned(),
                    },
                });
            }
        }
        // Prefixes first, so that added components can be written with them; removals before additions, so that a
        // replaced ontology id is never there twice.
        let mut commands = prefixes;
        commands.extend(removed);
        commands.extend(replaced);
        commands.extend(added);
        (commands, conflicts)
    }
}

/// What a merge did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merged {
    /// The applied transaction; empty if the file brought nothing new.
    pub applied: crate::Applied,
    /// The changes where the document was kept against the file.
    pub conflicts: usize,
}

/// Why a merge was refused. Nothing changed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MergeRejection {
    /// The document was saved, reloaded or removed since the file was compared: compare again.
    #[error("{0} was saved or reloaded since its file was compared")]
    Stale(DocId),
    /// The writer refused the transaction.
    #[error(transparent)]
    Rejected(#[from] crate::Rejection),
}
