//! Loading the corpus through Horned-OWL.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use model::{
    ComponentKind, FileState, Format, Kinded, LoadError, LoadOptions, ParsedOntology, Unmapped,
    load, load_pieces,
};
use testkit::{Entry, Expect, Group};

use testkit::KNOWN_HORNED_GAPS;

fn load_entry(entry: &Entry) -> Result<ParsedOntology, LoadError> {
    load(
        &entry.read(),
        &LoadOptions {
            extension: entry.extension(),
            ..LoadOptions::default()
        },
    )
}

/// Manifest name of a format.
fn manifest_name(format: Format) -> &'static str {
    match format {
        Format::Turtle => "turtle",
        Format::NTriples => "ntriples",
        Format::RdfXml => "rdfxml",
        Format::Manchester => "manchester",
        Format::Functional => "functional",
        Format::OwlXml => "owlxml",
        Format::Obo => "obo",
    }
}

fn kind_counts(parsed: &ParsedOntology) -> BTreeMap<ComponentKind, usize> {
    let mut counts = BTreeMap::new();
    for comp in &parsed.components {
        *counts.entry(comp.kind()).or_insert(0) += 1;
    }
    counts
}

fn kind_name(kind: ComponentKind) -> String {
    let debug = format!("{kind:?}");
    debug
        .strip_prefix("ComponentKind::")
        .unwrap_or(&debug)
        .to_owned()
}

fn describe_unmapped(unmapped: &Unmapped) -> String {
    if unmapped.is_empty() {
        return "none".to_owned();
    }
    let Unmapped {
        simple,
        bnode,
        bnode_seq,
        class_expression,
        object_property_expression,
        data_range,
        atom,
        annotation,
    } = unmapped;
    [
        ("simple", simple),
        ("bnode", bnode),
        ("bnode_seq", bnode_seq),
        ("class_expression", class_expression),
        ("object_property_expression", object_property_expression),
        ("data_range", data_range),
        ("atom", atom),
        ("annotation", annotation),
    ]
    .iter()
    .filter(|(_, n)| **n > 0)
    .map(|(name, n)| format!("{name} {n}"))
    .collect::<Vec<_>>()
    .join(", ")
}

#[test]
fn small_corpus_component_counts() {
    let entries = testkit::ontologies(Group::Small);
    testkit::require_present(&entries);
    let mut out = String::new();
    for entry in &entries {
        let _ = writeln!(out, "{}", entry.path);
        match load_entry(entry) {
            Ok(parsed) => {
                let prefixes = match &parsed.prefixes {
                    Some(p) => p.len().to_string(),
                    None => "n/a".to_owned(),
                };
                let _ = writeln!(
                    out,
                    "  format {}, {} components, prefixes {}, unmapped {}",
                    manifest_name(parsed.format),
                    parsed.components.len(),
                    prefixes,
                    describe_unmapped(&parsed.unmapped)
                );
                for (kind, n) in kind_counts(&parsed) {
                    let _ = writeln!(out, "    {:<40} {n:>6}", kind_name(kind));
                }
            }
            Err(err) => {
                // Keep the snapshot independent of line endings in quoted source lines.
                let message = err.to_string().replace('\r', "");
                let _ = writeln!(out, "  error: {}", message.replace('\n', "\n         "));
            }
        }
    }
    insta::assert_snapshot!(out);
}

