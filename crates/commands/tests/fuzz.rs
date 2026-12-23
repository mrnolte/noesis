//! Fuzz test of input in the source view: ten minutes without a deviation between text and model.
//!
//! Random edits on the Turtle and Manchester files of the corpus, each planned with `plan_input_planned` and applied
//! by the writer, mostly with what planning found out. After every input: the writer accepted
//! it, the model is what the text says, the spans, facts and fingerprint equal a fresh mapping, and components that
//! stayed keep their ids. At the end, undo goes back to the file byte for byte with the same ids, and redo comes
//! back. Every other seed cuts Turtle into small segments.
//!
//! `fuzz_text_input_part_1` to `_4` run a fixed sample of 24 seeds. The long run is `#[ignore]`d:
//! `cargo nextest run --release -p commands --test fuzz --run-ignored only`, with the time budget in seconds from
//! `NOESIS_FUZZ_SECS` (default 600), from the seed `NOESIS_FUZZ_FROM` (default 1000000; a run from where the last one
//! ended tries new cases). A failure prints its seed; `NOESIS_FUZZ_SEED=<seed>` runs just that one (in the
//! fixed sample in the part `seed % 4`).

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::{Duration, Instant};

use commands::{Coalesce, Writer};
use model::{AxiomKey, Comp, ComponentStore, DocId, Format};
use proptest::prelude::RngExt;
use proptest::test_runner::{RngAlgorithm, TestRng};
use syntax::TextEdit;
use testkit::Group;

mod common;

use common::input::*;

/// The Turtle and Manchester files of the small corpus group that are there; not the web imports under
/// `fetched/web/` (content of the web cache for `noesis check`, not files one edits), which also keeps the
/// fixed sample of `fuzz_text_input_part_1` to `_4` as it was.
fn files() -> Vec<(String, Format, String)> {
    testkit::ontologies(Group::Small)
        .into_iter()
        .filter(|entry| !entry.path.starts_with("fetched/web/"))
        .filter_map(|entry| {
            let format = match entry.extension()? {
                "ttl" => Format::Turtle,
                "omn" => Format::Manchester,
                _ => return None,
            };
            let bytes = std::fs::read(entry.file()).ok()?;
            let text = String::from_utf8(bytes).ok()?;
            Some((entry.path.clone(), format, text))
        })
        .collect()
}

#[test]
fn corpus_reads_tolerantly() {
    let files = files();
    assert!(files.len() >= 20, "{} files", files.len());
    for (path, format, text) in files {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, format, &text);
        assert_eq!(text_of(&writer, doc), text, "{path}");
        let outcome = catch_unwind(AssertUnwindSafe(|| assert_model_follows_text(&writer, doc)));
        if let Err(panic) = outcome {
            eprintln!("in {path}");
            resume_unwind(panic);
        }
    }
}

/// Insertions that change the structure: separators, brackets, quotes, keywords, names, non-ASCII. The seeds of the
/// tests below pick from it by place: its entries and their number stay.
const INSERTS: &[&str] = &[
    " ",
    "\n",
    "\r\n",
    ".",
    ";",
    ",",
    "(",
    ")",
    "[",
    "]",
    "\"",
    "<",
    ">",
    "#",
    ":",
    "a",
    "ä",
    "x",
    "Class: :X\n",
    "SubClassOf: ",
    " some ",
    " and ",
    " or ",
    "not ",
    ":x rdf:type owl:Class .\n",
    ":x a owl:Class ; rdfs:subClassOf :y .\n",
    "@prefix ex: <http://e/> .\n",
    "Prefix: ex: <http://e/>\n",
    "\"text\"@en",
    "inverse (:p)",
    "rdfs:label \"l\"",
    "Annotations: rdfs:comment \"c\"\n",
];

