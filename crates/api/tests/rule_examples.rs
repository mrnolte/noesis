//! The examples of the rules as files of a project: what is shown as reported is, for that alone, and what is shown as
//! corrected no longer is.

mod common;

use std::collections::BTreeMap;
use std::fs;

use api::{OpenOptions, Project, UserSettings, rules};
use camino::Utf8Path;
use common::folder;

/// What an example is reported for besides, as it leaves out what is not its point: the license of the header, the
/// labels, comments, axioms, domains and inverses of its entities. The rules about these have examples of their own.
const LEFT_OUT: &[&str] = &[
    rules::META_NO_LICENSE,
    rules::ANNOTATION_MISSING_LABEL,
    rules::ANNOTATION_MISSING_COMMENT,
    rules::MODELING_UNCONNECTED,
    rules::MODELING_MISSING_DISJOINTNESS,
    rules::MODELING_MISSING_DOMAIN_RANGE,
    rules::MODELING_MISSING_INVERSE,
];

/// What `rule` cannot be reported without.
fn comes_with(rule: &str) -> &'static [&'static str] {
    match rule {
        // The terms of an import that does not resolve are declared nowhere.
        rules::IMPORT_UNRESOLVED => &[rules::OWL_UNDECLARED_ENTITY],
        rules::PREFIX_FROM_UNRESOLVED_IMPORT => {
            &[rules::IMPORT_UNRESOLVED, rules::OWL_UNDECLARED_ENTITY]
        }
        // Two files for one IRI: both have it, or one is mapped by another than its own.
        rules::PROJECT_CATALOG_DUPLICATE | rules::PROJECT_CATALOG_CONFLICT => {
            &[rules::PROJECT_DUPLICATE_ONTOLOGY_IRI]
        }
        _ => &[],
    }
}

/// What the correction of `rule` is reported for more often than the example, of what [`LEFT_OUT`] names, and how much more often.
fn new_once_corrected(rule: &str) -> &'static [(&'static str, usize)] {
    match rule {
        // A symmetric property is its own inverse; one that is not has none here.
        rules::MODELING_WRONG_SYMMETRIC => &[(rules::MODELING_MISSING_INVERSE, 1)],
        // Both classes are read only now.
        rules::SYNTAX_PARSE_ERROR => &[
            (rules::ANNOTATION_MISSING_COMMENT, 1),
            (rules::MODELING_MISSING_DISJOINTNESS, 1),
            (rules::MODELING_UNCONNECTED, 1),
        ],
        // The local copy is an ontology of the project now.
        rules::CATALOG_NO_LOCAL_COPY => &[
            (rules::ANNOTATION_MISSING_COMMENT, 1),
            (rules::ANNOTATION_MISSING_LABEL, 1),
            (rules::META_NO_LICENSE, 1),
        ],
        // One class becomes two, and nothing says whether they are disjoint.
        rules::MODELING_MERGED_CONCEPTS => &[
            (rules::ANNOTATION_MISSING_COMMENT, 1),
            (rules::ANNOTATION_MISSING_LABEL, 1),
            (rules::MODELING_MISSING_DISJOINTNESS, 1),
            (rules::MODELING_UNCONNECTED, 1),
        ],
        // The inverse is a further property.
        rules::MODELING_MISSING_INVERSE => &[
            (rules::ANNOTATION_MISSING_COMMENT, 1),
            (rules::ANNOTATION_MISSING_LABEL, 1),
            (rules::MODELING_MISSING_DOMAIN_RANGE, 1),
        ],
        // The cardinality moves to a further property, a simple one.
        rules::OWL_PROFILE_VIOLATION => &[
            (rules::ANNOTATION_MISSING_COMMENT, 1),
            (rules::ANNOTATION_MISSING_LABEL, 1),
            (rules::MODELING_MISSING_DOMAIN_RANGE, 1),
            (rules::MODELING_MISSING_INVERSE, 1),
        ],
        // Two classes become one, which no axiom connects any more.
        rules::MODELING_SYNONYM_CLASSES => &[(rules::MODELING_UNCONNECTED, 1)],
        // Only an ontology with an IRI is asked for its license.
        rules::PROJECT_MISSING_ONTOLOGY_IRI => &[(rules::META_NO_LICENSE, 1)],
        _ => &[],
    }
}

