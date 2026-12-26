//! The comments of a text: what a reader of the model does not see, so that a text made from another one can be
//! checked for comments it lacks.

use std::ops::Range;

use model::Format;

use crate::{SyntaxLanguage, SyntaxTree, xml_runs};

/// How much of a text is searched at once.
const WINDOW: usize = 1024 * 1024;

impl SyntaxTree {
    /// The comments of the text, with their markers, in text order.
    pub fn comments(&self) -> Vec<String> {
        let text = self.text();
        if self.language() == SyntaxLanguage::RdfXml {
            return of_xml(&text.to_contiguous());
        }
        let mut found: Vec<Range<usize>> = Vec::new();
        for start in (0..text.len()).step_by(WINDOW) {
            let window = start..(start + WINDOW).min(text.len());
            let Ok(highlights) = self.highlights_in(window.clone()) else {
                return Vec::new();
            };
            found.extend(
                highlights
                    .into_iter()
                    .filter(|h| h.capture.starts_with("comment"))
                    .map(|h| h.range)
                    // One that reaches into the window belongs to the window before.
                    .filter(|range| window.contains(&range.start)),
            );
        }
        found
            .into_iter()
            .map(|range| text.slice(range).trim_end().to_owned())
            .collect()
    }
}

/// The comments of `text`, a file in `format`, like [`SyntaxTree::comments`]; none if it does not parse, or for a
/// format Noesis does not write.
pub fn comments(format: Format, text: &str) -> Vec<String> {
    match (SyntaxLanguage::for_format(format), format) {
        (Some(SyntaxLanguage::RdfXml), _) | (None, Format::OwlXml) => of_xml(text),
        (Some(language), _) => {
            crate::parse(language, text).map_or_else(|_| Vec::new(), |tree| tree.comments())
        }
        (None, _) => Vec::new(),
    }
}

/// The comments of an XML text; not those that only name the IRI of the element after them, which come and go with
/// it as writers set them.
fn of_xml(text: &str) -> Vec<String> {
    xml_runs::comments(text)
        .into_iter()
        .map(|range| &text[range])
        .filter(|comment| {
            let inner = comment
                .trim_start_matches("<!--")
                .trim_end_matches("-->")
                .trim();
            !(inner.contains(':')
                && inner.contains(['/', '#'])
                && !inner.contains(char::is_whitespace))
        })
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_of_each_format_are_found_and_nothing_else() {
        let cases = [
            (
                Format::Turtle,
                "# a 😀\r\n@prefix : <http://e/#> .\r\n:A a :B ; # b\r\n :p \"# no\" .\r\n# c",
                vec!["# a 😀", "# b", "# c"],
            ),
            (
                Format::NTriples,
                "# a\n<http://e/#A> <http://e/p> \"# no\" . # b\n",
                vec!["# a", "# b"],
            ),
            (
                Format::Functional,
                "# a\nPrefix(:=<http://e/#>)\nOntology(<http://e/o>\n# b\nDeclaration(Class(:A))\n)\n",
                vec!["# a", "# b"],
            ),
            (
                Format::Manchester,
                "Prefix: : <http://e/#>\nOntology: <http://e/o>\n# a\nClass: :A\n    # b\n",
                vec!["# a", "# b"],
            ),
            (
                Format::RdfXml,
                "<!-- a\n b --><r x=\"<!-- no -->\"><![CDATA[<!-- no -->]]><!-- http://e/#A --><!-- see http://e/ --></r>",
                vec!["<!-- a\n b -->", "<!-- see http://e/ -->"],
            ),
            (Format::OwlXml, "<O><!-- a --></O>", vec!["<!-- a -->"]),
        ];
        for (format, text, expected) in cases {
            assert_eq!(comments(format, text), expected, "{format}");
        }
    }

    #[test]
    fn a_comment_across_two_windows_is_found_once() {
        let long = format!("# {}", "x".repeat(WINDOW + 10));
        let text = format!("{long}\n# end\n");
        assert_eq!(comments(Format::Turtle, &text), [long.as_str(), "# end"]);
    }
}
