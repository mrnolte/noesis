//! Quick fixes involving project files, using the shared atomic, undoable file steps.

use camino::{Utf8Path, Utf8PathBuf};
use model::Snapshot;
use syntax::{CatalogEdit, CatalogEntryKind};

use super::{InputKind, rules};
use crate::fileops::{Change, FileStep, Node};
use crate::message::{Arg, Message, msg};
use crate::project::ProjectState;
use crate::{ApiError, Diagnostic, QuickFix, QuickFixKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Operation {
    Exclude {
        root: Utf8PathBuf,
        path: Utf8PathBuf,
    },
    /// Removes the language targets of `file` from the settings of the project in `root`.
    RemoveTarget {
        root: Utf8PathBuf,
        file: settings::FileKey,
    },
    Catalog {
        file: Utf8PathBuf,
        edit: CatalogEdit,
    },
    Folder(Utf8PathBuf),
    Map {
        iri: String,
        catalog: Utf8PathBuf,
    },
    /// Copies what the web cache holds for `address` into the project.
    LocalCopy {
        iri: String,
        /// The address after redirects.
        address: String,
        /// A file of the cache.
        cached: Utf8PathBuf,
        catalog: Utf8PathBuf,
    },
    MapKnown {
        iri: String,
        target: Utf8PathBuf,
        catalog: Utf8PathBuf,
    },
}

pub(crate) struct Choice {
    pub(crate) fix: QuickFix,
    pub(crate) operation: Operation,
}

fn change(title: Message, operation: Operation) -> Choice {
    Choice {
        fix: QuickFix::new(title, QuickFixKind::Change { components: 0 }),
        operation,
    }
}

impl Choice {
    /// This choice as the one about `what` among those of the same words ([`QuickFix::about`]).
    fn about(mut self, what: &dyn std::fmt::Debug) -> Choice {
        self.fix = self.fix.about(what);
        self
    }
}

/// File fixes offered for the latest diagnostic, without reading or writing the content of any file.
pub(crate) fn choices(state: &ProjectState, snapshot: &Snapshot, d: &Diagnostic) -> Vec<Choice> {
    let mut out = Vec::new();
    match d.rule {
        rules::CATALOG_TARGET_MISSING
        | rules::CATALOG_SHADOWED
        | rules::CATALOG_REWRITE_TARGET_MISSING
        | rules::PROJECT_CATALOG_DUPLICATE
        | rules::PROJECT_CATALOG_CONFLICT
        | rules::PROJECT_CATALOG_REPEATED => {
            if d.rule == rules::CATALOG_REWRITE_TARGET_MISSING
                && let Some(location) = d.location()
                && let Some(text) = state.catalogs.get(&*location.file)
                && let Ok(catalog) = syntax::read_catalog(text, &resolver::file_iri(&location.file))
                && let Some(entry) = catalog
                    .entries
                    .iter()
                    .find(|e| Some(e.line) == location.line)
                && let CatalogEntryKind::RewriteUri { prefix, .. } = &entry.kind
                && let Some(folder) = resolver::file_path(prefix)
            {
                out.push(change(msg!("fix-create-folder"), Operation::Folder(folder)));
            }
            // A repeated entry: only the repetition goes, the first entry stays.
            let only = if d.rule == rules::PROJECT_CATALOG_REPEATED {
                1
            } else {
                usize::MAX
            };
            let mut seen: Vec<(&Utf8Path, &str)> = Vec::new();
            for location in d.locations.iter().take(only) {
                if let Some(catalog) = state.catalogs.get(&*location.file)
                    && let Some(line) = location.line
                    && let Some(range) = &location.range
                {
                    // The entry by its text, as edits before it move its line; the same text twice by its order.
                    let entry = catalog.get(range.clone()).unwrap_or_default();
                    let entry = (&*location.file, entry);
                    let before = seen.iter().filter(|other| **other == entry).count();
                    seen.push(entry);
                    let choice = change(
                        msg!(
                            "fix-remove-catalog-entry",
                            file = text(state.shown(&location.file).text().to_owned()),
                            line = text(line.to_string())
                        ),
                        Operation::Catalog {
                            file: location.file.to_path_buf(),
                            edit: CatalogEdit::Remove(range.start),
                        },
                    );
                    out.push(choice.about(&(entry, before)));
                }
            }
        }
        rules::PROJECT_CATALOG_IRI_MISMATCH => {
            if let Some(location) = d.location()
                && let Some(doc) = d
                    .locations
                    .iter()
                    .find_map(|l| l.doc)
                    .and_then(|id| snapshot.document(id))
                && let Some(iri) = doc
                    .store()
                    .ontology_ids()
                    .find_map(|(_, id)| id.iri.as_ref())
                && let Some(range) = &location.range
            {
                out.push(change(
                    msg!("fix-correct-catalog-mapping"),
                    Operation::Catalog {
                        file: location.file.to_path_buf(),
                        edit: CatalogEdit::Rename {
                            offset: range.start,
                            iri: iri.to_string(),
                        },
                    },
                ));
            }
        }
        rules::IMPORT_UNRESOLVED => {
            if let Some(location) = d.location()
                && let Some(id) = location.axiom
                && let Some(iri) = snapshot
                    .component(id)
                    .and_then(|c| model::annotation::imported(&c.component))
                && let Some(catalog) =
                    mapping_catalog(state, state.imports.import(&location.file, &iri))
            {
                out.push(Choice {
                    fix: QuickFix::new(
                        msg!("fix-map-to-local-file"),
                        QuickFixKind::Input {
                            input: InputKind::FilePath,
                            initial: String::new(),
                            prompt: msg!("prompt-local-file"),
                        },
                    ),
                    operation: Operation::Map { iri, catalog },
                });
            }
        }
        rules::CATALOG_NO_LOCAL_COPY => {
            for import in state.imports.iter() {
                if let resolver::Resolution::Web { file, source, .. } = &import.resolution
                    && matches!(d.message.args.get("import"), Some(Arg::Ontology(iri)) if **iri == *import.iri)
                    // Catalogs may send the same IRI elsewhere for other importers.
                    && matches!(d.message.args.get("importers"), Some(Arg::List(files))
                        if files.contains(&Arg::file(import.from.clone())))
                {
                    if let Some(catalog) = mapping_catalog(state, Some(import)) {
                        out.push(change(
                            msg!("fix-create-local-copy"),
                            Operation::LocalCopy {
                                iri: import.iri.clone(),
                                address: source.iri.clone(),
                                cached: file.clone(),
                                catalog,
                            },
                        ));
                    }
                    break;
                }
            }
        }
        rules::PROJECT_DUPLICATE_ONTOLOGY_IRI => {
            for doc in d
                .locations
                .iter()
                .filter_map(|l| l.doc)
                .filter_map(|id| snapshot.document(id))
            {
                if let Some(iri) = doc
                    .store()
                    .ontology_ids()
                    .find_map(|(_, id)| id.iri.as_ref())
                {
                    out.push(
                        change(
                            msg!(
                                "fix-resolve-imports-from",
                                file = text(state.shown(doc.path()).text().to_owned())
                            ),
                            Operation::MapKnown {
                                iri: iri.to_string(),
                                target: doc.path().to_owned(),
                                catalog: state.root.join(resolver::CATALOG_FILE),
                            },
                        )
                        .about(&doc.path()),
                    );
                }
                if let Some(root) = state.settings_root() {
                    out.push(
                        change(
                            msg!(
                                "fix-exclude-named",
                                file = text(state.shown(doc.path()).text().to_owned())
                            ),
                            Operation::Exclude {
                                root: root.to_owned(),
                                path: doc.path().to_owned(),
                            },
                        )
                        .about(&doc.path()),
                    );
                }
            }
        }
        rules::PROJECT_UNREADABLE => {
            if let Some(location) = d.location()
                && let Some(root) = state.settings_root()
            {
                out.push(change(
                    msg!("fix-exclude"),
                    Operation::Exclude {
                        root: root.to_owned(),
                        path: location.file.to_path_buf(),
                    },
                ));
            }
        }
        _ => {}
    }
    out
}

/// The catalog in which a mapping of `import` (`None`: one not resolved yet) takes effect: the project's, or the one
/// asked first for an import that a catalog sends to the web. `None` if that one is not in the project.
pub(crate) fn mapping_catalog(
    state: &ProjectState,
    import: Option<&resolver::Import>,
) -> Option<Utf8PathBuf> {
    match import.and_then(|import| import.sent_by.as_ref()) {
        Some(catalog) => catalog.starts_with(&state.root).then(|| catalog.clone()),
        None => Some(state.root.join(resolver::CATALOG_FILE)),
    }
}

/// Where the local copy of the web ontology `iri`, cached as `source`, goes: `imports/` in the project, named after the
/// last part of the IRI, with a number if the name is taken.
fn local_copy_path(root: &Utf8Path, iri: &str, source: &Utf8Path) -> Utf8PathBuf {
    let extension = source.extension().unwrap_or("owl");
    let last = iri
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    let stem = last.strip_suffix(&format!(".{extension}")).unwrap_or(last);
    let stem: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = if stem.trim_matches('.').is_empty() {
        "ontology".to_owned()
    } else {
        stem
    };
    let folder = root.join("imports");
    let mut path = folder.join(format!("{stem}.{extension}"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{stem}-{n}.{extension}"));
        n += 1;
    }
    path
}

fn bytes(path: &Utf8Path) -> Result<Option<Vec<u8>>, ApiError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ApiError::Io {
            path: path.to_owned(),
            source,
        }),
    }
}

