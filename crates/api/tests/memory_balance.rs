//! The memory balance of loading go-base per format: live heap bytes and working set after each stage and their
//! peaks so far, once for the parts the syntax crate builds and once through the core. Ignored: needs
//! `just go-formats` (go-base in RDF/XML and the closure: `just fetch-all`) and a release build. Run with nextest:
//! each test runs in its own process, so its peaks are its own.
//!
//! Release: `cargo nextest run --workspace --release -E 'binary(memory_balance)' --run-ignored only --no-capture`.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use api::{Core, OpenOptions};
use camino::Utf8PathBuf;
use model::AxiomKey;
use syntax::SyntaxLanguage;

/// The allocator of the binaries, counted.
#[global_allocator]
static GLOBAL: cap::Cap<mimalloc::MiMalloc> = cap::Cap::new(mimalloc::MiMalloc, usize::MAX);

const MB: f64 = 1024.0 * 1024.0;

/// Prints one row per stage: live heap bytes, their change since the last row and their peak so far; the same for
/// the working set of the process, whose peak a thread samples every 20 ms (a lower bound: a shorter spike can be
/// missed). The difference of the two is mostly what tree-sitter
/// allocates with `malloc`, past the counted allocator, and what the allocator holds without use.
struct Meter {
    heap: usize,
    process: usize,
    peak: Arc<AtomicUsize>,
    done: Arc<AtomicBool>,
    start: Instant,
}

/// The working set of the process.
fn process_bytes() -> usize {
    memory_stats::memory_stats()
        .unwrap_or_else(|| panic!("the working set of the process is not known"))
        .physical_mem
}

impl Meter {
    fn new(title: &str) -> Meter {
        println!(
            "
{title}
stage | heap MB | delta | heap peak | process MB | delta | process peak | s"
        );
        let peak = Arc::new(AtomicUsize::new(process_bytes()));
        let done = Arc::new(AtomicBool::new(false));
        let (sampled, stop) = (Arc::clone(&peak), Arc::clone(&done));
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                sampled.fetch_max(process_bytes(), Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        Meter {
            heap: GLOBAL.allocated(),
            process: process_bytes(),
            peak,
            done,
            start: Instant::now(),
        }
    }

    fn row(&mut self, stage: &str) {
        let heap = GLOBAL.allocated();
        let process = process_bytes();
        let peak = self.peak.fetch_max(process, Ordering::Relaxed).max(process);
        println!(
            "{stage} | {:.0} | {:+.0} | {:.0} | {:.0} | {:+.0} | {:.0} | {:.1}",
            heap as f64 / MB,
            (heap as f64 - self.heap as f64) / MB,
            GLOBAL.max_allocated() as f64 / MB,
            process as f64 / MB,
            (process as f64 - self.process as f64) / MB,
            peak as f64 / MB,
            self.start.elapsed().as_secs_f64()
        );
        self.heap = heap;
        self.process = process;
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
    }
}

fn go_file(name: &str) -> Utf8PathBuf {
    let file = Utf8PathBuf::from_path_buf(testkit::corpus_dir().join(name))
        .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display()));
    assert!(
        file.exists(),
        "{file} is missing: run `just fetch-all` and `just go-formats`"
    );
    file
}

/// The parts the syntax crate builds while loading `name` in `language` and mapping its source text, one stage after
/// the other: the text alone, the whole syntax tree, the components read, the span map alone and the source text;
/// each row names what changed.
fn syntax_parts(name: &str, language: SyntaxLanguage) {
    let file = go_file(name);
    let mut meter = Meter::new(&format!("{name}: syntax parts"));
    let string = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file}: {e}"));
    meter.row("file as String");
    let text = syntax::Text::new(&string);
    meter.row("Text (rope)");
    drop(text);
    meter.row("Text dropped");
    let tree = syntax::parse(language, string.clone()).unwrap_or_else(|e| panic!("{e}"));
    meter.row("whole syntax tree with its text");
    let blocks = tree.blocks();
    meter.row(&format!("blocks ({})", blocks.len()));
    drop(blocks);
    let (parsed, pending) = if language == SyntaxLanguage::Functional {
        drop(tree);
        meter.row("tree dropped");
        let read = syntax::read_functional_pending(&string);
        meter.row("read block by block (components, reads, text)");
        read
    } else {
        let read = syntax::read_tree_pending(tree, &[]).unwrap_or_else(|e| panic!("{e}"));
        meter.row("read (components, reads, rejected)");
        read
    };
    drop(string);
    meter.row(&format!(
        "String dropped; {} components",
        parsed.components.len()
    ));
    let keys: HashMap<usize, u64> = parsed
        .components
        .iter()
        .zip(0..)
        .map(|(comp, i)| (Arc::as_ptr(comp).addr(), i))
        .collect();
    meter.row("key map of the measurement");
    let tree =
        syntax::parse(language, pending.text().to_string()).unwrap_or_else(|e| panic!("{e}"));
    meter.row("second tree, for the span map alone");
    let map = syntax::map_spans(&tree, &parsed.components);
    meter.row("span map alone");
    drop(map);
    drop(tree);
    meter.row("span map and second tree dropped");
    let source = pending
        .into_source_text(
            &parsed.components,
            |comp| {
                keys.get(&std::ptr::from_ref(comp).addr())
                    .map(|&k| AxiomKey::from_raw(k))
            },
            &|| false,
        )
        .unwrap_or_else(|| panic!("{name} does not map"));
    meter.row(&format!("source text ({} mapped)", source.mapped()));
    drop(keys);
    meter.row("key map dropped");
    drop(source);
    meter.row("source text dropped");
    drop(parsed);
    meter.row("components dropped");
}

