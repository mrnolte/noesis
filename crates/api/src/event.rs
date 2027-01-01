//! What the core reports to its subscribers: changes of the model and progress of tasks. The UI and,
//! later, plugins subscribe through the same interface ([`Core::subscribe`](crate::Core::subscribe)).

use std::collections::BTreeSet;

use commands::ChangeSet;
use model::{AxiomId, Comp, ComponentKind, Kinded, Revision, Snapshot, component_iris};
use serde::Serialize;
use specta::Type;
use syntax::Sources;

use crate::dto::{AxiomIdDto, DocIdDto, RevisionDto, TaskEventDto};
use crate::message::Message;
use crate::source::InputRef;

/// An event of the core.
// One event per change or task step goes through a channel: its size does not matter, a box would only cost.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The model changed: a transaction, undo, redo or loading.
    ModelChanged(ModelChanged),
    /// A task was queued, progressed or ended.
    TaskProgress(TaskEventDto),
    /// Files of documents with unsaved changes changed on disk; the documents were not reloaded;
    /// the user decides.
    ExternallyChanged(ExternallyChanged),
    /// Saving by itself left documents unsaved: for reasons the user should know, not for
    /// changed files (those come as [`Event::ExternallyChanged`]) nor for missing confirmations.
    AutoSaveFailed(crate::save::SaveReport),
    /// Files or folders below the project folder were added, removed, renamed or changed: the file
    /// tree reloads the folders that show.
    FilesChanged(FilesChanged),
    /// The project's display name changed: renamed here or in `.noesis/settings.toml` on disk.
    ProjectRenamed(ProjectRenamed),
    /// The entity index was built: views opened before it name their entities without
    /// telling shared names apart and fetch names and titles again.
    EntityIndexReady(EntityIndexReady),
    /// The settings name entities in another way: trees and views show their names again.
    NamesChanged(NamesChanged),
    /// The settings order the rows of the views in another way.
    OrderChanged(OrderChanged),
    /// The servers of web imports were asked: views that say how old their copies are ask again.
    ImportsAsked(ImportsAsked),
    /// The diagnostics changed: views fetch the diagnostics of their documents again.
    DiagnosticsChanged(DiagnosticsChanged),
    /// The expressivity and profiles of an ontology were computed: its view asks for them again.
    LanguageChanged(LanguageChanged),
    /// The provisional colors of a document being mapped can be had: its source view asks for them again.
    ProvisionalColors(ProvisionalColors),
    /// Ontologies moved on disk, and the settings entries that name them followed, or could not.
    EntriesFollowed(EntriesFollowed),
    /// Options changed, in effect or on a layer: set here, in another window or in a settings file on disk.
    SettingsChanged(SettingsChanged),
}

/// Options that changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingsChanged {
    /// The keys of those whose value in effect changed, in the order of the schema.
    pub keys: Vec<String>,
    /// The keys of those that differ on a layer: in the value set there, in what is wrong with it, or in whether the
    /// layer can be changed. A value a later layer overrides changes only here.
    pub layers: Vec<String>,
}

/// The settings entries (language targets, exclusions, suppressions, what new entities get by ontology) that name moved
/// files were written to name the new places, without an undo step; `token` takes it back
/// ([`Core::undo_followed`](crate::Core::undo_followed)).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntriesFollowed {
    /// Names this report, unique for the process: a window that hears it again shows it once.
    pub id: u64,
    /// What takes the change back; `None` if nothing was written.
    pub token: Option<u64>,
    /// The moves.
    pub moves: Vec<MovedFile>,
    /// Why the entries could not follow; they name the old places then.
    pub error: Option<Message>,
}

/// A file that moved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct MovedFile {
    /// Where it was.
    pub from: crate::paths::ShownPath,
    /// Where it is.
    pub to: crate::paths::ShownPath,
}

/// The block starts of `doc`, a document being mapped, were found: a request for its provisional colors gets them at
/// once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProvisionalColors {
    /// The ontology document.
    pub doc: crate::dto::DocIdDto,
}

/// The expressivity and profiles of `doc` were computed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct LanguageChanged {
    /// The ontology document.
    pub doc: crate::dto::DocIdDto,
}

