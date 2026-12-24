//! Saving documents: atomic writes that keep byte order mark, line ends and encoding, the hash
//! check against changes by others, never rewriting unchanged files, the dirty flag
//! with undo, the confirmation of a canonical rewrite and read-only documents.

use std::collections::BTreeSet;
use std::fs;
use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};
use commands::save::{self, SaveError, SaveOptions, SaveRecord};
use commands::{Command, Transaction, Writer};
use horned_owl::model::{Build, DeclareClass};
use model::{
    Comp, Component, ContentHash, DocId, Editable, Format, LineEnd, LoadOptions, ParsedOntology,
    ReadOnlyReason, detect,
};
use proptest::prelude::*;
use syntax::SyntaxLanguage;
use tempfile::TempDir;
use testkit::{Expect, Group};

mod common;

const REWRITE: SaveOptions = SaveOptions {
    allow_rewrite: true,
    overwrite: None,
    read_back: model::ReadBack::Check,
};

/// Overwrites whatever the file holds: the version is read right before saving.
fn overwrite(path: &Utf8Path) -> SaveOptions {
    SaveOptions {
        overwrite: Some(must(save::FileVersion::read(path))),
        ..REWRITE
    }
}

/// The value of `result`; panics with the error.
fn must<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(err) => panic!("{err:?}"),
    }
}

fn temp_dir() -> (TempDir, Utf8PathBuf) {
    let dir = must(tempfile::tempdir());
    let path = must(Utf8PathBuf::from_path_buf(dir.path().to_path_buf()));
    (dir, path)
}

/// Copies the corpus file `corpus` into `dir`.
fn copy(dir: &Utf8Path, corpus: &str) -> Utf8PathBuf {
    let entry = testkit::entry(corpus);
    let name = corpus.rsplit('/').next().unwrap_or(corpus);
    let path = dir.join(name);
    must(fs::write(&path, entry.read()));
    path
}

/// Reads `bytes` as loading does: Turtle, Manchester Syntax and RDF/XML with their source text (UTF-8 only), the
/// other formats without.
fn read(bytes: &[u8], path: &Utf8Path) -> (ParsedOntology, Option<syntax::LoadedSource>) {
    let extension = path.extension();
    let Some(format) = detect(bytes, extension) else {
        panic!("{path}: unknown format");
    };
    let language = SyntaxLanguage::for_format(format);
    match (language, std::str::from_utf8(bytes)) {
        (Some(_), Ok(text)) => {
            let (parsed, source) = common::input::read_text(format, text);
            (parsed, Some(source))
        }
        _ => {
            let options = LoadOptions {
                extension,
                ..LoadOptions::default()
            };
            match syntax::load(bytes, &options) {
                Ok(parsed) => (parsed, None),
                Err(err) => panic!("{path}: {err}"),
            }
        }
    }
}

/// Loads the file `path` into `writer`.
fn open_as(writer: &mut Writer, path: &Utf8Path, editable: Editable) -> DocId {
    let bytes = must(fs::read(path));
    match read(&bytes, path) {
        (parsed, Some(source)) => {
            writer.add_document_with_source(path.to_owned(), editable, parsed, source)
        }
        (parsed, None) => writer.add_document(path.to_owned(), editable, parsed),
    }
}

fn open(writer: &mut Writer, path: &Utf8Path) -> DocId {
    open_as(writer, path, Editable::default())
}

/// A writer with the corpus file `corpus` copied into a new temporary folder and loaded.
fn opened(corpus: &str) -> (TempDir, Utf8PathBuf, Writer, DocId) {
    let (dir, dir_path) = temp_dir();
    let path = copy(&dir_path, corpus);
    let mut writer = Writer::new();
    let doc = open(&mut writer, &path);
    (dir, path, writer, doc)
}

fn declaration(name: &str) -> Arc<Comp> {
    let class = Build::new_arc().class(format!("http://example.org/noesis/{name}"));
    Arc::new(Component::from(DeclareClass(class)).into())
}

/// Adds the declaration of class `name` to `doc`.
fn touch(writer: &mut Writer, doc: DocId, name: &str) {
    let tx = Transaction {
        label: format!("Add {name}"),
        commands: vec![Command::AddComponent {
            doc,
            component: declaration(name),
        }],
        expected: writer.revision(),
    };
    if let Err(rejection) = writer.apply(tx) {
        panic!("{rejection}");
    }
}

/// The document `doc` of the latest snapshot.
fn document(writer: &Writer, doc: DocId) -> Arc<model::Document> {
    match writer.snapshot().document(doc) {
        Some(document) => Arc::clone(document),
        None => panic!("{doc} not in the workspace"),
    }
}

fn dirty(writer: &Writer, doc: DocId) -> bool {
    document(writer, doc).dirty()
}

/// `comps` without an empty ontology id: a document without one is written as an anonymous ontology, which
/// reads back with an empty one.
fn normalized<'a>(comps: impl Iterator<Item = &'a Comp>) -> BTreeSet<Comp> {
    let anonymous: Comp = Component::from(model::OntologyId {
        iri: None,
        viri: None,
    })
    .into();
    comps.filter(|comp| **comp != anonymous).cloned().collect()
}

fn components(parsed: &ParsedOntology) -> BTreeSet<Comp> {
    normalized(parsed.components.iter().map(|c| &**c))
}

