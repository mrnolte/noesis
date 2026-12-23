//! Turtle serialization of the triples of new components.
//!
//! It writes in the style of the document around it ([`Style`], OWL API Turtle by default): prefixed names where
//! a prefix in force covers the IRI, `a` or `rdf:type` like the neighbours, short literal forms only where they
//! read back to the same literal, tree-shaped blank nodes nested as `[ … ]`, RDF lists as `( … )`, properties and
//! objects aligned under each other.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use model::rdf::{Literal, Term, Triple};
use model::vocab::{RDF_LANG_STRING, XSD_STRING};

use crate::write::layout::{end_column, spaces};
use model::vocab::{OWL_ANNOTATED_SOURCE, RDF_FIRST, RDF_NIL, RDF_REST, RDF_TYPE, XSD};

/// How properties of a new statement are indented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Indent {
    /// Under the first property, one column after the subject (OWL API).
    Aligned,
    /// By this many columns.
    Fixed(usize),
}

/// The layout of the document, taken from its statements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Style {
    /// The line end.
    pub(crate) eol: &'static str,
    /// `a` instead of `rdf:type`.
    pub(crate) type_keyword: bool,
    /// The indentation of the properties of a new statement.
    pub(crate) indent: Indent,
    /// What ends a property before the line end (`" ;"`).
    pub(crate) property_end: String,
    /// What ends an object before the next one (`" ,"`).
    pub(crate) object_end: String,
    /// Objects of one property on lines of their own, aligned under the first; else on one line.
    pub(crate) objects_on_lines: bool,
    /// What closes a statement (`" ."`).
    pub(crate) statement_end: String,
    /// Statements with an IRI subject have a `###  <IRI>` comment line above them.
    pub(crate) banner: bool,
    /// Statements are separated by a blank line.
    pub(crate) blank_line: bool,
    /// N-Triples: full IRIs and literals, every triple a statement of its own, blank nodes by label.
    pub(crate) n_triples: bool,
}

impl Style {
    /// OWL API Turtle with the line end `eol`.
    pub(crate) fn owl_api(eol: &'static str) -> Style {
        Style {
            eol,
            type_keyword: false,
            indent: Indent::Aligned,
            property_end: " ;".to_owned(),
            object_end: " ,".to_owned(),
            objects_on_lines: true,
            statement_end: " .".to_owned(),
            banner: false,
            blank_line: true,
            n_triples: false,
        }
    }

    /// N-Triples with the line end `eol`.
    pub(crate) fn n_triples(eol: &'static str) -> Style {
        Style {
            type_keyword: false,
            objects_on_lines: false,
            banner: false,
            blank_line: false,
            n_triples: true,
            ..Style::owl_api(eol)
        }
    }
}

/// Abbreviates IRIs with the prefixes in force.
#[derive(Clone, Debug, Default)]
pub(crate) struct Prefixer {
    /// `(name, namespace)`.
    entries: Vec<(String, String)>,
}

impl Prefixer {
    /// A prefixer for `(name, namespace)` pairs; each name must be declared once in force.
    pub(crate) fn new(entries: Vec<(String, String)>) -> Prefixer {
        Prefixer { entries }
    }

    /// `iri` as prefixed name with the longest matching namespace, or as `<…>`.
    pub(crate) fn iri(&self, iri: &str) -> String {
        let best = self
            .entries
            .iter()
            .filter(|(_, namespace)| !namespace.is_empty() && iri.starts_with(namespace.as_str()))
            .filter(|(_, namespace)| model::prefixes::is_local_name(&iri[namespace.len()..]))
            .max_by_key(|(_, namespace)| namespace.len());
        match best {
            Some((name, namespace)) => format!("{name}:{}", &iri[namespace.len()..]),
            None => full_iri(iri),
        }
    }
}

/// `<iri>` with the characters an `IRIREF` does not allow escaped.
pub(crate) fn full_iri(iri: &str) -> String {
    let mut out = String::with_capacity(iri.len() + 2);
    out.push('<');
    for c in iri.chars() {
        if c <= ' ' || matches!(c, '<' | '>' | '"' | '{' | '}' | '|' | '^' | '`' | '\\') {
            out.push_str(&format!("\\u{:04X}", c as u32));
        } else {
            out.push(c);
        }
    }
    out.push('>');
    out
}

