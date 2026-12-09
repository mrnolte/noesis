//! OWL API conventions for the format-preserving RDF/XML writer: the order of
//! components, how it splits IRIs into namespace and local name, and how it names a new prefix.
//!
//! The OWL API sorts the axioms of an entity before it writes them as property elements: by axiom type
//! (`AxiomType` index), then by their parts (`OWLObject.compareTo`: type index first, then the components in
//! order). [`order_key`] reproduces that order closely enough to decide where a new property element goes.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use horned_owl::model::{
    Annotation, AnnotationSubject, AnnotationValue, ArcStr, Atom, ClassExpression, Component,
    DArgument, DataRange, IArgument, Individual, Literal, ObjectPropertyExpression,
    PropertyExpression, SubObjectPropertyExpression,
};

use crate::Comp;

/// A sort key that orders components as the OWL API does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OrderKey {
    /// A number: a type index, a cardinality.
    Int(i64),
    /// A string: part of an IRI, a lexical form, a language tag.
    Text(String),
    /// A sequence compared element by element.
    List(Vec<OrderKey>),
}

use OrderKey::{Int, List, Text};

/// The key of `comp` in the order the OWL API writes components of one subject.
pub fn order_key(comp: &Comp) -> OrderKey {
    let mut parts = component(&comp.component);
    parts.push(annotations(&comp.ann));
    List(parts)
}

/// `a` and `b` compared as the OWL API compares IRIs: namespace first, then local name.
pub fn compare_iris(a: &str, b: &str) -> Ordering {
    split_iri(a).cmp(&split_iri(b))
}

/// The namespace and local name of `iri` as the OWL API splits it: the local name is the longest suffix that is
/// an NCName (`XMLUtils.getNCNameSuffix`); without one, the whole IRI is the namespace.
pub fn split_iri(iri: &str) -> (&str, &str) {
    let mut start = None;
    for (i, c) in iri.char_indices().rev() {
        if is_ncname_start_char(c) {
            start = Some(i);
        }
        if !is_ncname_char(c) {
            break;
        }
    }
    match start {
        Some(at) => iri.split_at(at),
        None => (iri, ""),
    }
}

/// Whether `name` is an NCName: an XML name without colon.
pub fn is_ncname(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(is_ncname_start_char) && chars.all(is_ncname_char)
}

/// Whether `c` may start an NCName (XML 1.0, fifth edition, without `:`): a name start character of Turtle, or `_`.
pub fn is_ncname_start_char(c: char) -> bool {
    c == '_' || crate::prefixes::is_name_start_char(c)
}

/// Whether `c` may continue an NCName: a name character of Turtle, or `.`.
pub fn is_ncname_char(c: char) -> bool {
    c == '.' || crate::prefixes::is_name_char(c)
}

/// Prefixes the OWL API always uses for their namespaces (`NamespaceUtil`).
const STANDARD: [(&str, &str); 6] = [
    (crate::vocab::OWL, "owl"),
    (crate::vocab::RDFS, "rdfs"),
    (crate::vocab::RDF, "rdf"),
    (crate::vocab::XSD, "xsd"),
    ("http://purl.org/dc/elements/1.1/", "dc"),
    ("http://www.w3.org/2004/02/skos/core#", "skos"),
];

/// The prefix name the OWL API makes up for `namespace` (`NamespaceUtil.generatePrefix`): the standard one if it
/// has one, else the last NCName segment of the namespace up to a full stop (`…/pizza.owl#` → `pizza`), else `p`;
/// if that is `taken` (or a standard name), the name with the first free number appended.
pub fn generate_prefix(namespace: &str, taken: &BTreeSet<String>) -> String {
    let standard_names: Vec<&str> = STANDARD.iter().map(|(_, name)| *name).collect();
    if let Some((_, name)) = STANDARD.iter().find(|(ns, _)| *ns == namespace)
        && !taken.contains(*name)
    {
        return (*name).to_owned();
    }
    let chars: Vec<(usize, char)> = namespace.char_indices().collect();
    let mut start = None;
    for &(i, c) in chars.iter().rev() {
        if is_ncname_start_char(c) {
            start = Some(i);
        } else if start.is_some() && !is_ncname_char(c) {
            break;
        }
    }
    let computed = match start {
        Some(at) => {
            let rest = &namespace[at..];
            let end = rest
                .char_indices()
                .skip(1)
                .find(|&(_, c)| !is_ncname_char(c) || c == '.')
                .map_or(rest.len(), |(i, _)| i);
            rest[..end].to_owned()
        }
        None => "p".to_owned(),
    };
    let free = |name: &str| !taken.contains(name) && !standard_names.contains(&name);
    if free(&computed) {
        return computed;
    }
    (1..)
        .map(|n| format!("{computed}{n}"))
        .find(|name| free(name))
        .unwrap_or(computed)
}