fn model_components(writer: &Writer, doc: DocId) -> BTreeSet<Comp> {
    normalized(document(writer, doc).store().iter().map(|(_, comp)| comp))
}

/// Reads the saved file of `doc` again and checks that it gives the model.
fn assert_reads_back(writer: &Writer, doc: DocId) {
    let document = document(writer, doc);
    let path = document.path();
    let bytes = must(fs::read(path));
    let (parsed, _) = read(&bytes, path);
    assert_eq!(parsed.format, document.format(), "{path}");
    let read = components(&parsed);
    let model = model_components(writer, doc);
    let missing: Vec<&Comp> = model.difference(&read).collect();
    let extra: Vec<&Comp> = read.difference(&model).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "{path}: missing {missing:#?}\nextra {extra:#?}"
    );
}

/// The temporary files of a save left in `dir`.
fn leftovers(dir: &Utf8Path) -> Vec<String> {
    must(fs::read_dir(dir))
        .map(|entry| must(entry).file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".noesis-"))
        .collect()
}

fn lone_line_feeds(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .enumerate()
        .filter(|&(i, &b)| b == b'\n' && (i == 0 || bytes[i - 1] != b'\r'))
        .count()
}

#[test]
fn loaded_document_is_clean() {
    let (_dir, _path, writer, doc) = opened("edge-cases/ofn/comments.ofn");
    assert!(!dirty(&writer, doc));
    assert!(save::dirty_documents(&writer.snapshot()).is_empty());
}

#[test]
fn typing_and_deleting_again_is_clean() {
    // The dirty flag compares fingerprints of the text: typing makes the document dirty, and
    // deleting what was typed makes it clean again.
    let (_dir, _path, mut writer, doc) = opened("edge-cases/ttl/comments.ttl");
    let at = writer.sources().get(doc).map_or(0, |s| s.text().len());
    let type_in = |writer: &mut Writer, edit: syntax::TextEdit| {
        let (snapshot, sources) = writer.snapshots().latest_with_sources();
        let tx = must(commands::plan_input(
            &snapshot,
            &sources,
            doc,
            vec![edit],
            &[],
            "Typing",
        ));
        must(writer.apply(tx));
    };
    type_in(
        &mut writer,
        syntax::TextEdit {
            range: at..at,
            text: "# typed\n".to_owned(),
        },
    );
    assert!(dirty(&writer, doc));
    type_in(
        &mut writer,
        syntax::TextEdit {
            range: at..at + "# typed\n".len(),
            text: String::new(),
        },
    );
    assert!(!dirty(&writer, doc));
}

#[test]
fn dirty_documents_lists_changed_ones() {
    let (dir, dir_path) = temp_dir();
    let mut writer = Writer::new();
    let a = open(&mut writer, &copy(&dir_path, "edge-cases/ofn/comments.ofn"));
    let b = open(&mut writer, &copy(&dir_path, "edge-cases/ttl/comments.ttl"));
    let c = open(&mut writer, &copy(&dir_path, "edge-cases/omn/comments.omn"));
    touch(&mut writer, a, "A");
    touch(&mut writer, c, "C");
    assert_eq!(save::dirty_documents(&writer.snapshot()), vec![a, c]);
    assert!(!dirty(&writer, b));
    drop(dir);
}

#[test]
fn save_is_atomic_original_survives_failure() {
    // A file stands where the folder should be: nothing is created.
    let (_dir, path, mut writer, doc) = opened("edge-cases/ofn/comments.ofn");
    touch(&mut writer, doc, "A");
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let mut job = save::prepare(&snapshot, &sources, doc, &REWRITE, &[])
        .unwrap()
        .unwrap();
    let before = fs::read(&path).unwrap();
    job.path = path.join("o.ofn");
    let create = SaveOptions {
        overwrite: Some(save::FileVersion::Missing),
        ..REWRITE
    };
    assert!(matches!(
        save::write(&job, &create),
        Err(SaveError::Io { .. })
    ));
    assert_eq!(fs::read(&path).unwrap(), before);

    // The file became a folder: it stays one, with nothing in it.
    let original = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let result = save::save_now(&mut writer, doc, &REWRITE, &[]);
    assert!(matches!(result, Err(SaveError::Io { .. })), "{result:?}");
    assert!(path.is_dir());
    assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
    assert!(leftovers(path.parent().unwrap()).is_empty());
    assert!(dirty(&writer, doc));
    fs::remove_dir(&path).unwrap();
    fs::write(&path, &original).unwrap();

    // The rename fails: the original keeps its bytes and the temporary file is gone.
    let rename_fails = rename_blocked(&path);
    let result = save::save_now(&mut writer, doc, &REWRITE, &[]);
    if rename_fails.is_some() {
        assert!(matches!(result, Err(SaveError::Io { .. })), "{result:?}");
        drop(rename_fails);
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(leftovers(path.parent().unwrap()).is_empty());
        assert!(dirty(&writer, doc));
    }
}

/// Keeps renaming onto `path` from succeeding while the guard lives: Windows holds the file open, sharing it for
/// reading only (as an editor or a virus scanner may), so it reads but cannot be replaced.
#[cfg(windows)]
fn rename_blocked(path: &Utf8Path) -> Option<Box<dyn std::any::Any>> {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_SHARE_READ
    let file = must(fs::OpenOptions::new().read(true).share_mode(1).open(path));
    Some(Box::new(file))
}

