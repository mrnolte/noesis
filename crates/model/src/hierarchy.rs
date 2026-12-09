//! The named entities of a document and their asserted hierarchy, as the Entities tool window shows them.
//! Classes follow Protégé's `AssertedClassHierarchyProvider` with `ChildClassExtractor` and
//! `ParentClassExtractor`: a class is below the named conjuncts of
//! its superclasses and of the expressions it is equivalent to, so `A ≡ B and (r only C)` puts `A` below `B` without
//! reasoning. Properties: only subproperty axioms between named properties count.

use horned_owl::model::{
    AnnotationAssertion, AnnotationProperty, AnnotationSubject, Class, ClassExpression,
    DataProperty, EquivalentClasses, Kinded, ObjectProperty, ObjectPropertyExpression,
    SubAnnotationPropertyOf, SubClassOf, SubDataPropertyOf, SubObjectPropertyExpression,
    SubObjectPropertyOf,
};

use crate::{ArcStr, Comp, Component, ComponentKind, ComponentStore, EntityKind, Iri, declared};

/// The declaration kinds, one per entity kind.
const DECLARATIONS: [ComponentKind; 6] = [
    ComponentKind::DeclareClass,
    ComponentKind::DeclareObjectProperty,
    ComponentKind::DeclareDataProperty,
    ComponentKind::DeclareAnnotationProperty,
    ComponentKind::DeclareNamedIndividual,
    ComponentKind::DeclareDatatype,
];

/// The axiom kinds that make a hierarchy.
const SUB_RELATIONS: [ComponentKind; 5] = [
    ComponentKind::SubClassOf,
    ComponentKind::EquivalentClasses,
    ComponentKind::SubObjectPropertyOf,
    ComponentKind::SubDataPropertyOf,
    ComponentKind::SubAnnotationPropertyOf,
];

/// One entry per declaring component, with its entity kind. Annotated declarations can repeat a kind/IRI pair;
/// [`ComponentStore::declared_iris`] returns distinct pairs.
pub fn declared_entities(store: &ComponentStore) -> impl Iterator<Item = (EntityKind, &Iri)> {
    DECLARATIONS
        .into_iter()
        .flat_map(|kind| store.by_kind(kind))
        .filter_map(|key| store.get(key))
        .filter_map(|comp| declared(&comp.component))
}

/// The declaration of the entity `iri` of `kind`.
pub fn declaration(kind: EntityKind, iri: &str) -> Component {
    use horned_owl::model::{
        DeclareAnnotationProperty, DeclareClass, DeclareDataProperty, DeclareDatatype,
        DeclareNamedIndividual, DeclareObjectProperty,
    };
    let build = horned_owl::model::Build::new_arc();
    match kind {
        EntityKind::Class => Component::DeclareClass(DeclareClass(build.class(iri))),
        EntityKind::ObjectProperty => {
            Component::DeclareObjectProperty(DeclareObjectProperty(build.object_property(iri)))
        }
        EntityKind::DataProperty => {
            Component::DeclareDataProperty(DeclareDataProperty(build.data_property(iri)))
        }
        EntityKind::AnnotationProperty => Component::DeclareAnnotationProperty(
            DeclareAnnotationProperty(build.annotation_property(iri)),
        ),
        EntityKind::NamedIndividual => {
            Component::DeclareNamedIndividual(DeclareNamedIndividual(build.named_individual(iri)))
        }
        EntityKind::Datatype => Component::DeclareDatatype(DeclareDatatype(build.datatype(iri))),
    }
}

