//! Syntax trees: parsing a whole text (`reparse/parse`), one typed character with incremental reparse
//! (`reparse/edit`, `SyntaxTree::edit`; a block in at most 20 ms) and mapping the components to their spans
//! (`reparse/map_spans`, done by the loading task). Inputs: `pizza.ttl`, `pizza.omn`, generated Turtle of 1.2 and
//! 10 MB, and go-base (RDF/XML) after `just fetch-all`. Run with `just bench` or
//! `cargo bench -p syntax --bench reparse`.

use std::sync::Arc;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use model::{Comp, LoadOptions};
use syntax::{SyntaxLanguage, SyntaxTree, map_spans, parse};
use testkit::bench::{
    file_name, generated_turtle, must, offset_in_word, time_each, time_with, tune,
};

/// As in the binaries (`app`, `cli`), which set this allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// An input: name, language, extension for Horned-OWL and text.
struct Input {
    name: String,
    language: SyntaxLanguage,
    extension: &'static str,
    text: String,
}

fn inputs() -> Vec<Input> {
    let mut inputs = Vec::new();
    for (path, language, extension) in [
        ("pizza/pizza.ttl", SyntaxLanguage::Turtle, "ttl"),
        ("pizza/pizza.omn", SyntaxLanguage::Manchester, "omn"),
    ] {
        let entry = testkit::entry(path);
        inputs.push(Input {
            name: file_name(path).to_owned(),
            language,
            extension,
            text: must(String::from_utf8(entry.read()), path),
        });
    }
    for (name, text) in generated_turtle() {
        inputs.push(Input {
            name: name.to_owned(),
            language: SyntaxLanguage::Turtle,
            extension: "ttl",
            text,
        });
    }
    let go = testkit::entry("fetched/go/go-base.owl");
    if testkit::present(std::slice::from_ref(&go)) {
        inputs.push(Input {
            name: "go-base.owl".to_owned(),
            language: SyntaxLanguage::RdfXml,
            extension: "owl",
            text: must(String::from_utf8(go.read()), &go),
        });
    }
    inputs
}

fn reparsing(c: &mut Criterion) {
    let mut group = c.benchmark_group("reparse");
    for input in inputs() {
        let name = input.name.as_str();
        tune(&mut group, input.text.len());
        group.bench_function(BenchmarkId::new("parse", name), |b| {
            b.iter_custom(|iters| {
                time_with(
                    iters,
                    || input.text.clone(),
                    |text| must(parse(input.language, text), name),
                )
            });
        });

        let mut tree: SyntaxTree = must(parse(input.language, input.text.as_str()), name);
        let middle = input.text.len() / 2;
        let Some(at) = offset_in_word(&input.text, middle, input.text.len()) else {
            panic!("{name}: no word after the middle");
        };
        group.bench_function(BenchmarkId::new("edit", name), |b| {
            b.iter_custom(|iters| {
                let mut total = std::time::Duration::ZERO;
                for _ in 0..iters {
                    let start = std::time::Instant::now();
                    must(tree.edit(at..at, "x"), name);
                    total += start.elapsed();
                    // Back to the original text, not measured.
                    must(tree.edit(at..at + 1, ""), name);
                }
                total
            });
        });

        let options = LoadOptions {
            extension: Some(input.extension),
            ..LoadOptions::default()
        };
        let components: Vec<Arc<Comp>> =
            must(model::load(input.text.as_bytes(), &options), name).components;
        group.bench_function(BenchmarkId::new("map_spans", name), |b| {
            b.iter_custom(|iters| time_each(iters, || map_spans(&tree, &components)));
        });
    }
    group.finish();
}

criterion_group!(benches, reparsing);
criterion_main!(benches);
