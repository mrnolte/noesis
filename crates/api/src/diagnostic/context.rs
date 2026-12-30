//! Analysis context: checked project documents, resolved imports and content languages.

use camino::Utf8Path;
use model::Snapshot;

use crate::project::{Origin, ProjectState};

/// The context of `snapshot` in `state`; excluded files remain available to import closures but are not checked.
pub(crate) fn context(state: &ProjectState, snapshot: &Snapshot) -> analysis::Context {
    let all = state.settings();
    let settings = all.diagnostics();
    let excluded = all.excluded_files();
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
        labels: label_properties(&all),
        unused_empty_prefix: all.get(&settings::options::DIAGNOSTICS_ALLOW_UNUSED_EMPTY_PREFIX),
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

/// The properties of labels: those the names of entities come from (`rendering.names`), in their order, so that the
/// rules about labels see the names the views show; names from no annotation (only the IRI) leave the usual label
/// properties.
fn label_properties(settings: &settings::Settings) -> analysis::names::LabelProperties {
    let mut properties: Vec<String> = Vec::new();
    for source in crate::view::Rendering::from_settings(settings).sources {
        if let crate::view::NameSource::Annotation { property, .. } = source
            && !properties.contains(&property)
        {
            properties.push(property);
        }
    }
    if properties.is_empty() {
        analysis::names::LabelProperties::default()
    } else {
        analysis::names::LabelProperties::new(properties)
    }
}
