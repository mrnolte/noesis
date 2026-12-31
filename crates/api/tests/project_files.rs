//! Files made and deleted in the Project tool window, with undo and redo in one history.
//! Deleted files go to a folder trash in a temporary folder, never the system's.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use api::dto::{CommandDto, TransactionDto};
use api::fileops::{NewFileApplied, NewFileDto, NewFileFormat, NewFileKind};
use api::refactor::CheckCode;
use api::trash::{FolderTrash, RestoreError, Trash, TrashError, TrashProblem, TrashedItem};
use api::{Core, CoreOptions, OpenOptions};
use camino::{Utf8Path, Utf8PathBuf};

const GUARD: Duration = Duration::from_secs(20);

const O_TTL: &str = r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix : <http://example.org/o#> .

<http://example.org/o> a owl:Ontology .

:A a owl:Class .
:B a owl:Class .
"#;

/// Imports o and uses its class A.
const USER_TTL: &str = r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://example.org/user> a owl:Ontology ;
    owl:imports <http://example.org/o> .

<http://example.org/user#C> a owl:Class ;
    rdfs:subClassOf <http://example.org/o#A> .
"#;

struct Open {
    core: Core,
    root: Utf8PathBuf,
    trash: Arc<FolderTrash>,
    _dirs: (tempfile::TempDir, tempfile::TempDir),
}

fn open(files: &[(&str, &str)]) -> Open {
    open_with(files, true)
}

/// A project of `files`, opened by a core whose steps on files delete into a trash folder of the test, or with
/// `trash` false into memory.
fn open_with(files: &[(&str, &str)], trash: bool) -> Open {
    open_as(files, trash, "")
}

/// [`open_with`] for a user whose settings file holds `user`.
fn open_as(files: &[(&str, &str)], trash: bool, user: &str) -> Open {
    let wrap = |folder: Arc<FolderTrash>| folder as Arc<dyn Trash>;
    open_trash(files, trash.then_some(&wrap), user)
}

