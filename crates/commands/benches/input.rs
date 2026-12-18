//! Typing in the source text (300 ms until the editor shows it; planning a block in at most 20 ms): a letter
//! typed into a word of a statement or frame, at an editor position, planned on the latest snapshot
//! (`input/plan`, `commands::plan_input_planned`) and planned and applied by the writer with what planning found
//! out, as the app does it (`input/keystroke`), each on the intact text (undone afterwards, not measured). The
//! keystrokes go to sixteen places spread over the document.
//!
//! Inputs: `pizza.ttl`, `pizza.omn`, `mfg.ttl` and generated Turtle of 1.2 MB (the file of the data view
//! benchmark), also with CRLF, whose editor positions differ from the text's. Run with
//! `just bench` or `cargo bench -p commands --bench input`.

use std::time::{Duration, Instant};

use camino::Utf8PathBuf;
use commands::{Coalesce, PlannedInput, Writer, plan_input_planned};
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use model::{DocId, Editable};
use syntax::{BlockKind, SyntaxLanguage};
use testkit::bench::{file_name, generated_turtle, must, offset_in_word, tune};

/// As in the binaries (`app`, `cli`), which set this allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// How many places get keystrokes, spread over the blocks of the document.
const PLACES: usize = 16;

/// Editor positions inside words of statements or frames (not prefix lines or the Manchester header, which read the
/// whole document again).
fn places(writer: &Writer, doc: DocId) -> Vec<usize> {
    let sources = writer.sources();
    let Some(source) = sources.get(doc) else {
        panic!("no source text");
    };
    let blocks: Vec<_> = source
        .blocks()
        .iter()
        .filter(|b| {
            !matches!(
                b.kind,
                BlockKind::Directive | BlockKind::Prefix | BlockKind::Header
            )
        })
        .collect();
    let text = source.text().to_string();
    let mut out = Vec::new();
    for n in 0..PLACES {
        let block = blocks[n * blocks.len() / PLACES];
        if let Some(at) = offset_in_word(&text, block.range.start, block.range.end) {
            out.push(source.text().to_editor(at));
        }
    }
    assert!(!out.is_empty(), "no place to type");
    out
}

fn plan(writer: &Writer, doc: DocId, at: usize) -> PlannedInput {
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let edits = sources
        .get(doc)
        .and_then(|source| source.text().editor_edits([(at, at, "x")]));
    let Some(edits) = edits else {
        panic!("no place to type at {at}");
    };
    must(
        plan_input_planned(&snapshot, &sources, doc, edits, &[], "Typing"),
        "plan",
    )
}

fn typing(c: &mut Criterion) {
    let mut inputs = Vec::new();
    for (path, language) in [
        ("pizza/pizza.ttl", SyntaxLanguage::Turtle),
        ("pizza/pizza.omn", SyntaxLanguage::Manchester),
        ("acme-mfg/ontologies/mfg.ttl", SyntaxLanguage::Turtle),
    ] {
        let entry = testkit::entry(path);
        inputs.push((
            file_name(path).to_owned(),
            language,
            must(String::from_utf8(entry.read()), path),
        ));
    }
    if let Some((name, text)) = generated_turtle().into_iter().next() {
        let crlf = text.replace('\n', "\r\n");
        inputs.push((name.to_owned(), SyntaxLanguage::Turtle, text));
        inputs.push((format!("{name} CRLF"), SyntaxLanguage::Turtle, crlf));
    }

    let mut group = c.benchmark_group("input");
    for (name, language, text) in inputs {
        tune(&mut group, text.len());
        let (parsed, source) = must(syntax::read_tolerant(language, text, &[]), &name);
        let mut writer = Writer::new();
        let doc = writer.add_document_with_source(
            Utf8PathBuf::from(name.as_str()),
            Editable::default(),
            parsed,
            source,
        );
        let places = places(&writer, doc);
        let mut next = 0;
        group.bench_function(BenchmarkId::new("plan", &name), |b| {
            b.iter_custom(|iters| {
                let mut total = Duration::ZERO;
                for _ in 0..iters {
                    let at = places[next % places.len()];
                    next += 1;
                    let start = Instant::now();
                    let tx = plan(&writer, doc, at);
                    total += start.elapsed();
                    drop(tx);
                }
                total
            });
        });
        group.bench_function(BenchmarkId::new("keystroke", &name), |b| {
            b.iter_custom(|iters| {
                let mut total = Duration::ZERO;
                for _ in 0..iters {
                    let at = places[next % places.len()];
                    next += 1;
                    let start = Instant::now();
                    let planned = plan(&writer, doc, at);
                    let coalesce = Coalesce {
                        key: format!("keystroke {next}"),
                        at: Instant::now(),
                    };
                    if let Err(rejection) = writer.apply_planned(planned, coalesce) {
                        panic!("{name}: {rejection}");
                    }
                    total += start.elapsed();
                    // Back to the intact text, not measured.
                    if let Err(rejection) = writer.undo() {
                        panic!("{name}: {rejection}");
                    }
                }
                total
            });
        });
    }
    group.finish();
}

criterion_group!(benches, typing);
criterion_main!(benches);
