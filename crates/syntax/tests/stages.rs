//! The stages of loading and mapping a text in segments, as spans: what the load-time report breaks them into.

use syntax::{SyntaxLanguage, map_spans, parse, parse_for_loading, set_segmenting};

#[test]
fn loading_and_mapping_turtle_report_their_stages() {
    let stages = testkit::stages::record();
    let mut text = String::from("@prefix ex: <http://example.org/> .\n");
    for i in 0..40 {
        text.push_str(&format!("ex:c{i} a ex:Class ;\n    ex:label \"c{i}\" .\n"));
    }
    // The segmenting holds per thread: set on the thread that parses.
    set_segmenting(0, 1);
    parse_for_loading(SyntaxLanguage::Turtle, text.clone()).unwrap();
    map_spans(&parse(SyntaxLanguage::Turtle, text).unwrap(), &[]);
    let report = stages.report();
    for stage in [
        "segment_cut",
        "segment_parse",
        "segment_wait",
        "segment_admit",
        "turtle_load_text",
        "turtle_load_finish",
        "turtle_load_eval",
        "turtle_index_eval",
        "map_rdf",
        "block_facts",
    ] {
        assert!(
            report.contains(&format!("  {stage}: ")),
            "{stage} missing in:\n{report}"
        );
    }
}
