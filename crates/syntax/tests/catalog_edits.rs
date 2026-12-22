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