/// [`open_as`] with the trash folder of the test behind `wrap`, which may make it misbehave.
fn open_trash(
    files: &[(&str, &str)],
    wrap: Option<&dyn Fn(Arc<FolderTrash>) -> Arc<dyn Trash>>,
    user: &str,
) -> Open {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("{}", p.display()));
    let root = api::absolute_path(&root).unwrap_or_else(|e| panic!("{e}"));
    for (name, text) in files {
        let path = root.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
        }
        fs::write(&path, text).unwrap_or_else(|e| panic!("{e}"));
    }
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let folder_trash = Arc::new(FolderTrash::new(
        Utf8PathBuf::from_path_buf(cache.path().join("trash"))
            .unwrap_or_else(|p| panic!("{}", p.display())),
    ));
    let user_file = Utf8PathBuf::from_path_buf(cache.path().join("settings.toml"))
        .unwrap_or_else(|p| panic!("{}", p.display()));
    fs::write(&user_file, user).unwrap_or_else(|e| panic!("{e}"));
    let core = Core::with(CoreOptions {
        trash: wrap.map(|wrap| wrap(Arc::clone(&folder_trash))),
        user_settings: api::UserSettings::at(user_file),
        ..CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("{e}"));
    core.open_project(
        &root,
        &OpenOptions {
            offline: true,
            cache: Some(
                Utf8PathBuf::from_path_buf(cache.path().join("cache"))
                    .unwrap_or_else(|p| panic!("{}", p.display())),
            ),
            ..OpenOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("open: {e}"));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    Open {
        core,
        root,
        trash: folder_trash,
        _dirs: (dir, cache),
    }
}

fn files(open: &Open) -> Vec<String> {
    let mut names: Vec<String> = open
        .core
        .project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .documents
        .iter()
        .filter_map(|d| {
            d.path
                .path()
                .strip_prefix(&open.root)
                .ok()
                .map(ToString::to_string)
        })
        .collect();
    names.sort();
    names
}

fn new(kind: NewFileKind, folder: &str, name: &str) -> NewFileDto {
    NewFileDto {
        kind,
        folder: folder.to_owned(),
        name: name.to_owned(),
        format: None,
        ontology_iri: None,
        set_current: false,
    }
}

/// Makes the file `request` as its preview shows it.
fn make(core: &Core, request: &NewFileDto) -> Result<NewFileApplied, api::ApiError> {
    let preview = core.preview_new_file(request)?;
    core.new_file(request, &preview.key)
}

#[test]
fn a_late_delete_does_not_enter_the_next_projects_history() {
    use camino::Utf8Path;

    struct PausedTrash(FolderTrash);
    impl Trash for PausedTrash {
        fn trash(&self, path: &Utf8Path) -> Result<TrashedItem, TrashError> {
            let item = self.0.trash(path)?;
            tasks::pause::point("trash.moved");
            Ok(item)
        }

        fn restore(&self, item: &TrashedItem, to: &Utf8Path) -> Result<(), RestoreError> {
            self.0.restore(item, to)
        }
    }

    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let root = Utf8Path::from_path(dir.path()).unwrap_or_else(|| panic!("non-UTF-8 path"));
    let core = Core::with(CoreOptions {
        trash: Some(Arc::new(PausedTrash(FolderTrash::new(root.join("trash"))))),
        ..CoreOptions::default()
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let open_project = |name: &str| {
        let path = root.join(name);
        fs::create_dir(&path).unwrap_or_else(|e| panic!("{e}"));
        fs::write(path.join("o.ttl"), O_TTL).unwrap_or_else(|e| panic!("{e}"));
        fs::write(path.join("notes.md"), name).unwrap_or_else(|e| panic!("{e}"));
        core.open_project(
            &path,
            &OpenOptions {
                offline: true,
                cache: Some(root.join("cache")),
                ..OpenOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
        core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    };
    open_project("first");
    let hold = tasks::pause::hold("trash.moved");
    let deleting = {
        let core = core.clone();
        std::thread::spawn(move || delete_shown(&core, &["notes.md".to_owned()]))
    };
    assert!(hold.reached(std::time::Duration::from_secs(20)));
    assert!(!root.join("first/notes.md").exists());
    core.close_project(&api::CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    open_project("second");
    let depth = || core.undo_state().unwrap_or_else(|e| panic!("{e}")).undo_len;
    assert_eq!(depth(), 0);
    hold.release();
    let result = deleting
        .join()
        .unwrap_or_else(|_| panic!("delete panicked"));
    assert_eq!(
        fs::read_to_string(root.join("second/notes.md")).unwrap_or_default(),
        "second"
    );
    assert_eq!(depth(), 0, "old deletion entered new history: {result:?}");
    // The file is gone from the first project, and the answer says the step cannot be undone.
    assert!(!root.join("first/notes.md").exists());
    let err = result.err().map(|e| e.to_string()).unwrap_or_default();
    assert!(err.contains("cannot be undone"), "{err}");
    // A step of the second project is undone as usual.
    delete_shown(&core, &["notes.md".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(depth(), 1);
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fs::read_to_string(root.join("second/notes.md")).unwrap_or_default(),
        "second"
    );
    assert_eq!(depth(), 0);
}

#[test]
fn new_file_kinds_undo_redo() {
    let open = open(&[("o.ttl", O_TTL)]);
    // An ontology in each format loads with its ontology IRI.
    for (format, ext) in [
        (NewFileFormat::Turtle, "ttl"),
        (NewFileFormat::RdfXml, "owl"),
        (NewFileFormat::Functional, "ofn"),
        (NewFileFormat::Manchester, "omn"),
        (NewFileFormat::OwlXml, "owx"),
    ] {
        let request = NewFileDto {
            format: Some(format),
            ..new(NewFileKind::Ontology, "", &format!("n{ext}"))
        };
        let preview = open
            .core
            .preview_new_file(&request)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(preview.path, format!("n{ext}.{ext}"));
        // The folder of the current ontology's IRI with the name.
        assert_eq!(
            preview.suggested_iri.as_deref(),
            Some(format!("http://example.org/n{ext}").as_str())
        );
        let made = make(&open.core, &request).unwrap_or_else(|e| panic!("{format:?}: {e}"));
        assert!(made.doc.is_some(), "{format:?} loads");
        let doc = made.doc.unwrap_or_else(|| panic!("doc"));
        let view = open
            .core
            .view_document(doc.into())
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            view.ontology_iri.as_deref(),
            Some(format!("http://example.org/n{ext}").as_str())
        );
    }
    assert_eq!(files(&open).len(), 6);
    // Undo of the last one: file and document go; redo: back.
    assert_eq!(
        open.core
            .undo_state()
            .unwrap_or_else(|e| panic!("{e}"))
            .undo
            .map(|m| m.english())
            .as_deref(),
        Some("New Ontology nowx.owx")
    );
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!open.root.join("nowx.owx").exists());
    assert_eq!(files(&open).len(), 5);
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(open.root.join("nowx.owx").exists());
    assert_eq!(files(&open).len(), 6);
    // A folder, a text file in it, a catalog.
    make(&open.core, &new(NewFileKind::Folder, "", "docs")).unwrap_or_else(|e| panic!("{e}"));
    make(&open.core, &new(NewFileKind::Text, "docs", "notes.md")).unwrap_or_else(|e| panic!("{e}"));
    make(&open.core, &new(NewFileKind::Catalog, "", "catalog-v001"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(open.root.join("docs/notes.md").is_file());
    assert!(
        fs::read_to_string(open.root.join("catalog-v001.xml"))
            .unwrap_or_default()
            .contains("<catalog")
    );
    // Taken names are refused.
    let taken = open
        .core
        .preview_new_file(&new(NewFileKind::Folder, "", "docs"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(taken.checks.iter().any(|c| c.blocker), "{taken:?}");
    // A text file edited after it was made comes back edited with redo.
    fs::write(open.root.join("docs/notes.md"), "edited").unwrap_or_else(|e| panic!("{e}"));
    open.core.undo().unwrap_or_else(|e| panic!("{e}")); // catalog
    open.core.undo().unwrap_or_else(|e| panic!("{e}")); // notes.md
    assert!(!open.root.join("docs/notes.md").exists());
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fs::read_to_string(open.root.join("docs/notes.md")).unwrap_or_default(),
        "edited"
    );
}

/// Each finding says what it is by its code; its text is only for the user.
#[test]
fn new_file_checks_carry_their_code() {
    let open = open(&[("o.ttl", O_TTL)]);
    let codes = |kind, name: &str| {
        open.core
            .preview_new_file(&new(kind, "", name))
            .unwrap_or_else(|e| panic!("{e}"))
            .checks
            .iter()
            .map(|c| (c.code, c.blocker))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        codes(NewFileKind::Text, " "),
        [(CheckCode::NameMissing, true)]
    );
    assert_eq!(
        codes(NewFileKind::Text, "a/b"),
        [(CheckCode::NameInvalid, true)]
    );
    assert_eq!(
        codes(NewFileKind::Text, "o.ttl"),
        [(CheckCode::Exists, true)]
    );
    assert!(codes(NewFileKind::Text, "notes.md").is_empty());
}

#[test]
fn new_ontology_becomes_current() {
    let open = open(&[("o.ttl", O_TTL)]);
    let made = make(
        &open.core,
        &NewFileDto {
            set_current: true,
            ontology_iri: Some("http://example.org/fresh".to_owned()),
            ..new(NewFileKind::Ontology, "", "fresh")
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        open.core
            .project_info()
            .unwrap_or_else(|e| panic!("{e}"))
            .current,
        made.doc
    );
}

/// Makes `file` the current ontology, as another window would.
fn set_current(open: &Open, file: &str) {
    let path = open.root.join(file);
    let info = open.core.project_info().unwrap_or_else(|e| panic!("{e}"));
    let doc = info
        .documents
        .iter()
        .find(|d| d.path.path() == path)
        .map(|d| d.id);
    open.core
        .execute(TransactionDto {
            label: api::foreign("Set Working Ontology"),
            commands: vec![CommandDto::SetCurrentOntology {
                doc: doc.map(Into::into),
            }],
            expected: open.core.snapshots().latest().revision().into(),
        })
        .unwrap_or_else(|e| panic!("{e}"));
}

const ELSEWHERE_TTL: &str = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n\
                             <http://elsewhere.org/x/e> a owl:Ontology .\n";

#[test]
fn a_new_ontology_gets_the_iri_its_preview_showed() {
    let open = open(&[("o.ttl", O_TTL), ("e.ttl", ELSEWHERE_TTL)]);
    set_current(&open, "o.ttl");
    let request = new(NewFileKind::Ontology, "", "fresh");
    let preview = || {
        open.core
            .preview_new_file(&request)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let shown = preview();
    assert_eq!(
        shown.suggested_iri.as_deref(),
        Some("http://example.org/fresh")
    );
    set_current(&open, "e.ttl");
    let depth = || {
        open.core
            .undo_state()
            .unwrap_or_else(|e| panic!("{e}"))
            .undo_len
    };
    let before = depth();
    let refused = open.core.new_file(&request, &shown.key);
    assert!(
        matches!(refused, Err(api::ApiError::PreviewChanged)),
        "{refused:?}"
    );
    assert!(!open.root.join("fresh.ttl").exists());
    assert_eq!(depth(), before);
    let now = preview();
    let made = open
        .core
        .new_file(&request, &now.key)
        .unwrap_or_else(|e| panic!("{e}"));
    let doc = made.doc.unwrap_or_else(|| panic!("not loaded"));
    let view = open
        .core
        .view_document(doc.into())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        view.ontology_iri.as_deref(),
        Some("http://elsewhere.org/x/fresh")
    );
    assert_eq!(view.ontology_iri, now.suggested_iri);

    // An IRI the user wrote does not depend on the current ontology.
    let written = NewFileDto {
        ontology_iri: Some(" http://example.org/mine ".to_owned()),
        ..new(NewFileKind::Ontology, "", "mine")
    };
    let shown = open
        .core
        .preview_new_file(&written)
        .unwrap_or_else(|e| panic!("{e}"));
    set_current(&open, "o.ttl");
    open.core
        .new_file(&written, &shown.key)
        .unwrap_or_else(|e| panic!("{e}"));
    let text = fs::read_to_string(open.root.join("mine.ttl")).unwrap_or_default();
    assert!(text.contains("<http://example.org/mine>"), "{text}");
}

#[test]
fn a_new_file_whose_place_was_taken_since_its_preview_is_previewed_again() {
    let open = open(&[("o.ttl", O_TTL)]);
    let request = new(NewFileKind::Text, "", "notes.md");
    let preview = || {
        open.core
            .preview_new_file(&request)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let shown = preview();
    fs::write(open.root.join("notes.md"), "theirs").unwrap_or_else(|e| panic!("{e}"));
    let refused = open.core.new_file(&request, &shown.key);
    assert!(
        matches!(refused, Err(api::ApiError::PreviewChanged)),
        "{refused:?}"
    );
    let now = preview();
    assert_eq!(now.checks[0].code, CheckCode::Exists);
    // Also what the preview shows blocks it.
    let refused = open.core.new_file(&request, &now.key);
    assert!(
        matches!(refused, Err(api::ApiError::Invalid(_))),
        "{refused:?}"
    );
    assert_eq!(
        fs::read_to_string(open.root.join("notes.md")).unwrap_or_default(),
        "theirs"
    );
}

/// A catalog that sends each `http://example.org/<name>` to `<name>.ttl`.
fn catalog_of(names: &[&str]) -> String {
    let entries: String = names
        .iter()
        .map(|name| format!("    <uri name=\"http://example.org/{name}\" uri=\"{name}.ttl\"/>\n"))
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
        <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n{entries}</catalog>\n"
    )
}

/// An ontology `http://example.org/<name>` that imports others of these names.
fn importing(name: &str, imports: &[&str]) -> String {
    let imports: String = imports
        .iter()
        .map(|import| {
            format!("<http://example.org/{name}> owl:imports <http://example.org/{import}> .\n")
        })
        .collect();
    format!(
        "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n<http://example.org/{name}> a owl:Ontology .\n{imports}"
    )
}

/// `notes` in English and German.
fn worded(notes: &[api::Message]) -> [Vec<String>; 2] {
    api::Language::ALL.map(|language| {
        notes
            .iter()
            .map(|note| note.plain(language, |path| path.to_string()))
            .collect()
    })
}

#[test]
fn the_imports_a_deletion_affects_are_counted_in_whole_sentences() {
    let catalog = catalog_of(&["o", "p"]);
    let (o, p) = (importing("o", &[]), importing("p", &[]));
    for (importers, english, german) in [
        (
            &[("a", &["o"][..])][..],
            "1 import in 1 ontology depends on it. Noesis will try to resolve it again after deletion.",
            "1 Import in 1 Ontologie hängt davon ab. Nach dem Löschen versucht Noesis, ihn erneut aufzulösen.",
        ),
        (
            &[("a", &["o", "p"])],
            "2 imports in 1 ontology depend on it. Noesis will try to resolve them again after deletion.",
            "2 Importe in 1 Ontologie hängen davon ab. Nach dem Löschen versucht Noesis, sie erneut aufzulösen.",
        ),
        (
            &[("a", &["o", "p"]), ("b", &["o"])],
            "3 imports in 2 ontologies depend on it. Noesis will try to resolve them again after deletion.",
            "3 Importe in 2 Ontologien hängen davon ab. Nach dem Löschen versucht Noesis, sie erneut aufzulösen.",
        ),
    ] {
        let importers: Vec<_> = importers
            .iter()
            .map(|(name, imports)| (format!("{name}.ttl"), importing(name, imports)))
            .collect();
        let mut files = vec![
            ("catalog-v001.xml", catalog.as_str()),
            ("o.ttl", &o),
            ("p.ttl", &p),
        ];
        files.extend(
            importers
                .iter()
                .map(|(name, text)| (name.as_str(), text.as_str())),
        );
        let open = open(&files);
        let preview = open
            .core
            .preview_delete_files(&["catalog-v001.xml".to_owned()])
            .unwrap_or_else(|e| panic!("{e}"));
        let [en, de] = worded(&preview.files[0].notes);
        assert!(en.iter().any(|note| note == english), "{en:?}");
        assert!(de.iter().any(|note| note == german), "{de:?}");
    }
}

/// Of a folder, the imports into it are counted once, also those that a catalog in it sends to a file in it; each stands
/// in the details, and nowhere twice.
#[test]
fn a_deleted_folder_counts_each_import_once() {
    let (o, p) = (importing("o", &[]), importing("p", &["o"]));
    let (a, b) = (importing("a", &["o", "p"]), importing("b", &["o"]));
    let first = catalog_of(&[]).replace(
        "</catalog>",
        "    <nextCatalog catalog=\"sub/catalog-v001.xml\"/>\n</catalog>",
    );
    let open = open(&[
        ("catalog-v001.xml", &first),
        ("sub/catalog-v001.xml", &catalog_of(&["o"])),
        ("sub/o.ttl", &o),
        ("sub/p.ttl", &p),
        ("a.ttl", &a),
        ("b.ttl", &b),
    ]);
    let catalog = open
        .core
        .preview_delete_files(&["sub/catalog-v001.xml".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    let [details, _] = worded(&catalog.files[0].details);
    assert!(
        details[0].contains("a.ttl, b.ttl") && details[0].contains("resolves through it"),
        "{details:?}"
    );
    let preview = open
        .core
        .preview_delete_files(&["sub".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    let folder = &preview.files[0];
    let [notes, _] = worded(&folder.notes);
    assert_eq!(
        notes,
        [
            "It holds 3 files.",
            "3 imports in 2 ontologies depend on it. Noesis will try to resolve them again after deletion.",
        ]
    );
    let [details, _] = worded(&folder.details);
    assert_eq!(
        details,
        [
            "o.ttl: a.ttl, b.ttl import it (http://example.org/o); the import will be resolved anew, from the web or not at all.",
            "p.ttl: a.ttl imports it (http://example.org/p); the import will be resolved anew, from the web or not at all.",
        ]
    );
}

#[test]
fn an_imported_ontology_has_a_summary_and_details() {
    let open = open(&[("o.ttl", O_TTL), ("user.ttl", USER_TTL)]);
    let preview = open
        .core
        .preview_delete_files(&["o.ttl".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    let [notes, _] = worded(&preview.files[0].notes);
    assert!(
        notes
            .iter()
            .any(|n| n.starts_with("1 import in 1 ontology depends on it.")),
        "{notes:?}"
    );
    assert!(notes.iter().all(|n| !n.contains("user.ttl")), "{notes:?}");
    let [details, _] = worded(&preview.files[0].details);
    assert_eq!(details.len(), 1, "{details:?}");
    assert!(details[0].starts_with("user.ttl imports it"), "{details:?}");
}

/// The numbers may stay while another ontology is affected: the preview the user saw is out of date all the same.
#[test]
fn a_changed_detail_asks_again() {
    let importer = |imports| importing("a", imports);
    let open = open(&[
        ("o.ttl", O_TTL),
        ("a.ttl", &importer(&["o"])),
        ("b.ttl", &importing("b", &[])),
    ]);
    let paths = ["o.ttl".to_owned()];
    let preview = || {
        open.core
            .preview_delete_files(&paths)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let shown = preview();
    let (a, b) = (open.root.join("a.ttl"), open.root.join("b.ttl"));
    fs::write(&a, importer(&[])).unwrap_or_else(|e| panic!("{e}"));
    fs::write(&b, importing("b", &["o"])).unwrap_or_else(|e| panic!("{e}"));
    open.core
        .reload(&[a, b], &api::ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let now = preview();
    assert_eq!(now.files[0].notes, shown.files[0].notes);
    assert_ne!(now.files[0].details, shown.files[0].details);
    let refused = open.core.delete_files(&paths, &shown.key);
    assert!(
        matches!(refused, Err(api::ApiError::PreviewChanged)),
        "{refused:?}"
    );
    assert!(open.root.join("o.ttl").exists());
}

#[test]
fn delete_files_consequences() {
    let open = open(&[
        ("o.ttl", O_TTL),
        ("user.ttl", USER_TTL),
        ("notes.md", "hello"),
    ]);
    let preview = open
        .core
        .preview_delete_files(&["o.ttl".to_owned(), "notes.md".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(preview.checks.is_empty(), "{preview:?}");
    let o = &preview.files[0];
    let all = o
        .notes
        .iter()
        .map(|n| n.english())
        .collect::<Vec<_>>()
        .join("\n");
    // From its role: the entity user.ttl uses, the import that resolves to it.
    assert!(all.contains("declares 2 entities"), "{all}");
    assert!(all.contains("undeclared") && all.contains("A"), "{all}");
    assert!(all.contains("1 import in 1 ontology"), "{all}");
    let alone: Vec<_> = preview.files[1].notes.iter().map(|n| n.english()).collect();
    assert_eq!(alone, ["No other file depends on it."]);
    // Deleting user.ttl too: o's entities are no longer used elsewhere.
    let both = open
        .core
        .preview_delete_files(&["o.ttl".to_owned(), "user.ttl".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        !both.files[0]
            .notes
            .iter()
            .map(|n| n.english())
            .collect::<Vec<_>>()
            .join("\n")
            .contains("undeclared"),
        "{both:?}"
    );
    // Not in the project.
    let outside = open
        .core
        .preview_delete_files(&["../x".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(outside.checks.iter().any(|c| c.blocker));
}

#[test]
fn delete_ontology_file_undo_restores_document() {
    let open = open(&[("o.ttl", O_TTL), ("user.ttl", USER_TTL)]);
    let label = delete_shown(&open.core, &["o.ttl".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(label.english(), "Delete o.ttl");
    assert!(!open.root.join("o.ttl").exists());
    assert_eq!(files(&open), vec!["user.ttl"]);
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fs::read_to_string(open.root.join("o.ttl")).unwrap_or_default(),
        O_TTL
    );
    assert_eq!(files(&open), vec!["o.ttl", "user.ttl"]);
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(files(&open), vec!["user.ttl"]);
}

#[test]
fn file_steps_keep_their_place_among_model_steps() {
    let open = open(&[("o.ttl", O_TTL), ("p/x.md", "x")]);
    let info = open.core.project_info().unwrap_or_else(|e| panic!("{e}"));
    let doc = info.documents[0].id;
    let prefix = |name: &str| {
        open.core
            .execute(TransactionDto {
                label: api::foreign(format!("Prefix {name}")),
                commands: vec![CommandDto::SetPrefix {
                    doc: doc.into(),
                    prefix: name.to_owned(),
                    namespace: format!("http://example.org/{name}#"),
                }],
                expected: open.core.snapshots().latest().revision().into(),
            })
            .unwrap_or_else(|e| panic!("{e}"));
    };
    prefix("a");
    delete_shown(&open.core, &["p".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
    prefix("b");
    let undo = |expected: &str| {
        assert_eq!(
            open.core
                .undo_state()
                .unwrap_or_else(|e| panic!("{e}"))
                .undo
                .map(|m| m.english())
                .as_deref(),
            Some(expected)
        );
        open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    };
    undo("Prefix b");
    assert!(!open.root.join("p").exists());
    undo("Delete p");
    assert_eq!(
        fs::read_to_string(open.root.join("p/x.md")).unwrap_or_default(),
        "x"
    );
    undo("Prefix a");
    // A path taken meanwhile: undo refuses and the step stays.
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!open.root.join("p").exists());
    fs::create_dir_all(open.root.join("p")).unwrap_or_else(|e| panic!("{e}"));
    assert!(open.core.undo().is_err(), "p is taken");
    assert_eq!(
        open.core
            .undo_state()
            .unwrap_or_else(|e| panic!("{e}"))
            .undo
            .map(|m| m.english())
            .as_deref(),
        Some("Delete p")
    );
}

#[test]
fn delete_catalog_undo_redo() {
    let catalog = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
        <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n    \
        <uri name=\"http://example.org/o\" uri=\"o.ttl\"/>\n</catalog>\n";
    let open = open(&[
        ("o.ttl", O_TTL),
        ("user.ttl", USER_TTL),
        ("catalog-v001.xml", catalog),
    ]);
    let preview = open
        .core
        .preview_delete_files(&["catalog-v001.xml".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(preview.files[0].kind, api::files::FileEntryKind::Catalog);
    let notes = preview.files[0]
        .notes
        .iter()
        .chain(&preview.files[0].details)
        .map(|n| n.english())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        notes.contains("1 import in 1 ontology")
            && notes.contains("http://example.org/o in user.ttl resolves through it"),
        "{notes}"
    );
    delete_shown(&open.core, &["catalog-v001.xml".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
    assert!(!open.root.join("catalog-v001.xml").exists());
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fs::read_to_string(open.root.join("catalog-v001.xml")).unwrap_or_default(),
        catalog
    );
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!open.root.join("catalog-v001.xml").exists());
}

#[test]
fn delete_files_to_trash_undo_restores() {
    let open = open(&[
        ("o.ttl", O_TTL),
        ("docs/notes.md", "hello"),
        ("docs/a/b.md", "b"),
    ]);
    let preview = open
        .core
        .preview_delete_files(&["o.ttl".to_owned(), "docs".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(preview.trash);
    delete_shown(&open.core, &["o.ttl".to_owned(), "docs".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!open.root.join("o.ttl").exists());
    assert!(!open.root.join("docs").exists());
    assert_eq!(open.trash.items().len(), 2, "both in the trash");
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fs::read_to_string(open.root.join("o.ttl")).unwrap_or_default(),
        O_TTL
    );
    assert_eq!(
        fs::read_to_string(open.root.join("docs/a/b.md")).unwrap_or_default(),
        "b"
    );
    assert!(open.trash.items().is_empty(), "back from the trash");
    assert_eq!(files(&open), vec!["o.ttl"]);
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!open.root.join("docs").exists());
    assert_eq!(open.trash.items().len(), 2, "in the trash again");
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(open.root.join("docs/notes.md").exists());
}

#[test]
fn files_removed_by_a_step_go_to_the_trash_given_at_creation() {
    let open = open(&[("o.ttl", O_TTL), ("notes.md", "hello")]);
    let preview = open
        .core
        .preview_delete_files(&["notes.md".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(preview.trash);
    delete_shown(&open.core, &["notes.md".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(open.trash.items().len(), 1);
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(open.trash.items().is_empty());
    assert!(open.root.join("notes.md").exists());
}

/// What the events since the last call said a step took away.
fn removed(events: &std::sync::mpsc::Receiver<api::Event>) -> Vec<String> {
    let mut removed: Vec<String> = events
        .try_iter()
        .filter_map(|event| match event {
            api::Event::FilesChanged(changed) => Some(changed.removed),
            _ => None,
        })
        .flatten()
        .collect();
    removed.sort();
    removed
}

#[test]
fn a_step_on_files_tells_what_it_took_away() {
    let open = open(&[
        ("o.ttl", O_TTL),
        ("notes.md", "hello"),
        ("docs/a/b.md", "b"),
    ]);
    let events = open.core.subscribe();
    let paths = ["notes.md".to_owned(), "docs".to_owned()];
    delete_shown(&open.core, &paths).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(removed(&events), ["docs/a/b.md", "notes.md"]);
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(open.root.join("docs/a/b.md").exists());
    assert_eq!(removed(&events), [""; 0], "undo brings them back");
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(removed(&events), ["docs/a/b.md", "notes.md"]);
    // Undoing what made a file takes it away too.
    make(&open.core, &new(NewFileKind::Text, "", "new.md")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(removed(&events), [""; 0]);
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(removed(&events), ["new.md"]);
}

#[test]
fn a_step_on_files_does_not_claim_what_was_gone_before_it() {
    let open = open(&[("o.ttl", O_TTL), ("docs/n.md", "n"), ("docs/m.md", "m")]);
    let remove =
        |path: &str| std::fs::remove_file(open.root.join(path)).unwrap_or_else(|e| panic!("{e}"));
    make(&open.core, &new(NewFileKind::Text, "", "new.md")).unwrap_or_else(|e| panic!("{e}"));
    let events = open.core.subscribe();
    // Another program deletes what the step made, and a file of a folder deleted afterwards.
    remove("new.md");
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(removed(&events), [""; 0]);
    remove("docs/n.md");
    delete_shown(&open.core, &["docs".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(removed(&events), ["docs/m.md"]);
}

/// Deletes `paths` as the preview the user saw says.
fn delete_shown(core: &Core, paths: &[String]) -> Result<api::Message, api::ApiError> {
    let preview = core.preview_delete_files(paths)?;
    core.delete_files(paths, &preview.key)
}

/// Deletes `name` as one step.
fn delete(open: &Open, name: &str) {
    delete_shown(&open.core, &[name.to_owned()]).unwrap_or_else(|e| panic!("{e}"));
}

/// How many steps on files the core keeps.
fn kept(open: &Open) -> usize {
    open.core
        .kept_file_steps()
        .unwrap_or_else(|e| panic!("{e}"))
}

/// A user setting for the undo depth.
fn depth(depth: u32) -> String {
    format!("[editor]\nundo_depth = {depth}\n")
}

#[test]
fn a_trimmed_step_on_files_lets_go_of_what_it_kept() {
    let open = open_as(&[("a.md", "a"), ("b.md", "b")], false, &depth(1));
    delete(&open, "a.md");
    assert_eq!(kept(&open), 1);
    delete(&open, "b.md");
    assert_eq!(kept(&open), 1);
}

#[test]
fn a_cleared_redo_lets_go_of_what_its_steps_on_files_kept() {
    let open = open_as(&[("a.md", "a"), ("b.md", "b")], false, "");
    delete(&open, "a.md");
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(open.root.join("a.md").exists());
    assert_eq!(kept(&open), 1, "the redo step keeps it");
    delete(&open, "b.md");
    assert_eq!(kept(&open), 1, "only the new step");
}

#[test]
fn with_undo_off_deleting_keeps_nothing_and_says_so() {
    let open = open_as(&[("a.md", "a")], false, &depth(0));
    let preview = open
        .core
        .preview_delete_files(&["a.md".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!preview.undoable && !preview.trash);
    delete(&open, "a.md");
    assert!(!open.root.join("a.md").exists());
    assert_eq!(kept(&open), 0);
    assert_eq!(
        open.core
            .undo_state()
            .unwrap_or_else(|e| panic!("{e}"))
            .undo_len,
        0
    );
    let on = open_as(&[("a.md", "a")], false, "");
    assert!(
        on.core
            .preview_delete_files(&["a.md".to_owned()])
            .is_ok_and(|p| p.undoable)
    );
}

#[test]
fn two_undos_at_once_each_take_their_own_step() {
    let open = open(&[("o.ttl", O_TTL), ("a.md", "a"), ("b.md", "b")]);
    delete(&open, "a.md");
    delete(&open, "b.md");
    let hold = tasks::pause::hold("history.file_step");
    let undo = || {
        let core = open.core.clone();
        thread::spawn(move || core.undo())
    };
    let first = undo();
    assert!(hold.reached(GUARD));
    let waits = tasks::pause::hold("history.waiting");
    let second = undo();
    // The second comes while the first has its turn, and has taken nothing yet.
    assert!(waits.reached(GUARD), "the second undo went ahead");
    assert!(!open.root.join("a.md").exists() && !open.root.join("b.md").exists());
    waits.release();
    hold.release();
    for undoing in [first, second] {
        undoing
            .join()
            .unwrap_or_else(|_| panic!("panicked"))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    assert!(open.root.join("a.md").exists() && open.root.join("b.md").exists());
    let state = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((state.undo_len, state.redo_len), (0, 2));
}

#[test]
fn an_undo_that_waited_takes_no_step_of_a_project_opened_meanwhile() {
    let first = open(&[("o.ttl", O_TTL), ("a.md", "a"), ("b.md", "b")]);
    let other = open(&[("o.ttl", O_TTL), ("c.md", "c")]);
    delete(&first, "a.md");
    delete(&first, "b.md");
    let hold = tasks::pause::hold("history.file_step");
    let undo = || {
        let core = first.core.clone();
        thread::spawn(move || core.undo())
    };
    let taking = undo();
    assert!(hold.reached(GUARD));
    let waits = tasks::pause::hold("history.waiting");
    let waiting = undo();
    assert!(waits.reached(GUARD));
    hold.release();
    taking
        .join()
        .unwrap_or_else(|_| panic!("panicked"))
        .unwrap_or_else(|e| panic!("{e}"));
    first
        .core
        .close_project(&api::CloseOptions {
            discard_unsaved: true,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    first
        .core
        .open_project(&other.root, &OpenOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    delete_shown(&first.core, &["c.md".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
    waits.release();
    let refused = waiting.join().unwrap_or_else(|_| panic!("panicked"));
    assert_eq!(
        refused.map_err(|e| e.message().id.to_string()).err(),
        Some("error-other-project".to_owned())
    );
    assert!(!other.root.join("c.md").exists());
    let state = first.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((state.undo_len, state.redo_len), (1, 0));
}

#[test]
fn a_model_step_made_while_files_are_put_back_stays_on_top() {
    let open = open(&[("o.ttl", O_TTL), ("a.md", "a")]);
    let doc = open
        .core
        .project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .documents[0]
        .id;
    delete(&open, "a.md");
    let hold = tasks::pause::hold("history.file_step");
    let undoing = {
        let core = open.core.clone();
        thread::spawn(move || core.undo())
    };
    assert!(hold.reached(GUARD));
    open.core
        .execute(TransactionDto {
            label: api::foreign("Prefix x"),
            commands: vec![CommandDto::SetPrefix {
                doc: doc.into(),
                prefix: "x".to_owned(),
                namespace: "http://example.org/x#".to_owned(),
            }],
            expected: open.core.snapshots().latest().revision().into(),
        })
        .unwrap_or_else(|e| panic!("{e}"));
    hold.release();
    undoing
        .join()
        .unwrap_or_else(|_| panic!("panicked"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(open.root.join("a.md").exists());
    let state = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(state.undo.map(|m| m.english()).as_deref(), Some("Prefix x"));
    assert_eq!((state.undo_len, state.redo_len), (1, 0));
    assert_eq!(kept(&open), 0);
}

#[test]
fn core_without_trash_keeps_removed_files_for_undo() {
    let open = open_with(&[("o.ttl", O_TTL), ("notes.md", "hello")], false);
    let preview = open
        .core
        .preview_delete_files(&["notes.md".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!preview.trash);
    delete_shown(&open.core, &["notes.md".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
    assert!(!open.root.join("notes.md").exists());
    assert!(open.trash.items().is_empty());
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fs::read_to_string(open.root.join("notes.md")).unwrap_or_default(),
        "hello"
    );
}

#[test]
fn deleting_is_for_the_preview_the_user_saw() {
    let open = open(&[("o.ttl", O_TTL), ("p/x.md", "x")]);
    let info = open.core.project_info().unwrap_or_else(|e| panic!("{e}"));
    let doc = info.documents[0].id;
    let paths = ["o.ttl".to_owned(), "p".to_owned()];
    let seen = open
        .core
        .preview_delete_files(&paths)
        .unwrap_or_else(|e| panic!("{e}"));
    let preview = || {
        open.core
            .preview_delete_files(&paths)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    assert_eq!(preview().key, seen.key, "the same preview, the same key");
    // A file replaced by another of the same name is another preview.
    fs::write(open.root.join("p/x.md"), "another x").unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(preview().key, seen.key);
    let seen = preview();
    // Meanwhile the ontology gets unsaved changes in another window, and the folder another file.
    open.core
        .execute(TransactionDto {
            label: api::foreign("Prefix x"),
            commands: vec![CommandDto::SetPrefix {
                doc: doc.into(),
                prefix: "x".to_owned(),
                namespace: "http://example.org/x#".to_owned(),
            }],
            expected: open.core.snapshots().latest().revision().into(),
        })
        .unwrap_or_else(|e| panic!("{e}"));
    let result = open.core.delete_files(&paths, &seen.key);
    assert!(
        matches!(result, Err(api::ApiError::PreviewChanged)),
        "{result:?}"
    );
    assert!(open.root.join("o.ttl").exists() && open.root.join("p/x.md").exists());
    let again = open
        .core
        .preview_delete_files(&paths)
        .unwrap_or_else(|e| panic!("{e}"));
    fs::write(open.root.join("p/y.md"), "y").unwrap_or_else(|e| panic!("{e}"));
    let result = open.core.delete_files(&paths, &again.key);
    assert!(
        matches!(result, Err(api::ApiError::PreviewChanged)),
        "{result:?}"
    );
    assert!(open.root.join("p/y.md").exists());
    delete_shown(&open.core, &paths).unwrap_or_else(|e| panic!("{e}"));
    assert!(!open.root.join("o.ttl").exists() && !open.root.join("p").exists());
}

/// A trash that has nothing from a file `name` while `missing`.
struct HidingTrash {
    trash: Arc<FolderTrash>,
    name: &'static str,
    missing: Arc<AtomicBool>,
}

impl Trash for HidingTrash {
    fn trash(&self, path: &Utf8Path) -> Result<TrashedItem, TrashError> {
        self.trash.trash(path)
    }

    fn restore(&self, item: &TrashedItem, to: &Utf8Path) -> Result<(), RestoreError> {
        if to.file_name() == Some(self.name) && self.missing.load(Ordering::SeqCst) {
            return Err(RestoreError::Gone);
        }
        self.trash.restore(item, to)
    }
}

#[test]
fn failed_batch_undo_keeps_the_first_file_recoverable() {
    let missing = Arc::new(AtomicBool::new(false));
    let wrap = |trash: Arc<FolderTrash>| {
        Arc::new(HidingTrash {
            trash,
            name: "b.md",
            missing: Arc::clone(&missing),
        }) as Arc<dyn Trash>
    };
    let open = open_trash(
        &[("o.ttl", O_TTL), ("a.md", "first"), ("b.md", "second")],
        Some(&wrap),
        "",
    );
    delete_shown(&open.core, &["a.md".to_owned(), "b.md".to_owned()])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(open.trash.items().len(), 2);
    missing.store(true, Ordering::SeqCst);
    assert!(open.core.undo().is_err());
    // a.md came back and went to the trash again: there, and undo still finds it once b.md is back.
    assert!(!open.root.join("a.md").exists());
    let first = open
        .trash
        .items()
        .into_iter()
        .find(|path| fs::read_to_string(path).is_ok_and(|text| text == "first"));
    assert!(first.is_some(), "failed undo must preserve the first file");
    missing.store(false, Ordering::SeqCst);
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fs::read_to_string(open.root.join("a.md")).unwrap_or_default(),
        "first"
    );
    assert_eq!(
        fs::read_to_string(open.root.join("b.md")).unwrap_or_default(),
        "second"
    );
}

/// A trash that moves an item, then cannot say where it went; meanwhile another program makes a file of the same
/// name.
struct LosingTrash(Arc<FolderTrash>);

impl Trash for LosingTrash {
    fn trash(&self, path: &Utf8Path) -> Result<TrashedItem, TrashError> {
        self.0.trash(path)?;
        fs::write(path, "someone else's").unwrap_or_else(|e| panic!("{e}"));
        Err(TrashError::Untracked(TrashProblem::System(
            "the list of the trash failed".to_owned(),
        )))
    }

    fn restore(&self, item: &TrashedItem, to: &Utf8Path) -> Result<(), RestoreError> {
        self.0.restore(item, to)
    }
}

/// A trash that refuses everything.
struct RefusingTrash;

impl Trash for RefusingTrash {
    fn trash(&self, _: &Utf8Path) -> Result<TrashedItem, TrashError> {
        Err(TrashError::Refused("no trash here".to_owned()))
    }

    fn restore(&self, _: &TrashedItem, _: &Utf8Path) -> Result<(), RestoreError> {
        Err(RestoreError::Gone)
    }
}

#[test]
fn what_the_trash_refuses_is_kept_in_memory() {
    let wrap = |_: Arc<FolderTrash>| Arc::new(RefusingTrash) as Arc<dyn Trash>;
    let open = open_trash(&[("o.ttl", O_TTL), ("a.md", "mine")], Some(&wrap), "");
    delete_shown(&open.core, &["a.md".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
    assert!(!open.root.join("a.md").exists());
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fs::read_to_string(open.root.join("a.md")).unwrap_or_else(|e| panic!("{e}")),
        "mine"
    );
}

#[test]
fn an_item_the_trash_cannot_find_again_stops_the_step() {
    let wrap = |folder: Arc<FolderTrash>| Arc::new(LosingTrash(folder)) as Arc<dyn Trash>;
    let open = open_trash(&[("o.ttl", O_TTL), ("a.md", "mine")], Some(&wrap), "");
    let result = delete_shown(&open.core, &["a.md".to_owned()]);
    assert!(result.is_err(), "{result:?}");
    // The other program's file stays, and the moved one is in the trash.
    assert_eq!(
        fs::read_to_string(open.root.join("a.md")).unwrap_or_default(),
        "someone else's"
    );
    assert_eq!(open.trash.items().len(), 1);
    assert_eq!(
        open.core
            .undo_state()
            .unwrap_or_else(|e| panic!("{e}"))
            .undo_len,
        0
    );
}

#[test]
fn undo_when_gone_from_trash_refuses() {
    let open = open(&[("o.ttl", O_TTL), ("notes.md", "hello")]);
    delete_shown(&open.core, &["notes.md".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
    // The user empties the trash.
    for item in open.trash.items() {
        fs::remove_file(&item).unwrap_or_else(|e| panic!("{e}"));
    }
    let err = open.core.undo().err().map(|e| e.to_string());
    assert!(
        err.as_deref()
            .is_some_and(|e| e.contains("no longer in the trash")),
        "{err:?}"
    );
    assert!(!open.root.join("notes.md").exists());
}

#[test]
fn undo_new_file_trashes_content() {
    let open = open(&[("o.ttl", O_TTL)]);
    make(&open.core, &new(NewFileKind::Text, "", "notes.md")).unwrap_or_else(|e| panic!("{e}"));
    // Empty: undo keeps it in memory, nothing goes to the trash.
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!open.root.join("notes.md").exists());
    assert!(open.trash.items().is_empty());
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    fs::write(open.root.join("notes.md"), "written meanwhile").unwrap_or_else(|e| panic!("{e}"));
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(open.trash.items().len(), 1, "with content: to the trash");
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fs::read_to_string(open.root.join("notes.md")).unwrap_or_default(),
        "written meanwhile"
    );
}

/// The system's trash. Ignored: it uses the trash of whoever runs it. On Linux, run it with a trash of its
/// own: `XDG_DATA_HOME=$(mktemp -d) cargo test -p api --test project_files -- --ignored`.
#[test]
#[ignore = "uses the system's trash"]
fn system_trash_round_trip() {
    let Some(trash) = api::trash::system() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
        .unwrap_or_else(|p| panic!("{}", p.display()));
    let file = root.join("notes.md");
    fs::write(&file, "hello").unwrap_or_else(|e| panic!("{e}"));
    let item = trash.trash(&file).unwrap_or_else(|e| panic!("{e}"));
    assert!(!file.exists());
    trash
        .restore(&item, &file)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(fs::read_to_string(&file).unwrap_or_default(), "hello");
    // Taken back, it is gone from the trash.
    trash
        .restore(&item, &root.join("again.md"))
        .err()
        .map_or_else(
            || panic!("the item is gone"),
            |err| assert!(matches!(err, api::trash::RestoreError::Gone), "{err}"),
        );
    let again = trash.trash(&file).unwrap_or_else(|e| panic!("{e}"));
    trash
        .restore(&again, &file)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(fs::read_to_string(&file).unwrap_or_default(), "hello");
}

/// Set for [`undo_with_a_trash_of_its_own`], whose process has a trash in a temporary folder.
#[cfg(target_os = "linux")]
const OWN_TRASH: &str = "NOESIS_TEST_OWN_TRASH";

#[cfg(target_os = "linux")]
#[test]
fn undo_leaves_another_file_with_the_same_id_in_the_trash() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let exe = std::env::current_exe().unwrap_or_else(|e| panic!("{e}"));
    let out = std::process::Command::new(exe)
        .args([
            "undo_with_a_trash_of_its_own",
            "--exact",
            "--ignored",
            "--nocapture",
        ])
        .env("XDG_DATA_HOME", dir.path().join("data"))
        .env("TMPDIR", dir.path())
        .env(OWN_TRASH, dir.path())
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Run by [`undo_leaves_another_file_with_the_same_id_in_the_trash`] with a trash of its own; else it does nothing.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "run by another test, with a trash of its own"]
fn undo_with_a_trash_of_its_own() {
    use std::os::unix::fs::MetadataExt as _;

    let Some(base) = std::env::var_os(OWN_TRASH).map(std::path::PathBuf::from) else {
        return;
    };
    let in_trash = || {
        trash::os_limited::list()
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .filter(|item| std::path::Path::new(&item.id).starts_with(&base))
            .map(|item| item.id)
            .collect::<Vec<_>>()
    };
    let open = open_trash(
        &[("o.ttl", O_TTL), ("a.md", "first")],
        Some(&|_| api::trash::system().unwrap_or_else(|| panic!("no trash"))),
        "",
    );
    assert!(open.root.starts_with(&*base.to_string_lossy()));
    let file = open.root.join("a.md");
    let read = || fs::read_to_string(&file).unwrap_or_default();
    // Left alone, the item comes back, and goes again.
    delete(&open, "a.md");
    assert_eq!(in_trash().len(), 1);
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(read(), "first");
    assert!(in_trash().is_empty());
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    let first = in_trash();
    assert_eq!(first.len(), 1);

    // Another program empties the trash and deletes another file of that name.
    let time = |path: &std::path::Path| {
        let meta = fs::symlink_metadata(path).unwrap_or_else(|e| panic!("{e}"));
        (meta.ctime(), meta.ctime_nsec())
    };
    let deleted = time(std::path::Path::new(&first[0]));
    let items = trash::os_limited::list().unwrap_or_else(|e| panic!("{e}"));
    trash::os_limited::purge_all(items.into_iter().filter(|item| first.contains(&item.id)))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(in_trash().is_empty());
    let probe = base.join("probe");
    loop {
        fs::write(&probe, "x").unwrap_or_else(|e| panic!("{e}"));
        if time(&probe) > deleted {
            break;
        }
    }
    fs::write(&file, "other").unwrap_or_else(|e| panic!("{e}"));
    trash::delete(&file).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(in_trash(), first, "the trash gave another id");

    let depths = || {
        let state = open.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
        (state.undo_len, state.redo_len)
    };
    let before = depths();
    let undone = open.core.undo();
    assert!(undone.is_err(), "another file came back: {:?}", read());
    assert!(!file.exists());
    assert_eq!(in_trash(), first);
    assert_eq!(depths(), before);

    // A project reached through a link: the trash names the folder the link leads to.
    let link = base.join("link");
    std::os::unix::fs::symlink(&open.root, &link).unwrap_or_else(|e| panic!("{e}"));
    let linked = Utf8PathBuf::from_path_buf(link.join("linked.md"))
        .unwrap_or_else(|p| panic!("{}", p.display()));
    fs::write(&linked, "linked").unwrap_or_else(|e| panic!("{e}"));
    let system = api::trash::system().unwrap_or_else(|| panic!("no trash"));
    let item = system.trash(&linked).unwrap_or_else(|e| panic!("{e}"));
    assert!(!linked.exists());
    system
        .restore(&item, &linked)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(fs::read_to_string(&linked).unwrap_or_default(), "linked");
}

#[test]
fn new_ontology_with_markup_characters_in_its_iri_reads_back() {
    let open = open(&[("o.ttl", O_TTL)]);
    for (iri, namespace) in [(
        "http://example.org/a?x=1&y='2'",
        Some("http://example.org/a?x=1&y='2'#"),
    )] {
        for (format, ext) in [
            (NewFileFormat::Turtle, "ttl"),
            (NewFileFormat::RdfXml, "owl"),
            (NewFileFormat::Functional, "ofn"),
            (NewFileFormat::Manchester, "omn"),
            (NewFileFormat::OwlXml, "owx"),
        ] {
            let name = format!("n{}.{ext}", iri.len());
            let request = NewFileDto {
                format: Some(format),
                ontology_iri: Some(iri.to_owned()),
                ..new(NewFileKind::Ontology, "", &name)
            };
            let made = make(&open.core, &request).unwrap_or_else(|e| panic!("{format:?}: {e}"));
            let doc = made
                .doc
                .unwrap_or_else(|| panic!("{format:?} does not load"));
            let view = open
                .core
                .view_document(doc.into())
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                view.ontology_iri.as_deref(),
                (!iri.is_empty()).then_some(iri),
                "{format:?}"
            );
            let snapshot = open.core.snapshots().latest();
            let document = snapshot
                .document(doc.into())
                .unwrap_or_else(|| panic!("{format:?}"));
            assert_eq!(document.prefixes().get(""), namespace, "{format:?} {iri}");
        }
    }
}

#[test]
fn undo_after_reopening_does_not_touch_the_old_project() {
    for replace in [true, false] {
        let a = open(&[("o.ttl", O_TTL)]);
        delete_shown(&a.core, &["o.ttl".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
        assert!(!a.root.join("o.ttl").exists());
        let b_dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let b = Utf8PathBuf::from_path_buf(b_dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        fs::write(b.join("user.ttl"), USER_TTL).unwrap_or_else(|e| panic!("{e}"));
        if !replace {
            a.core
                .close_project(&api::CloseOptions::default())
                .unwrap_or_else(|e| panic!("{e}"));
        }
        a.core
            .open_project(
                &b,
                &OpenOptions {
                    offline: true,
                    replace,
                    ..OpenOptions::default()
                },
            )
            .unwrap_or_else(|e| panic!("{e}"));
        let state = a.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(state.undo, None, "replace: {replace}");
        let undone = a.core.undo().unwrap_or_else(|e| panic!("{e}"));
        assert!(!undone.effect, "replace: {replace}");
        assert!(!a.root.join("o.ttl").exists(), "replace: {replace}");
    }
}

#[test]
fn failed_reload_after_undo_keeps_the_stack() {
    let a = open(&[("o.ttl", O_TTL), ("notes.md", "notes")]);
    delete_shown(&a.core, &["o.ttl".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
    let hold = tasks::pause::hold("reload.started");
    let undoing = {
        let core = a.core.clone();
        std::thread::spawn(move || core.undo())
    };
    assert!(hold.reached(std::time::Duration::from_secs(20)));
    let reload = a
        .core
        .tasks()
        .tasks
        .into_iter()
        .find(|t| t.title.english().starts_with("Reload "))
        .unwrap_or_else(|| panic!("a reload runs"));
    a.core
        .cancel_task(reload.id.into())
        .unwrap_or_else(|e| panic!("{e}"));
    hold.release();
    let undone = undoing.join().unwrap_or_else(|_| panic!("joins"));
    assert!(undone.is_err(), "the reload was cancelled");
    // The file is back and the step is where the file says: on the redo side.
    assert!(a.root.join("o.ttl").exists());
    let state = a.core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        state.redo.map(|m| m.english()).as_deref(),
        Some("Delete o.ttl")
    );
    assert_eq!(state.undo, None);
    a.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!a.root.join("o.ttl").exists());
}

#[cfg(unix)]
#[test]
fn undoing_a_delete_keeps_a_linked_file_linked() {
    let a = open(&[("o.ttl", O_TTL), ("shared.toml", "# shared\n")]);
    let settings = a.root.join(".noesis/settings.toml");
    fs::create_dir_all(a.root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
    std::os::unix::fs::symlink("../shared.toml", &settings).unwrap_or_else(|e| panic!("{e}"));
    let doc = a
        .core
        .project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .documents[0]
        .id;
    a.core
        .set_language_targets(
            doc,
            api::language::TargetSide::Ontology,
            &[],
            &["EL".to_owned()],
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let linked = || fs::symlink_metadata(&settings).is_ok_and(|m| m.file_type().is_symlink());
    assert!(linked());
    assert!(
        fs::read_to_string(a.root.join("shared.toml"))
            .unwrap_or_default()
            .contains("EL")
    );
    // Undoing deletes the entry again: the bytes go back through the link.
    a.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(linked());
    assert_eq!(
        fs::read_to_string(a.root.join("shared.toml")).unwrap_or_default(),
        "# shared\n"
    );
}

/// Sets the user's undo depth while the project is open.
fn set_depth(open: &Open, depth: i32) {
    open.core
        .set_setting(
            api::Layer::User,
            api::options::EDITOR_UNDO_DEPTH.key(),
            Some(api::SettingValueDto::Int(depth)),
        )
        .unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_delete_previewed_with_undo_asks_again_once_undo_is_off() {
    let open = open_with(&[("o.ttl", O_TTL), ("a.md", "mine")], false);
    let paths = ["a.md".to_owned()];
    let preview = open
        .core
        .preview_delete_files(&paths)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(preview.undoable);
    set_depth(&open, 0);
    let result = open.core.delete_files(&paths, &preview.key);
    assert!(
        matches!(result, Err(api::ApiError::PreviewChanged)),
        "{result:?}"
    );
    assert_eq!(
        fs::read_to_string(open.root.join("a.md")).unwrap_or_default(),
        "mine"
    );
    // Shown again without undo, it goes.
    let preview = open
        .core
        .preview_delete_files(&paths)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!preview.undoable);
    open.core
        .delete_files(&paths, &preview.key)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!open.root.join("a.md").exists());
}

#[test]
fn without_undo_a_file_the_trash_refuses_stays() {
    let wrap = |_: Arc<FolderTrash>| Arc::new(RefusingTrash) as Arc<dyn Trash>;
    let open = open_trash(
        &[("o.ttl", O_TTL), ("a.md", "mine")],
        Some(&wrap),
        &depth(0),
    );
    let result = delete_shown(&open.core, &["a.md".to_owned()]);
    assert!(result.is_err(), "{result:?}");
    assert_eq!(
        fs::read_to_string(open.root.join("a.md")).unwrap_or_default(),
        "mine"
    );
}

#[test]
fn without_undo_a_failed_delete_of_two_files_puts_the_first_back() {
    let open = open_as(
        &[("o.ttl", O_TTL), ("a.md", "first"), ("sub/b.md", "second")],
        false,
        &depth(0),
    );
    let second = open.root.join("sub/b.md");
    // The second file cannot be deleted.
    #[cfg(windows)]
    let _lock = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1)
            .open(&second)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(open.root.join("sub"), fs::Permissions::from_mode(0o555))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let result = delete_shown(&open.core, &["a.md".to_owned(), "sub/b.md".to_owned()]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(open.root.join("sub"), fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    assert!(result.is_err(), "{result:?}");
    assert_eq!(
        fs::read_to_string(open.root.join("a.md")).unwrap_or_default(),
        "first"
    );
    assert_eq!(fs::read_to_string(&second).unwrap_or_default(), "second");
}

#[test]
fn what_the_trash_refuses_counts_against_one_limit_for_the_whole_step() {
    let wrap = |_: Arc<FolderTrash>| Arc::new(RefusingTrash) as Arc<dyn Trash>;
    let big = "x".repeat(40 * 1024 * 1024);
    let open = open_trash(
        &[("o.ttl", O_TTL), ("a.bin", &big), ("b.bin", &big)],
        Some(&wrap),
        "",
    );
    let result = delete_shown(&open.core, &["a.bin".to_owned(), "b.bin".to_owned()]);
    assert!(
        result
            .as_ref()
            .is_err_and(|e| e.to_string().contains("too large")),
        "{result:?}"
    );
    for name in ["a.bin", "b.bin"] {
        assert_eq!(
            fs::metadata(open.root.join(name)).map(|m| m.len()).ok(),
            Some(big.len() as u64),
            "{name}"
        );
    }
    assert_eq!(
        open.core
            .undo_state()
            .unwrap_or_else(|e| panic!("{e}"))
            .undo_len,
        0
    );
}

/// Keeps `sub` of the folder from being emptied while `run` runs: Windows holds a file open, Unix takes the right to
/// change the folder away.
fn with_a_stuck_folder<T>(sub: &Utf8Path, file: &str, run: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    let _lock = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1)
            .open(sub.join(file))
            .unwrap_or_else(|e| panic!("{e}"))
    };
    #[cfg(unix)]
    let mode = |mode| {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(sub, fs::Permissions::from_mode(mode))
            .unwrap_or_else(|e| panic!("{file}: {e}"));
    };
    #[cfg(unix)]
    mode(0o555);
    let result = run();
    #[cfg(unix)]
    mode(0o755);
    result
}

#[test]
fn a_folder_that_cannot_be_deleted_whole_stays_whole() {
    let files = [
        ("o.ttl", O_TTL),
        ("data/a.md", "first"),
        ("data/m/b.md", "second"),
        ("data/z/c.md", "third"),
    ];
    let refusing = |_: Arc<FolderTrash>| Arc::new(RefusingTrash) as Arc<dyn Trash>;
    for open in [
        // With undo, in memory as the trash refuses; without undo and without a trash.
        open_trash(&files, Some(&refusing), ""),
        open_as(&files, false, &depth(0)),
    ] {
        let result = with_a_stuck_folder(&open.root.join("data/m"), "b.md", || {
            delete_shown(&open.core, &["data".to_owned()])
        });
        assert!(result.is_err(), "{result:?}");
        for (name, text) in files {
            assert_eq!(
                fs::read_to_string(open.root.join(name)).unwrap_or_default(),
                text,
                "{name}"
            );
        }
        let left: Vec<_> = fs::read_dir(&open.root)
            .unwrap_or_else(|e| panic!("{e}"))
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|name| name.starts_with(".noesis-"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        // Nothing holds it any more: it goes.
        delete_shown(&open.core, &["data".to_owned()]).unwrap_or_else(|e| panic!("{e}"));
        assert!(!open.root.join("data").exists());
    }
}

const A_TTL: &str = r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://example.org/a> a owl:Ontology .

<http://example.org/a#X> a owl:Class .
"#;

fn loaded(open: &Open, name: &str) -> Option<api::DocId> {
    let path = open.root.join(name);
    open.core
        .project_info()
        .unwrap_or_else(|e| panic!("{e}"))
        .documents
        .iter()
        .find(|d| d.path.path() == path)
        .map(|d| d.id)
}

/// A project whose ontology `sub/a.ttl` another program deleted while a tab shows it, or while it has changes of its
/// own; with what it holds, as text.
fn with_a_gone(edited: bool, others: &[(&str, &str)]) -> (Open, api::DocId, String) {
    let mut files = vec![("o.ttl", O_TTL), ("sub/a.ttl", A_TTL)];
    files.extend(others);
    let open = open(&files);
    let a = loaded(&open, "sub/a.ttl").unwrap_or_else(|| panic!("not loaded"));
    if edited {
        open.core
            .execute(TransactionDto {
                label: api::foreign("Change"),
                commands: vec![CommandDto::SetPrefix {
                    doc: a.into(),
                    prefix: "mine".to_owned(),
                    namespace: "http://example.org/mine#".to_owned(),
                }],
                expected: open.core.snapshots().latest().revision().into(),
            })
            .unwrap_or_else(|e| panic!("{e}"));
    } else {
        open.core
            .show_documents(|| [a].into())
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let path = open.root.join("sub/a.ttl");
    fs::remove_file(&path).unwrap_or_else(|e| panic!("{e}"));
    open.core
        .reload(&[path], &api::ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let held = holds(&open, a).unwrap_or_else(|| panic!("did not stay"));
    assert_eq!(held.contains("mine"), edited, "{held}");
    (open, a, held)
}

/// What the ontology `doc` holds, as text, if it is still there and its file is still gone.
fn holds(open: &Open, doc: api::DocId) -> Option<String> {
    let snapshot = open.core.snapshots().latest();
    let document = snapshot.document(doc)?;
    let prefixes: Vec<_> = document.prefixes().iter().collect();
    let components: Vec<_> = document.store().iter().map(|(_, c)| c).collect();
    document
        .gone()
        .then(|| format!("{prefixes:?} {components:?}"))
}

/// Deleting a folder takes the files in it, not an ontology whose file another program took before: that one stays as
/// it is, the preview says so, and undo and redo of the deletion leave it alone.
#[test]
fn deleting_a_folder_keeps_an_ontology_whose_file_was_gone() {
    for edited in [true, false] {
        let (open, a, held) = with_a_gone(edited, &[("sub/b.ttl", USER_TTL)]);
        let sub = ["sub".to_owned()];
        let preview = open
            .core
            .preview_delete_files(&sub)
            .unwrap_or_else(|e| panic!("{e}"));
        let notes: Vec<_> = preview.files[0].notes.iter().map(|n| n.english()).collect();
        assert!(notes[0].contains("1 file"), "{notes:?}");
        assert!(
            notes
                .iter()
                .any(|n| n.starts_with("a.ttl: ") && n.contains("stays open")),
            "edited {edited}: {notes:?}"
        );
        open.core
            .delete_files(&sub, &preview.key)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(loaded(&open, "sub/b.ttl"), None);
        assert_eq!(holds(&open, a).as_ref(), Some(&held), "edited {edited}");
        open.core.undo().unwrap_or_else(|e| panic!("{e}"));
        assert!(loaded(&open, "sub/b.ttl").is_some());
        assert_eq!(holds(&open, a).as_ref(), Some(&held), "undone, {edited}");
        open.core.redo().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(loaded(&open, "sub/b.ttl"), None);
        assert_eq!(holds(&open, a).as_ref(), Some(&held), "redone, {edited}");
        // Saving creates it again, with the folder.
        open.core
            .keep_mine(&[api::DiskChange {
                doc: a.into(),
                disk: api::FileVersionDto { hash: None },
            }])
            .unwrap_or_else(|e| panic!("{e}"));
        let report = open
            .core
            .save(&[a], &api::SaveRequest::default())
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(report.failed.is_empty(), "edited {edited}: {report:?}");
        assert!(open.root.join("sub/a.ttl").is_file());
    }
}

/// No new file takes the place of an ontology that is still open there: its content would go with it.
#[test]
fn a_new_file_does_not_replace_an_ontology_whose_file_is_gone() {
    for edited in [true, false] {
        for (kind, name) in [
            (NewFileKind::Ontology, "a.ttl"),
            (NewFileKind::Text, "a.ttl"),
            (NewFileKind::Folder, "a.ttl"),
        ] {
            let (open, a, held) = with_a_gone(edited, &[("sub/notes.md", "n")]);
            let request = new(kind, "sub", name);
            let preview = open
                .core
                .preview_new_file(&request)
                .unwrap_or_else(|e| panic!("{e}"));
            assert!(
                preview
                    .checks
                    .iter()
                    .any(|c| c.blocker && c.message.english().contains("still open")),
                "edited {edited}: {preview:?}"
            );
            assert!(open.core.new_file(&request, &preview.key).is_err());
            assert!(!open.root.join("sub/a.ttl").exists());
            assert_eq!(holds(&open, a), Some(held), "edited {edited}");
        }
    }
}

/// A folder made again where another program took it with an ontology in it leaves the ontology alone.
#[test]
fn a_folder_made_again_keeps_the_ontology_that_was_in_it() {
    for edited in [true, false] {
        let (open, a, held) = with_a_gone(edited, &[]);
        fs::remove_dir(open.root.join("sub")).unwrap_or_else(|e| panic!("{e}"));
        make(&open.core, &new(NewFileKind::Folder, "", "sub")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(holds(&open, a).as_ref(), Some(&held), "edited {edited}");
        open.core.undo().unwrap_or_else(|e| panic!("{e}"));
        assert!(!open.root.join("sub").exists());
        assert_eq!(holds(&open, a), Some(held), "undone, edited {edited}");
    }
}

/// A step that made an ontology is not done again over the ontology that is still open at its place.
#[test]
fn redoing_a_new_file_does_not_replace_an_ontology_whose_file_is_gone() {
    let open = open(&[("o.ttl", O_TTL)]);
    make(&open.core, &new(NewFileKind::Ontology, "", "a.ttl")).unwrap_or_else(|e| panic!("{e}"));
    let a = loaded(&open, "a.ttl").unwrap_or_else(|| panic!("not loaded"));
    open.core
        .show_documents(|| [a].into())
        .unwrap_or_else(|e| panic!("{e}"));
    let path = open.root.join("a.ttl");
    let reload = |discard_unsaved| {
        open.core
            .reload(
                std::slice::from_ref(&path),
                &api::ReloadOptions { discard_unsaved },
            )
            .unwrap_or_else(|e| panic!("{e}"));
    };
    fs::write(&path, A_TTL).unwrap_or_else(|e| panic!("{e}"));
    reload(false);
    fs::remove_file(&path).unwrap_or_else(|e| panic!("{e}"));
    reload(false);
    let held = holds(&open, a).unwrap_or_else(|| panic!("did not stay"));
    // Nothing is there to take away, and the ontology is not the step's to close.
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(holds(&open, a).as_ref(), Some(&held));
    let redone = open.core.redo();
    assert!(
        matches!(&redone, Err(err) if err.to_string().contains("still open")),
        "{redone:?}"
    );
    assert!(!path.exists());
    assert_eq!(holds(&open, a), Some(held));
    // Its tab closed, the step can be done again.
    open.core
        .show_documents(Default::default)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded(&open, "a.ttl"), None);
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(loaded(&open, "a.ttl").is_some());
}

/// A deleted folder does not come back over an ontology that was made in it since and is still open.
#[test]
fn a_folder_does_not_come_back_over_an_ontology_whose_file_is_gone() {
    let open = open(&[("o.ttl", O_TTL), ("sub/a.ttl", A_TTL)]);
    let path = open.root.join("sub/a.ttl");
    let sub = ["sub".to_owned()];
    let preview = open
        .core
        .preview_delete_files(&sub)
        .unwrap_or_else(|e| panic!("{e}"));
    open.core
        .delete_files(&sub, &preview.key)
        .unwrap_or_else(|e| panic!("{e}"));
    make(&open.core, &new(NewFileKind::Ontology, "sub", "a.ttl")).unwrap_or_else(|e| panic!("{e}"));
    let a = loaded(&open, "sub/a.ttl").unwrap_or_else(|| panic!("not loaded"));
    open.core
        .show_documents(|| [a].into())
        .unwrap_or_else(|e| panic!("{e}"));
    fs::remove_file(&path).unwrap_or_else(|e| panic!("{e}"));
    open.core
        .reload(std::slice::from_ref(&path), &api::ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let held = holds(&open, a).unwrap_or_else(|| panic!("did not stay"));
    // The new file first: nothing of it is left to take but its folder.
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    let undone = open.core.undo();
    assert!(
        matches!(&undone, Err(err) if err.to_string().contains("still open")),
        "{undone:?}"
    );
    assert!(!path.exists());
    assert_eq!(holds(&open, a), Some(held));
    // Its tab closed, the folder can come back.
    open.core
        .show_documents(Default::default)
        .unwrap_or_else(|e| panic!("{e}"));
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(fs::read_to_string(&path).ok().as_deref(), Some(A_TTL));
}

/// A changed ontology whose file another program renamed stays as it is through the steps on its old folder and on its
/// old place.
#[test]
fn steps_on_the_old_place_of_a_renamed_changed_ontology_leave_it_alone() {
    let open = open(&[
        ("o.ttl", O_TTL),
        ("sub/a.ttl", A_TTL),
        ("sub/b.ttl", USER_TTL),
    ]);
    let a = loaded(&open, "sub/a.ttl").unwrap_or_else(|| panic!("not loaded"));
    open.core
        .execute(TransactionDto {
            label: api::foreign("Change"),
            commands: vec![CommandDto::SetPrefix {
                doc: a.into(),
                prefix: "mine".to_owned(),
                namespace: "http://example.org/mine#".to_owned(),
            }],
            expected: open.core.snapshots().latest().revision().into(),
        })
        .unwrap_or_else(|e| panic!("{e}"));
    let (old, renamed) = (open.root.join("sub/a.ttl"), open.root.join("renamed.ttl"));
    fs::rename(&old, &renamed).unwrap_or_else(|e| panic!("{e}"));
    open.core
        .reload(&[old.clone(), renamed], &api::ReloadOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let held = holds(&open, a).unwrap_or_else(|| panic!("did not stay"));
    assert!(held.contains("mine"), "{held}");
    let request = new(NewFileKind::Ontology, "sub", "a.ttl");
    let preview = open
        .core
        .preview_new_file(&request)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(preview.checks.iter().any(|c| c.blocker), "{preview:?}");
    let sub = ["sub".to_owned()];
    let preview = open
        .core
        .preview_delete_files(&sub)
        .unwrap_or_else(|e| panic!("{e}"));
    let notes: Vec<_> = preview.files[0].notes.iter().map(|n| n.english()).collect();
    assert!(notes.iter().any(|n| n.starts_with("a.ttl: ")), "{notes:?}");
    open.core
        .delete_files(&sub, &preview.key)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(holds(&open, a).as_ref(), Some(&held), "deleted");
    open.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(holds(&open, a).as_ref(), Some(&held), "undone");
    open.core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(holds(&open, a), Some(held), "redone");
    assert!(!old.exists());
}
