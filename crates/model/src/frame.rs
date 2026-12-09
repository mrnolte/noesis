//! Where a component belongs in the view of one entity.
//!
//! [`place`] puts every component that mentions an entity into exactly one slot of that entity's view: its
//! declarations, annotations, characteristics, the description groups (`SubClassOf`, `Domain`, `Types` …), the
//! general class axioms whose left side mentions it, or its usages, which hold everything else, including the
//! axioms of other frames (`CNCMachine SubClassOf Machine` in the view of `Machine`). Which groups a view shows and
//! how they are titled is up to the API.

use horned_owl::model::{
    AnnotationSubject, Class, ClassExpression, Individual, ObjectPropertyExpression,
    SubObjectPropertyExpression,
};
use horned_owl::visitor::immutable::{Visit, Walk};

use crate::tokens::{Token, Writer};
use crate::{ArcStr, Comp, Component, EntityKind, Iri, Prefixes, declared};

/// A characteristic of a property (the group "Characteristics" of its view).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Characteristic {
    /// `FunctionalObjectProperty`, `FunctionalDataProperty`.
    Functional,
    /// `InverseFunctionalObjectProperty`.
    InverseFunctional,
    /// `TransitiveObjectProperty`.
    Transitive,
    /// `SymmetricObjectProperty`.
    Symmetric,
    /// `AsymmetricObjectProperty`.
    Asymmetric,
    /// `ReflexiveObjectProperty`.
    Reflexive,
    /// `IrreflexiveObjectProperty`.
    Irreflexive,
}

impl Characteristic {
    /// The characteristics of an object property, in the order Protégé shows them.
    pub const OBJECT_PROPERTY: [Characteristic; 7] = [
        Characteristic::Functional,
        Characteristic::InverseFunctional,
        Characteristic::Transitive,
        Characteristic::Symmetric,
        Characteristic::Asymmetric,
        Characteristic::Reflexive,
        Characteristic::Irreflexive,
    ];

    /// The characteristics of a data property.
    pub const DATA_PROPERTY: [Characteristic; 1] = [Characteristic::Functional];
}

/// The slot of a component in the view of one entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    /// A declaration of the entity.
    Declaration,
    /// An annotation assertion with the entity as subject.
    Annotation,
    /// A characteristic of the property.
    Characteristic(Characteristic),
    /// Equivalent classes, properties or a datatype definition.
    EquivalentTo,
    /// `SubClassOf` with the entity as subclass.
    SubClassOf,
    /// `SubClassOf` with a compound left side that mentions the entity.
    GeneralClassAxiom,
    /// Disjoint classes or properties.
    DisjointWith,
    /// `DisjointUnion` of the class.
    DisjointUnionOf,
    /// `HasKey` of the class.
    HasKey,
    /// A sub-property axiom with the entity as sub-property.
    SubPropertyOf,
    /// A property chain with the entity as super-property.
    PropertyChain,
    /// `InverseObjectProperties`.
    InverseOf,
    /// A domain of the property.
    Domain,
    /// A range of the property.
    Range,
    /// `ClassAssertion` of the individual.
    Type,
    /// `SameIndividual`.
    SameAs,
    /// `DifferentIndividuals`.
    DifferentFrom,
    /// `ObjectPropertyAssertion` from the individual.
    ObjectPropertyAssertion,
    /// `DataPropertyAssertion` from the individual.
    DataPropertyAssertion,
    /// `NegativeObjectPropertyAssertion` from the individual.
    NegativeObjectPropertyAssertion,
    /// `NegativeDataPropertyAssertion` from the individual.
    NegativeDataPropertyAssertion,
    /// Any other component that mentions the entity, also in an annotation.
    Usage,
}

/// Where a component goes in the view of an entity, and what its row shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    /// The kind of entity the slot belongs to, e.g. `Class` for [`Slot::SubClassOf`]; `None` for annotations and
    /// usages, which every kind has.
    pub kind: Option<EntityKind>,
    /// The slot.
    pub slot: Slot,
    /// What the row shows: the rest of the axiom in a description slot (the superclass of `SubClassOf`), property
    /// and value for an annotation, the whole component otherwise.
    pub tokens: Vec<Token>,
}