/// The axiom that puts the entity `child` of `kind` below `parent` (a class below a class, a property below one of
/// its kind); `None` for kinds without a hierarchy (individuals, datatypes).
pub fn sub_entity_of(kind: EntityKind, child: &str, parent: &str) -> Option<Component> {
    let build = horned_owl::model::Build::new_arc();
    Some(match kind {
        EntityKind::Class => Component::SubClassOf(SubClassOf {
            sub: ClassExpression::Class(build.class(child)),
            sup: ClassExpression::Class(build.class(parent)),
        }),
        EntityKind::ObjectProperty => Component::SubObjectPropertyOf(SubObjectPropertyOf {
            sub: SubObjectPropertyExpression::ObjectPropertyExpression(
                ObjectPropertyExpression::ObjectProperty(build.object_property(child)),
            ),
            sup: ObjectPropertyExpression::ObjectProperty(build.object_property(parent)),
        }),
        EntityKind::DataProperty => Component::SubDataPropertyOf(SubDataPropertyOf {
            sub: build.data_property(child),
            sup: build.data_property(parent),
        }),
        EntityKind::AnnotationProperty => {
            Component::SubAnnotationPropertyOf(SubAnnotationPropertyOf {
                sub: build.annotation_property(child),
                sup: build.annotation_property(parent),
            })
        }
        EntityKind::NamedIndividual | EntityKind::Datatype => return None,
    })
}

/// Whether the Entities tool window reads `comp`: declarations, the axioms that put
/// something into the hierarchy (not general class axioms, not `A SubClassOf r some B`) and annotation assertions on
/// an IRI with one of the properties `names` (where names come from). A change of other components leaves the tree as
/// it is.
pub fn indexed(comp: &Comp, names: &[&str]) -> bool {
    let kind = comp.component.kind();
    if DECLARATIONS.contains(&kind) {
        return true;
    }
    if SUB_RELATIONS.contains(&kind) {
        return !sub_relations_of(comp).is_empty()
            || !equivalent_parents_of(comp).is_empty()
            || !named_equivalents_of(comp).is_empty();
    }
    match &comp.component {
        Component::AnnotationAssertion(AnnotationAssertion {
            subject: AnnotationSubject::IRI(_),
            ann,
        }) => names.contains(&ann.ap.0.as_ref()),
        _ => false,
    }
}

/// Whether replacing `before` by `after` changes what the index reads: not if only the
/// annotations of the axiom changed, since the index reads none.
pub fn indexed_change(before: &Comp, after: &Comp, names: &[&str]) -> bool {
    before.component != after.component && (indexed(before, names) || indexed(after, names))
}

/// The asserted hierarchy of `store` as the tree shows it: `(kind, child, parent)`.
///
/// Classes, after Protégé's `ChildClassExtractor`: `SubClassOf(A, X)` with a class `A` puts `A` below every named
/// conjunct of `X` (`X` itself if it is a class, the classes in a nested `ObjectIntersectionOf`).
/// `EquivalentClasses` with a class among its expressions puts, for every named conjunct `B` of one of its anonymous
/// expressions, the named conjuncts of the expressions without `B` below `B`. Restrictions, unions and class
/// expressions as subclasses do not count. Properties: subproperty axioms between two named properties of the same
/// kind; chains are left out.
pub fn sub_relations(store: &ComponentStore) -> impl Iterator<Item = (EntityKind, &Iri, &Iri)> {
    SUB_RELATIONS
        .into_iter()
        .flat_map(|kind| store.by_kind(kind))
        .filter_map(|key| store.get(key))
        .flat_map(sub_relations_of)
}

/// The part of [`sub_relations`] that `comp` gives.
fn sub_relations_of(comp: &Comp) -> Vec<(EntityKind, &Iri, &Iri)> {
    use crate::Component as C;
    match &comp.component {
        C::SubClassOf(SubClassOf {
            sub: ClassExpression::Class(Class(sub)),
            sup,
        }) => named_conjuncts(sup)
            .into_iter()
            .filter(|sup| *sup != sub)
            .map(|sup| (EntityKind::Class, sub, sup))
            .collect(),
        C::EquivalentClasses(EquivalentClasses(all)) => equivalent_children(all),
        C::SubObjectPropertyOf(SubObjectPropertyOf {
            sub:
                SubObjectPropertyExpression::ObjectPropertyExpression(
                    ObjectPropertyExpression::ObjectProperty(ObjectProperty(sub)),
                ),
            sup: ObjectPropertyExpression::ObjectProperty(ObjectProperty(sup)),
        }) => vec![(EntityKind::ObjectProperty, sub, sup)],
        C::SubDataPropertyOf(SubDataPropertyOf {
            sub: DataProperty(sub),
            sup: DataProperty(sup),
        }) => vec![(EntityKind::DataProperty, sub, sup)],
        C::SubAnnotationPropertyOf(SubAnnotationPropertyOf {
            sub: AnnotationProperty(sub),
            sup: AnnotationProperty(sup),
        }) => vec![(EntityKind::AnnotationProperty, sub, sup)],
        _ => Vec::new(),
    }
}

