//! Save and merge reports, own-write tracking and automatic-save policy.
//! [`Core::save`](crate::Core::save) coordinates preparation, disk writes and writer acknowledgement.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use camino::{Utf8Path, Utf8PathBuf};
use commands::merge::ReplacedTwice;
use commands::save::{FileVersion, SaveError};
use model::{ContentHash, DocId};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dto::{DocIdDto, RevisionDto};
use crate::error::ApiError;
use crate::message::{Message, msg};

/// Confirmations for saving, as the UI gives them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveRequest {
    /// The user agreed that documents without format-preserving output are rewritten; the core remembers
    /// it for each of them for the session.
    pub allow_rewrite: bool,
}

/// A version of a file on disk as the UI holds it: the hash of its content, without one if there is no file. The
/// version the user saw is what a confirmation to overwrite is for.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub struct FileVersionDto {
    /// The hash of the content; without one, there is no file.
    pub hash: Option<String>,
}

impl From<FileVersion> for FileVersionDto {
    fn from(version: FileVersion) -> FileVersionDto {
        FileVersionDto {
            hash: match version {
                FileVersion::Content(hash) => Some(hash.to_string()),
                FileVersion::Missing => None,
            },
        }
    }
}

impl FileVersionDto {
    /// The version it stands for; a hash that is none is invalid.
    pub(crate) fn version(&self) -> Result<FileVersion, ApiError> {
        match &self.hash {
            None => Ok(FileVersion::Missing),
            Some(hash) => ContentHash::parse(hash)
                .map(FileVersion::Content)
                .ok_or_else(|| ApiError::Invalid(msg!("error-no-hash", hash = text(hash.clone())))),
        }
    }
}

/// A document whose file changed on disk while it had unsaved changes, with what the file holds: what the user
/// decides about.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub struct DiskChange {
    /// The document.
    pub doc: DocIdDto,
    /// What its file holds.
    pub disk: FileVersionDto,
}

/// What saving did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SaveReport {
    /// The revision after it.
    pub revision: RevisionDto,
    /// The documents written to their files.
    pub saved: Vec<DocIdDto>,
    /// The documents that were not saved, each with the reason.
    pub failed: Vec<SaveErrorDto>,
}

/// Why a document was not saved, as the UI gets it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SaveErrorDto {
    /// The document.
    pub doc: DocIdDto,
    /// Its file.
    pub path: String,
    /// What kind of error.
    pub code: SaveErrorCode,
    /// What went wrong, in one sentence.
    pub message: Message,
    /// What the file holds now, for [`SaveErrorCode::ExternallyChanged`] and [`SaveErrorCode::ExternallyDeleted`]:
    /// the version a „Keep Mine“ is for.
    pub disk: Option<FileVersionDto>,
}

/// The kind of a [`SaveErrorDto`]: what the UI does about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
pub enum SaveErrorCode {
    /// The file changed since it was read or written: the user is asked.
    ExternallyChanged,
    /// The file vanished since it was read or written: the user is asked.
    ExternallyDeleted,
    /// Saving rewrites the file in a new layout: the UI asks once.
    RewriteNeedsConfirmation,
    /// The file is not UTF-8, or would hold a character the encoding it declares cannot (ASCII).
    UnsupportedEncoding,
    /// The document is read-only.
    ReadOnly,
    /// Horned-OWL cannot write the document.
    Serialize,
    /// A malformed component that the format cannot keep; the message names it.
    NotWritable,
    /// Reading or writing the file failed, or the document could not be prepared.
    Io,
}

impl SaveErrorDto {
    /// A document that could not be saved or merged. The error ends in the report, so it is told to the log here, once.
    pub(crate) fn of(doc: DocId, path: &Utf8Path, error: &ApiError) -> SaveErrorDto {
        error.told(Some(path));
        match error {
            ApiError::Save(error) => SaveErrorDto::new(doc, path, error),
            error => SaveErrorDto::other(doc, path, error),
        }
    }

    fn new(doc: DocId, path: &Utf8Path, error: &SaveError) -> SaveErrorDto {
        let code = match error {
            SaveError::ExternallyChanged { .. } => SaveErrorCode::ExternallyChanged,
            SaveError::ExternallyDeleted { .. } => SaveErrorCode::ExternallyDeleted,
            SaveError::RewriteNeedsConfirmation { .. } => SaveErrorCode::RewriteNeedsConfirmation,
            SaveError::UnsupportedEncoding { .. } | SaveError::NotInEncoding { .. } => {
                SaveErrorCode::UnsupportedEncoding
            }
            SaveError::ReadOnly(_) => SaveErrorCode::ReadOnly,
            SaveError::Serialize(model::SerializeError::NotWritable { .. })
            | SaveError::NotWritable(_)
            | SaveError::MissingDeclarations(_) => SaveErrorCode::NotWritable,
            SaveError::Serialize(_) => SaveErrorCode::Serialize,
            SaveError::UnknownDocument(_) | SaveError::Io { .. } => SaveErrorCode::Io,
        };
        SaveErrorDto {
            doc: doc.into(),
            path: path.to_string(),
            code,
            message: crate::refusal::save(error),
            disk: error.disk().map(Into::into),
        }
    }

