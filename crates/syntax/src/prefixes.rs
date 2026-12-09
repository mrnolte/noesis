//! Prefix declarations of a source text. Horned-OWL does not report them for RDF formats, so the
//! document's prefix table comes from here.

use crate::blocks::children;
use crate::{SyntaxLanguage, SyntaxTree, functional, turtle};

impl SyntaxTree {
    /// The prefix declarations as `(name, namespace)` in text order; the default prefix has the name `""`.
    ///
    /// A name declared twice appears twice; the later declaration wins for the text after it. Turtle namespaces
    /// are resolved against the base IRI in force at the declaration. RDF/XML: the namespaces declared on
    /// `rdf:RDF`, entities resolved; also while another attribute of it keeps the text from being read.
    pub fn prefixes(&self) -> Vec<(String, String)> {
        if let Some(index) = self.xml() {
            return match &index.root {
                Some(root) if root.rdf => index.namespaces.clone(),
                _ => Vec::new(),
            };
        }
        match self.language() {
            SyntaxLanguage::Turtle => turtle::prefixes(self),
            SyntaxLanguage::RdfXml => Vec::new(),
            SyntaxLanguage::Functional => functional::prefix_nodes(self)
                .into_iter()
                .map(|p| {
                    let name = self.text().slice(p.name);
                    let iri = self.text().slice(p.iri);
                    (
                        name.trim_end_matches(':').to_owned(),
                        iri.trim_start_matches('<').trim_end_matches('>').to_owned(),
                    )
                })
                .collect(),
            // The prefix declarations come before the header: all in the tree that starts the text.
            SyntaxLanguage::Manchester => self
                .with_first_tree(|root| {
                    children(root)
                        .into_iter()
                        .filter(|node| node.kind() == "prefix_declaration")
                        .filter_map(|node| {
                            let parts = children(node);
                            let name = parts.iter().find(|n| n.kind() == "prefix_name")?;
                            let iri = parts.iter().find(|n| n.kind() == "full_iri")?;
                            let name = self.text().slice(name.byte_range());
                            let name = name.trim_end_matches(':');
                            let iri = self.text().slice(iri.byte_range());
                            let iri = iri.trim_start_matches('<').trim_end_matches('>');
                            Some((name.to_owned(), iri.to_owned()))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{SyntaxLanguage, parse};

    #[test]
    fn turtle_prefixes_from_source() {
        let text = "@base <http://e/> .\n@prefix : <x#> .\nPREFIX owl: <http://www.w3.org/2002/07/owl#>\n\
                    @prefix : <http://other/> .\n<a> <b> <c> .\n";
        let tree = parse(SyntaxLanguage::Turtle, text).unwrap();
        assert_eq!(
            tree.prefixes(),
            vec![
                (String::new(), "http://e/x#".to_owned()),
                (
                    "owl".to_owned(),
                    "http://www.w3.org/2002/07/owl#".to_owned()
                ),
                (String::new(), "http://other/".to_owned()),
            ]
        );
    }

    #[test]
    fn functional_prefixes_from_source() {
        let text = "Prefix(:=<http://e/>)\nPrefix(größe:=<http://g/>)\nOntology(<http://e/o>)\n";
        let tree = parse(SyntaxLanguage::Functional, text).unwrap();
        assert_eq!(
            tree.prefixes(),
            vec![
                (String::new(), "http://e/".to_owned()),
                ("größe".to_owned(), "http://g/".to_owned()),
            ]
        );
    }

    #[test]
    fn manchester_prefixes_from_source() {
        let text = "Prefix: : <http://e/>\nPrefix: größe: <http://g/>\nOntology: <http://e/o>\n";
        let tree = parse(SyntaxLanguage::Manchester, text).unwrap();
        assert_eq!(
            tree.prefixes(),
            vec![
                (String::new(), "http://e/".to_owned()),
                ("größe".to_owned(), "http://g/".to_owned()),
            ]
        );
    }
}
