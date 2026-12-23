//! The data of the data view benchmark: two editable Turtle files, the first importing the second, with a
//! class whose view has about 10 000 rows: annotations with long and Markdown literals in several languages,
//! `SubClassOf` restrictions of different lengths, `EquivalentTo`, `DisjointWith`, usages and some axiom
//! annotations. Written by the binary `data-view-bench-data` (`just data-view-bench`), never committed.

use std::fmt::Write as _;

/// The namespace of the data.
pub const NAMESPACE: &str = "http://example.org/pt2#";

/// The class with the large view.
pub const ENTITY: &str = "http://example.org/pt2#Big";

/// The ontology IRI of the first file.
pub const ONTOLOGY_A: &str = "http://example.org/pt2/a";

/// The ontology IRI of the second file.
pub const ONTOLOGY_B: &str = "http://example.org/pt2/b";

/// How many rows of each kind the view of [`ENTITY`] gets, over both files.
#[derive(Clone, Copy, Debug)]
pub struct Sizes {
    /// Annotation assertions.
    pub annotations: usize,
    /// `SubClassOf` axioms.
    pub sub_class_of: usize,
    /// `EquivalentClasses` axioms.
    pub equivalent: usize,
    /// `DisjointClasses` axioms.
    pub disjoint: usize,
    /// Usages: other classes that are subclasses of it.
    pub usages: usize,
    /// `SubClassOf` axioms with a named superclass and an axiom annotation, beside those of `sub_class_of`.
    pub annotated: usize,
}

impl Default for Sizes {
    /// About 10 000 rows.
    fn default() -> Sizes {
        Sizes {
            annotations: 2500,
            sub_class_of: 5100,
            equivalent: 300,
            disjoint: 500,
            usages: 1600,
            annotated: 100,
        }
    }
}

impl Sizes {
    /// `factor` times the rows of every kind; the benchmarks write a Turtle file of about 10 MB with factor 8.
    /// At most 9: the `SubClassOf` axioms use each pair of property and filler once.
    pub fn scaled(factor: usize) -> Sizes {
        let one = Sizes::default();
        Sizes {
            annotations: one.annotations * factor,
            sub_class_of: one.sub_class_of * factor,
            equivalent: one.equivalent * factor,
            disjoint: one.disjoint * factor,
            usages: one.usages * factor,
            annotated: one.annotated * factor,
        }
    }

    /// The rows of the view: these and the two declarations.
    pub fn rows(&self) -> usize {
        self.annotations
            + self.sub_class_of
            + self.annotated
            + self.equivalent
            + self.disjoint
            + self.usages
            + 2
    }
}

const PROPERTIES: usize = 50;
const FILLERS: usize = 1000;
const LANGUAGES: [&str; 5] = ["en", "de", "fr", "es", "it"];
const WORDS: [&str; 16] = [
    "spindle",
    "controller",
    "sensor",
    "temperature",
    "maintenance",
    "permit",
    "machine",
    "assembly",
    "torque",
    "vibration",
    "calibration",
    "operator",
    "process",
    "quality",
    "material",
    "safety",
];

const HEADER: &str = "@prefix : <http://example.org/pt2#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix skos: <http://www.w3.org/2004/02/skos/core#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
";

/// A sentence of `words` words, starting at `seed`.
fn sentence(seed: usize, words: usize) -> String {
    (0..words)
        .map(|i| WORDS[(seed * 7 + i * 3) % WORDS.len()])
        .collect::<Vec<_>>()
        .join(" ")
}

