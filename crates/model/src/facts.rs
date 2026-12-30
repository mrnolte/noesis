//! Components as plain facts for the rules of `analysis`: which entities a component declares
//! and uses, and the shape of the axioms the rules look at, without Horned-OWL types.

use horned_owl::model::{
    AnnotatedComponent, AnnotationProperty, AnnotationSubject, AnnotationValue, Class,
    ClassExpression, DataProperty, DataRange, Datatype, Literal, NamedIndividual, ObjectProperty,
    ObjectPropertyExpression, SubObjectPropertyExpression,
};
use horned_owl::visitor::immutable::{Visit, Walk};

use crate::{ArcStr, Comp, Component, ComponentKind, EntityKind, Iri, Kinded, store};

/// The value of an annotation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Value {
    /// A literal.
    Literal {
        /// The lexical form.
        text: String,
        /// The language tag, if any.
        lang: Option<String>,
        /// The datatype, if given explicitly (not `xsd:string` of a simple literal).
        datatype: Option<Iri>,
    },
    /// An IRI.
    Iri(Iri),
    /// An anonymous individual.
    Anonymous,
}

impl Value {
    /// Whether this is a literal without a language tag whose datatype is a string (simple or `xsd:string`).
    pub fn is_plain_string(&self) -> bool {
        match self {
            Value::Literal {
                lang: None,
                datatype,
                ..
            } => datatype
                .as_ref()
                .is_none_or(|d| &**d == crate::xsd!("string")),
            _ => false,
        }
    }

    /// The text of a literal.
    pub fn text(&self) -> Option<&str> {
        match self {
            Value::Literal { text, .. } => Some(text),
            _ => None,
        }
    }

    /// The language tag of a literal.
    pub fn lang(&self) -> Option<&str> {
        match self {
            Value::Literal { lang, .. } => lang.as_deref(),
            _ => None,
        }
    }

    /// Whether an untagged literal has trimmed text `true` or `1`, regardless of datatype.
    pub fn is_true(&self) -> bool {
        matches!(self, Value::Literal { text, lang: None, .. } if text.trim() == "true" || text.trim() == "1")
    }
}

/// Whether an annotation of `property` with `value` marks its subject deprecated: `owl:deprecated` with a true value
/// ([`Value::is_true`]). The analysis and the views read deprecation alike.
pub fn deprecates(property: &str, value: &Value) -> bool {
    property == crate::vocab::OWL_DEPRECATED && value.is_true()
}

/// A class expression (or data range) of an axiom: the class (datatype) it names, if it is one, all classes it
/// mentions, and the expression as a whole.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Operand {
    /// The class or datatype, if the expression is just that.
    pub named: Option<Iri>,
    /// All classes in the expression (for a named one: itself).
    pub classes: Vec<Iri>,
    /// The expression by its structure, apart from the axiom's annotations and document: equal for structurally
    /// equal expressions (operands in the same order), within one run; for comparing only, never stored.
    pub form: u64,
}

/// The structure of `expression` as a number: equal for structurally equal expressions.
fn form(expression: &impl std::hash::Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut hasher = DefaultHasher::new();
    expression.hash(&mut hasher);
    hasher.finish()
}

/// A property characteristic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Characteristic {
    /// Functional.
    Functional,
    /// Inverse functional.
    InverseFunctional,
    /// Reflexive.
    Reflexive,
    /// Irreflexive.
    Irreflexive,
    /// Symmetric.
    Symmetric,
    /// Asymmetric.
    Asymmetric,
    /// Transitive.
    Transitive,
}

