//! File paths as IRIs and project membership by name.

use std::io;

use camino::{Utf8Component, Utf8Path, Utf8PathBuf};

/// The name of the catalog file in a folder, as Protégé writes it.
pub const CATALOG_FILE: &str = "catalog-v001.xml";

/// Folders omitted by project traversal; `.noesis` holds project settings.
pub const SKIPPED_FOLDERS: [&str; 3] = [".git", "target", ".noesis"];

/// The `file:` IRI of the absolute path `path`.
pub fn file_iri(path: &Utf8Path) -> String {
    syntax::file_iri(path.as_str())
}

/// The path of a `file:` IRI (local host only); `None` for other IRIs.
pub fn file_path(iri: &str) -> Option<Utf8PathBuf> {
    syntax::file_path(iri).map(Utf8PathBuf::from)
}

/// `path` as an absolute path without `.` and `..`, without touching the file system beyond the current folder:
/// the lexical key under which a file is loaded once. Links and case aliases are not resolved.
pub fn absolute(path: &Utf8Path) -> io::Result<Utf8PathBuf> {
    let absolute = std::path::absolute(path)?;
    let absolute = Utf8PathBuf::from_path_buf(absolute)
        .map_err(|p| io::Error::other(format!("the path {} is not UTF-8", p.display())))?;
    let mut out = Utf8PathBuf::new();
    for component in absolute.components() {
        match component {
            Utf8Component::CurDir => {}
            Utf8Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_str()),
        }
    }
    Ok(out)
}

/// Whether `path` below `root` is a file of the project by name (default pattern): an ontology file or a
/// catalog, not in a skipped folder. Whether it exists is not checked. A path outside `root` is none.
pub fn is_project_path(root: &Utf8Path, path: &Utf8Path) -> bool {
    let Ok(rel) = path.strip_prefix(root) else {
        return false;
    };
    let skipped = rel.parent().is_some_and(|folder| {
        folder
            .components()
            .any(|c| SKIPPED_FOLDERS.contains(&c.as_str()))
    });
    !skipped && (is_catalog(path) || is_ontology(path))
}

/// Whether `path` below `root` is listed in the file tree of the project: not in a skipped folder and not
/// a skipped folder itself. A path outside `root` is not.
pub fn is_listed(root: &Utf8Path, path: &Utf8Path) -> bool {
    path.strip_prefix(root).is_ok_and(|rel| {
        !rel.components()
            .any(|c| SKIPPED_FOLDERS.contains(&c.as_str()))
    })
}

/// What a file of the project is by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileKind {
    /// An ontology file: an extension of a format Noesis reads ([`model::Format::from_extension`]).
    Ontology,
    /// A catalog ([`CATALOG_FILE`]).
    Catalog,
    /// Any other file.
    Other,
}

/// What the file `path` is by name; whether it exists is not checked.
pub fn file_kind(path: &Utf8Path) -> FileKind {
    if is_catalog(path) {
        FileKind::Catalog
    } else if is_ontology(path) {
        FileKind::Ontology
    } else {
        FileKind::Other
    }
}

/// Whether `path` names a catalog file.
pub fn is_catalog(path: &Utf8Path) -> bool {
    path.file_name() == Some(CATALOG_FILE)
}

fn is_ontology(path: &Utf8Path) -> bool {
    path.extension()
        .and_then(model::Format::from_extension)
        .is_some()
}

/// The ontology files and the catalog files below `root`, not in the folder `aside` (the web cache), each sorted by
/// path; none if `root` itself lies in `aside`.
pub fn project_files(
    root: &Utf8Path,
    aside: &Utf8Path,
) -> io::Result<(Vec<Utf8PathBuf>, Vec<Utf8PathBuf>)> {
    let mut ontologies = Vec::new();
    let mut catalogs = Vec::new();
    if !root.starts_with(aside) {
        walk(root, aside, &mut ontologies, &mut catalogs)?;
    }
    ontologies.sort();
    catalogs.sort();
    Ok((ontologies, catalogs))
}

fn walk(
    folder: &Utf8Path,
    aside: &Utf8Path,
    ontologies: &mut Vec<Utf8PathBuf>,
    catalogs: &mut Vec<Utf8PathBuf>,
) -> io::Result<()> {
    for entry in folder.read_dir_utf8()? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if !SKIPPED_FOLDERS.contains(&entry.file_name()) && path != aside {
                walk(path, aside, ontologies, catalogs)?;
            }
        } else if is_catalog(path) {
            catalogs.push(path.to_owned());
        } else if is_ontology(path) {
            ontologies.push(path.to_owned());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_iri_round_trip() {
        let path = if cfg!(windows) {
            Utf8PathBuf::from(r"C:\Git Repositories\p\a#b.ttl")
        } else {
            Utf8PathBuf::from("/Git Repositories/p/a#b.ttl")
        };
        let iri = file_iri(&path);
        assert!(iri.starts_with("file:///"), "{iri}");
        assert!(iri.ends_with("/Git%20Repositories/p/a%23b.ttl"), "{iri}");
        assert_eq!(file_path(&iri), Some(path));
    }

    #[test]
    fn only_file_iris_have_paths() {
        assert_eq!(file_path("http://e/x"), None);
        assert_eq!(file_path("file://host/x"), None);
        assert_eq!(file_path("file:///a/%zz"), None);
    }

    #[test]
    fn project_paths_by_name() {
        let root = Utf8Path::new("/p");
        assert!(is_project_path(root, Utf8Path::new("/p/a.ttl")));
        assert!(is_project_path(root, Utf8Path::new("/p/sub/b.OWL")));
        assert!(is_project_path(root, Utf8Path::new("/p/catalog-v001.xml")));
        assert!(!is_project_path(root, Utf8Path::new("/p/notes.txt")));
        assert!(!is_project_path(root, Utf8Path::new("/p/.git/a.ttl")));
        assert!(!is_project_path(root, Utf8Path::new("/p/sub/target/a.ttl")));
        assert!(!is_project_path(root, Utf8Path::new("/q/a.ttl")));
    }

    #[test]
    fn every_readable_extension_is_a_project_file() {
        let root = Utf8Path::new("/p");
        for ext in model::Format::extensions() {
            assert!(
                is_project_path(root, &Utf8PathBuf::from(format!("/p/a.{ext}"))),
                "{ext}"
            );
        }
        assert!(is_project_path(root, Utf8Path::new("/p/a.nt")));
    }

    #[test]
    fn absolute_removes_dots() {
        let cwd = absolute(Utf8Path::new(".")).expect("current folder");
        assert_eq!(
            absolute(Utf8Path::new("a/../b/./c")).expect("absolute"),
            cwd.join("b").join("c")
        );
    }
}
