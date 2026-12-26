//! How messages and task titles name a document, a file and a project: one rule each.

use camino::Utf8Path;
use model::{DocId, Document, Snapshot};

use crate::message::{Message, msg};

/// The name of `document` in a message or task title: its file name, else its short name.
pub(crate) fn file_label(document: &Document) -> String {
    document
        .path()
        .file_name()
        .map_or_else(|| crate::view::document_name(document), str::to_owned)
}

/// [`file_label`] of the document `doc` of `snapshot`; a document that is gone is named by its id.
pub(crate) fn doc_label(snapshot: &Snapshot, doc: DocId) -> String {
    snapshot
        .document(doc)
        .map_or_else(|| doc.to_string(), |document| file_label(document))
}

/// The name of the file at `path` in a message or task title: its file name, else the path.
pub(crate) fn path_label(path: &Utf8Path) -> &str {
    path.file_name().unwrap_or(path.as_str())
}

/// The name a project in `target` has without one of its own: the name of the folder, or of the file opened as a
/// project of its own.
pub fn default_project_name(target: &Utf8Path) -> String {
    let target = resolver::absolute(target).unwrap_or_else(|_| target.to_owned());
    path_label(&target).to_owned()
}

/// The display name of the project in `target`: for a folder the name in its `.noesis/settings.toml`, else the
/// folder's; for a file the file's. A settings file that does not read is logged and gives the folder's name.
pub fn project_display_name(target: &Utf8Path) -> String {
    let own = default_project_name(target);
    if !target.is_dir() {
        return own;
    }
    crate::project::read_settings(None, Some(target))
        .get(&settings::options::PROJECT_NAME)
        .unwrap_or(own)
}

/// The title of the task group that opens the project in `target`, and of the step that adds it to the model.
pub(crate) fn open_task_title(target: &Utf8Path) -> Message {
    msg!("task-open", name = text(project_display_name(target)))
}

#[cfg(test)]
mod tests {
    use model::{Editable, Format, LoadOptions, Workspace, load};

    use super::*;

    fn snapshot_of(path: &str, text: &str) -> (Snapshot, DocId) {
        let options = LoadOptions {
            format: Some(Format::Functional),
            ..LoadOptions::default()
        };
        let parsed = load(text.as_bytes(), &options).unwrap_or_else(|e| panic!("{e}"));
        let mut workspace = Workspace::new();
        let mut change = workspace.change();
        let doc = change.add_document(path.into(), Editable::default(), parsed);
        (change.commit(), doc)
    }

    #[test]
    fn file_in_messages_is_named_alike() {
        let (snapshot, doc) = snapshot_of("a/pizza.ofn", "Ontology(<http://e/pizza>)");
        assert_eq!(doc_label(&snapshot, doc), "pizza.ofn");
        let (snapshot, doc) = snapshot_of("", "Ontology(<http://e/pizza.owl>)");
        assert_eq!(doc_label(&snapshot, doc), "pizza");
        assert_eq!(
            doc_label(&snapshot, DocId::from_raw(99)),
            DocId::from_raw(99).to_string()
        );
        assert_eq!(path_label(Utf8Path::new("a/b.ttl")), "b.ttl");
        assert_eq!(path_label(Utf8Path::new("/")), "/");
    }

    #[test]
    fn relative_project_is_named_after_its_folder() {
        let here = std::env::current_dir().unwrap_or_else(|e| panic!("{e}"));
        let folder = here
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_else(|| panic!("{}", here.display()));
        assert_eq!(project_display_name(Utf8Path::new(".")), folder);
        assert_eq!(
            open_task_title(Utf8Path::new(".")).english(),
            format!("Open {folder}")
        );
    }
}
