//! Every Pizza component as Manchester-style tokens for the views.

use model::{LoadOptions, Prefixes, Token, load, tokens};
use testkit::entry;

/// Every component of `pizza.omn` as the UI shows it, one per line and sorted; entity references are checked to
/// carry their IRI.
#[test]
fn tokens_of_all_pizza_components() {
    let file = entry("pizza/pizza.omn");
    let parsed = load(
        &file.read(),
        &LoadOptions {
            extension: file.extension(),
            ..LoadOptions::default()
        },
    )
    .expect("pizza loads");
    let prefixes: Prefixes = parsed.prefixes.clone().into_iter().flatten().collect();
    let mut lines: Vec<String> = parsed
        .components
        .iter()
        .map(|comp| {
            let tokens = tokens::component(comp, &prefixes);
            for token in &tokens {
                if let Token::Entity { iri, text, .. } = token {
                    assert!(
                        text == &format!("<{iri}>")
                            || iri.ends_with(text.rsplit(':').next().unwrap_or(text)),
                        "{text} does not name {iri}"
                    );
                }
            }
            tokens::plain(&tokens)
        })
        .collect();
    lines.sort();
    insta::assert_snapshot!(lines.join("\n"));
}

mod short_names {
    use horned_owl::model::{
        ClassExpression, ObjectPropertyExpression, SubObjectPropertyExpression,
    };
    use model::frame::Slot;
    use model::manchester::{EntryContext, read_entry};
    use model::{Component, EntityKind, Prefixes, iri, tokens};
    use proptest::prelude::*;

    /// Local names that name themselves, words the Manchester reader treats as keywords in any case, numbers, and
    /// characters beyond U+FFFF.
    fn local_name() -> impl Strategy<Value = String> {
        let keyword = prop::sample::select(vec![
            "not",
            "and",
            "or",
            "that",
            "some",
            "only",
            "value",
            "Self",
            "min",
            "max",
            "exactly",
            "inverse",
            "o",
            "length",
            "minLength",
            "maxLength",
            "pattern",
            "langRange",
            "totalDigits",
            "fractionDigits",
            "true",
            "false",
            "Functional",
            "Transitive",
            "SameAs",
            "DifferentFrom",
            "SubClassOf",
            "EquivalentTo",
        ])
        .prop_flat_map(|word| {
            prop::sample::select(vec![
                word.to_owned(),
                word.to_uppercase(),
                word.to_lowercase(),
            ])
        });
        prop_oneof![
            keyword,
            "[A-Za-z][A-Za-z0-9_]{0,8}",
            "[0-9]{1,4}",
            "[𝐀-𝐙][a-z]{0,3}",
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        #[test]
        fn short_names_read_back_as_the_same_iri(local in local_name()) {
            let prefixes: Prefixes = [("", "http://e/")].into_iter().collect();
            let full = format!("http://e/{local}");
            let short = tokens::field_name(&full, &prefixes);
            prop_assert_eq!(tokens::expand(&short, &prefixes), Some(full.clone()), "{}", short);
            let context = EntryContext {
                prefixes: &prefixes,
                data_properties: &[],
                datatypes: &[],
            };
            let read = read_entry(EntityKind::Class, &iri("http://e/Sub"), Slot::SubClassOf, &short, &context);
            match read {
                Ok(Component::SubClassOf(axiom)) => match axiom.sup {
                    ClassExpression::Class(class) => prop_assert_eq!(class.0.as_ref(), full.as_str()),
                    other => prop_assert!(false, "{} read as {:?}", short, other),
                },
                other => prop_assert!(false, "{} read as {:?}", short, other),
            }
            // Between the `o` of a property chain as well.
            let chain = format!("{short} o {short}");
            let read = read_entry(EntityKind::ObjectProperty, &iri("http://e/p"), Slot::PropertyChain, &chain, &context);
            match read {
                Ok(Component::SubObjectPropertyOf(axiom)) => match axiom.sub {
                    SubObjectPropertyExpression::ObjectPropertyChain(chain) => {
                        prop_assert_eq!(chain.len(), 2);
                        for link in chain {
                            match link {
                                ObjectPropertyExpression::ObjectProperty(p) => {
                                    prop_assert_eq!(p.0.as_ref(), full.as_str());
                                }
                                other => prop_assert!(false, "{:?}", other),
                            }
                        }
                    }
                    other => prop_assert!(false, "{} read as {:?}", chain, other),
                },
                other => prop_assert!(false, "{} read as {:?}", chain, other),
            }
        }
    }
}
