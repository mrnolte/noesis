//! Documents whose source text is still being mapped: the writer takes the
//! mapped text from a task and refuses commands on the document until then.

use std::sync::Arc;

use commands::{Command, Rejection, Writer};
use model::DocId;
use syntax::{PendingSource, SyntaxLanguage};

mod common;

use common::*;

const TEXT: &str = "@prefix : <http://example.org/> .\n\
                    @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                    @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                    <http://example.org/o> a owl:Ontology .\n\
                    :A a owl:Class .\n\
                    :B a owl:Class ;\n    rdfs:subClassOf :A .\n";

/// A writer with the document of [`TEXT`] added before its source text is mapped.
fn pending_document() -> (Writer, DocId, PendingSource) {
    let tree = syntax::parse(SyntaxLanguage::Turtle, TEXT).unwrap_or_else(|e| panic!("{e}"));
    let (parsed, pending) = syntax::read_tree_pending(tree, &[]).unwrap_or_else(|e| panic!("{e}"));
    let mut writer = Writer::new();
    let doc = writer.add_document_pending("o.ttl".into(), Default::default(), parsed, &pending);
    (writer, doc, pending)
}

/// Maps `pending` on the latest snapshot of `doc`, as the mapping task does, and hands the text to the writer.
fn attach(writer: &mut Writer, doc: DocId, pending: PendingSource) -> commands::ChangeSet {
    let snapshot = writer.snapshot();
    let version = Arc::clone(snapshot.document(doc).unwrap_or_else(|| panic!("no {doc}")));
    let components: Vec<Arc<model::Comp>> = version
        .store()
        .iter()
        .map(|(_, comp)| Arc::new(comp.clone()))
        .collect();
    let store = version.store();
    let text = pending
        .into_source_text(&components, |c| store.find(c), &|| false)
        .unwrap_or_else(|| panic!("not cancelled"));
    writer
        .attach_source(doc, &version, text)
        .unwrap_or_else(|| panic!("the text is attached"))
}

#[test]
fn source_is_attached_without_mapping_on_the_writer() {
    let (mut writer, doc, pending) = pending_document();
    assert!(writer.is_pending(doc));
    assert!(writer.sources().get(doc).is_none());
    // The prefixes of the text are in the model at once.
    let snapshot = writer.snapshot();
    let document = snapshot.document(doc).unwrap_or_else(|| panic!("no {doc}"));
    assert!(document.prefixes().get("rdfs").is_some());
    let before = writer.revision();

    let changed = attach(&mut writer, doc, pending);
    assert_eq!(changed.texts, [doc].into());
    assert!(writer.revision() > before);
    assert!(!writer.is_pending(doc));
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let source = sources.get(doc).unwrap_or_else(|| panic!("a source text"));
    assert_eq!(source.text().to_string(), TEXT);
    let store = snapshot
        .document(doc)
        .unwrap_or_else(|| panic!("no {doc}"))
        .store();
    for (key, comp) in store.iter() {
        assert!(source.has_spans(key), "no span for {comp:?}");
    }
    // Attaching is no undo step.
    assert_eq!(writer.undo_state().undo_len, 0);
}

#[test]
fn command_on_pending_source_is_rejected() {
    let (mut writer, doc, pending) = pending_document();
    let add = Command::AddComponent {
        doc,
        component: declare_class("C"),
    };
    assert_eq!(
        reject(&mut writer, vec![add.clone()]),
        Rejection::SourcePending(doc)
    );
    // Making it current changes no document and is fine.
    apply(
        &mut writer,
        vec![Command::SetCurrentOntology { doc: Some(doc) }],
    );

    // Planned while the text was pending, applied after it came: no conflict.
    let planned = tx(&writer, vec![add]);
    attach(&mut writer, doc, pending);
    let applied = writer.apply(planned).unwrap_or_else(|e| panic!("{e}"));
    assert!(applied.changed.texts.contains(&doc));
}

#[test]
fn attached_source_is_clean() {
    let (mut writer, doc, pending) = pending_document();
    attach(&mut writer, doc, pending);
    let dirty = |writer: &Writer| {
        writer
            .snapshot()
            .document(doc)
            .unwrap_or_else(|| panic!("no {doc}"))
            .dirty()
    };
    assert!(!dirty(&writer));
    apply(
        &mut writer,
        vec![Command::AddComponent {
            doc,
            component: declare_class("C"),
        }],
    );
    assert!(dirty(&writer));
    // Back to the text that was read: clean again.
    writer.undo().unwrap_or_else(|e| panic!("{e}"));
    assert!(!dirty(&writer));
}

#[test]
fn attaching_twice_or_to_another_version_is_refused() {
    let (mut writer, doc, pending) = pending_document();
    // The same text read again, to attach once more.
    let (_, _, again) = pending_document();
    let snapshot = writer.snapshot();
    let version = Arc::clone(snapshot.document(doc).unwrap_or_else(|| panic!("no {doc}")));
    attach(&mut writer, doc, pending);
    let components: Vec<Arc<model::Comp>> = version
        .store()
        .iter()
        .map(|(_, comp)| Arc::new(comp.clone()))
        .collect();
    let store = version.store();
    let text = again
        .into_source_text(&components, |c| store.find(c), &|| false)
        .unwrap_or_else(|| panic!("not cancelled"));
    assert!(writer.attach_source(doc, &version, text).is_none());
}
