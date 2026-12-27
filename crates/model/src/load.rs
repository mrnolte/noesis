//! Reading an ontology document through Horned-OWL.
//!
//! Loading is synchronous; resolver and API run it as a task. There is no network access: the resolver passes
//! already loaded imports through [`LoadOptions::imports`].

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Cursor, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use horned_owl::curie::Curie;
use horned_owl::error::{HornedError, Location};
use horned_owl::io::ParserConfiguration;
use horned_owl::io::rdf::reader::{
    BNode, ConcreteRDFOntology, IncompleteParse, OntologyParser, PosTriple, Term,
};
use horned_owl::model::{
    ArcAnnotatedComponent, ArcStr, Build, ComponentKind, Kinded, Literal, MutableOntology, Ontology,
};
use horned_owl::ontology::declaration_mapped::DeclarationMappedIndex;
use oxrdfio::RdfFormat;

use crate::file::FileState;
use crate::format::{Format, detect};
use crate::rdf::{self, Interner};
use crate::{Comp, Component};

/// UTF-8 encoding of U+FEFF.
const BOM: &[u8] = b"\xEF\xBB\xBF";

type RdfOntology = ConcreteRDFOntology<ArcStr, ArcAnnotatedComponent>;

/// Options for [`load`].
#[derive(Clone, Copy, Debug, Default)]
pub struct LoadOptions<'a> {
    /// The format to read; `None` detects it (see [`detect`]).
    pub format: Option<Format>,
    /// File extension without the dot, used as a hint for detection.
    pub extension: Option<&'a str>,
    /// Already loaded ontologies of the import closure. The RDF reader needs their declarations to map
    /// constructs that use imported entities (e.g. a restriction on an imported object property); the other
    /// readers do not use them.
    pub imports: &'a [&'a ParsedOntology],
}

/// What a reader of Horned-OWL gives, each component once and in the order of the text.
#[derive(Default)]
struct InTextOrder {
    list: Vec<Arc<Comp>>,
    seen: HashSet<Arc<Comp>>,
}

impl IntoIterator for InTextOrder {
    type Item = Comp;
    type IntoIter = std::iter::Map<std::vec::IntoIter<Arc<Comp>>, fn(Arc<Comp>) -> Comp>;

    fn into_iter(self) -> Self::IntoIter {
        self.list.into_iter().map(Arc::unwrap_or_clone)
    }
}

impl Ontology<ArcStr> for InTextOrder {
    type ComponentIter<'c> =
        std::iter::Map<std::slice::Iter<'c, Arc<Comp>>, fn(&'c Arc<Comp>) -> &'c Comp>;

    fn iter(&self) -> Self::ComponentIter<'_> {
        self.list.iter().map(|comp| &**comp)
    }
}

impl MutableOntology<ArcStr> for InTextOrder {
    fn insert<C: Into<Comp>>(&mut self, comp: C) -> bool {
        let comp = Arc::new(comp.into());
        let new = self.seen.insert(Arc::clone(&comp));
        if new {
            self.list.push(comp);
        }
        new
    }

    fn take(&mut self, comp: &Comp) -> Option<Comp> {
        self.seen.take(comp)?;
        let at = self.list.iter().position(|c| **c == *comp)?;
        Some(Arc::unwrap_or_clone(self.list.remove(at)))
    }
}

/// The result of reading one document.
#[derive(Clone, Debug)]
pub struct ParsedOntology {
    /// The format that was read.
    pub format: Format,
    /// All components (axioms, declarations, the ontology id, imports, ontology annotations), without duplicates and
    /// in the same order each time: that of the text, for RDF formats that of the components themselves, as their
    /// triples lie anywhere in it. The keys of a document follow this order.
    pub components: Vec<Arc<Comp>>,
    /// Prefix declarations as `(name, iri)` in document order; the default prefix has the name `""`. `None`
    /// for RDF formats, whose reader does not report them; they come from the syntax tree instead
    /// (`syntax::SyntaxTree::prefixes`, set by `commands::Writer::add_document_with_source`).
    pub prefixes: Option<Vec<(String, String)>>,
    /// Parts of an RDF document the reader could not map to OWL; always empty for other formats.
    pub unmapped: Unmapped,
    /// The state of the file the document was read from.
    pub file: FileState,
}

