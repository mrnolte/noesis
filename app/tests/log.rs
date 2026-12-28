//! The app installs its subscriber for the whole process, including the writer thread.

use std::fs;
use std::path::Path;

use api::dto::{CommandDto, RevisionDto, TransactionDto};
use api::{Core, OpenOptions, Origin};
use camino::Utf8PathBuf;

/// The text of all log files in `dir`.
fn logged(dir: &Path) -> String {
    let mut text = String::new();
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{e}")) {
        let path = entry.unwrap_or_else(|e| panic!("{e}")).path();
        text.push_str(&fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}")));
    }
    text
}

#[test]
fn log_file_has_core_spans() {
    let logs = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| panic!("no workspace"));
    let project = Utf8PathBuf::from_path_buf(root.join("corpus").join("acme-mfg"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let cache = Utf8PathBuf::from_path_buf(cache.path().join("cache"))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    let (filter, _) = api::logging::filter(Some("debug"));
    let subscriber =
        app::log::subscriber(logs.path(), filter, false).unwrap_or_else(|e| panic!("{e}"));
    api::logging::install(subscriber).unwrap();
    {
        let core = Core::new().unwrap_or_else(|e| panic!("core: {e}"));
        let info = core
            .open_project(
                &project,
                &OpenOptions {
                    offline: true,
                    cache: Some(cache),
                    ..OpenOptions::default()
                },
            )
            .unwrap_or_else(|e| panic!("{project}: {e}"));
        let doc = info
            .documents
            .iter()
            .find(|d| {
                matches!(d.origin, Origin::Project) && d.path.path().extension() == Some("ttl")
            })
            .unwrap_or_else(|| panic!("no Turtle file in the project: {:?}", info.documents));
        let revision: RevisionDto = core.snapshots().latest().revision().into();
        let applied = core
            .execute(TransactionDto {
                label: api::foreign("marker prefix"),
                expected: revision,
                commands: vec![CommandDto::SetPrefix {
                    doc: doc.id.into(),
                    prefix: "marker".to_owned(),
                    namespace: "http://example.org/marker#".to_owned(),
                }],
            })
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(applied.effect);
        core.undo().unwrap();
        core.close_project(&api::CloseOptions::default()).unwrap();
    }
    let text = logged(logs.path());
    for step in [": changed ", ": undone ", "project closed"] {
        assert_eq!(text.matches(step).count(), 1, "{text}");
    }
    assert!(text.contains("execute"), "{text}");
    assert!(!text.contains("marker"), "{text}");
    assert!(text.contains(":writer:"), "{text}");
    assert!(text.contains("time.busy="), "{text}");
}
