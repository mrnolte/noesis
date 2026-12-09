//! Import resolution through XML catalogs: uri → rewriteURI → nextCatalog, catalog by catalog from the
//! one nearest to the importing document up to the project root.
//!
//! A match whose target does not exist does not end the resolution: the next step is tried, up to the web.
//! The missing target is reported once per entry (`catalog.target-missing`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;

use camino::{Utf8Path, Utf8PathBuf};
use syntax::{Catalog, CatalogEntryKind, read_catalog};

use crate::path::{CATALOG_FILE, absolute, file_iri, file_path};
use crate::problem::{Problem, ProblemKind};

/// A catalog file as read.
#[derive(Clone, Debug)]
pub struct CatalogFile {
    /// The absolute path.
    pub path: Utf8PathBuf,
    /// The text.
    pub text: String,
    /// The catalog, or why it could not be read.
    pub catalog: Result<Catalog, syntax::CatalogError>,
}

/// A target a catalog maps an IRI to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    /// The target IRI (`file:` or a web IRI).
    pub(crate) target: String,
    /// The catalog with the entry.
    pub(crate) catalog: Utf8PathBuf,
    /// The line of the entry.
    pub(crate) line: usize,
}

/// The catalogs of a project, read once each.
#[derive(Debug, Default)]
pub(crate) struct Catalogs {
    /// By absolute path; `None` if the file does not exist or cannot be read.
    files: BTreeMap<Utf8PathBuf, Option<CatalogFile>>,
}

