//! The generated large project: one ontology with about 20 000 axioms whose closure has about 50 000. The
//! project folder holds `main.ttl` and a catalog; the catalog maps its three imports to `../imports/lib<n>.ttl`
//! outside the project, with about 10 000 axioms each. Every class contributes five components: its declaration,
//! a label, a comment, a named superclass and an existential restriction, which in `main.ttl` points into the
//! imports. Written into a folder by [`write`], never committed.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The components of the project's ontology, about.
pub const MAIN_COMPONENTS: usize = 20_000;

/// The components of the closure, about.
pub const CLOSURE_COMPONENTS: usize = 50_000;

/// The imported ontologies.
pub const IMPORTS: usize = 3;

/// The ontology IRI of the project's ontology.
pub const MAIN: &str = "http://example.org/nfr01/main";

const PROPERTIES: usize = 20;
const COMPONENTS_PER_CLASS: usize = 5;
const WORDS: [&str; 12] = [
    "machine", "process", "sensor", "material", "operator", "quality", "assembly", "permit",
    "torque", "safety", "station", "batch",
];

const HEADER: &str = "@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
";

/// The ontology IRI of import `n`.
pub fn import_iri(n: usize) -> String {
    format!("http://example.org/nfr01/lib{n}")
}

fn words(seed: usize, count: usize) -> String {
    (0..count)
        .map(|i| WORDS[(seed * 5 + i * 7) % WORDS.len()])
        .collect::<Vec<_>>()
        .join(" ")
}

/// One ontology in Turtle: `classes` classes in namespace `prefix:`, whose restrictions point to the classes of
/// `targets` (prefix and class count).
fn ontology(
    iri: &str,
    prefix: &str,
    imports: &[String],
    classes: usize,
    targets: &[(String, usize)],
) -> String {
    let mut out = String::from(HEADER);
    let _ = writeln!(out, "@prefix {prefix}: <{iri}#> .");
    for (n, (target, _)) in targets.iter().enumerate() {
        if target != prefix {
            let _ = writeln!(out, "@prefix {target}: <{}#> .", import_iri(n));
        }
    }
    let _ = write!(out, "\n<{iri}> rdf:type owl:Ontology");
    for import in imports {
        let _ = write!(out, " ;\n    owl:imports <{import}>");
    }
    out.push_str(" .\n\n");
    for p in 0..PROPERTIES {
        let _ = writeln!(
            out,
            "{prefix}:p{p} rdf:type owl:ObjectProperty ;\n    rdfs:label \"has {}\"@en .\n",
            words(p, 1)
        );
    }
    for i in 0..classes {
        let parent = if i == 0 {
            "owl:Thing".to_owned()
        } else {
            format!("{prefix}:C{}", (i - 1) / 4)
        };
        let (target, count) = &targets[i % targets.len()];
        let _ = writeln!(
            out,
            "{prefix}:C{i} rdf:type owl:Class ;\n    \
             rdfs:label \"{} {i}\"@en ;\n    \
             rdfs:comment \"A {} that {} the {}.\"@en ;\n    \
             rdfs:subClassOf {parent} ,\n        \
             [ rdf:type owl:Restriction ; owl:onProperty {prefix}:p{} ; owl:someValuesFrom {target}:C{} ] .\n",
            words(i, 2),
            words(i + 1, 2),
            words(i + 2, 1),
            words(i + 3, 3),
            i % PROPERTIES,
            (i * 7) % count,
        );
    }
    out
}

/// Classes such that an ontology with them has about `components` components (the properties take two each).
fn classes_for(components: usize) -> usize {
    (components - 2 * PROPERTIES) / COMPONENTS_PER_CLASS
}

/// The files of the project, as paths relative to the target folder with their texts.
pub fn files() -> Vec<(String, String)> {
    let lib_classes = classes_for((CLOSURE_COMPONENTS - MAIN_COMPONENTS) / IMPORTS);
    let mut out = Vec::new();
    let mut catalog = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <catalog prefer=\"public\" xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n",
    );
    let imports: Vec<String> = (0..IMPORTS).map(import_iri).collect();
    let targets: Vec<(String, usize)> = (0..IMPORTS)
        .map(|n| (format!("lib{n}"), lib_classes))
        .collect();
    for (n, iri) in imports.iter().enumerate() {
        let prefix = format!("lib{n}");
        let own = [(prefix.clone(), lib_classes)];
        out.push((
            format!("imports/lib{n}.ttl"),
            ontology(iri, &prefix, &[], lib_classes, &own),
        ));
        let _ = writeln!(
            catalog,
            "    <uri name=\"{iri}\" uri=\"../imports/lib{n}.ttl\"/>"
        );
    }
    catalog.push_str("</catalog>\n");
    out.push((
        "project/main.ttl".to_owned(),
        ontology(
            MAIN,
            "main",
            &imports,
            classes_for(MAIN_COMPONENTS),
            &targets,
        ),
    ));
    out.push(("project/catalog-v001.xml".to_owned(), catalog));
    out
}

/// Writes the files into `dir` and returns the project folder (`dir/project`).
pub fn write(dir: &Path) -> io::Result<PathBuf> {
    for (path, text) in files() {
        let file = dir.join(path);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(file, text)?;
    }
    Ok(dir.join("project"))
}
