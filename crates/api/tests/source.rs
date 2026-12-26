//! Core integration tests of the source view: positions as the editor counts them, input and its base.

mod common;

use std::fs;

use api::SaveRequest;
use api::dto::{CommandDto, RevisionDto, TransactionDto};
use api::source::{EditorId, InputDto, InputResult, OpenedSource, SourceView, TextEditDto};
use api::{
    ApiError, Core, DocId, Event, Layer, OpenOptions, ProjectInfo, ReloadOptions, SettingValueDto,
    options,
};
use camino::Utf8PathBuf;
use common::{Folder, folder};

/// A project in a temporary folder, opened offline with its sources mapped.
struct Project {
    core: Core,
    info: ProjectInfo,
    dir: Folder,
    _cache: Folder,
}

impl Project {
    /// The project of `files` (name, text).
    fn of(files: &[(&str, &str)]) -> Project {
        let dir = folder();
        for (name, text) in files {
            fs::write(dir.path.join(name), text).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        let (core, info, cache) = Project::open(&dir.path);
        Project {
            core,
            info,
            dir,
            _cache: cache,
        }
    }

    fn open(path: &Utf8PathBuf) -> (Core, ProjectInfo, Folder) {
        let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
        let cache = folder();
        let info = core
            .open_project(
                path,
                &OpenOptions {
                    offline: true,
                    cache: Some(cache.path.join("cache")),
                    ..OpenOptions::default()
                },
            )
            .unwrap_or_else(|e| panic!("{path}: {e}"));
        core.wait_for_sources()
            .unwrap_or_else(|e| panic!("{path}: {e}"));
        (core, info, cache)
    }

    /// The project opened anew from its files.
    fn reopened(self) -> Project {
        let (core, info, cache) = Project::open(&self.dir.path);
        Project {
            core,
            info,
            dir: self.dir,
            _cache: cache,
        }
    }

    fn doc(&self, file: &str) -> DocId {
        self.info
            .documents
            .iter()
            .find(|d| d.path.path().file_name() == Some(file))
            .map(|d| d.id)
            .unwrap_or_else(|| panic!("{file} not loaded"))
    }

    /// The source of `doc` to read.
    fn source(&self, doc: DocId) -> SourceView {
        self.core.view_source(doc).unwrap_or_else(|e| panic!("{e}"))
    }

    /// The source of `doc` for a new editor of the window `main`.
    fn editor(&self, doc: DocId) -> OpenedSource {
        self.core
            .open_source(doc, "main", None)
            .unwrap_or_else(|e| panic!("{e}"))
    }

    /// Input into `editor` of the window `main`.
    fn input(
        &self,
        editor: EditorId,
        seq: u64,
        base: RevisionDto,
        edits: &[(usize, usize, &str)],
    ) -> InputResult {
        self.core
            .input_text(
                InputDto {
                    editor,
                    seq,
                    base,
                    edits: edits
                        .iter()
                        .map(|&(from, to, text)| TextEditDto {
                            from,
                            to,
                            text: text.to_owned(),
                        })
                        .collect(),
                },
                "main",
            )
            .unwrap_or_else(|e| panic!("{e}"))
    }

    /// Sets a prefix in `doc` as the structured editor does: its text changes elsewhere than any input.
    fn set_prefix(&self, doc: DocId, prefix: &str) {
        let expected = self
            .core
            .view_ontology(doc)
            .unwrap_or_else(|e| panic!("{e}"))
            .revision;
        self.core
            .execute(TransactionDto {
                label: api::foreign("Set Prefix"),
                expected,
                commands: vec![CommandDto::SetPrefix {
                    doc: doc.into(),
                    prefix: prefix.to_owned(),
                    namespace: format!("http://example.org/{prefix}#"),
                }],
            })
            .unwrap_or_else(|e| panic!("{e}"));
    }

    fn file(&self, name: &str) -> String {
        fs::read_to_string(self.dir.path.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }
}

/// The editor position of `needle` in `text`, as CodeMirror counts: UTF-16 units, each line break one.
fn editor_at(text: &str, needle: &str) -> usize {
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} in {text:?}"));
    text[..at].replace("\r\n", "\n").encode_utf16().count()
}

const CRLF: &str = "@prefix ex: <urn:x:> .\r\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\r\n\r\n\
    <urn:x:o> a owl:Ontology .\r\n# 😀 ü\r\nex:AB a owl:Class .\r\n";

#[test]
fn undo_after_cancelled_typing_reaches_the_file_step() {
    let project = Project::of(&[("main.ttl", CRLF)]);
    let doc = project.doc("main.ttl");
    project.set_prefix(doc, "extra");
    let core = &project.core;
    let request = api::fileops::NewFileDto {
        kind: api::fileops::NewFileKind::Text,
        folder: String::new(),
        name: "notes.md".to_owned(),
        format: None,
        ontology_iri: None,
        set_current: false,
    };
    core.preview_new_file(&request)
        .and_then(|preview| core.new_file(&request, &preview.key))
        .unwrap_or_else(|e| panic!("{e}"));
    let path = project.dir.path.join("notes.md");
    assert!(path.is_file());
    let opened = project.editor(doc);
    let at = editor_at(&opened.view.text, "B a owl:Class");
    let first = project.input(opened.editor, 1, opened.view.version, &[(at, at, "X")]);
    assert!(first.applied);
    let second = project.input(opened.editor, 2, first.version, &[(at, at + 1, "")]);
    assert!(second.applied);
    assert_eq!(project.source(doc).text, opened.view.text);
    assert_eq!(
        core.undo_state().unwrap_or_else(|e| panic!("{e}")).undo_len,
        3
    );
    let undone = core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        undone.label.map(|l| l.english()).as_deref(),
        Some("New File notes.md")
    );
    assert!(!path.exists(), "undo skipped the file step");
    assert_eq!(project.source(doc).text, opened.view.text);
    core.redo().unwrap_or_else(|e| panic!("{e}"));
    assert!(path.is_file());
    // The step on files and then the prefix, in order.
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!path.exists());
    assert!(project.source(doc).text.contains("extra"));
    core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!project.source(doc).text.contains("extra"));
    let state = core.undo_state().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((state.undo_len, state.redo_len), (0, 2));
}

