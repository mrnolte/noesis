//! Local fixes of the Turtle grammar (`grammars/turtle/UPSTREAM.md`): each valid construct parses without error nodes
//! and reads to what Horned-OWL reads from the whole text; an invalid one is a syntax error, as for Horned-OWL.

use std::collections::BTreeSet;

use model::{Comp, LoadOptions, ParsedOntology};
use syntax::{BlockKind, SyntaxLanguage, parse, read_tolerant};

fn horned(text: &str) -> Result<ParsedOntology, model::LoadError> {
    model::load(
        text.as_bytes(),
        &LoadOptions {
            format: Some(model::Format::Turtle),
            ..LoadOptions::default()
        },
    )
}

/// Asserts that `text` parses without error nodes and reads tolerantly to what Horned-OWL reads; returns that.
fn assert_reads_like_horned(text: &str) -> Vec<std::sync::Arc<Comp>> {
    let tree = match parse(SyntaxLanguage::Turtle, text) {
        Ok(tree) => tree,
        Err(err) => panic!("{err}"),
    };
    assert_eq!(tree.errors(), vec![]);
    let strict = match horned(text) {
        Ok(parsed) => parsed,
        Err(err) => panic!("{err}"),
    };
    let (tolerant, loaded) = match read_tolerant(SyntaxLanguage::Turtle, text, &[]) {
        Ok(read) => read,
        Err(err) => panic!("{err}"),
    };
    assert!(loaded.broken().is_empty());
    let set = |components: &[std::sync::Arc<Comp>]| -> BTreeSet<String> {
        components.iter().map(|c| format!("{c:?}")).collect()
    };
    assert_eq!(set(&tolerant.components), set(&strict.components));
    strict.components
}

#[test]
fn keyword_named_prefix_or_local_name_is_no_error() {
    let text = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                @prefix : <http://e/#> .\n\
                @prefix base: <http://e/base#> .\n\
                @prefix prefix: <http://e/prefix#> .\n\
                @prefix BASE: <http://e/BASE#> .\n\
                @prefix a: <http://e/a#> .\n\
                @prefix true: <http://e/true#> .\n\
                @prefix false: <http://e/false#> .\n\
                @prefix GRAPH: <http://e/graph#> .\n\
                <http://e/o> a owl:Ontology .\n\
                base:X a owl:Class .\n\
                prefix:X a owl:Class .\n\
                BASE:X a owl:Class .\n\
                a:X a owl:Class .\n\
                true:X a owl:Class .\n\
                false:X a owl:Class .\n\
                GRAPH:X a owl:Class .\n\
                :a a owl:Class .\n\
                :true a owl:Class .\n\
                :BASE a owl:Class .\n\
                a:p a owl:ObjectProperty .\n\
                base:X a:p true:X .\n";
    let components = assert_reads_like_horned(text);
    assert_eq!(components.len(), 13, "{components:#?}");
}

/// `@prefixrdf`, `@prefix-x` and `@baseex` are language tags, not a directive keyword and a name: a syntax error at
/// a statement start, as for Horned-OWL. A glued `@prefix` and a stray tag break only their own line.
#[test]
fn directive_keyword_glued_to_a_name_is_an_error() {
    let head = "@prefix : <http://e/> .\n";
    for (directive, own_line) in [
        (
            "@prefixrdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n",
            true,
        ),
        ("@prefix-x: <http://e/x#> .\n", true),
        ("@foo .\n", true),
        // The parser recovers by taking `<http://e/> .` as the start of a statement.
        ("@baseex <http://e/> .\n", false),
    ] {
        let text = format!("{head}{directive}:s :p :o .\n:g {{ :s :p :o }}\n");
        let tree = match parse(SyntaxLanguage::Turtle, text.clone()) {
            Ok(tree) => tree,
            Err(err) => panic!("{err}"),
        };
        let line = head.len()..head.len() + directive.len();
        let errors = tree.errors();
        assert!(
            errors.iter().any(|e| line.contains(&e.range.start)),
            "{directive}: {errors:?}"
        );
        assert!(horned(&text).is_err(), "{directive}");
        if !own_line {
            continue;
        }
        for error in &errors {
            assert!(
                line.start <= error.range.start && error.range.end <= line.end,
                "{directive}: {errors:?}"
            );
        }
        let next = tree
            .blocks()
            .into_iter()
            .find(|b| b.range.start >= line.end)
            .map(|b| (b.kind, text[b.range].to_owned()));
        assert_eq!(
            next,
            Some((BlockKind::Statement, ":s :p :o .".to_owned())),
            "{directive}"
        );
    }
}