    /// A document that could not be saved for a reason outside [`SaveError`], e.g. its source text failed.
    fn other(doc: DocId, path: &Utf8Path, error: &ApiError) -> SaveErrorDto {
        SaveErrorDto {
            doc: doc.into(),
            path: path.to_string(),
            code: SaveErrorCode::Io,
            message: error.message(),
            disk: None,
        }
    }
}

/// What merging files changed on disk did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct MergeReport {
    /// The revision after it.
    pub revision: RevisionDto,
    /// The documents merged, each with the number of changes where it was kept against its file.
    pub merged: Vec<MergedDocument>,
    /// The documents not merged, each with the reason; their files are still to be decided about.
    pub failed: Vec<SaveErrorDto>,
    /// What merging further documents would lose; they are not merged until the user agrees.
    pub losses: Vec<MergeLoss>,
}

/// The text a merge of a document would lose, as no axiom holds it: comments and statements that state none. The user
/// agrees to exactly this.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MergeLoss {
    /// The document.
    pub doc: DocIdDto,
    /// Each comment or statement, as its text has it.
    pub texts: Vec<String>,
}

/// One merged document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct MergedDocument {
    /// The document.
    pub doc: DocIdDto,
    /// The changes of the file that the document's own changes overrode.
    pub conflicts: u32,
    /// The annotations that the document and its file gave another value each: it has both now.
    pub both: Vec<BothValues>,
}

/// An annotation replaced in the document and in its file, each by another value, as it is shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct BothValues {
    /// The short name of what it is said of; `None` for the ontology.
    pub subject: Option<String>,
    /// The IRI of that; `None` for the ontology and for an individual without one.
    pub subject_iri: Option<String>,
    /// The short name of the property.
    pub property: String,
    /// The IRI of the property.
    pub property_iri: String,
    /// The new values of the document.
    pub mine: Vec<String>,
    /// The new values of the file.
    pub theirs: Vec<String>,
}

impl BothValues {
    /// `replaced` with the prefixes of the document.
    pub(crate) fn of(replaced: &ReplacedTwice, prefixes: &model::Prefixes) -> BothValues {
        let values = |annotations: &[model::Annotation]| {
            let value = |annotation| model::tokens::annotation_value(annotation, prefixes);
            annotations.iter().map(value).collect()
        };
        let name = |iri: &str| {
            // The node of an individual without an IRI has no shorter name.
            if iri.starts_with("_:") {
                return iri.to_owned();
            }
            model::tokens::short_name(iri, prefixes)
        };
        let property = replaced
            .mine
            .first()
            .map(|annotation| annotation.ap.0.to_string())
            .unwrap_or_default();
        BothValues {
            subject: replaced.subject.as_deref().map(name),
            subject_iri: replaced
                .subject
                .as_deref()
                .filter(|iri| !iri.starts_with("_:"))
                .map(str::to_owned),
            property: name(&property),
            property_iri: property,
            mine: values(&replaced.mine),
            theirs: values(&replaced.theirs),
        }
    }
}

/// When the core saves by itself, as the settings `save.*` say; either, both or neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AutoSave {
    /// When the window loses the focus ([`Core::focus_lost`](crate::Core::focus_lost)).
    pub on_focus_loss: bool,
    /// When the model has not changed for this many seconds.
    pub after_idle: Option<u32>,
}

impl AutoSave {
    /// What `settings` say.
    pub(crate) fn of(settings: &settings::Settings) -> AutoSave {
        use settings::options::{SAVE_AFTER_IDLE, SAVE_IDLE_SECONDS, SAVE_ON_FOCUS_LOSS};
        AutoSave {
            on_focus_loss: settings.get(&SAVE_ON_FOCUS_LOSS),
            after_idle: settings
                .get(&SAVE_AFTER_IDLE)
                .then(|| settings.get(&SAVE_IDLE_SECONDS)),
        }
    }

    /// The quiet time after which it saves.
    pub(crate) fn idle(self) -> Option<Duration> {
        self.after_idle
            .map(|seconds| Duration::from_secs(u64::from(seconds)))
    }
}

/// The writes of the core in progress, by file: from before the bytes are written until the writer knows
/// the new file state. A reload that reads such bytes in between is the core's own write, not a change by someone
/// else.
#[derive(Default)]
pub(crate) struct OwnWrites(Mutex<HashMap<Utf8PathBuf, Vec<ContentHash>>>);

