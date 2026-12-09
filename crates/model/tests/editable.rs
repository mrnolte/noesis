//! Read-only documents.

use camino::Utf8PathBuf;
use model::{DocId, Document, Editable, LoadOptions, ReadOnly, ReadOnlyReason, load};

fn document(editable: Editable) -> Document {
    let parsed = match load(
        b"Prefix(:=<http://example.org/>)\nOntology(<http://example.org/o>\nDeclaration(Class(:A)))",
        &LoadOptions::default(),
    ) {
        Ok(parsed) => parsed,
        Err(err) => panic!("{err}"),
    };
    Document::from_parsed(
        DocId::from_raw(7),
        Utf8PathBuf::from("o.ofn"),
        editable,
        parsed,
    )
}

#[test]
fn each_reason_makes_read_only() {
    assert!(Editable::default().is_editable());
    assert_eq!(Editable::default().reasons().count(), 0);
    for reason in ReadOnlyReason::ALL {
        let editable = Editable::from_iter([reason]);
        assert!(!editable.is_editable(), "{reason:?}");
        assert_eq!(editable.reasons().collect::<Vec<_>>(), vec![reason]);
    }
}

#[test]
fn reasons_accumulate() {
    let mut editable = Editable::default();
    editable.insert(ReadOnlyReason::WriteProtected);
    editable.insert(ReadOnlyReason::OutsideProject);
    editable.insert(ReadOnlyReason::WriteProtected);
    assert_eq!(
        editable.reasons().collect::<Vec<_>>(),
        vec![
            ReadOnlyReason::OutsideProject,
            ReadOnlyReason::WriteProtected
        ]
    );
    // Lifting one reason keeps the document read-only while another applies.
    editable.remove(ReadOnlyReason::WriteProtected);
    assert!(!editable.is_editable());
    assert!(editable.contains(ReadOnlyReason::OutsideProject));
    assert!(!editable.contains(ReadOnlyReason::WriteProtected));
    editable.remove(ReadOnlyReason::OutsideProject);
    assert!(editable.is_editable());
}

#[test]
fn check_reports_doc_and_reasons() {
    assert_eq!(document(Editable::default()).check_editable(), Ok(()));
    let doc = document(Editable::from_iter([
        ReadOnlyReason::LockedBySetting,
        ReadOnlyReason::OutsideProject,
    ]));
    assert_eq!(
        doc.check_editable(),
        Err(ReadOnly {
            doc: DocId::from_raw(7),
            reasons: vec![
                ReadOnlyReason::OutsideProject,
                ReadOnlyReason::LockedBySetting
            ],
        })
    );
    // Read-only is enforced by the writer, not by the store: reloading must still change it.
    assert_eq!(doc.store().len(), 2);
}

#[test]
fn document_is_send_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Document>();
    assert_send_sync::<Editable>();
}
