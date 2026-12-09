//! Commands on the writer thread (writer limit 100 ms): adding a class declaration
//! (`command/add`), replacing the superclass of an existing `SubClassOf` axiom (`command/replace`), removing that
//! axiom (`command/remove`) and undoing the replacement (`command/undo`), each on the intact document (the other
//! direction is not measured); where there is one, the same for an annotated axiom, whose reification moves
//! (`command/replace-annotated`, `command/undo-annotated`). A snapshot of the loaded state is held throughout. Documents with source
//! text write their text in the same commit; documents without it check whether they are dirty.
//!
//! Inputs: `pizza.ttl`, `pizza.omn`, `bfo-core.ttl` and generated Turtle of 1.2 MB with source text; go-base with
//! and without source text after `just fetch-all`. Run with `just bench` or `cargo bench -p commands --bench
//! command`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use camino::Utf8PathBuf;
use commands::{Command, Transaction, Writer};
use criterion::{BenchmarkGroup, BenchmarkId, Criterion, criterion_group, criterion_main};
use horned_owl::model::{Build, ClassExpression, Component, DeclareClass};
use model::{AxiomId, Comp, DocId, Editable, Iri, LoadOptions};
use syntax::SyntaxLanguage;
use testkit::bench::{generated_turtle, must, tune};

/// As in the binaries (`app`, `cli`), which set this allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// A loaded writer, its document and the size of the text.
struct Loaded {
    name: String,
    writer: Writer,
    doc: DocId,
    bytes: usize,
}

fn with_source(name: &str, language: SyntaxLanguage, text: String) -> Loaded {
    let bytes = text.len();
    let (parsed, source) = must(syntax::read_tolerant(language, text, &[]), name);
    let mut writer = Writer::new();
    let doc = writer.add_document_with_source(
        Utf8PathBuf::from(name),
        Editable::default(),
        parsed,
        source,
    );
    Loaded {
        name: name.to_owned(),
        writer,
        doc,
        bytes,
    }
}

fn without_source(name: &str, bytes: &[u8]) -> Loaded {
    let parsed = must(syntax::load(bytes, &LoadOptions::default()), name);
    let mut writer = Writer::new();
    let doc = writer.add_document(Utf8PathBuf::from(name), Editable::default(), parsed);
    Loaded {
        name: format!("{name} without source"),
        writer,
        doc,
        bytes: bytes.len(),
    }
}

fn read_text(path: &str) -> Option<String> {
    let entry = testkit::entry(path);
    testkit::present(std::slice::from_ref(&entry))
        .then(|| must(String::from_utf8(entry.read()), path))
}

fn named(ce: &ClassExpression<model::ArcStr>) -> Option<&Iri> {
    match ce {
        ClassExpression::Class(class) => Some(&class.0),
        _ => None,
    }
}

/// A `SubClassOf` axiom between named classes, with annotations or without, and the same with another declared
/// superclass. Chosen by value, not by key: keys follow the order in which loading returns the components, which
/// differs from run to run.
fn replacement(writer: &Writer, doc: DocId, annotated: bool) -> Option<(AxiomId, Arc<Comp>)> {
    let snapshot = writer.snapshot();
    let Some(document) = snapshot.document(doc) else {
        panic!("no document");
    };
    let store = document.store();
    let mut declared: Vec<Iri> = store
        .iter()
        .filter_map(|(_, c)| match &c.component {
            Component::DeclareClass(d) => Some(d.0.0.clone()),
            _ => None,
        })
        .collect();
    declared.sort();
    declared.truncate(1000);
    let mut candidates: Vec<_> = store
        .iter()
        .filter(|(_, c)| c.ann.is_empty() != annotated)
        .filter(|(_, c)| match &c.component {
            Component::SubClassOf(axiom) => {
                named(&axiom.sub).is_some() && named(&axiom.sup).is_some()
            }
            _ => false,
        })
        .collect();
    candidates.sort_by_key(|&(_, comp)| comp);
    for (key, comp) in candidates.iter().skip(candidates.len() / 2) {
        let Component::SubClassOf(axiom) = &comp.component else {
            continue;
        };
        let (Some(sub), Some(sup)) = (named(&axiom.sub), named(&axiom.sup)) else {
            continue;
        };
        for new in declared.iter().filter(|iri| *iri != sub && *iri != sup) {
            let replaced = model::manchester::replace_iri(comp, sup, new);
            if store.find(&replaced).is_none() {
                return Some((AxiomId { doc, key: *key }, Arc::new(replaced)));
            }
        }
    }
    None
}

