//! Format-preserving writing of Turtle, Manchester, Functional and RDF/XML
//! files on the corpus, only the affected blocks rewritten, and reading input again after a keystroke.

use std::collections::{BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use commands::{Command, Transaction, Writer};
use horned_owl::model::{Build, ClassExpression, Component};
use model::{AxiomId, Comp, ComponentKind, DocId, Iri, Kinded, LoadOptions};
use syntax::{LoadedSource, SourceText, SyntaxLanguage};
use testkit::{Entry, Expect, Group};

/// As in the binaries (`app`, `cli`), which set this allocator; the keystroke measurement runs with it.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn language(entry: &Entry) -> Option<SyntaxLanguage> {
    match entry.format.as_str() {
        "turtle" => Some(SyntaxLanguage::Turtle),
        "manchester" => Some(SyntaxLanguage::Manchester),
        "rdfxml" => Some(SyntaxLanguage::RdfXml),
        "functional" => Some(SyntaxLanguage::Functional),
        _ => None,
    }
}

/// The `ok` Turtle, Manchester, RDF/XML and Functional files of the group `small` that Horned-OWL reads.
fn entries() -> Vec<Entry> {
    let entries: Vec<Entry> = testkit::manifest()
        .into_iter()
        .filter(|e| e.expect == Expect::Ok && e.group == Group::Small && language(e).is_some())
        .filter(|e| testkit::known_horned_gap(e).is_none() && !e.is_copy())
        .collect();
    testkit::require_present(&entries);
    entries
}

/// A writer holding `entry` with its source text, and the text.
fn load(entry: &Entry) -> (Writer, DocId, String) {
    let bytes = entry.read();
    let options = LoadOptions {
        extension: entry.extension(),
        ..LoadOptions::default()
    };
    let parsed = match model::load(&bytes, &options) {
        Ok(parsed) => parsed,
        Err(err) => panic!("{entry}: {err}"),
    };
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(err) => panic!("{entry}: {err}"),
    };
    let Some(language) = language(entry) else {
        panic!("{entry}: no grammar");
    };
    let tree = match syntax::parse(language, text.clone()) {
        Ok(tree) => tree,
        Err(err) => panic!("{entry}: {err}"),
    };
    let source = LoadedSource::new(tree, &parsed.components);
    let mut writer = Writer::new();
    let doc = writer.add_document_with_source(
        entry.path.as_str().into(),
        Default::default(),
        parsed,
        source,
    );
    (writer, doc, text)
}

fn text_of(writer: &Writer, doc: DocId) -> String {
    match writer.sources().get(doc) {
        Some(source) => source.text().to_string(),
        None => panic!("no source text"),
    }
}

fn apply(writer: &mut Writer, label: &str, commands: Vec<Command>) -> Result<(), String> {
    let tx = Transaction {
        label: label.to_owned(),
        commands,
        expected: writer.revision(),
    };
    writer.apply(tx).map(|_| ()).map_err(|r| r.to_string())
}

/// Horned-OWL reads `text` to exactly the components of `doc`.
fn assert_reads_as_model(entry: &Entry, writer: &Writer, doc: DocId, text: &str) {
    let options = LoadOptions {
        extension: entry.extension(),
        ..LoadOptions::default()
    };
    let read: HashSet<Comp> = match model::load(text.as_bytes(), &options) {
        Ok(parsed) => parsed
            .components
            .iter()
            .filter(|c| c.kind() != ComponentKind::DocIRI)
            .map(|c| (**c).clone())
            .collect(),
        Err(err) => panic!("{entry}: written text does not load: {err}"),
    };
    let snapshot = writer.snapshot();
    let model: HashSet<Comp> = some(snapshot.document(doc), "document")
        .store()
        .iter()
        .filter(|(_, c)| c.kind() != ComponentKind::DocIRI)
        .map(|(_, c)| c.clone())
        .collect();
    let missing: Vec<&Comp> = model.difference(&read).take(3).collect();
    let extra: Vec<&Comp> = read.difference(&model).take(3).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "{entry}: text and model differ; missing {missing:?}, extra {extra:?}"
    );
}