/// One random edit of `text`, inserting one of `inserts` when it inserts a token.
fn random_edit(rng: &mut TestRng, text: &str, inserts: &[&str]) -> TextEdit {
    let at = |rng: &mut TestRng| text.floor_char_boundary(rng.random_range(0..=text.len()));
    let lines = line_ranges(text);
    match rng.random_range(0..10) {
        // Insert a token.
        0..=2 => {
            let at = at(rng);
            let insert = inserts[rng.random_range(0..inserts.len())];
            TextEdit {
                range: at..at,
                text: insert.to_owned(),
            }
        }
        // Delete a few bytes.
        3 => {
            let start = at(rng);
            let end = text.floor_char_boundary(start + rng.random_range(1..12));
            TextEdit {
                range: start..end.max(start),
                text: String::new(),
            }
        }
        // Delete a line.
        4 => {
            let line = lines[rng.random_range(0..lines.len())].clone();
            TextEdit {
                range: line,
                text: String::new(),
            }
        }
        // Duplicate a line.
        5 => {
            let line = lines[rng.random_range(0..lines.len())].clone();
            TextEdit {
                range: line.end..line.end,
                text: text[line].to_owned(),
            }
        }
        // Copy a stretch of lines elsewhere.
        6 => {
            let first = rng.random_range(0..lines.len());
            let last = (first + rng.random_range(0..8)).min(lines.len() - 1);
            let copied = text[lines[first].start..lines[last].end].to_owned();
            let to = lines[rng.random_range(0..lines.len())].end;
            TextEdit {
                range: to..to,
                text: copied,
            }
        }
        // Replace a name by another name of the text: mostly valid text that means something else.
        _ => {
            let names = names(text);
            if names.len() < 2 {
                let at = at(rng);
                return TextEdit {
                    range: at..at,
                    text: " ".to_owned(),
                };
            }
            let target = names[rng.random_range(0..names.len())].clone();
            let other = names[rng.random_range(0..names.len())].clone();
            TextEdit {
                range: target,
                text: text[other].to_owned(),
            }
        }
    }
}

/// The byte ranges of the lines of `text`, each with its line break; at least one.
fn line_ranges(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            out.push(start..i + 1);
            start = i + 1;
        }
    }
    if start < text.len() || out.is_empty() {
        out.push(start..text.len());
    }
    out
}

/// The ranges of prefixed names (`:A`, `owl:Class`) in `text`.
fn names(text: &str) -> Vec<std::ops::Range<usize>> {
    let bytes = text.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let starts = i == 0 || bytes[i - 1].is_ascii_whitespace();
        if starts && (word(bytes[i]) || bytes[i] == b':') {
            let start = i;
            let mut colon = false;
            while i < bytes.len() && (word(bytes[i]) || bytes[i] == b':') {
                colon |= bytes[i] == b':';
                i += 1;
            }
            let end_ok = i == bytes.len() || bytes[i].is_ascii_whitespace();
            if colon && end_ok && i - start > 1 && bytes[i - 1] != b':' {
                out.push(start..i);
            }
        } else {
            i += 1;
        }
    }
    out
}

/// The components of `store` by key.
fn contents(store: &ComponentStore) -> Vec<(AxiomKey, Comp)> {
    store.iter().map(|(k, c)| (k, c.clone())).collect()
}

fn store_of(writer: &Writer, doc: DocId) -> ComponentStore {
    match writer.snapshot().document(doc) {
        Some(document) => document.store().clone(),
        None => panic!("no document"),
    }
}

/// The random numbers of `seed`.
fn random(seed: u64) -> TestRng {
    let mut bytes = [0u8; 32];
    bytes[..8].copy_from_slice(&seed.to_le_bytes());
    TestRng::from_seed(RngAlgorithm::ChaCha, &bytes)
}

/// One fuzz case: a file and a sequence of random inputs.
fn run_case(seed: u64, files: &[(String, Format, String)], steps: usize) {
    let mut rng = random(seed);
    let file = &files[rng.random_range(0..files.len())];
    run_inputs(seed, rng, file, steps);
}

/// The case of `seed` on the corpus file `path`, which it picked when it was found: played on that file whatever
/// others the corpus has now. The inputs follow from the text of the file and from the insertions, in their order.
fn replay(seed: u64, path: &str) {
    assert_eq!(INSERTS.len(), 32, "the seeds pick other insertions now");
    let files = files();
    let Some(file) = files.iter().find(|(file, ..)| file == path) else {
        panic!("{path} is not in the corpus here");
    };
    let mut rng = random(seed);
    // The file `run_case` picks comes first of the random numbers.
    let picked = rng.random_range(0..files.len());
    eprintln!("REPLAY {seed} {}", files[picked].0);
    run_inputs(seed, rng, file, STEPS);
}

