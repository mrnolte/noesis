//! Components as tokens in Manchester style, for the API views.
//!
//! The UI shows each axiom as a list of tokens it renders without knowing OWL: keywords, entity references with
//! their kind and IRI, literals, punctuation and spaces. Names are shortened with the prefixes of the document
//! (`:` is left out, as Protégé does); the API applies label rendering. Components without a
//! Manchester form (SWRL rules, the document IRI) are one token in OWL Functional Syntax.

use horned_owl::model::{
    AnnotationSubject, AnnotationValue, ClassExpression, DataRange, FacetRestriction, Individual,
    Literal, ObjectPropertyExpression, PropertyExpression, SubObjectPropertyExpression,
};

use crate::vocab::STANDARD_PREFIXES;
use crate::{Annotation, ArcStr, Comp, Component, EntityKind, Iri, Prefixes};

/// One token of a component as the UI shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    /// A keyword: `some`, `and`, `SubClassOf`.
    Keyword(&'static str),
    /// A named entity.
    Entity {
        /// What it is.
        kind: EntityKind,
        /// Its IRI.
        iri: String,
        /// How it is shown: the short name, or the IRI in angle brackets.
        text: String,
    },
    /// An IRI that is no entity in its place: an annotation subject or value, an import, an ontology IRI.
    Iri {
        /// The IRI.
        iri: String,
        /// How it is shown.
        text: String,
    },
    /// An anonymous individual, e.g. `_:b0`.
    Anonymous(String),
    /// A literal.
    Literal {
        /// The lexical form.
        value: String,
        /// The language tag.
        lang: Option<String>,
        /// The datatype IRI, unless the literal is plain or has a language tag.
        datatype: Option<String>,
        /// How it is shown, e.g. `"Machine"@en` or `"2.5"^^xsd:decimal`.
        text: String,
    },
    /// A number in a cardinality restriction.
    Number(u32),
    /// Punctuation: `(`, `)`, `,`, `{`, `}`, `[`, `]`.
    Punct(&'static str),
    /// One space.
    Space,
    /// A component without a Manchester form, in OWL Functional Syntax.
    Functional(String),
}

impl Token {
    /// The text the token shows.
    pub fn text(&self) -> String {
        match self {
            Token::Keyword(text) | Token::Punct(text) => (*text).to_owned(),
            Token::Entity { text, .. } | Token::Iri { text, .. } | Token::Literal { text, .. } => {
                text.clone()
            }
            Token::Anonymous(text) | Token::Functional(text) => text.clone(),
            Token::Number(n) => n.to_string(),
            Token::Space => " ".to_owned(),
        }
    }
}

/// The text of `tokens`, as the UI shows it.
pub fn plain(tokens: &[Token]) -> String {
    tokens.iter().map(Token::text).collect()
}

/// `comp` without its annotations as one line, e.g. `Machine SubClassOf hasPart some Controller`.
pub fn component(comp: &Comp, prefixes: &Prefixes) -> Vec<Token> {
    let mut w = Writer::new(prefixes);
    w.component(comp);
    w.out
}

/// The annotation `annotation` without its own annotations: property and value, e.g. `rdfs:label "Machine"@en`.
pub fn annotation(annotation: &Annotation, prefixes: &Prefixes) -> Vec<Token> {
    let mut w = Writer::new(prefixes);
    w.annotation(annotation);
    w.out
}

/// The value of `annotation` alone, as [`annotation`] writes it.
pub fn annotation_value(annotation: &Annotation, prefixes: &Prefixes) -> String {
    let mut w = Writer::new(prefixes);
    w.annotation_value(&annotation.av);
    plain(&w.out)
}

/// The short name of `iri` for showing it: the prefix with the longest matching namespace, `:` left out; the IRI in
/// angle brackets if no prefix fits. Text that is read again takes [`field_name`].
pub fn short_name(iri: &str, prefixes: &Prefixes) -> String {
    Writer::new(prefixes).short_as(iri, false)
}

/// The short name of `iri` as fields and tokens write it, so that the field reader reads it as `iri` again: like
/// [`short_name`], but a name of the default prefix that alone would read as a keyword or a number keeps its `:`.
pub fn field_name(iri: &str, prefixes: &Prefixes) -> String {
    Writer::new(prefixes).short(iri)
}

/// The full IRI of `text` as fields and short names write it: `<IRI>`, `prefix:local` with a prefix
/// of `prefixes` or a built-in one, or a bare name of the default prefix. `None` if the prefix is unknown.
pub fn expand(text: &str, prefixes: &Prefixes) -> Option<String> {
    let text = text.trim();
    if let Some(full) = text.strip_prefix('<').and_then(|t| t.strip_suffix('>')) {
        return Some(full.to_owned());
    }
    let (name, local) = text.split_once(':').unwrap_or(("", text));
    let namespace = prefixes
        .get(name)
        .or_else(|| BUILT_IN.iter().find(|(n, _)| *n == name).map(|(_, ns)| *ns))?;
    Some(format!("{namespace}{local}"))
}

/// The prefixes of `prefixes` with the built-in ones (`owl`, `rdf`, `rdfs`, `xsd`, `xml`) that it does not declare,
/// as `(name, namespace)`: what short names may use.
pub fn with_built_in(prefixes: &Prefixes) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = prefixes
        .iter()
        .map(|(name, namespace)| (name.to_owned(), namespace.to_owned()))
        .collect();
    for (name, namespace) in BUILT_IN {
        if prefixes.get(name).is_none() {
            out.push((name.to_owned(), namespace.to_owned()));
        }
    }
    out
}