impl ParsedOntology {
    /// The IRIs the document imports, sorted and without duplicates.
    pub fn imports(&self) -> Vec<String> {
        let mut imports: Vec<String> = self
            .components
            .iter()
            .filter_map(|comp| match &comp.component {
                Component::Import(import) => Some(import.0.to_string()),
                _ => None,
            })
            .collect();
        imports.sort();
        imports.dedup();
        imports
    }

    /// The ontology IRI and the version IRI of the document, if it declares them.
    pub fn ontology_id(&self) -> (Option<String>, Option<String>) {
        self.components
            .iter()
            .find_map(|comp| match &comp.component {
                Component::OntologyID(id) => Some((
                    id.iri.as_ref().map(|iri| iri.to_string()),
                    id.viri.as_ref().map(|iri| iri.to_string()),
                )),
                _ => None,
            })
            .unwrap_or_default()
    }
}

/// Number of RDF parts Horned-OWL could not map to OWL, per category of its `IncompleteParse`.
///
/// The reader drops these silently, so they are counted here and logged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unmapped {
    /// Triples whose subject, predicate and object are all IRIs.
    pub simple: usize,
    /// Blank nodes (each with its triples) that are not part of a list.
    pub bnode: usize,
    /// RDF lists.
    pub bnode_seq: usize,
    /// Class expressions not connected to anything.
    pub class_expression: usize,
    /// Object property expressions not connected to anything.
    pub object_property_expression: usize,
    /// Data ranges not connected to anything.
    pub data_range: usize,
    /// SWRL atoms not connected to anything.
    pub atom: usize,
    /// Annotations not connected to anything.
    pub annotation: usize,
}

impl Unmapped {
    /// Whether everything was mapped.
    pub fn is_empty(&self) -> bool {
        *self == Unmapped::default()
    }

    /// How many parts were not mapped, of every kind together.
    fn count(&self) -> usize {
        let Unmapped {
            simple,
            annotation,
            bnode,
            bnode_seq,
            class_expression,
            object_property_expression,
            data_range,
            atom,
        } = *self;
        simple
            + annotation
            + bnode
            + bnode_seq
            + class_expression
            + object_property_expression
            + data_range
            + atom
    }

    fn from_incomplete(incomplete: &IncompleteParse<ArcStr>) -> Unmapped {
        Unmapped {
            simple: incomplete.simple.len(),
            bnode: incomplete.bnode.len(),
            bnode_seq: incomplete.bnode_seq.len(),
            class_expression: incomplete.class_expression.len(),
            object_property_expression: incomplete.object_property_expression.len(),
            data_range: incomplete.data_range.len(),
            atom: incomplete.atom.len(),
            annotation: incomplete.ann_map.len(),
        }
    }
}

/// Why a document could not be loaded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    /// Neither the content nor the extension tells the format.
    #[error("cannot tell the ontology format from the content or the file extension")]
    UnknownFormat,
    /// The reader rejected the document.
    #[error("{format}: {message}")]
    Parse {
        /// The format that was read.
        format: Format,
        /// The reader's message.
        message: String,
        /// Byte offset in the original input, if the reader reports one.
        offset: Option<u64>,
    },
    /// The reader panicked; a bug in Horned-OWL.
    #[error("the {format} reader failed unexpectedly: {message}")]
    ParserPanic {
        /// The format that was read.
        format: Format,
        /// The panic message, if it was a string.
        message: String,
    },
}