/// A sequence of random inputs on a file, checked after each, then undone and redone.
fn run_inputs(
    seed: u64,
    mut rng: TestRng,
    (path, format, original): &(String, Format, String),
    steps: usize,
) {
    // Every other seed cuts Turtle into small segments, so that the inputs fall on and across segment
    // boundaries; the fresh mapping the checks compare with is cut the same way. Every other of those keeps no
    // segment tree but the one in use, so that the trees are parsed again whenever they are needed.
    if seed.is_multiple_of(2) {
        syntax::set_segmenting(rng.random_range(0..400), rng.random_range(1..4));
        syntax::set_tree_budget(if seed.is_multiple_of(4) {
            0
        } else {
            usize::MAX
        });
    } else {
        syntax::set_segmenting(32 * 1024, 4);
        syntax::set_tree_budget(usize::MAX);
    }
    let inserts: Vec<&str> = match format {
        Format::Functional => INSERTS.iter().chain(FUNCTIONAL_INSERTS).copied().collect(),
        _ => INSERTS.to_vec(),
    };
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, *format, original);
    let start = Instant::now();
    let mut log: Vec<TextEdit> = Vec::new();
    let mut undo_steps = 0;
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        for step in 0..steps {
            let before = store_of(&writer, doc);
            let text = text_of(&writer, doc);
            let edit = random_edit(&mut rng, &text, &inserts);
            log.push(edit.clone());
            // Mostly typing that merges into the step before, sometimes a new step.
            let coalesce = (rng.random_range(0..4) != 0).then(|| Coalesce {
                key: "fuzz".to_owned(),
                at: start + Duration::from_millis(step as u64 * 100),
            });
            if let Err(err) = try_input(&mut writer, doc, vec![edit], coalesce) {
                panic!("input not accepted: {err:?}");
            }
            assert_model_follows_text(&writer, doc);
            // Components that stayed keep their ids.
            let after = store_of(&writer, doc);
            let sources = writer.sources();
            let Some(source) = sources.get(doc) else {
                panic!("no source for {doc}");
            };
            for key in source.stale_keys() {
                let Some(previous) = before.get(key) else {
                    panic!("stale key {key:?} was not in the previous store");
                };
                assert_eq!(
                    after.get(key),
                    Some(previous),
                    "stale component {key:?} changed"
                );
            }
            for (key, comp) in before.iter() {
                if let Some(now) = after.find(comp) {
                    assert_eq!(now, key, "{comp:?} changed its id");
                }
            }
        }
        let final_text = text_of(&writer, doc);
        let final_store = contents(&store_of(&writer, doc));
        loop {
            match writer.undo() {
                Ok(Some(_)) => undo_steps += 1,
                Ok(None) => break,
                Err(err) => panic!("undo rejected: {err}"),
            }
        }
        assert_eq!(&text_of(&writer, doc), original, "undo to the file");
        assert_model_follows_text(&writer, doc);
        for _ in 0..undo_steps {
            if let Err(err) = writer.redo() {
                panic!("redo rejected: {err}");
            }
        }
        assert_eq!(text_of(&writer, doc), final_text, "redo to the end");
        assert_eq!(
            contents(&store_of(&writer, doc)),
            final_store,
            "redo keeps ids"
        );
    }));
    if let Err(panic) = outcome {
        eprintln!(
            "fuzz case failed: seed {seed}, file {path}, edits:\n{log:#?}\ntext:\n{}",
            text_of(&writer, doc)
        );
        resume_unwind(panic);
    }
}

/// Inputs per case; the same in the sample and the long run, so that a seed from either repeats.
const STEPS: usize = 16;

fn seed_from_env() -> Option<u64> {
    std::env::var("NOESIS_FUZZ_SEED").ok()?.parse().ok()
}

/// The fixed sample of seeds 0 to 23, part `part` of four: the seeds with that remainder modulo four (alternating,
/// so the slower seeds do not gather in one part). With `NOESIS_FUZZ_SEED` set, only that seed, in the part its
/// remainder names; the other parts run nothing.
fn fuzz_sample(part: u64) {
    let files = files();
    if let Some(seed) = seed_from_env() {
        if seed % 4 == part {
            run_case(seed, &files, STEPS);
        }
        return;
    }
    for seed in (0..24).filter(|seed| seed % 4 == part) {
        run_case(seed, &files, STEPS);
    }
}

// The sample in four tests, so the test runner spreads it over its threads.
#[test]
fn fuzz_text_input_part_1() {
    fuzz_sample(0);
}