/// Where `comp` goes in the view of the entity `iri`; `prefixes` shorten the names. A component that does not
/// mention `iri` goes to the usages too; the caller passes only components that do.
pub fn place(comp: &Comp, iri: &Iri, prefixes: &Prefixes) -> Placement {
    let mut w = Writer::new(prefixes);
    let (kind, slot) = slot(&mut w, &comp.component, iri);
    if w.out.is_empty() {
        w.component(comp);
    }
    Placement {
        kind,
        slot,
        tokens: w.out,
    }
}

/// Where a component shown as a usage is edited.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Owner {
    /// The view of an entity that does not place the component under its usages.
    Entity {
        /// The entity.
        iri: Iri,
        /// The kind whose group holds the component; `None` for an annotation, which every kind has.
        kind: Option<EntityKind>,
    },
    /// The general class axioms of the ontology view: a general class axiom without a named class on its left side.
    GeneralClassAxioms,
    /// The header of the ontology view: an annotation of the ontology.
    Header,
}

/// The owners of `comp`: every entity of its signature whose view does not place it under [`Slot::Usage`], in IRI
/// order; [`place`] stays the only rule. An n-ary axiom has several owners. Without a named owner, a general class
/// axiom belongs to [`Owner::GeneralClassAxioms`] and an ontology annotation to [`Owner::Header`]; anything else
/// (a SWRL rule) has none. The annotations of an axiom belong to the axiom's owners.
pub fn owners(comp: &Comp) -> Vec<Owner> {
    let none = Prefixes::default();
    let mut iris: Vec<Iri> = crate::component_iris(comp).into_iter().collect();
    iris.sort_unstable();
    let mut owners: Vec<Owner> = iris
        .into_iter()
        .filter_map(|iri| {
            let mut w = Writer::new(&none);
            match slot(&mut w, &comp.component, &iri) {
                (_, Slot::Usage) => None,
                (kind, _) => Some(Owner::Entity { iri, kind }),
            }
        })
        .collect();
    if owners.is_empty() {
        if is_general_class_axiom(&comp.component) {
            owners.push(Owner::GeneralClassAxioms);
        } else if matches!(comp.component, Component::OntologyAnnotation(_)) {
            owners.push(Owner::Header);
        }
    }
    owners
}

/// The keyword of the Manchester frame of an entity of `kind`, e.g. `Class:`.
pub fn frame_keyword(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Class => "Class:",
        EntityKind::ObjectProperty => "ObjectProperty:",
        EntityKind::DataProperty => "DataProperty:",
        EntityKind::AnnotationProperty => "AnnotationProperty:",
        EntityKind::NamedIndividual => "Individual:",
        EntityKind::Datatype => "Datatype:",
    }
}

/// The Manchester section an entry of `slot` stands in, in the frame of an entity of `kind`: the
/// text before the entry, e.g. `SubClassOf:`. `None` for slots that are no section entry of the frame
/// (declarations, annotations, characteristics, general class axioms, usages).
pub fn section_keyword(kind: EntityKind, slot: Slot) -> Option<&'static str> {
    use EntityKind as K;
    Some(match (kind, slot) {
        (_, Slot::EquivalentTo) => "EquivalentTo:",
        (K::Class, Slot::SubClassOf) => "SubClassOf:",
        (_, Slot::DisjointWith) => "DisjointWith:",
        (K::Class, Slot::DisjointUnionOf) => "DisjointUnionOf:",
        (K::Class, Slot::HasKey) => "HasKey:",
        (_, Slot::SubPropertyOf) => "SubPropertyOf:",
        (K::ObjectProperty, Slot::PropertyChain) => "SubPropertyChain:",
        (K::ObjectProperty, Slot::InverseOf) => "InverseOf:",
        (_, Slot::Domain) => "Domain:",
        (_, Slot::Range) => "Range:",
        (K::NamedIndividual, Slot::Type) => "Types:",
        (K::NamedIndividual, Slot::SameAs) => "SameAs:",
        (K::NamedIndividual, Slot::DifferentFrom) => "DifferentFrom:",
        (K::NamedIndividual, Slot::ObjectPropertyAssertion | Slot::DataPropertyAssertion) => {
            "Facts:"
        }
        (
            K::NamedIndividual,
            Slot::NegativeObjectPropertyAssertion | Slot::NegativeDataPropertyAssertion,
        ) => "Facts: not",
        _ => return None,
    })
}

