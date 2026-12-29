//! What one component of the project gives.

use std::sync::Arc;

use model::facts::{self, Operand, Shape};
use model::{AxiomId, EntityKind, Iri, Snapshot};

use super::{entity_kind, finding};
use crate::engine::Analysis;
use crate::finding::{Finding, FindingKind, Target};
use crate::names;
use crate::rule::ids;

/// A component of a document of the project.
pub(super) struct Stated<'a> {
    analysis: &'a Analysis,
    id: AxiomId,
    shape: Shape,
    annotations: &'a model::Annotations,
    key: String,
}

type Check = fn(&Stated<'_>, &'static str, &mut Vec<Finding>);

/// The rules, each with its check.
pub(super) const RULES: &[(&str, Check)] = &[
    (ids::LITERAL_NO_LANGUAGE, no_language),
    (ids::MODELING_SYNONYM_CLASSES, synonyms),
    (ids::MODELING_RECURSIVE_DEFINITION, recursive_definition),
    (ids::MODELING_SELF_INVERSE, self_inverse),
    (ids::MODELING_SINGLE_PROPERTY_CHAIN, single_property_chain),
];

/// What one component of the project gives.
pub(crate) fn component(analysis: &Analysis, snapshot: &Snapshot, id: AxiomId) -> Vec<Finding> {
    let mut out = Vec::new();
    if !analysis.context().project.contains(&id.doc) {
        return out;
    }
    let Some(comp) = snapshot.component(id) else {
        return out;
    };
    let stated = Stated {
        analysis,
        id,
        shape: facts::shape(&comp.component),
        annotations: model::annotation::row_annotations(comp),
        key: format!("{}|{}", id.doc.raw(), id.key.raw()),
    };
    for (rule, check) in RULES {
        check(&stated, rule, &mut out);
    }
    out
}

impl Stated<'_> {
    fn at(&self, iri: Option<&Iri>) -> Vec<Target> {
        vec![Target::Component {
            id: self.id,
            iri: iri.cloned(),
        }]
    }

    /// The finding of `rule` about the entity `iri` of `kind` in the component.
    fn about(&self, rule: &'static str, key: String, iri: &Iri, kind: EntityKind) -> Finding {
        let kind = entity_kind(iri, kind, vec![self.id], Vec::new());
        finding(rule, key, self.at(Some(iri)), kind)
    }
}

/// A literal of a text property without language tag.
fn no_language(c: &Stated<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let mut check = |property: &Iri, value: &facts::Value, path: &[u32]| {
        if value.is_plain_string() && c.analysis.index.is_text_property(property) {
            let text: Arc<str> = value.text().unwrap_or_default().into();
            let key = if path.is_empty() {
                c.key.clone()
            } else {
                format!("{}|{path:?}", c.key)
            };
            out.push(finding(
                rule,
                key,
                vec![Target::Literal {
                    id: c.id,
                    text: text.clone(),
                }],
                FindingKind::NoLanguage {
                    property: property.clone(),
                    text,
                    path: path.to_vec(),
                },
            ));
        }
    };
    if let Shape::AnnotationAssertion {
        property, value, ..
    }
    | Shape::OntologyAnnotation { property, value } = &c.shape
    {
        check(property, value, &[]);
    }
    fn visit(
        set: &model::Annotations,
        path: &mut Vec<u32>,
        check: &mut impl FnMut(&Iri, &facts::Value, &[u32]),
    ) {
        for (index, annotation) in (0u32..).zip(set) {
            path.push(index);
            let (property, value) = facts::annotation_parts(annotation);
            check(property, &value, path);
            visit(model::annotation::nested(annotation), path, check);
            path.pop();
        }
    }
    visit(c.annotations, &mut Vec::new(), &mut check);
}

/// Equivalent classes of one namespace with different names (P02).
fn synonyms(c: &Stated<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let Shape::EquivalentClasses(operands) = &c.shape else {
        return;
    };
    let named: Vec<&Iri> = operands.iter().filter_map(|o| o.named.as_ref()).collect();
    let synonyms: Vec<Iri> = named
        .iter()
        .filter(|a| {
            named.iter().any(|b| {
                a != &b
                    && names::namespace(a) == names::namespace(b)
                    && !names::local_name(a).eq_ignore_ascii_case(names::local_name(b))
            })
        })
        .map(|i| (*i).clone())
        .collect();
    if synonyms.len() > 1 {
        out.push(finding(
            rule,
            c.key.clone(),
            c.at(None),
            FindingKind::Entities {
                iris: synonyms,
                axioms: vec![c.id],
            },
        ));
    }
}

/// A class defined by an expression that names it (P24).
fn recursive_definition(c: &Stated<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    let names_it = |class: &Iri, by: &Operand| by.named.is_none() && by.classes.contains(class);
    let recursive: Vec<&Iri> = match &c.shape {
        Shape::EquivalentClasses(operands) => operands
            .iter()
            .filter_map(|o| o.named.as_ref())
            .filter(|class| operands.iter().any(|o| names_it(class, o)))
            .collect(),
        Shape::SubClassOf { sub, sup } => sub
            .named
            .iter()
            .filter(|class| names_it(class, sup))
            .collect(),
        _ => return,
    };
    for class in recursive {
        let key = format!("{}|{class}", c.key);
        out.push(c.about(rule, key, class, EntityKind::Class));
    }
}

/// A property that is its own inverse (P25).
fn self_inverse(c: &Stated<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if let Shape::Inverse(a, b) = &c.shape
        && a == b
    {
        out.push(c.about(rule, c.key.clone(), a, EntityKind::ObjectProperty));
    }
}

/// A chain of one property (P33).
fn single_property_chain(c: &Stated<'_>, rule: &'static str, out: &mut Vec<Finding>) {
    if let Shape::Chain { sup, chain } = &c.shape
        && chain.len() == 1
    {
        out.push(c.about(rule, c.key.clone(), sup, EntityKind::ObjectProperty));
    }
}
