//! The source editors of a session: each has the texts its next input may be based on, so that one editor's input
//! or reading never moves another's base. An editor belongs to its window and ends when the window's UI closes it,
//! when the window closes, when its document goes, or with the session.
//!
//! The version of a document's text is the revision at which the core first handed out that text: two texts of a
//! document never share a version, so an editor compares versions of its own document only, whatever else changed.
//! A text still being mapped has one version from its first view until its source text is there.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use model::{DocId, Revision};
use syntax::SourceText;

use crate::source::EditorId;

/// The most texts an editor keeps as bases.
const BASES: usize = 4;

/// The last editor id given, in this process: an id of an ended session never names an editor of a new one.
static LAST: AtomicU64 = AtomicU64::new(0);

/// The editors and the versions of the texts handed out.
#[derive(Default)]
pub(crate) struct SourceEditors {
    editors: HashMap<EditorId, Editor>,
    /// The text of each document last handed out, with its version; weak, so that an old text does not stay for it.
    versions: HashMap<DocId, (Weak<SourceText>, Revision)>,
    /// The version of each document's text that is still being mapped.
    pending: HashMap<DocId, Revision>,
    /// The windows that closed: an answer to them comes too late, it opens no editor. Window labels are not used
    /// again within a session.
    closed: HashSet<String>,
}

struct Editor {
    /// The window it is in.
    owner: String,
    doc: DocId,
    /// The texts the core last handed it, with their versions, the newest last: its next input is based on one
    /// of them, as an answer can cross a newer text. Empty until it has one, or after the text was replaced from
    /// outside (reload): its next input gets the core's text.
    bases: Vec<(Revision, Arc<SourceText>)>,
}

impl SourceEditors {
    /// The version of `source`, the text of `doc` in the sources at `revision`.
    pub(crate) fn version(
        &mut self,
        doc: DocId,
        source: &Arc<SourceText>,
        revision: Revision,
    ) -> Revision {
        self.pending.remove(&doc);
        match self.versions.get(&doc) {
            Some((known, version)) if Weak::ptr_eq(known, &Arc::downgrade(source)) => *version,
            // A text of an older snapshot than the one stamped last: its revision is one at which it was the
            // document's text, which no other text of it shares.
            Some((_, version)) if *version > revision => revision,
            _ => {
                self.versions
                    .insert(doc, (Arc::downgrade(source), revision));
                revision
            }
        }
    }

    /// The version of the text of `doc` that is still being mapped, first asked for at `revision`.
    pub(crate) fn pending_version(&mut self, doc: DocId, revision: Revision) -> Revision {
        *self.pending.entry(doc).or_insert(revision)
    }

    /// The editor `editor` of `owner` on `doc`, or a new one if it is unknown or shows another document; `None` if
    /// the window closed.
    pub(crate) fn open(
        &mut self,
        owner: &str,
        doc: DocId,
        editor: Option<EditorId>,
    ) -> Option<EditorId> {
        if self.closed.contains(owner) {
            return None;
        }
        if let Some(id) = editor
            && self
                .editors
                .get(&id)
                .is_some_and(|known| known.doc == doc && known.owner == owner)
        {
            return Some(id);
        }
        let id = EditorId(LAST.fetch_add(1, Ordering::Relaxed) + 1);
        self.editors.insert(
            id,
            Editor {
                owner: owner.to_owned(),
                doc,
                bases: Vec::new(),
            },
        );
        Some(id)
    }

    /// Hands `source` at `version` to `editor`, if it is open: a base of its input from now on.
    pub(crate) fn set_base(
        &mut self,
        editor: EditorId,
        version: Revision,
        source: Arc<SourceText>,
    ) {
        if let Some(open) = self.editors.get_mut(&editor) {
            open.bases.retain(|(known, _)| *known != version);
            open.bases.push((version, source));
            if open.bases.len() > BASES {
                open.bases.remove(0);
            }
        }
    }

    /// The document of `editor`, if it is open in the window `owner`, and the text it was handed at `version`, if it
    /// still has it.
    pub(crate) fn get(
        &self,
        editor: EditorId,
        owner: &str,
        version: Revision,
    ) -> Option<(DocId, Option<Arc<SourceText>>)> {
        let open = self
            .editors
            .get(&editor)
            .filter(|open| open.owner == owner)?;
        let base = open
            .bases
            .iter()
            .find(|(known, _)| *known == version)
            .map(|(_, source)| Arc::clone(source));
        Some((open.doc, base))
    }

    /// Ends `editor` of the window `owner`; another window's editor stays.
    pub(crate) fn close(&mut self, editor: EditorId, owner: &str) {
        if self
            .editors
            .get(&editor)
            .is_some_and(|open| open.owner == owner)
        {
            self.editors.remove(&editor);
        }
    }