/// A fresh mapping of the source text of `doc` to its components.
fn fresh_source(writer: &Writer, doc: DocId) -> SourceText {
    let snapshot = writer.snapshot();
    let store = some(snapshot.document(doc), "document").store();
    let sources = writer.sources();
    let source = some(sources.get(doc), "source text");
    let comps: Vec<Arc<Comp>> = store.iter().map(|(_, c)| Arc::new(c.clone())).collect();
    let tree = ok(syntax::parse(
        source.tree().language(),
        source.text().to_string(),
    ));
    LoadedSource::new(tree, &comps).into_source_text(&comps, |c| store.find(c))
}

/// The spans and blocks the writer carried along equal a fresh mapping of the text.
fn assert_spans_fresh(entry: &Entry, writer: &Writer, doc: DocId) {
    assert_spans_equal(entry, writer, doc, &fresh_source(writer, doc));
}

/// The spans and blocks the writer carried along equal `fresh`, a fresh mapping of the same text.
fn assert_spans_equal(entry: &Entry, writer: &Writer, doc: DocId, fresh: &SourceText) {
    let snapshot = writer.snapshot();
    let store = some(snapshot.document(doc), "document").store();
    let sources = writer.sources();
    let source = some(sources.get(doc), "source text");
    assert_eq!(fresh.blocks(), source.blocks(), "{entry}: blocks differ");
    if let Err(err) = source.check_facts() {
        panic!("{entry}: facts differ: {err}");
    }
    assert_eq!(
        fresh.fingerprint(),
        source.fingerprint(),
        "{entry}: fingerprints differ"
    );
    for (key, comp) in store.iter() {
        assert_eq!(
            fresh.spans(key),
            source.spans(key),
            "{entry}: spans of {comp:?} differ"
        );
    }
}

/// A class that the corpus does not use.
fn fresh_class() -> Arc<Comp> {
    let class = Build::new_arc().class("http://example.org/noesis/pt1#Fresh");
    Arc::new(Component::DeclareClass(horned_owl::model::DeclareClass(class)).into())
}

#[test]
fn unchanged_file_writes_byte_exact() {
    for entry in entries() {
        let (mut writer, doc, text) = load(&entry);
        assert_eq!(text_of(&writer, doc), text, "{entry}: text after loading");
        if let Err(err) = apply(
            &mut writer,
            "add",
            vec![Command::AddComponent {
                doc,
                component: fresh_class(),
            }],
        ) {
            panic!("{entry}: {err}");
        }
        let changed = text_of(&writer, doc);
        assert_ne!(changed, text, "{entry}: the declaration is not in the text");
        assert_reads_as_model(&entry, &writer, doc, &changed);
        assert_spans_fresh(&entry, &writer, doc);
        assert!(ok(writer.undo()).is_some());
        assert_eq!(text_of(&writer, doc), text, "{entry}: text after undo");
    }
}

/// A file of the first (`half` 0) or the second half of the RDF/XML files of [`entries`], picked by `file`, for the
/// property test below; the files of the half are loaded once per thread.
fn with_rdf_xml<R>(half: usize, file: usize, f: impl FnOnce(&Entry, &mut Writer, DocId) -> R) -> R {
    type Loaded = Vec<(Entry, Writer, DocId)>;
    thread_local! {
        static LOADED: std::cell::RefCell<Option<(usize, Loaded)>> = const {
            std::cell::RefCell::new(None)
        };
    }
    LOADED.with(|loaded| {
        let mut loaded = loaded.borrow_mut();
        if loaded.as_ref().is_none_or(|(h, _)| *h != half) {
            let all: Vec<Entry> = entries()
                .into_iter()
                .filter(|e| e.format == "rdfxml")
                .collect();
            assert!(
                all.len() >= 2,
                "{} RDF/XML files, two halves need two",
                all.len()
            );
            let first = all.len().div_ceil(2);
            let files = if half == 0 {
                &all[..first]
            } else {
                &all[first..]
            };
            let files = files
                .iter()
                .map(|entry| {
                    let (writer, doc, _) = load(entry);
                    (entry.clone(), writer, doc)
                })
                .collect();
            *loaded = Some((half, files));
        }
        let Some((_, files)) = loaded.as_mut() else {
            panic!("the files of the half are loaded");
        };
        let n = files.len();
        let (entry, writer, doc) = &mut files[file % n];
        f(entry, writer, *doc)
    })
}

