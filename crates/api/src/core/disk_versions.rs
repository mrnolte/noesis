//! Which version of a document's file the user still has to decide about.
//!
//! One rule for reloads, saves and merges: a version is settled only by who read, wrote over or merged exactly that
//! version, and only while what is known about the file is still what they started from ([`Known`]). Whoever finds
//! more has not seen the newest file and looks again. All of it is decided and told under the lock of
//! [`Session::externally_changed`], which the writer holds while it records a save, so that the events come in the
//! order of what they say.

use super::*;

/// What a session knows about the file of a document beside what the document was last read or written as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Known {
    /// The version the user is asked about.
    pub(super) asked: Option<FileVersion>,
    /// The version the next save overwrites („Keep Mine“).
    pub(super) overwrite: Option<FileVersion>,
}

impl Known {
    fn names(&self, version: FileVersion) -> bool {
        self.asked == Some(version) || self.overwrite == Some(version)
    }
}

/// A file as read, with what was known just before.
#[derive(Clone, Copy, Debug)]
pub(super) struct Seen {
    pub(super) version: FileVersion,
    /// What the document was last read or written as.
    base: ContentHash,
    known: Known,
}

impl Seen {
    /// Reads the file of `document` now.
    pub(super) fn read(session: &Session, document: &model::Document) -> std::io::Result<Seen> {
        let known = session.disk_versions().known(document.id());
        Ok(Seen {
            version: read_version(document.path())?,
            base: document.file().hash,
            known,
        })
    }

    /// Whether the file is as the document was last read or written.
    pub(super) fn is_base(&self) -> bool {
        self.version == FileVersion::Content(self.base)
    }
}

/// The version of the file `path` now; read again after a pause while another program holds it, as one just written
/// often is (virus scanners, sync clients).
fn read_version(path: &Utf8Path) -> std::io::Result<FileVersion> {
    atomic_file::retry(path, &atomic_file::Policy::PROJECT_FILE, || {
        FileVersion::read(path)
    })
}

/// The versions of files the user is asked about.
#[derive(Default)]
pub(super) struct Asked {
    versions: BTreeMap<DocId, FileVersion>,
    /// Of these, the documents whose files a save found back as last read or written, though it had just written them:
    /// a reload that sees the same does not answer for the user.
    put_back: BTreeSet<DocId>,
}

/// The versions of the files of a session to be decided about, and those decided, locked together.
pub(super) struct DiskVersions<'a> {
    asked: std::sync::MutexGuard<'a, Asked>,
    choices: std::sync::MutexGuard<'a, Choices>,
}

impl Session {
    pub(super) fn disk_versions(&self) -> DiskVersions<'_> {
        let asked = self
            .externally_changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        DiskVersions {
            asked,
            choices: self.lock_choices(),
        }
    }
}

impl DiskVersions<'_> {
    pub(super) fn known(&self, doc: DocId) -> Known {
        Known {
            asked: self.asked.versions.get(&doc).copied(),
            overwrite: self.choices.overwrite.get(&doc).copied(),
        }
    }

    /// The versions to be decided about.
    pub(super) fn asked(&self) -> &BTreeMap<DocId, FileVersion> {
        &self.asked.versions
    }

    /// The user is to decide about `version` of the file of `doc`; the change to tell if that is new.
    fn ask(&mut self, doc: DocId, version: FileVersion) -> Option<DiskChange> {
        self.asked.put_back.remove(&doc);
        (self.asked.versions.insert(doc, version) != Some(version))
            .then(|| disk_change(doc, version))
    }

    /// The next save overwrites `version` of the file of `doc`, if that is the one to be decided about; else the one
    /// that is, to be asked about again.
    pub(super) fn keep_mine(&mut self, doc: DocId, version: FileVersion) -> Option<DiskChange> {
        match self.asked.versions.get(&doc) {
            Some(asked) if *asked == version => {
                self.answered(doc);
                self.choices.overwrite.insert(doc, version);
                None
            }
            asked => asked.map(|asked| disk_change(doc, *asked)),
        }
    }

    /// The user is not asked about the file of `doc` any more.
    fn answered(&mut self, doc: DocId) {
        self.asked.versions.remove(&doc);
        self.asked.put_back.remove(&doc);
    }

    /// The next save creates the file of `doc`, which is gone.
    pub(super) fn create(&mut self, doc: DocId) {
        self.choices.overwrite.insert(doc, FileVersion::Missing);
    }

    /// Nothing is left to decide about the versions of the file of `doc` that `settled` names; the change to tell if
    /// the user was asked about one.
    pub(super) fn settle(
        &mut self,
        doc: DocId,
        settled: impl Fn(FileVersion) -> bool,
    ) -> Option<DiskChange> {
        let known = self.known(doc);
        if known.overwrite.is_some_and(&settled) {
            self.choices.overwrite.remove(&doc);
        }
        let asked = known.asked.filter(|version| settled(*version))?;
        self.answered(doc);
        Some(disk_change(doc, asked))
    }
}

fn disk_change(doc: DocId, version: FileVersion) -> DiskChange {
    DiskChange {
        doc: doc.into(),
        disk: version.into(),
    }
}

impl Core {
    /// Tells which versions of files are to be decided about (`changed`) and which no longer (`resolved`). `_order`:
    /// still locked, so that what is told is in the order it was decided in.
    pub(super) fn tell_disk_versions(
        &self,
        _order: &DiskVersions<'_>,
        changed: Vec<DiskChange>,
        resolved: Vec<DiskChange>,
    ) {
        if changed.is_empty() && resolved.is_empty() {
            return;
        }
        self.inner
            .events
            .send(&Event::ExternallyChanged(ExternallyChanged {
                revision: self.inner.snapshots.latest().revision().into(),
                changed,
                resolved,
            }));
    }