#[test]
fn input_on_crlf_text_lands_where_typed() {
    let project = Project::of(&[("main.ttl", CRLF)]);
    let main = project.doc("main.ttl");
    let opened = project.editor(main);
    let source = &opened.view;
    assert_eq!(source.text, CRLF, "the view keeps the line breaks");
    // `X` between `A` and `B`, after an emoji and four CRLFs.
    let at = editor_at(&source.text, "B a owl:Class");
    let typed = project.input(opened.editor, 1, source.version, &[(at, at, "X")]);
    assert!(typed.applied, "{typed:?}");
    assert!(
        project
            .source(main)
            .text
            .contains("\r\nex:AXB a owl:Class .\r\n"),
        "{:?}",
        project.source(main).text
    );
    // A new line after the class, typed with the editor's line feed.
    let text = project.source(main).text;
    let end = editor_at(&text, "ex:AXB a owl:Class .") + "ex:AXB a owl:Class .".len();
    let line = project.input(
        opened.editor,
        2,
        typed.version,
        &[(end, end, "\nex:C a owl:Class .")],
    );
    assert!(line.applied, "{line:?}");
    assert!(
        project
            .source(main)
            .text
            .ends_with("ex:AXB a owl:Class .\r\nex:C a owl:Class .\r\n"),
        "{:?}",
        project.source(main).text
    );
    // Both inputs began on the same line: one undo step.
    project.core.undo().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        project.source(main).text,
        CRLF,
        "undo restores the line breaks"
    );
    project.core.redo().unwrap_or_else(|e| panic!("{e}"));
    let report = project
        .core
        .save_all(&SaveRequest::default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(report.failed.is_empty(), "{report:?}");
    let expected = CRLF.replace(
        "ex:AB a owl:Class .\r\n",
        "ex:AXB a owl:Class .\r\nex:C a owl:Class .\r\n",
    );
    assert_eq!(project.file("main.ttl"), expected);
    let project = project.reopened();
    let main = project.doc("main.ttl");
    assert_eq!(project.source(main).text, expected, "read anew");
}