/// The namespaces whose IRIs a short name may write otherwise after the prefixes `names` changed from `old` to
/// `new`: the namespace each name had and has, a built-in one included. An IRI in none of them keeps its short name,
/// as it has the same prefixes to choose from.
pub fn namespaces_changed<'a>(
    old: &Prefixes,
    new: &Prefixes,
    names: impl IntoIterator<Item = &'a str>,
) -> Vec<String> {
    let (old, new) = (with_built_in(old), with_built_in(new));
    let mut out: Vec<String> = Vec::new();
    for name in names {
        for (_, namespace) in old.iter().chain(&new).filter(|(n, _)| n == name) {
            if !out.contains(namespace) {
                out.push(namespace.clone());
            }
        }
    }
    out
}

/// Prefixes most documents use without declaring them in Manchester Syntax.
const BUILT_IN: [(&str, &str); 5] = {
    let [a, b, c, d] = STANDARD_PREFIXES;
    [a, b, c, d, ("xml", crate::vocab::XML)]
};

/// Writes tokens into `out`; the parts of a component are its methods, so `frame` writes single parts too.
pub(crate) struct Writer<'a> {
    prefixes: &'a Prefixes,
    pub(crate) out: Vec<Token>,
}

impl<'a> Writer<'a> {
    pub(crate) fn new(prefixes: &'a Prefixes) -> Writer<'a> {
        Writer {
            prefixes,
            out: Vec::new(),
        }
    }

    fn keyword(&mut self, keyword: &'static str) {
        self.out.push(Token::Keyword(keyword));
    }

    fn space(&mut self) {
        self.out.push(Token::Space);
    }

    fn punct(&mut self, punct: &'static str) {
        self.out.push(Token::Punct(punct));
    }

    /// `keyword` with a space on each side.
    fn infix(&mut self, keyword: &'static str) {
        self.space();
        self.keyword(keyword);
        self.space();
    }

    /// `items`, separated by `, `.
    pub(crate) fn list<T>(&mut self, items: &[T], mut each: impl FnMut(&mut Self, &T)) {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                self.punct(",");
                self.space();
            }
            each(self, item);
        }
    }

    /// `items` except those `skip` matches, separated by `, `.
    pub(crate) fn others<T>(
        &mut self,
        items: &[T],
        skip: impl Fn(&T) -> bool,
        each: impl FnMut(&mut Self, &T),
    ) {
        let mut rest: Vec<&T> = items.iter().filter(|item| !skip(item)).collect();
        if rest.is_empty() {
            // `A EquivalentTo A`: show the entity itself rather than nothing.
            rest = items.iter().collect();
        }
        let mut each = each;
        self.list(&rest, |w, item| each(w, item));
    }

    /// The short name of `iri` as fields read it ([`field_name`]).
    pub(crate) fn short(&self, iri: &str) -> String {
        self.short_as(iri, true)
    }

    /// The short name of `iri`: the prefix with the longest matching namespace, the default prefix left out; the
    /// IRI in angle brackets if no prefix fits. To be read again, a name of the default prefix that alone would
    /// read as a keyword or a number keeps its `:`, and only prefixes the reader takes count.
    fn short_as(&self, iri: &str, read_again: bool) -> String {
        let declared = self.prefixes.iter();
        let built_in = BUILT_IN
            .iter()
            .filter(|(name, _)| self.prefixes.get(name).is_none())
            .map(|(name, namespace)| (*name, *namespace));
        let best = declared
            .chain(built_in)
            .filter(|(name, namespace)| {
                !namespace.is_empty()
                    && iri
                        .strip_prefix(namespace)
                        .is_some_and(|local| is_local_name(local, name.is_empty()))
                    && (!read_again || crate::manchester::is_declarable(name, namespace))
            })
            .max_by_key(|(name, namespace)| (namespace.len(), std::cmp::Reverse(name.len())));
        match best {
            Some(("", namespace)) => {
                let local = &iri[namespace.len()..];
                if read_again && !crate::manchester::is_bare_name(local) {
                    format!(":{local}")
                } else {
                    local.to_owned()
                }
            }
            Some((name, namespace)) => format!("{name}:{}", &iri[namespace.len()..]),
            None => format!("<{iri}>"),
        }
    }

    pub(crate) fn entity(&mut self, kind: EntityKind, iri: &Iri) {
        let text = self.short(iri);
        self.out.push(Token::Entity {
            kind,
            iri: iri.to_string(),
            text,
        });
    }

    pub(crate) fn iri(&mut self, iri: &Iri) {
        let text = self.short(iri);
        self.out.push(Token::Iri {
            iri: iri.to_string(),
            text,
        });
    }

    pub(crate) fn literal(&mut self, literal: &Literal<ArcStr>) {
        let quoted = format!("\"{}\"", escape(literal.literal()));
        let token = match literal {
            Literal::Simple { literal } => Token::Literal {
                value: literal.clone(),
                lang: None,
                datatype: None,
                text: quoted,
            },
            Literal::Language { literal, lang } => Token::Literal {
                value: literal.clone(),
                lang: Some(lang.clone()),
                datatype: None,
                text: format!("{quoted}@{lang}"),
            },
            Literal::Datatype {
                literal,
                datatype_iri,
            } => Token::Literal {
                value: literal.clone(),
                lang: None,
                datatype: Some(datatype_iri.to_string()),
                text: if is_number(literal, datatype_iri) {
                    literal.clone()
                } else {
                    format!("{quoted}^^{}", self.short(datatype_iri))
                },
            },
        };
        self.out.push(token);
    }

    pub(crate) fn individual(&mut self, individual: &Individual<ArcStr>) {
        match individual {
            Individual::Named(named) => self.entity(EntityKind::NamedIndividual, &named.0),
            Individual::Anonymous(anonymous) => self.anonymous(&anonymous.0),
        }
    }

    fn anonymous(&mut self, id: &ArcStr) {
        let id = if id.starts_with("_:") {
            id.to_string()
        } else {
            format!("_:{id}")
        };
        self.out.push(Token::Anonymous(id));
    }

    pub(crate) fn ope(&mut self, ope: &ObjectPropertyExpression<ArcStr>) {
        match ope {
            ObjectPropertyExpression::ObjectProperty(op) => {
                self.entity(EntityKind::ObjectProperty, &op.0);
            }
            ObjectPropertyExpression::InverseObjectProperty(op) => {
                self.keyword("inverse");
                self.space();
                self.entity(EntityKind::ObjectProperty, &op.0);
            }
        }
    }

    pub(crate) fn sub_ope(&mut self, sub: &SubObjectPropertyExpression<ArcStr>) {
        match sub {
            SubObjectPropertyExpression::ObjectPropertyExpression(ope) => self.ope(ope),
            SubObjectPropertyExpression::ObjectPropertyChain(chain) => {
                for (i, ope) in chain.iter().enumerate() {
                    if i > 0 {
                        self.infix("o");
                    }
                    self.ope(ope);
                }
            }
        }
    }

    pub(crate) fn property(&mut self, property: &PropertyExpression<ArcStr>) {
        match property {
            PropertyExpression::ObjectPropertyExpression(ope) => self.ope(ope),
            PropertyExpression::DataProperty(dp) => self.entity(EntityKind::DataProperty, &dp.0),
            PropertyExpression::AnnotationProperty(ap) => {
                self.entity(EntityKind::AnnotationProperty, &ap.0);
            }
        }
    }

    /// A class expression; `nested` puts a compound one in parentheses.
    fn class_expression(&mut self, ce: &ClassExpression<ArcStr>, nested: bool) {
        let atomic = matches!(
            ce,
            ClassExpression::Class(_) | ClassExpression::ObjectOneOf(_)
        );
        if nested && !atomic {
            self.punct("(");
        }
        match ce {
            ClassExpression::Class(class) => self.entity(EntityKind::Class, &class.0),
            ClassExpression::ObjectIntersectionOf(operands) => {
                self.joined(operands, "and", |w, ce| w.class_expression(ce, true));
            }
            ClassExpression::ObjectUnionOf(operands) => {
                self.joined(operands, "or", |w, ce| w.class_expression(ce, true));
            }
            ClassExpression::ObjectComplementOf(operand) => {
                self.keyword("not");
                self.space();
                self.class_expression(operand, true);
            }
            ClassExpression::ObjectOneOf(individuals) => {
                self.punct("{");
                self.list(individuals, Self::individual);
                self.punct("}");
            }
            ClassExpression::ObjectSomeValuesFrom { ope, bce } => {
                self.ope(ope);
                self.infix("some");
                self.class_expression(bce, true);
            }
            ClassExpression::ObjectAllValuesFrom { ope, bce } => {
                self.ope(ope);
                self.infix("only");
                self.class_expression(bce, true);
            }
            ClassExpression::ObjectHasValue { ope, i } => {
                self.ope(ope);
                self.infix("value");
                self.individual(i);
            }
            ClassExpression::ObjectHasSelf(ope) => {
                self.ope(ope);
                self.space();
                self.keyword("Self");
            }
            ClassExpression::ObjectMinCardinality { n, ope, bce } => {
                self.cardinality(|w| w.ope(ope), "min", *n, |w| w.class_expression(bce, true));
            }
            ClassExpression::ObjectMaxCardinality { n, ope, bce } => {
                self.cardinality(|w| w.ope(ope), "max", *n, |w| w.class_expression(bce, true));
            }
            ClassExpression::ObjectExactCardinality { n, ope, bce } => {
                self.cardinality(
                    |w| w.ope(ope),
                    "exactly",
                    *n,
                    |w| {
                        w.class_expression(bce, true);
                    },
                );
            }
            ClassExpression::DataSomeValuesFrom { dp, dr } => {
                self.entity(EntityKind::DataProperty, &dp.0);
                self.infix("some");
                self.data_range(dr, true);
            }
            ClassExpression::DataAllValuesFrom { dp, dr } => {
                self.entity(EntityKind::DataProperty, &dp.0);
                self.infix("only");
                self.data_range(dr, true);
            }
            ClassExpression::DataHasValue { dp, l } => {
                self.entity(EntityKind::DataProperty, &dp.0);
                self.infix("value");
                self.literal(l);
            }
            ClassExpression::DataMinCardinality { n, dp, dr } => {
                let dp = &dp.0;
                self.cardinality(
                    |w| w.entity(EntityKind::DataProperty, dp),
                    "min",
                    *n,
                    |w| {
                        w.data_range(dr, true);
                    },
                );
            }
            ClassExpression::DataMaxCardinality { n, dp, dr } => {
                let dp = &dp.0;
                self.cardinality(
                    |w| w.entity(EntityKind::DataProperty, dp),
                    "max",
                    *n,
                    |w| {
                        w.data_range(dr, true);
                    },
                );
            }
            ClassExpression::DataExactCardinality { n, dp, dr } => {
                let dp = &dp.0;
                self.cardinality(
                    |w| w.entity(EntityKind::DataProperty, dp),
                    "exactly",
                    *n,
                    |w| w.data_range(dr, true),
                );
            }
        }
        if nested && !atomic {
            self.punct(")");
        }
    }

    /// A class expression at the top of an entry: compound ones without parentheses.
    pub(crate) fn ce(&mut self, ce: &ClassExpression<ArcStr>) {
        self.class_expression(ce, false);
    }

    fn cardinality(
        &mut self,
        property: impl FnOnce(&mut Self),
        keyword: &'static str,
        n: u32,
        filler: impl FnOnce(&mut Self),
    ) {
        property(self);
        self.infix(keyword);
        self.out.push(Token::Number(n));
        self.space();
        filler(self);
    }

    fn joined<T>(
        &mut self,
        items: &[T],
        keyword: &'static str,
        mut each: impl FnMut(&mut Self, &T),
    ) {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                self.infix(keyword);
            }
            each(self, item);
        }
    }

    fn data_range(&mut self, dr: &DataRange<ArcStr>, nested: bool) {
        let atomic = matches!(
            dr,
            DataRange::Datatype(_) | DataRange::DataOneOf(_) | DataRange::DatatypeRestriction(..)
        );
        if nested && !atomic {
            self.punct("(");
        }
        match dr {
            DataRange::Datatype(datatype) => self.entity(EntityKind::Datatype, &datatype.0),
            DataRange::DataIntersectionOf(operands) => {
                self.joined(operands, "and", |w, dr| w.data_range(dr, true));
            }
            DataRange::DataUnionOf(operands) => {
                self.joined(operands, "or", |w, dr| w.data_range(dr, true));
            }
            DataRange::DataComplementOf(operand) => {
                self.keyword("not");
                self.space();
                self.data_range(operand, true);
            }
            DataRange::DataOneOf(literals) => {
                self.punct("{");
                self.list(literals, Self::literal);
                self.punct("}");
            }
            DataRange::DatatypeRestriction(datatype, facets) => {
                self.entity(EntityKind::Datatype, &datatype.0);
                self.punct("[");
                self.list(facets, Self::facet);
                self.punct("]");
            }
        }
        if nested && !atomic {
            self.punct(")");
        }
    }

    /// A data range at the top of an entry.
    pub(crate) fn dr(&mut self, dr: &DataRange<ArcStr>) {
        self.data_range(dr, false);
    }

    fn facet(&mut self, facet: &FacetRestriction<ArcStr>) {
        let iri: &str = facet.f.as_ref();
        let name = iri.rsplit('#').next().unwrap_or(iri);
        self.keyword(match name {
            "minInclusive" => ">=",
            "minExclusive" => ">",
            "maxInclusive" => "<=",
            "maxExclusive" => "<",
            "length" => "length",
            "minLength" => "minLength",
            "maxLength" => "maxLength",
            "pattern" => "pattern",
            "langRange" => "langRange",
            "totalDigits" => "totalDigits",
            "fractionDigits" => "fractionDigits",
            _ => "facet",
        });
        self.space();
        self.literal(&facet.l);
    }

    pub(crate) fn annotation_value(&mut self, value: &AnnotationValue<ArcStr>) {
        match value {
            AnnotationValue::Literal(literal) => self.literal(literal),
            AnnotationValue::IRI(iri) => self.iri(iri),
            AnnotationValue::AnonymousIndividual(anonymous) => self.anonymous(&anonymous.0),
        }
    }

    pub(crate) fn annotation(&mut self, annotation: &Annotation) {
        self.entity(EntityKind::AnnotationProperty, &annotation.ap.0);
        self.space();
        self.annotation_value(&annotation.av);
    }

    fn annotation_subject(&mut self, subject: &AnnotationSubject<ArcStr>) {
        match subject {
            AnnotationSubject::IRI(iri) => self.iri(iri),
            AnnotationSubject::AnonymousIndividual(anonymous) => self.anonymous(&anonymous.0),
        }
    }

    /// `subject keyword object`.
    fn binary(
        &mut self,
        subject: impl FnOnce(&mut Self),
        keyword: &'static str,
        object: impl FnOnce(&mut Self),
    ) {
        subject(self);
        self.infix(keyword);
        object(self);
    }

    /// An n-ary axiom: `a keyword b` for two operands, `Section: a, b, c` for more.
    fn n_ary<T>(
        &mut self,
        items: &[T],
        keyword: &'static str,
        section: &'static str,
        mut each: impl FnMut(&mut Self, &T),
    ) {
        if let [a, b] = items {
            each(self, a);
            self.infix(keyword);
            each(self, b);
        } else {
            self.keyword(section);
            self.space();
            self.list(items, each);
        }
    }

    /// `Keyword: operand`, for characteristics and header components.
    fn section(&mut self, keyword: &'static str, operand: impl FnOnce(&mut Self)) {
        self.keyword(keyword);
        self.space();
        operand(self);
    }

    fn declaration(&mut self, keyword: &'static str, kind: EntityKind, iri: &Iri) {
        self.keyword("Declaration");
        self.punct("(");
        self.keyword(keyword);
        self.punct("(");
        self.entity(kind, iri);
        self.punct(")");
        self.punct(")");
    }

    pub(crate) fn component(&mut self, comp: &Comp) {
        use EntityKind as K;
        match &comp.component {
            Component::OntologyID(id) => {
                self.keyword("Ontology:");
                for iri in [&id.iri, &id.viri].into_iter().flatten() {
                    self.space();
                    self.iri(iri);
                }
            }
            Component::Import(import) => self.section("Import:", |w| w.iri(&import.0)),
            Component::OntologyAnnotation(annotation) => {
                self.section("Annotations:", |w| w.annotation(&annotation.0));
            }
            Component::DeclareClass(d) => self.declaration("Class", K::Class, &d.0.0),
            Component::DeclareObjectProperty(d) => {
                self.declaration("ObjectProperty", K::ObjectProperty, &d.0.0);
            }
            Component::DeclareAnnotationProperty(d) => {
                self.declaration("AnnotationProperty", K::AnnotationProperty, &d.0.0);
            }
            Component::DeclareDataProperty(d) => {
                self.declaration("DataProperty", K::DataProperty, &d.0.0);
            }
            Component::DeclareNamedIndividual(d) => {
                self.declaration("NamedIndividual", K::NamedIndividual, &d.0.0);
            }
            Component::DeclareDatatype(d) => self.declaration("Datatype", K::Datatype, &d.0.0),
            Component::SubClassOf(a) => {
                self.binary(|w| w.ce(&a.sub), "SubClassOf", |w| w.ce(&a.sup));
            }
            Component::EquivalentClasses(a) => {
                self.n_ary(&a.0, "EquivalentTo", "EquivalentClasses:", Self::ce);
            }
            Component::DisjointClasses(a) => {
                self.n_ary(&a.0, "DisjointWith", "DisjointClasses:", Self::ce);
            }
            Component::DisjointUnion(a) => self.binary(
                |w| w.entity(K::Class, &a.0.0),
                "DisjointUnionOf",
                |w| w.list(&a.1, Self::ce),
            ),
            Component::SubObjectPropertyOf(a) => {
                self.binary(|w| w.sub_ope(&a.sub), "SubPropertyOf", |w| w.ope(&a.sup));
            }
            Component::EquivalentObjectProperties(a) => {
                self.n_ary(&a.0, "EquivalentTo", "EquivalentProperties:", Self::ope);
            }
            Component::DisjointObjectProperties(a) => {
                self.n_ary(&a.0, "DisjointWith", "DisjointProperties:", Self::ope);
            }
            Component::InverseObjectProperties(a) => self.binary(
                |w| w.entity(K::ObjectProperty, &a.0.0),
                "InverseOf",
                |w| w.entity(K::ObjectProperty, &a.1.0),
            ),
            Component::ObjectPropertyDomain(a) => {
                self.binary(|w| w.ope(&a.ope), "Domain", |w| w.ce(&a.ce));
            }
            Component::ObjectPropertyRange(a) => {
                self.binary(|w| w.ope(&a.ope), "Range", |w| w.ce(&a.ce));
            }
            Component::FunctionalObjectProperty(a) => self.section("Functional:", |w| w.ope(&a.0)),
            Component::InverseFunctionalObjectProperty(a) => {
                self.section("InverseFunctional:", |w| w.ope(&a.0));
            }
            Component::ReflexiveObjectProperty(a) => self.section("Reflexive:", |w| w.ope(&a.0)),
            Component::IrreflexiveObjectProperty(a) => {
                self.section("Irreflexive:", |w| w.ope(&a.0));
            }
            Component::SymmetricObjectProperty(a) => self.section("Symmetric:", |w| w.ope(&a.0)),
            Component::AsymmetricObjectProperty(a) => self.section("Asymmetric:", |w| w.ope(&a.0)),
            Component::TransitiveObjectProperty(a) => self.section("Transitive:", |w| w.ope(&a.0)),
            Component::SubDataPropertyOf(a) => self.binary(
                |w| w.entity(K::DataProperty, &a.sub.0),
                "SubPropertyOf",
                |w| w.entity(K::DataProperty, &a.sup.0),
            ),
            Component::EquivalentDataProperties(a) => {
                self.n_ary(&a.0, "EquivalentTo", "EquivalentProperties:", |w, dp| {
                    w.entity(K::DataProperty, &dp.0);
                });
            }
            Component::DisjointDataProperties(a) => {
                self.n_ary(&a.0, "DisjointWith", "DisjointProperties:", |w, dp| {
                    w.entity(K::DataProperty, &dp.0);
                });
            }
            Component::DataPropertyDomain(a) => self.binary(
                |w| w.entity(K::DataProperty, &a.dp.0),
                "Domain",
                |w| w.ce(&a.ce),
            ),
            Component::DataPropertyRange(a) => self.binary(
                |w| w.entity(K::DataProperty, &a.dp.0),
                "Range",
                |w| w.dr(&a.dr),
            ),
            Component::FunctionalDataProperty(a) => {
                self.section("Functional:", |w| w.entity(K::DataProperty, &a.0.0));
            }
            Component::DatatypeDefinition(a) => self.binary(
                |w| w.entity(K::Datatype, &a.kind.0),
                "EquivalentTo",
                |w| w.dr(&a.range),
            ),
            Component::HasKey(a) => {
                self.binary(
                    |w| w.ce(&a.ce),
                    "HasKey",
                    |w| w.list(&a.vpe, Self::property),
                );
            }
            Component::SameIndividual(a) => {
                self.n_ary(&a.0, "SameAs", "SameIndividual:", Self::individual);
            }
            Component::DifferentIndividuals(a) => {
                self.n_ary(
                    &a.0,
                    "DifferentFrom",
                    "DifferentIndividuals:",
                    Self::individual,
                );
            }
            Component::ClassAssertion(a) => {
                self.binary(|w| w.individual(&a.i), "Type", |w| w.ce(&a.ce));
            }
            Component::ObjectPropertyAssertion(a) => {
                self.individual(&a.from);
                self.space();
                self.ope(&a.ope);
                self.space();
                self.individual(&a.to);
            }
            Component::NegativeObjectPropertyAssertion(a) => {
                self.individual(&a.from);
                self.infix("not");
                self.ope(&a.ope);
                self.space();
                self.individual(&a.to);
            }
            Component::DataPropertyAssertion(a) => {
                self.individual(&a.from);
                self.space();
                self.entity(K::DataProperty, &a.dp.0);
                self.space();
                self.literal(&a.to);
            }
            Component::NegativeDataPropertyAssertion(a) => {
                self.individual(&a.from);
                self.infix("not");
                self.entity(K::DataProperty, &a.dp.0);
                self.space();
                self.literal(&a.to);
            }
            Component::AnnotationAssertion(a) => {
                self.annotation_subject(&a.subject);
                self.space();
                self.annotation(&a.ann);
            }
            Component::SubAnnotationPropertyOf(a) => self.binary(
                |w| w.entity(K::AnnotationProperty, &a.sub.0),
                "SubPropertyOf",
                |w| w.entity(K::AnnotationProperty, &a.sup.0),
            ),
            Component::AnnotationPropertyDomain(a) => self.binary(
                |w| w.entity(K::AnnotationProperty, &a.ap.0),
                "Domain",
                |w| w.iri(&a.iri),
            ),
            Component::AnnotationPropertyRange(a) => self.binary(
                |w| w.entity(K::AnnotationProperty, &a.ap.0),
                "Range",
                |w| w.iri(&a.iri),
            ),
            Component::DocIRI(_) | Component::Rule(_) => {
                let text = crate::functional(comp, self.prefixes);
                self.out.push(Token::Functional(text));
            }
        }
    }
}