/// One step of the property test: what it changes, with two numbers that pick entities and axioms.
#[derive(Clone, Debug)]
enum Step {
    /// A new class next to an existing one, or (`true`) a new object property.
    Declare(usize, bool),
    /// A new `SubClassOf` between two declared classes.
    Sub(usize, usize),
    /// Removes an axiom (a declaration takes its node element along, if nothing else is in it).
    Remove(usize),
    Undo,
    Redo,
}

fn step() -> impl proptest::strategy::Strategy<Value = Step> {
    use proptest::prelude::*;
    prop_oneof![
        (any::<usize>(), any::<bool>()).prop_map(|(a, p)| Step::Declare(a, p)),
        (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Step::Sub(a, b)),
        any::<usize>().prop_map(Step::Remove),
        Just(Step::Undo),
        Just(Step::Redo),
    ]
}

/// The components as sorted text, the labels of anonymous individuals left out: oxrdfio labels blank nodes at
/// random, our evaluation by counting.
fn normalized(components: &[Arc<Comp>]) -> Vec<String> {
    const ANON: &str = "AnonymousIndividual(\"";
    let mut out: Vec<String> = components
        .iter()
        .filter(|c| c.kind() != ComponentKind::DocIRI)
        .map(|comp| {
            let text = format!("{comp:?}");
            let mut normal = String::with_capacity(text.len());
            let mut rest = text.as_str();
            while let Some(at) = rest.find(ANON) {
                normal.push_str(&rest[..at + ANON.len()]);
                rest = &rest[at + ANON.len()..];
                rest = rest.find('"').map_or("", |end| &rest[end..]);
            }
            normal.push_str(rest);
            normal
        })
        .collect();
    out.sort_unstable();
    out
}

/// Loading `text` from our evaluation's triples gives what Horned-OWL reads from it through oxrdfio, the reference:
/// otherwise the evaluation would only be checked against itself.
fn loads_like_reference(what: &str, text: &str) {
    let options = LoadOptions {
        format: Some(model::Format::RdfXml),
        ..LoadOptions::default()
    };
    let reference = ok(model::load(text.as_bytes(), &options));
    // Without the span mapping, which reads the same components.
    let tree = ok(syntax::parse(SyntaxLanguage::RdfXml, text));
    let (ours, _) = ok(syntax::read_tree_pending(tree, &[]));
    assert!(
        normalized(&ours.components) == normalized(&reference.components),
        "{what}: loading from the triples differs from oxrdfio"
    );
}

/// After commands on the RDF/XML files of the corpus (new node elements in every rubric, removed ones, undo and
/// redo), the rubrics kept block by block equal those of a fresh evaluation, and the text loads from our triples as
/// through oxrdfio.
fn rdf_xml_facts_follow(half: usize, file: usize, steps: &[Step]) {
    with_rdf_xml(half, file, |entry, writer, doc| {
        let start = text_of(writer, doc);
        for step in steps {
            let snapshot = writer.snapshot();
            let store = some(snapshot.document(doc), "document").store();
            let declared: Vec<Iri> = store
                .iter()
                .filter_map(|(_, c)| match &c.component {
                    Component::DeclareClass(d) => Some(d.0.0.clone()),
                    _ => None,
                })
                .collect();
            let axioms: Vec<AxiomId> = store
                .iter()
                .filter(|(_, c)| {
                    !matches!(c.component, Component::OntologyID(_) | Component::DocIRI(_))
                })
                .map(|(key, _)| AxiomId { doc, key })
                .collect();
            let b = Build::new_arc();
            let commands = match step {
                Step::Declare(a, property) if !declared.is_empty() => {
                    // Next to an existing class, so that it sorts among the others.
                    let iri = format!("{}_{}", declared[a % declared.len()], a % 7);
                    let component = if *property {
                        Component::DeclareObjectProperty(horned_owl::model::DeclareObjectProperty(
                            b.object_property(iri),
                        ))
                    } else {
                        Component::DeclareClass(horned_owl::model::DeclareClass(b.class(iri)))
                    };
                    vec![Command::AddComponent {
                        doc,
                        component: Arc::new(component.into()),
                    }]
                }
                Step::Sub(a, c) if !declared.is_empty() => {
                    let class = |i: usize| {
                        ClassExpression::Class(b.class(declared[i % declared.len()].clone()))
                    };
                    vec![Command::AddComponent {
                        doc,
                        component: Arc::new(
                            Component::SubClassOf(horned_owl::model::SubClassOf {
                                sub: class(*a),
                                sup: class(*c),
                            })
                            .into(),
                        ),
                    }]
                }
                Step::Remove(a) if !axioms.is_empty() => vec![Command::RemoveComponent {
                    id: axioms[a % axioms.len()],
                }],
                Step::Undo => {
                    let _ = writer.undo();
                    Vec::new()
                }
                Step::Redo => {
                    let _ = writer.redo();
                    Vec::new()
                }
                _ => Vec::new(),
            };
            if !commands.is_empty() {
                // A command the writer cannot write is rejected; the facts stay as they were.
                let _ = apply(writer, "step", commands);
            }
            let sources = writer.sources();
            let source = some(sources.get(doc), "source text");
            if let Err(err) = source.check_facts() {
                panic!("{entry} after {step:?}: {err}");
            }
            loads_like_reference(
                &format!("{entry} after {step:?}"),
                &source.text().to_string(),
            );
        }
        while ok(writer.undo()).is_some() {}
        assert_eq!(
            text_of(writer, doc),
            start,
            "{entry}: text after undoing all"
        );
    });
}