/// The axiom that gives the property `iri` of `kind` the characteristic `characteristic`; `None` if properties of
/// that kind cannot have it.
pub fn characteristic_axiom(
    kind: EntityKind,
    iri: &Iri,
    characteristic: Characteristic,
) -> Option<Component> {
    use horned_owl::model::{
        AsymmetricObjectProperty, DataProperty, FunctionalDataProperty, FunctionalObjectProperty,
        InverseFunctionalObjectProperty, IrreflexiveObjectProperty, ObjectProperty,
        ReflexiveObjectProperty, SymmetricObjectProperty, TransitiveObjectProperty,
    };
    let ope = || ObjectPropertyExpression::ObjectProperty(ObjectProperty(iri.clone()));
    Some(match (kind, characteristic) {
        (EntityKind::DataProperty, Characteristic::Functional) => {
            Component::FunctionalDataProperty(FunctionalDataProperty(DataProperty(iri.clone())))
        }
        (EntityKind::ObjectProperty, c) => match c {
            Characteristic::Functional => {
                Component::FunctionalObjectProperty(FunctionalObjectProperty(ope()))
            }
            Characteristic::InverseFunctional => {
                Component::InverseFunctionalObjectProperty(InverseFunctionalObjectProperty(ope()))
            }
            Characteristic::Transitive => {
                Component::TransitiveObjectProperty(TransitiveObjectProperty(ope()))
            }
            Characteristic::Symmetric => {
                Component::SymmetricObjectProperty(SymmetricObjectProperty(ope()))
            }
            Characteristic::Asymmetric => {
                Component::AsymmetricObjectProperty(AsymmetricObjectProperty(ope()))
            }
            Characteristic::Reflexive => {
                Component::ReflexiveObjectProperty(ReflexiveObjectProperty(ope()))
            }
            Characteristic::Irreflexive => {
                Component::IrreflexiveObjectProperty(IrreflexiveObjectProperty(ope()))
            }
        },
        _ => return None,
    })
}

/// How many operands an n-ary axiom has (equivalent, disjoint, same, different); `None` for other components.
/// Its row in a frame shows the other operands, one field for all of them: Manchester reads a list there as
/// one axiom per operand, so only axioms of two operands can be edited in place.
pub fn operands(component: &Component) -> Option<usize> {
    Some(match component {
        Component::EquivalentClasses(a) => a.0.len(),
        Component::DisjointClasses(a) => a.0.len(),
        Component::EquivalentObjectProperties(a) => a.0.len(),
        Component::DisjointObjectProperties(a) => a.0.len(),
        Component::EquivalentDataProperties(a) => a.0.len(),
        Component::DisjointDataProperties(a) => a.0.len(),
        Component::SameIndividual(a) => a.0.len(),
        Component::DifferentIndividuals(a) => a.0.len(),
        _ => return None,
    })
}

/// Whether `a` and `b` are the same axiom up to the order of the operands of n-ary axioms (`EquivalentTo: B` in the
/// frame of `A` reads as `EquivalentClasses(A B)`, the file may say `EquivalentClasses(B A)`) and of the two sides
/// of `InverseObjectProperties`: a field confirmed unchanged changes nothing.
pub fn same_axiom(a: &Component, b: &Component) -> bool {
    a == b || normalized(a) == normalized(b)
}

fn normalized(component: &Component) -> Component {
    use horned_owl::model::{
        DifferentIndividuals, DisjointClasses, DisjointDataProperties, DisjointObjectProperties,
        EquivalentClasses, EquivalentDataProperties, EquivalentObjectProperties,
        InverseObjectProperties, SameIndividual,
    };
    fn sorted<T: Ord + Clone>(items: &[T]) -> Vec<T> {
        let mut items = items.to_vec();
        items.sort();
        items
    }
    match component {
        Component::EquivalentClasses(a) => {
            Component::EquivalentClasses(EquivalentClasses(sorted(&a.0)))
        }
        Component::DisjointClasses(a) => Component::DisjointClasses(DisjointClasses(sorted(&a.0))),
        Component::EquivalentObjectProperties(a) => {
            Component::EquivalentObjectProperties(EquivalentObjectProperties(sorted(&a.0)))
        }
        Component::DisjointObjectProperties(a) => {
            Component::DisjointObjectProperties(DisjointObjectProperties(sorted(&a.0)))
        }
        Component::EquivalentDataProperties(a) => {
            Component::EquivalentDataProperties(EquivalentDataProperties(sorted(&a.0)))
        }
        Component::DisjointDataProperties(a) => {
            Component::DisjointDataProperties(DisjointDataProperties(sorted(&a.0)))
        }
        Component::SameIndividual(a) => Component::SameIndividual(SameIndividual(sorted(&a.0))),
        Component::DifferentIndividuals(a) => {
            Component::DifferentIndividuals(DifferentIndividuals(sorted(&a.0)))
        }
        Component::InverseObjectProperties(a) if a.1 < a.0 => {
            Component::InverseObjectProperties(InverseObjectProperties(a.1.clone(), a.0.clone()))
        }
        other => other.clone(),
    }
}