/// The shape of a component, as far as the rules need it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    /// A declaration (see [`Facts::declares`]).
    Declaration,
    /// The ontology id.
    OntologyId {
        /// The ontology IRI.
        iri: Option<Iri>,
        /// The version IRI.
        version: Option<Iri>,
    },
    /// An import.
    Import(Iri),
    /// An ontology annotation.
    OntologyAnnotation {
        /// The property.
        property: Iri,
        /// The value.
        value: Value,
    },
    /// An annotation assertion.
    AnnotationAssertion {
        /// The subject, if it is an IRI.
        subject: Option<Iri>,
        /// The property.
        property: Iri,
        /// The value.
        value: Value,
    },
    /// `SubClassOf`.
    SubClassOf {
        /// The subclass.
        sub: Operand,
        /// The superclass.
        sup: Operand,
    },
    /// `EquivalentClasses`.
    EquivalentClasses(Vec<Operand>),
    /// Disjointness of classes or properties (`DisjointClasses`, `DisjointUnion`, disjoint properties).
    Disjoint,
    /// A sub-property axiom between named properties.
    SubPropertyOf {
        /// Object, data or annotation property.
        kind: EntityKind,
        /// The sub-property.
        sub: Iri,
        /// The super-property.
        sup: Iri,
    },
    /// A property chain `chain ⊑ sup`.
    Chain {
        /// The super-property.
        sup: Iri,
        /// The properties of the chain (named ones; inverses count by their property).
        chain: Vec<Iri>,
    },
    /// A domain.
    Domain {
        /// The property.
        property: Iri,
        /// Object or data property.
        kind: EntityKind,
        /// The domain.
        class: Operand,
    },
    /// A range.
    Range {
        /// The property.
        property: Iri,
        /// Object or data property.
        kind: EntityKind,
        /// The range: a class expression or a data range.
        range: Operand,
    },
    /// `InverseObjectProperties`.
    Inverse(Iri, Iri),
    /// A characteristic of a named property.
    Characteristic {
        /// The property.
        property: Iri,
        /// Which.
        characteristic: Characteristic,
    },
    /// Equivalent named properties.
    EquivalentProperties {
        /// Object or data property.
        kind: EntityKind,
        /// The properties.
        properties: Vec<Iri>,
    },
    /// Anything else.
    Other,
}

/// What a component declares and uses, and its shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The entity a declaration declares.
    pub declares: Option<(EntityKind, Iri)>,
    /// The entities the component uses (not as annotation subject or value), each once, in order of first use. The
    /// datatype of a literal is left out: the literal reads the same without a declaration of it, so nothing needs
    /// one ([`uses_and_literal_datatypes`] has it).
    pub uses: Vec<(EntityKind, Iri)>,
    /// The shape.
    pub shape: Shape,
    /// The kind of the component, which says whether it is a logical axiom ([`crate::is_logical`]); the shape does
    /// not tell all kinds apart.
    pub kind: ComponentKind,
}

/// The facts of `comp`.
pub fn facts(comp: &Comp) -> Facts {
    let declares = store::declared(&comp.component).map(|(kind, iri)| (kind, iri.clone()));
    let uses = if declares.is_some() {
        Vec::new()
    } else {
        let mut walk = Walk::new(Uses::default());
        walk.annotated_component(comp);
        walk.into_visit().found
    };
    Facts {
        declares,
        uses,
        shape: shape(&comp.component),
        kind: comp.kind(),
    }
}

/// The entities used in `comp` as in [`Facts::uses`], and the datatypes of its literals (empty for a declaration).
pub fn uses_and_literal_datatypes(comp: &AnnotatedComponent<ArcStr>) -> Vec<(EntityKind, Iri)> {
    if store::declared(&comp.component).is_some() {
        return Vec::new();
    }
    let mut walk = Walk::new(Uses {
        literals: true,
        ..Uses::default()
    });
    walk.annotated_component(comp);
    walk.into_visit().found
}

#[derive(Default)]
struct Uses {
    found: Vec<(EntityKind, Iri)>,
    /// Whether the datatypes of literals count.
    literals: bool,
}

impl Uses {
    fn push(&mut self, kind: EntityKind, iri: &Iri) {
        if !self.found.iter().any(|(k, i)| *k == kind && i == iri) {
            self.found.push((kind, iri.clone()));
        }
    }
}

impl Visit<ArcStr> for Uses {
    fn visit_class(&mut self, e: &Class<ArcStr>) {
        self.push(EntityKind::Class, &e.0);
    }
    fn visit_datatype(&mut self, e: &Datatype<ArcStr>) {
        self.push(EntityKind::Datatype, &e.0);
    }
    fn visit_object_property(&mut self, e: &ObjectProperty<ArcStr>) {
        self.push(EntityKind::ObjectProperty, &e.0);
    }
    fn visit_data_property(&mut self, e: &DataProperty<ArcStr>) {
        self.push(EntityKind::DataProperty, &e.0);
    }
    fn visit_annotation_property(&mut self, e: &AnnotationProperty<ArcStr>) {
        self.push(EntityKind::AnnotationProperty, &e.0);
    }
    fn visit_named_individual(&mut self, e: &NamedIndividual<ArcStr>) {
        self.push(EntityKind::NamedIndividual, &e.0);
    }
    fn visit_literal(&mut self, e: &Literal<ArcStr>) {
        if self.literals
            && let Literal::Datatype { datatype_iri, .. } = e
        {
            self.push(EntityKind::Datatype, datatype_iri);
        }
    }
}