// 32 cases over the RDF/XML files, half of them each in two tests, so the test runner spreads them over its threads.
proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(16))]

    #[test]
    fn rdf_xml_block_facts_follow_edits_first_files(
        file in proptest::prelude::any::<usize>(),
        steps in proptest::collection::vec(step(), 1..10),
    ) {
        rdf_xml_facts_follow(0, file, &steps);
    }

    #[test]
    fn rdf_xml_block_facts_follow_edits_last_files(
        file in proptest::prelude::any::<usize>(),
        steps in proptest::collection::vec(step(), 1..10),
    ) {
        rdf_xml_facts_follow(1, file, &steps);
    }
}

/// The named classes of `ce`.
fn classes(ce: &ClassExpression<model::ArcStr>, out: &mut Vec<Iri>) {
    match ce {
        ClassExpression::Class(c) => out.push(c.0.clone()),
        ClassExpression::ObjectIntersectionOf(list) | ClassExpression::ObjectUnionOf(list) => {
            for ce in list {
                classes(ce, out);
            }
        }
        ClassExpression::ObjectComplementOf(ce) => classes(ce, out),
        ClassExpression::ObjectSomeValuesFrom { bce, .. }
        | ClassExpression::ObjectAllValuesFrom { bce, .. }
        | ClassExpression::ObjectMinCardinality { bce, .. }
        | ClassExpression::ObjectMaxCardinality { bce, .. }
        | ClassExpression::ObjectExactCardinality { bce, .. } => classes(bce, out),
        _ => {}
    }
}

/// The mutations of the block rewrite test: every `SubClassOf` with a named subclass and a named class in the
/// superclass, with that class replaced by another declared class.
fn mutations(writer: &Writer, doc: DocId) -> Vec<(AxiomId, Arc<Comp>)> {
    let snapshot = writer.snapshot();
    let store = some(snapshot.document(doc), "document").store();
    let declared: BTreeSet<Iri> = store
        .iter()
        .filter_map(|(_, c)| match &c.component {
            Component::DeclareClass(d) => Some(d.0.0.clone()),
            _ => None,
        })
        .collect();
    let mut out = Vec::new();
    for (key, comp) in store.iter() {
        let Component::SubClassOf(axiom) = &comp.component else {
            continue;
        };
        let ClassExpression::Class(sub) = &axiom.sub else {
            continue;
        };
        let mut found = Vec::new();
        classes(&axiom.sup, &mut found);
        let Some(old) = found.into_iter().find(|iri| *iri != sub.0) else {
            continue;
        };
        let Some(new) = declared.iter().find(|iri| **iri != old && **iri != sub.0) else {
            continue;
        };
        let mutated = model::manchester::replace_iri(comp, &old, new);
        if store.find(&mutated).is_some() {
            continue;
        }
        out.push((AxiomId { doc, key }, Arc::new(mutated)));
    }
    out
}