impl OwnWrites {
    fn lock(&self) -> MutexGuard<'_, HashMap<Utf8PathBuf, Vec<ContentHash>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn insert(&self, path: &Utf8Path, hash: ContentHash) {
        self.lock().entry(path.to_owned()).or_default().push(hash);
    }

    pub(crate) fn remove(&self, path: &Utf8Path, hash: ContentHash) {
        let mut writes = self.lock();
        if let Some(hashes) = writes.get_mut(path) {
            if let Some(i) = hashes.iter().position(|h| *h == hash) {
                hashes.swap_remove(i);
            }
            if hashes.is_empty() {
                writes.remove(path);
            }
        }
    }

    /// Whether the core is writing `bytes` to `path`.
    pub(crate) fn contains(&self, path: &Utf8Path, bytes: &[u8]) -> bool {
        let writes = self.lock();
        writes
            .get(path)
            .is_some_and(|hashes| hashes.contains(&ContentHash::of(bytes)))
    }

    pub(crate) fn paths(&self) -> BTreeSet<Utf8PathBuf> {
        self.lock().keys().cloned().collect()
    }
}

/// The files the core writes, one write per place at a time: a write starts from the file the write before it left
/// and the writer recorded, never from the state before that one, which would look changed by someone else.
#[derive(Default)]
pub(crate) struct Turns {
    busy: Mutex<BTreeSet<String>>,
    freed: Condvar,
}

/// The turn to write some places; the next write of them may start once it is dropped.
pub(crate) struct Turn {
    turns: Arc<Turns>,
    keys: BTreeSet<String>,
}

impl Turns {
    /// Waits until no other write of one of `paths` is under way and takes the turn for all of them at once. A place
    /// is its name in its folder, whatever the folder is called (links, case, short names), and whether the file
    /// exists or not. A file and the folder it lies in are two places.
    pub(crate) fn take<'a>(
        self: &Arc<Self>,
        paths: impl IntoIterator<Item = &'a Utf8Path>,
    ) -> Turn {
        let keys: BTreeSet<String> = paths.into_iter().map(place).collect();
        let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        while keys.iter().any(|key| busy.contains(key)) {
            busy = self
                .freed
                .wait(busy)
                .unwrap_or_else(PoisonError::into_inner);
        }
        busy.extend(keys.iter().cloned());
        Turn {
            turns: Arc::clone(self),
            keys,
        }
    }
}

/// The key of the place `path` names for [`Turns`]: below the nearest folder that exists, as the file system knows it.
/// `.` and `..` go by the names in the path, as in every path the core keeps ([`resolver::absolute`]).
fn place(path: &Utf8Path) -> String {
    let path = resolver::absolute(path).unwrap_or_else(|_| path.to_owned());
    let real = path.ancestors().skip(1).find_map(|folder| {
        let real = Utf8PathBuf::from_path_buf(std::fs::canonicalize(folder).ok()?).ok()?;
        Some(real.join(path.strip_prefix(folder).ok()?))
    });
    crate::paths::location_key(real.as_deref().unwrap_or(&path))
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut busy = self
            .turns
            .busy
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for key in &self.keys {
            busy.remove(key);
        }
        self.turns.freed.notify_all();
    }
}

/// What the user decided about documents, for the session.
#[derive(Default)]
pub(crate) struct Choices {
    /// Documents that may be rewritten in a new layout.
    pub(crate) rewrite: BTreeSet<DocId>,
    /// Documents whose files the next save overwrites although they changed on disk („Keep Mine“), with
    /// the version of the file the user saw. A file that changed again is not overwritten.
    pub(crate) overwrite: BTreeMap<DocId, FileVersion>,
}

/// Keeps saving from recording its writes while it lives: for tests of what happens in between.
#[cfg(any(test, feature = "test-hooks"))]
pub struct SaveHold(std::sync::Arc<Hold>);

#[cfg(any(test, feature = "test-hooks"))]
impl Drop for SaveHold {
    fn drop(&mut self) {
        let mut holds = self.0.count.lock().unwrap_or_else(PoisonError::into_inner);
        *holds -= 1;
        self.0.changed.notify_all();
    }
}

/// The holds on saving.
#[derive(Default)]
pub(crate) struct Hold {
    count: Mutex<usize>,
    changed: Condvar,
}

impl Hold {
    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn hold(self: &std::sync::Arc<Self>) -> SaveHold {
        *self.count.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        SaveHold(std::sync::Arc::clone(self))
    }