/// Whether `component` is a general class axiom of an ontology: `SubClassOf` with a compound left side, or
/// `EquivalentClasses` without a named class.
pub fn is_general_class_axiom(component: &Component) -> bool {
    match component {
        Component::SubClassOf(axiom) => !matches!(axiom.sub, ClassExpression::Class(_)),
        Component::EquivalentClasses(axiom) => !axiom
            .0
            .iter()
            .any(|ce| matches!(ce, ClassExpression::Class(_))),
        _ => false,
    }
}

/// The slot of `component` for `iri`; writes the row's tokens into `w`, unless the row shows the whole component.
fn slot(w: &mut Writer<'_>, component: &Component, iri: &Iri) -> (Option<EntityKind>, Slot) {
    use EntityKind as K;
    let class =
        |ce: &ClassExpression<ArcStr>| matches!(ce, ClassExpression::Class(c) if &c.0 == iri);
    let op = |ope: &ObjectPropertyExpression<ArcStr>| matches!(ope, ObjectPropertyExpression::ObjectProperty(p) if &p.0 == iri);
    let named = |i: &Individual<ArcStr>| matches!(i, Individual::Named(n) if &n.0 == iri);
    let characteristic = |c| (Some(K::ObjectProperty), Slot::Characteristic(c));
    match component {
        Component::DeclareClass(_)
        | Component::DeclareObjectProperty(_)
        | Component::DeclareAnnotationProperty(_)
        | Component::DeclareDataProperty(_)
        | Component::DeclareNamedIndividual(_)
        | Component::DeclareDatatype(_) => match declared(component) {
            Some((kind, declared)) if declared == iri => (Some(kind), Slot::Declaration),
            _ => (None, Slot::Usage),
        },
        Component::AnnotationAssertion(a) if matches!(&a.subject, AnnotationSubject::IRI(subject) if subject == iri) =>
        {
            w.annotation(&a.ann);
            (None, Slot::Annotation)
        }
        Component::SubClassOf(a) if class(&a.sub) => {
            w.ce(&a.sup);
            (Some(K::Class), Slot::SubClassOf)
        }
        Component::SubClassOf(a) if mentions(&a.sub, iri) => {
            (Some(K::Class), Slot::GeneralClassAxiom)
        }
        Component::EquivalentClasses(a) if a.0.iter().any(class) => {
            w.others(&a.0, class, |w, ce| w.ce(ce));
            (Some(K::Class), Slot::EquivalentTo)
        }
        Component::EquivalentClasses(a)
            if is_general_class_axiom(component) && a.0.iter().any(|ce| mentions(ce, iri)) =>
        {
            (Some(K::Class), Slot::GeneralClassAxiom)
        }
        Component::DisjointClasses(a) if a.0.iter().any(class) => {
            w.others(&a.0, class, |w, ce| w.ce(ce));
            (Some(K::Class), Slot::DisjointWith)
        }
        Component::DisjointUnion(a) if &a.0.0 == iri => {
            w.list(&a.1, |w, ce| w.ce(ce));
            (Some(K::Class), Slot::DisjointUnionOf)
        }
        Component::HasKey(a) if class(&a.ce) => {
            w.list(&a.vpe, |w, p| w.property(p));
            (Some(K::Class), Slot::HasKey)
        }
        Component::SubObjectPropertyOf(a) if matches!(&a.sub, SubObjectPropertyExpression::ObjectPropertyExpression(ope) if op(ope)) =>
        {
            w.ope(&a.sup);
            (Some(K::ObjectProperty), Slot::SubPropertyOf)
        }
        Component::SubObjectPropertyOf(a)
            if matches!(a.sub, SubObjectPropertyExpression::ObjectPropertyChain(_))
                && op(&a.sup) =>
        {
            w.sub_ope(&a.sub);
            (Some(K::ObjectProperty), Slot::PropertyChain)
        }
        Component::EquivalentObjectProperties(a) if a.0.iter().any(op) => {
            w.others(&a.0, op, |w, ope| w.ope(ope));
            (Some(K::ObjectProperty), Slot::EquivalentTo)
        }
        Component::DisjointObjectProperties(a) if a.0.iter().any(op) => {
            w.others(&a.0, op, |w, ope| w.ope(ope));
            (Some(K::ObjectProperty), Slot::DisjointWith)
        }
        Component::InverseObjectProperties(a) if &a.0.0 == iri || &a.1.0 == iri => {
            let other = if &a.0.0 == iri { &a.1 } else { &a.0 };
            w.entity(K::ObjectProperty, &other.0);
            (Some(K::ObjectProperty), Slot::InverseOf)
        }
        Component::ObjectPropertyDomain(a) if op(&a.ope) => {
            w.ce(&a.ce);
            (Some(K::ObjectProperty), Slot::Domain)
        }
        Component::ObjectPropertyRange(a) if op(&a.ope) => {
            w.ce(&a.ce);
            (Some(K::ObjectProperty), Slot::Range)
        }
        Component::FunctionalObjectProperty(a) if op(&a.0) => {
            characteristic(Characteristic::Functional)
        }
        Component::InverseFunctionalObjectProperty(a) if op(&a.0) => {
            characteristic(Characteristic::InverseFunctional)
        }
        Component::TransitiveObjectProperty(a) if op(&a.0) => {
            characteristic(Characteristic::Transitive)
        }
        Component::SymmetricObjectProperty(a) if op(&a.0) => {
            characteristic(Characteristic::Symmetric)
        }
        Component::AsymmetricObjectProperty(a) if op(&a.0) => {
            characteristic(Characteristic::Asymmetric)
        }
        Component::ReflexiveObjectProperty(a) if op(&a.0) => {
            characteristic(Characteristic::Reflexive)
        }
        Component::IrreflexiveObjectProperty(a) if op(&a.0) => {
            characteristic(Characteristic::Irreflexive)
        }
        Component::SubDataPropertyOf(a) if &a.sub.0 == iri => {
            w.entity(K::DataProperty, &a.sup.0);
            (Some(K::DataProperty), Slot::SubPropertyOf)
        }
        Component::EquivalentDataProperties(a) if a.0.iter().any(|dp| &dp.0 == iri) => {
            w.others(
                &a.0,
                |dp| &dp.0 == iri,
                |w, dp| w.entity(K::DataProperty, &dp.0),
            );
            (Some(K::DataProperty), Slot::EquivalentTo)
        }
        Component::DisjointDataProperties(a) if a.0.iter().any(|dp| &dp.0 == iri) => {
            w.others(
                &a.0,
                |dp| &dp.0 == iri,
                |w, dp| w.entity(K::DataProperty, &dp.0),
            );
            (Some(K::DataProperty), Slot::DisjointWith)
        }
        Component::DataPropertyDomain(a) if &a.dp.0 == iri => {
            w.ce(&a.ce);
            (Some(K::DataProperty), Slot::Domain)
        }
        Component::DataPropertyRange(a) if &a.dp.0 == iri => {
            w.dr(&a.dr);
            (Some(K::DataProperty), Slot::Range)
        }
        Component::FunctionalDataProperty(a) if &a.0.0 == iri => (
            Some(K::DataProperty),
            Slot::Characteristic(Characteristic::Functional),
        ),
        Component::DatatypeDefinition(a) if &a.kind.0 == iri => {
            w.dr(&a.range);
            (Some(K::Datatype), Slot::EquivalentTo)
        }
        Component::ClassAssertion(a) if named(&a.i) => {
            w.ce(&a.ce);
            (Some(K::NamedIndividual), Slot::Type)
        }
        Component::SameIndividual(a) if a.0.iter().any(named) => {
            w.others(&a.0, named, |w, i| w.individual(i));
            (Some(K::NamedIndividual), Slot::SameAs)
        }
        Component::DifferentIndividuals(a) if a.0.iter().any(named) => {
            w.others(&a.0, named, |w, i| w.individual(i));
            (Some(K::NamedIndividual), Slot::DifferentFrom)
        }
        Component::ObjectPropertyAssertion(a) if named(&a.from) => {
            w.ope(&a.ope);
            w.out.push(Token::Space);
            w.individual(&a.to);
            (Some(K::NamedIndividual), Slot::ObjectPropertyAssertion)
        }
        Component::NegativeObjectPropertyAssertion(a) if named(&a.from) => {
            w.ope(&a.ope);
            w.out.push(Token::Space);
            w.individual(&a.to);
            (
                Some(K::NamedIndividual),
                Slot::NegativeObjectPropertyAssertion,
            )
        }
        Component::DataPropertyAssertion(a) if named(&a.from) => {
            w.entity(K::DataProperty, &a.dp.0);
            w.out.push(Token::Space);
            w.literal(&a.to);
            (Some(K::NamedIndividual), Slot::DataPropertyAssertion)
        }
        Component::NegativeDataPropertyAssertion(a) if named(&a.from) => {
            w.entity(K::DataProperty, &a.dp.0);
            w.out.push(Token::Space);
            w.literal(&a.to);
            (
                Some(K::NamedIndividual),
                Slot::NegativeDataPropertyAssertion,
            )
        }
        Component::SubAnnotationPropertyOf(a) if &a.sub.0 == iri => {
            w.entity(K::AnnotationProperty, &a.sup.0);
            (Some(K::AnnotationProperty), Slot::SubPropertyOf)
        }
        Component::AnnotationPropertyDomain(a) if &a.ap.0 == iri => {
            w.iri(&a.iri);
            (Some(K::AnnotationProperty), Slot::Domain)
        }
        Component::AnnotationPropertyRange(a) if &a.ap.0 == iri => {
            w.iri(&a.iri);
            (Some(K::AnnotationProperty), Slot::Range)
        }
        _ => (None, Slot::Usage),
    }
}

