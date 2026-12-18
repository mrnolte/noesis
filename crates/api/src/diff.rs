//! The structural diff of two files (`noesis diff`).

use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};
use model::{Comp, MatchStage, functional};

use crate::error::ApiError;
use crate::project::{OpenOptions, Project};

/// A component matched with a different new one by logical equality or source location.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedComponent {
    /// The old component in Functional Syntax.
    pub old: String,
    /// The new component in Functional Syntax.
    pub new: String,
    /// The stage that matched them: `logical` (only annotations differ) or `location`.
    pub stage: &'static str,
}

/// What changed between two versions of a document; components in Functional Syntax, each list sorted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffReport {
    /// The old file.
    pub old: Utf8PathBuf,
    /// The new file.
    pub new: Utf8PathBuf,
    /// Components in both.
    pub unchanged: usize,
    /// Components only in the old file.
    pub removed: Vec<String>,
    /// Components only in the new file.
    pub added: Vec<String>,
    /// Components matched with a changed one.
    pub changed: Vec<ChangedComponent>,
}

impl DiffReport {
    /// Whether the files hold the same components.
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.added.is_empty() && self.changed.is_empty()
    }
}

/// The structural diff of the ontology files `old` and `new`. Each is opened as a project of its own, with its import
/// closure and the user's settings `user` under its project's, so that both read as when opened in Noesis.
pub fn diff(
    old: &Utf8Path,
    new: &Utf8Path,
    options: &OpenOptions,
    user: &crate::UserSettings,
) -> Result<DiffReport, ApiError> {
    let old_project = Project::open_with(old, options, user)?;
    let new_project = Project::open_with(new, options, user)?;
    let old_doc = loaded(&old_project, old)?;
    let new_doc = loaded(&new_project, new)?;
    let new_components: Vec<Arc<Comp>> = new_doc
        .store()
        .iter()
        .map(|(_, comp)| Arc::new(comp.clone()))
        .collect();
    let diff = model::diff(old_doc.store(), new_components);
    let old_text = |comp: &Comp| functional(comp, old_doc.prefixes());
    let new_text = |comp: &Comp| functional(comp, new_doc.prefixes());
    let mut removed: Vec<String> = diff.removed.iter().map(|(_, c)| old_text(c)).collect();
    let mut added: Vec<String> = diff.added.iter().map(|c| new_text(c)).collect();
    let mut changed: Vec<ChangedComponent> = diff
        .changed
        .iter()
        .map(|c| ChangedComponent {
            old: old_text(&c.old),
            new: new_text(&c.new),
            stage: match c.stage {
                MatchStage::Logical => "logical",
                MatchStage::Location => "location",
            },
        })
        .collect();
    removed.sort();
    added.sort();
    changed.sort_by(|a, b| (&a.old, &a.new).cmp(&(&b.old, &b.new)));
    Ok(DiffReport {
        old: old.to_owned(),
        new: new.to_owned(),
        unchanged: diff.unchanged,
        removed,
        added,
        changed,
    })
}

fn loaded(project: &Project, path: &Utf8Path) -> Result<Arc<model::Document>, ApiError> {
    let info = project
        .document(path)
        .ok_or_else(|| ApiError::NotLoaded(path.to_owned()))?;
    project
        .snapshots()
        .latest()
        .document(info.id)
        .cloned()
        .ok_or_else(|| ApiError::NotLoaded(path.to_owned()))
}