fn iri(text: &str) -> OrderKey {
    let (namespace, local) = split_iri(text);
    List(vec![
        Int(0),
        Text(namespace.to_owned()),
        Text(local.to_owned()),
    ])
}

fn entity(type_index: i64, text: &str) -> OrderKey {
    List(vec![Int(type_index), iri(text)])
}

fn sorted(mut keys: Vec<OrderKey>) -> OrderKey {
    keys.sort();
    List(keys)
}

fn annotations(ann: &crate::Annotations) -> OrderKey {
    sorted(ann.iter().map(annotation).collect())
}

fn annotation(a: &Annotation<ArcStr>) -> OrderKey {
    List(vec![
        Int(5001),
        entity(1006, &a.ap.0),
        annotation_value(&a.av),
        annotations(&a.ann),
    ])
}

fn annotation_value(value: &AnnotationValue<ArcStr>) -> OrderKey {
    match value {
        AnnotationValue::Literal(l) => literal(l),
        AnnotationValue::IRI(i) => iri(i),
        AnnotationValue::AnonymousIndividual(a) => List(vec![Int(1007), Text(a.0.to_string())]),
    }
}

fn literal(l: &Literal<ArcStr>) -> OrderKey {
    let (datatype, value, lang) = match l {
        Literal::Simple { literal } => (crate::vocab::XSD_STRING, literal.as_str(), ""),
        Literal::Language { literal, lang } => (
            crate::vocab::RDF_LANG_STRING,
            literal.as_str(),
            lang.as_str(),
        ),
        Literal::Datatype {
            literal,
            datatype_iri,
        } => (datatype_iri.as_ref(), literal.as_str(), ""),
    };
    List(vec![
        Int(4008),
        entity(4001, datatype),
        Text(value.to_owned()),
        Text(lang.to_owned()),
    ])
}

fn individual(i: &Individual<ArcStr>) -> OrderKey {
    match i {
        Individual::Named(n) => entity(1005, &n.0),
        Individual::Anonymous(a) => List(vec![Int(1007), Text(a.0.to_string())]),
    }
}

fn object_property(ope: &ObjectPropertyExpression<ArcStr>) -> OrderKey {
    match ope {
        ObjectPropertyExpression::ObjectProperty(p) => entity(1002, &p.0),
        ObjectPropertyExpression::InverseObjectProperty(p) => {
            List(vec![Int(1003), entity(1002, &p.0)])
        }
    }
}

