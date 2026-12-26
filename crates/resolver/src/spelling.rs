//! Names that differ in letter case alone. A volume that ignores case finds a file by any of them, so a file renamed that
//! way, or below a folder renamed that way, still answers to its old name; its folders say which one it has. Where case
//! counts, a file only answers to its own name.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;

use camino::{Utf8Path, Utf8PathBuf};

/// What a volume says about its files.
pub(crate) trait Volume {
    /// Whether something answers to `path`.
    fn answers(&self, path: &Utf8Path) -> bool;
    /// The names in `folder` as they are spelt; `None` if it cannot be listed.
    fn names(&self, folder: &Utf8Path) -> Option<Vec<String>>;
}

/// The files there are.
pub(crate) struct Disk;

impl Volume for Disk {
    fn answers(&self, path: &Utf8Path) -> bool {
        path.exists()
    }

    fn names(&self, folder: &Utf8Path) -> Option<Vec<String>> {
        let entries = fs::read_dir(folder).ok()?.flatten();
        Some(
            entries
                .filter_map(|entry| entry.file_name().into_string().ok())
                .collect(),
        )
    }
}

/// The names in a folder.
#[derive(Default)]
struct Listed {
    spelt: HashSet<String>,
    /// Each by its lower case; `None` for several alike.
    lower: HashMap<String, Option<String>>,
}

/// How the files below a folder are spelt, each folder listed at most once.
pub(crate) struct Spelling<'a, V> {
    root: &'a Utf8Path,
    volume: V,
    folders: HashMap<Utf8PathBuf, Listed>,
}

impl<'a, V: Volume> Spelling<'a, V> {
    pub(crate) fn new(root: &'a Utf8Path, volume: V) -> Self {
        Spelling {
            root,
            volume,
            folders: HashMap::new(),
        }
    }

    /// The path of what answers to `path` below the root, as its folders spell it; a name they do not list stays as
    /// given. `None` if nothing answers or it is not below the root.
    fn real(&mut self, path: &Utf8Path) -> Option<Utf8PathBuf> {
        let rest = path.strip_prefix(self.root).ok()?;
        if !self.volume.answers(path) {
            return None;
        }
        let mut real = self.root.to_owned();
        for name in rest.components().map(|name| name.as_str()) {
            let listed = match self.folders.get(&real) {
                Some(listed) => listed,
                None => {
                    let listed = Listed::of(self.volume.names(&real).unwrap_or_default());
                    self.folders.entry(real.clone()).or_insert(listed)
                }
            };
            let name = listed.spelling(name).to_owned();
            real.push(name);
        }
        Some(real)
    }

    /// The names among `paths` that a file answers to although it is spelt otherwise, each with its own path. Only names
    /// that differ from another of `paths` in case alone are looked at.
    pub(crate) fn aliases<'p>(
        &mut self,
        paths: impl Iterator<Item = &'p Utf8Path>,
    ) -> BTreeMap<Utf8PathBuf, Utf8PathBuf> {
        let mut alike: HashMap<Utf8PathBuf, BTreeSet<&Utf8Path>> = HashMap::new();
        for path in paths.filter(|path| path.starts_with(self.root)) {
            let names = alike.entry(lower(path)).or_default();
            names.insert(path);
        }
        let mut out = BTreeMap::new();
        for path in alike.values().filter(|names| names.len() > 1).flatten() {
            if let Some(real) = self.real(path).filter(|real| real.as_path() != *path) {
                out.insert((*path).to_owned(), real);
            }
        }
        out
    }

    /// Those of `files` that lie at or under a path of `changed` that names them in another case. One that is there has to
    /// lie there by its own name too; of one that is gone, no name is left to compare.
    pub(crate) fn concerned<'p>(
        &mut self,
        files: impl Iterator<Item = &'p Utf8Path>,
        changed: &BTreeSet<Utf8PathBuf>,
    ) -> BTreeSet<Utf8PathBuf> {
        let root = self.root;
        let mut by_lower: HashMap<Utf8PathBuf, Vec<&Utf8Path>> = HashMap::new();
        for path in changed.iter().filter(|path| path.starts_with(root)) {
            by_lower.entry(lower(path)).or_default().push(path);
        }
        let mut out = BTreeSet::new();
        for file in files.filter(|file| file.starts_with(root) && !covers(changed, file)) {
            let mut above = lower(file);
            loop {
                for path in by_lower.get(&above).into_iter().flatten() {
                    let concerned = match self.real(file) {
                        None => true,
                        Some(real) => self.real(path).is_some_and(|at| real.starts_with(at)),
                    };
                    if concerned {
                        out.insert(file.to_owned());
                    }
                }
                if !above.pop() {
                    break;
                }
            }
        }
        out
    }
}