/// Replaces components of the corpus files in `only` (all if `None`), at most `limit` per file, and checks that the
/// text outside their blocks stays and undo restores it. Returns the number of replacements.
fn pt_1b(only: Option<SyntaxLanguage>, limit: Option<usize>) -> usize {
    let mut total = 0;
    for entry in entries()
        .into_iter()
        .filter(|e| only.is_none() || language(e) == only)
    {
        let (mut writer, doc, text) = load(&entry);
        let all = mutations(&writer, doc);
        if all.is_empty() {
            continue;
        }
        // Undo restores the text, so every undo is compared with the same fresh mapping.
        let original = fresh_source(&writer, doc);
        let step = limit.map_or(1, |limit| all.len().div_ceil(limit).max(1));
        for (id, component) in all.into_iter().step_by(step) {
            let sources = writer.sources();
            let source = some(sources.get(doc), "source text");
            let spans = source.spans(id.key);
            assert!(!spans.is_empty(), "{entry}: no span for {id:?}");
            let first = some(
                spans
                    .iter()
                    .map(|s| source.blocks()[s.block].range.start)
                    .min(),
                "first block",
            );
            let last = some(
                spans
                    .iter()
                    .map(|s| source.blocks()[s.block].range.end)
                    .max(),
                "last block",
            );
            if let Err(err) = apply(
                &mut writer,
                "replace",
                vec![Command::ReplaceComponent {
                    id,
                    component: Arc::clone(&component),
                }],
            ) {
                panic!("{entry}: {err}");
            }
            let new = text_of(&writer, doc);
            let tail = text.len() - last;
            assert_eq!(
                &new[..first],
                &text[..first],
                "{entry}: text before the blocks of {id:?} changed"
            );
            assert_eq!(
                &new[new.len() - tail..],
                &text[last..],
                "{entry}: text after the blocks of {id:?} changed"
            );
            assert_reads_as_model(&entry, &writer, doc, &new);
            assert_spans_fresh(&entry, &writer, doc);
            assert!(ok(writer.undo()).is_some());
            assert_eq!(text_of(&writer, doc), text, "{entry}: text after undo");
            assert_spans_equal(&entry, &writer, doc, &original);
            total += 1;
        }
    }
    println!("{total} mutations");
    total
}

// One test per language, so the test runner spreads the corpus over its threads.
#[test]
fn replace_changes_only_affected_block_turtle() {
    let total = pt_1b(Some(SyntaxLanguage::Turtle), Some(12));
    assert!(total > 10, "only {total} mutations");
}

#[test]
fn replace_changes_only_affected_block_manchester() {
    let total = pt_1b(Some(SyntaxLanguage::Manchester), Some(12));
    assert!(total > 10, "only {total} mutations");
}

#[test]
fn replace_changes_only_affected_block_rdf_xml() {
    let total = pt_1b(Some(SyntaxLanguage::RdfXml), Some(12));
    assert!(total > 10, "only {total} mutations");
}

#[test]
fn replace_changes_only_affected_block_functional() {
    let total = pt_1b(Some(SyntaxLanguage::Functional), Some(12));
    assert!(total > 3, "only {total} mutations");
}

/// All mutations of the corpus; slow, run with `--ignored`.
#[test]
#[ignore = "all mutations of the corpus, slow; nightly"]
fn replace_changes_only_affected_block_all() {
    let total = pt_1b(None, None);
    assert!(total > 50, "only {total} mutations");
}

/// The limit for planning the reparse of a block after a keystroke, 95th percentile.
const PLAN_LIMIT_MS: f64 = 20.0;

/// The `q`-quantile of `values`, which are sorted.
fn quantile(values: &[f64], q: f64) -> f64 {
    let at = ((values.len() as f64 - 1.0) * q).round() as usize;
    values.get(at).copied().unwrap_or(0.0)
}