    /// Ends the editors of the window `owner`, which closed.
    pub(crate) fn close_owner(&mut self, owner: &str) {
        self.editors.retain(|_, open| open.owner != owner);
        self.closed.insert(owner.to_owned());
    }

    /// Forgets the bases on `docs`, whose texts were replaced from outside; ends the editors of documents that are
    /// gone and forgets their versions.
    pub(crate) fn forget(
        &mut self,
        docs: impl IntoIterator<Item = DocId>,
        gone: impl IntoIterator<Item = DocId>,
    ) {
        let docs: BTreeSet<DocId> = docs.into_iter().collect();
        let gone: BTreeSet<DocId> = gone.into_iter().collect();
        self.editors.retain(|_, open| !gone.contains(&open.doc));
        for open in self.editors.values_mut() {
            if docs.contains(&open.doc) {
                open.bases.clear();
            }
        }
        for doc in &docs {
            self.pending.remove(doc);
        }
        for doc in &gone {
            self.versions.remove(doc);
            self.pending.remove(doc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(raw: &str) -> Arc<SourceText> {
        let tree =
            syntax::parse(syntax::SyntaxLanguage::Turtle, raw).unwrap_or_else(|e| panic!("{e}"));
        Arc::new(syntax::LoadedSource::new(tree, &[]).into_source_text(&[], |_| None))
    }

    fn revision(n: u64) -> Revision {
        Revision::from_raw(n)
    }

    fn doc(n: u32) -> DocId {
        DocId::from_raw(n)
    }

    #[test]
    fn an_editor_keeps_its_last_bases() {
        let mut editors = SourceEditors::default();
        let id = editors
            .open("main", doc(1), None)
            .unwrap_or_else(|| panic!("open"));
        let texts: Vec<_> = (0..=BASES).map(|i| text(&format!("# {i}\n"))).collect();
        for (i, source) in (1..).zip(&texts) {
            editors.set_base(id, revision(i), Arc::clone(source));
        }
        assert!(
            editors
                .get(id, "main", revision(1))
                .is_some_and(|(_, base)| base.is_none()),
            "the oldest went"
        );
        for i in 2..=texts.len() as u64 {
            assert!(
                editors
                    .get(id, "main", revision(i))
                    .is_some_and(|(_, base)| base.is_some()),
                "{i}"
            );
        }
        editors.forget([doc(1)], []);
        assert!(
            editors
                .get(id, "main", revision(3))
                .is_some_and(|(_, base)| base.is_none()),
            "reloaded: no base"
        );
    }

    #[test]
    fn editors_end_with_their_window_and_document() {
        let mut editors = SourceEditors::default();
        let main = editors
            .open("main", doc(1), None)
            .unwrap_or_else(|| panic!("open"));
        let other = editors
            .open("editor-main-1", doc(1), None)
            .unwrap_or_else(|| panic!("open"));
        let gone = editors
            .open("main", doc(2), None)
            .unwrap_or_else(|| panic!("open"));
        editors.close(main, "editor-main-1");
        assert!(
            editors.get(main, "main", revision(1)).is_some(),
            "another window cannot close it"
        );
        editors.close_owner("editor-main-1");
        assert!(editors.get(other, "editor-main-1", revision(1)).is_none());
        assert!(
            editors.get(main, "main", revision(1)).is_some(),
            "other windows' editors stay"
        );
        assert_eq!(
            editors.open("editor-main-1", doc(1), None),
            None,
            "a late answer opens none"
        );
        editors.forget([], [doc(2)]);
        assert!(
            editors.get(gone, "main", revision(1)).is_none(),
            "its document went"
        );
        assert_ne!(
            editors.open("main", doc(1), Some(gone)),
            Some(gone),
            "its id is not used again"
        );
    }

    #[test]
    fn versions_name_one_text_each() {
        let mut editors = SourceEditors::default();
        let (a, b) = (text("# a\n"), text("# b\n"));
        assert_eq!(editors.version(doc(1), &a, revision(3)), revision(3));
        assert_eq!(
            editors.version(doc(1), &a, revision(5)),
            revision(3),
            "the same text"
        );
        assert_eq!(
            editors.version(doc(1), &b, revision(6)),
            revision(6),
            "a new text"
        );
        assert_eq!(
            editors.version(doc(1), &a, revision(4)),
            revision(4),
            "of an older snapshot"
        );
        assert_eq!(editors.version(doc(1), &b, revision(7)), revision(6));
        assert_eq!(editors.pending_version(doc(2), revision(2)), revision(2));
        assert_eq!(
            editors.pending_version(doc(2), revision(8)),
            revision(2),
            "pending: one version"
        );
        let weak = Arc::downgrade(&b);
        drop(b);
        assert!(weak.upgrade().is_none(), "the versions do not keep a text");
    }
}
