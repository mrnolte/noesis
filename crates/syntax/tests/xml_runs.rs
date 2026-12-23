//! Highlighting and folding of XML texts: RDF/XML in the source view, OWL/XML and RDF/XML in code blocks.

use syntax::{Highlight, SnippetHint, SyntaxLanguage, highlight_snippet, parse};

fn corpus(path: &str) -> String {
    String::from_utf8(testkit::entry(path).read()).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn xml_runs_colour_rdf_xml_and_owl_xml() {
    let rdf = corpus("edge-cases/rdf/comments.rdf");
    let tree = parse(SyntaxLanguage::RdfXml, rdf.clone()).unwrap_or_else(|e| panic!("{e}"));
    let runs = tree.highlights().unwrap_or_else(|e| panic!("{e}"));
    assert!(runs.iter().any(|h| h.capture == "tag"), "{runs:?}");
    assert!(runs.iter().any(|h| h.capture == "comment"), "{runs:?}");
    assert!(
        runs.iter().any(|h| h.capture == "string.special.url"),
        "{runs:?}"
    );
    let owx = corpus("edge-cases/owx/comments.owx");
    let snippet =
        highlight_snippet(&owx, SnippetHint::Xml).unwrap_or_else(|| panic!("not colored"));
    assert!(
        snippet
            .highlights
            .iter()
            .any(|h| &owx[h.range.clone()] == "Declaration")
    );
}

#[test]
fn xml_runs_of_a_part_equal_those_of_the_whole_text() {
    let text = corpus("fetched/pizza/pizza.owl");
    let tree = parse(SyntaxLanguage::RdfXml, text.clone()).unwrap_or_else(|e| panic!("{e}"));
    let whole: Vec<Highlight> = tree.highlights().unwrap_or_else(|e| panic!("{e}"));
    let len = text.len();
    for (from, to) in [
        (0, 200),
        (len / 3, len / 3 + 500),
        (len / 2, len / 2 + 1),
        (len - 300, len),
    ] {
        let (from, to) = (text.floor_char_boundary(from), text.floor_char_boundary(to));
        let part = tree
            .highlights_in(from..to)
            .unwrap_or_else(|e| panic!("{e}"));
        let expected: Vec<&Highlight> = whole
            .iter()
            .filter(|h| h.range.start < to && from < h.range.end)
            .collect();
        assert_eq!(part.iter().collect::<Vec<_>>(), expected, "{from}..{to}");
    }
}

#[test]
fn rdf_xml_blocks_fold() {
    let text = corpus("edge-cases/rdf/comments.rdf");
    let tree = parse(SyntaxLanguage::RdfXml, text.clone()).unwrap_or_else(|e| panic!("{e}"));
    let folds = tree.folds().unwrap_or_else(|e| panic!("{e}"));
    assert!(!folds.is_empty());
    for fold in &folds {
        assert!(tree.blocks().iter().any(|b| b.range == *fold), "{fold:?}");
        assert!(text[fold.clone()].contains('\n'));
    }
}

#[test]
fn xml_runs_of_every_part_of_a_small_text_equal_those_of_the_whole_text() {
    let text = "<?xml version=\"1.0\"?>\n<!DOCTYPE rdf:RDF [<!-- don't ] --><!ENTITY ex \"http://e/\">]>\n\
                <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\">\n\
                <!-- ä -- comment -->\n\
                <rdf:Description rdf:about=\"&ex;Straße\">\n  <rdfs:label xml:lang=\"de\">Maß \u{1F600} &amp; <![CDATA[<x>]]></rdfs:label>\n\
                </rdf:Description>\n<rdf:Description rdf:about=\"&ex;B\"/>\n</rdf:RDF>\n";
    let tree = parse(SyntaxLanguage::RdfXml, text).unwrap_or_else(|e| panic!("{e}"));
    assert!(tree.errors().is_empty(), "{:?}", tree.errors());
    let whole = tree.highlights().unwrap_or_else(|e| panic!("{e}"));
    let bounds: Vec<usize> = (0..=text.len())
        .filter(|&i| text.is_char_boundary(i))
        .collect();
    for (i, &from) in bounds.iter().enumerate().step_by(3) {
        for &to in bounds[i..].iter().step_by(7) {
            let part = tree
                .highlights_in(from..to)
                .unwrap_or_else(|e| panic!("{e}"));
            let expected: Vec<&Highlight> = whole
                .iter()
                .filter(|h| h.range.start < to && from < h.range.end)
                .collect();
            assert_eq!(part.iter().collect::<Vec<_>>(), expected, "{from}..{to}");
        }
    }
}

#[test]
fn an_invalid_attribute_on_the_root_keeps_folds_and_colors() {
    let element = "<rdf:Description rdf:about=\"http://e/x\">\n<rdfs:label>x</rdfs:label></rdf:Description>\n";
    let text = |attrs: &str| {
        format!(
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
             xmlns:rdfs=\"http://www.w3.org/2000/01/rdf-schema#\" {attrs}>\n{}</rdf:RDF>\n",
            element.repeat(6 * 1024 * 1024 / element.len())
        )
    };
    let valid = text("xml:lang=\"pta\" rdf:x=\"&amp;\"");
    let tree = parse(SyntaxLanguage::RdfXml, valid.clone()).unwrap_or_else(|e| panic!("{e}"));
    assert!(tree.errors().is_empty(), "{:?}", tree.errors());
    let len = valid.len();
    let near_end = len - 200..len;
    let colors = tree
        .highlights_in(near_end.clone())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(colors.iter().any(|h| h.capture == "tag"));
    let folds = tree.folds().unwrap_or_else(|e| panic!("{e}"));
    for (invalid, at) in [
        (text("xml:lang=\"p.t\" rdf:x=\"&amp;\""), "p.t"),
        (text("xml:lang=\"pta\" bad:x=\"&amp;\""), "bad:x"),
        (text("xml:lang=\"pta\" xml:x=\"&nop;\""), "&nop;"),
    ] {
        assert_eq!(invalid.len(), len);
        let tree = parse(SyntaxLanguage::RdfXml, invalid.clone()).unwrap_or_else(|e| panic!("{e}"));
        let errors = tree.errors();
        assert_eq!(errors.len(), 1, "{at}: {errors:?}");
        assert_eq!(errors[0].range.start, invalid.find(at).unwrap(), "{at}");
        assert_eq!(
            tree.highlights_in(near_end.clone())
                .unwrap_or_else(|e| panic!("{e}")),
            colors,
            "{at}"
        );
        assert_eq!(
            tree.folds().unwrap_or_else(|e| panic!("{e}")),
            folds,
            "{at}"
        );
        // Still unreadable: no blocks to read or write, and reading fails.
        assert!(tree.blocks().is_empty(), "{at}");
        assert!(
            syntax::read_tolerant(SyntaxLanguage::RdfXml, invalid, &[]).is_err(),
            "{at}"
        );
    }

    // An ill-formed text is reported as such, even after an invalid attribute of the root.
    let ill_formed = "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xml:lang=\"p.t\">\n\
                      <rdf:Description rdf:about=\"http://e/x\">\n</rdf:RDF>\n";
    let tree = parse(SyntaxLanguage::RdfXml, ill_formed).unwrap_or_else(|e| panic!("{e}"));
    let errors = tree.errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].range.start > ill_formed.find("p.t").unwrap(),
        "{errors:?}"
    );
    assert!(tree.folds().unwrap_or_else(|e| panic!("{e}")).is_empty());
}