/// Reads one ontology document from `bytes`.
///
/// A leading UTF-8 byte order mark is ignored; [`ParsedOntology::file`] records it. Each call uses its own
/// interning table, so documents can be loaded in parallel.
pub fn load(bytes: &[u8], options: &LoadOptions<'_>) -> Result<ParsedOntology, LoadError> {
    let format = options
        .format
        .or_else(|| detect(bytes, options.extension))
        .ok_or(LoadError::UnknownFormat)?;
    let (body, skipped) = match bytes.strip_prefix(BOM) {
        Some(rest) => (rest, BOM.len() as u64),
        None => (bytes, 0),
    };
    let file = FileState::of(bytes);
    let parsed = catch_unwind(AssertUnwindSafe(|| {
        read(format, body, options.imports, file)
    }))
    .map_err(|payload| LoadError::ParserPanic {
        format,
        message: panic_message(payload.as_ref()),
    })?
    .map_err(|err| parse_error(format, &err, skipped))?;
    if !parsed.unmapped.is_empty() {
        logging::warn!(
            "parts of an RDF document map to no component",
            format = format,
            parts = parsed.unmapped.count()
        );
    }
    Ok(parsed)
}

/// Like [`load`], for an RDF/XML or Turtle document whose bytes are `pieces` one after the other, with the file
/// state `file` (a source text is a rope): Horned-OWL reads the pieces as they are, so the text is not
/// copied into one buffer while it loads. Other formats are [`LoadError::UnknownFormat`].
pub fn load_pieces<'a>(
    format: Format,
    pieces: impl Iterator<Item = &'a [u8]>,
    imports: &[&ParsedOntology],
    file: FileState,
) -> Result<ParsedOntology, LoadError> {
    let rdf_format = rdf_format(format).ok_or(LoadError::UnknownFormat)?;
    let skipped = if file.bom { BOM.len() } else { 0 };
    let mut input = Pieces {
        rest: pieces,
        current: &[],
        skip: skipped,
    };
    let skipped = skipped as u64;
    catch_unwind(AssertUnwindSafe(|| {
        read_rdf(rdf_format, &mut input, imports, file)
    }))
    .map_err(|payload| LoadError::ParserPanic {
        format,
        message: panic_message(payload.as_ref()),
    })?
    .map_err(|err| parse_error(format, &err, skipped))
}

/// Triples per chunk of [`HornedTriples`]: about 11 MB.
const CHUNK: usize = 1 << 16;

/// RDF triples converted during syntax evaluation to avoid retaining a second representation.
/// Fixed-size chunks avoid reallocating a large vector on each evaluation thread.
#[derive(Debug, Default)]
pub struct HornedTriples(Vec<Vec<PosTriple<ArcStr>>>);

impl HornedTriples {
    /// Converts `triple`, whose strings come from `interner`; the texts of a literal move.
    pub fn push(&mut self, interner: &mut Interner, triple: rdf::Triple) {
        let subject = horned_term(interner, triple.subject);
        let predicate = Term::Iri(interner.iri(&triple.predicate));
        let object = horned_term(interner, triple.object);
        let triple = interner.build().rdf_triple(subject, predicate, object);
        match self.0.last_mut() {
            Some(chunk) if chunk.len() < CHUNK => chunk.push(triple),
            _ => {
                let mut chunk = Vec::with_capacity(CHUNK);
                chunk.push(triple);
                self.0.push(chunk);
            }
        }
    }

    /// Each triple as text, in the order they were pushed: what tests compare.
    #[doc(hidden)]
    pub fn texts(&self) -> Vec<String> {
        self.0.iter().flatten().map(|t| format!("{t:?}")).collect()
    }

    /// The number of triples.
    pub fn len(&self) -> usize {
        self.0.iter().map(Vec::len).sum()
    }