#[test]
fn fuzz_text_input_part_2() {
    fuzz_sample(1);
}

#[test]
fn fuzz_text_input_part_3() {
    fuzz_sample(2);
}

#[test]
fn fuzz_text_input_part_4() {
    fuzz_sample(3);
}

/// The Functional Syntax files of the small corpus group: a sample of their own, so that the sample of the other
/// languages stays as it was.
fn functional_files() -> Vec<(String, Format, String)> {
    testkit::ontologies(Group::Small)
        .into_iter()
        .filter(|entry| entry.extension() == Some("ofn"))
        .filter_map(|entry| {
            let text = String::from_utf8(std::fs::read(entry.file()).ok()?).ok()?;
            Some((entry.path.clone(), Format::Functional, text))
        })
        .collect()
}

/// Insertions of Functional Syntax: parentheses, keywords, whole axioms.
const FUNCTIONAL_INSERTS: &[&str] = &[
    "Declaration(Class(:X))\n",
    "SubClassOf(:X :Y)\n",
    "ObjectSomeValuesFrom(:p :X)",
    "Prefix(ex:=<http://e/>)\n",
    "Annotation(rdfs:comment \"c\") ",
    "Import(<http://e/i>)\n",
];

#[test]
fn fuzz_text_input_functional() {
    let files = functional_files();
    assert!(files.len() >= 4, "{} files", files.len());
    for seed in 0..12 {
        run_case(seed, &files, STEPS);
    }
}

#[test]
#[ignore = "long run (default 10 min); see the module docs"]
fn fuzz_text_input_long() {
    let files = files();
    let budget = std::env::var("NOESIS_FUZZ_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(600);
    let start = Instant::now();
    let mut cases = 0u64;
    // Seeds above those of the sample.
    let first = std::env::var("NOESIS_FUZZ_FROM")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1_000_000u64);
    let mut seed = first;
    while start.elapsed() < Duration::from_secs(budget) {
        run_case(seed, &files, STEPS);
        seed += 1;
        cases += 1;
    }
    eprintln!(
        "{cases} fuzz cases (seeds {first} to {}) in {:?} without deviation",
        seed - 1,
        start.elapsed()
    );
}

/// After the inputs `pizza:hasTopping` is declared as
/// an object property and, later in the text, as a class. Horned-OWL 4.0.0 then read `owl:onProperty pizza:hasTopping`
/// only if another type triple of the property came along, which the planner's compact text lacked, so the model lost
/// the restrictions of the pizzas the text still states.
#[test]
fn fuzz_case_punned_property_and_class() {
    replay(1_000_878, "pizza/pizza.ttl");
}

/// A statement typed into the line of the
/// one before it starts at another column when an edit shortens that line, so its kept indent facts (the column of
/// its second property) were stale; only the blank line and the banner were taken anew.
#[test]
fn fuzz_case_indent_after_shortened_lead() {
    replay(1_003_969, "edge-cases/ttl/blank-node-lists.ttl");
}

/// One input copies a statement with blank nodes without label (`:Colour` in `blank-node-lists.ttl`) word for word:
/// original and copy each state their axioms, with blank nodes of their own.
#[test]
fn fuzz_case_copied_statement() {
    replay(1_000_112, "edge-cases/ttl/blank-node-lists.ttl");
}

#[test]
fn fuzz_case_split_language_tag() {
    replay(1_000_603, "?");
}

#[test]
fn fuzz_case_split_property_chain_name() {
    replay(1_004_508, "?");
}