/// Keeps renaming onto `path` from succeeding while the guard lives: Unix cannot create the temporary file in a
/// read-only folder. `None` if the folder stays writable (running as root).
#[cfg(unix)]
fn rename_blocked(path: &Utf8Path) -> Option<Box<dyn std::any::Any>> {
    use std::os::unix::fs::PermissionsExt;
    let dir = path.parent()?.to_owned();
    must(fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)));
    struct Guard(Utf8PathBuf);
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
        }
    }
    let guard = Guard(dir);
    match tempfile::tempfile_in(&guard.0) {
        Ok(_) => None,
        Err(_) => Some(Box::new(guard)),
    }
}

#[test]
fn save_keeps_bom_and_line_endings() {
    for corpus in [
        "edge-cases/ttl/bom.ttl",
        "edge-cases/ttl/crlf.ttl",
        "edge-cases/omn/crlf.omn",
        "edge-cases/ofn/bom-crlf.ofn",
        "edge-cases/rdf/bom-crlf.rdf",
    ] {
        let (_dir, path, mut writer, doc) = opened(corpus);
        let original = fs::read(&path).unwrap();
        touch(&mut writer, doc, "Saved");
        let state = save::save_now(&mut writer, doc, &REWRITE, &[])
            .unwrap()
            .unwrap();
        let saved = fs::read(&path).unwrap();
        assert_ne!(saved, original, "{corpus}");
        assert_eq!(
            saved.starts_with(b"\xEF\xBB\xBF"),
            original.starts_with(b"\xEF\xBB\xBF"),
            "{corpus}"
        );
        assert_eq!(state.bom, original.starts_with(b"\xEF\xBB\xBF"), "{corpus}");
        assert_eq!(LineEnd::of(&saved), LineEnd::of(&original), "{corpus}");
        if LineEnd::of(&original) == LineEnd::CrLf {
            assert_eq!(lone_line_feeds(&saved), 0, "{corpus}");
        }
        assert_reads_back(&writer, doc);
    }
}

#[test]
fn saved_file_reads_back_to_model() {
    let entries: Vec<_> = testkit::ontologies(Group::Small)
        .into_iter()
        .filter(|entry| entry.expect == Expect::Ok && testkit::known_horned_gap(entry).is_none())
        .filter(|entry| !entry.is_copy())
        .collect();
    testkit::require_present(&entries);
    let mut formats = BTreeSet::new();
    for entry in entries {
        let (_dir, _path, mut writer, doc) = opened(&entry.path);
        touch(&mut writer, doc, "Saved");
        save::save_now(&mut writer, doc, &REWRITE, &[]).unwrap();
        assert!(!dirty(&writer, doc), "{entry}");
        assert_reads_back(&writer, doc);
        formats.insert(format!(
            "{:?}",
            writer.snapshot().document(doc).unwrap().format()
        ));
    }
    assert_eq!(formats.len(), 5, "{formats:?}");
}

#[test]
fn ofn_multiline_literal_survives_crlf_save() {
    let (dir, dir_path) = temp_dir();
    let path = dir_path.join("o.ofn");
    let text = "Prefix(:=<http://example.org/>)\r\n\
        Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\r\n\
        Ontology(<http://example.org/o>\r\n\
        AnnotationAssertion(rdfs:comment :A \"one\ntwo\r\nthree\")\r\n)\r\n";
    fs::write(&path, text).unwrap();
    let mut writer = Writer::new();
    let doc = open(&mut writer, &path);
    touch(&mut writer, doc, "B");
    save::save_now(&mut writer, doc, &REWRITE, &[]).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("\"one\ntwo\r\nthree\""), "{saved}");
    assert_eq!(lone_line_feeds(saved.as_bytes()), 1, "{saved}");
    assert_reads_back(&writer, doc);
    drop(dir);
}