/// Whether `local` can follow a prefix in a short name ([`crate::prefixes::is_local_name`]); after the default
/// prefix it must not be empty, since the name would vanish.
fn is_local_name(local: &str, default: bool) -> bool {
    !(default && local.is_empty()) && crate::prefixes::is_local_name(local)
}

/// Whether `literal` of type `datatype` can be written bare in Manchester Syntax: an `xsd:integer` or
/// `xsd:decimal` in the grammar's number form (`85`, `-273.15`).
fn is_number(literal: &str, datatype: &Iri) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let unsigned = literal.strip_prefix(['+', '-']).unwrap_or(literal);
    match datatype.as_ref() {
        crate::xsd!("integer") => digits(unsigned),
        crate::xsd!("decimal") => unsigned
            .split_once('.')
            .is_some_and(|(int, frac)| digits(int) && digits(frac)),
        _ => false,
    }
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use horned_owl::model::{Build, ClassExpression, SubClassOf};

    use super::*;

    fn prefixes() -> Prefixes {
        let mut prefixes = Prefixes::default();
        prefixes.set("", "http://e/");
        prefixes.set("ex", "http://e/x/");
        prefixes
    }

    #[test]
    fn only_iris_in_a_changed_namespace_change_their_short_name() {
        let old = prefixes();
        let iris = [
            "http://e/Machine",
            "http://e/x/Part",
            "http://e/x/y/Bolt",
            "http://f/Other",
            "http://www.w3.org/2002/07/owl#Thing",
            "http://www.w3.org/2001/XMLSchema#date",
        ];
        let changes: [(&str, Option<&str>); 5] = [
            ("y", Some("http://e/x/y/")),
            ("ex", None),
            ("ex", Some("http://f/")),
            ("owl", Some("http://e/owl#")),
            ("", Some("http://e/x/")),
        ];
        for (name, namespace) in changes {
            let mut new = old.clone();
            match namespace {
                Some(namespace) => {
                    new.set(name, namespace);
                }
                None => {
                    new.remove(name);
                }
            }
            let changed = namespaces_changed(&old, &new, [name]);
            for iri in iris {
                let inside = changed.iter().any(|ns| iri.starts_with(ns.as_str()));
                if !inside {
                    assert_eq!(
                        short_name(iri, &old),
                        short_name(iri, &new),
                        "{name} -> {namespace:?}: {iri}"
                    );
                }
            }
        }
        // A change that writes some IRI otherwise names its namespace.
        let mut new = old.clone();
        new.set("y", "http://e/x/y/");
        assert_eq!(namespaces_changed(&old, &new, ["y"]), ["http://e/x/y/"]);
        assert_ne!(
            short_name("http://e/x/y/Bolt", &old),
            short_name("http://e/x/y/Bolt", &new)
        );
    }

    #[test]
    fn short_names_take_the_longest_namespace_and_drop_the_default_prefix() {
        let prefixes = prefixes();
        let w = Writer::new(&prefixes);
        assert_eq!(w.short("http://e/Machine"), "Machine");
        assert_eq!(w.short("http://e/x/Part"), "ex:Part");
        assert_eq!(w.short("http://www.w3.org/2001/XMLSchema#date"), "xsd:date");
        assert_eq!(w.short("http://e/a/b"), "<http://e/a/b>");
        assert_eq!(w.short("http://e/"), "<http://e/>");
    }

    #[test]
    fn restrictions_nest_in_parentheses() {
        let b = Build::new_arc();
        let class = |name: &str| ClassExpression::Class(b.class(format!("http://e/{name}")));
        let some = ClassExpression::ObjectSomeValuesFrom {
            ope: ObjectPropertyExpression::ObjectProperty(b.object_property("http://e/hasPart")),
            bce: Box::new(class("Spindle")),
        };
        let comp: Comp = Component::SubClassOf(SubClassOf {
            sub: ClassExpression::ObjectIntersectionOf(vec![class("Machine"), some]),
            sup: class("CNCMachine"),
        })
        .into();
        let tokens = component(&comp, &prefixes());
        assert_eq!(
            plain(&tokens),
            "Machine and (hasPart some Spindle) SubClassOf CNCMachine"
        );
        assert!(matches!(
            &tokens[0],
            Token::Entity { kind: EntityKind::Class, iri, .. } if iri == "http://e/Machine"
        ));
    }

    #[test]
    fn literals_show_language_and_datatype() {
        let prefixes = prefixes();
        let mut w = Writer::new(&prefixes);
        w.literal(&Literal::Language {
            literal: "a \"b\"".to_owned(),
            lang: "en".to_owned(),
        });
        w.literal(&Literal::Datatype {
            literal: "2.5".to_owned(),
            datatype_iri: Build::new_arc().iri("http://www.w3.org/2001/XMLSchema#decimal"),
        });
        w.literal(&Literal::Datatype {
            literal: "1e3".to_owned(),
            datatype_iri: Build::new_arc().iri("http://www.w3.org/2001/XMLSchema#decimal"),
        });
        assert_eq!(plain(&w.out), "\"a \\\"b\\\"\"@en2.5\"1e3\"^^xsd:decimal");
    }
}
