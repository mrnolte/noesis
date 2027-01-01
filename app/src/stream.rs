//! The events of a core reach each of its windows as one numbered stream ([`CoreEvent`]). Tauri events are not queued
//! for a page that is not listening yet, and a window may miss one; with the numbers its page knows where its state
//! stands ([`StreamState`]) and asks again when a number is missing.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use api::dto::TaskEventDto;
use api::{
    DiagnosticsChanged, EntityIndexReady, EntriesFollowed, ExternallyChanged, FilesChanged,
    ImportsAsked, LanguageChanged, ModelChanged, NamesChanged, OrderChanged, ProjectRenamed,
    ProvisionalColors, SaveReport, SettingsChanged, TaskList,
};
use serde::Serialize;
use specta::Type;
use tauri_specta::Event;

/// An event of the core for one window: `seq` counts the events sent to that window, from 1 without a gap.
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct CoreEvent {
    /// The number of this event in the window's stream.
    pub seq: u64,
    /// What happened.
    pub event: CoreEventKind,
}

/// What happened in the core, as the UI hears it.
// Taken over from `api::Event` by move, one per change or task step: a box would only cost.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "type", content = "payload")]
pub enum CoreEventKind {
    /// The model changed: a transaction, undo, redo or loading.
    ModelChanged(ModelChanged),
    /// A task was queued, progressed or ended.
    TaskProgress(TaskEventDto),
    /// Documents with unsaved changes whose files changed on disk; the user decides.
    ExternallyChanged(ExternallyChanged),
    /// Saving by itself left documents unsaved.
    AutoSaveFailed(SaveReport),
    /// Folders of the project whose entries may have changed.
    FilesChanged(FilesChanged),
    /// The project's display name now.
    ProjectRenamed(ProjectRenamed),
    /// The entity index was built: open views fetch names and titles again.
    EntityIndexReady(EntityIndexReady),
    /// Views fetch the diagnostics of their documents again.
    DiagnosticsChanged(DiagnosticsChanged),
    /// The settings name entities in another way: trees and views show their names again.
    NamesChanged(NamesChanged),
    /// The settings order rows in another way: views show theirs again.
    OrderChanged(OrderChanged),
    /// Views that say how old the copies of web imports are ask again.
    ImportsAsked(ImportsAsked),
    /// The ontology view asks for the expressivity and profiles again.
    LanguageChanged(LanguageChanged),
    /// The source view of a document being mapped asks for its colors again.
    ProvisionalColors(ProvisionalColors),
    /// The settings entries of moved files followed them, or could not.
    EntriesFollowed(EntriesFollowed),
    /// The value of options changed.
    SettingsChanged(SettingsChanged),
}

impl CoreEventKind {
    /// The name of its kind, for the log.
    pub fn name(&self) -> &'static str {
        match self {
            CoreEventKind::ModelChanged(_) => "ModelChanged",
            CoreEventKind::TaskProgress(_) => "TaskProgress",
            CoreEventKind::ExternallyChanged(_) => "ExternallyChanged",
            CoreEventKind::AutoSaveFailed(_) => "AutoSaveFailed",
            CoreEventKind::FilesChanged(_) => "FilesChanged",
            CoreEventKind::ProjectRenamed(_) => "ProjectRenamed",
            CoreEventKind::EntityIndexReady(_) => "EntityIndexReady",
            CoreEventKind::DiagnosticsChanged(_) => "DiagnosticsChanged",
            CoreEventKind::NamesChanged(_) => "NamesChanged",
            CoreEventKind::OrderChanged(_) => "OrderChanged",
            CoreEventKind::ImportsAsked(_) => "ImportsAsked",
            CoreEventKind::LanguageChanged(_) => "LanguageChanged",
            CoreEventKind::ProvisionalColors(_) => "ProvisionalColors",
            CoreEventKind::EntriesFollowed(_) => "EntriesFollowed",
            CoreEventKind::SettingsChanged(_) => "SettingsChanged",
        }
    }

    /// Whether the tool and editor windows of the project hear it too; save questions and followed entries stay with
    /// the project window. Progress is shared: [`StreamState`] gives every window the running tasks.
    pub fn shared(&self) -> bool {
        matches!(
            self,
            CoreEventKind::ModelChanged(_)
                | CoreEventKind::TaskProgress(_)
                | CoreEventKind::FilesChanged(_)
                | CoreEventKind::ProjectRenamed(_)
                | CoreEventKind::EntityIndexReady(_)
                | CoreEventKind::DiagnosticsChanged(_)
                | CoreEventKind::NamesChanged(_)
                | CoreEventKind::OrderChanged(_)
                | CoreEventKind::ImportsAsked(_)
                | CoreEventKind::LanguageChanged(_)
                | CoreEventKind::ProvisionalColors(_)
                | CoreEventKind::SettingsChanged(_)
        )
    }
}