#[test]
fn typed_line_break_follows_the_document() {
    // The first line break decides, in either order; the others stay as they are.
    for (first, other) in [("\n", "\r\n"), ("\r\n", "\n")] {
        let text = format!(
            "@prefix owl: <http://www.w3.org/2002/07/owl#> .{first}<urn:x:o> a owl:Ontology .{other}"
        );
        let project = Project::of(&[("main.ttl", &text)]);
        let main = project.doc("main.ttl");
        let opened = project.editor(main);
        let source = &opened.view;
        let end = editor_at(&source.text, "Ontology .") + "Ontology .".len();
        let typed = project.input(
            opened.editor,
            1,
            source.version,
            &[(end, end, "\n<urn:x:C> a owl:Class .")],
        );
        assert!(typed.applied, "{typed:?}");
        assert_eq!(
            project.source(main).text,
            format!(
                "{}{first}<urn:x:C> a owl:Class .{other}",
                text.trim_end_matches(other)
            ),
            "first {first:?}"
        );
    }
}

#[test]
fn joining_two_line_breaks_says_where() {
    // A lone carriage return, a comment, a line feed: without the comment they are one `\r\n`, which the editor
    // still shows as two line breaks.
    let text = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\r# x\n<urn:x:o> a owl:Ontology .\n";
    let project = Project::of(&[("main.ttl", text)]);
    let main = project.doc("main.ttl");
    let opened = project.editor(main);
    let source = &opened.view;
    let from = editor_at(&source.text, "# x");
    let joined = project.input(opened.editor, 1, source.version, &[(from, from + 3, "")]);
    assert!(joined.applied && joined.resync.is_none(), "{joined:?}");
    let core = project.source(main).text;
    assert!(core.contains(".\r\n<urn:x:o>"), "{core:?}");
    assert_eq!(
        joined.joined,
        vec![from - 1],
        "the carriage return's line break"
    );
    let end = editor_at(&core, "Ontology .") + "Ontology .".len();
    let typed = project.input(opened.editor, 2, joined.version, &[(end, end, " ")]);
    assert!(typed.applied && typed.joined.is_empty(), "{typed:?}");
    assert!(project.source(main).text.ends_with("Ontology . \n"));
}

#[test]
fn decorations_count_crlf_as_one_unit() {
    let project = Project::of(&[("main.ttl", CRLF)]);
    let main = project.doc("main.ttl");
    let opened = project.editor(main);
    let source = &opened.view;
    let decorations = project
        .core
        .source_decorations(main, 0, usize::MAX)
        .unwrap_or_else(|e| panic!("{e}"));
    let editor: Vec<u16> = source.text.replace("\r\n", "\n").encode_utf16().collect();
    let colored: Vec<String> = decorations
        .highlights
        .iter()
        .map(|h| String::from_utf16_lossy(&editor[h.from..h.to]))
        .collect();
    assert!(
        colored.iter().any(|c| c == "ex:AB"),
        "the last name is colored where the editor shows it: {colored:?}"
    );
    assert!(colored.iter().any(|c| c == "# 😀 ü"), "{colored:?}");
}

const MAIN: &str = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\n<urn:x:o> a owl:Ontology .\n\n<urn:x:A> a owl:Class .\n";

