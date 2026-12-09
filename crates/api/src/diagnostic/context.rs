//! Analysis context: checked project documents, resolved imports and content languages.

use camino::Utf8Path;
use model::Snapshot;

use crate::project::{Origin, ProjectState};

/// The context of `snapshot` in `state`; excluded files remain available to import closures but are not checked.
pub(crate) fn context(state: &ProjectState, snapshot: &Snapshot) -> analysis::Context {
    let settings = state.diagnostic_settings();
    let excluded = state
        .settings_root()
        .map(|root| settings::project_excluded_files(root).unwrap_or_default())
        .unwrap_or_default();
    let checked = |path: &Utf8Path| {
        let key = settings::FileKey::of(&state.root, path);
        !key.is_inside() || !settings.excludes(key.as_str()) && !excluded.contains(&key)
    };
    let mut context = analysis::Context {
        project: state
            .documents
            .iter()
            .filter(|d| {
                matches!(d.origin, Origin::Project)
                    && snapshot.document(d.id).is_some()
                    && checked(&d.path)
            })
            .map(|d| d.id)
            .collect(),
        languages: state.project_languages.to_vec(),
        ..analysis::Context::default()
    };
    let graph = state.imports.graph(snapshot);
    for document in snapshot.documents() {
        let mut imports: Vec<analysis::Import> = graph
            .edges(document.id())
            .iter()
            .map(|edge| analysis::Import {
                iri: edge.iri.clone(),
                doc: edge.target,
            })
            .collect();
        imports.sort();
        context.imports.insert(document.id(), imports);
    }
    context
}