fn class_expression(ce: &ClassExpression<ArcStr>) -> OrderKey {
    use ClassExpression as C;
    let n = |n: &u32| Int(i64::from(*n));
    List(match ce {
        C::Class(c) => vec![Int(1001), iri(&c.0)],
        C::ObjectIntersectionOf(list) => vec![
            Int(3001),
            sorted(list.iter().map(class_expression).collect()),
        ],
        C::ObjectUnionOf(list) => vec![
            Int(3002),
            sorted(list.iter().map(class_expression).collect()),
        ],
        C::ObjectComplementOf(ce) => vec![Int(3003), class_expression(ce)],
        C::ObjectOneOf(list) => vec![Int(3004), sorted(list.iter().map(individual).collect())],
        C::ObjectSomeValuesFrom { ope, bce } => {
            vec![Int(3005), object_property(ope), class_expression(bce)]
        }
        C::ObjectAllValuesFrom { ope, bce } => {
            vec![Int(3006), object_property(ope), class_expression(bce)]
        }
        C::ObjectHasValue { ope, i } => vec![Int(3007), object_property(ope), individual(i)],
        C::ObjectMinCardinality { n: k, ope, bce } => {
            vec![Int(3008), object_property(ope), n(k), class_expression(bce)]
        }
        C::ObjectExactCardinality { n: k, ope, bce } => {
            vec![Int(3009), object_property(ope), n(k), class_expression(bce)]
        }
        C::ObjectMaxCardinality { n: k, ope, bce } => {
            vec![Int(3010), object_property(ope), n(k), class_expression(bce)]
        }
        C::ObjectHasSelf(ope) => vec![Int(3011), object_property(ope)],
        C::DataSomeValuesFrom { dp, dr } => vec![Int(3012), entity(1004, &dp.0), data_range(dr)],
        C::DataAllValuesFrom { dp, dr } => vec![Int(3013), entity(1004, &dp.0), data_range(dr)],
        C::DataHasValue { dp, l } => vec![Int(3014), entity(1004, &dp.0), literal(l)],
        C::DataMinCardinality { n: k, dp, dr } => {
            vec![Int(3015), entity(1004, &dp.0), n(k), data_range(dr)]
        }
        C::DataExactCardinality { n: k, dp, dr } => {
            vec![Int(3016), entity(1004, &dp.0), n(k), data_range(dr)]
        }
        C::DataMaxCardinality { n: k, dp, dr } => {
            vec![Int(3017), entity(1004, &dp.0), n(k), data_range(dr)]
        }
    })
}

fn data_range(dr: &DataRange<ArcStr>) -> OrderKey {
    List(match dr {
        DataRange::Datatype(d) => vec![Int(4001), iri(&d.0)],
        DataRange::DataComplementOf(dr) => vec![Int(4002), data_range(dr)],
        DataRange::DataOneOf(list) => vec![Int(4003), sorted(list.iter().map(literal).collect())],
        DataRange::DataIntersectionOf(list) => {
            vec![Int(4004), sorted(list.iter().map(data_range).collect())]
        }
        DataRange::DataUnionOf(list) => {
            vec![Int(4005), sorted(list.iter().map(data_range).collect())]
        }
        DataRange::DatatypeRestriction(d, facets) => vec![
            Int(4006),
            entity(4001, &d.0),
            sorted(
                facets
                    .iter()
                    .map(|f| List(vec![Int(4007), Text(format!("{:?}", f.f)), literal(&f.l)]))
                    .collect(),
            ),
        ],
    })
}

fn property(pe: &PropertyExpression<ArcStr>) -> OrderKey {
    match pe {
        PropertyExpression::ObjectPropertyExpression(ope) => object_property(ope),
        PropertyExpression::DataProperty(dp) => entity(1004, &dp.0),
        PropertyExpression::AnnotationProperty(ap) => entity(1006, &ap.0),
    }
}

fn i_argument(arg: &IArgument<ArcStr>) -> OrderKey {
    match arg {
        IArgument::Individual(i) => individual(i),
        IArgument::Variable(v) => List(vec![Int(6006), iri(&v.0)]),
    }
}

fn d_argument(arg: &DArgument<ArcStr>) -> OrderKey {
    match arg {
        DArgument::Literal(l) => literal(l),
        DArgument::Variable(v) => List(vec![Int(6006), iri(&v.0)]),
    }
}

fn atom(a: &Atom<ArcStr>) -> OrderKey {
    List(match a {
        Atom::ClassAtom { pred, arg } => vec![Int(6001), class_expression(pred), i_argument(arg)],
        Atom::DataRangeAtom { pred, arg } => vec![Int(6002), data_range(pred), d_argument(arg)],
        Atom::ObjectPropertyAtom { pred, args } => vec![
            Int(6003),
            object_property(pred),
            i_argument(&args.0),
            i_argument(&args.1),
        ],
        Atom::DataPropertyAtom { pred, args } => vec![
            Int(6004),
            entity(1004, &pred.0),
            d_argument(&args.0),
            d_argument(&args.1),
        ],
        Atom::BuiltInAtom { pred, args } => vec![
            Int(6005),
            iri(pred),
            List(args.iter().map(d_argument).collect()),
        ],
        Atom::SameIndividualAtom(a, b) => vec![Int(6007), i_argument(a), i_argument(b)],
        Atom::DifferentIndividualsAtom(a, b) => vec![Int(6008), i_argument(a), i_argument(b)],
    })
}