/// What changed in the diagnostics: ids only; `all` when they must be fetched anew (built,
/// rules switched, stale).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct DiagnosticsChanged {
    /// The revision they fit.
    pub revision: RevisionDto,
    /// New diagnostics.
    pub added: Vec<String>,
    /// Diagnostics that are gone.
    pub removed: Vec<String>,
    /// Diagnostics with new content.
    pub changed: Vec<String>,
    /// Whether every diagnostic may have changed.
    pub all: bool,
}

/// The entity index is there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct EntityIndexReady {
    /// The revision it was built for.
    pub revision: RevisionDto,
}

/// The rules for the names of entities are others.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct NamesChanged {
    /// The latest revision; the change of the rules made none.
    pub revision: RevisionDto,
}

/// The order in which the views show rows is another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct OrderChanged {
    /// The latest revision; the change of the order made none.
    pub revision: RevisionDto,
}

/// What is known of how old the copies of web imports are changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ImportsAsked {
    /// The latest revision; the answers made none.
    pub revision: RevisionDto,
}

/// The project's display name now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ProjectRenamed {
    /// The name: from the settings, else the folder's.
    pub name: String,
}

/// Folders of the project whose entries may have changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct FilesChanged {
    /// The folders, relative to the project folder with `/` (the project folder itself is `""`), sorted.
    pub folders: Vec<String>,
    /// The files a step of Noesis took away (a deletion, or undoing what made them), also those in folders, relative
    /// to the project folder with `/`: undoing the step, where it can still be undone, brings them back, unlike what
    /// another program deleted.
    pub removed: Vec<String>,
}

/// Documents with unsaved changes whose files changed on disk: the UI asks what to keep. Each comes with what its
/// file holds now; a later event for the same document replaces it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ExternallyChanged {
    /// The revision the documents are at.
    pub revision: RevisionDto,
    /// The documents whose files changed, each with its version on disk now.
    pub changed: Vec<crate::save::DiskChange>,
    /// The versions nothing is left to decide about: written over, merged or taken, or the file is back as last read
    /// or written. A later version of the same file is not meant.
    pub resolved: Vec<crate::save::DiskChange>,
}

/// What a change did to the model. A transaction without effect sends none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct ModelChanged {
    /// The revision after the change.
    pub revision: RevisionDto,
    /// The label of the transaction or undo step; „Open <folder>“ for loading, „Close <folder>“ for closing,
    /// „External Change“ for files changed on disk.
    pub label: Message,
    /// The documents with changed content.
    pub changed_docs: Vec<DocIdDto>,
    /// The IRIs in the components before and after the change, sorted; empty when documents are added, which
    /// changes every IRI they hold.
    pub changed_iris: Vec<String>,
    /// Documents whose ontology IRI or version IRI changed.
    pub headers: Vec<DocIdDto>,
    /// Prefixes that were set, changed or removed, also those no command names (RDF/XML namespaces).
    pub prefixes: Vec<PrefixRef>,
    /// Documents whose source text changed, came or could not be prepared.
    pub texts: Vec<DocIdDto>,
    /// Documents written to their files.
    pub saved: Vec<DocIdDto>,
    /// Whether the current ontology changed.
    pub current_ontology: bool,
    /// The current ontology after the change; `None` if there is none (none chosen, or it was removed).
    pub current: Option<DocIdDto>,
    /// Documents added by loading.
    pub documents_added: Vec<DocIdDto>,
    /// Documents removed by closing the project or because their files are gone; their ids
    /// are never used again.
    pub documents_removed: Vec<DocIdDto>,
    /// Documents whose files were renamed, are gone or there again, or whose lock changed.
    pub documents_moved: Vec<DocIdDto>,
    /// Documents whose undo steps went because their files changed on disk, or because a step changed a document that
    /// left the project too: the UI shows it.
    pub undo_forgotten: Vec<DocIdDto>,
    /// The axioms whose rows changed: the UI patches only these.
    pub axioms: AxiomChanges,
    /// Whether every row may look different (new prefixes, declarations, imports, documents, a new current
    /// ontology): the UI loads its views anew instead of patching them. The core decides.
    pub rerender: bool,
    /// The source input that made the change, if any.
    pub input: Option<InputRef>,
}

/// The components a change added, removed or replaced; `replaced` includes those whose stale mark came or went,
/// since their rows change too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
pub struct AxiomChanges {
    /// New components.
    pub added: Vec<AxiomIdDto>,
    /// Removed components.
    pub removed: Vec<AxiomIdDto>,
    /// Components with a new value or a new stale mark.
    pub replaced: Vec<AxiomIdDto>,
}

