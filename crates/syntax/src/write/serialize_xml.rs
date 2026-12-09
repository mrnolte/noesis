//! An RDF/XML serializer for the triples of new components, in the style of the OWL API.
//!
//! Node elements are typed with the type the OWL API prints as element name (`owl:Class`, `owl:Restriction` …),
//! nested blank nodes are written in place, RDF lists of resources as `rdf:parseType="Collection"`, lists with
//! literals with `rdf:first`/`rdf:rest`. A blank node that is referenced twice, or is the source of an annotated
//! axiom (an annotated general class axiom), gets an `rdf:nodeID` and a node element of its own. IRIs in
//! attributes are written as the document writes them: absolute, relative to `xml:base`, or with an entity.
//! Element names need a namespace prefix; one the context does not bind is made up as the OWL API does and declared
//! on the root element. What new text means depends on its place: it is written for the namespaces, base IRI and
//! language in force there ([`XmlContext`]).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use model::owlapi::{generate_prefix, is_ncname, split_iri};
use model::rdf::{Literal, Term};
use model::vocab::{RDF_LANG_STRING, XSD_STRING};

use crate::write::NotWritable;
use crate::write::layout::spaces;
use crate::write::serialize::Graph;
use crate::xml::{RDF, Scope, XmlContext};
use model::vocab::{OWL_ANNOTATED_SOURCE, RDF_DESCRIPTION, RDF_TYPE};

/// The types the OWL API writes as element name of a node element (`RDFRendererBase.prettyPrintedTypes`).
pub(crate) const PRETTY_TYPES: [&str; 12] = [
    model::owl!("Class"),
    model::owl!("ObjectProperty"),
    model::owl!("DatatypeProperty"),
    model::owl!("AnnotationProperty"),
    model::owl!("Restriction"),
    model::owl!("Thing"),
    model::owl!("Nothing"),
    model::owl!("Ontology"),
    model::owl!("NamedIndividual"),
    model::rdfs!("Datatype"),
    model::owl!("Axiom"),
    model::owl!("Annotation"),
];

/// Whether the OWL API writes `iri` as element name.
pub(crate) fn is_pretty_type(iri: &str) -> bool {
    PRETTY_TYPES.contains(&iri)
}

/// How IRIs are written in attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IriStyle {
    /// In full.
    Absolute,
    /// Relative to `xml:base` where that gives `#local`.
    Relative,
    /// With an entity of the internal DTD where one covers the IRI (`&ex;local`).
    Entity,
}

/// The layout of the document.
#[derive(Clone, Debug)]
pub(crate) struct XmlStyle {
    /// The line end.
    pub(crate) eol: &'static str,
    /// The indentation of one level.
    pub(crate) unit: usize,
    /// How IRIs are written in attributes.
    pub(crate) iri: IriStyle,
    /// The entities `(name, value)`, longest value first.
    pub(crate) entities: Vec<(String, String)>,
}

impl XmlStyle {
    /// The attribute value for `iri` where `ctx` is in force, escaped.
    pub(crate) fn iri(&self, iri: &str, ctx: &XmlContext) -> Result<String, NotWritable> {
        match self.iri {
            IriStyle::Entity => {
                if let Some((name, value)) = self
                    .entities
                    .iter()
                    .find(|(_, value)| !value.is_empty() && iri.starts_with(value.as_str()))
                {
                    return Ok(format!("&{name};{}", attribute(&iri[value.len()..])?));
                }
            }
            IriStyle::Relative => {
                if let Some(base) = &ctx.base
                    && let Some(rest) = iri.strip_prefix(
                        base.as_str()
                            .split_once('#')
                            .map_or(base.as_str(), |(document, _)| document),
                    )
                    && rest.starts_with('#')
                {
                    return attribute(rest);
                }
            }
            IriStyle::Absolute => {}
        }
        attribute(iri)
    }
}

/// `value` escaped for a double-quoted attribute value; line ends and tabs as character references, so that they
/// survive attribute value normalization.
pub(crate) fn attribute(value: &str) -> Result<String, NotWritable> {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#13;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#9;"),
            c => out.push(allowed(c)?),
        }
    }
    Ok(out)
}

/// `value` escaped for character data in a file with the line end `eol`: a line break as the file's line end, which
/// XML reads back as `\n`, and `\r` as a character reference, which XML keeps; so the file keeps one kind of line end.
pub(crate) fn text(value: &str, eol: &str) -> Result<String, NotWritable> {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#13;"),
            '\n' => out.push_str(eol),
            '\t' => out.push(c),
            c => out.push(allowed(c)?),
        }
    }
    Ok(out)
}

