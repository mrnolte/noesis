//! Source texts next to the model: published at the same revision, prefixes of RDF formats
//! from the syntax tree.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use commands::{Command, Writer};
use model::{DocId, Format, LoadOptions};
use syntax::{LoadedSource, SyntaxLanguage};

mod common;

use common::*;

const TEXT: &str = "@prefix : <http://example.org/> .\n\
                    @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                    @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                    <http://example.org/o> a owl:Ontology .\n\
                    :A a owl:Class .\n\
                    :B a owl:Class ;\n    rdfs:subClassOf :A .\n";

fn turtle_document(writer: &mut Writer) -> DocId {
    let options = LoadOptions {
        format: Some(Format::Turtle),
        ..LoadOptions::default()
    };
    let parsed = match model::load(TEXT.as_bytes(), &options) {
        Ok(parsed) => parsed,
        Err(err) => panic!("{err}"),
    };
    let tree = match syntax::parse(SyntaxLanguage::Turtle, TEXT) {
        Ok(tree) => tree,
        Err(err) => panic!("{err}"),
    };
    let source = LoadedSource::new(tree, &parsed.components);
    writer.add_document_with_source("o.ttl".into(), Default::default(), parsed, source)
}

#[test]
fn sources_share_revision_with_model() {
    let mut writer = Writer::new();
    let doc = turtle_document(&mut writer);
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    assert_eq!(snapshot.revision(), sources.revision());
    let source = sources.get(doc).unwrap();
    let store = snapshot.document(doc).unwrap().store();
    for (key, comp) in store.iter() {
        assert!(!source.spans(key).is_empty(), "no span for {comp:?}");
    }
    let sub = store.find(&sub_class_of("B", "A")).unwrap();
    let block = &source.blocks()[source.spans(sub)[0].block];
    assert_eq!(
        &TEXT[block.range.clone()],
        ":B a owl:Class ;\n    rdfs:subClassOf :A ."
    );
    assert_eq!(source.keys_in_order().len(), store.len());

    // A reader never sees model and source texts of different revisions. It reads as fast as it can beside the writer
    // and reports every revision it had not seen.
    let snapshots = writer.snapshots();
    let done = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let reader = {
        let done = Arc::clone(&done);
        thread::spawn(move || {
            let mut last = None;
            while !done.load(Ordering::Acquire) {
                let (model, sources) = snapshots.latest_with_sources();
                assert_eq!(model.revision(), sources.revision());
                assert!(sources.get(doc).is_some());
                if last.replace(model.revision()) != Some(model.revision()) {
                    let _ = tx.send(model.revision());
                }
            }
        })
    };
    // The channel ends with the reader: one that failed stops the wait.
    let wait_for = |revision| while rx.recv().expect("the reader reads on") != revision {};
    wait_for(writer.revision());
    let add = |writer: &mut Writer, i: usize| {
        apply(
            writer,
            vec![Command::AddComponent {
                doc,
                component: declare_class(&format!("C{i}")),
            }],
        );
    };
    // Half-way the writer waits until the reader has the revision between the first change and the last.
    for i in 0..25 {
        add(&mut writer, i);
    }
    wait_for(writer.revision());
    for i in 25..50 {
        add(&mut writer, i);
    }
    done.store(true, Ordering::Release);
    reader.join().unwrap();
    // The last pair: both parts have the class added last.
    let (model, sources) = writer.snapshots().latest_with_sources();
    assert_eq!(model.revision(), writer.revision());
    assert_eq!(sources.revision(), writer.revision());
    assert_eq!(writer.sources().revision(), writer.revision());
    let store = model.document(doc).unwrap().store();
    let added = store.find(&declare_class("C49")).unwrap();
    let source = sources.get(doc).unwrap();
    let block = &source.blocks()[source.spans(added)[0].block];
    assert!(source.text().slice(block.range.clone()).contains("C49"));
}

#[test]
fn turtle_prefixes_come_from_the_source() {
    let mut writer = Writer::new();
    let doc = turtle_document(&mut writer);
    let snapshot = writer.snapshot();
    let prefixes = snapshot.document(doc).unwrap().prefixes();
    assert_eq!(prefixes.get(""), Some("http://example.org/"));
    assert_eq!(
        prefixes.get("rdfs"),
        Some("http://www.w3.org/2000/01/rdf-schema#")
    );
    assert_eq!(prefixes.len(), 3);
}

#[test]
fn documents_without_source_have_none() {
    let mut writer = Writer::new();
    let doc = writer.add_document("a.ofn".into(), Default::default(), ontology(1, &["A"]));
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    assert!(snapshot.document(doc).is_some());
    assert!(sources.get(doc).is_none());
}