/// Whether the class `iri` occurs in `ce`. A property or individual there does not make the axiom part of its
/// description: general class axioms are a group of classes.
fn mentions(ce: &ClassExpression<ArcStr>, iri: &Iri) -> bool {
    struct Classes<'a> {
        iri: &'a Iri,
        found: bool,
    }
    impl Visit<ArcStr> for Classes<'_> {
        fn visit_class(&mut self, class: &Class<ArcStr>) {
            self.found |= &class.0 == self.iri;
        }
    }
    let mut walk = Walk::new(Classes { iri, found: false });
    walk.class_expression(ce);
    walk.into_visit().found
}

#[cfg(test)]
mod tests {
    use horned_owl::model::{Build, DeclareClass, EquivalentClasses, SubClassOf};

    use super::*;
    use crate::tokens::plain;

    fn class(name: &str) -> ClassExpression<ArcStr> {
        ClassExpression::Class(Build::new_arc().class(format!("http://e/{name}")))
    }

    fn some(property: &str, filler: ClassExpression<ArcStr>) -> ClassExpression<ArcStr> {
        ClassExpression::ObjectSomeValuesFrom {
            ope: ObjectPropertyExpression::ObjectProperty(
                Build::new_arc().object_property(format!("http://e/{property}")),
            ),
            bce: Box::new(filler),
        }
    }