/// `c`, if XML 1.0 allows it.
fn allowed(c: char) -> Result<char, NotWritable> {
    if (c < ' ' && !matches!(c, '\t' | '\n' | '\r')) || matches!(c, '\u{FFFE}' | '\u{FFFF}') {
        return Err(NotWritable::NoForm(format!(
            "the character U+{:04X} has no form in XML",
            c as u32
        )));
    }
    Ok(c)
}

/// The namespace prefixes for element names: those in scope where a name is written, and those made up for
/// namespaces no prefix in scope names.
#[derive(Clone, Debug, Default)]
pub(crate) struct Names {
    /// `(prefix, namespace)` declared on the root element, in order; `""` is the default namespace. Names are
    /// looked up in the scope where they are written; these only keep a made-up prefix from taking a declared one.
    declared: Vec<(String, String)>,
    /// Prefixes made up while writing, to be declared on the root element.
    pub(crate) added: Vec<(String, String)>,
    /// Names a made-up prefix must not take (those of the document's prefix table).
    reserved: BTreeSet<String>,
}

impl Names {
    /// The prefixes declared on the root element; made-up prefixes avoid `reserved` too.
    pub(crate) fn with_reserved(
        declared: Vec<(String, String)>,
        reserved: BTreeSet<String>,
    ) -> Names {
        Names {
            declared,
            added: Vec::new(),
            reserved,
        }
    }

    /// A prefix for `namespace` that is neither declared on the root element, bound in `scope` nor reserved, as the
    /// OWL API names it; recorded in [`Names::added`].
    pub(crate) fn make_up(&mut self, namespace: &str, scope: &Scope) -> String {
        let mut taken: BTreeSet<String> = self
            .declared
            .iter()
            .chain(&self.added)
            .chain(&scope.bindings)
            .map(|(p, _)| p.clone())
            .collect();
        taken.extend(self.reserved.iter().cloned());
        let prefix = generate_prefix(namespace, &taken);
        self.added.push((prefix.clone(), namespace.to_owned()));
        prefix
    }

    /// The qualified name of `iri` as element name where `scope` is in force, as the OWL API forms it: the default
    /// namespace without prefix, else the innermost prefix of the namespace, else a new prefix (`p`, or after the
    /// namespace). An IRI without a local name that is an NCName has no element name.
    pub(crate) fn element(&mut self, iri: &str, scope: &Scope) -> Result<String, NotWritable> {
        self.qname(iri, true, scope)
    }

    /// The qualified name of `iri` as attribute name where `scope` is in force: always with a prefix.
    pub(crate) fn attribute(&mut self, iri: &str, scope: &Scope) -> Result<String, NotWritable> {
        self.qname(iri, false, scope)
    }

    fn qname(&mut self, iri: &str, element: bool, scope: &Scope) -> Result<String, NotWritable> {
        let (namespace, local) = split_iri(iri);
        if local.is_empty() || !is_ncname(local) {
            return Err(NotWritable::NoForm(format!(
                "<{iri}> has no qualified name for an XML element"
            )));
        }
        if element && scope.namespace("") == Some(namespace) {
            return Ok(local.to_owned());
        }
        // A made-up prefix counts only where no binding in scope hides it.
        if let Some((prefix, _)) = scope
            .bindings
            .iter()
            .rev()
            .chain(&self.added)
            .find(|(p, ns)| {
                !p.is_empty()
                    && ns == namespace
                    && scope.namespace(p).is_none_or(|bound| bound == ns)
            })
        {
            return Ok(format!("{prefix}:{local}"));
        }
        let prefix = self.make_up(namespace, scope);
        Ok(format!("{prefix}:{local}"))
    }
}

/// Writes node elements and property elements.
pub(crate) struct XmlWriter<'a> {
    pub(crate) style: &'a XmlStyle,
    /// What is in force where the text goes.
    pub(crate) ctx: &'a XmlContext,
    pub(crate) names: &'a mut Names,
    pub(crate) graph: &'a Graph,
    pub(crate) ids: &'a mut NodeIds,
}

/// The `rdf:nodeID`s of a document and those made up while writing.
#[derive(Clone, Debug, Default)]
pub(crate) struct NodeIds {
    /// `rdf:nodeID`s in use.
    pub(crate) taken: HashSet<String>,
    /// Blank nodes that got an `rdf:nodeID`, with it.
    pub(crate) of: HashMap<String, String>,
    /// Blank nodes referenced by `rdf:nodeID` that still need a node element of their own.
    pub(crate) deferred: Vec<String>,
}

