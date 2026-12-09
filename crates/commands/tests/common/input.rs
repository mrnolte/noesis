//! Helpers for input in the source view.

use std::collections::HashSet;
use std::sync::Arc;

use commands::{Applied, Coalesce, Rejection, Writer, plan_input_planned};
use model::{Comp, ComponentKind, DocId, Format, Kinded, LoadOptions};
use syntax::{LoadedSource, SyntaxLanguage, TextEdit};

/// `text`, a file in `format`, read as the editor reads it, with its source text. The reader knows only the
/// grammar; the document keeps the format of the file (an N-Triples file reads with the Turtle grammar).
pub fn read_text(format: Format, text: &str) -> (model::ParsedOntology, LoadedSource) {
    let Some(language) = SyntaxLanguage::for_format(format) else {
        panic!("no source text for {format}");
    };
    match syntax::read_tolerant(language, text, &[]) {
        Ok((parsed, source)) => (model::ParsedOntology { format, ..parsed }, source),
        Err(err) => panic!("{err}\n{text}"),
    }
}

/// A document read tolerantly from `text`, a file in `format`, with its source text.
pub fn read_document(writer: &mut Writer, format: Format, text: &str) -> DocId {
    let (parsed, source) = read_text(format, text);
    writer.add_document_with_source("o".into(), Default::default(), parsed, source)
}

/// The source text of `doc`.
pub fn text_of(writer: &Writer, doc: DocId) -> String {
    match writer.sources().get(doc) {
        Some(source) => source.text().to_string(),
        None => panic!("no source text"),
    }
}

/// Why an input failed.
#[derive(Debug)]
pub enum InputFailure {
    /// Planning failed.
    Plan(commands::InputError),
    /// The writer rejected the planned transaction.
    Rejected(Rejection),
}

/// Plans `edits` on the latest snapshot and applies them; merged into the previous input if `coalesce` says so.
/// With `coalesce`, the writer gets what planning found out, as in the app; without, it works the input out again
/// (as for undo and redo).
pub fn try_input(
    writer: &mut Writer,
    doc: DocId,
    edits: Vec<TextEdit>,
    coalesce: Option<Coalesce>,
) -> Result<Applied, InputFailure> {
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let planned = plan_input_planned(&snapshot, &sources, doc, edits, &[], "Typing")
        .map_err(InputFailure::Plan)?;
    let result = match coalesce {
        Some(coalesce) => writer.apply_planned(planned, coalesce),
        None => writer.apply(planned.transaction),
    };
    result.map_err(InputFailure::Rejected)
}

/// Applies `edit` as input; panics if planning or applying fails.
pub fn input(writer: &mut Writer, doc: DocId, edit: TextEdit) -> Applied {
    match try_input(writer, doc, vec![edit], None) {
        Ok(applied) => applied,
        Err(err) => panic!("{err:?}\n{}", text_of(writer, doc)),
    }
}

/// The edit that replaces the first `from` in `text` by `to`.
pub fn replacing(text: &str, from: &str, to: &str) -> TextEdit {
    let Some(start) = text.find(from) else {
        panic!("`{from}` not in\n{text}");
    };
    TextEdit {
        range: start..start + from.len(),
        text: to.to_owned(),
    }
}

/// Replaces the first `from` in the text of `doc` by `to`, as input.
pub fn type_over(writer: &mut Writer, doc: DocId, from: &str, to: &str) -> Applied {
    let edit = replacing(&text_of(writer, doc), from, to);
    input(writer, doc, edit)
}

/// Inserts into `text` (a readable text of `source`) a declaration triple for each declaration among the stale
/// components `keys`, at the start of its broken region.
fn insert_declarations(
    text: &mut String,
    source: &syntax::SourceText,
    store: &model::ComponentStore,
    keys: &[model::AxiomKey],
) {
    // At one place by kind and IRI, as the planner orders them; never by key (the keys differ from load to load,
    // and the order of the triples matters to Horned-OWL, repro 12).
    let mut inserts: Vec<(usize, String, String)> = keys
        .iter()
        .filter_map(|key| {
            let comp = store.get(*key)?;
            let at = source.stale(*key)?.range.start;
            let (kind, iri) = model::declared(&comp.component)?;
            Some((
                at,
                format!("{kind:?} {iri}"),
                declaration_triples(&[Arc::new(comp.clone())]),
            ))
        })
        .collect();
    inserts.sort();
    let inserts: Vec<(usize, String)> = inserts.into_iter().map(|(at, _, t)| (at, t)).collect();
    for (at, insert) in inserts.into_iter().rev() {
        text.insert_str(at.min(text.len()), &insert);
    }
}