#[derive(Default)]
struct Classes(Vec<Iri>);

impl Visit<ArcStr> for Classes {
    fn visit_class(&mut self, e: &Class<ArcStr>) {
        if !self.0.contains(&e.0) {
            self.0.push(e.0.clone());
        }
    }
}

fn operand(ce: &ClassExpression<ArcStr>) -> Operand {
    let mut walk = Walk::new(Classes::default());
    walk.class_expression(ce);
    Operand {
        named: match ce {
            ClassExpression::Class(Class(iri)) => Some(iri.clone()),
            _ => None,
        },
        classes: walk.into_visit().0,
        form: form(ce),
    }
}

fn data_operand(dr: &DataRange<ArcStr>) -> Operand {
    Operand {
        named: match dr {
            DataRange::Datatype(Datatype(iri)) => Some(iri.clone()),
            _ => None,
        },
        classes: Vec::new(),
        form: form(dr),
    }
}

fn named_ope(ope: &ObjectPropertyExpression<ArcStr>) -> Option<&Iri> {
    match ope {
        ObjectPropertyExpression::ObjectProperty(ObjectProperty(iri)) => Some(iri),
        ObjectPropertyExpression::InverseObjectProperty(_) => None,
    }
}

fn property_of(ope: &ObjectPropertyExpression<ArcStr>) -> &Iri {
    match ope {
        ObjectPropertyExpression::ObjectProperty(ObjectProperty(iri))
        | ObjectPropertyExpression::InverseObjectProperty(ObjectProperty(iri)) => iri,
    }
}

/// The property and value of one annotation, including an annotation on another axiom.
pub fn annotation_parts(annotation: &crate::Annotation) -> (&Iri, Value) {
    (&annotation.ap.0, value(&annotation.av))
}

fn value(av: &AnnotationValue<ArcStr>) -> Value {
    match av {
        AnnotationValue::Literal(Literal::Simple { literal }) => Value::Literal {
            text: literal.clone(),
            lang: None,
            datatype: None,
        },
        AnnotationValue::Literal(Literal::Language { literal, lang }) => Value::Literal {
            text: literal.clone(),
            lang: Some(lang.clone()),
            datatype: None,
        },
        AnnotationValue::Literal(Literal::Datatype {
            literal,
            datatype_iri,
        }) => Value::Literal {
            text: literal.clone(),
            lang: None,
            datatype: Some(datatype_iri.clone()),
        },
        AnnotationValue::IRI(iri) => Value::Iri(iri.clone()),
        AnnotationValue::AnonymousIndividual(_) => Value::Anonymous,
    }
}

fn characteristic(ope: &ObjectPropertyExpression<ArcStr>, characteristic: Characteristic) -> Shape {
    match named_ope(ope) {
        Some(property) => Shape::Characteristic {
            property: property.clone(),
            characteristic,
        },
        None => Shape::Other,
    }
}

