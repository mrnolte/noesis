//! The languages Noesis keeps a syntax tree of.

use std::fmt;

use model::Format;

/// A language Noesis parses into a syntax tree: Turtle, Manchester and Functional Syntax with tree-sitter,
/// RDF/XML as an index of XML events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SyntaxLanguage {
    /// Turtle, with the vendored `tree-sitter-turtle` grammar.
    Turtle,
    /// Manchester Syntax, with the vendored `tree-sitter-owl-ms` grammar.
    Manchester,
    /// RDF/XML, indexed from quick-xml events.
    RdfXml,
    /// Functional-Style Syntax, with the vendored `tree-sitter-owl-fn` grammar.
    Functional,
}

impl SyntaxLanguage {
    /// All languages.
    pub const ALL: [SyntaxLanguage; 4] = [
        SyntaxLanguage::Turtle,
        SyntaxLanguage::Manchester,
        SyntaxLanguage::RdfXml,
        SyntaxLanguage::Functional,
    ];

    /// The language of files in `format`, if Noesis keeps their source text.
    pub fn for_format(format: Format) -> Option<SyntaxLanguage> {
        match format {
            Format::Turtle | Format::NTriples => Some(SyntaxLanguage::Turtle),
            Format::Manchester => Some(SyntaxLanguage::Manchester),
            Format::RdfXml => Some(SyntaxLanguage::RdfXml),
            Format::Functional => Some(SyntaxLanguage::Functional),
            Format::OwlXml | Format::Obo => None,
        }
    }

    /// The format of the language.
    pub fn format(self) -> Format {
        match self {
            SyntaxLanguage::Turtle => Format::Turtle,
            SyntaxLanguage::Manchester => Format::Manchester,
            SyntaxLanguage::RdfXml => Format::RdfXml,
            SyntaxLanguage::Functional => Format::Functional,
        }
    }

    /// Whether the blocks of a text read one by one with Horned-OWL (Manchester and Functional), rather than as
    /// triples of the whole text (Turtle and RDF/XML).
    pub(crate) fn reads_blocks(self) -> bool {
        matches!(
            self,
            SyntaxLanguage::Manchester | SyntaxLanguage::Functional
        )
    }

    /// Whether a syntax error breaks the blocks it touches. Not for Functional: Horned-OWL decides whether a block
    /// reads, the one way loading (without a tree), mapping and input share; the grammar and Horned-OWL disagree in
    /// places. A syntax error there shows, and breaks only a block Horned-OWL does not read.
    pub(crate) fn errors_break_blocks(self) -> bool {
        self != SyntaxLanguage::Functional
    }

    /// The language's name for messages.
    pub fn name(self) -> &'static str {
        self.format().name()
    }

    /// The tree-sitter grammar of the language; `None` for RDF/XML.
    pub(crate) fn grammar(self) -> Option<tree_sitter::Language> {
        match self {
            SyntaxLanguage::Turtle => Some(tree_sitter_turtle::LANGUAGE.into()),
            SyntaxLanguage::Manchester => Some(tree_sitter_owl_ms::LANGUAGE.into()),
            SyntaxLanguage::Functional => Some(tree_sitter_owl_fn::LANGUAGE.into()),
            SyntaxLanguage::RdfXml => None,
        }
    }
}

impl fmt::Display for SyntaxLanguage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl logging::LogValue for SyntaxLanguage {
    fn log(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