    /// Whether there are no triples.
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Vec::is_empty)
    }

    /// Appends `other`, the triples of the part of a text after these, with the strings of `interner`, so that all
    /// share one interner.
    pub fn append(&mut self, interner: &mut Interner, other: HornedTriples) {
        for chunk in other.0 {
            for mut triple in chunk {
                for term in triple.triple_mut() {
                    match term {
                        Term::Iri(iri) => *iri = interner.iri(iri),
                        Term::Literal(Literal::Datatype { datatype_iri, .. }) => {
                            *datatype_iri = interner.iri(datatype_iri);
                        }
                        _ => {}
                    }
                }
                match self.0.last_mut() {
                    Some(last) if last.len() < CHUNK => last.push(triple),
                    _ => {
                        let mut fresh = Vec::with_capacity(CHUNK);
                        fresh.push(triple);
                        self.0.push(fresh);
                    }
                }
            }
        }
    }

    /// Renames the blank node `from` to `to` in the triples `range`, counted in the order they were pushed.
    pub fn rename_blank(&mut self, range: std::ops::Range<usize>, from: &str, to: &str) {
        let from = BNode::new(ArcStr::from(from));
        let to = ArcStr::from(to);
        for i in range {
            let Some(triple) = self.0.get_mut(i / CHUNK).and_then(|c| c.get_mut(i % CHUNK)) else {
                debug_assert!(false, "triple {i} out of {}", self.len());
                return;
            };
            for term in triple.triple_mut() {
                if matches!(term, Term::BNode(b) if *b == from) {
                    *term = Term::BNode(BNode::new(ArcStr::clone(&to)));
                }
            }
        }
    }
}

/// Like [`load_pieces`], for an RDF/XML or Turtle document whose RDF triples are `parts`, in text order, each with
/// the interner its strings come from: Horned-OWL maps them to OWL without parsing the text again, so an RDF text
/// is parsed once. The components hold the strings of the first interner; the other parts are freed one by one as they
/// join it. Other formats are [`LoadError::UnknownFormat`].
pub fn load_triples(
    format: Format,
    parts: Vec<(Interner, HornedTriples)>,
    imports: &[&ParsedOntology],
    file: FileState,
) -> Result<ParsedOntology, LoadError> {
    let rdf_format = rdf_format(format).ok_or(LoadError::UnknownFormat)?;
    let mut parts = parts.into_iter();
    let (mut interner, mut joined) = parts.next().unwrap_or_default();
    // Their strings become the first interner's, so that the components share them.
    for (own, other) in parts {
        drop(own);
        joined.append(&mut interner, other);
    }
    let total = joined.len();
    let mut triples = Vec::with_capacity(total);
    for chunk in joined.0 {
        triples.extend(chunk);
    }
    let build = interner.build();
    catch_unwind(AssertUnwindSafe(|| {
        let parser = OntologyParser::new(triples, ParserConfiguration::new(build));
        finish_rdf(rdf_format, parser, imports, file)
    }))
    .map_err(|payload| LoadError::ParserPanic {
        format,
        message: panic_message(payload.as_ref()),
    })?
    .map_err(|err| parse_error(format, &err, 0))
}

/// `term` as Horned-OWL's term; the texts of a literal move.
fn horned_term(interner: &mut Interner, term: rdf::Term) -> Term<ArcStr> {
    match term {
        rdf::Term::Iri(iri) => Term::Iri(interner.iri(&iri)),
        // Horned-OWL names the individual of a blank node `_:` and its label, as `rdf::anonymous_label` reads it.
        rdf::Term::Blank(label) | rdf::Term::Anonymous(label) => Term::BNode(BNode::new(label)),
        rdf::Term::Literal(literal) => {
            let rdf::Literal {
                value,
                datatype,
                language,
            } = *literal;
            Term::Literal(match language {
                // As oxrdfio gives them to Horned-OWL when it reads the text.
                Some(mut lang) => {
                    crate::reading::rdf_tag(&mut lang);
                    Literal::Language {
                        literal: value,
                        lang,
                    }
                }
                None if datatype == crate::vocab::XSD_STRING => Literal::Simple { literal: value },
                None => Literal::Datatype {
                    literal: value,
                    datatype_iri: interner.iri(&datatype),
                },
            })
        }
    }
}

/// Byte pieces read one after the other, the first `skip` bytes (a byte order mark) left out.
struct Pieces<'a, I: Iterator<Item = &'a [u8]>> {
    rest: I,
    current: &'a [u8],
    skip: usize,
}

impl<'a, I: Iterator<Item = &'a [u8]>> Read for Pieces<'a, I> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let available = self.fill_buf()?;
        let n = available.len().min(buf.len());
        buf[..n].copy_from_slice(&available[..n]);
        self.consume(n);
        Ok(n)
    }
}