/// A prefix of a document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PrefixRef {
    /// The document.
    pub doc: DocIdDto,
    /// The prefix name; `""` is the default prefix.
    pub prefix: String,
}

impl ModelChanged {
    /// The event of `changed`, which led from `before` to `after` under `label`.
    pub(crate) fn new(
        label: Message,
        changed: &ChangeSet,
        (before, before_sources): (&Snapshot, &Sources),
        (after, after_sources): (&Snapshot, &Sources),
        input: Option<InputRef>,
    ) -> ModelChanged {
        let mut iris = BTreeSet::new();
        let old = changed.removed.iter().chain(&changed.replaced);
        for comp in old.filter_map(|id| before.component(*id)) {
            iris.extend(component_iris(comp).into_iter().map(|iri| iri.to_string()));
        }
        let new = changed.added.iter().chain(&changed.replaced);
        for comp in new.filter_map(|id| after.component(*id)) {
            iris.extend(component_iris(comp).into_iter().map(|iri| iri.to_string()));
        }
        let docs = |set: &BTreeSet<model::DocId>| set.iter().copied().map(DocIdDto::from).collect();
        let mut replaced = changed.replaced.clone();
        for doc in &changed.texts {
            let stale = |sources: &Sources| -> BTreeSet<(model::AxiomKey, usize)> {
                sources.get(*doc).map_or_else(BTreeSet::new, |source| {
                    source
                        .stale_keys()
                        .filter_map(|key| source.stale(key).map(|b| (key, b.line(source.text()))))
                        .collect()
                })
            };
            let (old, new) = (stale(before_sources), stale(after_sources));
            for (key, _) in old.symmetric_difference(&new) {
                let id = AxiomId {
                    doc: *doc,
                    key: *key,
                };
                if !changed.added.contains(&id) && !changed.removed.contains(&id) {
                    replaced.insert(id);
                }
            }
        }
        let structural = |comp: &Comp| {
            matches!(
                comp.kind(),
                ComponentKind::DeclareClass
                    | ComponentKind::DeclareObjectProperty
                    | ComponentKind::DeclareDataProperty
                    | ComponentKind::DeclareAnnotationProperty
                    | ComponentKind::DeclareNamedIndividual
                    | ComponentKind::DeclareDatatype
                    | ComponentKind::Import
                    | ComponentKind::SubAnnotationPropertyOf
                    | ComponentKind::OntologyAnnotation
            )
        };
        let rerender = !changed.prefixes.is_empty()
            || !changed.headers.is_empty()
            || !changed.documents_added.is_empty()
            || !changed.documents_removed.is_empty()
            || !changed.moved.is_empty()
            || changed.current_ontology
            || changed
                .removed
                .iter()
                .chain(&changed.replaced)
                .filter_map(|id| before.component(*id))
                .chain(
                    changed
                        .added
                        .iter()
                        .chain(&changed.replaced)
                        .filter_map(|id| after.component(*id)),
                )
                .any(structural);
        let ids = |set: &BTreeSet<AxiomId>| set.iter().copied().map(AxiomIdDto::from).collect();
        ModelChanged {
            revision: after.revision().into(),
            label,
            changed_docs: docs(&changed.documents()),
            changed_iris: iris.into_iter().collect(),
            headers: docs(&changed.headers),
            prefixes: changed
                .prefixes
                .iter()
                .map(|(doc, prefix)| PrefixRef {
                    doc: (*doc).into(),
                    prefix: prefix.clone(),
                })
                .collect(),
            texts: docs(&changed.texts),
            saved: docs(&changed.saved),
            current_ontology: changed.current_ontology,
            current: after.current_ontology().map(DocIdDto::from),
            documents_added: docs(&changed.documents_added),
            documents_removed: docs(&changed.documents_removed),
            documents_moved: docs(&changed.moved),
            undo_forgotten: docs(&changed.undo_forgotten),
            axioms: AxiomChanges {
                added: ids(&changed.added),
                removed: ids(&changed.removed),
                replaced: ids(&replaced),
            },
            rerender,
            input,
        }
    }

    /// The revision as the model knows it.
    pub fn revision(&self) -> Revision {
        self.revision.into()
    }
}