impl Catalogs {
    /// The catalog at `path`, read on first use, and the catalogs it names with `nextCatalog`.
    pub(crate) fn load(&mut self, path: &Utf8Path) -> Option<&CatalogFile> {
        let path = absolute(path).ok()?;
        if !self.files.contains_key(&path) {
            let file = fs::read(&path).ok().map(|bytes| {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let catalog = read_catalog(&text, &file_iri(&path));
                CatalogFile {
                    path: path.clone(),
                    text,
                    catalog,
                }
            });
            let next: Vec<Utf8PathBuf> = file
                .as_ref()
                .and_then(|f| f.catalog.as_ref().ok())
                .map(|c| {
                    c.entries
                        .iter()
                        .filter_map(|e| match &e.kind {
                            CatalogEntryKind::NextCatalog { catalog } => file_path(catalog),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            self.files.insert(path.clone(), file);
            for next in next {
                self.load(&next);
            }
        }
        self.files.get(&path).and_then(Option::as_ref)
    }

    /// The catalogs that resolve the imports of a document in `folder`, nearest first: `catalog-v001.xml` in
    /// `folder` and every folder above it up to `root`. A folder outside `root` has its own catalog and then the
    /// root's: the catalog nearer to the importing document wins, then the project root's.
    pub(crate) fn chain(&mut self, folder: &Utf8Path, root: &Utf8Path) -> Vec<Utf8PathBuf> {
        let mut chain = Vec::new();
        let mut push = |catalogs: &mut Catalogs, dir: &Utf8Path| {
            let path = dir.join(CATALOG_FILE);
            if path.is_file() && catalogs.load(&path).is_some() && !chain.contains(&path) {
                chain.push(path);
            }
        };
        if folder.starts_with(root) {
            for dir in folder.ancestors() {
                push(self, dir);
                if dir == root {
                    break;
                }
            }
        } else {
            push(self, folder);
            push(self, root);
        }
        chain
    }

    /// The targets the catalogs of `chain` map `iri` to, in the order they are tried.
    pub(crate) fn candidates(&mut self, iri: &str, chain: &[Utf8PathBuf]) -> Vec<Candidate> {
        let mut out = Vec::new();
        let mut visited = BTreeSet::new();
        for catalog in chain {
            self.oasis(iri, catalog, &mut visited, &mut out);
        }
        out
    }

    /// One catalog after OASIS XML Catalogs 1.1, section 7.2.2: the first `uri` entry, then the `rewriteURI` with
    /// the longest matching start, then the `nextCatalog`s in order.
    fn oasis(
        &mut self,
        iri: &str,
        path: &Utf8Path,
        visited: &mut BTreeSet<Utf8PathBuf>,
        out: &mut Vec<Candidate>,
    ) {
        if !visited.insert(path.to_owned()) {
            return;
        }
        let Some(file) = self.load(path) else {
            return;
        };
        let Ok(catalog) = &file.catalog else {
            return;
        };
        let path = file.path.clone();
        let entries = catalog.entries.clone();
        let candidate = |target: String, line: usize| Candidate {
            target,
            catalog: path.clone(),
            line,
        };
        if let Some(entry) = entries
            .iter()
            .find(|e| matches!(&e.kind, CatalogEntryKind::Uri { name, .. } if name == iri))
            && let CatalogEntryKind::Uri { uri, .. } = &entry.kind
        {
            out.push(candidate(uri.clone(), entry.line));
        }
        let rewrite = entries
            .iter()
            .filter_map(|e| match &e.kind {
                CatalogEntryKind::RewriteUri { start, prefix }
                    if iri.starts_with(start.as_str()) =>
                {
                    Some((start.len(), prefix, e.line))
                }
                _ => None,
            })
            .max_by_key(|(len, _, _)| *len);
        if let Some((len, prefix, line)) = rewrite {
            out.push(candidate(format!("{prefix}{}", &iri[len..]), line));
        }
        for entry in &entries {
            if let CatalogEntryKind::NextCatalog { catalog } = &entry.kind
                && let Some(next) = file_path(catalog)
                && let Ok(next) = absolute(&next)
            {
                self.oasis(iri, &next, visited, out);
            }
        }
    }

    /// The catalogs read, by path.
    pub(crate) fn files(&self) -> impl Iterator<Item = &CatalogFile> {
        self.files.values().flatten()
    }

    /// Problems in loaded catalog entries: parse errors, missing targets and folders, and
    /// `uri` entries shadowed by the same mapping in a catalog consulted before, from the project's root catalog
    /// on.
    pub(crate) fn check(&self, root: &Utf8Path) -> Vec<Problem> {
        let mut problems = Vec::new();
        for file in self.files() {
            let catalog = match &file.catalog {
                Ok(catalog) => catalog,
                Err(err) => {
                    problems.push(Problem {
                        kind: ProblemKind::CatalogUnreadable {
                            message: err.message.clone(),
                        },
                        file: file.path.clone(),
                        line: Some(err.line),
                        column: None,
                        range: None,
                    });
                    continue;
                }
            };
            for entry in &catalog.entries {
                let kind = match &entry.kind {
                    CatalogEntryKind::Uri { name, uri } => file_path(uri)
                        .filter(|p| !p.exists())
                        .map(|target| ProblemKind::CatalogTargetMissing {
                            name: Some(name.clone()),
                            target,
                        }),
                    CatalogEntryKind::NextCatalog { catalog } => file_path(catalog)
                        .filter(|p| !p.is_file())
                        .map(|target| ProblemKind::CatalogTargetMissing { name: None, target }),
                    CatalogEntryKind::RewriteUri { start, prefix } => file_path(prefix)
                        .filter(|p| !p.is_dir())
                        .map(|folder| ProblemKind::CatalogRewriteTargetMissing {
                            start: start.clone(),
                            folder,
                        }),
                };
                if let Some(kind) = kind {
                    problems.push(Problem {
                        kind,
                        file: file.path.clone(),
                        line: Some(entry.line),
                        column: None,
                        range: Some(entry.target.clone()),
                    });
                }
            }
        }
        // Shadowed entries, in the order the root catalog consults its catalogs.
        let mut seen: HashMap<String, (String, Utf8PathBuf, usize)> = HashMap::new();
        let mut visited = BTreeSet::new();
        self.shadowed(
            &root.join(CATALOG_FILE),
            &mut seen,
            &mut visited,
            &mut problems,
        );
        // Check every loaded catalog, including subfolder catalogs not linked by nextCatalog.
        // Resolution itself remains nearest-first and first-entry-first.
        let mut mappings: BTreeMap<&str, Vec<(&CatalogFile, &syntax::CatalogEntry, &str)>> =
            BTreeMap::new();
        for file in self.files() {
            let Ok(catalog) = &file.catalog else { continue };
            for entry in &catalog.entries {
                let CatalogEntryKind::Uri { name, uri } = &entry.kind else {
                    continue;
                };
                let previous = mappings.entry(name).or_default();
                let mut repeated = false;
                for (other, other_entry, target) in previous.iter() {
                    if *target == uri {
                        // The same mapping again in this catalog: said once, against the first entry.
                        if other.path == file.path && !repeated {
                            repeated = true;
                            problems.push(Problem {
                                kind: ProblemKind::CatalogRepeated {
                                    iri: name.clone(),
                                    other_line: other_entry.line,
                                    other_range: other_entry.target.clone(),
                                },
                                file: file.path.clone(),
                                line: Some(entry.line),
                                column: None,
                                range: Some(entry.target.clone()),
                            });
                        }
                        continue;
                    }
                    let kind = if other.path == file.path {
                        ProblemKind::CatalogDuplicate {
                            other_range: other_entry.target.clone(),
                            targets: [uri.clone(), (*target).to_owned()],
                            iri: name.clone(),
                            other_line: other_entry.line,
                        }
                    } else {
                        ProblemKind::CatalogConflict {
                            other_range: other_entry.target.clone(),
                            targets: [uri.clone(), (*target).to_owned()],
                            iri: name.clone(),
                            other: other.path.clone(),
                            other_line: other_entry.line,
                        }
                    };
                    problems.push(Problem {
                        kind,
                        file: file.path.clone(),
                        line: Some(entry.line),
                        column: None,
                        range: Some(entry.target.clone()),
                    });
                }
                previous.push((file, entry, uri));
            }
        }
        problems
    }

    fn shadowed(
        &self,
        path: &Utf8Path,
        seen: &mut HashMap<String, (String, Utf8PathBuf, usize)>,
        visited: &mut BTreeSet<Utf8PathBuf>,
        problems: &mut Vec<Problem>,
    ) {
        let Ok(path) = absolute(path) else {
            return;
        };
        if !visited.insert(path.clone()) {
            return;
        }
        let Some(Some(file)) = self.files.get(&path) else {
            return;
        };
        let Ok(catalog) = &file.catalog else {
            return;
        };
        for entry in &catalog.entries {
            match &entry.kind {
                CatalogEntryKind::Uri { name, uri } => {
                    match seen.get(name) {
                        // Different targets and duplicates within a catalog are checked separately.
                        Some((target, by, by_line)) if target == uri && by != &path => {
                            problems.push(Problem {
                                kind: ProblemKind::CatalogShadowed {
                                    iri: name.clone(),
                                    by: by.clone(),
                                    by_line: *by_line,
                                },
                                file: path.clone(),
                                line: Some(entry.line),
                                column: None,
                                range: Some(entry.target.clone()),
                            });
                        }
                        Some(_) => {}
                        None => {
                            seen.insert(name.clone(), (uri.clone(), path.clone(), entry.line));
                        }
                    }
                }
                CatalogEntryKind::NextCatalog { catalog } => {
                    if let Some(next) = file_path(catalog) {
                        self.shadowed(&next, seen, visited, problems);
                    }
                }
                CatalogEntryKind::RewriteUri { .. } => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder {
        _dir: tempfile::TempDir,
        root: Utf8PathBuf,
    }

    impl Folder {
        fn new() -> Folder {
            let dir = tempfile::tempdir().expect("temp dir");
            let root = Utf8PathBuf::from_path_buf(dir.path().to_owned()).expect("UTF-8");
            let root = absolute(&root).expect("absolute");
            Folder { _dir: dir, root }
        }

        fn write(&self, path: &str, text: &str) -> Utf8PathBuf {
            let path = self.root.join(path);
            fs::create_dir_all(path.parent().expect("parent")).expect("folder");
            fs::write(&path, text).expect("writes");
            path
        }
    }

    fn catalog(entries: &str) -> String {
        format!(
            "<?xml version=\"1.0\"?>\n<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n{entries}</catalog>\n"
        )
    }

    fn targets(candidates: &[Candidate]) -> Vec<(String, usize)> {
        candidates
            .iter()
            .map(|c| (c.target.clone(), c.line))
            .collect()
    }

    #[test]
    fn catalog_resolution_order() {
        let f = Folder::new();
        f.write(
            CATALOG_FILE,
            &catalog(
                "  <nextCatalog catalog=\"sub/catalog-v001.xml\"/>\n  \
                 <rewriteURI uriStartString=\"http://e/\" rewritePrefix=\"short/\"/>\n  \
                 <rewriteURI uriStartString=\"http://e/a/\" rewritePrefix=\"long/\"/>\n  \
                 <uri name=\"http://e/a/x\" uri=\"x.ttl\"/>\n",
            ),
        );
        f.write(
            "sub/catalog-v001.xml",
            &catalog("  <uri name=\"http://e/a/x\" uri=\"x2.ttl\"/>\n"),
        );
        let mut catalogs = Catalogs::default();
        let chain = catalogs.chain(&f.root, &f.root);
        let found = catalogs.candidates("http://e/a/x", &chain);
        let iri = |p: &str| file_iri(&f.root.join(p));
        assert_eq!(
            targets(&found),
            vec![
                (iri("x.ttl"), 6),
                (iri("long/x"), 5),
                (iri("sub/x2.ttl"), 3),
            ]
        );
    }

    #[test]
    fn nearest_catalog_first() {
        let f = Folder::new();
        f.write(
            CATALOG_FILE,
            &catalog("  <uri name=\"http://e/o\" uri=\"root.ttl\"/>\n"),
        );
        f.write(
            "ontologies/catalog-v001.xml",
            &catalog("  <uri name=\"http://e/o\" uri=\"near.ttl\"/>\n"),
        );
        let mut catalogs = Catalogs::default();
        let chain = catalogs.chain(&f.root.join("ontologies"), &f.root);
        assert_eq!(chain.len(), 2);
        let found = catalogs.candidates("http://e/o", &chain);
        assert_eq!(
            targets(&found),
            vec![
                (file_iri(&f.root.join("ontologies/near.ttl")), 3),
                (file_iri(&f.root.join("root.ttl")), 3),
            ]
        );
    }

    #[test]
    fn catalog_cycle_ends() {
        let f = Folder::new();
        f.write(
            CATALOG_FILE,
            &catalog("  <nextCatalog catalog=\"b.xml\"/>\n"),
        );
        f.write(
            "b.xml",
            &catalog("  <nextCatalog catalog=\"catalog-v001.xml\"/>\n"),
        );
        let mut catalogs = Catalogs::default();
        let chain = catalogs.chain(&f.root, &f.root);
        assert!(catalogs.candidates("http://e/o", &chain).is_empty());
    }

    #[test]
    fn entry_problems() {
        let f = Folder::new();
        f.write("present.ttl", "");
        f.write(
            CATALOG_FILE,
            &catalog(
                "  <uri name=\"http://e/a\" uri=\"present.ttl\"/>\n  \
                 <uri name=\"http://e/b\" uri=\"missing.ttl\"/>\n  \
                 <rewriteURI uriStartString=\"http://e/r/\" rewritePrefix=\"nofolder/\"/>\n  \
                 <nextCatalog catalog=\"sub/catalog-v001.xml\"/>\n  \
                 <nextCatalog catalog=\"nowhere.xml\"/>\n",
            ),
        );
        f.write(
            "sub/catalog-v001.xml",
            &catalog(
                "  <uri name=\"http://e/a\" uri=\"../present.ttl\"/>\n  \
                 <uri name=\"http://e/c\" uri=\"../present.ttl\"/>\n",
            ),
        );
        let mut catalogs = Catalogs::default();
        catalogs.load(&f.root.join(CATALOG_FILE));
        let problems = catalogs.check(&f.root);
        let summary: Vec<(String, Option<usize>, String)> = problems
            .iter()
            .map(|p| {
                let kind = match &p.kind {
                    ProblemKind::CatalogTargetMissing { name, .. } => {
                        format!("target-missing {name:?}")
                    }
                    ProblemKind::CatalogRewriteTargetMissing { start, .. } => {
                        format!("rewrite-target-missing {start}")
                    }
                    ProblemKind::CatalogShadowed { iri, by_line, .. } => {
                        format!("shadowed {iri} by line {by_line}")
                    }
                    other => format!("{other:?}"),
                };
                let file = p
                    .file
                    .strip_prefix(&f.root)
                    .expect("in root")
                    .as_str()
                    .replace('\\', "/");
                (file, p.line, kind)
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "catalog-v001.xml".to_owned(),
                    Some(4),
                    "target-missing Some(\"http://e/b\")".to_owned()
                ),
                (
                    "catalog-v001.xml".to_owned(),
                    Some(5),
                    "rewrite-target-missing http://e/r/".to_owned()
                ),
                (
                    "catalog-v001.xml".to_owned(),
                    Some(7),
                    "target-missing None".to_owned()
                ),
                (
                    "sub/catalog-v001.xml".to_owned(),
                    Some(3),
                    "shadowed http://e/a by line 3".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn unreadable_catalog_is_a_problem() {
        let f = Folder::new();
        f.write(
            CATALOG_FILE,
            "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<uri\n",
        );
        let mut catalogs = Catalogs::default();
        catalogs.load(&f.root.join(CATALOG_FILE));
        let problems = catalogs.check(&f.root);
        assert_eq!(problems.len(), 1);
        assert!(matches!(
            problems[0].kind,
            ProblemKind::CatalogUnreadable { .. }
        ));
    }
}