    /// Looks at the file of `job` once its save wrote `written` over the versions `known`, which are settled by now.
    /// Returns the version that came since and that the user is to decide about before the document counts as saved.
    ///
    /// A version written over may have come back before it was settled: a reload took it for the one still to be written
    /// over and told nothing. So may the one the document was last read as, which leaves a reload nothing to decide;
    /// recorded, the document would follow its file back and lose what was just saved. Any other version is left to
    /// reloads: before the save is recorded they ask about it, afterwards the document follows its file as ever. No
    /// lock is held for reading. A file that cannot be read says nothing.
    pub(super) fn found_after_write(
        &self,
        session: &Session,
        job: &SaveJob,
        written: ContentHash,
        known: Known,
    ) -> Option<FileVersion> {
        let snapshot = self.inner.snapshots.latest();
        let document = snapshot.document(job.doc)?;
        let seen = match Seen::read(session, document) {
            Ok(seen) => seen,
            Err(err) => {
                logging::warn!(
                    "cannot read a file just written",
                    file = document.path(),
                    why = err
                );
                return None;
            }
        };
        if seen.version == FileVersion::Content(written) {
            // Whatever was found in between, the file holds the document.
            self.settle_versions(session, job.doc, seen.known, None);
            return None;
        }
        // Decided about since, or to be: that keeps the save from being recorded. So does another base.
        if seen.known != Known::default() || seen.base != job.expected {
            return None;
        }
        let back = seen.is_base() || known != Known::default();
        (back && self.save_found(session, job.doc, seen.version, seen.known))
            .then_some(seen.version)
    }

    /// Settles the versions of the file of `doc` that were known as `known` and, with `read`, that one: it was
    /// written over or merged. One seen since stays, with what was decided about it.
    pub(super) fn settle_versions(
        &self,
        session: &Session,
        doc: DocId,
        known: Known,
        read: Option<FileVersion>,
    ) {
        let mut versions = session.disk_versions();
        let resolved =
            versions.settle(doc, |version| known.names(version) || read == Some(version));
        self.tell_disk_versions(&versions, Vec::new(), resolved.into_iter().collect());
    }

    /// A save found `found` in the file of `doc`, which it may not replace, when `known` was known: to be decided
    /// about, unless the document has no changes of its own any more or more is known by now. Returns whether it is.
    pub(super) fn save_found(
        &self,
        session: &Session,
        doc: DocId,
        found: FileVersion,
        known: Known,
    ) -> bool {
        let mut versions = session.disk_versions();
        let latest = self.inner.snapshots.latest();
        let edited = latest.document(doc).filter(|document| document.edited());
        let open = edited.is_some() && versions.known(doc) == known;
        if open {
            let changed = versions.ask(doc, found);
            if edited.is_some_and(|d| found == FileVersion::Content(d.file().hash)) {
                versions.asked.put_back.insert(doc);
            }
            self.tell_disk_versions(&versions, changed.into_iter().collect(), Vec::new());
        }
        open
    }

    /// Takes over what a reload read of the files of documents with unsaved changes. A file back as last read or
    /// written leaves nothing to decide, unless a save found it back and the user is asked about it; one in the version
    /// to be overwritten is decided about; every other is to be decided about. Returns the documents to read again, with
    /// their files: clean by now, saved or read since, or more is known about their files.
    pub(super) fn reload_saw(
        &self,
        session: &Session,
        seen: BTreeMap<DocId, Seen>,
    ) -> BTreeMap<DocId, Utf8PathBuf> {
        let mut again = BTreeMap::new();
        let (mut changed, mut resolved) = (Vec::new(), Vec::new());
        let mut versions = session.disk_versions();
        // Under the lock a save is recorded under too.
        let latest = self.inner.snapshots.latest();
        for (doc, seen) in seen {
            let Some(document) = latest.document(doc) else {
                continue;
            };
            if !document.edited()
                || document.file().hash != seen.base
                || versions.known(doc) != seen.known
            {
                again.insert(doc, document.path().to_owned());
            } else if seen.is_base() && versions.asked.put_back.contains(&doc) {
                changed.push(disk_change(doc, seen.version));
            } else if seen.is_base() {
                resolved.extend(versions.settle(doc, |_| true));
            } else if seen.known.overwrite == Some(seen.version) {
                resolved.extend(versions.settle(doc, |version| version != seen.version));
            } else {
                versions.ask(doc, seen.version);
                // Asked again also in the same version: the question may have been put off.
                changed.push(disk_change(doc, seen.version));
            }
        }
        self.tell_disk_versions(&versions, changed, resolved);
        again
    }

    /// Whether the core knows the file of `doc` as it is now: as the document was last read or written, gone if it is
    /// marked so, or, with changes of its own, in the version decided or to be decided about. A file that cannot be
    /// read says nothing.
    pub(super) fn knows_disk(&self, session: &Session, doc: DocId) -> bool {
        let snapshot = self.inner.snapshots.latest();
        let Some(document) = snapshot.document(doc) else {
            return true;
        };
        let Ok(version) = read_version(document.path()) else {
            return true;
        };
        let versions = session.disk_versions();
        let latest = self.inner.snapshots.latest();
        let Some(document) = latest.document(doc) else {
            return true;
        };
        let is_base = version == FileVersion::Content(document.file().hash)
            || (document.gone() && version == FileVersion::Missing);
        let known = versions.known(doc);
        match known.asked {
            _ if !document.edited() => is_base,
            Some(asked) => asked == version,
            None => is_base || known.overwrite == Some(version),
        }
    }
}