/// A literal as N-Triples has it: quoted with escapes, with its language tag or its datatype unless that is
/// `xsd:string`.
pub(crate) fn full_literal(lit: &Literal) -> String {
    let quoted = quote(&lit.value);
    if let Some(tag) = &lit.language
        && lit.datatype == RDF_LANG_STRING
    {
        return format!("{quoted}@{tag}");
    }
    if lit.datatype == XSD_STRING {
        return quoted;
    }
    format!("{quoted}^^{}", full_iri(&lit.datatype))
}

/// A literal in Turtle: short forms for integers, decimals and booleans whose lexical form is valid, else quoted
/// with escapes.
pub(crate) fn literal(lit: &Literal, prefixer: &Prefixer) -> String {
    let quoted = quote(&lit.value);
    if let Some(tag) = &lit.language
        && lit.datatype == RDF_LANG_STRING
    {
        return format!("{quoted}@{tag}");
    }
    if lit.datatype == XSD_STRING {
        return quoted;
    }
    let short = match lit.datatype.strip_prefix(XSD) {
        Some("integer") => is_integer(&lit.value),
        Some("decimal") => is_decimal(&lit.value),
        Some("boolean") => matches!(lit.value.as_str(), "true" | "false"),
        _ => false,
    };
    if short {
        return lit.value.clone();
    }
    format!("{quoted}^^{}", prefixer.iri(&lit.datatype))
}