// A language tag spelled like a directive keyword is a language tag; `@prefix:` declares the empty prefix.
#[test]
fn language_tag_spelled_like_a_directive_is_no_error() {
    let text = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                @prefix: <http://e/> .\n\
                @base<http://e/> .\n\
                <http://e/o> a owl:Ontology .\n\
                :C a owl:Class ;\n    \
                rdfs:label \"x\"@prefix, \"y\"@base, \"z\"@prefix-de .\n";
    let components = assert_reads_like_horned(text);
    assert_eq!(components.len(), 5, "{components:#?}");
}

/// A line break in a short string literal is a syntax error, as for Horned-OWL; it breaks only its statement.
#[test]
fn line_break_in_short_string_is_an_error() {
    let head = "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n";
    let tail = "<http://e/b> rdfs:label \"b\" .\n";
    for (statement, own_statement) in [
        ("<http://e/a> rdfs:label \"x\ny\"@en .\n", true),
        ("<http://e/a> rdfs:label \"x\r\ny\" .\n", true),
        ("<http://e/a> rdfs:label \"x\ry\" .\n", true),
        ("<http://e/a> rdfs:label 'x\ny' .\n", true),
        // The parser recovers by taking the closing quote as the opening one of a literal reaching into the next
        // statement.
        ("<http://e/a> rdfs:label \"x\n\" .\n", false),
    ] {
        let text = format!("{head}{statement}{tail}");
        let tree = match parse(SyntaxLanguage::Turtle, text.clone()) {
            Ok(tree) => tree,
            Err(err) => panic!("{err}"),
        };
        let line = head.len()..head.len() + statement.len();
        let errors = tree.errors();
        assert!(
            errors.iter().any(|e| line.contains(&e.range.start)),
            "{statement:?}: {errors:?}"
        );
        assert!(horned(&text).is_err(), "{statement:?}");
        if !own_statement {
            continue;
        }
        let (read, _) = match read_tolerant(SyntaxLanguage::Turtle, text.clone(), &[]) {
            Ok(read) => read,
            Err(err) => panic!("{err}"),
        };
        let labels: Vec<String> = read
            .components
            .iter()
            .map(|c| format!("{c:?}"))
            .filter(|c| c.contains("AnnotationAssertion"))
            .collect();
        assert_eq!(labels.len(), 1, "{statement:?}: {labels:#?}");
        assert!(labels[0].contains("http://e/b"), "{statement:?}");
    }
}

/// White space, `#` and line breaks (in long literals) inside a string literal belong to its value.
#[test]
fn string_content_is_not_white_space_or_comment() {
    let text = "@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
                @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
                <http://e/o> a owl:Ontology .\n\
                <http://e/C> a owl:Class ;\n    \
                rdfs:label \"a # b\", ' c  d ', \"\\t\\\" \\u0041\" ;\n    \
                rdfs:comment \"\"\"x # y\n  z \"\" \"\"\"@en, '''p\r\n # q'''@de .\n";
    let components = assert_reads_like_horned(text);
    let values: BTreeSet<String> = components
        .iter()
        .map(|c| format!("{c:?}"))
        .filter(|c| c.contains("AnnotationAssertion"))
        .collect();
    let all = values.into_iter().collect::<Vec<_>>().join("\n");
    for value in [
        "\"a # b\"",
        "\" c  d \"",
        "\"\\t\\\" A\"",
        "\"x # y\\n  z \\\"\\\" \"",
        "\"p\\r\\n # q\"",
    ] {
        assert!(all.contains(value), "{value} not in\n{all}");
    }
}

#[test]
fn keywords_stay_keywords() {
    let text = "@prefix : <http://e/> .\n\
                BASE <http://e/>\n\
                PREFIX x: <http://e/x#>\n\
                base <http://e/>\n\
                prefix y: <http://e/y#>\n\
                :s a :C ; :p true, false .\n\
                :s a<http://e/C> ; :p 1.5, -2.0e3, :a.\n\
                :t a[ :p :o ] .\n\
                GRAPH :g { :s :p :o }\n";
    let tree = match parse(SyntaxLanguage::Turtle, text) {
        Ok(tree) => tree,
        Err(err) => panic!("{err}"),
    };
    assert_eq!(tree.errors(), vec![]);
    insta::assert_snapshot!("keywords", tree.to_sexp());
}