fn apply(writer: &mut Writer, label: &str, commands: Vec<Command>) {
    let tx = Transaction {
        label: label.to_owned(),
        commands,
        expected: writer.revision(),
    };
    if let Err(rejection) = writer.apply(tx) {
        panic!("{label}: {rejection}");
    }
}

fn undo(writer: &mut Writer) {
    match writer.undo() {
        Ok(Some(_)) => {}
        Ok(None) => panic!("nothing to undo"),
        Err(rejection) => panic!("undo: {rejection}"),
    }
}

/// Measures `commands` applied to the intact document, each undone afterwards (not measured); with `undo_only`,
/// the undo is measured instead.
fn bench(
    group: &mut BenchmarkGroup<'_, criterion::measurement::WallTime>,
    loaded: &mut Loaded,
    what: &str,
    commands: impl Fn() -> Vec<Command>,
    undo_only: bool,
) {
    group.bench_function(BenchmarkId::new(what, &loaded.name), |b| {
        b.iter_custom(|iters| {
            let mut total = Duration::ZERO;
            for _ in 0..iters {
                let start = Instant::now();
                apply(&mut loaded.writer, what, commands());
                let applied = start.elapsed();
                let start = Instant::now();
                undo(&mut loaded.writer);
                total += if undo_only { start.elapsed() } else { applied };
            }
            total
        });
    });
}

fn commanding(c: &mut Criterion) {
    let mut documents = Vec::new();
    for (path, language) in [
        ("pizza/pizza.ttl", SyntaxLanguage::Turtle),
        ("pizza/pizza.omn", SyntaxLanguage::Manchester),
        ("fetched/bfo/bfo-core.ttl", SyntaxLanguage::Turtle),
    ] {
        if let Some(text) = read_text(path) {
            documents.push((testkit::bench::file_name(path).to_owned(), language, text));
        }
    }
    if let Some((name, text)) = generated_turtle().into_iter().next() {
        documents.push((name.to_owned(), SyntaxLanguage::Turtle, text));
    }
    let go = read_text("fetched/go/go-base.owl");

    let mut group = c.benchmark_group("command");
    let fresh: Arc<Comp> = Arc::new(
        Component::DeclareClass(DeclareClass(
            Build::new_arc().class("http://example.org/noesis/bench#Fresh"),
        ))
        .into(),
    );
    let mut run = |loaded: &mut Loaded| {
        // Readers keep an old revision alive.
        let held = loaded.writer.snapshot();
        let doc = loaded.doc;
        let Some((id, replaced)) = replacement(&loaded.writer, doc, false) else {
            panic!("no SubClassOf axiom between named classes");
        };
        // An annotated axiom moves its reification, producing distant edits.
        let annotated = replacement(&loaded.writer, doc, true);
        tune(&mut group, loaded.bytes);
        let add = || {
            vec![Command::AddComponent {
                doc,
                component: Arc::clone(&fresh),
            }]
        };
        let replace = || {
            vec![Command::ReplaceComponent {
                id,
                component: Arc::clone(&replaced),
            }]
        };
        bench(&mut group, loaded, "add", add, false);
        bench(&mut group, loaded, "replace", replace, false);
        bench(
            &mut group,
            loaded,
            "remove",
            || vec![Command::RemoveComponent { id }],
            false,
        );
        bench(&mut group, loaded, "undo", replace, true);
        if let Some((id, replaced)) = annotated {
            let replace = || {
                vec![Command::ReplaceComponent {
                    id,
                    component: Arc::clone(&replaced),
                }]
            };
            bench(&mut group, loaded, "replace-annotated", replace, false);
            bench(&mut group, loaded, "undo-annotated", replace, true);
        }
        drop(held);
    };
    for (name, language, text) in documents {
        run(&mut with_source(&name, language, text));
    }
    if let Some(text) = go {
        run(&mut without_source("go-base.owl", text.as_bytes()));
        run(&mut with_source(
            "go-base.owl",
            SyntaxLanguage::RdfXml,
            text,
        ));
    }
    group.finish();
}

criterion_group!(benches, commanding);
criterion_main!(benches);