fn catalog_change(file: &Utf8Path, edit: &CatalogEdit) -> Result<Change, ApiError> {
    let before = bytes(file)?;
    let raw = std::str::from_utf8(
        before
            .as_deref()
            .unwrap_or(b"<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\"/>"),
    )
    .map_err(|_| ApiError::NotUtf8(file.to_owned()))?;
    let after = syntax::edit_catalog(raw, &resolver::file_iri(file), edit)
        .map_err(|e| ApiError::Invalid(crate::refusal::catalog_error(&e)))?;
    Ok(Change {
        path: file.to_owned(),
        before: before.map(Node::File),
        after: Some(Node::File(after.into_bytes())),
        exact: true,
    })
}

/// The change of `catalog` that maps `iri` to the file `target`.
fn map(catalog: &Utf8Path, iri: &str, target: &Utf8Path) -> Result<Change, ApiError> {
    let edit = CatalogEdit::Map {
        iri: iri.to_owned(),
        target: resolver::file_iri(target),
    };
    catalog_change(catalog, &edit)
}

/// Plans all files of the operation together. Existing content is retained for CAS and undo.
pub(crate) fn plan(
    state: &ProjectState,
    operation: &Operation,
    input: Option<&str>,
    title: Message,
) -> Result<FileStep, ApiError> {
    let catalog = match operation {
        Operation::Catalog { file, .. } => Some(file),
        Operation::Map { catalog, .. }
        | Operation::LocalCopy { catalog, .. }
        | Operation::MapKnown { catalog, .. } => Some(catalog),
        _ => None,
    };
    if let Some(file) = catalog {
        let expected = state.catalogs.get(file).map(|s| s.as_bytes());
        if bytes(file)?.as_deref() != expected {
            return Err(ApiError::Conflict(file.clone()));
        }
    }
    let mut changes = Vec::new();
    match operation {
        Operation::Exclude { root, path } => {
            let key = settings::FileKey::of(root, path);
            if !key.is_inside() {
                return Err(ApiError::OutsideProject(path.to_string()));
            }
            let planned = settings::with_excluded_project_file(root, &key)?;
            changes.push(Change::planned(
                root.join(settings::PROJECT_SETTINGS),
                planned,
            ));
        }
        Operation::RemoveTarget { root, file } => {
            let none = settings::LanguageTarget {
                file: file.clone(),
                ontology: Vec::new(),
                closure: Vec::new(),
            };
            let planned = settings::with_language_target(root, &none)?;
            changes.push(Change::planned(
                root.join(settings::PROJECT_SETTINGS),
                planned,
            ));
        }
        Operation::Catalog { file, edit } => changes.push(catalog_change(file, edit)?),
        Operation::Folder(path) => {
            if path.exists() {
                return Err(ApiError::Conflict(path.clone()));
            }
            changes.push(Change {
                path: path.clone(),
                before: None,
                after: Some(Node::Folder(Vec::new())),
                exact: false,
            });
        }
        Operation::Map { iri, catalog } => {
            let path = Utf8PathBuf::from(
                input
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| ApiError::Invalid(msg!("error-choose-local-file")))?,
            );
            let path = resolver::absolute(&path).map_err(|source| ApiError::Io {
                path: path.clone(),
                source,
            })?;
            if !path.is_file() {
                return Err(ApiError::NotFound(path));
            }
            changes.push(map(catalog, iri, &path)?);
        }
        Operation::MapKnown {
            iri,
            target,
            catalog,
        } => changes.push(map(catalog, iri, target)?),
        Operation::LocalCopy {
            iri,
            address,
            cached,
            catalog,
        } => {
            // Content and format together, as the cache holds them now: the file the document was loaded from may
            // be gone.
            let entry = resolver::Cache::holding(cached)
                .and_then(|cache| cache.entry(address))
                .ok_or_else(|| ApiError::NotFound(cached.clone()))?;
            let target = local_copy_path(&state.root, iri, &entry.content);
            changes.push(Change {
                path: target.clone(),
                before: None,
                after: Some(Node::File(entry.bytes.to_vec())),
                exact: false,
            });
            changes.push(map(catalog, iri, &target)?);
        }
    }
    for change in &mut changes {
        change.path = resolver::absolute(&change.path).map_err(|source| ApiError::Io {
            path: change.path.clone(),
            source,
        })?;
    }
    Ok(FileStep {
        label: title,
        changes,
        folders: Vec::new(),
        taken: Vec::new(),
    })
}