    /// Waits until no hold is left.
    pub(crate) fn pass(&self) {
        let mut count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        while *count > 0 {
            count = self
                .changed
                .wait(count)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use model::{Encoding, Format};

    use super::*;

    #[test]
    fn values_of_both_name_what_they_are_said_of() {
        let label = |text| {
            let rdfs = "http://www.w3.org/2000/01/rdf-schema#label";
            model::annotation::build(rdfs, text, &model::annotation::ValueType::Plain)
        };
        let named = |subject: &str| {
            let replaced = ReplacedTwice {
                subject: Some(subject.into()),
                mine: vec![label("mine")],
                theirs: vec![label("theirs")],
            };
            BothValues::of(&replaced, &model::Prefixes::default()).subject
        };
        assert_eq!(named("_:x").as_deref(), Some("_:x"));
        assert_eq!(
            named("http://www.w3.org/2002/07/owl#Thing").as_deref(),
            Some("owl:Thing")
        );
    }

    #[test]
    fn a_place_is_the_same_whether_its_file_exists_or_not() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = Utf8PathBuf::from_path_buf(dir.path().to_path_buf())
            .unwrap_or_else(|_| panic!("UTF-8"));
        let file = dir.join("a.txt");
        let missing = place(&file);
        std::fs::write(&file, "x").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(place(&file), missing);
        assert_eq!(place(&dir.join("sub/../a.txt")), missing);
        assert_ne!(place(&dir.join("b.txt")), missing);
    }

    #[test]
    fn a_place_is_the_same_before_and_after_its_folder_is_created() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = Utf8PathBuf::from_path_buf(dir.path().to_path_buf())
            .unwrap_or_else(|_| panic!("UTF-8"));
        let file = dir.join("new/sub/a.txt");
        let missing = place(&file);
        std::fs::create_dir_all(dir.join("new/sub")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(place(&file), missing);
    }

    #[cfg(unix)]
    #[test]
    fn a_place_below_a_linked_folder_is_the_place_below_its_target() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = Utf8PathBuf::from_path_buf(dir.path().to_path_buf())
            .unwrap_or_else(|_| panic!("UTF-8"));
        let (target, link) = (dir.join("target"), dir.join("link"));
        std::fs::create_dir(&target).unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(&target, &link).unwrap_or_else(|e| panic!("{e}"));
        let place_of = place(&target.join("a.txt"));
        assert_eq!(place(&link.join("a.txt")), place_of);
        assert_eq!(place(&link.join("missing/../a.txt")), place_of);
        // The folder for temporary files is itself below a link on macOS.
        let real = std::fs::canonicalize(&target).unwrap_or_else(|e| panic!("{e}"));
        let real = Utf8PathBuf::from_path_buf(real).unwrap_or_else(|_| panic!("UTF-8"));
        assert_eq!(place(&real.join("a.txt")), place_of);
    }

    #[test]
    fn save_error_dto_codes() {
        // The message of `NotWritable` names the component (checked below with every other case).
        let not_writable = "EquivalentClasses(:A) cannot be saved as Functional Syntax";
        let doc = DocId::from_raw(1);
        let path = Utf8PathBuf::from("o.ttl");
        let cases = [
            (
                SaveError::ExternallyChanged {
                    path: path.clone(),
                    found: ContentHash::of(b"theirs"),
                },
                SaveErrorCode::ExternallyChanged,
            ),
            (
                SaveError::ExternallyDeleted { path: path.clone() },
                SaveErrorCode::ExternallyDeleted,
            ),
            (
                SaveError::RewriteNeedsConfirmation {
                    doc,
                    format: Format::Functional,
                },
                SaveErrorCode::RewriteNeedsConfirmation,
            ),
            (
                SaveError::UnsupportedEncoding {
                    doc,
                    encoding: Encoding::Utf16Le,
                },
                SaveErrorCode::UnsupportedEncoding,
            ),
            (
                SaveError::Io {
                    path: path.clone(),
                    source: io::Error::other("disk full"),
                },
                SaveErrorCode::Io,
            ),
            (
                SaveError::Serialize(model::SerializeError::NotWritable {
                    format: Format::Functional,
                    component: "EquivalentClasses(:A)".to_owned(),
                    reason: model::wellformed::Malformed::TooFewOperands {
                        construct: "EquivalentClasses",
                        min: 2,
                        found: 1,
                    },
                }),
                SaveErrorCode::NotWritable,
            ),
            (
                SaveError::Serialize(model::SerializeError::NoWriter(Format::Turtle)),
                SaveErrorCode::Serialize,
            ),
        ];
        for (error, code) in cases {
            let dto = SaveErrorDto::new(doc, &path, &error);
            assert_eq!(dto.code, code, "{error}");
            assert_eq!(dto.doc, doc.into());
            assert_eq!(dto.path, "o.ttl");
            let message = dto.message.english();
            assert!(!message.is_empty(), "{error}");
            if code == SaveErrorCode::NotWritable {
                assert!(message.starts_with(not_writable), "{message}");
            }
        }
    }
}
