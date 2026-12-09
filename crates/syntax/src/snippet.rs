//! Highlighting of code in literals: the same highlighting as the source view, for pieces of code that are rarely whole
//! documents.
//!
//! A piece is tried as each language its fence allows, in steps: Manchester Syntax as a document, as frames (an
//! imagined `Ontology:` before them) and as an expression (in an imagined frame), Turtle as a document, Functional
//! Syntax as a document, as axioms (an imagined `Ontology(` before them) and as an expression (in an imagined
//! `SubClassOf(`). The imagined
//! text is parsed, never shown; positions are given back in the piece. The candidate with the smallest share of text
//! in error wins, Manchester on a tie; above [`MAX_ERROR_SHARE`] the piece stays plain. Text in error stays uncolored:
//! a literal is no source that has to be right.

use std::ops::Range;

use crate::{Highlight, SyntaxErrorKind, SyntaxLanguage, parse};

/// The largest share of a piece's bytes in error that still colors it.
pub(crate) const MAX_ERROR_SHARE: f64 = 0.25;

/// The longest piece that is colored, in bytes: each piece is parsed up to four times whenever its literal is read, so
/// a longer one stays plain.
pub(crate) const MAX_SNIPPET_BYTES: usize = 16 * 1024;

/// The languages a code block may be in, from the language its fence names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnippetHint {
    /// `omn`, `manchester`.
    Manchester,
    /// `ttl`, `turtle`.
    Turtle,
    /// `ofn`, `functional`.
    Functional,
    /// `owx`, `rdf`, `rdfxml`, `xml`: RDF/XML and OWL/XML, colored as XML markup (the snippet's language is
    /// RDF/XML for both).
    Xml,
    /// `owl`: any language the syntax layer colors as source; not XML, which only its own fences name.
    Owl,
}

impl SnippetHint {
    /// The hint of the fence language `lang` (case does not matter); `None` for a language that is not colored.
    pub fn of_fence(lang: &str) -> Option<SnippetHint> {
        match lang.to_ascii_lowercase().as_str() {
            "omn" | "manchester" => Some(SnippetHint::Manchester),
            "ttl" | "turtle" => Some(SnippetHint::Turtle),
            "ofn" | "functional" => Some(SnippetHint::Functional),
            "owx" | "rdf" | "rdfxml" | "xml" => Some(SnippetHint::Xml),
            "owl" => Some(SnippetHint::Owl),
            _ => None,
        }
    }

    fn languages(self) -> &'static [SyntaxLanguage] {
        match self {
            SnippetHint::Manchester => &[SyntaxLanguage::Manchester],
            SnippetHint::Turtle => &[SyntaxLanguage::Turtle],
            SnippetHint::Functional => &[SyntaxLanguage::Functional],
            SnippetHint::Xml => &[],
            SnippetHint::Owl => &[
                SyntaxLanguage::Manchester,
                SyntaxLanguage::Turtle,
                SyntaxLanguage::Functional,
            ],
        }
    }
}

/// A piece of code as one language reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snippet {
    /// The language chosen.
    pub language: SyntaxLanguage,
    /// The highlighted ranges, in bytes of the piece, in text order; none in text in error.
    pub highlights: Vec<Highlight>,
}

/// The text imagined before and after a piece, per step of a language.
fn frames(language: SyntaxLanguage) -> &'static [(&'static str, &'static str)] {
    match language {
        SyntaxLanguage::Manchester => &[
            ("", ""),
            ("Ontology:\n", ""),
            ("Ontology:\nClass: X\n    SubClassOf: ", ""),
        ],
        SyntaxLanguage::Turtle => &[("", "")],
        SyntaxLanguage::Functional => &[
            ("", ""),
            ("Ontology(\n", "\n)"),
            ("Ontology(\nSubClassOf(owl:Thing ", "))"),
        ],
        SyntaxLanguage::RdfXml => &[],
    }
}

/// `text` highlighted as the language of `hint` that reads it best; `None` when none reads it well enough.
pub fn highlight_snippet(text: &str, hint: SnippetHint) -> Option<Snippet> {
    if text.trim().is_empty() || text.len() > MAX_SNIPPET_BYTES {
        return None;
    }
    if hint == SnippetHint::Xml {
        // Markup is colored as it is lexed; a piece without a tag is no XML.
        let highlights = crate::xml_runs::runs(text, 0, &(0..text.len()));
        return highlights
            .iter()
            .any(|h| h.capture == "tag")
            .then_some(Snippet {
                language: SyntaxLanguage::RdfXml,
                highlights,
            });
    }
    let mut best: Option<(f64, Snippet)> = None;
    for &language in hint.languages() {
        for (before, after) in frames(language) {
            let Some((share, snippet)) = candidate(text, language, before, after) else {
                continue;
            };
            if best.as_ref().is_none_or(|(least, _)| share < *least) {
                best = Some((share, snippet));
            }
        }
    }
    best.filter(|(share, _)| *share <= MAX_ERROR_SHARE)
        .map(|(_, snippet)| snippet)
}