#[test]
fn fuzz_case_pasting_a_second_manchester_header() {
    let original = include_str!("../../../corpus/edge-cases/omn/broken-frame.omn");
    let prologue_start = original.find("Prefix: :").unwrap();
    let prologue_end = original.find("\n\nObjectProperty:").unwrap() + 1;
    let prologue = &original[prologue_start..prologue_end];
    for (segment_bytes, boundary_search) in [(0, 1), (32 * 1024, 4)] {
        syntax::set_segmenting(segment_bytes, boundary_search);
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, Format::Manchester, original);
        let store = store_of(&writer, doc);
        let (key, header) = store
            .iter()
            .find(|(_, comp)| matches!(comp.component, model::Component::OntologyID(_)))
            .unwrap();
        type_over(
            &mut writer,
            doc,
            "Class: :Intact2\n    SubClassOf:\n",
            "Class: :Intact2\n",
        );
        let frame = "Class: :Unbalanced\n";
        let at = text_of(&writer, doc).find(frame).unwrap() + frame.len();
        let edit = TextEdit {
            range: at..at,
            text: prologue.to_owned(),
        };
        try_input(
            &mut writer,
            doc,
            vec![edit],
            Some(Coalesce {
                key: "typing".into(),
                at: Instant::now(),
            }),
        )
        .unwrap();
        assert_eq!(store_of(&writer, doc).get(key), Some(header));
        assert_model_follows_text(&writer, doc);
        let pasted = text_of(&writer, doc);
        input(
            &mut writer,
            doc,
            TextEdit {
                range: 0..0,
                text: "# Comment\n".to_owned(),
            },
        );
        assert_eq!(store_of(&writer, doc).get(key), Some(header));
        assert_model_follows_text(&writer, doc);
        writer.undo().unwrap().unwrap();
        assert_eq!(text_of(&writer, doc), pasted);
        writer.undo().unwrap().unwrap();
        assert!(!text_of(&writer, doc).contains(&format!("{frame}{prologue}")));
        writer.redo().unwrap().unwrap();
        assert_eq!(text_of(&writer, doc), pasted);
        assert_eq!(store_of(&writer, doc).get(key), Some(header));
        assert_model_follows_text(&writer, doc);
    }
}

/// A case the fuzz test found: after these inputs on `blank-node-lists.ttl` the model kept a general class
/// axiom that the text no longer states, in about two runs out of five. `:hasPart` is punned (object property and
/// class); the planner gave the declarations of the statements outside the group in the order of their keys,
/// which follows Horned-OWL's set and differs from load to load, and Horned-OWL's reading depends on that order
/// (repro 12). Each edit applies to the text left by the one before; the case is played 20 times.
#[test]
fn fuzz_case_blank_node_lists_prefix() {
    let entry = testkit::entry("edge-cases/ttl/blank-node-lists.ttl");
    testkit::require_present(std::slice::from_ref(&entry));
    let original = String::from_utf8(entry.read()).unwrap_or_else(|e| panic!("{e}"));
    let edits = [
        (974..983, "owl:Class"),
        (3794..3800, "owl:onProperty"),
        (986..992, "rdf:type"),
        (2859..2859, "@prefix ex: <http://e/> .\n"),
        (593..615, "owl:Class"),
        (932..941, ":Colour"),
    ];
    for run in 0..20 {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, Format::Turtle, &original);
        for (n, (range, text)) in edits.iter().cloned().enumerate() {
            let edit = TextEdit {
                range,
                text: text.to_owned(),
            };
            if let Err(err) = try_input(&mut writer, doc, vec![edit], None) {
                panic!("run {run}, input {n} not accepted: {err:?}");
            }
            assert_model_follows_text(&writer, doc);
        }
    }
}

/// A case the nightly fuzz run found (seed 1002080 on `fetched/bfo/bfo-core.ttl`, reduced): `:p` was declared an
/// object property, typing `owl:Class` over it leaves `owl:TransitiveProperty`, from which Horned-OWL still takes
/// the object property. Reading `:A` again, the planner gave `:p`'s declarations as context in the wrong order (the
/// implied one where the statement starts, before `owl:Class`), and Horned-OWL dropped the restriction on `:p`.
/// Both orders of the two types in the text: the context must follow the text, not the kinds' names.
#[test]
fn fuzz_case_implied_declaration_order() {
    for types in [
        "a owl:ObjectProperty ;
   a owl:TransitiveProperty",
        "a owl:TransitiveProperty ;
   a owl:ObjectProperty",
    ] {
        let text = format!(
            "@prefix : <http://e/> .
             @prefix owl: <http://www.w3.org/2002/07/owl#> .
             @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

             :p {types} .

             :A a owl:Class ;
   rdfs:subClassOf [ a owl:Restriction ; owl:onProperty :p ; owl:allValuesFrom :A ] ;
                rdfs:label \"A\" .
"
        );
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, Format::Turtle, &text);
        type_over(&mut writer, doc, "owl:ObjectProperty", "owl:Class");
        assert_model_follows_text(&writer, doc);
        type_over(&mut writer, doc, "rdfs:label", "rdfs:comment");
        assert_model_follows_text(&writer, doc);
    }
}