impl<'a, I: Iterator<Item = &'a [u8]>> BufRead for Pieces<'a, I> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        while self.current.is_empty() || self.skip > 0 {
            if self.current.is_empty() {
                let Some(next) = self.rest.next() else {
                    break;
                };
                self.current = next;
            }
            let n = self.skip.min(self.current.len());
            self.current = &self.current[n..];
            self.skip -= n;
        }
        Ok(self.current)
    }

    fn consume(&mut self, amount: usize) {
        self.current = &self.current[amount.min(self.current.len())..];
    }
}

fn read(
    format: Format,
    body: &[u8],
    imports: &[&ParsedOntology],
    file: FileState,
) -> Result<ParsedOntology, HornedError> {
    let build = Build::new_arc();
    let config = ParserConfiguration::new(&build);
    let mut input = Cursor::new(body);
    let (ontology, prefixes): (InTextOrder, _) = match format {
        Format::Turtle => return read_rdf(RdfFormat::Turtle, &mut input, imports, file),
        Format::NTriples => return read_rdf(RdfFormat::NTriples, &mut input, imports, file),
        Format::RdfXml => return read_rdf(RdfFormat::RdfXml, &mut input, imports, file),
        Format::Manchester => horned_owl::io::omn::reader::read(input, config)?,
        Format::Functional => horned_owl::io::ofn::reader::read(&mut input, config)?,
        Format::OwlXml => horned_owl::io::owx::reader::read(&mut input, config)?,
        Format::Obo => horned_owl::io::obo::reader::read(&mut input, config)?,
    };
    let mut mappings: Vec<(String, String)> = prefixes
        .mappings()
        .map(|(name, iri)| (name.clone(), iri.clone()))
        .collect();
    // The OWL/XML reader keeps the default prefix apart from the named ones.
    if !mappings.iter().any(|(name, _)| name.is_empty())
        && let Ok(default) = prefixes.expand_curie(&Curie::new(None, ""))
    {
        mappings.insert(0, (String::new(), default));
    }
    Ok(ParsedOntology {
        format,
        components: ontology.list,
        prefixes: Some(mappings),
        unmapped: Unmapped::default(),
        file,
    })
}

/// The RDF syntax Horned-OWL reads `format` with, if it is an RDF format.
fn rdf_format(format: Format) -> Option<RdfFormat> {
    match format {
        Format::RdfXml => Some(RdfFormat::RdfXml),
        Format::Turtle => Some(RdfFormat::Turtle),
        Format::NTriples => Some(RdfFormat::NTriples),
        Format::Manchester | Format::Functional | Format::OwlXml | Format::Obo => None,
    }
}

/// Horned-OWL's staged RDF parse of the triples oxrdfio reads from `input`, with the declarations of `imports` as
/// import closure. Each blank node is labelled by the order it first comes in (`b1`, `b2`, …), so that the same text
/// reads to the same components, anonymous individuals included; a label of the text is not kept, as the reader
/// makes up labels for nodes without one that it does not tell apart from those.
fn read_rdf<R: BufRead>(
    rdf_format: RdfFormat,
    input: &mut R,
    imports: &[&ParsedOntology],
    file: FileState,
) -> Result<ParsedOntology, HornedError> {
    let mut interner = Interner::for_loading();
    let mut triples = HornedTriples::default();
    let mut labels: HashMap<String, Arc<str>> = HashMap::new();
    let mut term = |interner: &mut Interner, term: oxrdf::Term| -> rdf::Term {
        match term {
            oxrdf::Term::NamedNode(node) => rdf::Term::Iri(interner.intern(node.as_str())),
            oxrdf::Term::BlankNode(node) => {
                let next = labels.len() + 1;
                let label = labels
                    .entry(node.into_string())
                    .or_insert_with(|| Arc::from(format!("b{next}")));
                rdf::Term::Blank(Arc::clone(label))
            }
            oxrdf::Term::Literal(literal) => {
                let (value, datatype, language) = literal.destruct();
                rdf::Term::literal(match (datatype, language) {
                    (_, Some(language)) => rdf::Literal::with_language(value, &language),
                    (Some(datatype), None) => rdf::Literal::typed(value, datatype.into_string()),
                    (None, None) => rdf::Literal::simple(value),
                })
            }
        }
    };
    for quad in oxrdfio::RdfParser::from_format(rdf_format).for_reader(input) {
        let quad = quad.map_err(|err| {
            HornedError::ParserError(Box::new(err), horned_owl::error::Location::Unknown)
        })?;
        let subject = term(&mut interner, quad.subject.into());
        let object = term(&mut interner, quad.object);
        let predicate = interner.intern(quad.predicate.as_str());
        triples.push(
            &mut interner,
            rdf::Triple {
                subject,
                predicate,
                object,
            },
        );
    }
    let HornedTriples(chunks) = triples;
    let parser = OntologyParser::new(
        chunks.into_iter().flatten().collect(),
        ParserConfiguration::new(interner.build()),
    );
    finish_rdf(rdf_format, parser, imports, file)
}

