//! What follows a block across edits keys on its version, not on its place: a block edited twice must not look
//! like the version before.

use commands::Writer;
use model::DocId;
use syntax::{SyntaxLanguage, TextEdit};

fn open(text: &str) -> (Writer, DocId) {
    let (parsed, loaded) =
        syntax::read_tolerant(SyntaxLanguage::Turtle, text, &[]).unwrap_or_else(|e| panic!("{e}"));
    let mut writer = Writer::new();
    let doc = writer.add_document_with_source("o.ttl".into(), Default::default(), parsed, loaded);
    (writer, doc)
}

/// Types `new` in place of the first `old` in the text of `doc`.
fn edit(writer: &mut Writer, doc: DocId, old: &str, new: &str) {
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let text = sources
        .get(doc)
        .map(|source| source.text().to_string())
        .unwrap_or_default();
    let at = text
        .find(old)
        .unwrap_or_else(|| panic!("{old} not in {text}"));
    let tx = commands::plan_input(
        &snapshot,
        &sources,
        doc,
        vec![TextEdit {
            range: at..at + old.len(),
            text: new.into(),
        }],
        &[],
        "Typing",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    writer.apply(tx).unwrap_or_else(|e| panic!("{e}"));
}

fn residual(writer: &Writer, doc: DocId) -> String {
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let document = snapshot
        .document(doc)
        .unwrap_or_else(|| panic!("no document"));
    let triples = sources
        .get(doc)
        .map(|source| source.residual_triples(document))
        .unwrap_or_else(|| panic!("no source"));
    format!(
        "{:?}",
        triples.iter().map(|t| &t.triple).collect::<Vec<_>>()
    )
}

#[test]
fn residual_cache_follows_repeated_edits() {
    let (mut writer, doc) = open("@prefix : <http://e/> .\n:A :p :B .\n");
    edit(&mut writer, doc, ":B", ":C");
    assert!(residual(&writer, doc).contains("http://e/C"));
    edit(&mut writer, doc, ":C", ":D");
    let cached = residual(&writer, doc);
    assert!(cached.contains("http://e/D"), "{cached}");
    assert!(!cached.contains("http://e/C"), "{cached}");
}

#[test]
fn changed_keys_report_moved_order_key() {
    let (mut writer, doc) = open(
        "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n:A a owl:Class .\n",
    );
    edit(&mut writer, doc, ":A a", ":A  a");
    let old = writer
        .sources()
        .get(doc)
        .cloned()
        .unwrap_or_else(|| panic!("no source"));
    let key = old
        .keys_in_order()
        .into_iter()
        .find(|key| {
            writer
                .snapshot()
                .document(doc)
                .and_then(|d| d.store().get(*key).cloned())
                .is_some_and(|c| matches!(c.component, model::Component::DeclareClass(_)))
        })
        .unwrap_or_else(|| panic!("no declaration"));
    edit(&mut writer, doc, ":A  a", ":A   a");
    let new = writer
        .sources()
        .get(doc)
        .cloned()
        .unwrap_or_else(|| panic!("no source"));
    assert_ne!(old.order_key(key), new.order_key(key));
    assert!(new.changed_keys(&old).contains(&key));
}

#[test]
fn residual_triples_from_the_mapping_equal_a_fresh_reading() {
    // The mapping finds the statements without an axiom while it maps; the check takes them from there. They are the
    // ones a reading of the text finds afresh.
    let entries: Vec<testkit::Entry> = testkit::manifest()
        .into_iter()
        .filter(|e| {
            e.group == testkit::Group::Small
                && matches!(e.format.as_str(), "turtle" | "rdfxml")
                && !e.is_copy()
        })
        .collect();
    testkit::require_present(&entries);
    let mut compared = 0;
    for entry in &entries {
        let language = if entry.format == "turtle" {
            SyntaxLanguage::Turtle
        } else {
            SyntaxLanguage::RdfXml
        };
        let Ok(text) = String::from_utf8(entry.read()) else {
            continue;
        };
        let Ok((parsed, loaded)) = syntax::read_tolerant(language, text, &[]) else {
            continue;
        };
        let mut writer = Writer::new();
        let doc = writer.add_document_with_source("o".into(), Default::default(), parsed, loaded);
        let (snapshot, sources) = writer.snapshots().latest_with_sources();
        let document = snapshot
            .document(doc)
            .unwrap_or_else(|| panic!("no document"));
        let source = sources.get(doc).unwrap_or_else(|| panic!("no source"));
        assert!(
            source.residual_known(document),
            "{entry}: not found by the mapping"
        );
        let show = |triples: Vec<syntax::ResidualTriple>| {
            triples
                .iter()
                .map(|t| {
                    format!(
                        "{:?} {:?} {:?} {:?}",
                        t.triple, t.statement, t.predicate, t.object
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            show(source.residual_triples(document)),
            show(source.residual_triples_afresh(document)),
            "{entry}"
        );
        compared += 1;
    }
    assert!(compared >= 10, "only {compared} files compared");
}

#[test]
fn residual_triples_after_edits_equal_a_fresh_reading() {
    // After inputs, the blocks the mapping knew keep their triples and the changed ones are read again: together
    // they are what a reading of the whole text finds.
    let (mut writer, doc) = open(
        "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n:A a owl:Class .\n:A :p :B .\n_:x :q :C .\n:D :r [ :s :E ] .\n:F :t :G .\n",
    );
    edit(&mut writer, doc, ":B", ":H");
    edit(&mut writer, doc, ":t :G", ":t :G ; :u :I");
    edit(&mut writer, doc, ":D :r", ":D a owl:Class .\n:D :r");
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let document = snapshot
        .document(doc)
        .unwrap_or_else(|| panic!("no document"));
    let source = sources.get(doc).unwrap_or_else(|| panic!("no source"));
    let show = |triples: Vec<syntax::ResidualTriple>| {
        triples
            .iter()
            .map(|t| {
                format!(
                    "{:?} {:?} {:?} {:?}",
                    t.triple, t.statement, t.predicate, t.object
                )
            })
            .collect::<Vec<_>>()
    };
    let cached = show(source.residual_triples(document));
    assert!(
        cached.iter().any(|t| t.contains("http://e/H")),
        "{cached:?}"
    );
    assert_eq!(cached, show(source.residual_triples_afresh(document)));
}

/// The residual triples of `doc` with their places; `afresh` past the cache.
fn located(writer: &Writer, doc: DocId, afresh: bool) -> Vec<String> {
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let document = snapshot
        .document(doc)
        .unwrap_or_else(|| panic!("no document"));
    let source = sources.get(doc).unwrap_or_else(|| panic!("no source"));
    let triples = if afresh {
        source.residual_triples_afresh(document)
    } else {
        source.residual_triples(document)
    };
    triples
        .iter()
        .map(|t| {
            format!(
                "{:?} {:?} {:?} {:?}",
                t.triple, t.statement, t.predicate, t.object
            )
        })
        .collect()
}

#[test]
fn residual_triples_follow_what_other_blocks_decide() {
    // Whether a statement gives an axiom also depends on other blocks: on the declaration of its predicate, and for
    // a blank node on who refers to it. The block itself keeps its text through every step.
    const HEAD: &str = "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n";
    let cases = [
        (
            ":A a owl:Class .\n:A :p :B .\n",
            ":p a owl:AnnotationProperty .\n",
        ),
        (
            ":i a owl:NamedIndividual .\n:i :p :j .\n",
            ":p a owl:ObjectProperty .\n",
        ),
        (
            "_:x a owl:Class .\n_:x owl:unionOf ( :A :B ) .\n:A a owl:Class .\n",
            ":A <http://www.w3.org/2000/01/rdf-schema#subClassOf> _:x .\n",
        ),
        (
            "_:x :q :C .\n:q a owl:AnnotationProperty .\n",
            ":D :q _:x .\n",
        ),
    ];
    for (rest, other) in cases {
        let (mut writer, doc) = open(&format!("{HEAD}{rest}# end\n{other}"));
        for (old, new) in [
            (format!("# end\n{other}"), "# end\n".to_owned()),
            ("# end\n".to_owned(), format!("# end\n{other}")),
            (format!("# end\n{other}"), "# end\n".to_owned()),
        ] {
            let cached = located(&writer, doc, false);
            assert_eq!(cached, located(&writer, doc, true), "{rest}{other}");
            edit(&mut writer, doc, &old, &new);
            let cached = located(&writer, doc, false);
            assert_eq!(
                cached,
                located(&writer, doc, true),
                "{rest}{other}{old} -> {new}"
            );
        }
    }
}