#[test]
fn a_change_of_the_rights_alone_keeps_the_bases_of_the_editors() {
    let project = Project::of(&[("main.ttl", MAIN)]);
    let main = project.doc("main.ttl");
    let opened = project.editor(main);
    project.set_prefix(main, "ex");
    let path = project.dir.path.join("main.ttl");
    let before = fs::metadata(&path)
        .unwrap_or_else(|e| panic!("{e}"))
        .permissions();
    let mut protected = before.clone();
    protected.set_readonly(true);
    for permissions in [protected, before] {
        fs::set_permissions(&path, permissions).unwrap_or_else(|e| panic!("{e}"));
        project
            .core
            .reload(std::slice::from_ref(&path), &ReloadOptions::default())
            .unwrap_or_else(|e| panic!("{e}"));
    }
    // The text is the same: input on the one the editor has still moves onto the core's.
    let at = editor_at(&opened.view.text, "<urn:x:A>");
    let typed = project.input(
        opened.editor,
        1,
        opened.view.version,
        &[(at, at, "<urn:x:B> a owl:Class .\n")],
    );
    assert!(typed.applied && typed.resync.is_none(), "{typed:?}");
}

#[test]
fn reading_a_view_keeps_the_base_of_other_editors() {
    let project = Project::of(&[("main.ttl", MAIN)]);
    let main = project.doc("main.ttl");
    let a = project.editor(main);
    // The text changes elsewhere; then another editor opens and a view reads the new text.
    project.set_prefix(main, "ex");
    let b = project.editor(main);
    assert_ne!(b.view.version, a.view.version);
    project.source(main);
    // A still types on the text it has: its input moves onto the new text instead of being thrown back.
    let at = editor_at(&a.view.text, "<urn:x:A>");
    let typed = project.input(
        a.editor,
        1,
        a.view.version,
        &[(at, at, "<urn:x:B> a owl:Class .\n")],
    );
    assert!(typed.applied && typed.resync.is_none(), "{typed:?}");
    assert!(
        project
            .source(main)
            .text
            .contains("<urn:x:B> a owl:Class .\n<urn:x:A>")
    );
}

#[test]
fn inputs_of_two_editors_are_told_apart() {
    let project = Project::of(&[("main.ttl", MAIN)]);
    let events = project.core.subscribe();
    let main = project.doc("main.ttl");
    let a = project.editor(main);
    let b = project.editor(main);
    assert_ne!(a.editor, b.editor);
    let end = editor_at(&a.view.text, "<urn:x:A>");
    let first = project.input(
        a.editor,
        1,
        a.view.version,
        &[(end, end, "<urn:x:B> a owl:Class .\n")],
    );
    assert!(first.applied, "{first:?}");
    // B types with the same number, on the text it had: its own input, moved past A's.
    let second = project.input(b.editor, 1, b.view.version, &[(0, 0, "# b\n")]);
    assert!(second.applied && second.resync.is_none(), "{second:?}");
    // A again, on the text after its own input, at its end.
    let mut mine = a.view.text.clone();
    mine.insert_str(end, "<urn:x:B> a owl:Class .\n");
    let third = project.input(
        a.editor,
        2,
        first.version,
        &[(mine.len(), mine.len(), "# a\n")],
    );
    assert!(third.applied && third.resync.is_none(), "{third:?}");
    let text = project.source(main).text;
    assert!(
        text.starts_with("# b\n") && text.ends_with("# a\n"),
        "{text:?}"
    );
    let inputs: Vec<_> = std::iter::from_fn(|| {
        events
            .recv_timeout(std::time::Duration::from_millis(200))
            .ok()
    })
    .filter_map(|event| match event {
        Event::ModelChanged(changed) => changed.input,
        _ => None,
    })
    .map(|input| (input.editor, input.seq))
    .collect();
    assert_eq!(inputs, vec![(a.editor, 1), (b.editor, 1), (a.editor, 2)]);
}