#[test]
fn ok_files_load() {
    let entries: Vec<Entry> = testkit::ontologies(Group::Small)
        .into_iter()
        .filter(|e| e.expect == Expect::Ok && !e.is_copy())
        .collect();
    testkit::require_present(&entries);
    let mut failures = Vec::new();
    for entry in &entries {
        let gap = KNOWN_HORNED_GAPS
            .iter()
            .find(|(path, _)| *path == entry.path)
            .map(|(_, repro)| *repro);
        match (load_entry(entry), gap) {
            (Ok(parsed), None) => {
                if manifest_name(parsed.format) != entry.format {
                    failures.push(format!(
                        "{entry}: detected {:?}, manifest says {}",
                        parsed.format, entry.format
                    ));
                }
            }
            (Err(err), None) => failures.push(format!("{entry}: {err}")),
            (Ok(_), Some(repro)) => failures.push(format!(
                "{entry}: loads now ({repro} fixed upstream?); remove it from KNOWN_HORNED_GAPS"
            )),
            (Err(_), Some(_)) => {}
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn parse_error_files_fail_structured() {
    let entries: Vec<Entry> = testkit::ontologies(Group::Small)
        .into_iter()
        .filter(|e| e.expect == Expect::ParseError)
        .collect();
    assert!(!entries.is_empty());
    for entry in &entries {
        match load_entry(entry) {
            Err(LoadError::Parse { format, .. }) => {
                assert_eq!(manifest_name(format), entry.format, "{entry}");
            }
            other => panic!("{entry}: expected LoadError::Parse, got {other:?}"),
        }
    }
}

const OFN: &str = "Prefix(:=<http://example.org/bom#>)
Ontology(<http://example.org/bom>
Declaration(Class(:A))
)
";

const OMN: &str = "Prefix: : <http://example.org/bom#>
Ontology: <http://example.org/bom>
Class: :A
";

const TTL: &str = "@prefix : <http://example.org/bom#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://example.org/bom> a owl:Ontology .
:A a owl:Class .
";

#[test]
fn bom_is_stripped() {
    for (format, text) in [
        (Format::Functional, OFN),
        (Format::Manchester, OMN),
        (Format::Turtle, TTL),
    ] {
        let plain = load(text.as_bytes(), &LoadOptions::default())
            .unwrap_or_else(|e| panic!("{format:?} without BOM: {e}"));
        let with_bom = load(
            format!("\u{feff}{text}").as_bytes(),
            &LoadOptions::default(),
        )
        .unwrap_or_else(|e| panic!("{format:?} with BOM: {e}"));
        assert_eq!(plain.format, format);
        assert_eq!(with_bom.format, format);
        let mut a = plain.components;
        let mut b = with_bom.components;
        a.sort();
        b.sort();
        assert_eq!(a, b, "{format:?}");
    }
}

#[test]
fn error_offset_refers_to_original_bytes() {
    let broken = "Prefix(:=<http://example.org/x#>)\nOntology(<http://example.org/x>\nDeclaration(Class(:A)\n";
    let offset = |text: &str| match load(text.as_bytes(), &LoadOptions::default()) {
        Err(LoadError::Parse { offset, .. }) => offset,
        other => panic!("expected LoadError::Parse, got {other:?}"),
    };
    let plain = offset(broken);
    let with_bom = offset(&format!("\u{feff}{broken}"));
    assert!(plain.is_some());
    assert_eq!(with_bom, plain.map(|o| o + 3));
}

#[test]
fn explicit_format_wins() {
    // Detection would say Turtle; the caller insists on Manchester, so the Manchester reader fails.
    let result = load(
        TTL.as_bytes(),
        &LoadOptions {
            format: Some(Format::Manchester),
            ..LoadOptions::default()
        },
    );
    assert!(
        matches!(
            result,
            Err(LoadError::Parse {
                format: Format::Manchester,
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
fn unknown_format() {
    let result = load(b"lorem ipsum dolor\n", &LoadOptions::default());
    assert!(
        matches!(result, Err(LoadError::UnknownFormat)),
        "{result:?}"
    );
}

#[test]
fn obo_loads() {
    let obo = "format-version: 1.4
ontology: test

[Term]
id: TEST:0000001
name: parent

[Term]
id: TEST:0000002
name: child
is_a: TEST:0000001
";
    let parsed = load(obo.as_bytes(), &LoadOptions::default()).expect("OBO loads");
    assert_eq!(parsed.format, Format::Obo);
    let counts = kind_counts(&parsed);
    assert_eq!(
        counts.get(&ComponentKind::DeclareClass),
        Some(&2),
        "{counts:?}"
    );
    assert_eq!(
        counts.get(&ComponentKind::SubClassOf),
        Some(&1),
        "{counts:?}"
    );
}

#[test]
fn import_context_completes_rdf_mapping() {
    let mfg = testkit::entry("acme-mfg/ontologies/mfg.ttl");
    let bfo = testkit::entry("acme-mfg/imports/bfo-2020.owl");
    testkit::require_present(&[mfg.clone(), bfo.clone()]);

    let alone = load_entry(&mfg).expect("mfg.ttl loads");
    assert!(alone.unmapped.simple > 0, "{:?}", alone.unmapped);

    let bfo = load_entry(&bfo).expect("bfo-2020.owl loads");
    let with_imports = load(
        &mfg.read(),
        &LoadOptions {
            extension: mfg.extension(),
            imports: &[&bfo],
            ..LoadOptions::default()
        },
    )
    .expect("mfg.ttl loads with its import");
    // Everything maps, the annotated ontology annotations too (horned-owl#330, fixed in our variant).
    assert_eq!(with_imports.unmapped, Unmapped::default());
    assert!(with_imports.components.len() > alone.components.len());

    // `mfg-de.ttl` uses `skos:altLabel`, declared only in the imported `mfg.ttl`: it maps with the import closure
    // (horned-owl#332, fixed in our variant).
    let de = testkit::entry("acme-mfg/ontologies/mfg-de.ttl");
    let de = load(
        &de.read(),
        &LoadOptions {
            extension: de.extension(),
            imports: &[&with_imports, &bfo],
            ..LoadOptions::default()
        },
    )
    .expect("mfg-de.ttl loads with its imports");
    assert_eq!(de.unmapped, Unmapped::default());
}

#[test]
#[ignore = "needs `just fetch-all` (GO, about 400 MB); nightly run"]
fn large_corpus_loads() {
    let entries = testkit::ontologies(Group::Large);
    testkit::require_present(&entries);
    for entry in &entries {
        let start = std::time::Instant::now();
        let parsed = load_entry(entry).unwrap_or_else(|e| panic!("{entry}: {e}"));
        println!(
            "{entry}: {} components in {:?}, unmapped {}",
            parsed.components.len(),
            start.elapsed(),
            describe_unmapped(&parsed.unmapped)
        );
    }
}

/// Reading RDF/XML and Turtle in pieces (a source text is a rope) gives what reading the bytes gives:
/// the same components, the same error and offset, whatever the pieces; a byte order mark is skipped.
#[test]
fn reading_pieces_equals_reading_bytes() {
    let mut texts: Vec<(Format, Vec<u8>)> = [
        "axiom-annotations",
        "blank-node-lists",
        "bom-crlf",
        "broken",
    ]
    .iter()
    .map(|name| {
        let entry = testkit::entry(&format!("edge-cases/rdf/{name}.rdf"));
        testkit::require_present(std::slice::from_ref(&entry));
        (Format::RdfXml, entry.read())
    })
    .collect();
    texts.push((Format::Turtle, TTL.as_bytes().to_vec()));
    texts.push((Format::Turtle, format!("\u{feff}{TTL}").into_bytes()));
    for (format, bytes) in texts {
        let options = LoadOptions {
            format: Some(format),
            ..LoadOptions::default()
        };
        let whole = load(&bytes, &options);
        for size in [1, 2, 3, 7, 64, bytes.len()] {
            let pieces = load_pieces(format, bytes.chunks(size), &[], FileState::of(&bytes));
            match (&whole, pieces) {
                (Ok(whole), Ok(pieces)) => {
                    let mut a = whole.components.clone();
                    let mut b = pieces.components;
                    a.sort();
                    b.sort();
                    assert_eq!(a, b, "{format:?}, pieces of {size}");
                    assert_eq!(whole.file, pieces.file);
                }
                (Err(whole), Err(pieces)) => {
                    assert_eq!(whole.to_string(), pieces.to_string(), "pieces of {size}");
                }
                (whole, pieces) => {
                    panic!("{format:?}, pieces of {size}: {whole:?} against {pieces:?}")
                }
            }
        }
    }
}

/// Loading from triples hands Horned-OWL the strings of the interner the triples were built with, without copies:
/// the IRIs of the components are the interner's.
#[test]
fn load_shares_iris_with_horned() {
    use std::sync::Arc;

    use model::rdf::{Interner, Literal, Term, Triple};

    let mut interner = Interner::for_loading();
    let class = interner.intern("http://e/o#A");
    let mut triple = |subject: &Arc<str>, predicate: &str, object: Term| Triple {
        subject: Term::Iri(Arc::clone(subject)),
        predicate: interner.intern(predicate),
        object,
    };
    let rdf_type = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
    let owl_class = Term::Iri(Arc::from("http://www.w3.org/2002/07/owl#Class"));
    let triples = vec![
        triple(&class, rdf_type, owl_class),
        triple(
            &class,
            "http://www.w3.org/2000/01/rdf-schema#label",
            Term::literal(Literal::with_language("a", "en")),
        ),
    ];
    let mut horned = model::HornedTriples::default();
    for triple in triples {
        horned.push(&mut interner, triple);
    }
    let parsed = model::load_triples(
        Format::RdfXml,
        vec![(interner, horned)],
        &[],
        FileState::of(b""),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(parsed.components.len(), 2, "{:?}", parsed.components);
    let declared = parsed.components.iter().find_map(|c| match &c.component {
        model::Component::DeclareClass(d) => Some(d.0.0.underlying()),
        _ => None,
    });
    let declared = declared.unwrap_or_else(|| panic!("no declaration"));
    assert!(Arc::ptr_eq(&declared, &class));
}
