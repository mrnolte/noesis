//! The prefix table of a document (`SetPrefix` / `RemovePrefix`).
//!
//! Only the mapping lives in the model; where and in which order the declarations stand in the file is a matter of
//! the syntax layer. RDF formats get their table from the syntax tree when they are added with their source text
//! (`commands::Writer::add_document_with_source`); without it the table stays empty.

use std::fmt;

use imbl::OrdMap;

use crate::Format;
use crate::vocab::{XML, XMLNS};
use crate::wellformed::is_absolute_iri;

/// Prefix names mapped to namespace IRIs, ordered by name; the default prefix has the name `""`.
///
/// Cloning is cheap: the copy shares the entries until one side changes.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Prefixes {
    map: OrdMap<String, String>,
}

impl Prefixes {
    /// Number of prefixes.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether no prefix is declared.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// The namespace of `name`.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.map.get(name).map(String::as_str)
    }

    /// All prefixes as `(name, namespace)`, ordered by name.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.map
            .iter()
            .map(|(name, namespace)| (name.as_str(), namespace.as_str()))
    }

    /// Maps `name` to `namespace` and returns the former namespace.
    pub fn set(&mut self, name: impl Into<String>, namespace: impl Into<String>) -> Option<String> {
        self.map.insert(name.into(), namespace.into())
    }

    /// Removes `name` and returns its namespace.
    pub fn remove(&mut self, name: &str) -> Option<String> {
        self.map.remove(name)
    }
}

impl<N: Into<String>, S: Into<String>> FromIterator<(N, S)> for Prefixes {
    fn from_iter<I: IntoIterator<Item = (N, S)>>(iter: I) -> Prefixes {
        let mut prefixes = Prefixes::default();
        for (name, namespace) in iter {
            prefixes.set(name, namespace);
        }
        prefixes
    }
}

impl fmt::Debug for Prefixes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

/// Whether `name` is a valid prefix name: empty (the default prefix) or `PN_PREFIX` of Turtle and SPARQL, which
/// the functional and Manchester syntaxes share: a letter first, then letters, digits, `_`, `-`, `·`, combining
/// marks or `.`, but not `.` last.
pub fn is_prefix_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return true;
    };
    is_name_start_char(first)
        && name.chars().all(|c| is_name_char(c) || c == '.')
        && !name.ends_with('.')
}

/// Whether a document in `format` can declare a prefix named `name` for `namespace`, as far as the name goes. RDF/XML
/// takes the names of XML: any NCName, but `xmlns` is no prefix and `xml` always names its own namespace.
pub fn name_fits(format: Format, name: &str, namespace: &str) -> bool {
    match format {
        Format::RdfXml => {
            name.is_empty()
                || crate::owlapi::is_ncname(name)
                    && name != "xmlns"
                    && (name != "xml" || namespace == XML)
        }
        _ => is_prefix_name(name),
    }
}

/// Whether a document in `format` can declare a prefix named `name` for `namespace`, as far as the namespace goes: an
/// absolute IRI; in RDF/XML not one of the two XML reserves.
pub fn namespace_fits(format: Format, name: &str, namespace: &str) -> bool {
    is_absolute_iri(namespace)
        && (format != Format::RdfXml || (namespace != XMLNS && (namespace != XML || name == "xml")))
}

/// Whether `local` can follow a prefix as it is: a conservative `PN_LOCAL` that Turtle, SPARQL, the functional
/// and the Manchester syntax all take, without escapes, percent encodings and `:`. A letter, `_` or digit first,
/// then name characters or inner `.`. Empty counts, as the prefix alone names its namespace.
pub fn is_local_name(local: &str) -> bool {
    let mut chars = local.chars();
    let Some(first) = chars.next() else {
        return true;
    };
    (is_name_start_char(first) || first == '_' || first.is_ascii_digit())
        && chars.all(|c| is_name_char(c) || c == '.')
        && !local.ends_with('.')
}

/// Whether `c` may start a name: `PN_CHARS_BASE` of Turtle, the one table of the Unicode ranges names use; NCNames
/// of XML take the same ranges.
pub(crate) fn is_name_start_char(c: char) -> bool {
    matches!(c,
        'A'..='Z'
        | 'a'..='z'
        | '\u{C0}'..='\u{D6}'
        | '\u{D8}'..='\u{F6}'
        | '\u{F8}'..='\u{2FF}'
        | '\u{370}'..='\u{37D}'
        | '\u{37F}'..='\u{1FFF}'
        | '\u{200C}'..='\u{200D}'
        | '\u{2070}'..='\u{218F}'
        | '\u{2C00}'..='\u{2FEF}'
        | '\u{3001}'..='\u{D7FF}'
        | '\u{F900}'..='\u{FDCF}'
        | '\u{FDF0}'..='\u{FFFD}'
        | '\u{10000}'..='\u{EFFFF}')
}

/// Whether `c` may stand inside a name: `PN_CHARS` of Turtle, which the names of Manchester Syntax, Functional
/// Syntax and SPARQL share and which covers the name characters of XML but for `.` and `:`.
pub fn is_name_char(c: char) -> bool {
    is_name_start_char(c)
        || matches!(c,
            '_' | '-' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
}