/// A case the nightly fuzz run found (seed 1002279 on `edge-cases/omn/crlf.omn`, reduced): an input between the
/// carriage return and the line feed that end a comment line. Horned-OWL's Manchester reader ends the comment at
/// the carriage return and reads the rest of the line as code; the grammar's comment ran on to the line feed, so
/// nothing was broken and the text did not read. Both before the prefixes (where the rest cannot stand) and among
/// the frames (where it could): the rest of the comment line is broken either way.
#[test]
fn fuzz_case_lone_carriage_return_in_manchester_comment() {
    let text = "# note\r\nPrefix: : <http://e/>\r\n\r\nOntology: <http://o>\r\n\r\nClass: :A\r\n\r\n# end\r\nClass: :B\r\n";
    for (after, inserted) in [("# note\r", "Class: :X\n"), ("# end\r", "Class: :Y\n")] {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, Format::Manchester, text);
        let Some(at) = text.find(after).map(|at| at + after.len()) else {
            panic!("no {after:?}");
        };
        let edit = TextEdit {
            range: at..at,
            text: inserted.to_owned(),
        };
        if let Err(err) = try_input(&mut writer, doc, vec![edit], None) {
            panic!("input after {after:?} not accepted: {err:?}");
        }
        assert_model_follows_text(&writer, doc);
    }
}

/// A case the nightly fuzz run found (seed 1002360 on `diff/mfg-v2.ttl`, reduced): typing `rdfs:comment` as the
/// property of a restriction makes Horned-OWL reject `:A`. Typing `rdfs:comment` over `:L` then declares it a class,
/// and with that `:A` reads again; but `:A` stayed rejected, because only statements that read joined the group of
/// a changed declaration.
#[test]
fn fuzz_case_rejected_statement_reads_after_declaration_change() {
    let text = "@prefix : <http://e/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

:p a owl:ObjectProperty .

:C a owl:Class .

:A a owl:Class ;
    rdfs:subClassOf [ a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :C ] .

:L a owl:Class .
";
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, text);
    type_over(
        &mut writer,
        doc,
        "owl:onProperty :p",
        "owl:onProperty rdfs:comment",
    );
    assert_model_follows_text(&writer, doc);
    let rejected = |writer: &Writer| {
        let (_, sources) = writer.snapshots().latest_with_sources();
        match sources.get(doc) {
            Some(source) => source.rejected().len(),
            None => panic!("no source text"),
        }
    };
    assert_eq!(rejected(&writer), 1, "{}", text_of(&writer, doc));
    type_over(&mut writer, doc, ":L a", "rdfs:comment a");
    assert_model_follows_text(&writer, doc);
}

/// A case the nightly fuzz run found (seed 1002650 on `edge-cases/ttl/literals.ttl`, reduced): a second statement
/// about the ontology IRI states the ontology annotation of the header too. Breaking the header makes the ontology
/// id stale, and without it Horned-OWL reads the second statement as no ontology annotation; but the writer found
/// the annotation's triple there and took it out of the stale ones.
#[test]
fn fuzz_case_ontology_annotation_outside_broken_header() {
    let text = "@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://o> a owl:Ontology ;
    owl:versionInfo \"1.0\" .

<http://o> rdfs:comment \"c\" ;
    owl:versionInfo \"1.0\" .
";
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, text);
    assert_model_follows_text(&writer, doc);
    type_over(&mut writer, doc, "a owl:Ontology ;", "a owl:Ontology ) ;");
    assert_model_follows_text(&writer, doc);
}