/// The stages of Horned-OWL's RDF parse after the triples are there.
fn finish_rdf(
    rdf_format: RdfFormat,
    mut parser: OntologyParser<ArcStr, ArcAnnotatedComponent, RdfOntology, &Build<ArcStr>>,
    imports: &[&ParsedOntology],
    file: FileState,
) -> Result<ParsedOntology, HornedError> {
    parser.parse_imports()?;
    parser.parse_declarations()?;
    let context = declarations(imports);
    let index: &DeclarationMappedIndex<ArcStr, ArcAnnotatedComponent> = context.as_ref();
    parser.finish_parse(&[index])?;
    let (ontology, incomplete) = parser.parse()?;
    let mut components: Vec<Arc<Comp>> = ontology.into_iter().map(Arc::new).collect();
    // Equal ones do not occur, so an unstable sort gives one order.
    components.sort_unstable();
    Ok(ParsedOntology {
        format: match rdf_format {
            RdfFormat::RdfXml => Format::RdfXml,
            RdfFormat::NTriples => Format::NTriples,
            _ => Format::Turtle,
        },
        unmapped: Unmapped::from_incomplete(&incomplete),
        components,
        prefixes: None,
        file,
    })
}

/// One ontology holding the declarations of all `imports`; that is all the RDF reader looks up there.
fn declarations(imports: &[&ParsedOntology]) -> RdfOntology {
    let mut context = RdfOntology::default();
    for comp in imports.iter().flat_map(|o| &o.components) {
        if is_declaration(comp.kind()) {
            context.insert((**comp).clone());
        }
    }
    context
}

fn is_declaration(kind: ComponentKind) -> bool {
    matches!(
        kind,
        ComponentKind::DeclareClass
            | ComponentKind::DeclareObjectProperty
            | ComponentKind::DeclareDataProperty
            | ComponentKind::DeclareAnnotationProperty
            | ComponentKind::DeclareNamedIndividual
            | ComponentKind::DeclareDatatype
    )
}

fn parse_error(format: Format, err: &HornedError, skipped: u64) -> LoadError {
    let offset = match err {
        HornedError::ParserError(_, location) | HornedError::ValidityError(_, location) => {
            match location {
                Location::BytePosition(pos) => Some(*pos),
                Location::ByteSpan(span) => Some(span.start),
                Location::Unknown => None,
            }
        }
        _ => None,
    };
    LoadError::Parse {
        format,
        message: err.to_string(),
        offset: offset.map(|o| o + skipped),
    }
}

/// The message of a caught panic, if it was a string.
pub(crate) fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "no message".to_owned()
    }
}

/// Not in the reader's words, which quote the text.
impl logging::LogValue for LoadError {
    fn log(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::UnknownFormat => f.write_str("unknown format"),
            LoadError::Parse {
                format,
                offset: Some(offset),
                ..
            } => write!(f, "{format} does not read at byte {offset}"),
            LoadError::Parse { format, .. } => write!(f, "{format} does not read"),
            LoadError::ParserPanic { format, .. } => write!(f, "the {format} reader panicked"),
        }
    }
}