/// The rest of the Turtle file `file` of the example of `rule`.
fn rest_of(rule: &str, file: &str) -> &'static str {
    match (rule, file) {
        (rules::SYNTAX_PARSE_ERROR, _) => ":Machine a owl:Class .",
        (rules::SYNTAX_DUPLICATE_STATEMENT, _) => ":Machine a owl:Class .\n:Mill a owl:Class .",
        (rules::IMPORT_UNRESOLVED, _) => {
            ":Size a owl:Class ; rdfs:subClassOf <https://example.org/units#Length> ."
        }
        (rules::PREFIX_DUPLICATE_NAMESPACE, _) => {
            ":Machine a owl:Class ; rdfs:seeAlso schema:Product ."
        }
        (rules::PREFIX_FROM_UNRESOLVED_IMPORT, _) => {
            ":Machine a owl:Class ; rdfs:subClassOf qa:Checked ."
        }
        (rules::CATALOG_NO_LOCAL_COPY, "machines.ttl") => {
            ":Shift a owl:Class ; rdfs:subClassOf <http://www.w3.org/2006/time#Interval> ."
        }
        (rules::PROJECT_IMPORT_CYCLE, "machines.ttl") => {
            "<https://example.org/machines#Mill> a owl:Class ; rdfs:subClassOf <https://example.org/tools#Tool> ."
        }
        (rules::PROJECT_IMPORT_CYCLE, "tools.ttl") => {
            "<https://example.org/tools#Tool> a owl:Class ; rdfs:seeAlso <https://example.org/machines#Mill> ."
        }
        (rules::PROJECT_PROFILE_EXCEEDED, _) => {
            ":Machine a owl:Class .\n:Mill a owl:Class .\n:Lathe a owl:Class ."
        }
        (rules::PROJECT_DUPLICATE_ANNOTATION, "machines.ttl") => {
            "<https://example.org/factory> a owl:Ontology ; owl:imports <https://example.org/base> .\n:Mill a owl:Class ."
        }
        (rules::PROJECT_DUPLICATE_ANNOTATION, "base.ttl") => {
            "<https://example.org/base> a owl:Ontology .\n:Machine a owl:Class ."
        }
        (rules::MODELING_UNCONNECTED, _) => ":Device a owl:Class .",
        (rules::MODELING_MISSING_DOMAIN_RANGE, _) => ":Machine a owl:Class .\n:Tool a owl:Class .",
        _ => "",
    }
}

/// What the web and the copy of the project have of the import of the example without a local copy.
const TIME: &str = "<http://www.w3.org/2006/time> a owl:Ontology .\n<http://www.w3.org/2006/time#Interval> a owl:Class .";

/// The files of the project beside those of the example of `rule`; once `corrected`, without what it is rid of.
fn beside(rule: &str, corrected: bool) -> &'static [(&'static str, &'static str)] {
    const LENGTH: &str = "<https://example.org/units> a owl:Ontology .\n<https://example.org/units#Length> a owl:Class .";
    match rule {
        rules::IMPORT_UNRESOLVED => &[("units.ttl", LENGTH)],
        rules::IMPORT_UNUSED => &[(
            "prov-o.ttl",
            "<http://www.w3.org/ns/prov-o> a owl:Ontology .",
        )],
        rules::PREFIX_FROM_UNRESOLVED_IMPORT => &[(
            "quality.ttl",
            "<https://example.org/quality> a owl:Ontology .\n<https://example.org/quality#Checked> a owl:Class .",
        )],
        rules::LABEL_MISSING_LANGUAGE => &[(
            ".noesis/settings.toml",
            "[project]\nlanguages = [\"en\", \"de\"]\n",
        )],
        rules::PROJECT_PROFILE_EXCEEDED => &[(
            ".noesis/settings.toml",
            "[[language.target]]\nfile = \"machines.ttl\"\nontology = \"EL\"\n",
        )],
        rules::PROJECT_TARGET_UNUSABLE => &[("machines.ttl", "")],
        rules::CATALOG_TARGET_MISSING => &[("vendor/units.ttl", LENGTH)],
        rules::CATALOG_REWRITE_TARGET_MISSING => &[("vendor/obo/readme.txt", "")],
        rules::CATALOG_NO_LOCAL_COPY if corrected => &[("imports/time.ttl", TIME)],
        rules::CATALOG_SHADOWED => &[("imports/units.ttl", LENGTH)],
        rules::PROJECT_CATALOG_DUPLICATE if !corrected => {
            &[("units.ttl", LENGTH), ("units-old.ttl", LENGTH)]
        }
        rules::PROJECT_CATALOG_CONFLICT if !corrected => {
            &[("units.ttl", LENGTH), ("old/units.ttl", LENGTH)]
        }
        rules::PROJECT_CATALOG_REPEATED
        | rules::PROJECT_CATALOG_DUPLICATE
        | rules::PROJECT_CATALOG_CONFLICT => &[("units.ttl", LENGTH)],
        rules::PROJECT_CATALOG_IRI_MISMATCH => &[(
            "units.ttl",
            "<https://example.org/measures> a owl:Ontology .",
        )],
        rules::MODELING_NAMESPACE_HIJACKING => &[(
            "foaf.ttl",
            "<http://xmlns.com/foaf/0.1/> a owl:Ontology .\n<http://xmlns.com/foaf/0.1/Agent> a owl:Class .",
        )],
        _ => &[],
    }
}