/// The stages whose memory is printed when they start and end (see [`print_stages`]).
const STAGES: &[&str] = &[
    "syntax_parse",
    "load_triples",
    "map_source",
    "web_probes",
    "residual_triples",
    "language_check",
    "analysis",
];

/// Prints, when one of [`STAGES`] starts and ends: the live heap, its peak so far (a peak that rose during a stage
/// is that stage's) and the working set.
fn print_stages() {
    // One global subscriber per process, also when several tests run in one.
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    let start = Instant::now();
    INSTALLED.call_once(|| {
        print_stages_from(start);
    });
}

fn print_stages_from(start: Instant) {
    testkit::stages::record_with(move |name, moment| {
        if STAGES.contains(&name) {
            println!(
                "  {name} {moment:?} | heap {:.0} MB | heap peak {:.0} MB | process {:.0} MB | {:.1} s",
                GLOBAL.allocated() as f64 / MB,
                GLOBAL.max_allocated() as f64 / MB,
                process_bytes() as f64 / MB,
                start.elapsed().as_secs_f64()
            );
        }
    });
}

/// `name` (a file or folder below the corpus) through the core: usable, source texts mapped, the project checked as
/// the problems view does, closed.
fn through_core(name: &str) {
    print_stages();
    let path = go_file(name);
    let cache = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let options = OpenOptions {
        offline: true,
        cache: Some(
            Utf8PathBuf::from_path_buf(cache.path().to_owned())
                .unwrap_or_else(|p| panic!("not UTF-8: {}", p.display())),
        ),
        ..OpenOptions::default()
    };
    let mut meter = Meter::new(&format!("{name}: through the core"));
    let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
    meter.row("core");
    let info = core
        .open_project(&path, &options)
        .unwrap_or_else(|e| panic!("{path}: {e}"));
    meter.row(&format!("usable ({} documents)", info.documents.len()));
    core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
    meter.row("source texts mapped");
    let problems = core.check().unwrap_or_else(|e| panic!("{e}"));
    meter.row(&format!(
        "checked ({} problems)",
        problems.diagnostics.len()
    ));
    let mut rules: HashMap<&str, usize> = HashMap::new();
    for d in &problems.diagnostics {
        *rules.entry(d.rule).or_default() += 1;
    }
    let mut rules: Vec<_> = rules.into_iter().collect();
    rules.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    println!("problems by rule: {rules:?}");
    let json = |v: &serde_json::Value| v.to_string().len();
    let (mut fixes, mut texts, mut places, mut ids) = (0, 0, 0, 0);
    for d in &problems.diagnostics {
        fixes += json(&serde_json::to_value(&d.fixes).unwrap_or_else(|e| panic!("{e}")));
        texts +=
            json(&serde_json::to_value((&d.message, &d.detail)).unwrap_or_else(|e| panic!("{e}")));
        places += json(
            &serde_json::to_value((&d.locations, &d.related)).unwrap_or_else(|e| panic!("{e}")),
        );
        ids += d.id.len();
    }
    println!(
        "problems as JSON: fixes {:.0} MB, message and detail {:.0} MB, places {:.0} MB, ids {:.0} MB",
        fixes as f64 / MB,
        texts as f64 / MB,
        places as f64 / MB,
        ids as f64 / MB
    );
    // The problem list in memory per field: a clone of the field of every problem, its allocations counted.
    let held = |name: &str, clone: &dyn Fn() -> Box<dyn std::any::Any>| {
        let before = GLOBAL.allocated();
        let copy = clone();
        let bytes = GLOBAL.allocated().saturating_sub(before);
        drop(copy);
        println!("  problems {name}: {:.1} MB", bytes as f64 / MB);
    };
    let all = &problems.diagnostics;
    held("whole list", &|| Box::new(all.clone()));
    held("ids", &|| {
        Box::new(all.iter().map(|d| d.id.clone()).collect::<Vec<_>>())
    });
    held("locations", &|| {
        Box::new(all.iter().map(|d| d.locations.clone()).collect::<Vec<_>>())
    });
    held("related", &|| {
        Box::new(all.iter().map(|d| d.related.clone()).collect::<Vec<_>>())
    });
    held("message", &|| {
        Box::new(all.iter().map(|d| d.message.clone()).collect::<Vec<_>>())
    });
    held("detail", &|| {
        Box::new(all.iter().map(|d| d.detail.clone()).collect::<Vec<_>>())
    });
    held("fixes", &|| {
        Box::new(all.iter().map(|d| d.fixes.clone()).collect::<Vec<_>>())
    });
    drop(rules);
    drop(problems);
    meter.row("problems dropped");
    // What the app holds: the problems of the Problems window, without their fixes.
    let summary = core
        .problem_summary(&api::ProblemFilter::default())
        .unwrap_or_else(|e| panic!("{e}"));
    meter.row(&format!(
        "problems window ({} groups)",
        summary.groups.len()
    ));
    // Without the first check's early problems: what a check costs once the project is checked.
    let again = core.check().unwrap_or_else(|e| panic!("{e}"));
    meter.row("checked again");
    drop(again);
    meter.row("problems dropped again");
    let mut parts: Vec<(&str, usize)> = Vec::new();
    core.analysis_parts(&mut |name, clone| {
        let before = GLOBAL.allocated();
        let held = clone();
        parts.push((name, GLOBAL.allocated().saturating_sub(before)));
        drop(held);
    })
    .unwrap_or_else(|e| panic!("{e}"));
    parts.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
    for (name, bytes) in parts {
        println!("  analysis {name}: {:.1} MB", bytes as f64 / MB);
    }
    core.close_project(&api::CloseOptions::default())
        .unwrap_or_else(|e| panic!("{e}"));
    meter.row("closed");
    // What a task of the project still finishes is gone a moment later.
    std::thread::sleep(Duration::from_secs(2));
    meter.row("closed, 2 s later");
    drop(core);
    meter.row("core dropped");
}