#[test]
fn text_version_stays_when_another_document_changes() {
    let project = Project::of(&[
        ("main.ttl", MAIN),
        ("other.ttl", &MAIN.replace("urn:x:", "urn:y:")),
    ]);
    let main = project.doc("main.ttl");
    let other = project.doc("other.ttl");
    let a = project.editor(main);
    project.set_prefix(other, "ex");
    let decorations = project
        .core
        .source_decorations(main, 0, usize::MAX)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        decorations.version, a.view.version,
        "the colors still belong to the text A has"
    );
    assert_eq!(project.source(main).version, a.view.version);
    project.set_prefix(main, "ex");
    assert_ne!(
        project.source(main).version,
        a.view.version,
        "its own text changed"
    );
    // A text an input made has the version its answer named, also for the decorations.
    let fresh = project.editor(main);
    let typed = project.input(fresh.editor, 1, fresh.view.version, &[(0, 0, "# x\n")]);
    assert!(typed.applied, "{typed:?}");
    assert_eq!(project.source(main).version, typed.version);
    let decorations = project
        .core
        .source_decorations(main, 0, usize::MAX)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(decorations.version, typed.version);
}

#[test]
fn closed_editors_take_no_input() {
    let project = Project::of(&[("main.ttl", MAIN)]);
    let main = project.doc("main.ttl");
    let a = project.editor(main);
    let b = project
        .core
        .open_source(main, "detached", None)
        .unwrap_or_else(|e| panic!("{e}"));
    project.core.close_source(b.editor, "main");
    let input = |editor, base, text: &str| InputDto {
        editor,
        seq: 1,
        base,
        edits: vec![TextEditDto {
            from: 0,
            to: 0,
            text: text.to_owned(),
        }],
    };
    let taken = project
        .core
        .input_text(input(b.editor, b.view.version, ""), "detached")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(taken.applied, "another window cannot close it");
    project.core.close_source(a.editor, "main");
    project.core.close_sources_of("detached");
    for (opened, owner) in [(&a, "main"), (&b, "detached")] {
        let input = project
            .core
            .input_text(input(opened.editor, opened.view.version, "# x\n"), owner);
        assert!(input.is_err(), "{input:?}");
    }
    // A late answer to the closed window opens no editor.
    assert!(project.core.open_source(main, "detached", None).is_err());
    // Opened again under its old id, an editor of another window gets a new one.
    let again = project
        .core
        .open_source(main, "main", Some(b.editor))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(again.editor, b.editor);
}