/// Whether the example of `rule` is of the settings of the project.
fn is_settings(rule: &str) -> bool {
    matches!(
        rule,
        rules::SETTINGS_INVALID | rules::SETTINGS_UNKNOWN | rules::PROJECT_TARGET_UNUSABLE
    )
}

const USUAL: &[(&str, &str)] = &[
    ("", "https://example.org/factory#"),
    ("dcterms", "http://purl.org/dc/terms/"),
    ("owl", "http://www.w3.org/2002/07/owl#"),
    ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
    ("skos", "http://www.w3.org/2004/02/skos/core#"),
    ("xsd", "http://www.w3.org/2001/XMLSchema#"),
];

/// `text` as a whole Turtle file: with the usual prefixes it uses, and a header if it has none.
fn turtle(text: &str) -> String {
    let header = if text.contains("owl:Ontology") {
        ""
    } else {
        "<https://example.org/factory> a owl:Ontology .\n"
    };
    let body = format!("{header}{text}\n");
    let uses = |name: &str| {
        let name = format!("{name}:");
        body.match_indices(&name).any(|(at, _)| {
            body[..at]
                .chars()
                .next_back()
                .is_none_or(|c| c.is_whitespace() || c == '^')
        })
    };
    let prefixes: String = USUAL
        .iter()
        .filter(|(name, _)| uses(name) && !body.contains(&format!("@prefix {name}:")))
        .map(|(name, iri)| format!("@prefix {name}: <{iri}> .\n"))
        .collect();
    prefixes + &body
}

/// The files of the example `text` of `rule`. Each paragraph is one, named in its first line if there are several.
fn files(rule: &str, text: &str) -> Vec<(String, String)> {
    text.split("\n\n")
        .map(|part| {
            let named = part
                .lines()
                .next()
                .and_then(|line| {
                    line.strip_prefix("# ")
                        .or_else(|| line.strip_prefix("<!-- "))
                })
                .and_then(|line| line.split([' ', ',', ';']).next())
                .filter(|word| word.ends_with(".ttl") || word.ends_with(".xml"));
            if is_settings(rule) {
                (".noesis/settings.toml".to_owned(), part.to_owned())
            } else if part.starts_with("<!--") || part.starts_with("<uri ") {
                let name = named.filter(|name| name.ends_with(".xml"));
                let text = format!(
                    "<?xml version=\"1.0\"?>\n<catalog xmlns=\"urn:oasis:names:tc:entity:xmlns:xml:catalog\">\n{part}\n</catalog>\n"
                );
                (name.unwrap_or("catalog-v001.xml").to_owned(), text)
            } else {
                let name = named.unwrap_or("machines.ttl");
                let text = turtle(&format!("{part}\n{}", rest_of(rule, name)));
                (name.to_owned(), text)
            }
        })
        .collect()
}