fn is_integer(value: &str) -> bool {
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

fn is_decimal(value: &str) -> bool {
    let unsigned = value.strip_prefix(['+', '-']).unwrap_or(value);
    match unsigned.split_once('.') {
        Some((whole, fraction)) => {
            whole.chars().all(|c| c.is_ascii_digit())
                && !fraction.is_empty()
                && fraction.chars().all(|c| c.is_ascii_digit())
        }
        None => false,
    }
}

/// `"value"` with `\`, `"`, line ends, tabs and other control characters escaped.
fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' || c == '\u{7f}' => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The triples of new components, with lookups for nesting blank nodes.
#[derive(Debug, Default)]
pub(crate) struct Graph {
    triples: Vec<Triple>,
    by_subject: HashMap<Arc<str>, Vec<usize>>,
    /// How often each blank node is an object.
    references: HashMap<Arc<str>, usize>,
    /// The blank nodes that are an `owl:annotatedSource`.
    annotated_sources: HashSet<Arc<str>>,
}

impl Graph {
    /// A graph of `triples`; blank node labels must be unique across components.
    pub(crate) fn new(triples: Vec<Triple>) -> Graph {
        let mut by_subject: HashMap<Arc<str>, Vec<usize>> = HashMap::new();
        let mut references: HashMap<Arc<str>, usize> = HashMap::new();
        let mut annotated_sources = HashSet::new();
        for (i, t) in triples.iter().enumerate() {
            if let Term::Blank(label) = &t.subject {
                by_subject.entry(label.clone()).or_default().push(i);
            }
            if let Term::Blank(label) = &t.object {
                *references.entry(label.clone()).or_default() += 1;
                if *t.predicate == *OWL_ANNOTATED_SOURCE {
                    annotated_sources.insert(label.clone());
                }
            }
        }
        Graph {
            triples,
            by_subject,
            references,
            annotated_sources,
        }
    }

    /// Whether the blank node `label` is the `owl:annotatedSource` of a reification: an annotated general class
    /// axiom, which the OWL API writes with an `rdf:nodeID`.
    pub(crate) fn is_annotated_source(&self, label: &str) -> bool {
        self.annotated_sources.contains(label)
    }

    /// The properties of the blank node `label`, grouped by predicate, `rdf:type` first.
    pub(crate) fn properties(&self, label: &str) -> Properties {
        group(self.by_subject.get(label).into_iter().flatten().map(|&i| {
            (
                self.triples[i].predicate.clone(),
                self.triples[i].object.clone(),
            )
        }))
    }

    /// The triples.
    pub(crate) fn triples(&self) -> &[Triple] {
        &self.triples
    }

    /// The labels of the anonymous individuals in the triples.
    pub(crate) fn anonymous_labels(&self) -> impl Iterator<Item = &str> {
        self.triples
            .iter()
            .flat_map(|t| [&t.subject, &t.object])
            .filter_map(|term| match term {
                Term::Anonymous(label) => Some(&**label),
                _ => None,
            })
    }

    /// Whether the blank node `label` is an object at all.
    pub(crate) fn referenced(&self, label: &str) -> bool {
        self.references.get(label).is_some_and(|n| *n > 0)
    }

    /// Whether the blank node `label` can be written in place: it is an object exactly once.
    pub(crate) fn nestable(&self, label: &str) -> bool {
        self.references.get(label).copied() == Some(1)
    }

    /// The items of the RDF list starting at `label`, if it is a well-formed list of nestable cells.
    pub(crate) fn list(&self, label: &str) -> Option<Vec<Term>> {
        let mut items = Vec::new();
        let mut cell: Arc<str> = Arc::from(label);
        loop {
            let triples = self.by_subject.get(&cell)?;
            if triples.len() != 2 {
                return None;
            }
            let first = triples
                .iter()
                .find(|&&i| *self.triples[i].predicate == *RDF_FIRST)?;
            let rest = triples
                .iter()
                .find(|&&i| *self.triples[i].predicate == *RDF_REST)?;
            items.push(self.triples[*first].object.clone());
            match &self.triples[*rest].object {
                Term::Iri(iri) if **iri == *RDF_NIL => return Some(items),
                Term::Blank(next) if self.nestable(next) => cell = next.clone(),
                _ => return None,
            }
        }
    }
}

/// Properties of one subject: predicates with their objects.
pub(crate) type Properties = Vec<(Arc<str>, Vec<Term>)>;

/// `(predicate, object)` pairs grouped by predicate in order of first appearance, `rdf:type` first.
pub(crate) fn group(pairs: impl IntoIterator<Item = (Arc<str>, Term)>) -> Properties {
    let mut out: Properties = Vec::new();
    for (predicate, object) in pairs {
        match out.iter_mut().find(|(p, _)| *p == predicate) {
            Some((_, objects)) => objects.push(object),
            None => out.push((predicate, vec![object])),
        }
    }
    out.sort_by_key(|(p, _)| **p != *RDF_TYPE);
    out
}

/// Writes terms, properties and statements.
pub(crate) struct Serializer<'a> {
    pub(crate) style: &'a Style,
    pub(crate) prefixer: &'a Prefixer,
    pub(crate) graph: &'a Graph,
}