/// One keystroke inside a random block of `doc` that `kind` accepts (a letter typed, or a character deleted),
/// planned on the latest snapshot and applied, then undone: the times to plan and to apply in milliseconds.
fn keystroke(
    entry: &Entry,
    writer: &mut Writer,
    doc: DocId,
    rng: &mut proptest::test_runner::TestRng,
    kind: impl Fn(syntax::BlockKind) -> bool,
    workload: &mut DefaultHasher,
) -> Option<(f64, f64)> {
    use proptest::prelude::RngExt;
    use std::time::Instant;

    let text = text_of(writer, doc);
    let sources = writer.sources();
    let source = some(sources.get(doc), "source text");
    let blocks: Vec<&syntax::Block> = source.blocks().iter().filter(|b| kind(b.kind)).collect();
    if blocks.is_empty() {
        return None;
    }
    let block = blocks[rng.random_range(0..blocks.len())];
    let at = text.floor_char_boundary(rng.random_range(block.range.clone()));
    let edit = if rng.random_range(0..2) == 0 {
        syntax::TextEdit {
            range: at..at,
            text: "x".to_owned(),
        }
    } else {
        let end = text[at..].chars().next().map_or(at, |c| at + c.len_utf8());
        syntax::TextEdit {
            range: at..end,
            text: String::new(),
        }
    };
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    edit.range.hash(workload);
    edit.text.hash(workload);
    let start = Instant::now();
    let tx = match commands::plan_input(&snapshot, &sources, doc, vec![edit], &[], "Typing") {
        Ok(tx) => tx,
        Err(err) => panic!("{entry}: {err}"),
    };
    let plan = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    if let Err(err) = writer.apply(tx) {
        panic!("{entry}: {err}");
    }
    let apply = start.elapsed().as_secs_f64() * 1000.0;
    // Each keystroke on the intact file: back to it, not measured.
    if let Err(err) = writer.undo() {
        panic!("{entry}: {err}");
    }
    Some((plan, apply))
}

/// Keystrokes inside statements and frames of every file (a letter typed into a name, a character
/// deleted), each on the intact file (undone afterwards), planned on the latest snapshot (`plan_input`: incremental
/// tree-sitter edit, reading again, diff) and applied by the writer. Planning must stay within 20 ms in the 95th
/// percentile; the writer's time is reported. Keystrokes in prefix declarations read the whole
/// document again and are reported apart, without a limit. Many keystrokes in a row break the text more
/// and more; that is the fuzz test's case. Measure in release on a quiet machine:
/// `cargo nextest run --workspace --release -E 'test(block_reparse_within_limit)' --run-ignored only --no-capture`.
#[test]
#[ignore = "release measurement on a quiet machine; nightly"]
fn block_reparse_within_limit() {
    use proptest::test_runner::{RngAlgorithm, TestRng};
    use syntax::BlockKind;

    const KEYSTROKES: usize = 100;
    const PREFIX_KEYSTROKES: usize = 10;
    let mut rng = TestRng::from_seed(RngAlgorithm::ChaCha, &[13; 32]);
    let mut failed = Vec::new();
    println!(
        "| File | Bytes | Plan median | Plan p95 | Plan max | Apply median | Apply p95 | Prefix line: plan median, max |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- | --- |");
    let is_prefix = |kind: BlockKind| matches!(kind, BlockKind::Directive | BlockKind::Prefix);
    // Input in RDF/XML is not supported.
    for entry in entries()
        .into_iter()
        .filter(|e| language(e) != Some(SyntaxLanguage::RdfXml))
    {
        let (mut writer, doc, text) = load(&entry);
        let mut workload = DefaultHasher::new();
        text.hash(&mut workload);
        let mut plan = Vec::with_capacity(KEYSTROKES);
        let mut apply = Vec::with_capacity(KEYSTROKES);
        for _ in 0..KEYSTROKES {
            if let Some((p, a)) = keystroke(
                &entry,
                &mut writer,
                doc,
                &mut rng,
                |k| !is_prefix(k),
                &mut workload,
            ) {
                plan.push(p);
                apply.push(a);
            }
        }
        let mut prefix = Vec::with_capacity(PREFIX_KEYSTROKES);
        for _ in 0..PREFIX_KEYSTROKES {
            if let Some((p, _)) =
                keystroke(&entry, &mut writer, doc, &mut rng, is_prefix, &mut workload)
            {
                prefix.push(p);
            }
        }
        println!("typing workload: {entry}\t{:016x}", workload.finish());
        plan.sort_by(f64::total_cmp);
        apply.sort_by(f64::total_cmp);
        prefix.sort_by(f64::total_cmp);
        let p95 = quantile(&plan, 0.95);
        println!(
            "| `{entry}` | {} | {:.1} ms | {:.1} ms | {:.1} ms | {:.1} ms | {:.1} ms | {:.1} ms, {:.1} ms |",
            text.len(),
            quantile(&plan, 0.5),
            p95,
            quantile(&plan, 1.0),
            quantile(&apply, 0.5),
            quantile(&apply, 0.95),
            quantile(&prefix, 0.5),
            quantile(&prefix, 1.0),
        );
        if p95 > PLAN_LIMIT_MS {
            failed.push(format!("{entry}: {p95:.1} ms"));
        }
    }
    assert!(
        failed.is_empty(),
        "planning over {PLAN_LIMIT_MS} ms: {failed:?}"
    );
}

