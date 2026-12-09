//! Every OWL 2 construct through the views of the model: tokens, facts, the characteristic axioms of the property
//! frame and the profile checks. The profile checks are those of one component; what needs the whole ontology (simple
//! properties, declarations, punning) is not part of them.

use model::frame::{Characteristic, characteristic_axiom};
use model::language::{Profile, local_violations, violation_category, violation_iri};
use model::{Comp, EntityKind, LoadOptions, Prefixes, load, tokens};
use testkit::entry;

const NS: &str = "http://example.org/noesis/edge-cases/ofn/all-constructs#";

/// The name of the shape of `facts`, without its fields.
fn shape_name(shape: &model::facts::Shape) -> String {
    format!("{shape:?}")
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect()
}

#[test]
fn every_owl2_construct_maps_through_tokens_facts_frame_language() {
    let file = entry("edge-cases/ofn/all-constructs.ofn");
    let parsed = load(
        &file.read(),
        &LoadOptions {
            extension: file.extension(),
            ..LoadOptions::default()
        },
    )
    .expect("all constructs load");
    let prefixes: Prefixes = parsed.prefixes.clone().into_iter().flatten().collect();
    let profiles = [Profile::EL, Profile::QL, Profile::RL, Profile::OWL2DL];
    let short = |iri: &str| tokens::short_name(iri, &prefixes);

    let mut lines: Vec<String> = parsed
        .components
        .iter()
        .map(|comp| {
            let facts = model::facts::facts(comp);
            let uses: Vec<String> = facts.uses.iter().map(|(_, iri)| short(iri)).collect();
            let mut line = format!(
                "{} | {} | uses {}",
                tokens::plain(&tokens::component(comp, &prefixes)),
                shape_name(&facts.shape),
                uses.join(" "),
            );
            for profile in profiles {
                for violation in local_violations(profile, comp) {
                    let iri = violation_iri(&violation).map(|iri| short(iri));
                    line.push_str(&format!(
                        " | {}: {}{}",
                        model::language::profile_name(profile),
                        violation_category(&violation),
                        iri.map(|iri| format!(" {iri}")).unwrap_or_default(),
                    ));
                }
            }
            line
        })
        .collect();
    lines.sort();

    for (kind, iri, characteristics) in [
        (
            EntityKind::ObjectProperty,
            "p",
            &Characteristic::OBJECT_PROPERTY[..],
        ),
        (
            EntityKind::DataProperty,
            "d",
            &Characteristic::DATA_PROPERTY[..],
        ),
    ] {
        let iri = model::iri(&format!("{NS}{iri}"));
        for characteristic in Characteristic::OBJECT_PROPERTY {
            // A property has exactly the characteristics its frame offers.
            assert_eq!(
                characteristic_axiom(kind, &iri, characteristic).is_some(),
                characteristics.contains(&characteristic),
                "{kind:?} {characteristic:?}"
            );
        }
        for characteristic in characteristics {
            let axiom = characteristic_axiom(kind, &iri, *characteristic)
                .map(|component| {
                    let comp: Comp = component.into();
                    tokens::plain(&tokens::component(&comp, &prefixes))
                })
                .unwrap_or_else(|| "none".to_owned());
            lines.push(format!("frame {kind:?} {characteristic:?}: {axiom}"));
        }
    }
    insta::assert_snapshot!(lines.join("\n"));
}