impl Serializer<'_> {
    /// A predicate.
    pub(crate) fn predicate(&self, iri: &str) -> String {
        if iri == RDF_TYPE && self.style.type_keyword {
            "a".to_owned()
        } else {
            self.iri(iri)
        }
    }

    fn iri(&self, iri: &str) -> String {
        if self.style.n_triples {
            full_iri(iri)
        } else {
            self.prefixer.iri(iri)
        }
    }

    /// A term in object position that starts at column `col`.
    pub(crate) fn term(&self, term: &Term, col: usize) -> String {
        match term {
            Term::Iri(iri) => self.iri(iri),
            Term::Literal(lit) if self.style.n_triples => full_literal(lit),
            Term::Literal(lit) => literal(lit, self.prefixer),
            Term::Blank(label) if self.style.n_triples => format!("_:{label}"),
            Term::Blank(label) => self.blank(label, col),
            // One node in the whole document: always under its label, never in place.
            Term::Anonymous(label) => format!("_:{label}"),
        }
    }

    fn blank(&self, label: &str, col: usize) -> String {
        let eol = self.style.eol;
        if self.graph.nestable(label)
            && let Some(items) = self.graph.list(label)
        {
            return match items.len() {
                0 => "()".to_owned(),
                1 => format!("( {} )", self.term(&items[0], col + 2)),
                _ => {
                    let inner: Vec<String> =
                        items.iter().map(|item| self.term(item, col + 2)).collect();
                    format!(
                        "( {}{eol}{})",
                        inner.join(&format!("{eol}{}", spaces(col + 2))),
                        spaces(col)
                    )
                }
            };
        }
        if self.graph.nestable(label) {
            let properties = self.graph.properties(label);
            if properties.is_empty() {
                return "[]".to_owned();
            }
            return format!(
                "[ {}{eol}{}]",
                self.properties(&properties, col + 2),
                spaces(col)
            );
        }
        format!("_:{label}")
    }

    /// One property with its objects, starting at column `col`.
    pub(crate) fn property(&self, predicate: &str, objects: &[Term], col: usize) -> String {
        let predicate = self.predicate(predicate);
        let object_col = col + predicate.chars().count() + 1;
        let mut out = format!("{predicate} ");
        for (i, object) in objects.iter().enumerate() {
            if i > 0 {
                out.push_str(&self.object_gap(object_col));
            }
            let start = end_column(col, &out);
            out.push_str(&self.term(object, start));
        }
        out
    }

    /// The gap between two objects of a property whose first object starts at column `col`.
    pub(crate) fn object_gap(&self, col: usize) -> String {
        if self.style.objects_on_lines {
            format!("{}{}{}", self.style.object_end, self.style.eol, spaces(col))
        } else {
            format!("{} ", self.style.object_end)
        }
    }

    /// The gap between two properties that start at column `col`.
    pub(crate) fn property_gap(&self, col: usize) -> String {
        format!(
            "{}{}{}",
            self.style.property_end,
            self.style.eol,
            spaces(col)
        )
    }

    /// Properties, each starting at column `col`, separated by `;` and line ends.
    pub(crate) fn properties(&self, properties: &[(Arc<str>, Vec<Term>)], col: usize) -> String {
        properties
            .iter()
            .map(|(predicate, objects)| self.property(predicate, objects, col))
            .collect::<Vec<_>>()
            .join(&self.property_gap(col))
    }

    /// A statement for `subject` (an IRI; a blank node written as `[ … ]`, or under its label if it is an object
    /// elsewhere), starting at column 0.
    pub(crate) fn statement(&self, subject: &Term, properties: &[(Arc<str>, Vec<Term>)]) -> String {
        let eol = self.style.eol;
        let end = &self.style.statement_end;
        if self.style.n_triples {
            let subject = self.term(subject, 0);
            return properties
                .iter()
                .flat_map(|(predicate, objects)| {
                    let predicate = self.predicate(predicate);
                    objects
                        .iter()
                        .map(move |object| (predicate.clone(), object))
                })
                .map(|(predicate, object)| {
                    format!("{subject} {predicate} {}{end}", self.term(object, 0))
                })
                .collect::<Vec<_>>()
                .join(eol);
        }
        match subject {
            Term::Blank(label) if !self.graph.referenced(label) => {
                format!("[ {}{eol}]{end}", self.properties(properties, 2))
            }
            _ => {
                let subject = self.term(subject, 0);
                let col = match self.style.indent {
                    Indent::Aligned => subject.chars().count() + 1,
                    Indent::Fixed(n) => n,
                };
                let first_col = subject.chars().count() + 1;
                let mut out = format!("{subject} ");
                for (i, (predicate, objects)) in properties.iter().enumerate() {
                    let at = if i == 0 { first_col } else { col };
                    if i > 0 {
                        out.push_str(&self.property_gap(col));
                    }
                    out.push_str(&self.property(predicate, objects, at));
                }
                out.push_str(end);
                out
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OWL;

    fn iri(s: &str) -> Term {
        Term::iri(format!("http://e/{s}"))
    }

    fn blank(s: &str) -> Term {
        Term::blank(s.to_owned())
    }

    fn t(subject: Term, predicate: &str, object: Term) -> Triple {
        Triple {
            subject,
            predicate: predicate.into(),
            object,
        }
    }

    #[test]
    fn statement_in_owl_api_style() {
        let graph = Graph::new(vec![
            t(
                iri("A"),
                "http://www.w3.org/2000/01/rdf-schema#subClassOf",
                blank("r"),
            ),
            t(blank("r"), RDF_TYPE, Term::iri(format!("{OWL}Restriction"))),
            t(blank("r"), &format!("{OWL}onProperty"), iri("p")),
            t(blank("r"), &format!("{OWL}someValuesFrom"), blank("l")),
            t(blank("u"), &format!("{OWL}unionOf"), blank("l1")),
            t(blank("l1"), RDF_FIRST, iri("B")),
            t(blank("l1"), RDF_REST, blank("l2")),
            t(blank("l2"), RDF_FIRST, iri("C")),
            t(blank("l2"), RDF_REST, Term::iri(RDF_NIL.to_owned())),
        ]);
        let graph = {
            // `l` stands for the union node.
            let mut triples = graph.triples.clone();
            for triple in &mut triples {
                if triple.subject == blank("u") {
                    triple.subject = blank("l");
                }
            }
            Graph::new(triples)
        };
        let style = Style::owl_api("\n");
        let prefixer = Prefixer::new(vec![
            (String::new(), "http://e/".to_owned()),
            ("owl".to_owned(), OWL.to_owned()),
            (
                "rdfs".to_owned(),
                "http://www.w3.org/2000/01/rdf-schema#".to_owned(),
            ),
            (
                "rdf".to_owned(),
                "http://www.w3.org/1999/02/22-rdf-syntax-ns#".to_owned(),
            ),
        ]);
        let ser = Serializer {
            style: &style,
            prefixer: &prefixer,
            graph: &graph,
        };
        let properties = vec![
            (RDF_TYPE.into(), vec![Term::iri(format!("{OWL}Class"))]),
            (
                "http://www.w3.org/2000/01/rdf-schema#subClassOf".into(),
                vec![blank("r"), iri("D")],
            ),
        ];
        insta::assert_snapshot!(ser.statement(&iri("A"), &properties), @r"
        :A rdf:type owl:Class ;
           rdfs:subClassOf [ rdf:type owl:Restriction ;
                             owl:onProperty :p ;
                             owl:someValuesFrom [ owl:unionOf ( :B
                                                                :C
                                                              )
                                                ]
                           ] ,
                           :D .
        ");
    }

    #[test]
    fn literals_keep_their_value() {
        let p = Prefixer::new(vec![("xsd".to_owned(), XSD.to_owned())]);
        let typed = |v: &str, d: &str| literal(&Literal::typed(v, format!("{XSD}{d}")), &p);
        assert_eq!(typed("5", "integer"), "5");
        assert_eq!(typed("05.", "decimal"), "\"05.\"^^xsd:decimal");
        assert_eq!(typed("1.5", "decimal"), "1.5");
        assert_eq!(typed("1e3", "double"), "\"1e3\"^^xsd:double");
        assert_eq!(typed("yes", "boolean"), "\"yes\"^^xsd:boolean");
        assert_eq!(
            literal(&Literal::simple("a\"b\\\r\n"), &p),
            "\"a\\\"b\\\\\\r\\n\""
        );
        assert_eq!(
            literal(&Literal::with_language("x", "de-CH"), &p),
            "\"x\"@de-CH"
        );
        assert_eq!(
            literal(&Literal::typed("x", "http://e/dt"), &p),
            "\"x\"^^<http://e/dt>"
        );
    }

    #[test]
    fn iris_without_valid_local_name_are_written_in_full() {
        let p = Prefixer::new(vec![("e".to_owned(), "http://e/".to_owned())]);
        assert_eq!(p.iri("http://e/a_b-c.d"), "e:a_b-c.d");
        assert_eq!(p.iri("http://e/a/b"), "<http://e/a/b>");
        assert_eq!(p.iri("http://e/a."), "<http://e/a.>");
        assert_eq!(p.iri("http://x/a b"), "<http://x/a\\u0020b>");
    }
}