#[test]
#[ignore = "needs `just go-formats` and a release build"]
fn balance_rdf_xml_parts() {
    syntax_parts("fetched/go/go-base.owl", SyntaxLanguage::RdfXml);
}

#[test]
#[ignore = "needs `just go-formats` and a release build"]
fn balance_turtle_parts() {
    syntax_parts("fetched/go-ofn/go-base.ttl", SyntaxLanguage::Turtle);
}

#[test]
#[ignore = "needs `just go-formats` and a release build"]
fn balance_functional_parts() {
    syntax_parts("fetched/go-ofn/go-base.ofn", SyntaxLanguage::Functional);
}

#[test]
#[ignore = "needs `just go-formats` and a release build"]
fn balance_manchester_parts() {
    syntax_parts("fetched/go-ofn/go-base.omn", SyntaxLanguage::Manchester);
}

#[test]
#[ignore = "needs `just go-formats` and a release build"]
fn balance_rdf_xml_core() {
    through_core("fetched/go/go-base.owl");
}

#[test]
#[ignore = "needs `just go-formats` and a release build"]
fn balance_turtle_core() {
    through_core("fetched/go-ofn/go-base.ttl");
}

#[test]
#[ignore = "needs `just go-formats` and a release build"]
fn balance_functional_core() {
    through_core("fetched/go-ofn/go-base.ofn");
}

#[test]
#[ignore = "needs `just go-formats` and a release build"]
fn balance_manchester_core() {
    through_core("fetched/go-ofn/go-base.omn");
}

#[test]
#[ignore = "needs the GO closure (`just fetch-all`) and a release build"]
fn balance_go_closure_core() {
    let entries: Vec<_> = testkit::ontologies(testkit::Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && !e.path.contains("2026-06-19"))
        .collect();
    testkit::require_present(&entries);
    through_core("go");
}