/// `text` between `before` and `after`, read as `language`: the share of its bytes in error (a missing token counts
/// as one byte) and its highlighting outside the errors.
fn candidate(
    text: &str,
    language: SyntaxLanguage,
    before: &str,
    after: &str,
) -> Option<(f64, Snippet)> {
    let piece = before.len()..before.len() + text.len();
    let tree = parse(language, format!("{before}{text}{after}")).ok()?;
    let mut wrong = 0usize;
    let mut errors: Vec<Range<usize>> = Vec::new();
    for error in tree.errors() {
        match error.kind {
            SyntaxErrorKind::Missing(_) => {
                // At the piece's start it is the piece's: every imagined frame ends with a whole token.
                if piece.contains(&error.range.start) || error.range.start == piece.end {
                    wrong += 1;
                }
            }
            SyntaxErrorKind::Error => {
                let start = error.range.start.max(piece.start);
                let end = error.range.end.min(piece.end);
                if start < end {
                    wrong += end - start;
                    errors.push(start..end);
                }
            }
        }
    }
    let highlights = tree
        .highlights()
        .ok()?
        .into_iter()
        .filter(|h| {
            h.range.start >= piece.start && h.range.end <= piece.end && h.range.start < h.range.end
        })
        .filter(|h| {
            !errors
                .iter()
                .any(|e| e.start < h.range.end && h.range.start < e.end)
        })
        .map(|h| Highlight {
            range: h.range.start - piece.start..h.range.end - piece.start,
            capture: h.capture,
        })
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let share = wrong as f64 / text.len() as f64;
    Some((
        share,
        Snippet {
            language,
            highlights,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The language chosen for `text` and the highlighted pieces as `capture text`.
    fn colored(text: &str, hint: SnippetHint) -> Option<(SyntaxLanguage, Vec<String>)> {
        highlight_snippet(text, hint).map(|s| {
            let runs = s
                .highlights
                .iter()
                .map(|h| format!("{} {}", h.capture, &text[h.range.clone()]))
                .collect();
            (s.language, runs)
        })
    }

    fn has(runs: &[String], run: &str) -> bool {
        runs.iter().any(|r| r == run)
    }

    #[test]
    fn a_manchester_document_is_colored_as_manchester() {
        let text =
            "Prefix: : <http://e/>\nOntology: <http://e/o>\nClass: :Pizza\n    SubClassOf: :Food\n";
        let (language, runs) =
            colored(text, SnippetHint::Owl).unwrap_or_else(|| panic!("not colored"));
        assert_eq!(language, SyntaxLanguage::Manchester);
        assert!(runs.iter().any(|r| r.ends_with(" Class:")), "{runs:?}");
    }

    #[test]
    fn frames_without_an_ontology_header_are_colored() {
        let text = "Class: Pizza\n    SubClassOf: hasTopping some Cheese\n";
        let (language, runs) =
            colored(text, SnippetHint::Owl).unwrap_or_else(|| panic!("not colored"));
        assert_eq!(language, SyntaxLanguage::Manchester);
        assert!(runs.iter().any(|r| r.ends_with(" SubClassOf:")), "{runs:?}");
    }

    #[test]
    fn an_expression_is_colored_in_an_imagined_frame() {
        let text = "hasTopping some Cheese";
        let (language, runs) =
            colored(text, SnippetHint::Manchester).unwrap_or_else(|| panic!("not colored"));
        assert_eq!(language, SyntaxLanguage::Manchester);
        assert!(runs.iter().any(|r| r.ends_with(" some")), "{runs:?}");
        // Nothing of the imagined frame comes along.
        assert!(
            !runs
                .iter()
                .any(|r| r.contains("Class:") || r.contains("Ontology:")),
            "{runs:?}"
        );
    }

    #[test]
    fn turtle_without_prefixes_is_colored_as_turtle() {
        let text = ":Pizza a owl:Class ;\n    rdfs:subClassOf :Food .\n";
        let (language, runs) =
            colored(text, SnippetHint::Owl).unwrap_or_else(|| panic!("not colored"));
        assert_eq!(language, SyntaxLanguage::Turtle);
        assert!(!runs.is_empty());
        assert_eq!(
            colored(text, SnippetHint::Turtle).map(|c| c.0),
            Some(SyntaxLanguage::Turtle)
        );
    }

    #[test]
    fn a_mostly_right_piece_is_colored_and_its_errors_are_not() {
        let text = "Class: Pizza\n    SubClassOf: hasTopping some Cheese\nClass: Base\n    SubClassOf: Food )\n";
        let snippet = highlight_snippet(text, SnippetHint::Manchester)
            .unwrap_or_else(|| panic!("not colored"));
        // Read as frames: the errors in positions of the piece.
        let before = "Ontology:\n".len();
        let errors: Vec<Range<usize>> =
            parse(SyntaxLanguage::Manchester, format!("Ontology:\n{text}"))
                .unwrap_or_else(|e| panic!("{e}"))
                .errors()
                .into_iter()
                .map(|e| e.range.start - before..e.range.end - before)
                .collect();
        assert!(!errors.is_empty());
        assert!(
            snippet
                .highlights
                .iter()
                .any(|h| &text[h.range.clone()] == "SubClassOf:")
        );
        for h in &snippet.highlights {
            assert!(
                !errors
                    .iter()
                    .any(|e| e.start < h.range.end && h.range.start < e.end),
                "{h:?} in an error"
            );
        }
    }

    #[test]
    fn functional_snippets_are_coloured() {
        let document =
            "Prefix(:=<http://e/>)\nOntology(<http://e/o>\nSubClassOf(:Pizza :Food)\n)\n";
        let axioms = "SubClassOf(:Pizza ObjectSomeValuesFrom(:hasTopping :Cheese))\nDeclaration(Class(:Pizza))\n";
        let expression = "ObjectSomeValuesFrom(:hasTopping :Cheese)";
        for text in [document, axioms, expression] {
            let (language, runs) = colored(text, SnippetHint::Functional)
                .unwrap_or_else(|| panic!("not colored: {text}"));
            assert_eq!(language, SyntaxLanguage::Functional);
            assert!(
                runs.iter()
                    .any(|r| r.starts_with("keyword ") || r.starts_with("operator ")),
                "{text}: {runs:?}"
            );
            assert!(
                !runs
                    .iter()
                    .any(|r| r.contains("Ontology(") && !text.contains("Ontology(")),
                "{runs:?}"
            );
        }
        let (language, _) =
            colored(axioms, SnippetHint::Owl).unwrap_or_else(|| panic!("not colored"));
        assert_eq!(language, SyntaxLanguage::Functional);
    }

    #[test]
    fn xml_snippets_are_coloured_and_prose_is_not() {
        let text = "<SubClassOf><Class IRI=\"#A\"/><Class IRI=\"#B\"/></SubClassOf>";
        let (language, runs) =
            colored(text, SnippetHint::Xml).unwrap_or_else(|| panic!("not colored"));
        assert_eq!(language, SyntaxLanguage::RdfXml);
        assert!(runs.iter().any(|r| r == "tag SubClassOf"), "{runs:?}");
        assert!(
            runs.iter().any(|r| r == "string.special.url \"#A\""),
            "{runs:?}"
        );
        assert_eq!(colored("a sentence & more", SnippetHint::Xml), None);
    }

    #[test]
    fn a_piece_the_grammar_cannot_place_at_all_stays_plain() {
        // The grammar makes all of it one error.
        let text = "Class: Pizza\n    SubClassOf: hasTopping some Cheese\nClass: Base\n    SubClassOf: (((\n";
        assert_eq!(highlight_snippet(text, SnippetHint::Manchester), None);
    }

    #[test]
    fn a_piece_over_the_size_limit_stays_plain() {
        let frame = "Class: Pizza\n    SubClassOf: hasTopping some Cheese\n";
        let long = frame.repeat(MAX_SNIPPET_BYTES / frame.len() + 1);
        assert!(long.len() > MAX_SNIPPET_BYTES);
        assert_eq!(highlight_snippet(&long, SnippetHint::Manchester), None);
        let short = frame.repeat(MAX_SNIPPET_BYTES / frame.len());
        assert!(highlight_snippet(&short, SnippetHint::Manchester).is_some());
    }

    #[test]
    fn a_bare_name_is_read_as_manchester() {
        // A bare name is a Manchester expression, not Turtle.
        let (language, _) =
            colored("Pizza", SnippetHint::Owl).unwrap_or_else(|| panic!("not colored"));
        assert_eq!(language, SyntaxLanguage::Manchester);
    }

    #[test]
    fn prose_stays_plain() {
        assert_eq!(
            colored(
                "This is a pizza with cheese, and it is good to eat.",
                SnippetHint::Owl
            ),
            None
        );
        assert_eq!(colored("", SnippetHint::Owl), None);
        assert_eq!(colored("  \n", SnippetHint::Turtle), None);
    }

    #[test]
    fn positions_are_bytes_of_the_piece_also_after_multibyte_text() {
        let text = "Class: Pizzä\n    SubClassOf: hätTopping some Käse\n";
        let (_, runs) =
            colored(text, SnippetHint::Manchester).unwrap_or_else(|| panic!("not colored"));
        assert!(
            has(&runs, "keyword Class:") || runs.iter().any(|r| r.ends_with(" Class:")),
            "{runs:?}"
        );
    }

    #[test]
    fn fences_name_the_languages() {
        assert_eq!(SnippetHint::of_fence("omn"), Some(SnippetHint::Manchester));
        assert_eq!(SnippetHint::of_fence("TTL"), Some(SnippetHint::Turtle));
        assert_eq!(SnippetHint::of_fence("owl"), Some(SnippetHint::Owl));
        assert_eq!(SnippetHint::of_fence("ofn"), Some(SnippetHint::Functional));
        assert_eq!(
            SnippetHint::of_fence("Functional"),
            Some(SnippetHint::Functional)
        );
        assert_eq!(SnippetHint::of_fence("owx"), Some(SnippetHint::Xml));
        assert_eq!(SnippetHint::of_fence("RDF"), Some(SnippetHint::Xml));
        for other in ["python", "obo", ""] {
            assert_eq!(SnippetHint::of_fence(other), None, "{other}");
        }
    }
}