impl<'a> XmlWriter<'a> {
    /// A writer for the triples of `graph`.
    pub(crate) fn new(
        style: &'a XmlStyle,
        ctx: &'a XmlContext,
        names: &'a mut Names,
        graph: &'a Graph,
        ids: &'a mut NodeIds,
    ) -> XmlWriter<'a> {
        XmlWriter {
            style,
            ctx,
            names,
            graph,
            ids,
        }
    }

    /// Whether the blank node `label` is written in place.
    fn nested(&self, label: &str) -> bool {
        self.graph.nestable(label) && !self.graph.is_annotated_source(label)
    }

    /// The `rdf:nodeID` of the blank node `label`, made up on first use.
    fn node_id(&mut self, label: &str) -> String {
        if let Some(id) = self.ids.of.get(label) {
            return id.clone();
        }
        let id = (1..)
            .map(|n| format!("genid{n}"))
            .find(|id| !self.ids.taken.contains(id))
            .unwrap_or_else(|| format!("genid_{label}"));
        self.ids.taken.insert(id.clone());
        self.ids.of.insert(label.to_owned(), id.clone());
        if !self.ids.deferred.iter().any(|l| l == label) {
            self.ids.deferred.push(label.to_owned());
        }
        id
    }

    /// A node element for `subject` with the properties `pairs`, starting at column `col`. The element name is
    /// the last type the OWL API prints as name, else `rdf:Description`.
    pub(crate) fn node(
        &mut self,
        subject: &Term,
        pairs: &[(Arc<str>, Term)],
        col: usize,
    ) -> Result<String, NotWritable> {
        let eol = self.style.eol;
        let typed = pairs.iter().rposition(|(p, o)| {
            **p == *RDF_TYPE && matches!(o, Term::Iri(iri) if is_pretty_type(iri))
        });
        let name = match typed.map(|i| &pairs[i].1) {
            Some(Term::Iri(iri)) => self.names.element(iri, &self.ctx.scope)?,
            _ => self.names.element(RDF_DESCRIPTION, &self.ctx.scope)?,
        };
        let mut out = format!("<{name}");
        match subject {
            Term::Iri(iri) => {
                let about = self
                    .names
                    .attribute(&format!("{RDF}about"), &self.ctx.scope)?;
                out.push_str(&format!(" {about}=\"{}\"", self.style.iri(iri, self.ctx)?));
            }
            Term::Blank(label) if !self.nested(label) && self.graph.referenced(label) => {
                let attr = self
                    .names
                    .attribute(&format!("{RDF}nodeID"), &self.ctx.scope)?;
                let id = self.node_id(label);
                self.ids.deferred.retain(|l| **l != **label);
                out.push_str(&format!(" {attr}=\"{id}\""));
            }
            // One node in the whole document: always under its label.
            Term::Anonymous(label) => {
                let attr = self
                    .names
                    .attribute(&format!("{RDF}nodeID"), &self.ctx.scope)?;
                out.push_str(&format!(" {attr}=\"{label}\""));
            }
            _ => {}
        }
        let children: Vec<&(Arc<str>, Term)> = pairs
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != typed)
            .map(|(_, pair)| pair)
            .collect();
        if children.is_empty() {
            out.push_str("/>");
            return Ok(out);
        }
        out.push('>');
        let inner = col + self.style.unit;
        for (predicate, object) in children {
            out.push_str(eol);
            out.push_str(&spaces(inner));
            out.push_str(&self.property(predicate, object, inner)?);
        }
        out.push_str(eol);
        out.push_str(&spaces(col));
        out.push_str(&format!("</{name}>"));
        Ok(out)
    }

    /// The node element of the blank node `label` with its properties from the graph.
    pub(crate) fn blank_node(&mut self, label: &str, col: usize) -> Result<String, NotWritable> {
        let pairs = flatten(self.graph.properties(label));
        self.node(&Term::blank(label), &pairs, col)
    }

    /// A property element `predicate` with `object`, starting at column `col`.
    pub(crate) fn property(
        &mut self,
        predicate: &str,
        object: &Term,
        col: usize,
    ) -> Result<String, NotWritable> {
        let eol = self.style.eol;
        let name = self.names.element(predicate, &self.ctx.scope)?;
        match object {
            Term::Iri(iri) => {
                let resource = self
                    .names
                    .attribute(&format!("{RDF}resource"), &self.ctx.scope)?;
                Ok(format!(
                    "<{name} {resource}=\"{}\"/>",
                    self.style.iri(iri, self.ctx)?
                ))
            }
            Term::Literal(lit) => self.literal(&name, lit),
            Term::Blank(label) => {
                let items = self.graph.list(label).filter(|items| {
                    self.nested(label)
                        && !items.is_empty()
                        && items.iter().all(|item| !matches!(item, Term::Literal(_)))
                });
                if let Some(items) = items {
                    let parse_type = self
                        .names
                        .attribute(&format!("{RDF}parseType"), &self.ctx.scope)?;
                    let inner = col + self.style.unit;
                    let mut out = format!("<{name} {parse_type}=\"Collection\">");
                    for item in &items {
                        out.push_str(eol);
                        out.push_str(&spaces(inner));
                        let element = match item {
                            Term::Blank(l) if self.nested(l) => self.blank_node(l, inner)?,
                            other => self.node(other, &[], inner)?,
                        };
                        out.push_str(&element);
                    }
                    out.push_str(&format!("{eol}{}</{name}>", spaces(col)));
                    return Ok(out);
                }
                if self.nested(label) {
                    let inner = col + self.style.unit;
                    let node = self.blank_node(label, inner)?;
                    return Ok(format!(
                        "<{name}>{eol}{}{node}{eol}{}</{name}>",
                        spaces(inner),
                        spaces(col)
                    ));
                }
                let attr = self
                    .names
                    .attribute(&format!("{RDF}nodeID"), &self.ctx.scope)?;
                let id = self.node_id(label);
                Ok(format!("<{name} {attr}=\"{id}\"/>"))
            }
            Term::Anonymous(label) => {
                let attr = self
                    .names
                    .attribute(&format!("{RDF}nodeID"), &self.ctx.scope)?;
                Ok(format!("<{name} {attr}=\"{label}\"/>"))
            }
        }
    }

    fn literal(&mut self, name: &str, lit: &Literal) -> Result<String, NotWritable> {
        let value = text(&lit.value, self.style.eol)?;
        let attr = match &lit.language {
            Some(lang) if lit.datatype == RDF_LANG_STRING => {
                format!(" xml:lang=\"{}\"", attribute(lang)?)
            }
            // A plain literal must not take the language in force.
            _ if lit.datatype == XSD_STRING && self.ctx.lang.is_some() => {
                " xml:lang=\"\"".to_owned()
            }
            _ if lit.datatype == XSD_STRING => String::new(),
            _ => {
                let datatype = self
                    .names
                    .attribute(&format!("{RDF}datatype"), &self.ctx.scope)?;
                format!(
                    " {datatype}=\"{}\"",
                    self.style.iri(&lit.datatype, self.ctx)?
                )
            }
        };
        Ok(format!("<{name}{attr}>{value}</{name}>"))
    }
}

