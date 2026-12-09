//! The file `.noesis/suppressions.toml`: problems the user hid, by rule, file and place.
//! Versioned with the project, never part of an ontology.
//!
//! ```toml
//! [[suppress]]
//! rule = "prefix.unused"
//! file = "mfg.ttl"          # relative to the project folder
//! at = "prefix:prov"        # missing: the whole file for this rule
//! ```

use camino::Utf8Path;
use toml_edit::{DocumentMut, Item, Table, value};

use crate::document::{SettingsDocument, tables};
use crate::key::FileKey;
use crate::project::{SettingsError, read};

/// The file, relative to the project folder.
pub const SUPPRESSIONS: &str = ".noesis/suppressions.toml";

/// One hidden problem or kind of problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suppression {
    /// The rule id.
    pub rule: String,
    /// The file.
    pub file: FileKey,
    /// The place in the file, as the API names it (`prefix:prov`, `axiom:…`); `None`: every place.
    pub at: Option<String>,
}

fn syntax(root: &Utf8Path, message: &str) -> SettingsError {
    SettingsError::Syntax {
        path: root.join(SUPPRESSIONS),
        message: message.to_owned(),
    }
}

/// The suppressions of the project in `root`, in the order of the file; none without the file. Entries without
/// `rule` or `file` are left out.
pub fn read_suppressions(root: &Utf8Path) -> Result<Vec<Suppression>, SettingsError> {
    Ok(read(&root.join(SUPPRESSIONS))?
        .map(|doc| suppressions(root, &doc))
        .unwrap_or_default())
}

fn suppressions(root: &Utf8Path, doc: &DocumentMut) -> Vec<Suppression> {
    tables(doc.get("suppress"))
        .into_iter()
        .filter_map(|table| {
            let text = |key: &str| table.get(key).and_then(Item::as_str).map(str::to_owned);
            Some(Suppression {
                rule: text("rule")?,
                file: FileKey::of_entry(root, &text("file")?),
                at: text("at"),
            })
        })
        .collect()
}

/// The file with `suppression` added at the end (not twice), comments kept; plans the change without writing it.
pub fn with_suppression(
    root: &Utf8Path,
    suppression: &Suppression,
) -> Result<Vec<u8>, SettingsError> {
    let mut doc = SettingsDocument::open(&root.join(SUPPRESSIONS))?;
    if suppressions(root, doc.doc()).contains(suppression) {
        return Ok(doc.unchanged());
    }
    let mut table = Table::new();
    table.insert("rule", value(suppression.rule.as_str()));
    table.insert("file", value(suppression.file.as_str()));
    if let Some(at) = &suppression.at {
        table.insert("at", value(at.as_str()));
    }
    doc.tables_mut(&[], "suppress")?.push(table);
    Ok(doc.bytes())
}

/// The file without the entry `index` (as [`read_suppressions`] counts), comments kept; plans the change.
pub fn without_suppression(root: &Utf8Path, index: usize) -> Result<Vec<u8>, SettingsError> {
    let mut doc = SettingsDocument::open(&root.join(SUPPRESSIONS))?;
    let entries = doc
        .existing_tables_mut(&[], "suppress")?
        .ok_or_else(|| syntax(root, "there is no suppression to remove"))?;
    // Entries `read_suppressions` leaves out do not count; find the table of the index-th that it keeps.
    let at = (0..entries.len())
        .filter(|i| {
            entries.get(*i).is_some_and(|t| {
                t.get("rule").and_then(Item::as_str).is_some()
                    && t.get("file").and_then(Item::as_str).is_some()
            })
        })
        .nth(index)
        .ok_or_else(|| syntax(root, "there is no such suppression"))?;
    entries.remove(at);
    doc.prune(&["suppress"]);
    Ok(doc.bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use camino::Utf8PathBuf;
    use std::fs;

    fn root() -> (tempfile::TempDir, Utf8PathBuf) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = Utf8PathBuf::from_path_buf(dir.path().to_owned())
            .unwrap_or_else(|p| panic!("{}", p.display()));
        fs::create_dir_all(root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        (dir, root)
    }

    fn entry(root: &Utf8Path, rule: &str, at: Option<&str>) -> Suppression {
        Suppression {
            rule: rule.to_owned(),
            file: FileKey::of_entry(root, "mfg.ttl"),
            at: at.map(str::to_owned),
        }
    }

    #[test]
    fn suppressions_keep_comments_and_round_trip() {
        let (_dir, root) = root();
        assert!(read_suppressions(&root).unwrap_or_default().is_empty());
        let path = root.join(SUPPRESSIONS);
        let first = entry(&root, "prefix.unused", Some("prefix:prov"));
        fs::write(
            &path,
            "# why: legacy prefixes\n[[suppress]]\nrule = \"prefix.unused\"\nfile = \"mfg.ttl\"\nat = \"prefix:prov\"\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let second = entry(&root, "literal.no-language", None);
        let bytes = with_suppression(&root, &second).unwrap_or_else(|e| panic!("{e}"));
        fs::write(&path, &bytes).unwrap_or_else(|e| panic!("{e}"));
        let text = fs::read_to_string(&path).unwrap_or_default();
        assert!(
            text.starts_with("version = 1\n# why: legacy prefixes\n"),
            "{text}"
        );
        assert_eq!(
            read_suppressions(&root).unwrap_or_default(),
            [first.clone(), second.clone()]
        );
        // Twice changes nothing.
        let again = with_suppression(&root, &first).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(again, text.as_bytes());
        let bytes = without_suppression(&root, 0).unwrap_or_else(|e| panic!("{e}"));
        fs::write(&path, &bytes).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(read_suppressions(&root).unwrap_or_default(), [second]);
        let bytes = without_suppression(&root, 0).unwrap_or_else(|e| panic!("{e}"));
        let text = String::from_utf8(bytes).unwrap_or_default();
        assert!(!text.contains("suppress"), "{text}");
        assert!(without_suppression(&root, 5).is_err());
    }

    #[test]
    fn suppression_survives_backslashes_and_dot_segments() {
        let (_dir, root) = root();
        let path = root.join(SUPPRESSIONS);
        let absolute = root.join("a").join("b.ttl");
        fs::write(
            &path,
            format!(
                "[[suppress]]\nrule = 'r'\nfile = 'a/./b.ttl'\n\n\
                 [[suppress]]\nrule = 's'\nfile = '{absolute}'\n\n\
                 [[suppress]]\nrule = 't'\nfile = 'a\\b.ttl'\n"
            ),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let key = FileKey::of_entry(&root, "a/b.ttl");
        let read = read_suppressions(&root).unwrap_or_default();
        assert_eq!(read.len(), 3);
        assert!(read.iter().all(|s| s.file == key), "{read:?}");
        // Asked again in its own spelling, the entry is there already.
        let again = Suppression {
            rule: "r".to_owned(),
            file: key,
            at: None,
        };
        let bytes = with_suppression(&root, &again).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(bytes, fs::read(&path).unwrap_or_default());
    }
}