/// The texts of the two files: `(a, b)`. The first holds about nine tenths of the rows.
pub fn files(sizes: Sizes) -> (String, String) {
    let mut a = String::from(HEADER);
    let mut b = String::from(HEADER);
    let _ = writeln!(
        a,
        "\n<{ONTOLOGY_A}> rdf:type owl:Ontology ;\n    owl:imports <{ONTOLOGY_B}> .\n"
    );
    let _ = writeln!(b, "\n<{ONTOLOGY_B}> rdf:type owl:Ontology .\n");
    // The vocabulary in both files: Horned-OWL reads triples with properties it does not know as nothing.
    for file in [&mut a, &mut b] {
        for property in ["skos:definition", "skos:altLabel"] {
            let _ = writeln!(file, "{property} rdf:type owl:AnnotationProperty .");
        }
        for i in 0..PROPERTIES {
            let _ = writeln!(file, ":p{i} rdf:type owl:ObjectProperty .");
        }
        for i in 0..FILLERS {
            let _ = writeln!(file, ":C{i} rdf:type owl:Class .");
        }
        let _ = writeln!(file, "\n:Big rdf:type owl:Class .\n");
    }
    let share = |n: usize| (n * 9 / 10, n - n * 9 / 10);

    let (in_a, in_b) = share(sizes.annotations);
    for (file, count, offset) in [(&mut a, in_a, 0), (&mut b, in_b, in_a)] {
        for i in offset..offset + count {
            let lang = LANGUAGES[i % LANGUAGES.len()];
            let (property, value) = match i % 4 {
                0 => ("rdfs:label", format!("big {} {i}", sentence(i, 2))),
                1 => (
                    "rdfs:comment",
                    format!(
                        "A **{}** with *{}* and `code {i}`; see :C{}. {}",
                        sentence(i, 2),
                        sentence(i + 1, 3),
                        i % FILLERS,
                        sentence(i + 2, 24 + i % 40)
                    ),
                ),
                2 => (
                    "skos:definition",
                    format!(
                        "{} {i}\\n- {}\\n- {}",
                        sentence(i, 12),
                        sentence(i + 3, 5),
                        sentence(i + 5, 7)
                    ),
                ),
                _ => ("skos:altLabel", format!("{} {i}", sentence(i, 1 + i % 4))),
            };
            let _ = writeln!(file, ":Big {property} \"{value}\"@{lang} .");
        }
        let _ = writeln!(file);
    }

    let (in_a, in_b) = share(sizes.sub_class_of);
    for (file, count, offset) in [(&mut a, in_a, 0), (&mut b, in_b, in_a)] {
        for i in offset..offset + count {
            // Every pair of property and filler once: equal axioms would be one.
            let p = (i / FILLERS) % PROPERTIES;
            let c = i % FILLERS;
            let restriction = match i % 5 {
                0 => format!(
                    "[ rdf:type owl:Restriction ; owl:onProperty :p{p} ; owl:someValuesFrom :C{c} ]"
                ),
                1 => format!(
                    "[ rdf:type owl:Restriction ; owl:onProperty :p{p} ; owl:allValuesFrom :C{c} ]"
                ),
                2 => format!(
                    "[ rdf:type owl:Restriction ; owl:onProperty :p{p} ; owl:someValuesFrom [ rdf:type owl:Class ; \
                     owl:intersectionOf ( :C{c} :C{} [ rdf:type owl:Restriction ; owl:onProperty :p{} ; \
                     owl:someValuesFrom :C{} ] ) ] ]",
                    (c + 1) % FILLERS,
                    (p + 1) % PROPERTIES,
                    (c + 2) % FILLERS
                ),
                3 => format!(
                    "[ rdf:type owl:Restriction ; owl:onProperty :p{p} ; owl:minQualifiedCardinality \
                     \"{}\"^^xsd:nonNegativeInteger ; owl:onClass :C{c} ]",
                    1 + i % 4
                ),
                _ => format!(
                    "[ rdf:type owl:Class ; owl:unionOf ( :C{c} :C{} [ rdf:type owl:Restriction ;                      owl:onProperty :p{p} ; owl:hasSelf true ] ) ]",
                    (c + 3) % FILLERS
                ),
            };
            let _ = writeln!(file, ":Big rdfs:subClassOf {restriction} .");
        }
        let _ = writeln!(file);
    }
    // Axiom annotations on named superclasses (a reified blank node per axiom).
    for i in 0..sizes.annotated {
        let _ = writeln!(
            a,
            ":Big rdfs:subClassOf :C{i} .\n[ rdf:type owl:Axiom ; owl:annotatedSource :Big ; owl:annotatedProperty \
             rdfs:subClassOf ; owl:annotatedTarget :C{i} ; rdfs:comment \"why {}\"@en ] .",
            sentence(i, 4)
        );
    }

    for i in 0..sizes.equivalent {
        let _ = writeln!(
            a,
            ":E{i} rdf:type owl:Class .\n:Big owl:equivalentClass :E{i} ."
        );
    }
    for i in 0..sizes.disjoint {
        let _ = writeln!(
            a,
            ":D{i} rdf:type owl:Class .\n:Big owl:disjointWith :D{i} ."
        );
    }
    for i in 0..sizes.usages {
        let _ = writeln!(a, ":U{i} rdf:type owl:Class ;\n    rdfs:subClassOf :Big .");
    }
    (a, b)
}

/// The catalog that maps the second file's ontology IRI to it.
pub fn catalog() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n    \
         <uri name=\"{ONTOLOGY_B}\" uri=\"b.ttl\"/>\n</catalog>\n"
    )
}

#[test]
fn annotated_superclasses_add_rows_to_the_reported_total() {
    let sizes = Sizes::default();
    let plain = Sizes {
        annotated: 0,
        ..sizes
    };
    let (a, b) = files(sizes);
    let (plain_a, plain_b) = files(plain);
    assert_eq!(b, plain_b);
    let named = |text: &str| text.matches(":Big rdfs:subClassOf :C").count();
    let added = named(&a) - named(&plain_a);
    assert_eq!(added, sizes.annotated);
    assert_eq!(sizes.rows(), plain.rows() + added, "reported view size");
}