/// `value`, or a panic naming `what`.
fn some<T>(value: Option<T>, what: &str) -> T {
    match value {
        Some(value) => value,
        None => panic!("no {what}"),
    }
}

/// `value`, or a panic with the error.
fn ok<T, E: std::fmt::Display>(value: Result<T, E>) -> T {
    match value {
        Ok(value) => value,
        Err(err) => panic!("{err}"),
    }
}

/// The limit for work on the writer thread (CLAUDE.md: longer work runs as a task).
const WRITER_LIMIT_MS: f64 = 100.0;

/// Commands on go-base (160 MB RDF/XML, 191 578 node elements) stay within 100 ms on the
/// writer, because only the node elements they touch are evaluated: a new class (a new node element, alphabetical
/// in its rubric), a new subclass axiom on an existing class, its replacement and removal, each undone again.
/// Release, quiet machine: `just nightly-tests`.
#[test]
#[ignore = "GO corpus, release measurement; nightly"]
fn rdf_xml_command_on_go_within_limit() {
    use std::time::Instant;

    let entry = testkit::entry("fetched/go/go-base.owl");
    testkit::require_present(std::slice::from_ref(&entry));
    let start = Instant::now();
    let text = ok(String::from_utf8(entry.read()));
    let (parsed, source) = ok(syntax::read_tolerant(SyntaxLanguage::RdfXml, text, &[]));
    let mut writer = Writer::new();
    let doc = writer.add_document_with_source(
        entry.path.as_str().into(),
        Default::default(),
        parsed,
        source,
    );
    println!(
        "load with source text: {:.1} s",
        start.elapsed().as_secs_f64()
    );
    let original = text_of(&writer, doc);
    let b = Build::new_arc();
    let class =
        |n: &str| ClassExpression::Class(b.class(format!("http://purl.obolibrary.org/obo/GO_{n}")));
    let sub = |a: &str, sup: &str| -> Arc<Comp> {
        Arc::new(
            Component::SubClassOf(horned_owl::model::SubClassOf {
                sub: class(a),
                sup: class(sup),
            })
            .into(),
        )
    };
    let fresh = Arc::new(
        Component::DeclareClass(horned_owl::model::DeclareClass(
            b.class("http://purl.obolibrary.org/obo/GO_0000000x"),
        ))
        .into(),
    );
    let mut times: Vec<(&str, f64)> = Vec::new();
    fn timed(writer: &mut Writer, label: &str, commands: Vec<Command>) -> f64 {
        let start = std::time::Instant::now();
        if let Err(err) = apply(writer, label, commands) {
            panic!("{label}: {err}");
        }
        start.elapsed().as_secs_f64() * 1000.0
    }
    let ms = timed(
        &mut writer,
        "new class",
        vec![Command::AddComponent {
            doc,
            component: fresh,
        }],
    );
    times.push(("new class", ms));
    let start = Instant::now();
    assert!(ok(writer.undo()).is_some());
    times.push(("undo", start.elapsed().as_secs_f64() * 1000.0));
    let ms = timed(
        &mut writer,
        "new subclass axiom",
        vec![Command::AddComponent {
            doc,
            component: sub("0000001", "0000002"),
        }],
    );
    times.push(("new subclass axiom", ms));
    let snapshot = writer.snapshot();
    let key = some(
        some(snapshot.document(doc), "document")
            .store()
            .find(&sub("0000001", "0000002")),
        "the new axiom",
    );
    let id = AxiomId { doc, key };
    let ms = timed(
        &mut writer,
        "replace it",
        vec![Command::ReplaceComponent {
            id,
            component: sub("0000001", "0000003"),
        }],
    );
    times.push(("replace it", ms));
    let ms = timed(
        &mut writer,
        "remove it",
        vec![Command::RemoveComponent { id }],
    );
    times.push(("remove it", ms));
    while ok(writer.undo()).is_some() {}
    assert_eq!(text_of(&writer, doc), original);
    let mut over = Vec::new();
    for (label, ms) in &times {
        println!("{label}: {ms:.1} ms");
        if *ms > WRITER_LIMIT_MS {
            over.push(format!("{label}: {ms:.1} ms"));
        }
    }
    assert!(over.is_empty(), "over {WRITER_LIMIT_MS} ms: {over:?}");
}