    fn prefixes() -> Prefixes {
        let mut prefixes = Prefixes::default();
        prefixes.set("", "http://e/");
        prefixes
    }

    fn placed(component: Component, entity: &str) -> (Slot, String) {
        let comp: Comp = component.into();
        let placement = place(
            &comp,
            &Build::new_arc().iri(format!("http://e/{entity}")),
            &prefixes(),
        );
        (placement.slot, plain(&placement.tokens))
    }

    #[test]
    fn sub_class_of_belongs_to_the_sub_class_and_is_a_usage_of_the_super_class() {
        let axiom = || {
            Component::SubClassOf(SubClassOf {
                sub: class("CNCMachine"),
                sup: some("hasPart", class("Machine")),
            })
        };
        assert_eq!(
            placed(axiom(), "CNCMachine"),
            (Slot::SubClassOf, "hasPart some Machine".to_owned())
        );
        assert_eq!(
            placed(axiom(), "Machine"),
            (
                Slot::Usage,
                "CNCMachine SubClassOf hasPart some Machine".to_owned()
            )
        );
    }

    #[test]
    fn general_class_axiom_belongs_to_the_classes_of_its_left_side() {
        let axiom = || {
            Component::SubClassOf(SubClassOf {
                sub: ClassExpression::ObjectIntersectionOf(vec![
                    class("Machine"),
                    some("hasComponent", class("Spindle")),
                ]),
                sup: class("CNCMachine"),
            })
        };
        assert_eq!(placed(axiom(), "Machine").0, Slot::GeneralClassAxiom);
        assert_eq!(placed(axiom(), "Spindle").0, Slot::GeneralClassAxiom);
        assert_eq!(placed(axiom(), "CNCMachine").0, Slot::Usage);
        assert!(is_general_class_axiom(&axiom()));
    }