/// The parents of classes besides [`sub_relations`], which only decide what is a root of the tree (Protégé's
/// `ParentClassExtractor`): each class of an `EquivalentClasses` axiom has the named conjuncts of all other
/// expressions as parents, named equivalent classes too. `(child, parent)`.
pub fn equivalent_parents(store: &ComponentStore) -> impl Iterator<Item = (&Iri, &Iri)> {
    store
        .by_kind(ComponentKind::EquivalentClasses)
        .filter_map(|key| store.get(key))
        .flat_map(equivalent_parents_of)
}

/// The part of [`equivalent_parents`] that `comp` gives.
fn equivalent_parents_of(comp: &Comp) -> Vec<(&Iri, &Iri)> {
    match &comp.component {
        crate::Component::EquivalentClasses(EquivalentClasses(all)) => {
            let mut out = Vec::new();
            for (at, ce) in all.iter().enumerate() {
                let Some(class) = named(ce) else {
                    continue;
                };
                for (other, ce) in all.iter().enumerate() {
                    if other != at {
                        out.extend(
                            named_conjuncts(ce)
                                .into_iter()
                                .filter(|parent| *parent != class)
                                .map(|parent| (class, parent)),
                        );
                    }
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

/// The classes of the `EquivalentClasses` axioms whose expressions are all classes, as pairs both ways: Protégé shows
/// such a class wherever one of its equivalents is a child.
pub fn named_equivalents(store: &ComponentStore) -> impl Iterator<Item = (&Iri, &Iri)> {
    store
        .by_kind(ComponentKind::EquivalentClasses)
        .filter_map(|key| store.get(key))
        .flat_map(named_equivalents_of)
}

/// The part of [`named_equivalents`] that `comp` gives.
fn named_equivalents_of(comp: &Comp) -> Vec<(&Iri, &Iri)> {
    match &comp.component {
        crate::Component::EquivalentClasses(EquivalentClasses(all)) => {
            let classes: Vec<&Iri> = all
                .iter()
                .map(named)
                .collect::<Option<_>>()
                .unwrap_or_default();
            let mut out = Vec::new();
            for a in &classes {
                out.extend(classes.iter().filter(|b| *b != a).map(|b| (*a, *b)));
            }
            out
        }
        _ => Vec::new(),
    }
}

/// The class `ce` names, if it is one.
fn named(ce: &ClassExpression<ArcStr>) -> Option<&Iri> {
    match ce {
        ClassExpression::Class(Class(iri)) => Some(iri),
        _ => None,
    }
}

/// The named conjuncts of `ce`: `ce` itself if it is a class, the named conjuncts of the operands of an
/// intersection, nothing else (Protégé's `NamedClassExtractor`).
fn named_conjuncts(ce: &ClassExpression<ArcStr>) -> Vec<&Iri> {
    let mut out = Vec::new();
    let mut stack = vec![ce];
    while let Some(ce) = stack.pop() {
        match ce {
            ClassExpression::Class(Class(iri)) => out.push(iri),
            ClassExpression::ObjectIntersectionOf(operands) => stack.extend(operands.iter().rev()),
            _ => {}
        }
    }
    out
}

/// The children an `EquivalentClasses` axiom gives (Protégé's `ChildClassExtractor`): only with a class among its
/// expressions; for each named conjunct `B` of an anonymous expression, the named conjuncts of the expressions that
/// do not have `B` as a conjunct.
fn equivalent_children(all: &[ClassExpression<ArcStr>]) -> Vec<(EntityKind, &Iri, &Iri)> {
    if !all.iter().any(|ce| named(ce).is_some()) {
        return Vec::new();
    }
    let conjuncts: Vec<Vec<&Iri>> = all.iter().map(named_conjuncts).collect();
    let mut out = Vec::new();
    for (ce, of) in all.iter().zip(&conjuncts) {
        if named(ce).is_some() {
            continue;
        }
        for parent in of {
            for others in conjuncts.iter().filter(|c| !c.contains(parent)) {
                out.extend(
                    others
                        .iter()
                        .filter(|child| *child != parent)
                        .map(|child| (EntityKind::Class, *child, *parent)),
                );
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Format, LoadOptions, load};

    fn store(text: &str) -> ComponentStore {
        let options = LoadOptions {
            format: Some(Format::Manchester),
            ..LoadOptions::default()
        };
        let parsed = load(text.as_bytes(), &options).expect("loads");
        ComponentStore::from_components(parsed.components).0
    }

    #[test]
    fn hierarchy_as_protege_builds_it() {
        let s = store(
            "Prefix: : <http://e/>
Ontology: <http://e/o>
             ObjectProperty: r
             Class: A SubClassOf: B, C and (D and r some B), r some B
Class: B
Class: C
Class: D
             Class: E EquivalentTo: B and (r only (r some C))
             Class: F EquivalentTo: G
Class: G
             Class: H SubClassOf: B or C
             ObjectProperty: q SubPropertyOf: s
ObjectProperty: s
             ObjectProperty: t SubPropertyChain: q o s
             DataProperty: p SubPropertyOf: o
DataProperty: o
",
        );
        let short = |iri: &Iri| iri.to_string().trim_start_matches("http://e/").to_owned();
        let mut found: Vec<(EntityKind, String, String)> = sub_relations(&s)
            .map(|(k, a, b)| (k, short(a), short(b)))
            .collect();
        found.sort();
        let class = |a: &str, b: &str| (EntityKind::Class, a.to_owned(), b.to_owned());
        // Named conjuncts of superclasses, also nested; the named part of an equivalent intersection; no
        // restrictions, unions or named equivalents.
        assert_eq!(
            found,
            vec![
                class("A", "B"),
                class("A", "C"),
                class("A", "D"),
                class("E", "B"),
                (EntityKind::ObjectProperty, "q".into(), "s".into()),
                (EntityKind::DataProperty, "p".into(), "o".into()),
            ]
        );
        let mut parents: Vec<(String, String)> = equivalent_parents(&s)
            .map(|(a, b)| (short(a), short(b)))
            .collect();
        parents.sort();
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            parents,
            vec![pair("E", "B"), pair("F", "G"), pair("G", "F")]
        );
        let mut synonyms: Vec<(String, String)> = named_equivalents(&s)
            .map(|(a, b)| (short(a), short(b)))
            .collect();
        synonyms.sort();
        assert_eq!(synonyms, vec![pair("F", "G"), pair("G", "F")]);
    }

    #[test]
    fn index_reads_declarations_hierarchy_and_names() {
        let s = store(
            "Prefix: : <http://e/>
Prefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>
Ontology: <http://e/o>
AnnotationProperty: rdfs:label
AnnotationProperty: rdfs:comment
ObjectProperty: r
             Class: A
    Annotations: rdfs:label \"A\", rdfs:comment \"about A\"
    SubClassOf: B
    DisjointWith: C
Class: B
Class: C
",
        );
        let names = [crate::vocab::RDFS_LABEL];
        for (_, comp) in s.iter() {
            let expected = match &comp.component {
                Component::AnnotationAssertion(a) => {
                    a.ann.ap.0.as_ref() == crate::vocab::RDFS_LABEL
                }
                Component::SubClassOf(_) => true,
                Component::DisjointClasses(_) | Component::OntologyAnnotation(_) => false,
                other => declared(other).is_some(),
            };
            assert_eq!(indexed(comp, &names), expected, "{:?}", comp.component);
        }
        assert!(
            s.iter()
                .any(|(_, c)| matches!(c.component, Component::DisjointClasses(_))),
            "the ontology has an axiom the index does not read"
        );
    }

    fn functional(text: &str) -> ComponentStore {
        let options = LoadOptions {
            format: Some(Format::Functional),
            ..LoadOptions::default()
        };
        let parsed = load(text.as_bytes(), &options).expect("loads");
        ComponentStore::from_components(parsed.components).0
    }

    /// The only axiom of `kind` in `s`.
    fn only(s: &ComponentStore, kind: ComponentKind) -> &Comp {
        let mut found = s.by_kind(kind).filter_map(|key| s.get(key));
        let comp = found.next().expect("one axiom of the kind");
        assert!(found.next().is_none(), "one axiom of the kind");
        comp
    }

    /// Axioms outside the displayed hierarchy leave the index unchanged.
    #[test]
    fn index_ignores_axioms_outside_the_tree() {
        let s = functional(
            "Prefix(:=<http://e/>)
Ontology(<http://e/o>
SubClassOf(ObjectSomeValuesFrom(:r :A) :B)
SubClassOf(:A ObjectSomeValuesFrom(:r :B))
SubClassOf(:A :A)
EquivalentClasses(ObjectSomeValuesFrom(:r :A) ObjectSomeValuesFrom(:s :B))
SubObjectPropertyOf(ObjectPropertyChain(:r :s) :t)
SubObjectPropertyOf(ObjectInverseOf(:r) :t)
EquivalentClasses(:A ObjectSomeValuesFrom(:r :B))
)",
        );
        for (_, comp) in s.iter() {
            assert!(!indexed(comp, &[]), "{:?}", comp.component);
        }
        let s = functional(
            "Prefix(:=<http://e/>)
Ontology(<http://e/o>
SubClassOf(:A ObjectIntersectionOf(:B ObjectSomeValuesFrom(:r :C)))
EquivalentClasses(:A ObjectIntersectionOf(:B ObjectSomeValuesFrom(:r :C)))
EquivalentClasses(:C :D)
SubObjectPropertyOf(:r :t)
SubDataPropertyOf(:d :e)
SubAnnotationPropertyOf(:p :q)
)",
        );
        let relations: Vec<_> = s
            .iter()
            .filter(|(_, comp)| SUB_RELATIONS.contains(&comp.component.kind()))
            .collect();
        assert_eq!(relations.len(), 6);
        for (_, comp) in relations {
            assert!(indexed(comp, &[]), "{:?}", comp.component);
        }
    }

    /// Axiom annotations do not affect the hierarchy index.
    #[test]
    fn index_ignores_axiom_annotations() {
        let plain = functional(
            "Prefix(:=<http://e/>)
Ontology(<http://e/o>
SubClassOf(:A :B)
)",
        );
        let annotated = functional(
            "Prefix(:=<http://e/>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<http://e/o>
SubClassOf(Annotation(rdfs:comment \"why\") :A :B)
)",
        );
        let other = functional(
            "Prefix(:=<http://e/>)
Ontology(<http://e/o>
SubClassOf(:A :C)
)",
        );
        let [plain, annotated, other] =
            [&plain, &annotated, &other].map(|s| only(s, ComponentKind::SubClassOf));
        assert!(!indexed_change(plain, annotated, &[]));
        assert!(!indexed_change(annotated, plain, &[]));
        assert!(indexed_change(plain, other, &[]));
    }

    #[test]
    fn declared_entities_with_puns() {
        let s = store(
            "Prefix: : <http://e/>\nOntology: <http://e/o>\nClass: A\nIndividual: A\nDatatype: T\n",
        );
        let mut found: Vec<(EntityKind, String)> = declared_entities(&s)
            .map(|(k, i)| (k, i.to_string()))
            .collect();
        found.sort();
        assert_eq!(
            found,
            vec![
                (EntityKind::Class, "http://e/A".into()),
                (EntityKind::Datatype, "http://e/T".into()),
                (EntityKind::NamedIndividual, "http://e/A".into()),
            ]
        );
    }
}
