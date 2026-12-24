//! Merging a file changed on disk into its document with unsaved changes („Merge“ in the conflict dialog):
//! three-way on the level of components, with the version last read or written as the base.
//!
//! In two steps, so that the writer does not compute the diff: [`External::new`] compares the base with the file
//! read again (on a task), [`Writer::merge_external`](crate::Writer::merge_external) maps that onto the document
//! as it is then and applies it as one transaction. Components are matched by value, not by key; where the
//! document changed or removed what the file changed or removed, the document wins and the merge counts a
//! conflict. The ontology IRI and the version IRI are merged one by one like prefixes, and a declaration that one side
//! removed stays while the other side uses it. A declaration that came from an import the document removed does not
//! come back: the merge is refused then.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use model::prefixes::{name_fits, namespace_fits};
use model::wellformed::Malformed;
use model::{
    AxiomId, Comp, Component, DocDiff, DocId, Document, EntityKind, FileState, Iri, OntologyId,
    ParsedOntology, Revision,
};

use crate::apply::is_ontology_id;
use crate::{Command, Rejection, ViolationKind};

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
    /// changed or removed what the file changed or removed in another way, or cannot take a prefix of the file, and is
    /// kept.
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
        for (_, old) in self.diff.removed.iter().filter(|(_, c)| !is_ontology_id(c)) {
            match store.find(old) {
                Some(key) => removed.push(Command::RemoveComponent { id: id(key) }),
                // Changed in `mine` (only its annotations, else it would not be found logically): kept.
                None if own_variant(old) => conflicts += 1,
                // Removed in both.
                None => {}
            }
        }
        for changed in self.diff.changed.iter().filter(|c| !is_ontology_id(&c.old)) {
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
        for new in self.diff.added.iter().filter(|c| !is_ontology_id(c)) {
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
        let (header, header_conflict) = self.header(mine);
        conflicts += usize::from(header_conflict);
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
                // Changed in `mine` too, or to what no command may set (a relative namespace, say): kept.
                let fits = new.is_none_or(|namespace| {
                    name_fits(mine.format(), name, namespace)
                        && namespace_fits(mine.format(), name, namespace)
                });
                if now != old || !fits {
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
        // Prefixes first, so that added components can be written with them.
        let mut commands = prefixes;
        commands.extend(header);
        commands.extend(removed);
        commands.extend(replaced);
        commands.extend(added);
        (commands, conflicts)
    }

    /// The command that brings the ontology IRI and the version IRI of the file into `mine`, each on its own, and
    /// whether both sides changed one of them in different ways: then `mine` is kept. Also if what comes out were a
    /// version IRI without an ontology IRI.
    fn header(&self, mine: &Document) -> (Option<Command>, bool) {
        let doc = self.doc;
        let of = |document: &Document| {
            let (key, _) = document.store().ontology_ids().next()?;
            Some((key, document.store().get_shared(key).cloned()?))
        };
        let base = of(&self.base.version).map(|(_, comp)| comp);
        let diff = &self.diff;
        let added = diff.added.iter().find(|c| is_ontology_id(c));
        let changed = diff.changed.iter().find(|c| is_ontology_id(&c.old));
        let theirs = if let Some(new) = added {
            Some(Arc::clone(new))
        } else if let Some(changed) = changed {
            Some(Arc::clone(&changed.new))
        } else if diff.removed.iter().any(|(_, c)| is_ontology_id(c)) {
            None
        } else {
            base.clone()
        };
        let (key, mine) = of(mine).unzip();
        if theirs == base || theirs == mine {
            return (None, false);
        }
        let mut conflict = false;
        let merged = if mine == base {
            theirs
        } else {
            let iris = |comp: &Option<Arc<Comp>>| match comp.as_ref().map(|c| &c.component) {
                Some(Component::OntologyID(id)) => (id.iri.clone(), id.viri.clone()),
                _ => (None, None),
            };
            let (old, new, now) = (iris(&base), iris(&theirs), iris(&mine));
            let mut field = |old: Option<Iri>, new: Option<Iri>, now: Option<Iri>| {
                if now == old {
                    return new;
                }
                conflict |= new != old && new != now;
                now
            };
            let id = OntologyId {
                iri: field(old.0, new.0, now.0),
                viri: field(old.1, new.1, now.1),
            };
            if id.iri.is_none() && id.viri.is_some() {
                return (None, true);
            }
            let ann = mine.as_ref().map(|c| c.ann.clone()).unwrap_or_default();
            Some(Arc::new(Comp {
                component: Component::OntologyID(id),
                ann,
            }))
        };
        let id = key.map(|key| AxiomId { doc, key });
        let command = match (id, merged) {
            (_, merged) if merged == mine => None,
            (Some(id), Some(component)) => Some(Command::ReplaceComponent { id, component }),
            (Some(id), None) => Some(Command::RemoveComponent { id }),
            (None, Some(component)) => Some(Command::AddComponent { doc, component }),
            (None, None) => None,
        };
        (command, conflict)
    }

    /// Changes `commands`, which `rejection` refused for `mine`, so that a declaration one side removed stays while
    /// the other side uses it, and returns the further conflicts; `None` if nothing changed, as the refusal has another
    /// reason. Each round takes a removal away or brings a declaration back, so the rounds end.
    pub(crate) fn settle(
        &self,
        mine: &Document,
        commands: &mut Vec<Command>,
        rejection: &Rejection,
    ) -> Option<usize> {
        let Rejection::Invalid(violations) = rejection else {
            return None;
        };
        let before = commands.clone();
        let mut conflicts = 0;
        for violation in violations {
            match &violation.kind {
                ViolationKind::DeclarationStillUsed { entities, .. } => {
                    for (kind, iri) in entities {
                        conflicts += keep_declaration(mine, commands, *kind, iri);
                    }
                }
                ViolationKind::MissingDeclarations { doc, entities, .. } if *doc == self.doc => {
                    for (kind, iri) in entities {
                        conflicts += self.bring_back(commands, *kind, iri);
                    }
                }
                // A text of frames has none for what is said of an entity without declaration.
                ViolationKind::NotWritable {
                    doc,
                    reason:
                        syntax::NotWritable::NeedsDeclaration(_) | syntax::NotWritable::NoForm(_),
                } if *doc == self.doc => {
                    for (kind, iri) in still_used(mine, commands) {
                        conflicts += keep_declaration(mine, commands, kind, &iri);
                    }
                    for (kind, iri) in self.newly_used(mine, commands) {
                        conflicts += self.bring_back(commands, kind, &iri);
                    }
                }
                _ => {}
            }
        }
        (*commands != before).then_some(conflicts)
    }

    /// Adds the declaration of `iri` that the document removed, as the file has it, and returns the conflicts: none if
    /// it counts already, as the file changed what the document removed.
    fn bring_back(&self, commands: &mut Vec<Command>, kind: EntityKind, iri: &Iri) -> usize {
        let changed = self.diff.changed.iter().map(|c| &c.new);
        let base = self.base.version.store();
        let (component, counts) =
            if let Some(new) = changed.into_iter().find(|c| declares(c, kind, iri)) {
                (Arc::clone(new), 0)
            } else if let Some(old) = base
                .declarations(iri)
                .filter(|(k, _)| *k == kind)
                .find_map(|(_, key)| base.get_shared(key))
            {
                (Arc::clone(old), 1)
            } else {
                return 0;
            };
        let add = Command::AddComponent {
            doc: self.doc,
            component,
        };
        if commands.contains(&add) {
            return 0;
        }
        commands.push(add);
        counts
    }

    /// The entities that components added by `commands` need and only the base declares.
    fn newly_used(&self, mine: &Document, commands: &[Command]) -> Vec<(EntityKind, Iri)> {
        let added: Vec<&Comp> = commands
            .iter()
            .filter_map(|command| match command {
                Command::AddComponent { component, .. } => Some(&**component),
                _ => None,
            })
            .collect();
        let base = self.base.version.store();
        base.declared_iris()
            .filter(|(kind, iri)| {
                !mine.store().declarations(iri).any(|(k, _)| k == *kind)
                    && added.iter().any(|comp| needs(comp, *kind, iri))
            })
            .map(|(kind, iri)| (kind, iri.clone()))
            .collect()
    }

    /// `rejection` of `commands`; with the component if one of the file is malformed, which a document takes only
    /// when it is read anew.
    pub(crate) fn refused(
        &self,
        mine: &Document,
        commands: &[Command],
        rejection: Rejection,
    ) -> MergeRejection {
        let malformed = match &rejection {
            Rejection::Invalid(violations) => violations.iter().find_map(|v| {
                let ViolationKind::Malformed(reason) = &v.kind else {
                    return None;
                };
                match commands.get(v.command)? {
                    Command::AddComponent { component, .. }
                    | Command::ReplaceComponent { component, .. } => Some((component, reason)),
                    _ => None,
                }
            }),
            _ => None,
        };
        match malformed {
            Some((component, reason)) => MergeRejection::Malformed {
                component: model::describe(component, mine.prefixes()),
                reason: reason.clone(),
            },
            None => MergeRejection::Rejected(rejection),
        }
    }
}

fn declares(comp: &Comp, kind: EntityKind, iri: &Iri) -> bool {
    model::declared(&comp.component) == Some((kind, iri))
}

/// Whether `comp` uses the entity or says something of it in an annotation, which stands in its frame.
fn needs(comp: &Comp, kind: EntityKind, iri: &Iri) -> bool {
    let facts = model::facts::facts(comp);
    let subject = match &facts.shape {
        model::facts::Shape::AnnotationAssertion { subject, .. } => subject.as_ref(),
        _ => None,
    };
    subject == Some(iri) || facts.uses.iter().any(|(k, i)| *k == kind && i == iri)
}

/// Takes the removals of the declaration of `iri` in `mine` out of `commands`; returns how many.
fn keep_declaration(
    mine: &Document,
    commands: &mut Vec<Command>,
    kind: EntityKind,
    iri: &Iri,
) -> usize {
    let before = commands.len();
    commands.retain(|command| match command {
        Command::RemoveComponent { id } => !mine
            .store()
            .get(id.key)
            .is_some_and(|comp| declares(comp, kind, iri)),
        _ => true,
    });
    before - commands.len()
}

/// The entities whose declaration `commands` remove from `mine` while something else in it needs them.
fn still_used(mine: &Document, commands: &[Command]) -> Vec<(EntityKind, Iri)> {
    let store = mine.store();
    let removed: HashSet<_> = commands
        .iter()
        .filter_map(|command| match command {
            Command::RemoveComponent { id } => Some(id.key),
            _ => None,
        })
        .collect();
    commands
        .iter()
        .filter_map(|command| match command {
            Command::RemoveComponent { id } => model::declared(&store.get(id.key)?.component),
            _ => None,
        })
        .filter(|(kind, iri)| {
            let mut left = store.by_iri(iri).filter(|key| !removed.contains(key));
            left.any(|key| store.get(key).is_some_and(|comp| needs(comp, *kind, iri)))
        })
        .map(|(kind, iri)| (kind, iri.clone()))
        .collect()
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
    /// The file holds a malformed component that the merge would have to add.
    #[error(
        "the file holds {component}, which is malformed ({reason}); correct it there, or take the file"
    )]
    Malformed {
        /// The component in Functional Syntax.
        component: String,
        /// The first structural rule it violates.
        reason: Malformed,
    },
    /// The writer refused the transaction.
    #[error(transparent)]
    Rejected(Rejection),
}
