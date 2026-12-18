//! Helpers of the resolver tests: temporary folders and small ontologies.

#![allow(dead_code)]

use camino::Utf8PathBuf;

/// A temporary folder as UTF-8 path.
pub struct Folder {
    _dir: tempfile::TempDir,
    pub path: Utf8PathBuf,
}

impl Folder {
    pub fn new() -> Folder {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
        let path = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
        let path = resolver::absolute(&path).unwrap_or_else(|e| panic!("absolute: {e}"));
        Folder { _dir: dir, path }
    }

    pub fn write(&self, path: &str, text: &str) -> Utf8PathBuf {
        let path = self.path.join(path);
        std::fs::create_dir_all(
            path.parent()
                .unwrap_or_else(|| panic!("{path} has no parent")),
        )
        .unwrap_or_else(|e| panic!("folder: {e}"));
        std::fs::write(&path, text).unwrap_or_else(|e| panic!("writes: {e}"));
        path
    }
}

/// A Turtle ontology `iri` with one class.
pub fn ontology(iri: &str, imports: &[&str]) -> String {
    let mut text =
        format!("@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<{iri}> a owl:Ontology");
    for import in imports {
        text.push_str(&format!(" ;\n    owl:imports <{import}>"));
    }
    text.push_str(&format!(" .\n<{iri}#C> a owl:Class .\n"));
    text
}