impl Listed {
    fn of(names: Vec<String>) -> Listed {
        let mut listed = Listed::default();
        for name in names {
            listed
                .lower
                .entry(name.to_lowercase())
                .and_modify(|one| *one = None)
                .or_insert_with(|| Some(name.clone()));
            listed.spelt.insert(name);
        }
        listed
    }

    /// How the name that answers to `name` is spelt; as given if it cannot be told.
    fn spelling<'n>(&'n self, name: &'n str) -> &'n str {
        if self.spelt.contains(name) {
            return name;
        }
        match self.lower.get(&name.to_lowercase()) {
            Some(Some(spelt)) => spelt,
            _ => name,
        }
    }
}

/// The key of the paths that differ from `path` in case alone.
fn lower(path: &Utf8Path) -> Utf8PathBuf {
    path.as_str().to_lowercase().into()
}

/// Whether `path` is one of `changed` or lies under one.
pub fn covers(changed: &BTreeSet<Utf8PathBuf>, path: &Utf8Path) -> bool {
    path.ancestors().any(|above| changed.contains(above))
}

/// Those of `files` below `root` that a change of the files or folders `changed` concerns although these name them in
/// another letter case: on a volume that ignores case, a change is reported under the name a file has now, or had when it
/// was deleted, which may not be the one it was loaded by.
pub fn also_concerned<'a>(
    root: &Utf8Path,
    files: impl IntoIterator<Item = &'a Utf8Path>,
    changed: &BTreeSet<Utf8PathBuf>,
) -> BTreeSet<Utf8PathBuf> {
    Spelling::new(root, Disk).concerned(files.into_iter(), changed)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// The files `files` on a volume that ignores case or not; it notes the folders listed.
    struct Fake<'a> {
        files: &'a [&'a str],
        ignores_case: bool,
        listed: &'a RefCell<Vec<Utf8PathBuf>>,
    }

    impl Fake<'_> {
        fn same(&self, a: &Utf8Path, b: &Utf8Path) -> bool {
            a == b || self.ignores_case && lower(a) == lower(b)
        }
    }

    impl Volume for Fake<'_> {
        fn answers(&self, path: &Utf8Path) -> bool {
            let mut files = self.files.iter().map(Utf8Path::new);
            files.any(|file| file.ancestors().any(|at| self.same(at, path)))
        }

        fn names(&self, folder: &Utf8Path) -> Option<Vec<String>> {
            self.listed.borrow_mut().push(folder.to_owned());
            let below = |file: &&str| {
                let chain: Vec<&Utf8Path> = Utf8Path::new(file).ancestors().collect();
                let at = chain.iter().position(|at| self.same(at, folder))?;
                Some(chain[at.checked_sub(1)?].file_name()?.to_owned())
            };
            let names: BTreeSet<String> = self.files.iter().filter_map(below).collect();
            Some(names.into_iter().collect())
        }
    }

    fn set(paths: &[&str]) -> BTreeSet<Utf8PathBuf> {
        paths.iter().map(Utf8PathBuf::from).collect()
    }

    fn paths<'a>(paths: &'a [&'a str]) -> impl Iterator<Item = &'a Utf8Path> {
        paths.iter().map(Utf8Path::new)
    }

    #[test]
    fn a_name_in_another_case_is_the_same_file_only_where_it_still_answers() {
        let listed = RefCell::default();
        let on = |files, ignores_case| {
            let volume = Fake {
                files,
                ignores_case,
                listed: &listed,
            };
            Spelling::new(Utf8Path::new("/p"), volume)
        };
        // `a.ttl` was renamed to `A.ttl`.
        let names = ["/p/a.ttl", "/p/A.ttl"];
        let alias = BTreeMap::from([("/p/a.ttl".into(), "/p/A.ttl".into())]);
        assert_eq!(on(&["/p/A.ttl"], true).aliases(paths(&names)), alias);
        assert!(on(&["/p/A.ttl"], false).aliases(paths(&names)).is_empty());
        assert!(on(&names, false).aliases(paths(&names)).is_empty());
        let changed = set(&["/p/A.ttl"]);
        let old = ["/p/a.ttl"];
        assert_eq!(
            on(&["/p/A.ttl"], true).concerned(paths(&old), &changed),
            set(&old)
        );
        assert!(
            on(&names, false)
                .concerned(paths(&old), &changed)
                .is_empty()
        );
    }

    #[test]
    fn a_file_that_is_gone_is_concerned_by_its_name_in_any_case() {
        let listed = RefCell::default();
        for ignores_case in [true, false] {
            let volume = Fake {
                files: &["/p/c.ttl", "/p/subs/a.ttl"],
                ignores_case,
                listed: &listed,
            };
            let mut spelling = Spelling::new(Utf8Path::new("/p"), volume);
            let files = [
                "/p/a.ttl",
                "/p/sub/b.ttl",
                "/p/c.ttl",
                "/p/subs/a.ttl",
                "/p/d.ttl",
            ];
            let found = spelling.concerned(paths(&files), &set(&["/p/A.ttl", "/p/Sub"]));
            assert_eq!(found, set(&["/p/a.ttl", "/p/sub/b.ttl"]), "{ignores_case}");
        }
    }

    #[test]
    fn a_folder_in_another_case_concerns_what_is_in_it() {
        let listed = RefCell::default();
        let volume = Fake {
            files: &["/p/Sub/a.ttl", "/p/Sub/b.ttl", "/p/subs/a.ttl", "/p/c.ttl"],
            ignores_case: true,
            listed: &listed,
        };
        let mut spelling = Spelling::new(Utf8Path::new("/p"), volume);
        let files = ["/p/sub/a.ttl", "/p/sub/b.ttl", "/p/subs/a.ttl", "/p/c.ttl"];
        let found = spelling.concerned(paths(&files), &set(&["/p/Sub"]));
        assert_eq!(found, set(&["/p/sub/a.ttl", "/p/sub/b.ttl"]));
        // Named exactly, it needs no other name.
        assert!(spelling.concerned(paths(&files), &set(&["/p"])).is_empty());
    }

    #[test]
    fn a_folder_is_listed_once_for_all_its_files() {
        let new: Vec<String> = (0..50).map(|n| format!("/p/Sub/{n}.ttl")).collect();
        let old: Vec<String> = (0..50).map(|n| format!("/p/sub/{n}.ttl")).collect();
        let files: Vec<&str> = new.iter().map(String::as_str).collect();
        let listed = RefCell::default();
        let volume = Fake {
            files: &files,
            ignores_case: true,
            listed: &listed,
        };
        let mut spelling = Spelling::new(Utf8Path::new("/p"), volume);
        let names = || new.iter().chain(&old).map(Utf8Path::new);
        assert_eq!(spelling.aliases(names()).len(), 50);
        spelling.concerned(names(), &set(&["/p/Sub"]));
        assert_eq!(*listed.borrow(), ["/p", "/p/Sub"]);
    }
}