    #[test]
    fn property_in_a_general_class_axiom_is_a_usage() {
        let axiom = Component::SubClassOf(SubClassOf {
            sub: ClassExpression::ObjectIntersectionOf(vec![
                class("Machine"),
                some("hasComponent", class("Spindle")),
            ]),
            sup: class("CNCMachine"),
        });
        assert_eq!(placed(axiom, "hasComponent").0, Slot::Usage);
    }

    fn entity(name: &str) -> Owner {
        Owner::Entity {
            iri: Build::new_arc().iri(format!("http://e/{name}")),
            kind: Some(EntityKind::Class),
        }
    }

    #[test]
    fn nary_axiom_has_all_owners() {
        let axiom: Comp = Component::EquivalentClasses(EquivalentClasses(vec![
            class("A"),
            class("B"),
            some("r", class("C")),
        ]))
        .into();
        assert_eq!(owners(&axiom), vec![entity("A"), entity("B")]);
    }

    #[test]
    fn general_class_axiom_owned_by_ontology() {
        let named: Comp = Component::SubClassOf(SubClassOf {
            sub: ClassExpression::ObjectIntersectionOf(vec![
                class("Machine"),
                some("hasComponent", class("Spindle")),
            ]),
            sup: class("CNCMachine"),
        })
        .into();
        assert_eq!(owners(&named), vec![entity("Machine"), entity("Spindle")]);
        let individual = Individual::Named(Build::new_arc().named_individual("http://e/a"));
        let anonymous: Comp = Component::SubClassOf(SubClassOf {
            sub: ClassExpression::ObjectHasValue {
                ope: ObjectPropertyExpression::ObjectProperty(
                    Build::new_arc().object_property("http://e/r"),
                ),
                i: individual,
            },
            sup: class("C"),
        })
        .into();
        assert_eq!(owners(&anonymous), vec![Owner::GeneralClassAxioms]);
    }

    #[test]
    fn ontology_annotation_owned_by_header_and_axiom_annotations_by_the_axiom() {
        use horned_owl::model::{Annotation, AnnotationValue, OntologyAnnotation};
        let b = Build::new_arc();
        let annotation = || Annotation {
            ap: b.annotation_property("http://e/seeAlso"),
            av: AnnotationValue::IRI(b.iri("http://e/X")),
            ann: Default::default(),
        };
        let header: Comp = Component::OntologyAnnotation(OntologyAnnotation(annotation())).into();
        assert_eq!(owners(&header), vec![Owner::Header]);
        let mut axiom: Comp = Component::SubClassOf(SubClassOf {
            sub: class("A"),
            sup: class("B"),
        })
        .into();
        axiom.ann.insert(annotation());
        assert_eq!(owners(&axiom), vec![entity("A")]);
    }

    #[test]
    fn equivalent_classes_show_the_other_operands() {
        let axiom = Component::EquivalentClasses(EquivalentClasses(vec![
            class("A"),
            class("B"),
            class("C"),
        ]));
        assert_eq!(placed(axiom, "B"), (Slot::EquivalentTo, "A, C".to_owned()));
    }

    #[test]
    fn declarations_of_other_entities_are_usages() {
        let declare =
            || Component::DeclareClass(DeclareClass(Build::new_arc().class("http://e/A")));
        assert_eq!(
            placed(declare(), "A"),
            (Slot::Declaration, "Declaration(Class(A))".to_owned())
        );
        assert_eq!(placed(declare(), "B").0, Slot::Usage);
    }
}