/// A case the nightly fuzz run found (seed 1000596 on `pizza/pizza.ttl`, reduced): a lone `"` typed into the list
/// of a long statement makes tree-sitter's error recovery put an error over the statements before it, whose text did
/// not change. The block table kept that statement as unchanged, so its facts still told its triples although it
/// no longer evaluates; deleting the `"` again is the same the other way round.
#[test]
fn fuzz_case_error_reaches_back_over_an_unchanged_statement() {
    let text = format!(
        "@prefix : <http://e/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

:A a owl:Class .

:B a owl:Class .

<http://e/o> a owl:Ontology ;
    rdfs:comment \"\"\"First line.
Second line.\"\"\"@en ;
    rdfs:label \"a\" ,
        \"b\" ;
    rdfs:comment \"\"\"Third line.
Fourth line.\"\"\"@en ;
    owl:versionInfo \"2.0\" .
:P a owl:Class ;
    rdfs:subClassOf :N ,
{}        [ a owl:Restriction ;
          owl:allValuesFrom [ a owl:Class ;
              owl:unionOf ( :C
                  :S
              )
          ]
        ] ;
    rdfs:label \"P\"@en ,
        \"P\"@pt ;
    rdfs:seeAlso \"P a\"@en ,
        \"P b\"@en ;
    rdfs:comment \"P\"@en .
",
        "        [ a owl:Restriction ;\n        ] ,\n".repeat(7)
    );
    // Small segments: the error starts at `:B`, after the directives (else every statement is evaluated again).
    syntax::set_segmenting(0, 2);
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, &text);
    assert_model_follows_text(&writer, doc);
    type_over(
        &mut writer,
        doc,
        "                  :S",
        "\"                  :S",
    );
    assert_model_follows_text(&writer, doc);
    type_over(
        &mut writer,
        doc,
        "\"                  :S",
        "                  :S",
    );
    assert_model_follows_text(&writer, doc);
}

/// Seed 1005191 on `acme-mfg/ontologies/mfg.ttl` leaves two `owl:Axiom` reifications of one triple, each with its
/// own annotation. Each reification is its own axiom, so the model and a fresh reading of the text agree whatever
/// order the reader meets them in. Several runs, since that order comes from a hash map.
#[test]
fn fuzz_case_axiom_reified_twice() {
    for _ in 0..4 {
        replay(1_005_191, "acme-mfg/ontologies/mfg.ttl");
    }
}

/// The same, reduced: a general class axiom and an axiom on a named class, each reified twice in separate statements
/// with different annotations, then input in one of the reifications. Each reification is an axiom of its own (OWL 2
/// Mapping to RDF Graphs, table 17), in the model as in a fresh reading of the text, whatever the order.
#[test]
fn fuzz_case_axiom_reified_twice_reduced() {
    let text = "@prefix : <http://e/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

<http://e/o> a owl:Ontology .

:A a owl:Class ;
    rdfs:subClassOf :C .

:B a owl:Class .

:C a owl:Class .

:p a owl:ObjectProperty .

_:g a owl:Class ;
    owl:intersectionOf ( :A [ a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :B ] ) ;
    rdfs:subClassOf :C .

[ a owl:Axiom ;
  owl:annotatedSource _:g ;
  owl:annotatedProperty rdfs:subClassOf ;
  owl:annotatedTarget :C ;
  rdfs:comment \"general one\"
] .

[ a owl:Axiom ;
  owl:annotatedSource :A ;
  owl:annotatedProperty rdfs:subClassOf ;
  owl:annotatedTarget :C ;
  rdfs:comment \"named one\"
] .

[ a owl:Axiom ;
  owl:annotatedSource _:g ;
  owl:annotatedProperty rdfs:subClassOf ;
  owl:annotatedTarget :C ;
  rdfs:label \"general two\"
] .

[ a owl:Axiom ;
  owl:annotatedSource :A ;
  owl:annotatedProperty rdfs:subClassOf ;
  owl:annotatedTarget :C ;
  rdfs:label \"named two\"
] .
";
    for _ in 0..8 {
        let mut writer = Writer::new();
        let doc = read_document(&mut writer, Format::Turtle, text);
        let subclass_axioms = |writer: &Writer| {
            store_of(writer, doc)
                .iter()
                .filter(|(_, comp)| matches!(comp.component, model::Component::SubClassOf(_)))
                .count()
        };
        assert_eq!(subclass_axioms(&writer), 4, "one axiom per reification");
        assert_model_follows_text(&writer, doc);
        type_over(&mut writer, doc, "\"general two\"", "\"general changed\"");
        assert_model_follows_text(&writer, doc);
        type_over(&mut writer, doc, "\"named one\"", "\"named changed\"");
        assert_model_follows_text(&writer, doc);
        assert_eq!(subclass_axioms(&writer), 4);
    }
}