/// The properties as `(predicate, object)` pairs in order.
pub(crate) fn flatten(properties: Vec<(Arc<str>, Vec<Term>)>) -> Vec<(Arc<str>, Term)> {
    properties
        .into_iter()
        .flat_map(|(p, objects)| objects.into_iter().map(move |o| (p.clone(), o)))
        .collect()
}

impl Graph {
    /// Whether the blank node `label` is the `owl:annotatedSource` of a reification: an annotated general class
    /// axiom, which the OWL API writes with an `rdf:nodeID`.
    pub(crate) fn is_annotated_source(&self, label: &str) -> bool {
        self.triples().iter().any(|t| {
            *t.predicate == *OWL_ANNOTATED_SOURCE
                && matches!(&t.object, Term::Blank(l) if **l == *label)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OWL;
    use model::rdf::Triple;

    const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";

    fn t(subject: Term, predicate: &str, object: Term) -> Triple {
        Triple {
            subject,
            predicate: predicate.into(),
            object,
        }
    }

    fn iri(s: &str) -> Term {
        Term::iri(format!("http://e/o#{s}"))
    }

    fn blank(s: &str) -> Term {
        Term::blank(s.to_owned())
    }

    fn root() -> Vec<(String, String)> {
        vec![
            (String::new(), "http://e/o#".to_owned()),
            ("rdf".to_owned(), RDF.to_owned()),
            ("rdfs".to_owned(), RDFS.to_owned()),
            ("owl".to_owned(), OWL.to_owned()),
        ]
    }

    fn names() -> Names {
        Names::with_reserved(root(), BTreeSet::new())
    }

    /// The context of a root element with the namespaces of [`root`] and the base `http://e/o`.
    fn ctx() -> XmlContext {
        XmlContext {
            scope: Scope { bindings: root() },
            base: oxiri::Iri::parse("http://e/o".to_owned()).ok(),
            lang: None,
        }
    }

    #[test]
    fn rdf_xml_node_in_owl_api_style() {
        let graph = Graph::new(vec![
            t(blank("r"), RDF_TYPE, Term::iri(format!("{OWL}Restriction"))),
            t(blank("r"), &format!("{OWL}onProperty"), iri("p")),
            t(blank("r"), &format!("{OWL}someValuesFrom"), blank("u")),
            t(blank("u"), RDF_TYPE, Term::iri(format!("{OWL}Class"))),
            t(blank("u"), &format!("{OWL}unionOf"), blank("l1")),
            t(blank("l1"), &format!("{RDF}first"), iri("B")),
            t(blank("l1"), &format!("{RDF}rest"), blank("l2")),
            t(blank("l2"), &format!("{RDF}first"), iri("C")),
            t(
                blank("l2"),
                &format!("{RDF}rest"),
                Term::iri(format!("{RDF}nil")),
            ),
            t(iri("A"), &format!("{RDFS}subClassOf"), blank("r")),
        ]);
        let style = XmlStyle {
            eol: "\n",
            unit: 4,
            iri: IriStyle::Relative,
            entities: Vec::new(),
        };
        let mut names = names();
        let mut ids = NodeIds::default();
        let ctx = ctx();
        let mut writer = XmlWriter::new(&style, &ctx, &mut names, &graph, &mut ids);
        let pairs = vec![
            (RDF_TYPE.into(), Term::iri(format!("{OWL}Class"))),
            (format!("{RDFS}subClassOf").into(), blank("r")),
            (
                format!("{RDFS}label").into(),
                Term::literal(Literal::with_language("a & <b>\r", "en")),
            ),
            (
                "http://e/x#note".into(),
                Term::literal(Literal::typed("5", "http://www.w3.org/2001/XMLSchema#int")),
            ),
        ];
        insta::assert_snapshot!(writer.node(&iri("A"), &pairs, 4).unwrap(), @r###"
        <owl:Class rdf:about="#A">
                <rdfs:subClassOf>
                    <owl:Restriction>
                        <owl:onProperty rdf:resource="#p"/>
                        <owl:someValuesFrom>
                            <owl:Class>
                                <owl:unionOf rdf:parseType="Collection">
                                    <rdf:Description rdf:about="#B"/>
                                    <rdf:Description rdf:about="#C"/>
                                </owl:unionOf>
                            </owl:Class>
                        </owl:someValuesFrom>
                    </owl:Restriction>
                </rdfs:subClassOf>
                <rdfs:label xml:lang="en">a &amp; &lt;b&gt;&#13;</rdfs:label>
                <x:note rdf:datatype="http://www.w3.org/2001/XMLSchema#int">5</x:note>
            </owl:Class>
        "###);
        assert_eq!(
            names.added,
            vec![("x".to_owned(), "http://e/x#".to_owned())]
        );
    }

    #[test]
    fn rdf_xml_iri_styles_and_names() {
        let mut style = XmlStyle {
            eol: "\n",
            unit: 4,
            iri: IriStyle::Entity,
            entities: vec![("ex".to_owned(), "http://e/o#".to_owned())],
        };
        let ctx = ctx();
        assert_eq!(style.iri("http://e/o#A", &ctx).unwrap(), "&ex;A");
        assert_eq!(
            style.iri("http://f/\"x\"", &ctx).unwrap(),
            "http://f/&quot;x&quot;"
        );
        style.iri = IriStyle::Relative;
        assert_eq!(style.iri("http://e/o#A", &ctx).unwrap(), "#A");
        assert_eq!(style.iri("http://e/oA", &ctx).unwrap(), "http://e/oA");
        let mut names = names();
        assert_eq!(
            names.element("http://e/o#hasPart", &ctx.scope).unwrap(),
            "hasPart"
        );
        assert_eq!(
            names.attribute(&format!("{RDF}about"), &ctx.scope).unwrap(),
            "rdf:about"
        );
        assert!(matches!(
            names.element("http://e/123", &ctx.scope),
            Err(NotWritable::NoForm(_))
        ));
        assert!(text("a\u{1}", "\n").is_err());
        assert_eq!(
            text("a\r\nb\nc\rd", "\r\n").unwrap(),
            "a&#13;\r\nb\r\nc&#13;d"
        );
        assert_eq!(text("a\r\nb", "\n").unwrap(), "a&#13;\nb");
    }
}
