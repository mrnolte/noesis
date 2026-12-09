//! Catalog fixes preserve comments and unrelated entries.

use syntax::{CatalogEdit, edit_catalog};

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
    assert!(renamed.contains("a.ttl"));
    let mapped = edit_catalog(
        &renamed,
        base,
        &CatalogEdit::Map {
            iri: "http://e/b".into(),
            target: "file:///p/b.ttl".into(),
        },
    )
    .expect("map");
    assert_eq!(
        syntax::read_catalog(&mapped, base)
            .expect("catalog")
            .entries
            .len(),
        2
    );
    assert!(edit_catalog(text, base, &CatalogEdit::Remove(text.len() + 1)).is_err());
}
