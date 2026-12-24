//! What the violations of OWL 2 profiles and the constructs of description logic names say to the user.

use model::language::{Construct, Expressivity, Violation, constructs_of, violation_property};

use crate::message::{Arg, Message, msg};

/// A violation in words.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Told {
    /// The sentence, starting with a verb („Uses …“).
    pub(crate) message: Message,
    /// What kind of violation, in a few words („Inverse Property“), as a list shows it beside the sentence.
    pub(crate) category: Message,
}

/// What `violation` says.
pub(crate) fn told(violation: &Violation) -> Told {
    use Violation as V;
    let property = || violation_property(violation).map_or_else(|| Arg::text(""), Arg::entity);
    let undeclared = |kind: &'static str, iri| {
        (
            msg!(
                "violation-undeclared",
                kind = case(kind),
                entity = entity(iri)
            ),
            msg!("category-undeclared"),
        )
    };
    let non_simple = |message| (message, msg!("category-non-simple"));
    let (message, category) = match violation {
        V::UseOfNonAtomicClassExpression { .. } => (
            msg!("violation-non-atomic-class"),
            msg!("category-class-expression"),
        ),
        V::UseOfNonSubClassExpression { .. } => {
            (msg!("violation-non-sub-class"), msg!("category-left"))
        }
        V::UseOfNonSuperClassExpression { .. } => {
            (msg!("violation-non-super-class"), msg!("category-right"))
        }
        V::UseOfIllegalClassExpression { .. } => (
            msg!("violation-class-expression"),
            msg!("category-class-expression"),
        ),
        V::UseOfClassExpressionWithTooFewOperands { .. } => {
            (msg!("violation-few-classes"), msg!("category-few-operands"))
        }
        V::UseOfDataRangeWithTooFewOperands { .. } => {
            (msg!("violation-few-ranges"), msg!("category-few-operands"))
        }
        V::UseOfBuiltinDatatypeInDatatypeDefinition { .. } => (
            msg!("violation-builtin-datatype"),
            msg!("category-datatype-definition"),
        ),
        V::UseOfNonSimplePropertyInObjectHasSelf { .. } => {
            non_simple(msg!("violation-non-simple-self", entity = same(property())))
        }
        V::UseOfNonSimplePropertyInCardinalityRestriction { .. } => non_simple(msg!(
            "violation-non-simple-cardinality",
            entity = same(property())
        )),
        V::UseOfNonSimplePropertyInDisjointPropertiesAxiom { .. } => {
            non_simple(msg!("violation-non-simple-disjoint"))
        }
        V::UseOfNonSimplePropertyInIrreflexivePropertyAxiom { .. } => {
            non_simple(msg!("violation-non-simple-irreflexive"))
        }
        V::UseOfNonSimplePropertyInAsymmetricPropertyAxiom { .. } => {
            non_simple(msg!("violation-non-simple-asymmetric"))
        }
        V::UseOfNonSimplePropertyInFunctionalPropertyAxiom { .. } => {
            non_simple(msg!("violation-non-simple-functional"))
        }
        V::UseOfNonSimplePropertyInInverseFunctionalPropertyAxiom { .. } => {
            non_simple(msg!("violation-non-simple-inverse-functional"))
        }
        V::UseOfPropertyInChainCausingCycle { cycle } => (
            msg!(
                "violation-chain-cycle",
                cycle = same(joined(
                    cycle.iter().map(|p| Arg::entity(&p.0)),
                    |first, rest| msg!(
                        "violation-chain-step",
                        first = same(first),
                        rest = same(rest)
                    )
                ))
            ),
            msg!("category-chain-cycle"),
        ),
        V::UseOfUndeclaredClass { iri } => undeclared("Class", iri),
        V::UseOfUndeclaredObjectProperty { iri } => undeclared("ObjectProperty", iri),
        V::UseOfUndeclaredDataProperty { iri } => undeclared("DataProperty", iri),
        V::UseOfUndeclaredAnnotationProperty { iri } => undeclared("AnnotationProperty", iri),
        V::UseOfUndeclaredDatatype { iri } => undeclared("Datatype", iri),
        V::UseOfIllegalPunning { iri, kinds } => (
            msg!(
                "violation-punning",
                entity = entity(iri),
                kinds = list(
                    kinds
                        .iter()
                        .map(|kind| Arg::message(msg!("kind-lower", kind = case(*kind))))
                )
            ),
            msg!("category-punning"),
        ),
        V::UseOfReservedVocabulary { iri } => (
            msg!("violation-reserved", entity = entity(iri)),
            msg!("category-reserved"),
        ),
        V::UseOfDataOneOfWithMultipleLiterals { .. } => (
            msg!("violation-several-literals"),
            msg!("category-data-enumeration"),
        ),
        V::UseOfObjectPropertyInverse { .. } => {
            (msg!("violation-inverse"), msg!("category-inverse"))
        }
        V::UseOfAnonymousIndividual { .. } => {
            (msg!("violation-anonymous"), msg!("category-anonymous"))
        }
        V::UseOfPropertyChainWithoutRangeOnLastProperty { .. } => {
            (msg!("violation-chain-range"), msg!("category-chain-range"))
        }
        V::UseOfIllegalAxiomKind { reason, .. } => (
            msg!("violation-axiom-kind", why = text(*reason)),
            msg!("category-axiom-kind"),
        ),
    };
    Told { message, category }
}

/// `items` joined from the end by `join`; an empty text for none.
fn joined(items: impl DoubleEndedIterator<Item = Arg>, join: impl Fn(Arg, Arg) -> Message) -> Arg {
    items
        .rev()
        .reduce(|rest, first| Arg::message(join(first, rest)))
        .unwrap_or_else(|| Arg::text(""))
}

/// What an axiom with the constructs of `beyond` does.
pub(crate) fn uses(beyond: Expressivity) -> Message {
    let constructs = constructs_of(beyond).into_iter().map(|construct| {
        Arg::message(msg!(
            "violation-construct",
            construct = case(construct_case(construct)),
            letter = text(construct.as_str())
        ))
    });
    msg!(
        "violation-constructs",
        constructs = same(joined(constructs, |first, rest| msg!(
            "list-more",
            first = same(first),
            rest = same(rest)
        )))
    )
}

/// What `construct` means, as a title: „Complex Concept Negation“.
pub(crate) fn construct_title(construct: Construct) -> Message {
    msg!(
        "construct-title",
        construct = case(construct_case(construct))
    )
}

/// The name of `construct` in the cases of the words.
fn construct_case(construct: Construct) -> &'static str {
    match construct {
        Construct::Transitive => "Transitive",
        Construct::D => "D",
        other => other.as_str(),
    }
}
