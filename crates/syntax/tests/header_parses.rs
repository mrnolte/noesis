//! Reading the header of a text in segments: what it parses. Alone in its test binary, as it counts the parses of
//! the whole process.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use syntax::{SyntaxLanguage, parse, set_segmenting, set_tree_budget};
use testkit::stages::Moment;

#[test]
fn reading_the_header_parses_only_the_segments_that_may_name_it() {
    let parses = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&parses);
    let _stages = testkit::stages::record_with(move |name, moment| {
        if name == "segment_parse" && moment == Moment::Start {
            counted.fetch_add(1, Ordering::Relaxed);
        }
    });
    let mut text = String::from(
        "@prefix ex: <http://example.org/> .\n\
         @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
         <http://example.org/o> a owl:Ontology .\n",
    );
    // Statements that may name the header, far apart: each is read alone.
    for i in 0..200 {
        let note = if i % 40 == 39 {
            " ;\n    ex:note \"imports\""
        } else {
            ""
        };
        text.push_str(&format!(
            "ex:c{i} a ex:Class ;\n    ex:label \"c{i}\"{note} .\n"
        ));
    }
    // The segmenting and the tree budget hold per thread: set on the thread that parses.
    set_segmenting(0, 1);
    set_tree_budget(0);
    let tree = parse(SyntaxLanguage::Turtle, text).unwrap_or_else(|e| panic!("{e}"));
    let before = parses.load(Ordering::Relaxed);
    assert!(before > 100, "{before} segments parsed");
    let header = tree.header();
    let during = parses.load(Ordering::Relaxed) - before;
    assert_eq!(header.ontology.as_deref(), Some("http://example.org/o"));
    assert!(during <= 16, "{during} segments parsed for the header");
}