/// With the header
/// broken (its ontology id stale), `:Intact rdf:type owl:Class` was typed over to `rdf:type owl:Ontology`. The planner
/// matched the new ontology id to the declaration by its place and replaced it, so the stale id stayed beside it and
/// the writer refused the input (`SeveralOntologyIds`). A component turned into an ontology id is a new id now, which
/// replaces the stale one (`one_ontology_id`).
#[test]
fn fuzz_case_declaration_typed_into_ontology_id() {
    replay(1_005_978, "edge-cases/ttl/broken-unterminated-string.ttl");
}

/// The same, reduced: the header broken, then a class declaration typed over to an ontology declaration.
#[test]
fn fuzz_case_declaration_typed_into_ontology_id_reduced() {
    let text = "@prefix : <http://e/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .

<http://e/o> a owl:Ontology .

:A a owl:Class .
";
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, text);
    type_over(&mut writer, doc, "<http://e/o> a", "<http://e/o> a a");
    assert_model_follows_text(&writer, doc);
    type_over(&mut writer, doc, ":A a owl:Class", ":A a owl:Ontology");
    assert_model_follows_text(&writer, doc);
    let ids = store_of(&writer, doc).ontology_ids().count();
    assert_eq!(ids, 1, "one ontology id");
}

/// `rdfs:range` typed over to
/// `owl:imports` gave `:serialNumber owl:imports xsd:string`. Horned-OWL read every `owl:imports` as an import of the
/// document, whatever its subject, the block read again did not: the model and a fresh reading differed. Our
/// Horned-OWL variant reads imports only of the ontology (OWL 2 Mapping to RDF Graphs, table 4; case 19 of
/// `horned-owl-repros`).
#[test]
fn fuzz_case_imports_of_a_property() {
    replay(1_006_019, "acme-mfg/ontologies/mfg.ttl");
}

/// The same, reduced: `owl:imports` typed onto a property is no import.
#[test]
fn fuzz_case_imports_of_a_property_reduced() {
    let text = "@prefix : <http://e/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .

<http://e/o> a owl:Ontology .

:p a owl:DatatypeProperty ;
    rdfs:range xsd:string .
";
    let mut writer = Writer::new();
    let doc = read_document(&mut writer, Format::Turtle, text);
    type_over(&mut writer, doc, "rdfs:range", "owl:imports");
    assert_model_follows_text(&writer, doc);
    let imports = store_of(&writer, doc)
        .iter()
        .filter(|(_, comp)| matches!(comp.component, model::Component::Import(_)))
        .count();
    assert_eq!(imports, 0, "no import");
}

/// With `:sample`'s statement broken, its
/// data property assertions were stale; then `:ratio`'s declaration went, and an input healed the statement. Its
/// triples no longer meant data property assertions, but the stale components whose triples the text held exactly
/// (`"NaN"^^xsd:double`) came back to life. Now the planner reads such candidates like any other component.
#[test]
fn fuzz_case_healed_statement_without_declaration() {
    replay(1_006_369, "edge-cases/ttl/literals.ttl");
}

/// A second definition of `_:b1`
/// was typed, then an input broke the first one. With only the second left, `:Wheel rdfs:subClassOf _:b1` reads to
/// an axiom again, but the planner read again only the statements that shared a label with the changed statements
/// as they are now, and a broken statement has none. Now the labels the changed statements had before count too.
#[test]
fn fuzz_case_blank_node_label_of_a_broken_statement() {
    replay(1_006_394, "edge-cases/ttl/blank-node-lists.ttl");
}

/// The inputs left
/// `@prefixrdf: <…>`, which the grammar takes as a prefix declaration and Horned-OWL rejects. Blanking it, Horned-OWL
/// failed on every statement using `rdf:`, so the planner rejected those too; but a statement whose prefix is not
/// declared is broken, as loading has it, not rejected. A rejected directive now comes back alone, and the next
/// round of the planner finds the statements that use it broken.
#[test]
fn fuzz_case_rejected_prefix_declaration() {
    replay(1_006_533, "edge-cases/ttl/broken-unterminated-string.ttl");
}

/// An `owl:Annotation`
/// reification of `_:labelAxiom` was rejected, rightly then, and the rejection carried on. A later input broke the
/// definition of `_:labelAxiom`, after which the reification reads, but a carried rejection was read again only for
/// changed entities. A rejected statement that shares a blank node label with a changed statement is read again too.
#[test]
fn fuzz_case_rejection_shares_a_label_with_a_change() {
    replay(1_013_869, "edge-cases/ttl/axiom-annotations.ttl");
}