#[test]
fn a_part_far_from_any_node_element_stays_plain() {
    // Ill-formed (no end tag): the index knows no node element, so a part near the end has no anchor.
    let element =
        "<rdf:Description rdf:about=\"http://e/x\"><rdfs:label>x</rdfs:label></rdf:Description>\n";
    let text = format!(
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n{}<broken",
        element.repeat(6 * 1024 * 1024 / element.len())
    );
    let tree = parse(SyntaxLanguage::RdfXml, text.clone()).unwrap_or_else(|e| panic!("{e}"));
    let len = text.len();
    let near_start = tree.highlights_in(0..200).unwrap_or_else(|e| panic!("{e}"));
    assert!(near_start.iter().any(|h| h.capture == "tag"));
    let near_end = tree
        .highlights_in(len - 200..len)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(near_end.is_empty() || near_end.iter().all(|h| h.range.start >= len - 200));
}

#[test]
fn a_document_type_with_letters_beyond_ascii_is_coloured() {
    let text = "<!DOCTYPE r [<!ENTITY größe \"x\"> <!-- ü --> <?ä?>]>\n<r/>";
    let snippet =
        highlight_snippet(text, SnippetHint::Xml).unwrap_or_else(|| panic!("not colored"));
    assert!(
        snippet
            .highlights
            .iter()
            .any(|h| h.capture == "tag" && &text[h.range.clone()] == "r"),
        "{:?}",
        snippet.highlights
    );
}