/// The type index and the components of a component without its annotations.
fn component(c: &Component<ArcStr>) -> Vec<OrderKey> {
    use Component as X;
    let axiom = |index: i64| Int(2000 + index);
    let ces =
        |list: &Vec<ClassExpression<ArcStr>>| sorted(list.iter().map(class_expression).collect());
    let opes = |list: &Vec<ObjectPropertyExpression<ArcStr>>| {
        sorted(list.iter().map(object_property).collect())
    };
    match c {
        // Not axioms of an entity; they stand in the ontology header.
        X::OntologyID(_) | X::DocIRI(_) => vec![Int(0)],
        X::Import(i) => vec![Int(1), iri(&i.0)],
        X::OntologyAnnotation(a) => vec![Int(2), annotation(&a.0)],
        X::DeclareClass(e) => vec![axiom(0), entity(1001, &e.0)],
        X::DeclareObjectProperty(e) => vec![axiom(0), entity(1002, &e.0)],
        X::DeclareDataProperty(e) => vec![axiom(0), entity(1004, &e.0)],
        X::DeclareNamedIndividual(e) => vec![axiom(0), entity(1005, &e.0)],
        X::DeclareAnnotationProperty(e) => vec![axiom(0), entity(1006, &e.0)],
        X::DeclareDatatype(e) => vec![axiom(0), entity(4001, &e.0)],
        X::EquivalentClasses(list) => vec![axiom(1), ces(&list.0)],
        X::SubClassOf(a) => vec![axiom(2), class_expression(&a.sub), class_expression(&a.sup)],
        X::DisjointClasses(list) => vec![axiom(3), ces(&list.0)],
        X::DisjointUnion(a) => vec![axiom(4), entity(1001, &(a.0).0), ces(&a.1)],
        X::ClassAssertion(a) => vec![axiom(5), individual(&a.i), class_expression(&a.ce)],
        X::SameIndividual(a) => vec![axiom(6), sorted(a.0.iter().map(individual).collect())],
        X::DifferentIndividuals(a) => vec![axiom(7), sorted(a.0.iter().map(individual).collect())],
        X::ObjectPropertyAssertion(a) => vec![
            axiom(8),
            individual(&a.from),
            object_property(&a.ope),
            individual(&a.to),
        ],
        X::NegativeObjectPropertyAssertion(a) => vec![
            axiom(9),
            individual(&a.from),
            object_property(&a.ope),
            individual(&a.to),
        ],
        X::DataPropertyAssertion(a) => vec![
            axiom(10),
            individual(&a.from),
            entity(1004, &a.dp.0),
            literal(&a.to),
        ],
        X::NegativeDataPropertyAssertion(a) => vec![
            axiom(11),
            individual(&a.from),
            entity(1004, &a.dp.0),
            literal(&a.to),
        ],
        X::EquivalentObjectProperties(a) => vec![axiom(12), opes(&a.0)],
        X::SubObjectPropertyOf(a) => match &a.sub {
            SubObjectPropertyExpression::ObjectPropertyChain(chain) => vec![
                axiom(25),
                List(chain.iter().map(object_property).collect()),
                object_property(&a.sup),
            ],
            SubObjectPropertyExpression::ObjectPropertyExpression(sub) => {
                vec![axiom(13), object_property(sub), object_property(&a.sup)]
            }
        },
        X::InverseObjectProperties(a) => {
            vec![axiom(14), entity(1002, &(a.0).0), entity(1002, &(a.1).0)]
        }
        X::FunctionalObjectProperty(a) => vec![axiom(15), object_property(&a.0)],
        X::InverseFunctionalObjectProperty(a) => vec![axiom(16), object_property(&a.0)],
        X::SymmetricObjectProperty(a) => vec![axiom(17), object_property(&a.0)],
        X::AsymmetricObjectProperty(a) => vec![axiom(18), object_property(&a.0)],
        X::TransitiveObjectProperty(a) => vec![axiom(19), object_property(&a.0)],
        X::ReflexiveObjectProperty(a) => vec![axiom(20), object_property(&a.0)],
        X::IrreflexiveObjectProperty(a) => vec![axiom(21), object_property(&a.0)],
        X::ObjectPropertyDomain(a) => {
            vec![axiom(22), object_property(&a.ope), class_expression(&a.ce)]
        }
        X::ObjectPropertyRange(a) => {
            vec![axiom(23), object_property(&a.ope), class_expression(&a.ce)]
        }
        X::DisjointObjectProperties(a) => vec![axiom(24), opes(&a.0)],
        X::EquivalentDataProperties(a) => vec![
            axiom(26),
            sorted(a.0.iter().map(|p| entity(1004, &p.0)).collect()),
        ],
        X::SubDataPropertyOf(a) => vec![axiom(27), entity(1004, &a.sub.0), entity(1004, &a.sup.0)],
        X::FunctionalDataProperty(a) => vec![axiom(28), entity(1004, &(a.0).0)],
        X::DataPropertyDomain(a) => {
            vec![axiom(29), entity(1004, &a.dp.0), class_expression(&a.ce)]
        }
        X::DataPropertyRange(a) => vec![axiom(30), entity(1004, &a.dp.0), data_range(&a.dr)],
        X::DisjointDataProperties(a) => vec![
            axiom(31),
            sorted(a.0.iter().map(|p| entity(1004, &p.0)).collect()),
        ],
        X::HasKey(a) => vec![
            axiom(32),
            class_expression(&a.ce),
            sorted(a.vpe.iter().map(property).collect()),
        ],
        X::Rule(a) => vec![
            axiom(33),
            List(a.body.iter().map(atom).collect()),
            List(a.head.iter().map(atom).collect()),
        ],
        X::AnnotationAssertion(a) => {
            let subject = match &a.subject {
                AnnotationSubject::IRI(i) => iri(i),
                AnnotationSubject::AnonymousIndividual(x) => {
                    List(vec![Int(1007), Text(x.0.to_string())])
                }
            };
            vec![
                axiom(34),
                subject,
                entity(1006, &a.ann.ap.0),
                annotation_value(&a.ann.av),
            ]
        }
        X::SubAnnotationPropertyOf(a) => {
            vec![axiom(35), entity(1006, &a.sub.0), entity(1006, &a.sup.0)]
        }
        X::AnnotationPropertyRange(a) => vec![axiom(36), entity(1006, &a.ap.0), iri(&a.iri)],
        X::AnnotationPropertyDomain(a) => vec![axiom(37), entity(1006, &a.ap.0), iri(&a.iri)],
        X::DatatypeDefinition(a) => vec![axiom(38), entity(4001, &a.kind.0), data_range(&a.range)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horned_owl::model::{Build, SubClassOf};

    #[test]
    fn prefix_and_ncname_characters_differ_only_in_underscore_and_full_stop() {
        use crate::prefixes::{is_name_char, is_name_start_char};
        for c in (0..=0x10FFFF).filter_map(char::from_u32) {
            assert_eq!(
                is_ncname_start_char(c),
                is_name_start_char(c) || c == '_',
                "{c:?}"
            );
            assert_eq!(is_ncname_char(c), is_name_char(c) || c == '.', "{c:?}");
        }
    }

    /// The ends of the ranges of `NameStartChar` (XML 1.0, fifth edition), written out apart from the shared table.
    #[test]
    fn ncname_start_ranges_end_where_xml_says() {
        let inside = [
            '\u{C0}',
            '\u{D6}',
            '\u{D8}',
            '\u{F6}',
            '\u{F8}',
            '\u{2FF}',
            '\u{370}',
            '\u{37D}',
            '\u{37F}',
            '\u{1FFF}',
            '\u{200C}',
            '\u{200D}',
            '\u{2070}',
            '\u{218F}',
            '\u{2C00}',
            '\u{2FEF}',
            '\u{3001}',
            '\u{D7FF}',
            '\u{F900}',
            '\u{FDCF}',
            '\u{FDF0}',
            '\u{FFFD}',
            '\u{10000}',
            '\u{EFFFF}',
        ];
        let outside = [
            '\u{D7}',
            '\u{F7}',
            '\u{300}',
            '\u{37E}',
            '\u{2000}',
            '\u{200B}',
            '\u{200E}',
            '\u{206F}',
            '\u{2190}',
            '\u{2BFF}',
            '\u{2FF0}',
            '\u{3000}',
            '\u{F8FF}',
            '\u{FDD0}',
            '\u{FDEF}',
            '\u{FFFE}',
            '\u{F0000}',
        ];
        for c in inside {
            assert!(is_ncname_start_char(c), "{c:?}");
        }
        for c in outside {
            assert!(!is_ncname_start_char(c), "{c:?}");
        }
        assert!(is_ncname_char('\u{300}') && is_ncname_char('\u{B7}') && !is_ncname_char('\u{D7}'));
    }

    fn comp(c: impl Into<Component<ArcStr>>) -> Comp {
        c.into().into()
    }

    #[test]
    fn order_follows_axiom_type_then_parts() {
        let b = Build::new_arc();
        let a = b.class("http://e/A");
        let sub = |sup: ClassExpression<ArcStr>| {
            comp(SubClassOf {
                sub: a.clone().into(),
                sup,
            })
        };
        let named = sub(b.class("http://e/Z").into());
        let some = sub(ClassExpression::ObjectSomeValuesFrom {
            ope: b.object_property("http://e/p").into(),
            bce: Box::new(b.class("http://e/B").into()),
        });
        let all = sub(ClassExpression::ObjectAllValuesFrom {
            ope: b.object_property("http://e/p").into(),
            bce: Box::new(b.class("http://e/B").into()),
        });
        let declaration = comp(horned_owl::model::DeclareClass(a.clone()));
        let mut keys = [&all, &some, &named, &declaration].map(order_key);
        keys.sort();
        assert_eq!(
            keys,
            [&declaration, &named, &some, &all].map(order_key),
            "as in pizza.owl: named superclass, someValuesFrom, allValuesFrom"
        );
    }

    #[test]
    fn iris_split_like_the_owl_api() {
        assert_eq!(
            split_iri("http://purl.obolibrary.org/obo/IAO_0000115"),
            ("http://purl.obolibrary.org/obo/", "IAO_0000115")
        );
        assert_eq!(split_iri("http://e/o#hasPart"), ("http://e/o#", "hasPart"));
        assert_eq!(split_iri("http://e/123"), ("http://e/123", ""));
        assert_eq!(
            compare_iris("http://e/b#A", "http://e/a#Z"),
            Ordering::Greater
        );
    }

    #[test]
    fn prefixes_are_named_like_the_owl_api() {
        let taken: BTreeSet<String> = ["pizza".to_owned()].into();
        assert_eq!(
            generate_prefix("http://example.org/vehicle.owl#", &taken),
            "vehicle"
        );
        assert_eq!(generate_prefix("http://e/pizza.owl#", &taken), "pizza1");
        assert_eq!(
            generate_prefix("http://purl.org/dc/elements/1.1/", &taken),
            "dc"
        );
        assert_eq!(
            generate_prefix("http://purl.obolibrary.org/obo/RO_", &taken),
            "RO_"
        );
        // Walks back over characters that cannot start a name, as the OWL API does.
        assert_eq!(generate_prefix("http://1/2/", &taken), "http");
        assert_eq!(generate_prefix("123", &taken), "p");
        let taken: BTreeSet<String> = ["http".to_owned(), "http1".to_owned()].into();
        assert_eq!(generate_prefix("urn:3", &taken), "urn");
        assert_eq!(generate_prefix("http://1/", &taken), "http2");
    }
}