/// With source texts: the GO closure (go-base and its imports, RDF/XML) loads in parallel with
/// source text and span mapping within 17 s. Memory (≤ 2.25 GiB) is measured from outside the process.
/// Release: `just nightly-known`.
#[test]
#[ignore = "GO corpus, release measurement, known miss; nightly"]
fn go_closure_with_source_within_limits() {
    use std::time::{Duration, Instant};

    let entries: Vec<Entry> = testkit::ontologies(Group::Large)
        .into_iter()
        .filter(|e| e.path.starts_with("fetched/go/") && !e.path.contains("2026-06-19"))
        .collect();
    testkit::require_present(&entries);
    let start = Instant::now();
    let loaded: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = entries
            .iter()
            .map(|entry| {
                scope.spawn(move || {
                    let text = ok(String::from_utf8(entry.read()));
                    ok(syntax::read_tolerant(SyntaxLanguage::RdfXml, text, &[]))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| panic!("a load panicked")))
            .collect()
    });
    let mut writer = Writer::new();
    let mut components = 0;
    for (entry, (parsed, source)) in entries.iter().zip(loaded) {
        components += parsed.components.len();
        writer.add_document_with_source(
            entry.path.as_str().into(),
            Default::default(),
            parsed,
            source,
        );
    }
    let total = start.elapsed();
    println!("closure with source texts: {components} components in {total:?}");
    let limit = Duration::from_secs(17);
    assert!(
        total <= limit,
        "closure with source texts after {total:?}, limit {limit:?}"
    );
}

/// Replacing the superclass of an annotated axiom in the generated Turtle file (1.2 MB) moves its reification:
/// the new one goes into its rubric, the old one goes far behind it. Edits so far apart must not parse the text
/// between them again; the writer stays within 100 ms. Release, quiet
/// machine: `just nightly-tests`.
#[test]
#[ignore = "release measurement on a quiet machine; nightly"]
fn turtle_distant_edits_within_limit() {
    use std::time::Instant;

    let Some((name, text)) = testkit::bench::generated_turtle().into_iter().next() else {
        panic!("no generated Turtle file");
    };
    let (parsed, source) = ok(syntax::read_tolerant(SyntaxLanguage::Turtle, text, &[]));
    let mut writer = Writer::new();
    let doc = writer.add_document_with_source(name.into(), Default::default(), parsed, source);
    let original = text_of(&writer, doc);
    let snapshot = writer.snapshot();
    let Some(document) = snapshot.document(doc) else {
        panic!("no document");
    };
    let store = document.store();
    let target = Build::new_arc().iri("http://example.org/pt2#U1");
    let mut cases: Vec<(AxiomId, Arc<Comp>)> = store
        .iter()
        .filter(|(_, comp)| !comp.ann.is_empty())
        .filter_map(|(key, comp)| {
            let Component::SubClassOf(axiom) = &comp.component else {
                return None;
            };
            let ClassExpression::Class(sup) = &axiom.sup else {
                return None;
            };
            let replaced = model::manchester::replace_iri(comp, &sup.0, &target);
            Some((AxiomId { doc, key }, Arc::new(replaced)))
        })
        .collect();
    cases.sort_by_key(|(id, _)| id.key);
    assert!(!cases.is_empty(), "no annotated SubClassOf axiom");
    let mut worst = (0.0f64, 0.0f64);
    for (id, component) in cases.into_iter().step_by(37).take(10) {
        let start = Instant::now();
        if let Err(err) = apply(
            &mut writer,
            "replace",
            vec![Command::ReplaceComponent { id, component }],
        ) {
            panic!("replace: {err}");
        }
        let applied = start.elapsed().as_secs_f64() * 1000.0;
        let start = Instant::now();
        if let Err(err) = writer.undo() {
            panic!("undo: {err}");
        }
        let undone = start.elapsed().as_secs_f64() * 1000.0;
        println!("replace {applied:.1} ms, undo {undone:.1} ms");
        worst = (worst.0.max(applied), worst.1.max(undone));
    }
    assert_eq!(text_of(&writer, doc), original, "undo restores the text");
    assert!(
        worst.0 <= 100.0 && worst.1 <= 100.0,
        "slowest replace {:.1} ms, undo {:.1} ms (limit 100 ms)",
        worst.0,
        worst.1
    );
}
