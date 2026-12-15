//! Core integration tests of the source view: positions as the editor counts them, input and its base.

mod common;

use std::fs;

use api::SaveRequest;
use api::dto::RevisionDto;
use api::source::{InputDto, InputResult, SourceView, TextEditDto};
use api::{Core, DocId, OpenOptions, ProjectInfo};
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

    fn source(&self, doc: DocId) -> SourceView {
        self.core.view_source(doc).unwrap_or_else(|e| panic!("{e}"))
    }

    fn input(
        &self,
        doc: DocId,
        seq: u64,
        base: RevisionDto,
        edits: &[(usize, usize, &str)],
    ) -> InputResult {
        self.core
            .input_text(InputDto {
                doc: doc.into(),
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
            })
            .unwrap_or_else(|e| panic!("{e}"))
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
fn input_on_crlf_text_lands_where_typed() {
    let project = Project::of(&[("main.ttl", CRLF)]);
    let main = project.doc("main.ttl");
    let source = project.source(main);
    assert_eq!(source.text, CRLF, "the view keeps the line breaks");
    // `X` between `A` and `B`, after an emoji and four CRLFs.
    let at = editor_at(&source.text, "B a owl:Class");
    let typed = project.input(main, 1, source.revision, &[(at, at, "X")]);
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
        main,
        2,
        typed.revision,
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
        let source = project.source(main);
        let end = editor_at(&source.text, "Ontology .") + "Ontology .".len();
        let typed = project.input(
            main,
            1,
            source.revision,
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
    let source = project.source(main);
    let from = editor_at(&source.text, "# x");
    let joined = project.input(main, 1, source.revision, &[(from, from + 3, "")]);
    assert!(joined.applied && joined.resync.is_none(), "{joined:?}");
    let core = project.source(main).text;
    assert!(core.contains(".\r\n<urn:x:o>"), "{core:?}");
    assert_eq!(
        joined.joined,
        vec![from - 1],
        "the carriage return's line break"
    );
    let end = editor_at(&core, "Ontology .") + "Ontology .".len();
    let typed = project.input(main, 2, joined.revision, &[(end, end, " ")]);
    assert!(typed.applied && typed.joined.is_empty(), "{typed:?}");
    assert!(project.source(main).text.ends_with("Ontology . \n"));
}

#[test]
fn decorations_count_crlf_as_one_unit() {
    let project = Project::of(&[("main.ttl", CRLF)]);
    let main = project.doc("main.ttl");
    let source = project.source(main);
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
