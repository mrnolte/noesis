//! Modeling pitfalls after the OOPS! catalog.

use analysis::{Finding, FindingKind, Target, ids};
use model::facts::build;
use model::{Comp, EntityKind, Iri};

use super::{Telling, entities, go_to_entity, kind_case, main_doc, reason};
use crate::diagnostic::InputKind;
use crate::diagnostic::fixes::{
    Action, Fix, FixContext, Then, add, inverse_name, remove, replace, rewrite,
};
use crate::message::{Message, msg};

/// The entity a finding is about, with the document that has the problem.
fn subject(finding: &Finding) -> Option<(model::DocId, &Iri, EntityKind)> {
    match &finding.kind {
        FindingKind::Entity { iri, kind, .. } => Some((main_doc(finding)?, iri, *kind)),
        _ => None,
    }
}

/// Jumps to the entity.
fn go(finding: &Finding, out: &mut Vec<Fix>) {
    if let Some((doc, iri, _)) = subject(finding) {
        out.push(go_to_entity(doc, iri));
    }
}

/// Removes the axioms of the finding.
fn remove_axioms(finding: &Finding, title: Message, out: &mut Vec<Fix>) {
    if let FindingKind::Entity { axioms, .. } | FindingKind::Entities { axioms, .. } = &finding.kind
    {
        out.push((
            title,
            Action::Commands(axioms.iter().map(|id| remove(*id)).collect()),
        ));
    }
}

/// Deletes the entity with everything its document says about it.
fn delete(finding: &Finding, cx: &FixContext<'_>, out: &mut Vec<Fix>) {
    if let Some((doc, iri, _)) = subject(finding) {
        out.push((
            msg!("fix-delete-entity", entity = entity(iri)),
            Action::Commands(cx.mentioning(doc, iri).into_iter().map(remove).collect()),
        ));
    }
}

/// Declares the first two entities equivalent, or jumps to the others.
fn declare_equivalent(
    finding: &Finding,
    component: impl Fn(&Iri, &Iri) -> Option<model::Component>,
    out: &mut Vec<Fix>,
) {
    let FindingKind::Entities { iris, .. } = &finding.kind else {
        return;
    };
    if let (Some(doc), [a, b, ..]) = (main_doc(finding), iris.as_slice())
        && let Some(component) = component(a, b)
    {
        out.push((
            msg!(
                "fix-declare-equivalent",
                first = entity(a),
                second = entity(b)
            ),
            Action::Commands(vec![add(doc, component)]),
        ));
    }
    for target in finding.targets.iter().skip(1).chain(&finding.related) {
        if let Target::Entity { iri, .. } = target {
            out.push((
                msg!("fix-go-to-entity", entity = entity(iri)),
                Action::Navigate(target.clone()),
            ));
        }
    }
}