/// The shape of `component`.
pub fn shape(component: &Component) -> Shape {
    use Component as C;
    match component {
        C::DeclareClass(_)
        | C::DeclareObjectProperty(_)
        | C::DeclareDataProperty(_)
        | C::DeclareAnnotationProperty(_)
        | C::DeclareNamedIndividual(_)
        | C::DeclareDatatype(_) => Shape::Declaration,
        C::OntologyID(id) => Shape::OntologyId {
            iri: id.iri.clone(),
            version: id.viri.clone(),
        },
        C::Import(import) => Shape::Import(import.0.clone()),
        C::OntologyAnnotation(annotation) => Shape::OntologyAnnotation {
            property: annotation.0.ap.0.clone(),
            value: value(&annotation.0.av),
        },
        C::AnnotationAssertion(assertion) => Shape::AnnotationAssertion {
            subject: match &assertion.subject {
                AnnotationSubject::IRI(iri) => Some(iri.clone()),
                AnnotationSubject::AnonymousIndividual(_) => None,
            },
            property: assertion.ann.ap.0.clone(),
            value: value(&assertion.ann.av),
        },
        C::SubClassOf(axiom) => Shape::SubClassOf {
            sub: operand(&axiom.sub),
            sup: operand(&axiom.sup),
        },
        C::EquivalentClasses(axiom) => {
            Shape::EquivalentClasses(axiom.0.iter().map(operand).collect())
        }
        C::DisjointClasses(_)
        | C::DisjointUnion(_)
        | C::DisjointObjectProperties(_)
        | C::DisjointDataProperties(_) => Shape::Disjoint,
        C::SubObjectPropertyOf(axiom) => match (&axiom.sub, named_ope(&axiom.sup)) {
            (SubObjectPropertyExpression::ObjectPropertyExpression(sub), Some(sup)) => {
                match named_ope(sub) {
                    Some(sub) => Shape::SubPropertyOf {
                        kind: EntityKind::ObjectProperty,
                        sub: sub.clone(),
                        sup: sup.clone(),
                    },
                    None => Shape::Other,
                }
            }
            (SubObjectPropertyExpression::ObjectPropertyChain(chain), Some(sup)) => Shape::Chain {
                sup: sup.clone(),
                chain: chain.iter().map(|ope| property_of(ope).clone()).collect(),
            },
            _ => Shape::Other,
        },
        C::SubDataPropertyOf(axiom) => Shape::SubPropertyOf {
            kind: EntityKind::DataProperty,
            sub: axiom.sub.0.clone(),
            sup: axiom.sup.0.clone(),
        },
        C::SubAnnotationPropertyOf(axiom) => Shape::SubPropertyOf {
            kind: EntityKind::AnnotationProperty,
            sub: axiom.sub.0.clone(),
            sup: axiom.sup.0.clone(),
        },
        C::ObjectPropertyDomain(axiom) => match named_ope(&axiom.ope) {
            Some(property) => Shape::Domain {
                property: property.clone(),
                kind: EntityKind::ObjectProperty,
                class: operand(&axiom.ce),
            },
            None => Shape::Other,
        },
        C::ObjectPropertyRange(axiom) => match named_ope(&axiom.ope) {
            Some(property) => Shape::Range {
                property: property.clone(),
                kind: EntityKind::ObjectProperty,
                range: operand(&axiom.ce),
            },
            None => Shape::Other,
        },
        C::DataPropertyDomain(axiom) => Shape::Domain {
            property: axiom.dp.0.clone(),
            kind: EntityKind::DataProperty,
            class: operand(&axiom.ce),
        },
        C::DataPropertyRange(axiom) => Shape::Range {
            property: axiom.dp.0.clone(),
            kind: EntityKind::DataProperty,
            range: data_operand(&axiom.dr),
        },
        C::InverseObjectProperties(axiom) => Shape::Inverse(axiom.0.0.clone(), axiom.1.0.clone()),
        C::FunctionalObjectProperty(axiom) => characteristic(&axiom.0, Characteristic::Functional),
        C::InverseFunctionalObjectProperty(axiom) => {
            characteristic(&axiom.0, Characteristic::InverseFunctional)
        }
        C::ReflexiveObjectProperty(axiom) => characteristic(&axiom.0, Characteristic::Reflexive),
        C::IrreflexiveObjectProperty(axiom) => {
            characteristic(&axiom.0, Characteristic::Irreflexive)
        }
        C::SymmetricObjectProperty(axiom) => characteristic(&axiom.0, Characteristic::Symmetric),
        C::AsymmetricObjectProperty(axiom) => characteristic(&axiom.0, Characteristic::Asymmetric),
        C::TransitiveObjectProperty(axiom) => characteristic(&axiom.0, Characteristic::Transitive),
        C::FunctionalDataProperty(axiom) => Shape::Characteristic {
            property: axiom.0.0.clone(),
            characteristic: Characteristic::Functional,
        },
        C::EquivalentObjectProperties(axiom) => {
            let properties: Option<Vec<Iri>> =
                axiom.0.iter().map(|ope| named_ope(ope).cloned()).collect();
            match properties {
                Some(properties) => Shape::EquivalentProperties {
                    kind: EntityKind::ObjectProperty,
                    properties,
                },
                None => Shape::Other,
            }
        }
        C::EquivalentDataProperties(axiom) => Shape::EquivalentProperties {
            kind: EntityKind::DataProperty,
            properties: axiom.0.iter().map(|dp| dp.0.clone()).collect(),
        },
        _ => Shape::Other,
    }
}