#[test]
fn unsupported_encoding_is_not_saved() {
    let (dir, dir_path) = temp_dir();
    let path = dir_path.join("latin1.owx");
    let text = "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n\
        <Ontology xmlns=\"http://www.w3.org/2002/07/owl#\" ontologyIRI=\"http://example.org/o\">\n\
        <Declaration><Class IRI=\"http://example.org/A\"/></Declaration>\n</Ontology>\n";
    fs::write(&path, text).unwrap();
    let mut writer = Writer::new();
    let doc = open(&mut writer, &path);
    touch(&mut writer, doc, "B");
    let result = save::save_now(&mut writer, doc, &overwrite(&path), &[]);
    assert!(
        matches!(&result, Err(SaveError::UnsupportedEncoding { encoding, .. }) if encoding.to_string() == "ISO-8859-1"),
        "{result:?}"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    drop(dir);
}

/// A file that declares US-ASCII holds only ASCII: a label with other characters is not saved under that
/// declaration, and the file stays as it was. Plain ASCII still saves.
#[test]
fn a_file_declared_ascii_is_not_saved_with_other_characters() {
    let (dir, dir_path) = temp_dir();
    let path = dir_path.join("ascii.owl");
    let text = "<?xml version=\"1.0\" encoding=\"US-ASCII\"?>\n\
        <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
        xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n\
        <owl:Ontology rdf:about=\"http://example.org/o\"/>\n\
        <owl:Class rdf:about=\"http://example.org/noesis/A\"/>\n\
        </rdf:RDF>\n";
    fs::write(&path, text).unwrap();
    let mut writer = Writer::new();
    let doc = open(&mut writer, &path);
    let label = |value: &str| -> Arc<Comp> {
        let b = Build::new_arc();
        Arc::new(
            Component::from(horned_owl::model::AnnotationAssertion {
                subject: b.iri("http://example.org/noesis/A").into(),
                ann: horned_owl::model::Annotation {
                    ap: b.annotation_property("http://www.w3.org/2000/01/rdf-schema#label"),
                    av: horned_owl::model::Literal::Simple {
                        literal: value.to_owned(),
                    }
                    .into(),
                    ann: model::Annotations::new(),
                },
            })
            .into(),
        )
    };
    let add = |writer: &mut Writer, value: &str| {
        let tx = Transaction {
            label: "Label".to_owned(),
            commands: vec![Command::AddComponent {
                doc,
                component: label(value),
            }],
            expected: writer.revision(),
        };
        if let Err(rejection) = writer.apply(tx) {
            panic!("{rejection}");
        }
    };
    add(&mut writer, "Gr\u{f6}\u{df}e");
    let result = save::save_now(&mut writer, doc, &overwrite(&path), &[]);
    assert!(
        matches!(&result, Err(SaveError::NotInEncoding { .. })),
        "{result:?}: {}",
        fs::read_to_string(&path).unwrap()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    writer.undo().unwrap();
    add(&mut writer, "Size");
    must(save::save_now(&mut writer, doc, &overwrite(&path), &[]));
    assert!(fs::read(&path).unwrap().is_ascii());
    drop(dir);
}

/// Every write of a file, not only saving a document, refuses bytes their declaration cannot hold, and writes
/// nothing; with a byte order mark the declaration is read the same.
#[test]
fn bytes_their_declaration_cannot_hold_are_not_written() {
    let (dir, dir_path) = temp_dir();
    let path = dir_path.join("written.owl");
    let declared = "<?xml version=\"1.0\" encoding=\"ascii\"?>\n<a>Gr\u{f6}\u{df}e</a>\n";
    let result = save::write_bytes(
        &path,
        declared.as_bytes(),
        &commands::save::Replaces::Anything,
    );
    assert!(
        matches!(
            &result,
            Err(SaveError::NotInEncoding {
                character: '\u{f6}',
                ..
            })
        ),
        "{result:?}"
    );
    assert!(!path.exists());
    let plain = "\u{feff}<?xml version=\"1.0\" encoding=\"US-ASCII\"?>\n<a>Size</a>\n";
    must(save::write_bytes(
        &path,
        plain.as_bytes(),
        &commands::save::Replaces::Anything,
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), plain);
    drop(dir);
}

#[test]
fn unchanged_document_is_not_written() {
    for corpus in ["fetched/pizza/pizza.owl", "pizza/pizza.ttl"] {
        let (_dir, path, mut writer, doc) = opened(corpus);
        let original = fs::read(&path).unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        assert!(
            save::save_now(&mut writer, doc, &REWRITE, &[])
                .unwrap()
                .is_none()
        );

        // Changed and changed back: still nothing to save.
        touch(&mut writer, doc, "Saved");
        assert!(dirty(&writer, doc), "{corpus}");
        writer.undo().unwrap().unwrap();
        assert!(!dirty(&writer, doc), "{corpus}");
        assert!(
            save::save_now(&mut writer, doc, &REWRITE, &[])
                .unwrap()
                .is_none()
        );

        assert_eq!(fs::read(&path).unwrap(), original, "{corpus}");
        assert_eq!(
            fs::metadata(&path).unwrap().modified().unwrap(),
            modified,
            "{corpus}"
        );
    }
}

#[test]
fn save_refuses_externally_changed_file() {
    let (_dir, path, mut writer, doc) = opened("edge-cases/ofn/comments.ofn");
    touch(&mut writer, doc, "A");
    let mut external = fs::read(&path).unwrap();
    external.extend_from_slice(b"\n# changed elsewhere\n");
    fs::write(&path, &external).unwrap();
    let result = save::save_now(&mut writer, doc, &REWRITE, &[]);
    assert!(
        matches!(result, Err(SaveError::ExternallyChanged { .. })),
        "{result:?}"
    );
    assert_eq!(fs::read(&path).unwrap(), external);
    assert!(dirty(&writer, doc));
}

#[test]
fn overwrite_after_confirmation() {
    for corpus in ["edge-cases/ofn/comments.ofn", "edge-cases/ttl/comments.ttl"] {
        let (_dir, path, mut writer, doc) = opened(corpus);
        touch(&mut writer, doc, "A");
        fs::write(&path, b"changed elsewhere").unwrap();
        let state = save::save_now(&mut writer, doc, &overwrite(&path), &[])
            .unwrap()
            .unwrap();
        let saved = fs::read(&path).unwrap();
        assert!(state.matches(&saved), "{corpus}");
        assert!(!dirty(&writer, doc), "{corpus}");
        assert_reads_back(&writer, doc);
    }
}

#[test]
fn a_confirmation_covers_only_the_version_it_was_given_for() {
    for gone in [false, true] {
        let (_dir, path, mut writer, doc) = opened("edge-cases/ttl/comments.ttl");
        touch(&mut writer, doc, "A");
        if gone {
            fs::remove_file(&path).unwrap();
        } else {
            fs::write(&path, b"seen by the user").unwrap();
        }
        let confirmed = overwrite(&path);
        // Another program writes once more before the save.
        fs::write(&path, b"never seen").unwrap();
        let result = save::save_now(&mut writer, doc, &confirmed, &[]);
        assert!(
            matches!(&result, Err(SaveError::ExternallyChanged { found, .. }) if *found == ContentHash::of(b"never seen")),
            "{result:?}"
        );
        assert_eq!(fs::read(&path).unwrap(), b"never seen");
        assert!(dirty(&writer, doc));
        // Gone again, as the user saw it: the confirmation holds.
        if !gone {
            continue;
        }
        fs::remove_file(&path).unwrap();
        save::save_now(&mut writer, doc, &confirmed, &[])
            .unwrap()
            .unwrap();
        assert_reads_back(&writer, doc);
    }
}

#[test]
fn deleted_file_counts_as_changed() {
    let (_dir, path, mut writer, doc) = opened("edge-cases/ttl/comments.ttl");
    touch(&mut writer, doc, "A");
    fs::remove_file(&path).unwrap();
    let result = save::save_now(&mut writer, doc, &REWRITE, &[]);
    assert!(
        matches!(result, Err(SaveError::ExternallyDeleted { .. })),
        "{result:?}"
    );
    assert!(!path.exists());
    save::save_now(&mut writer, doc, &overwrite(&path), &[])
        .unwrap()
        .unwrap();
    assert_reads_back(&writer, doc);
}

#[test]
fn save_records_written_hash() {
    let (_dir, path, mut writer, doc) = opened("edge-cases/rdf/comments.rdf");
    touch(&mut writer, doc, "A");
    let revision = writer.revision();
    let state = save::save_now(&mut writer, doc, &REWRITE, &[])
        .unwrap()
        .unwrap();
    assert!(writer.revision() > revision);
    let saved = fs::read(&path).unwrap();
    let snapshot = writer.snapshot();
    let file = snapshot.document(doc).unwrap().file();
    assert_eq!(*file, state);
    assert_eq!(file.hash, ContentHash::of(&saved));
    // The file watcher recognizes its own write ...
    assert!(file.matches(&saved));
    // ... and the next save checks against it, not against the file as loaded.
    touch(&mut writer, doc, "B");
    save::save_now(&mut writer, doc, &REWRITE, &[])
        .unwrap()
        .unwrap();
    assert_reads_back(&writer, doc);
}

#[test]
fn undo_after_save_marks_dirty() {
    for corpus in ["edge-cases/ofn/comments.ofn", "edge-cases/ttl/comments.ttl"] {
        let (_dir, _path, mut writer, doc) = opened(corpus);
        touch(&mut writer, doc, "A");
        let undo = writer.undo_state();
        save::save_now(&mut writer, doc, &REWRITE, &[])
            .unwrap()
            .unwrap();
        assert_eq!(writer.undo_state(), undo, "{corpus}");
        assert!(!dirty(&writer, doc));
        writer.undo().unwrap().unwrap();
        assert!(dirty(&writer, doc), "{corpus}");
        writer.redo().unwrap().unwrap();
        assert!(!dirty(&writer, doc), "{corpus}");
    }
}

#[test]
fn undo_to_saved_state_is_clean() {
    for corpus in ["edge-cases/ofn/comments.ofn", "edge-cases/ttl/comments.ttl"] {
        let (_dir, _path, mut writer, doc) = opened(corpus);
        touch(&mut writer, doc, "A");
        save::save_now(&mut writer, doc, &REWRITE, &[])
            .unwrap()
            .unwrap();
        touch(&mut writer, doc, "B");
        touch(&mut writer, doc, "C");
        assert!(dirty(&writer, doc), "{corpus}");
        writer.undo().unwrap().unwrap();
        assert!(dirty(&writer, doc), "{corpus}");
        writer.undo().unwrap().unwrap();
        assert!(!dirty(&writer, doc), "{corpus}");
        assert!(
            save::save_now(&mut writer, doc, &REWRITE, &[])
                .unwrap()
                .is_none()
        );
    }
}

#[test]
fn edit_during_save_stays_dirty() {
    for corpus in ["edge-cases/ofn/comments.ofn", "edge-cases/ttl/comments.ttl"] {
        let (_dir, path, mut writer, doc) = opened(corpus);
        touch(&mut writer, doc, "A");
        let (snapshot, sources) = writer.snapshots().latest_with_sources();
        let job = save::prepare(&snapshot, &sources, doc, &REWRITE, &[])
            .unwrap()
            .unwrap();
        // Input arrives while the task writes the file.
        touch(&mut writer, doc, "B");
        let state = save::write(&job, &REWRITE).unwrap();
        assert_eq!(writer.mark_saved(&job, state.clone()), SaveRecord::Recorded);
        assert!(dirty(&writer, doc), "{corpus}");
        assert_eq!(*writer.snapshot().document(doc).unwrap().file(), state);
        assert!(state.matches(&fs::read(&path).unwrap()));
        // Undoing the input goes back to what the file holds.
        writer.undo().unwrap().unwrap();
        assert!(!dirty(&writer, doc), "{corpus}");
    }
}

#[test]
fn rewrite_needs_confirmation() {
    let (_dir, _path, mut writer, doc) = opened("edge-cases/owx/comments.owx");
    touch(&mut writer, doc, "A");
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let result = save::prepare(&snapshot, &sources, doc, &SaveOptions::default(), &[]);
    assert!(
        matches!(
            result,
            Err(SaveError::RewriteNeedsConfirmation {
                format: Format::OwlXml,
                ..
            })
        ),
        "{result:?}"
    );
    let job = save::prepare(&snapshot, &sources, doc, &REWRITE, &[])
        .unwrap()
        .unwrap();
    assert!(job.rewrite);

    // A document with source text is saved as its text: no rewrite.
    let (_dir, _path, mut writer, doc) = opened("edge-cases/ttl/comments.ttl");
    touch(&mut writer, doc, "A");
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let job = save::prepare(&snapshot, &sources, doc, &SaveOptions::default(), &[])
        .unwrap()
        .unwrap();
    assert!(!job.rewrite);
    assert_eq!(
        job.bytes,
        sources.get(doc).unwrap().text().to_string().as_bytes()
    );
}

#[test]
fn read_only_document_is_not_saved() {
    let (dir, dir_path) = temp_dir();
    let path = copy(&dir_path, "edge-cases/ofn/comments.ofn");
    let mut writer = Writer::new();
    let editable = [ReadOnlyReason::WriteProtected].into_iter().collect();
    let doc = open_as(&mut writer, &path, editable);
    let result = save::save_now(&mut writer, doc, &overwrite(&path), &[]);
    assert!(matches!(result, Err(SaveError::ReadOnly(_))), "{result:?}");
    let unknown = DocId::from_raw(99);
    let result = save::save_now(&mut writer, unknown, &overwrite(&path), &[]);
    assert!(matches!(result, Err(SaveError::UnknownDocument(d)) if d == unknown));
    drop(dir);
}

#[cfg(unix)]
#[test]
fn save_writes_through_symlink() {
    let (_dir, path, mut writer, _) = opened("edge-cases/ofn/comments.ofn");
    let link = path.parent().unwrap().join("link.ofn");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    let doc = open(&mut writer, &link);
    touch(&mut writer, doc, "A");
    save::save_now(&mut writer, doc, &REWRITE, &[])
        .unwrap()
        .unwrap();
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_reads_back(&writer, doc);
    assert_eq!(fs::read(&path).unwrap(), fs::read(&link).unwrap());
}

/// Ontology `o<n>` in Functional Syntax declaring the classes `names`.
fn ontology_text(n: u32, names: &[&str]) -> String {
    let decls: String = names
        .iter()
        .map(|name| format!("Declaration(Class(:{name}))\n"))
        .collect();
    format!(
        "Prefix(:=<{}>)\nOntology(<{}o{n}>\n{decls})\n",
        common::EX,
        common::EX
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Random commands, then saving every dirty document: each file reads back to its model, and the saved
    /// documents are clean.
    #[test]
    fn saved_file_reads_back_after_random_commands(
        transactions in prop::collection::vec(common::generate::transaction(), 1..8)
    ) {
        use common::generate::*;
        let (dir, dir_path) = temp_dir();
        let mut writer = Writer::new();
        let mut ids = Vec::new();
        for (n, names, editable) in [
            (0, &["A", "B"][..], Editable::default()),
            (1, &["C"][..], Editable::default()),
            (2, &["D"][..], [ReadOnlyReason::OutsideProject].into_iter().collect()),
        ] {
            let path = dir_path.join(format!("o{n}.ofn"));
            fs::write(&path, ontology_text(n, names)).unwrap();
            ids.push(open_as(&mut writer, &path, editable));
        }
        let docs = doc_slots(ids[0], ids[1], ids[2]);
        let mut seen = Vec::new();
        for (specs, base) in &transactions {
            let commands = resolve(&writer, &docs, &mut seen, specs);
            let expected = expected(base, writer.revision());
            let _ = writer.apply(Transaction { label: "random".to_owned(), commands, expected });
        }
        let mut refused = Vec::new();
        for doc in save::dirty_documents(&writer.snapshot()) {
            match save::save_now(&mut writer, doc, &REWRITE, &[]) {
                Ok(_) => {
                    prop_assert!(!dirty(&writer, doc));
                    assert_reads_back(&writer, doc);
                }
                // A malformed component the format cannot keep: the document has one
                // with exactly this reason and stays unsaved.
                Err(SaveError::Serialize(model::SerializeError::NotWritable { reason, .. })) => {
                    let found = document(&writer, doc)
                        .store()
                        .iter()
                        .any(|(_, comp)| model::wellformed::check(comp).first() == Some(&reason));
                    prop_assert!(found, "{doc}: no component with {reason}");
                    prop_assert!(dirty(&writer, doc));
                    refused.push(doc);
                }
                Err(err) => panic!("{doc}: {err}"),
            }
        }
        prop_assert_eq!(save::dirty_documents(&writer.snapshot()), refused);
        drop(dir);
    }
}

/// The dirty check of a document without source text compares it with the version last saved. On
/// go-base, measure what that adds to a commit. Needs `just fetch-all`.
#[test]
#[ignore = "measurement on go-base; run in release with --run-ignored only"]
fn dirty_check_on_large_document() {
    let entry = testkit::entry("fetched/go/go-base.owl");
    testkit::require_present(std::slice::from_ref(&entry));
    let bytes = entry.read();
    let parsed = syntax::load(&bytes, &LoadOptions::default()).unwrap();
    let mut writer = Writer::new();
    let doc = writer.add_document("go-base.owl".into(), Editable::default(), parsed);
    let mut times = Vec::new();
    for i in 0..20 {
        let start = std::time::Instant::now();
        touch(&mut writer, doc, &format!("C{i}"));
        times.push(start.elapsed());
    }
    let start = std::time::Instant::now();
    for _ in 0..20 {
        writer.undo().unwrap().unwrap();
    }
    let undo = start.elapsed() / 20;
    assert!(!dirty(&writer, doc));
    times.sort();
    println!(
        "go-base commit with dirty check: median {:?}, max {:?}; undo {:?}",
        times[times.len() / 2],
        times[times.len() - 1],
        undo
    );
}

/// One file per format with the class declaration `:Z`, which the tests replace by a malformed component.
const KEEP_FILES: [(&str, &str); 5] = [
    (
        "o.ofn",
        "Prefix(:=<http://example.org/noesis/>)\nOntology(<http://example.org/noesis/o>\nDeclaration(Class(:Z))\n)\n",
    ),
    (
        "o.owx",
        "<?xml version=\"1.0\"?>\n<Ontology xmlns=\"http://www.w3.org/2002/07/owl#\" \
         ontologyIRI=\"http://example.org/noesis/o\">\n\
         <Declaration><Class IRI=\"http://example.org/noesis/Z\"/></Declaration>\n</Ontology>\n",
    ),
    (
        "o.rdf",
        "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
         xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n\
         <owl:Ontology rdf:about=\"http://example.org/noesis/o\"/>\n\
         <owl:Class rdf:about=\"http://example.org/noesis/Z\"/>\n</rdf:RDF>\n",
    ),
    (
        "o.ttl",
        "@prefix : <http://example.org/noesis/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         <http://example.org/noesis/o> a owl:Ontology .\n:Z a owl:Class .\n",
    ),
    (
        "o.omn",
        "Prefix: : <http://example.org/noesis/>\nOntology: <http://example.org/noesis/o>\nClass: :Z\n",
    ),
];

/// Malformed components, one per structural rule of `model::wellformed` that a restore can bring back.
fn malformed_samples() -> Vec<(&'static str, Arc<Comp>)> {
    use horned_owl::model::{
        ClassExpression, DisjointClasses, DisjointUnion, EquivalentClasses, HasKey, Individual,
        SameIndividual, SubClassOf,
    };
    let b = Build::new_arc();
    let class = |n: &str| ClassExpression::Class(b.class(format!("http://example.org/noesis/{n}")));
    let comp = |c: Component| Arc::new(Comp::from(c));
    vec![
        (
            "EquivalentClasses(:A)",
            comp(EquivalentClasses(vec![class("A")]).into()),
        ),
        (
            "DisjointClasses(:A)",
            comp(DisjointClasses(vec![class("A")]).into()),
        ),
        (
            "SubClassOf(:A ObjectIntersectionOf(:B))",
            comp(
                SubClassOf {
                    sub: class("A"),
                    sup: ClassExpression::ObjectIntersectionOf(vec![class("B")]),
                }
                .into(),
            ),
        ),
        (
            "SubClassOf(:A ObjectOneOf())",
            comp(
                SubClassOf {
                    sub: class("A"),
                    sup: ClassExpression::ObjectOneOf(vec![]),
                }
                .into(),
            ),
        ),
        (
            "SameIndividual(:i)",
            comp(
                SameIndividual(vec![Individual::Named(
                    b.named_individual("http://example.org/noesis/i"),
                )])
                .into(),
            ),
        ),
        (
            "DisjointUnion(:A :B)",
            comp(DisjointUnion(b.class("http://example.org/noesis/A"), vec![class("B")]).into()),
        ),
        (
            "HasKey(:A ())",
            comp(
                HasKey {
                    ce: class("A"),
                    vpe: vec![],
                }
                .into(),
            ),
        ),
        (
            "Declaration(Class(<rel>))",
            comp(DeclareClass(b.class("rel")).into()),
        ),
    ]
}

/// What became of a malformed component brought back by a restore and then saved.
#[derive(Debug, PartialEq, Eq)]
enum Kept {
    /// The command was refused: the text of the document cannot hold it (Turtle, RDF/XML, Manchester).
    RefusedByCommand,
    /// Saving refused it, with the rule it violates; the document stays unsaved.
    RefusedBySave,
    /// Saved, and the file reads back to the model.
    ReadsBack,
}

/// With `write.read_back` off, saving writes what the check refuses (with it on, as `restore_and_save` shows): a
/// relative IRI in OWL/XML, which no reader takes back. The file holds it, unchecked.
#[test]
fn saving_without_read_back_writes_what_the_check_refuses() {
    let (_, comp) = malformed_samples()
        .into_iter()
        .find(|(label, _)| *label == "Declaration(Class(<rel>))")
        .unwrap_or_else(|| panic!("no sample with a relative IRI"));
    let (name, text) = KEEP_FILES[1];
    assert_eq!(name, "o.owx");
    assert_eq!(restore_and_save(name, text, &comp), Kept::RefusedBySave);
    let Some(Restored {
        _dir,
        path,
        mut writer,
        doc,
    }) = restored(name, text, &comp)
    else {
        panic!("the restore was refused");
    };
    let unchecked = SaveOptions {
        read_back: model::ReadBack::Skip,
        ..REWRITE
    };
    must(save::save_now(&mut writer, doc, &unchecked, &[]));
    let written = must(fs::read_to_string(&path));
    assert!(written.contains("IRI=\"rel\""), "{written}");
}

/// A fresh copy of file `name` with `comp` restored in place of `:Z`, before saving.
struct Restored {
    _dir: TempDir,
    path: Utf8PathBuf,
    writer: Writer,
    doc: DocId,
}

/// Writes `text` as file `name`, opens it and restores `comp` in place of its declaration; `None` if the command is
/// refused.
fn restored(name: &str, text: &str, comp: &Arc<Comp>) -> Option<Restored> {
    let (dir, dir_path) = temp_dir();
    let path = dir_path.join(name);
    must(fs::write(&path, text));
    let mut writer = Writer::new();
    let doc = open(&mut writer, &path);
    let key = document(&writer, doc)
        .store()
        .iter()
        .find(|(_, c)| matches!(c.component, Component::DeclareClass(_)))
        .map(|(key, _)| key)
        .unwrap_or_else(|| panic!("{name}: no declaration"));
    let id = model::AxiomId { doc, key };
    let remove = Transaction {
        label: "Remove".to_owned(),
        commands: vec![Command::RemoveComponent { id }],
        expected: writer.revision(),
    };
    must(writer.apply(remove));
    // A restore is not checked for structure: undo brings back what was loaded.
    let restore = Transaction {
        label: "Restore".to_owned(),
        commands: vec![Command::RestoreComponent {
            id,
            component: Arc::clone(comp),
        }],
        expected: writer.revision(),
    };
    writer.apply(restore).ok()?;
    Some(Restored {
        _dir: dir,
        path,
        writer,
        doc,
    })
}

/// Restores `comp` in place of `:Z` in a fresh copy of file `name` and saves.
fn restore_and_save(name: &str, text: &str, comp: &Arc<Comp>) -> Kept {
    let Some(Restored {
        _dir,
        path,
        mut writer,
        doc,
    }) = restored(name, text, comp)
    else {
        return Kept::RefusedByCommand;
    };
    let before = must(fs::read(&path));
    match save::save_now(&mut writer, doc, &REWRITE, &[]) {
        Ok(_) => {
            assert_reads_back(&writer, doc);
            Kept::ReadsBack
        }
        Err(SaveError::Serialize(model::SerializeError::NotWritable {
            reason, component, ..
        })) => {
            assert_eq!(
                Some(&reason),
                model::wellformed::check(comp).first(),
                "{name}"
            );
            assert!(!component.is_empty());
            assert!(dirty(&writer, doc), "{name}: still unsaved");
            assert_eq!(must(fs::read(&path)), before, "{name}: file unchanged");
            Kept::RefusedBySave
        }
        Err(err) => panic!("{name}: {err}"),
    }
}

/// A malformed component that the format cannot keep (Horned-OWL's writer drops it or
/// writes what its reader refuses) is never saved silently. Saving refuses it and names it; what is saved reads
/// back. The seed `cc 3cd3845f…` of the proptest below is `EquivalentClasses` with one class in Functional Syntax.
#[test]
fn save_rejects_component_the_format_cannot_keep() {
    let mut seen = Vec::new();
    for (name, text) in KEEP_FILES {
        for (label, comp) in malformed_samples() {
            assert!(
                !model::wellformed::check(&comp).is_empty(),
                "{label} is malformed"
            );
            seen.push((name, label, restore_and_save(name, text, &comp)));
        }
    }
    let kept = |name: &str, label: &str| {
        seen.iter()
            .find(|(n, l, _)| *n == name && *l == label)
            .map(|(_, _, kept)| kept)
    };
    // Functional Syntax: Horned-OWL's writer leaves the component out of the text; the command is refused.
    assert_eq!(
        kept("o.ofn", "EquivalentClasses(:A)"),
        Some(&Kept::RefusedByCommand)
    );
    // OWL/XML keeps it.
    assert_eq!(
        kept("o.owx", "EquivalentClasses(:A)"),
        Some(&Kept::ReadsBack)
    );
    // A relative IRI: no format keeps it.
    for (name, _) in KEEP_FILES {
        assert_ne!(
            kept(name, "Declaration(Class(<rel>))"),
            Some(&Kept::ReadsBack),
            "{name}"
        );
    }
    // Horned-OWL's RDF writer panics on an empty list; the command is refused instead.
    assert_eq!(
        kept("o.ttl", "SubClassOf(:A ObjectOneOf())"),
        Some(&Kept::RefusedByCommand)
    );
    assert_eq!(
        kept("o.rdf", "HasKey(:A ())"),
        Some(&Kept::RefusedByCommand)
    );
}