impl From<api::Event> for CoreEventKind {
    fn from(event: api::Event) -> CoreEventKind {
        match event {
            api::Event::ModelChanged(e) => CoreEventKind::ModelChanged(e),
            api::Event::TaskProgress(e) => CoreEventKind::TaskProgress(e),
            api::Event::ExternallyChanged(e) => CoreEventKind::ExternallyChanged(e),
            api::Event::AutoSaveFailed(e) => CoreEventKind::AutoSaveFailed(e),
            api::Event::FilesChanged(e) => CoreEventKind::FilesChanged(e),
            api::Event::ProjectRenamed(e) => CoreEventKind::ProjectRenamed(e),
            api::Event::EntityIndexReady(e) => CoreEventKind::EntityIndexReady(e),
            api::Event::DiagnosticsChanged(e) => CoreEventKind::DiagnosticsChanged(e),
            api::Event::NamesChanged(e) => CoreEventKind::NamesChanged(e),
            api::Event::OrderChanged(e) => CoreEventKind::OrderChanged(e),
            api::Event::ImportsAsked(e) => CoreEventKind::ImportsAsked(e),
            api::Event::LanguageChanged(e) => CoreEventKind::LanguageChanged(e),
            api::Event::ProvisionalColors(e) => CoreEventKind::ProvisionalColors(e),
            api::Event::EntriesFollowed(e) => CoreEventKind::EntriesFollowed(e),
            api::Event::SettingsChanged(e) => CoreEventKind::SettingsChanged(e),
        }
    }
}

/// Where the stream of a window stands: the number of the last event sent to it, and the state of the core no older
/// than that event. Events up to `seq` are in this state; the page applies only later ones.
#[derive(Clone, Debug, Serialize, Type)]
pub struct StreamState {
    /// The number of the last event sent to the window; 0 before the first.
    pub seq: u64,
    /// The running tasks.
    pub tasks: TaskList,
    /// For a project window, the settings entries that followed moved files and can still be taken back: an event
    /// the window missed cannot offer it any more.
    pub followed: Option<EntriesFollowed>,
}

/// The number of the last event sent to each window, by label, for the app's life: a window opened again under its
/// label goes on counting, so that a page which read the state while the old window was still there never takes a
/// new event for an old one. An entry is a number per label ever used.
#[derive(Default)]
pub struct Streams(Mutex<HashMap<String, u64>>);

impl Streams {
    /// The number of the next event for the window `label`.
    pub fn next(&self, label: &str) -> u64 {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let seq = last.entry(label.to_owned()).or_default();
        *seq += 1;
        *seq
    }

    /// The number of the last event sent to the window `label`; 0 before the first. Read before the state of the core,
    /// every event up to it is in that state: the core changes its state before it sends the event. An event the state
    /// holds may still come after it, with a later number; applying it again changes nothing that lasts, a later event
    /// of the same task or document follows it.
    pub fn last(&self, label: &str) -> u64 {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(label)
            .copied()
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_window_counts_its_own_events_from_one() {
        let streams = Streams::default();
        assert_eq!(streams.last("main"), 0);
        assert_eq!(streams.next("main"), 1);
        assert_eq!(streams.next("main"), 2);
        assert_eq!(streams.next("tool-main-entities"), 1);
        assert_eq!(streams.last("main"), 2);
        assert_eq!(streams.last("tool-main-entities"), 1);
    }

    #[test]
    fn progress_reaches_the_tool_and_editor_windows() {
        let finished = CoreEventKind::TaskProgress(TaskEventDto::Finished {
            id: api::dto::TaskIdDto(1),
            end: api::dto::TaskEndDto::Done,
        });
        assert!(finished.shared());
    }

    #[test]
    fn followed_entries_stay_with_the_project_window() {
        let files = CoreEventKind::from(api::Event::FilesChanged(FilesChanged {
            folders: vec![],
            removed: vec![],
        }));
        assert!(files.shared());
        let followed = CoreEventKind::EntriesFollowed(EntriesFollowed {
            id: 1,
            token: None,
            moves: vec![],
            error: None,
        });
        assert!(!followed.shared());
    }
}