/// Components built by analysis quick fixes; callers validate their modeling preconditions.
pub mod build {
    use horned_owl::model::{
        Annotation, AnnotationProperty, AnnotationValue, Build, Class, ClassExpression,
        DataProperty, DataPropertyDomain, DataPropertyRange, DataRange, EquivalentClasses,
        EquivalentDataProperties, EquivalentObjectProperties, InverseObjectProperties, Literal,
        ObjectProperty, ObjectPropertyDomain, ObjectPropertyExpression, ObjectPropertyRange,
        SubObjectPropertyExpression, SubObjectPropertyOf, SymmetricObjectProperty,
    };

    use crate::{Comp, Component, EntityKind, annotation};

    fn op(iri: &str) -> ObjectPropertyExpression<crate::ArcStr> {
        ObjectPropertyExpression::ObjectProperty(ObjectProperty(Build::new_arc().iri(iri)))
    }

    fn class(iri: &str) -> ClassExpression<crate::ArcStr> {
        ClassExpression::Class(Class(Build::new_arc().iri(iri)))
    }

    /// Replaces `SubClassOf(A ObjectSomeValuesFrom(property B))` by `SubClassOf(A B)`.
    /// The caller checks all other uses before offering the modeling correction (OOPS! P03).
    pub fn relationship_as_subclass(comp: &Comp, property: &str) -> Option<Comp> {
        let Component::SubClassOf(axiom) = &comp.component else {
            return None;
        };
        let ClassExpression::ObjectSomeValuesFrom {
            ope: ObjectPropertyExpression::ObjectProperty(p),
            bce: filler,
        } = &axiom.sup
        else {
            return None;
        };
        if p.0.as_ref() != property {
            return None;
        }
        let mut result = comp.clone();
        result.component = Component::SubClassOf(horned_owl::model::SubClassOf {
            sub: axiom.sub.clone(),
            sup: *filler.clone(),
        });
        Some(result)
    }

    /// `SymmetricObjectProperty(property)`.
    pub fn symmetric(property: &str) -> Component {
        Component::SymmetricObjectProperty(SymmetricObjectProperty(op(property)))
    }

    /// `InverseObjectProperties(a, b)`.
    pub fn inverse(a: &str, b: &str) -> Component {
        let build = Build::new_arc();
        Component::InverseObjectProperties(InverseObjectProperties(
            ObjectProperty(build.iri(a)),
            ObjectProperty(build.iri(b)),
        ))
    }

    /// `EquivalentClasses(a, b)`.
    pub fn equivalent_classes(a: &str, b: &str) -> Component {
        Component::EquivalentClasses(EquivalentClasses(vec![class(a), class(b)]))
    }

    /// Equivalent object or data properties `a` and `b`.
    pub fn equivalent_properties(kind: EntityKind, a: &str, b: &str) -> Option<Component> {
        let build = Build::new_arc();
        match kind {
            EntityKind::ObjectProperty => Some(Component::EquivalentObjectProperties(
                EquivalentObjectProperties(vec![op(a), op(b)]),
            )),
            EntityKind::DataProperty => Some(Component::EquivalentDataProperties(
                EquivalentDataProperties(vec![
                    DataProperty(build.iri(a)),
                    DataProperty(build.iri(b)),
                ]),
            )),
            _ => None,
        }
    }

    /// The domain `class` of the object or data property `property`.
    pub fn domain(kind: EntityKind, property: &str, class_iri: &str) -> Option<Component> {
        let build = Build::new_arc();
        match kind {
            EntityKind::ObjectProperty => {
                Some(Component::ObjectPropertyDomain(ObjectPropertyDomain {
                    ope: op(property),
                    ce: class(class_iri),
                }))
            }
            EntityKind::DataProperty => Some(Component::DataPropertyDomain(DataPropertyDomain {
                dp: DataProperty(build.iri(property)),
                ce: class(class_iri),
            })),
            _ => None,
        }
    }

    /// The range of the object property (a class) or data property (a datatype) `property`.
    pub fn range(kind: EntityKind, property: &str, range: &str) -> Option<Component> {
        let build = Build::new_arc();
        match kind {
            EntityKind::ObjectProperty => {
                Some(Component::ObjectPropertyRange(ObjectPropertyRange {
                    ope: op(property),
                    ce: class(range),
                }))
            }
            EntityKind::DataProperty => Some(Component::DataPropertyRange(DataPropertyRange {
                dp: DataProperty(build.iri(property)),
                dr: DataRange::Datatype(horned_owl::model::Datatype(build.iri(range))),
            })),
            _ => None,
        }
    }

