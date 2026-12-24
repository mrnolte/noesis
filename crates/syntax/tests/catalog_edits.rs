//! Catalog fixes preserve comments and unrelated entries.

use syntax::{CatalogEdit, CatalogEntryKind, edit_catalog};

/// The pairs of `uri` entries of `text`, as read back.
fn pairs(text: &str, base: &str) -> Vec<(String, String)> {
    syntax::read_catalog(text, base)
        .unwrap_or_else(|e| panic!("{e}"))
        .entries
        .into_iter()
        .filter_map(|entry| match entry.kind {
            CatalogEntryKind::Uri { name, uri } => Some((name, uri)),
            _ => None,
        })
        .collect()
}

#[test]
fn catalog_edits_preserve_structure_and_escape_values() {
    let text = "<c:catalog xmlns:c=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n<!-- keep -->\n<c:group>\n<c:uri name='http://e/a' uri='a.ttl'/>\n</c:group>\n</c:catalog>";
    let base = "file:///p/catalog-v001.xml";
    let offset = text.find("a.ttl").expect("target");
    let removed = edit_catalog(text, base, &CatalogEdit::Remove(offset)).expect("remove");
    assert!(removed.contains("<!-- keep -->"));
    assert!(
        syntax::read_catalog(&removed, base)
            .expect("catalog")
            .entries
            .is_empty()
    );
    let renamed = edit_catalog(
        text,
        base,
        &CatalogEdit::Rename {
            offset,
            iri: "http://e/a?x=1&y=2".into(),
        },
    )
    .expect("rename");
    // Read back: the new IRI, escaped in the text, with the target as it was.
    assert!(renamed.contains("http://e/a?x=1&amp;y=2"), "{renamed}");
    let a = (
        "http://e/a?x=1&y=2".to_owned(),
        "file:///p/a.ttl".to_owned(),
    );
    assert_eq!(pairs(&renamed, base), std::slice::from_ref(&a));
    let mapped = edit_catalog(
        &renamed,
        base,
        &CatalogEdit::Map {
            iri: "http://e/b".into(),
            target: "file:///p/b.ttl".into(),
        },
    )
    .expect("map");
    let b = ("http://e/b".to_owned(), "file:///p/b.ttl".to_owned());
    assert_eq!(pairs(&mapped, base), [a, b]);
    assert!(edit_catalog(text, base, &CatalogEdit::Remove(text.len() + 1)).is_err());
}

#[test]
fn an_edit_keeps_the_lines_of_the_file() {
    let base = "file:///p/catalog-v001.xml";
    let head = "<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n";
    let entry = |name: &str| format!("    <uri name=\"http://e/{name}\" uri=\"{name}.ttl\"/>\n");
    let text = format!("{head}{}{}</catalog>\n", entry("a"), entry("b"));
    let map = CatalogEdit::Map {
        iri: "http://e/a".into(),
        target: "file:///p/c.ttl".into(),
    };
    for end in ["\n", "\r\n"] {
        let of = |text: &str| text.replace('\n', end);
        let text = of(&text);
        let mapped = edit_catalog(&text, base, &map).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            !mapped
                .replace("\r\n", "")
                .contains(['\r', if end == "\n" { '\r' } else { '\n' }]),
            "{mapped:?}"
        );
        assert_eq!(mapped.lines().count(), text.lines().count(), "{mapped:?}");
        assert!(
            mapped.starts_with(&of(&format!("{head}{}", entry("b")))),
            "{mapped:?}"
        );
        assert!(
            mapped.lines().all(|line| !line.trim().is_empty()),
            "{mapped:?}"
        );
        assert_eq!(pairs(&mapped, base).len(), 2);
        let removed = edit_catalog(
            &text,
            base,
            &CatalogEdit::Remove(text.find("a.ttl").expect("a")),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(removed, of(&format!("{head}{}</catalog>\n", entry("b"))));
        // Beside something else on its line, only the entry goes.
        let beside = text.replacen("    <uri", "<!-- a --> <uri", 1);
        let removed = edit_catalog(
            &beside,
            base,
            &CatalogEdit::Remove(beside.find("a.ttl").expect("a")),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(removed.contains("<!-- a -->"), "{removed:?}");
        assert_eq!(removed.lines().count(), beside.lines().count());
    }
    // A catalog on one line stays one.
    let line = format!(
        "{}<uri name=\"http://e/a\" uri=\"a.ttl\"/></catalog>",
        head.trim()
    );
    let removed = edit_catalog(
        &line,
        base,
        &CatalogEdit::Remove(line.find("a.ttl").expect("a")),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(removed, format!("{}</catalog>", head.trim()));
}