/// The key of the preview of `step`, done by the fix `title`: another state of a file is another preview.
pub(crate) fn step_key(step: &FileStep, title: &Message) -> String {
    let digest = |node: &Option<Node>| node.as_ref().map(Node::digest);
    let changes: Vec<_> = step
        .changes
        .iter()
        .map(|change| (&change.path, digest(&change.before), digest(&change.after)))
        .collect();
    super::fixes::key_of(title, &changes)
}

/// A file fix always requires confirmation and lists all affected paths.
pub(crate) fn preview(step: &FileStep, title: Message) -> super::QuickFixPreview {
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut other = Vec::new();
    for change in &step.changes {
        let text = |node: &Option<Node>| match node {
            Some(Node::File(bytes)) => String::from_utf8_lossy(bytes).into_owned(),
            _ => String::new(),
        };
        let (old, new) = (text(&change.before), text(&change.after));
        // A line diff in order, so that one of two equal lines removed is listed once; lines without their ends, so
        // that a last line without one or with CRLF equals the same text with LF.
        let (before, after): (Vec<&str>, Vec<&str>) =
            (old.lines().collect(), new.lines().collect());
        for line in similar::TextDiff::from_slices(&before, &after).iter_all_changes() {
            let output = match line.tag() {
                similar::ChangeTag::Delete => &mut removed,
                similar::ChangeTag::Insert => &mut added,
                similar::ChangeTag::Equal => continue,
            };
            let text = line.value().to_owned();
            output.push(vec![crate::view::TokenDto::Keyword { text }].into());
        }
        other.push(msg!(
            "change-update-file",
            file = text(change.path.to_string())
        ));
    }
    super::QuickFixPreview {
        key: step_key(step, &title),
        files: step.changes.iter().map(|c| c.path.clone()).collect(),
        label: title,
        added,
        removed,
        other,
        warnings: Vec::new(),
        confirm: true,
    }
}