    /// `EquivalentClasses` of all `classes`.
    pub fn equivalent_all(classes: &[&str]) -> Component {
        Component::EquivalentClasses(EquivalentClasses(
            classes.iter().map(|c| class(c)).collect(),
        ))
    }

    /// The chain of one property `SubObjectPropertyOf(ObjectPropertyChain(p) q)` as `SubObjectPropertyOf(p q)`.
    pub fn chain_as_sub_property(comp: &Comp) -> Option<Component> {
        match &comp.component {
            Component::SubObjectPropertyOf(SubObjectPropertyOf {
                sub: SubObjectPropertyExpression::ObjectPropertyChain(chain),
                sup,
            }) if chain.len() == 1 => Some(Component::SubObjectPropertyOf(SubObjectPropertyOf {
                sub: SubObjectPropertyExpression::ObjectPropertyExpression(chain[0].clone()),
                sup: sup.clone(),
            })),
            _ => None,
        }
    }

    /// The domain (or range) axioms `comps` of one property as one axiom with the union (`union`) or the
    /// intersection of their class expressions (data ranges); `None` if they are not all of one kind.
    pub fn combined(comps: &[&Comp], union: bool) -> Option<Component> {
        let first = comps.first()?;
        let classes = |get: &dyn Fn(&Component) -> Option<ClassExpression<crate::ArcStr>>| {
            let ces: Option<Vec<_>> = comps.iter().map(|c| get(&c.component)).collect();
            ces.map(|ces| {
                if union {
                    ClassExpression::ObjectUnionOf(ces)
                } else {
                    ClassExpression::ObjectIntersectionOf(ces)
                }
            })
        };
        match &first.component {
            Component::ObjectPropertyDomain(d) => {
                let ope = d.ope.clone();
                let ce = classes(&|c| match c {
                    Component::ObjectPropertyDomain(x) if x.ope == ope => Some(x.ce.clone()),
                    _ => None,
                })?;
                Some(Component::ObjectPropertyDomain(ObjectPropertyDomain {
                    ope,
                    ce,
                }))
            }
            Component::ObjectPropertyRange(d) => {
                let ope = d.ope.clone();
                let ce = classes(&|c| match c {
                    Component::ObjectPropertyRange(x) if x.ope == ope => Some(x.ce.clone()),
                    _ => None,
                })?;
                Some(Component::ObjectPropertyRange(ObjectPropertyRange {
                    ope,
                    ce,
                }))
            }
            Component::DataPropertyDomain(d) => {
                let dp = d.dp.clone();
                let ce = classes(&|c| match c {
                    Component::DataPropertyDomain(x) if x.dp == dp => Some(x.ce.clone()),
                    _ => None,
                })?;
                Some(Component::DataPropertyDomain(DataPropertyDomain { dp, ce }))
            }
            Component::DataPropertyRange(d) => {
                let dp = d.dp.clone();
                let drs: Option<Vec<DataRange<crate::ArcStr>>> = comps
                    .iter()
                    .map(|c| match &c.component {
                        Component::DataPropertyRange(x) if x.dp == dp => Some(x.dr.clone()),
                        _ => None,
                    })
                    .collect();
                let drs = drs?;
                Some(Component::DataPropertyRange(DataPropertyRange {
                    dp,
                    dr: if union {
                        DataRange::DataUnionOf(drs)
                    } else {
                        DataRange::DataIntersectionOf(drs)
                    },
                }))
            }
            _ => None,
        }
    }

    fn with_value(
        comp: &Comp,
        change: impl FnOnce(&AnnotationValue<crate::ArcStr>) -> Option<AnnotationValue<crate::ArcStr>>,
    ) -> Option<Comp> {
        let old = annotation::of_component(&comp.component)?;
        let new = Annotation {
            ap: old.ap.clone(),
            av: change(&old.av)?,
            ann: old.ann.clone(),
        };
        let component = annotation::with_annotation(&comp.component, new)?;
        Some(annotation::annotated(component, comp.ann.clone()))
    }