/// How many problems of which rules a project with the example `text` of `rule` has.
fn reported(rule: &str, text: &str, corrected: bool) -> BTreeMap<String, usize> {
    let dir = folder();
    let root = dir.path.join("project");
    let write = |path: &Utf8Path, bytes: &[u8]| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap_or(&root)).unwrap_or_else(|e| panic!("{e}"));
        fs::write(&path, bytes).unwrap_or_else(|e| panic!("{path}: {e}"));
    };
    // What the web answers is part of what these two are about.
    let on_web = matches!(
        rule,
        rules::MODELING_NOT_ON_WEB | rules::CATALOG_NO_LOCAL_COPY
    );
    let server = on_web.then(|| {
        let has_factory = rule != rules::MODELING_NOT_ON_WEB;
        testkit::http::Server::start(move |request| match request.path.as_str() {
            "/time" => {
                let here = format!("http://{}/time", request.headers["host"]);
                let text = turtle(TIME).replace("http://www.w3.org/2006/time", &here);
                testkit::http::Reply::ok("text/turtle", &text)
            }
            "/factory" if has_factory => testkit::http::Reply::ok("text/turtle", &turtle("")),
            _ => testkit::http::Reply::status(404),
        })
    });
    let placed = |text: &str| match &server {
        Some(server) => text
            .replace(
                "https://example.org/factory>",
                &format!("{}>", server.url("/factory")),
            )
            .replace("http://www.w3.org/2006/time", &server.url("/time")),
        None => text.to_owned(),
    };
    for (path, text) in beside(rule, corrected) {
        let text = if path.ends_with(".ttl") {
            placed(&turtle(text))
        } else {
            (*text).to_owned()
        };
        write(Utf8Path::new(path), text.as_bytes());
    }
    for (path, text) in files(rule, text) {
        write(Utf8Path::new(&path), placed(&text).as_bytes());
    }
    let options = OpenOptions {
        offline: !on_web,
        cache: Some(dir.path.join("cache")),
        ..OpenOptions::default()
    };
    let mut counts = BTreeMap::new();
    for problem in Project::open_with(&root, &options, &UserSettings::none())
        .unwrap_or_else(|e| panic!("{rule}: {e}"))
        .check()
    {
        *counts.entry(problem.rule.to_owned()).or_default() += 1;
    }
    counts
}

#[test]
fn every_example_is_reported_by_its_rule_and_its_correction_by_none() {
    let mut wrong = Vec::new();
    for group in api::rule_catalog() {
        for rule in group.rules {
            let Some(example) = &rule.example else {
                // A rejected change, a check that failed, and a file the system does not let read: no text shows them.
                let none = [
                    rules::PROJECT_LANGUAGE_CHECK_FAILED,
                    rules::PROJECT_UNREADABLE,
                ];
                assert!(
                    group.id == "commands" || none.contains(&rule.id.as_str()),
                    "{} has no example",
                    rule.id
                );
                continue;
            };
            // Whether its rule reports the text, what other rules do, and which of these are left out.
            let others = |text: &str, corrected: bool| {
                let mut all = reported(&rule.id, text, corrected);
                let its = all.remove(&rule.id).is_some();
                let (left_out, besides): (BTreeMap<_, _>, BTreeMap<_, _>) = all
                    .into_iter()
                    .partition(|(other, _)| LEFT_OUT.contains(&other.as_str()));
                (its, besides.into_keys().collect::<Vec<_>>(), left_out)
            };
            let (its, besides, before) = others(&example.found, false);
            if !its || besides != comes_with(&rule.id) {
                wrong.push(format!("{}: reported {its}, besides {besides:?}", rule.id));
            }
            match &example.corrected {
                Some(corrected) => {
                    let (its, besides, mut new) = others(corrected, true);
                    new.retain(|other, count| {
                        *count = count.saturating_sub(before.get(other).copied().unwrap_or(0));
                        *count > 0
                    });
                    let new: Vec<_> = new.iter().map(|(other, n)| (other.as_str(), *n)).collect();
                    if its || !besides.is_empty() || new != new_once_corrected(&rule.id) {
                        wrong.push(format!(
                            "{} corrected: reported {its}, besides {besides:?}, new {new:?}",
                            rule.id
                        ));
                    }
                }
                // The server is to send the ontology: nothing changes in the file.
                None if rule.id == rules::MODELING_NOT_ON_WEB => {}
                None => wrong.push(format!("{} has no correction", rule.id)),
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