/// Turtle declaration triples for the declarations among `comps`.
fn declaration_triples(comps: &[Arc<Comp>]) -> String {
    let mut out = String::from("\n");
    for comp in comps {
        if let Some((kind, iri)) = model::declared(&comp.component) {
            let class = match kind {
                model::EntityKind::Class => "http://www.w3.org/2002/07/owl#Class",
                model::EntityKind::ObjectProperty => "http://www.w3.org/2002/07/owl#ObjectProperty",
                model::EntityKind::DataProperty => "http://www.w3.org/2002/07/owl#DatatypeProperty",
                model::EntityKind::AnnotationProperty => {
                    "http://www.w3.org/2002/07/owl#AnnotationProperty"
                }
                model::EntityKind::NamedIndividual => {
                    "http://www.w3.org/2002/07/owl#NamedIndividual"
                }
                model::EntityKind::Datatype => "http://www.w3.org/2000/01/rdf-schema#Datatype",
            };
            out.push_str(&format!(
                "<{iri}> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <{class}> .\n"
            ));
        }
    }
    out
}

/// Horned-OWL reads the readable text of `doc` to the live components in its store, with stale declarations as
/// Turtle read context. Compare anonymous individuals only in the readable components. Stale components have no
/// spans. A fresh mapping gives the same spans, locations, blocks and broken regions.
pub fn assert_model_follows_text(writer: &Writer, doc: DocId) {
    let (snapshot, sources) = writer.snapshots().latest_with_sources();
    let Some(document) = snapshot.document(doc) else {
        panic!("no document {doc}");
    };
    let Some(source) = sources.get(doc) else {
        panic!("no source text");
    };
    let store = document.store();
    let text = source.text();
    let stale: Vec<Arc<Comp>> = source
        .stale_keys()
        .filter_map(|key| store.get(key))
        .map(|comp| Arc::new(comp.clone()))
        .collect();
    let format = source.tree().language().format();
    let options = LoadOptions {
        format: Some(format),
        extension: None,
        imports: &[],
    };
    // Turtle: the declarations of the stale components still count, written where they stood (through the import
    // context Horned-OWL would ignore annotation properties, Horned-OWL repro 08; and the order of the triples
    // matters to it, repro 12).
    let mut readable = source.readable_text();
    if format == Format::Turtle {
        let keys: Vec<model::AxiomKey> = source.stale_keys().collect();
        insert_declarations(&mut readable, source, store, &keys);
    }
    let whole = || -> HashSet<Comp> {
        match model::load(readable.as_bytes(), &options) {
            Ok(parsed) => parsed
                .components
                .iter()
                .filter(|c| c.kind() != ComponentKind::DocIRI)
                .map(|c| (**c).clone())
                .collect(),
            Err(err) => panic!("the readable text does not read: {err}\n{readable}"),
        }
    };
    let mut expected: HashSet<Comp> = match format {
        // Turtle is read as a whole, with the stale components as context; RDF/XML as a whole, too.
        Format::Turtle | Format::RdfXml => whole(),
        // Manchester is read block by block, in the context of the whole text: a broken `DataProperty:` frame
        // still tells the other frames that its property is one (as the stale declarations do for Turtle). Where
        // nothing is broken, that is what Horned-OWL reads from the whole text.
        _ => {
            let blocks: HashSet<Comp> = source
                .read_blocks()
                .iter()
                .filter(|c| c.kind() != ComponentKind::DocIRI)
                .map(|c| (**c).clone())
                .collect();
            if source.broken().is_empty() {
                assert_eq!(
                    blocks,
                    whole(),
                    "block by block and as a whole differ\n{text}"
                );
            }
            blocks
        }
    };
    // The independent RDF reader numbers blank nodes anew. A label from that reader can name a different
    // individual than the same label in a stale component.
    let without_anonymous = |comp: &Comp| model::rdf::anonymous_names(comp).is_empty();
    expected.extend(
        stale
            .iter()
            .filter(|comp| without_anonymous(comp))
            .map(|comp| (**comp).clone()),
    );
    expected.retain(|c| c.kind() != ComponentKind::DocIRI);
    // A document has one ontology id: while the header is broken, its stale id stays, not the empty one the rest
    // of the text yields.
    if stale.iter().any(|c| c.kind() == ComponentKind::OntologyID) {
        expected.retain(|c| !model::is_empty_header(&c.component));
    }
    let actual: HashSet<Comp> = store
        .iter()
        .filter(|(key, c)| {
            c.kind() != ComponentKind::DocIRI
                && (source.stale(*key).is_none() || without_anonymous(c))
        })
        .map(|(_, c)| c.clone())
        .collect();
    let canonical = |set: &HashSet<Comp>| -> HashSet<Comp> {
        model::rdf::with_canonical_anonymous_names(set.iter())
            .into_iter()
            .collect()
    };
    let (actual, expected) = (canonical(&actual), canonical(&expected));
    if actual != expected {
        let missing: Vec<_> = expected.difference(&actual).collect();
        let extra: Vec<_> = actual.difference(&expected).collect();
        panic!(
            "model differs from the text\nmissing: {missing:#?}\nextra: {extra:#?}\ntext:\n{text}"
        );
    }

    // Every rejected statement is one Horned-OWL rejects: with it, the text does not read. The context is that of
    // the planner when it rejected the statement: the stale components, but not those of the statement itself
    // (with its own old declarations, a statement may read that does not without them). Manchester blocks are
    // rejected by reading them on their own, which is what counts; Horned-OWL may read the same text in
    // the whole document (`#` in an IRI), so there is nothing to check against.
    let rejected_to_check = match format {
        Format::Turtle => source.rejected(),
        _ => &[],
    };
    for rejected in rejected_to_check {
        let others: Vec<_> = source
            .rejected()
            .iter()
            .filter(|r| *r != rejected)
            .cloned()
            .collect();
        let without = LoadedSource::with_rejected(source.tree().clone(), &[], &others);
        let mut text = syntax::readable_text(source.text(), without.broken());
        let outside: Vec<model::AxiomKey> = source
            .stale_keys()
            .filter(|key| {
                source
                    .stale(*key)
                    .is_some_and(|b| b.range.end <= rejected.start || rejected.end <= b.range.start)
            })
            .collect();
        insert_declarations(&mut text, source, store, &outside);
        assert!(
            model::load(text.as_bytes(), &options).is_err(),
            "the rejected statement {rejected:?} reads\n{}",
            source.text()
        );
    }

    let comps: Vec<Arc<Comp>> = store.iter().map(|(_, c)| Arc::new(c.clone())).collect();
    let fresh = LoadedSource::with_rejected(source.tree().clone(), &comps, source.rejected());
    assert_eq!(
        fresh.broken(),
        source.broken(),
        "broken regions differ\n{text}"
    );
    let fresh = fresh.into_source_text(&comps, |c| store.find(c));
    assert_eq!(fresh.blocks(), source.blocks(), "blocks differ\n{text}");
    if let Err(err) = source.check_facts() {
        panic!("facts differ: {err}\n{text}");
    }
    assert_eq!(
        fresh.fingerprint(),
        source.fingerprint(),
        "fingerprints differ\n{text}"
    );
    for (key, comp) in store.iter() {
        if source.stale(key).is_some() {
            assert!(source.spans(key).is_empty(), "stale with spans: {comp:?}");
            continue;
        }
        assert_eq!(
            fresh.spans(key),
            source.spans(key),
            "spans of {comp:?} differ\n{text}"
        );
        assert_eq!(
            fresh.location(key),
            source.location(key),
            "location of {comp:?} differs\n{text}"
        );
    }
}