    /// The annotation (assertion or ontology annotation) `comp` with its literal tagged `lang`.
    pub fn with_language(comp: &Comp, lang: &str) -> Option<Comp> {
        with_value(comp, |value| match value {
            AnnotationValue::Literal(Literal::Simple { literal }) => {
                Some(AnnotationValue::Literal(Literal::Language {
                    literal: literal.clone(),
                    lang: lang.to_owned(),
                }))
            }
            AnnotationValue::Literal(Literal::Datatype {
                literal,
                datatype_iri,
            }) if &**datatype_iri == crate::xsd!("string") => {
                Some(AnnotationValue::Literal(Literal::Language {
                    literal: literal.clone(),
                    lang: lang.to_owned(),
                }))
            }
            _ => None,
        })
    }

    /// The annotation `comp` with the text `text` instead of its literal's, the type kept.
    pub fn with_text(comp: &Comp, text: &str) -> Option<Comp> {
        with_value(comp, |value| match value {
            AnnotationValue::Literal(Literal::Simple { .. }) => {
                Some(AnnotationValue::Literal(Literal::Simple {
                    literal: text.to_owned(),
                }))
            }
            AnnotationValue::Literal(Literal::Language { lang, .. }) => {
                Some(AnnotationValue::Literal(Literal::Language {
                    literal: text.to_owned(),
                    lang: lang.clone(),
                }))
            }
            AnnotationValue::Literal(Literal::Datatype { datatype_iri, .. }) => {
                Some(AnnotationValue::Literal(Literal::Datatype {
                    literal: text.to_owned(),
                    datatype_iri: datatype_iri.clone(),
                }))
            }
            _ => None,
        })
    }

    /// The annotation `comp` with the property `property`: value, language and annotations are kept.
    pub fn with_property(comp: &Comp, property: &str) -> Option<Comp> {
        let new = Annotation {
            ap: AnnotationProperty(Build::new_arc().iri(property)),
            ..annotation::of_component(&comp.component)?.clone()
        };
        let component = annotation::with_annotation(&comp.component, new)?;
        Some(annotation::annotated(component, comp.ann.clone()))
    }

    /// The annotations `a` and `b` with their values swapped (P20).
    pub fn swapped_values(a: &Comp, b: &Comp) -> Option<(Comp, Comp)> {
        let va = annotation::of_component(&a.component)?.av.clone();
        let vb = annotation::of_component(&b.component)?.av.clone();
        Some((with_value(a, |_| Some(vb))?, with_value(b, |_| Some(va))?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LoadOptions, load};

    fn comps(text: &str) -> Vec<Facts> {
        let parsed = load(
            text.as_bytes(),
            &LoadOptions {
                extension: Some("ofn"),
                ..LoadOptions::default()
            },
        )
        .expect("load");
        parsed.components.iter().map(|c| facts(c)).collect()
    }

    #[test]
    fn facts_of_axioms() {
        let all = comps(
            "Prefix(:=<http://e/>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<http://e/o>\nDeclaration(Class(:A))\n\
             SubClassOf(:A ObjectSomeValuesFrom(:p :B))\n\
             AnnotationAssertion(rdfs:label :A \"a\"@en)\n\
             InverseObjectProperties(:p :q)\nSymmetricObjectProperty(:p)\n\
             SubObjectPropertyOf(ObjectPropertyChain(:p :q) :q))",
        );
        assert!(
            all.iter()
                .any(|f| f.declares == Some((EntityKind::Class, crate::iri("http://e/A"))))
        );
        let sub = all
            .iter()
            .find(|f| matches!(f.shape, Shape::SubClassOf { .. }))
            .expect("sub");
        assert!(
            sub.uses
                .contains(&(EntityKind::ObjectProperty, crate::iri("http://e/p")))
        );
        assert!(
            sub.uses
                .contains(&(EntityKind::Class, crate::iri("http://e/B")))
        );
        let Shape::SubClassOf { sub: s, sup } = &sub.shape else {
            unreachable!()
        };
        assert_eq!(s.named, Some(crate::iri("http://e/A")));
        assert_eq!(sup.named, None);
        assert_eq!(sup.classes, vec![crate::iri("http://e/B")]);
        assert!(all.iter().any(|f| matches!(&f.shape, Shape::AnnotationAssertion { value, .. } if value.lang() == Some("en"))));
        assert!(all.iter().any(|f| matches!(f.shape, Shape::Inverse(_, _))));
        assert!(all.iter().any(|f| matches!(
            f.shape,
            Shape::Characteristic {
                characteristic: Characteristic::Symmetric,
                ..
            }
        )));
        assert!(
            all.iter()
                .any(|f| matches!(&f.shape, Shape::Chain { chain, .. } if chain.len() == 2))
        );
    }
}