#[test]
fn another_window_cannot_type_into_an_editor() {
    let project = Project::of(&[("main.ttl", MAIN)]);
    let main = project.doc("main.ttl");
    let a = project.editor(main);
    let b = project
        .core
        .open_source(main, "detached", None)
        .unwrap_or_else(|e| panic!("{e}"));
    let input = |seq, base, text: &str| InputDto {
        editor: a.editor,
        seq,
        base,
        edits: vec![TextEditDto {
            from: 0,
            to: 0,
            text: text.to_owned(),
        }],
    };
    // A second base, so that the refusal is seen to leave both.
    let first = project
        .core
        .input_text(input(1, a.view.version, "# one\n"), "main")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(first.applied, "{first:?}");
    let before = (
        project.core.snapshots().latest().revision(),
        project.source(main),
        project.core.undo_state().unwrap_or_else(|e| panic!("{e}")),
    );
    let events = project.core.subscribe();
    for base in [
        a.view.version,
        first.version,
        RevisionDto::from(model::Revision::from_raw(9999)),
    ] {
        let refused = project
            .core
            .input_text(input(2, base, "# foreign\n"), "detached");
        assert!(
            matches!(refused, Err(ApiError::SourceReadOnly(_))),
            "taken from another window: {refused:?}"
        );
    }
    assert_eq!(
        (
            project.core.snapshots().latest().revision(),
            project.source(main),
            project.core.undo_state().unwrap_or_else(|e| panic!("{e}")),
        ),
        before
    );
    let changed = events
        .try_iter()
        .any(|event| matches!(event, Event::ModelChanged(_)));
    assert!(!changed, "a refused input changes nothing");
    // The editor goes on from both of its bases, the other window in its own editor.
    let second = project
        .core
        .input_text(input(2, first.version, "# two\n"), "main")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(second.applied && second.resync.is_none(), "{second:?}");
    // Away from what was typed since that base.
    let at = |place: usize, mut input: InputDto| {
        input.edits[0].from = place;
        input.edits[0].to = place;
        input
    };
    let own = project
        .core
        .input_text(
            InputDto {
                editor: b.editor,
                ..at(
                    MAIN.find("<urn:x:o>")
                        .unwrap_or_else(|| panic!("no header")),
                    input(1, b.view.version, "# own\n"),
                )
            },
            "detached",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(own.applied, "{own:?}");
    let older = project
        .core
        .input_text(
            at(MAIN.len(), input(3, a.view.version, "# three\n")),
            "main",
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(older.applied, "{older:?}");
    let text = project.source(main).text;
    assert!(!text.contains("foreign"), "{text}");
}

#[test]
fn input_on_a_text_the_editor_was_handed_before_is_taken() {
    let project = Project::of(&[("main.ttl", MAIN)]);
    let main = project.doc("main.ttl");
    let a = project.editor(main);
    // The text changes elsewhere and the editor reads it anew, while its input on the older text is under way.
    project.set_prefix(main, "ex");
    let again = project
        .core
        .open_source(main, "main", Some(a.editor))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.editor, a.editor, "the same editor");
    let at = editor_at(&a.view.text, "<urn:x:A>");
    let typed = project.input(
        a.editor,
        1,
        a.view.version,
        &[(at, at, "<urn:x:B> a owl:Class .\n")],
    );
    assert!(typed.applied && typed.resync.is_none(), "{typed:?}");
}

#[test]
fn colliding_input_comes_back_as_draft() {
    let project = Project::of(&[("main.ttl", MAIN)]);
    let main = project.doc("main.ttl");
    let a = project.editor(main);
    let b = project.editor(main);
    // B changes the class line first.
    let class = editor_at(&b.view.text, "<urn:x:A>");
    let first = project.input(b.editor, 1, b.view.version, &[(class + 7, class + 8, "C")]);
    assert!(first.applied, "{first:?}");
    // A, on the older text, types into the same name and adds a comment at the start: the comment is taken, the
    // name comes back as a draft where it was, in the core's text.
    let typed = project.input(
        a.editor,
        1,
        a.view.version,
        &[(0, 0, "# a\n"), (class + 7, class + 8, "D")],
    );
    assert!(typed.applied, "{typed:?}");
    let core = project.source(main).text;
    assert!(
        core.starts_with("# a\n") && core.contains("<urn:x:C>"),
        "{core:?}"
    );
    assert_eq!(
        typed.resync.as_deref(),
        Some(core.as_str()),
        "the editor takes the core's text"
    );
    let drafts = typed.drafts.unwrap_or_else(|| panic!("placed"));
    assert_eq!(drafts.len(), 1, "{drafts:?}");
    assert_eq!(
        (drafts[0].text.as_str(), drafts[0].deleted.as_str()),
        ("D", "A")
    );
    assert_eq!(
        drafts[0].at,
        editor_at(&core, "C>") + 1,
        "after what B wrote"
    );
    // Nothing of A's fits: not taken, all of it a draft.
    let again = project.input(a.editor, 2, a.view.version, &[(class + 7, class + 8, "E")]);
    assert!(!again.applied, "{again:?}");
    assert_eq!(again.drafts.map(|d| d.len()), Some(1));
}

#[test]
fn input_into_rdf_xml_comes_back_as_drafts() {
    let rdf = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:owl="http://www.w3.org/2002/07/owl#">
  <owl:Ontology rdf:about="urn:x:o"/>
</rdf:RDF>
"#;
    let project = Project::of(&[("main.owl", rdf)]);
    let main = project.doc("main.owl");
    let a = project.editor(main);
    assert!(!a.view.editable);
    // Typed anyway (the lock came while typing): nothing is lost, all of it comes back as drafts in place.
    let at = editor_at(&a.view.text, "</rdf:RDF>");
    let typed = project.input(a.editor, 1, a.view.version, &[(at, at, "<!-- x -->\r\n")]);
    assert!(!typed.applied, "{typed:?}");
    assert_eq!(typed.resync.as_deref(), Some(rdf));
    let drafts = typed.drafts.unwrap_or_else(|| panic!("placed"));
    assert_eq!(drafts.len(), 1, "{drafts:?}");
    assert_eq!(
        (drafts[0].at, drafts[0].text.as_str()),
        (at, "<!-- x -->\n"),
        "line breaks as the editor has them"
    );
}

#[test]
fn a_lock_is_announced_and_keeps_the_editor_whose_input_becomes_a_draft() {
    let project = Project::of(&[("main.ttl", MAIN)]);
    let main = project.doc("main.ttl");
    let a = project.editor(main);
    let events = project.core.subscribe();
    let end = a.view.text.len();
    let lock = |files: Option<Vec<String>>| {
        while events.try_recv().is_ok() {}
        project
            .core
            .set_setting(
                Layer::Project,
                options::PROJECT_LOCKED.key(),
                files.map(SettingValueDto::List),
            )
            .unwrap_or_else(|e| panic!("{e}"));
        let told = events.try_iter().any(|event| {
            matches!(event, Event::ModelChanged(changed)
                if changed.documents_moved == [main.into()] && changed.texts.is_empty())
        });
        assert!(told, "the editor hears of the lock, not of a new text");
        let opened = project
            .core
            .open_source(main, "main", Some(a.editor))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(opened.editor, a.editor, "the same editor");
        opened.view
    };
    let locked = lock(Some(vec!["main.ttl".to_owned()]));
    assert!(!locked.editable);
    // Typed before the editor heard of the lock: it comes back as a draft in place.
    let typed = project.input(a.editor, 1, a.view.version, &[(end, end, "# x\n")]);
    assert!(!typed.applied, "{typed:?}");
    assert_eq!(typed.message, locked.reason);
    let drafts = typed.drafts.unwrap_or_else(|| panic!("placed"));
    assert_eq!(
        drafts
            .iter()
            .map(|d| (d.at, d.text.as_str()))
            .collect::<Vec<_>>(),
        [(end, "# x\n")]
    );
    let open = lock(None);
    assert!(open.editable, "{:?}", open.reason);
    let again = project.input(a.editor, 2, open.version, &[(end, end, "# x\n")]);
    assert!(again.applied, "{again:?}");
}

#[test]
fn a_draft_between_two_taken_edits_stays_between_them() {
    let text = "# 1\n# 2\n# 3\n# 4\n# 5\n";
    let project = Project::of(&[("main.ttl", &format!("{MAIN}{text}"))]);
    let main = project.doc("main.ttl");
    let a = project.editor(main);
    let b = project.editor(main);
    let third = editor_at(&b.view.text, "# 3");
    let first = project.input(b.editor, 1, b.view.version, &[(third + 2, third + 3, "C")]);
    assert!(first.applied, "{first:?}");
    // A's edits at the first and the last comment are taken; the one at the third collides and stays a draft.
    let one = editor_at(&a.view.text, "# 1");
    let five = editor_at(&a.view.text, "# 5");
    let typed = project.input(
        a.editor,
        1,
        a.view.version,
        &[
            (one + 2, one + 3, "one"),
            (third + 2, third + 3, "three"),
            (five + 2, five + 3, "five"),
        ],
    );
    assert!(typed.applied, "{typed:?}");
    let core = project.source(main).text;
    assert!(core.ends_with("# one\n# 2\n# C\n# 4\n# five\n"), "{core:?}");
    let drafts = typed.drafts.unwrap_or_else(|| panic!("placed"));
    assert_eq!(drafts.len(), 1, "{drafts:?}");
    assert_eq!(
        drafts[0].at,
        editor_at(&core, "# C") + 3,
        "right after what B wrote, before the fifth"
    );
}