pub(super) const TELLINGS: &[Telling] = &[
    Telling {
        rule: ids::MODELING_SYNONYM_CLASSES,
        words: |finding, _| {
            let FindingKind::Entities { iris, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!("problem-synonym-classes", entities = list(entities(iris))),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| remove_axioms(finding, msg!("fix-remove-equivalence"), out),
    },
    Telling {
        rule: ids::MODELING_IS_RELATIONSHIP,
        words: |finding, _| {
            let FindingKind::Entity { iri, kind, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-is-relationship",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, cx, out| {
            let Some((doc, iri, _)) = subject(finding) else {
                return;
            };
            let mut conversion = Vec::new();
            let mut converted = false;
            let mut supported = true;
            for id in cx.mentioning(doc, iri) {
                let Some(comp) = cx.comp(id) else { continue };
                match model::facts::shape(&comp.component) {
                    model::facts::Shape::Declaration
                    | model::facts::Shape::AnnotationAssertion { .. } => {
                        conversion.push(remove(id))
                    }
                    _ => match build::relationship_as_subclass(comp, iri) {
                        Some(comp) => {
                            converted = true;
                            conversion.push(replace(id, comp));
                        }
                        None => {
                            supported = false;
                            break;
                        }
                    },
                }
            }
            if supported && converted {
                out.push((
                    msg!("fix-replace-with-subclass"),
                    Action::Commands(conversion),
                ));
            }
            delete(finding, cx, out);
        },
    },
    Telling {
        rule: ids::MODELING_UNCONNECTED,
        words: |finding, _| {
            let FindingKind::Entity { iri, kind, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-unconnected",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                reason(finding),
            ))
        },
        fixes: delete,
    },
    Telling {
        rule: ids::MODELING_WRONG_INVERSE,
        words: |finding, _| {
            let FindingKind::Entities { iris, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!("problem-wrong-inverse", entities = list(entities(iris))),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| remove_axioms(finding, msg!("fix-remove-inverse"), out),
    },
    Telling {
        rule: ids::MODELING_CLASS_CYCLE,
        words: |finding, _| {
            let FindingKind::Cycle { classes, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!("problem-class-cycle", classes = list(entities(classes))),
                reason(finding),
            ))
        },
        fixes: |finding, cx, out| {
            let FindingKind::Cycle { classes, axioms } = &finding.kind else {
                return;
            };
            for (at, id) in axioms.iter().enumerate() {
                let sub = &classes[at];
                let sup = &classes[(at + 1) % classes.len()];
                out.push((
                    msg!(
                        "fix-remove-subclass",
                        class = entity(sub),
                        parent = entity(sup)
                    ),
                    Action::Commands(vec![remove(*id)]),
                ));
            }
            let all: Vec<&str> = classes.iter().map(|c| &**c).collect();
            if let Some(commands) = rewrite(cx, axioms, &build::equivalent_all(&all)) {
                out.push((
                    msg!("fix-make-classes-equivalent"),
                    Action::Commands(commands),
                ));
            }
        },
    },
    Telling {
        rule: ids::MODELING_MERGED_CONCEPTS,
        words: |finding, _| {
            let FindingKind::Entity { iri, kind, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-merged-concepts",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| go(finding, out),
    },
    Telling {
        rule: ids::MODELING_MISSING_DISJOINTNESS,
        words: |finding, _| Some((msg!("problem-missing-disjointness"), reason(finding))),
        fixes: |finding, _, out| {
            if let Some(target) = finding.targets.first() {
                out.push((
                    msg!("fix-go-to-ontology-header"),
                    Action::Navigate(target.clone()),
                ));
            }
        },
    },
    Telling {
        rule: ids::MODELING_MISSING_DOMAIN_RANGE,
        words: |finding, _| {
            let FindingKind::Entity {
                iri, kind, missing, ..
            } = &finding.kind
            else {
                return None;
            };
            let message = match missing.as_slice() {
                ["domain"] => msg!(
                    "problem-missing-domain",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                ["range"] => msg!(
                    "problem-missing-range",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                _ => msg!(
                    "problem-missing-domain-and-range",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
            };
            Some((message, reason(finding)))
        },
        fixes: |finding, _, out| {
            let (FindingKind::Entity { missing, .. }, Some((doc, iri, kind))) =
                (&finding.kind, subject(finding))
            else {
                return;
            };
            for what in missing {
                let range = *what == "range";
                out.push((
                    if range {
                        msg!("fix-add-range")
                    } else {
                        msg!("fix-add-domain")
                    },
                    Action::Input {
                        input: InputKind::Iri,
                        initial: String::new(),
                        prompt: if range && kind == EntityKind::DataProperty {
                            msg!("prompt-datatype")
                        } else {
                            msg!("prompt-class")
                        },
                        then: Then::Domain {
                            doc,
                            kind,
                            property: iri.clone(),
                            range,
                        },
                    },
                ));
            }
        },
    },
    Telling {
        rule: ids::MODELING_EQUIVALENT_PROPERTIES_MISSING,
        words: |finding, _| {
            let FindingKind::Entities { iris, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-equivalent-missing",
                    entities = list(entities(iris))
                ),
                reason(finding),
            ))
        },
        fixes: |finding, cx, out| {
            let equivalent = |a: &Iri, b: &Iri| {
                let kind = cx
                    .snapshot
                    .documents()
                    .flat_map(|d| {
                        d.store()
                            .declarations(a)
                            .map(|(k, _)| k)
                            .collect::<Vec<_>>()
                    })
                    .find(|k| matches!(k, EntityKind::ObjectProperty | EntityKind::DataProperty))?;
                build::equivalent_properties(kind, a, b)
            };
            declare_equivalent(finding, equivalent, out);
        },
    },
    Telling {
        rule: ids::MODELING_MISSING_INVERSE,
        words: |finding, _| {
            let FindingKind::Entity { iri, kind, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-missing-inverse",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| {
            let Some((doc, iri, _)) = subject(finding) else {
                return;
            };
            let inverse = inverse_name(iri);
            out.push((
                msg!("fix-create-inverse", entity = entity(inverse.clone())),
                Action::Commands(vec![
                    add(
                        doc,
                        model::hierarchy::declaration(EntityKind::ObjectProperty, &inverse),
                    ),
                    add(doc, build::inverse(iri, &inverse)),
                ]),
            ));
        },
    },
    Telling {
        rule: ids::MODELING_MULTIPLE_DOMAINS,
        words: |finding, _| {
            let FindingKind::MultipleDomains {
                property,
                domains,
                ranges,
                ..
            } = &finding.kind
            else {
                return None;
            };
            let message = match (domains.len() > 1, ranges.len() > 1) {
                (true, true) => msg!(
                    "problem-several-domains-and-ranges",
                    property = entity(property)
                ),
                (true, false) => msg!("problem-several-domains", property = entity(property)),
                _ => msg!("problem-several-ranges", property = entity(property)),
            };
            Some((message, reason(finding)))
        },
        fixes: |finding, cx, out| {
            let FindingKind::MultipleDomains {
                domains, ranges, ..
            } = &finding.kind
            else {
                return;
            };
            for (list, is_domain) in [(domains, true), (ranges, false)] {
                if list.len() < 2 {
                    continue;
                }
                let found: Vec<&Comp> = list.iter().filter_map(|id| cx.comp(*id)).collect();
                for union in [true, false] {
                    if let Some(component) = build::combined(&found, union)
                        && let Some(commands) = rewrite(cx, list, &component)
                    {
                        out.push((
                            match (is_domain, union) {
                                (true, true) => msg!("fix-combine-domains-union"),
                                (true, false) => msg!("fix-combine-domains-intersection"),
                                (false, true) => msg!("fix-combine-ranges-union"),
                                (false, false) => msg!("fix-combine-ranges-intersection"),
                            },
                            Action::Commands(commands),
                        ));
                    }
                }
            }
        },
    },
    Telling {
        rule: ids::MODELING_MISCELLANEOUS_CLASS,
        words: |finding, _| {
            let FindingKind::Entity { iri, kind, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-miscellaneous-class",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| go(finding, out),
    },
    Telling {
        rule: ids::MODELING_NAMING_CONVENTION,
        words: |finding, _| {
            let FindingKind::NamingConvention { majority, iris } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-naming-convention",
                    entities = list(entities(iris)),
                    count = number(iris.len()),
                    majority = text(*majority)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| {
            if let (FindingKind::NamingConvention { iris, .. }, Some(doc)) =
                (&finding.kind, main_doc(finding))
                && let Some(first) = iris.first()
            {
                out.push(go_to_entity(doc, first));
            }
        },
    },
    Telling {
        rule: ids::MODELING_RECURSIVE_DEFINITION,
        words: |finding, _| {
            let FindingKind::Entity { iri, kind, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-recursive-definition",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| remove_axioms(finding, msg!("fix-remove-axiom"), out),
    },
    Telling {
        rule: ids::MODELING_SELF_INVERSE,
        words: |finding, _| {
            let FindingKind::Entity { iri, kind, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-self-inverse",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, cx, out| {
            if let FindingKind::Entity { iri, axioms, .. } = &finding.kind
                && let Some(id) = axioms.first()
            {
                if let Some(commands) = rewrite(cx, &[*id], &build::symmetric(iri)) {
                    out.push((msg!("fix-make-symmetric"), Action::Commands(commands)));
                }
                out.push((
                    msg!("fix-remove-axiom"),
                    Action::Commands(vec![remove(*id)]),
                ));
            }
        },
    },
    Telling {
        rule: ids::MODELING_INVERSE_OF_SYMMETRIC,
        words: |finding, _| {
            let FindingKind::Entities { iris, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-inverse-of-symmetric",
                    entities = list(entities(iris))
                ),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| remove_axioms(finding, msg!("fix-remove-inverse"), out),
    },
    Telling {
        rule: ids::MODELING_WRONG_EQUIVALENT_PROPERTIES,
        words: |finding, _| {
            let FindingKind::Entities { iris, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-wrong-equivalent-properties",
                    entities = list(entities(iris))
                ),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| remove_axioms(finding, msg!("fix-remove-equivalence"), out),
    },
    Telling {
        rule: ids::MODELING_WRONG_SYMMETRIC,
        words: |finding, _| {
            let FindingKind::Entity { iri, kind, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-wrong-symmetric",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| remove_axioms(finding, msg!("fix-remove-symmetric"), out),
    },
    Telling {
        rule: ids::MODELING_WRONG_TRANSITIVE,
        words: |finding, _| {
            let FindingKind::Entity { iri, kind, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-wrong-transitive",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| remove_axioms(finding, msg!("fix-remove-transitive"), out),
    },
    Telling {
        rule: ids::MODELING_EQUIVALENT_CLASSES_MISSING,
        words: |finding, _| {
            let FindingKind::Entities { iris, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-equivalent-missing",
                    entities = list(entities(iris))
                ),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| {
            declare_equivalent(finding, |a, b| Some(build::equivalent_classes(a, b)), out);
        },
    },
    Telling {
        rule: ids::MODELING_SAME_LABEL,
        words: |finding, _| {
            let FindingKind::Entities { iris, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!("problem-same-label", entities = list(entities(iris))),
                reason(finding),
            ))
        },
        fixes: |finding, _, out| {
            declare_equivalent(finding, |a, b| Some(build::equivalent_classes(a, b)), out);
        },
    },
    Telling {
        rule: ids::MODELING_SINGLE_PROPERTY_CHAIN,
        words: |finding, _| {
            let FindingKind::Entity { iri, kind, .. } = &finding.kind else {
                return None;
            };
            Some((
                msg!(
                    "problem-single-property-chain",
                    kind = case(kind_case(*kind)),
                    entity = entity(iri)
                ),
                reason(finding),
            ))
        },
        fixes: |finding, cx, out| {
            if let FindingKind::Entity { axioms, .. } = &finding.kind
                && let Some(id) = axioms.first()
                && let Some(comp) = cx.comp(*id)
                && let Some(sub) = build::chain_as_sub_property(comp)
                && let Some(commands) = rewrite(cx, &[*id], &sub)
            {
                out.push((
                    msg!("fix-replace-with-subproperty"),
                    Action::Commands(commands),
                ));
            }
        },
    },
];
