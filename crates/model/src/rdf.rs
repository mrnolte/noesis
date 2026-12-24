//! The RDF triples of a component and structural keys for comparing triples with blank nodes, for mapping the
//! components of an RDF text to their spans.
//!
//! The syntax layer locates a component in a Turtle text by the triples it maps to (OWL 2 Mapping to RDF Graphs).
//! [`triples`] lets Horned-OWL's RDF writer produce them; [`triple_keys`] gives every triple a key that does not
//! depend on blank node labels, so triples written by Horned-OWL and triples read from the text compare equal
//! when they describe the same structure.
//!
//! The types here are plain data: nothing outside `model` sees Horned-OWL.

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::sync::Arc;

use horned_owl::error::HornedError;
use horned_owl::io::StreamComponent;
use horned_owl::io::rdf::writer::write_stream;
use horned_owl::model::{AnnotatedComponent, Build, Component, OntologyID};
use horned_pretty_rdf::{PLiteral, PNamedOrBlankNode, PTerm, PTriple, RdfFormatter};

use crate::vocab::{
    OWL_ANNOTATED_PROPERTY, OWL_ANNOTATED_SOURCE, OWL_ANNOTATED_TARGET, OWL_AXIOM,
    OWL_DISTINCT_MEMBERS, OWL_MEMBERS, RDF_FIRST, RDF_LANG_STRING, RDF_NIL, RDF_REST, RDF_TYPE,
    XSD_STRING,
};
use crate::{ArcStr, Comp, Iri};

/// Shares strings within one text evaluation, never across documents.
/// Loading uses Horned-OWL's `Build` so parsed components retain the same strings.
/// Other evaluations use a plain set to avoid maintaining `Build`'s ordered IRI cache.
#[derive(Debug, Default)]
pub struct Interner {
    /// Set for loading, or once an IRI is asked for.
    build: Option<Build<ArcStr>>,
    /// The IRIs of `build`, for lookups by hash rather than through its ordered cache.
    iris: HashSet<Iri>,
    /// The strings interned without `build`.
    strings: HashSet<Arc<str>>,
}

impl Interner {
    /// An interner whose strings are those of the components loaded from its triples.
    pub fn for_loading() -> Interner {
        Interner {
            build: Some(Build::new_arc()),
            ..Interner::default()
        }
    }

    /// The shared copy of `s`.
    pub fn intern(&mut self, s: &str) -> Arc<str> {
        if self.build.is_some() {
            return self.iri(s).underlying();
        }
        if let Some(shared) = self.strings.get(s) {
            return Arc::clone(shared);
        }
        let shared: Arc<str> = Arc::from(s);
        self.strings.insert(Arc::clone(&shared));
        shared
    }

    /// The IRI `s` with the shared copy of its string.
    pub(crate) fn iri(&mut self, s: &str) -> Iri {
        if let Some(iri) = self.iris.get(s) {
            return iri.clone();
        }
        let iri = self.build().iri(s);
        self.iris.insert(iri.clone());
        iri
    }

    /// The `Build` the IRIs come from.
    pub(crate) fn build(&mut self) -> &Build<ArcStr> {
        self.build.get_or_insert_with(Build::new_arc)
    }
}

/// The hash of a blank node reached again while its own hash is computed (a cycle).
const CYCLE: u64 = 0;

/// An RDF literal in normal form: the datatype is always set (`xsd:string` for a plain literal,
/// `rdf:langString` with a language tag).
///
/// The language tag keeps its spelling, so that a writer reproduces it (Horned-OWL compares tags as written);
/// [`triple_keys`] compares tags case-insensitively, as RDF does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Literal {
    /// The lexical form.
    pub value: String,
    /// The datatype IRI.
    pub datatype: String,
    /// The language tag as written, if any.
    pub language: Option<String>,
}

impl Hash for Literal {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.value.hash(state);
        self.datatype.hash(state);
        // Equal literals have equal hashes; tags that differ only in case hash equally (see `triple_keys`).
        self.language
            .as_ref()
            .map(|tag| tag.to_lowercase())
            .hash(state);
    }
}

impl Literal {
    /// A literal without datatype and language, i.e. an `xsd:string`.
    pub fn simple(value: impl Into<String>) -> Literal {
        Literal::typed(value, XSD_STRING)
    }

    /// A literal of `datatype`.
    pub fn typed(value: impl Into<String>, datatype: impl Into<String>) -> Literal {
        Literal {
            value: value.into(),
            datatype: datatype.into(),
            language: None,
        }
    }

    /// A literal with a language tag, kept as written.
    pub fn with_language(value: impl Into<String>, language: &str) -> Literal {
        Literal {
            value: value.into(),
            datatype: RDF_LANG_STRING.to_owned(),
            language: Some(language.to_owned()),
        }
    }
}

/// A node of an RDF triple.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Term {
    /// An absolute IRI; shared, so that the many triples of a large text with the same IRI hold it once.
    Iri(Arc<str>),
    /// A blank node with a label that is unique within one set of triples.
    Blank(Arc<str>),
    /// An anonymous individual by its label ([`anonymous_label`]): a blank node that, unlike a [`Term::Blank`],
    /// is one node in a whole document and counts as a name, like an IRI.
    Anonymous(Arc<str>),
    /// A literal; boxed, so that a term is as small as an IRI (the triple index of a large text holds
    /// millions).
    Literal(Box<Literal>),
}

impl Term {
    /// The IRI `iri` as a term.
    pub fn iri(iri: impl Into<Arc<str>>) -> Term {
        Term::Iri(iri.into())
    }

    /// The blank node `label` as a term.
    pub fn blank(label: impl Into<Arc<str>>) -> Term {
        Term::Blank(label.into())
    }

    /// Whether the term is the IRI `iri`.
    pub fn is_iri(&self, iri: &str) -> bool {
        matches!(self, Term::Iri(own) if **own == *iri)
    }

    /// The literal `literal` as a term.
    pub fn literal(literal: Literal) -> Term {
        Term::Literal(Box::new(literal))
    }
}

/// One RDF triple.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Triple {
    /// The subject: an IRI or a blank node.
    pub subject: Term,
    /// The predicate IRI.
    pub predicate: Arc<str>,
    /// The object.
    pub object: Term,
}

/// Why the triples of a component could not be produced.
#[derive(Debug, thiserror::Error)]
pub enum RdfError {
    /// The writer reported an error.
    #[error("Horned-OWL cannot write the component as RDF: {0}")]
    Horned(#[from] HornedError),
    /// The writer panicked, e.g. on an empty list (`ObjectOneOf()`, `HasKey` without properties).
    #[error("Horned-OWL cannot write the component as RDF: the writer failed unexpectedly: {0}")]
    Panic(String),
}

/// The triples Horned-OWL's RDF writer produces for `comp`, including the reification of its annotations.
///
/// `ontology` is the ontology IRI of the document; imports and ontology annotations have it as subject. Without
/// it they have no triples (an anonymous ontology). Blank node labels are unique within the result only.
pub fn triples(comp: &Arc<Comp>, ontology: Option<&Iri>) -> Result<Vec<Triple>, RdfError> {
    let needs_ontology = matches!(
        comp.component,
        Component::Import(_) | Component::OntologyAnnotation(_)
    );
    let mut items = Vec::with_capacity(2);
    // The writer takes the subject of imports and ontology annotations from an `OntologyID` it saw before; one
    // without version IRI adds exactly one triple, which is dropped again below.
    let header = match (needs_ontology, ontology) {
        (true, Some(iri)) => {
            let id = OntologyID {
                iri: Some(iri.clone()),
                viri: None,
            };
            items.push(Ok(StreamComponent::Component(Arc::new(
                AnnotatedComponent::from(Component::OntologyID(id)),
            ))));
            1
        }
        _ => 0,
    };
    // Each anonymous individual goes to the writer under a reserved label, so that it never falls together with
    // a blank node of the writer's own; the triples get it back as `Term::Anonymous`.
    let (comp, labels) = reserved_anonymous_names(comp);
    items.push(Ok(StreamComponent::Component(comp)));
    let mut collect = Collect(Vec::new());
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        write_stream(&mut collect, items.into_iter())
    }))
    .map_err(|payload| RdfError::Panic(crate::load::panic_message(payload.as_ref())))??;
    let restore = |term: Term| match term {
        Term::Blank(label) => match reserved_index(&label) {
            Some(i) => Term::Anonymous(Arc::clone(&labels[i])),
            None => Term::Blank(label),
        },
        other => other,
    };
    Ok(collect
        .0
        .into_iter()
        .skip(header)
        .map(|t| Triple {
            subject: restore(t.subject),
            predicate: t.predicate,
            object: restore(t.object),
        })
        .collect())
}

/// What reserved labels start with: a character no RDF syntax allows in a blank node label, so no label the
/// writer makes has it.
const RESERVED: char = '\u{1}';

fn reserved_index(label: &str) -> Option<usize> {
    label.strip_prefix(RESERVED)?.parse().ok()
}

/// `comp` with each of its anonymous individuals under a reserved label, and the labels ([`anonymous_label`]) in
/// the order of the reserved ones. A component without anonymous individuals is shared, not copied.
fn reserved_anonymous_names(comp: &Arc<Comp>) -> (Arc<Comp>, Vec<Arc<str>>) {
    #[derive(Default)]
    struct Reserve {
        index: HashMap<ArcStr, usize>,
        labels: Vec<Arc<str>>,
    }
    impl horned_owl::visitor::mutable::VisitMut<ArcStr> for Reserve {
        fn visit_anonymous_individual(
            &mut self,
            anon: &mut horned_owl::model::AnonymousIndividual<ArcStr>,
        ) {
            let next = self.index.len();
            let i = *self.index.entry(anon.0.clone()).or_insert_with(|| {
                self.labels.push(Arc::from(anonymous_label(&anon.0)));
                next
            });
            anon.0 = ArcStr::from(format!("{RESERVED}{i}"));
        }
    }
    if anonymous_names(comp).is_empty() {
        return (Arc::clone(comp), Vec::new());
    }
    let mut out = (**comp).clone();
    let mut walk = horned_owl::visitor::mutable::WalkMut::new(Reserve::default());
    walk.annotated_component(&mut out);
    let labels = walk.into_visit().labels;
    (Arc::new(out), labels)
}

/// What the labels proposed for the blank nodes without a label in the text of one statement are made from: a hash
/// of the statement and the bindings it is read with, so that they depend on it alone, not on other statements or on
/// which are read. A proposal is not yet a name: equal statements propose equal labels, and a text keeps its blank
/// nodes apart by numbering the later ones ([`numbered_label`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlankSeed([u8; 32]);

impl BlankSeed {
    /// The seed of the statement `text` whose IRIs are resolved with `bindings` (prefix or base, and IRI), sorted.
    pub fn of(text: &str, bindings: &[(String, String)]) -> BlankSeed {
        let mut hasher = blake3::Hasher::new();
        for (name, iri) in bindings {
            for part in [name, iri] {
                hasher.update(&(part.len() as u64).to_le_bytes());
                hasher.update(part.as_bytes());
            }
        }
        hasher.update(text.as_bytes());
        BlankSeed(*hasher.finalize().as_bytes())
    }

    /// The label proposed for the `ordinal`-th blank node without label of the statement, read from the local names
    /// of the `subject` of the statement and the `predicate` it is the object of, made unique by a short hash
    /// (`pizza1-hasTopping-3f2a9c1b`). A valid Turtle label and XML name. A label the statement uses already
    /// (`taken`: its labels in the text and its other proposals) is hashed again, so that the blank nodes of one
    /// statement stay apart.
    pub fn label(
        &self,
        ordinal: usize,
        subject: Option<&str>,
        predicate: Option<&str>,
        taken: &dyn Fn(&str) -> bool,
    ) -> String {
        let mut readable = String::new();
        for part in [subject, predicate]
            .into_iter()
            .flatten()
            .map(readable_part)
        {
            if !part.is_empty() {
                readable.push_str(&part);
                readable.push('-');
            }
        }
        if !readable.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            readable.insert_str(0, "anon-");
        }
        let mut attempt = 0u64;
        loop {
            let mut hasher = blake3::Hasher::new();
            hasher.update(&self.0);
            hasher.update(&(ordinal as u64).to_le_bytes());
            if attempt > 0 {
                hasher.update(&attempt.to_le_bytes());
            }
            let mut label = readable.clone();
            push_hex(&mut label, &hasher.finalize().as_bytes()[..4]);
            if !taken(&label) {
                return label;
            }
            attempt += 1;
        }
    }
}

/// The hashes by which a blank node label may be a proposal of [`BlankSeed::label`] or a numbered form of one
/// ([`numbered_label`]): its last 8 hex digits, and those of its base without a trailing `-n`. Two labels that share
/// none are neither equal proposals nor a proposal and one of its numbered forms.
pub fn proposal_keys(label: &str) -> impl Iterator<Item = u32> {
    let tail = |label: &str| -> Option<u32> {
        let (_, hex) = label.rsplit_once('-')?;
        if hex.len() != 8 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(hex, 16).ok()
    };
    let base = label
        .rsplit_once('-')
        .filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .map(|(base, _)| base);
    let own = tail(label);
    let of_base = base.and_then(tail).filter(|key| Some(*key) != own);
    own.into_iter().chain(of_base)
}

/// The first of `base-2`, `base-3`, … that is not `taken`: the label of another node of the same base.
pub fn numbered_label(base: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}-{n}");
        if !taken(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// `base` if it is not `taken`, else its first free [`numbered_label`].
pub fn free_label(base: &str, taken: &dyn Fn(&str) -> bool) -> String {
    if taken(base) {
        numbered_label(base, taken)
    } else {
        base.to_owned()
    }
}

/// Appends `bytes` to `out` in lower-case hex.
fn push_hex(out: &mut String, bytes: &[u8]) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0xf)]));
    }
}

/// The local name of `iri` (after the last `#`, `/` or `:`) in ASCII letters, digits and `_`, at most 24 of them.
fn readable_part(iri: &str) -> String {
    let local = iri.rsplit(['#', '/', ':']).next().unwrap_or(iri);
    local
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(24)
        .collect()
}

/// The label of the blank node of the anonymous individual `name`: the name without `_:`. Horned-OWL names the
/// individual of a blank node `_:` and its label; Functional Syntax and OWL/XML may name one without `_:`.
pub fn anonymous_label(name: &str) -> &str {
    name.strip_prefix("_:").unwrap_or(name)
}

/// The names of the anonymous individuals of `comp`, each once.
pub fn anonymous_names(comp: &Comp) -> HashSet<ArcStr> {
    #[derive(Default)]
    struct Names(HashSet<ArcStr>);
    impl horned_owl::visitor::immutable::Visit<ArcStr> for Names {
        fn visit_anonymous_individual(
            &mut self,
            anon: &horned_owl::model::AnonymousIndividual<ArcStr>,
        ) {
            self.0.insert(anon.0.clone());
        }
    }
    let mut walk = horned_owl::visitor::immutable::Walk::new(Names::default());
    walk.annotated_component(comp);
    walk.into_visit().0
}

/// The labels ([`anonymous_label`]) of the anonymous individuals of `components`: the blank nodes of their text
/// that are individuals, not structure.
pub fn anonymous_labels<'a>(
    components: impl IntoIterator<Item = &'a Arc<Comp>>,
) -> HashSet<Arc<str>> {
    components
        .into_iter()
        .flat_map(|c| anonymous_names(c))
        .map(|name| Arc::from(anonymous_label(&name)))
        .collect()
}

/// Whether a document of `format` can write `label` as it is: in Turtle and N-Triples as a blank node label, in
/// RDF/XML as an `rdf:nodeID`. The other formats write the name of an anonymous individual through Horned-OWL.
pub fn label_fits(format: crate::Format, label: &str) -> bool {
    match format {
        crate::Format::Turtle | crate::Format::NTriples => {
            !label.is_empty() && crate::prefixes::is_local_name(label)
        }
        crate::Format::RdfXml => crate::owlapi::is_ncname(label),
        _ => true,
    }
}

/// A label every format can write in place of the anonymous individual `label`: its ASCII letters, digits, `_` and
/// `-` and a short hash of it (`x-3f2a9c1b07d4e65a`, `anon-1x-…`), the same for the same label and different for
/// different ones.
pub fn portable_label(label: &str) -> String {
    let mut out: String = label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(24)
        .collect();
    if !out.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        out.insert_str(0, "anon-");
    }
    out.push('-');
    push_hex(&mut out, &blake3::hash(label.as_bytes()).as_bytes()[..8]);
    out
}

/// `comp` with each anonymous individual whose label ([`anonymous_label`]) `rename` maps under the new label, its
/// name keeping whether it starts with `_:`; `None` if `rename` maps none.
pub fn rename_anonymous(comp: &Comp, rename: &dyn Fn(&str) -> Option<String>) -> Option<Comp> {
    struct Rename<'a> {
        rename: &'a dyn Fn(&str) -> Option<String>,
        changed: bool,
    }
    impl horned_owl::visitor::mutable::VisitMut<ArcStr> for Rename<'_> {
        fn visit_anonymous_individual(
            &mut self,
            anon: &mut horned_owl::model::AnonymousIndividual<ArcStr>,
        ) {
            if let Some(label) = (self.rename)(anonymous_label(&anon.0)) {
                let prefix = if anon.0.starts_with("_:") { "_:" } else { "" };
                anon.0 = ArcStr::from(format!("{prefix}{label}"));
                self.changed = true;
            }
        }
    }
    if anonymous_names(comp).is_empty() {
        return None;
    }
    let mut out = comp.clone();
    let mut walk = horned_owl::visitor::mutable::WalkMut::new(Rename {
        rename,
        changed: false,
    });
    walk.annotated_component(&mut out);
    walk.into_visit().changed.then_some(out)
}

/// `comp` with each anonymous individual named `_:` and its label: the name a reader gives the blank node it is
/// written as. Names that differ only in the `_:` compare equal; different individuals stay different.
pub fn with_normal_anonymous_names(comp: &Comp) -> Comp {
    struct Normal;
    impl horned_owl::visitor::mutable::VisitMut<ArcStr> for Normal {
        fn visit_anonymous_individual(
            &mut self,
            anon: &mut horned_owl::model::AnonymousIndividual<ArcStr>,
        ) {
            if !anon.0.starts_with("_:") {
                anon.0 = ArcStr::from(format!("_:{}", anon.0));
            }
        }
    }
    let mut out = comp.clone();
    horned_owl::visitor::mutable::WalkMut::new(Normal).annotated_component(&mut out);
    out
}

/// `comps` with their anonymous individuals under names that depend only on what the components say about them
/// (`_:c0`, `_:c1`, …): two sets read from the same text by different readers, which name blank nodes differently,
/// compare equal. Individuals [`anonymous_colors`] does not tell apart are taken for alike in the whole set, so either
/// order gives the same components.
pub fn with_canonical_anonymous_names<'a>(comps: impl IntoIterator<Item = &'a Comp>) -> Vec<Comp> {
    let comps: Vec<&Comp> = comps.into_iter().collect();
    let mut names: Vec<(u64, ArcStr)> = anonymous_colors(&comps)
        .into_iter()
        .map(|(name, color)| (color, name))
        .collect();
    names.sort();
    let canonical: HashMap<ArcStr, ArcStr> = names
        .into_iter()
        .enumerate()
        .map(|(i, (_, name))| (name, ArcStr::from(format!("_:c{i}"))))
        .collect();
    comps
        .iter()
        .map(|c| with_anonymous_names(c, &|name| canonical.get(name).cloned()))
        .collect()
}

/// The components of `comps` that `read` does not hold, in order. The names of anonymous individuals count for
/// nothing, only which components are about the same one ([`anonymous_colors`]); a component that differs from
/// another only in the individual must be there as often.
pub fn missing_from<'a>(comps: &[&'a Comp], read: &[&Comp]) -> Vec<&'a Comp> {
    let known: HashSet<&Comp> = read.iter().copied().collect();
    let lost: Vec<&Comp> = comps
        .iter()
        .copied()
        .filter(|c| !known.contains(c))
        .collect();
    let anonymous = |c: &&Comp| !anonymous_names(c).is_empty();
    if !lost.iter().any(anonymous) {
        return lost;
    }
    let ours: Vec<&Comp> = comps.iter().copied().filter(anonymous).collect();
    let theirs: Vec<&Comp> = read.iter().copied().filter(anonymous).collect();
    let blank = |_: &ArcStr| Some(ArcStr::from("_:"));
    // A component that is lost changes what is said about its individuals: compared without them first, so that it
    // alone counts as lost, not every component about them.
    let mut missing = not_counted(&ours, &blank, &theirs, &blank);
    if missing.is_empty() {
        let (our, their) = (anonymous_colors(&ours), anonymous_colors(&theirs));
        let color = |colors: &HashMap<ArcStr, u64>, name: &ArcStr| {
            colors.get(name).map(|c| ArcStr::from(format!("_:{c}")))
        };
        missing = not_counted(&ours, &|n| color(&our, n), &theirs, &|n| color(&their, n));
    }
    let missing: HashSet<&Comp> = missing.into_iter().collect();
    comps
        .iter()
        .copied()
        .filter(|c| missing.contains(c) || (!known.contains(c) && !anonymous(c)))
        .collect()
}

/// Gives the name an anonymous individual gets for its name; `None`: it keeps it.
type Names<'a> = &'a dyn Fn(&ArcStr) -> Option<ArcStr>;

/// The components of `comps`, with the names `ours` gives, that `read`, with those of `theirs`, holds less often.
fn not_counted<'a>(
    comps: &[&'a Comp],
    ours: Names<'_>,
    read: &[&Comp],
    theirs: Names<'_>,
) -> Vec<&'a Comp> {
    let mut left: HashMap<Comp, usize> = HashMap::new();
    for comp in read {
        *left.entry(with_anonymous_names(comp, theirs)).or_default() += 1;
    }
    comps
        .iter()
        .copied()
        .filter(
            |comp| match left.get_mut(&with_anonymous_names(comp, ours)) {
                Some(count) if *count > 0 => {
                    *count -= 1;
                    false
                }
                _ => true,
            },
        )
        .collect()
}

/// `comp` with the names `names` gives for its anonymous individuals.
fn with_anonymous_names(comp: &Comp, names: Names<'_>) -> Comp {
    struct Rename<'n>(Names<'n>);
    impl horned_owl::visitor::mutable::VisitMut<ArcStr> for Rename<'_> {
        fn visit_anonymous_individual(
            &mut self,
            anon: &mut horned_owl::model::AnonymousIndividual<ArcStr>,
        ) {
            if let Some(name) = (self.0)(&anon.0) {
                anon.0 = name;
            }
        }
    }
    let mut out = comp.clone();
    horned_owl::visitor::mutable::WalkMut::new(Rename(names)).annotated_component(&mut out);
    out
}

/// How far from an individual its neighbours count in [`anonymous_colors`].
const COLOR_ROUNDS: usize = 4;

/// A number for each anonymous individual of `comps` that depends only on what they say about it, not on its name:
/// on the components that mention it, refined [`COLOR_ROUNDS`] times by the numbers of the individuals beside it.
/// Takes time in proportion to the size of each component times the individuals it mentions: for one
/// `DifferentIndividuals` of n anonymous individuals, n².
fn anonymous_colors(comps: &[&Comp]) -> HashMap<ArcStr, u64> {
    let mentions: Vec<(&Comp, Vec<ArcStr>)> = comps
        .iter()
        .map(|comp| (*comp, anonymous_names(comp).into_iter().collect::<Vec<_>>()))
        .filter(|(_, names)| !names.is_empty())
        .collect();
    let mut colors: HashMap<ArcStr, u64> = HashMap::new();
    for _ in 0..COLOR_ROUNDS {
        let mut said: HashMap<ArcStr, Vec<u64>> = HashMap::new();
        for (comp, names) in &mentions {
            for name in names {
                let marked = with_anonymous_names(comp, &|other| {
                    let mark = if other == name { "@" } else { "#" };
                    let color = colors.get(other).copied().unwrap_or(0);
                    Some(ArcStr::from(format!("{mark}{color}")))
                });
                let mut hasher = DefaultHasher::new();
                marked.hash(&mut hasher);
                said.entry(name.clone()).or_default().push(hasher.finish());
            }
        }
        colors = said
            .into_iter()
            .map(|(name, mut said)| {
                said.sort_unstable();
                let mut hasher = DefaultHasher::new();
                said.hash(&mut hasher);
                (name, hasher.finish())
            })
            .collect();
    }
    colors
}

/// Whether `comp` has triples of its own to read back: not the ontology id, which heads the triples, and not a
/// component that says nothing.
pub fn has_own_triples(comp: &Comp) -> bool {
    !crate::says_nothing(comp) && !matches!(comp.component, Component::OntologyID(_))
}

/// What the [`triples`] of `comps` read back as ([`read_back`]) if that is not `comps` again, each as often,
/// anonymous individuals compared by [`with_normal_anonymous_names`]; `None` if RDF holds `comps` as they are.
pub fn reads_differently(
    comps: &[Arc<Comp>],
    ontology: Option<&Iri>,
) -> Result<Option<Vec<Arc<Comp>>>, ReadBackError> {
    let read = read_back(comps, ontology)?;
    let counted = |cs: &[Arc<Comp>]| -> HashMap<Comp, usize> {
        let mut counts = HashMap::new();
        for c in cs {
            *counts.entry(with_normal_anonymous_names(c)).or_insert(0) += 1;
        }
        counts
    };
    Ok((counted(&read) != counted(comps)).then_some(read))
}

/// Why [`read_back`] could not read.
#[derive(Debug, thiserror::Error)]
pub enum ReadBackError {
    /// A component has no triples.
    #[error(transparent)]
    Write(#[from] RdfError),
    /// Horned-OWL does not read the triples.
    #[error(transparent)]
    Read(#[from] crate::LoadError),
}

/// The components Horned-OWL reads from the [`triples`] of `comps` written together, each triple once, the blank
/// nodes of structure apart per component and each anonymous individual one node for all: what an RDF text holding
/// exactly these triples reads as. The declarations the reading
/// needs come from `comps` themselves, so that the result shows the RDF form alone, not where entities are declared;
/// they and the ontology id are left out of the result.
pub fn read_back(
    comps: &[Arc<Comp>],
    ontology: Option<&Iri>,
) -> Result<Vec<Arc<Comp>>, ReadBackError> {
    let needed = crate::declarations::used_entities(comps.iter().map(|c| &**c));
    let context: Vec<Arc<Comp>> = crate::declarations::declarations(&needed)
        .into_iter()
        .map(Arc::new)
        .collect();
    let mut interner = Interner::for_loading();
    let mut horned = crate::load::HornedTriples::default();
    let mut seen: HashSet<Triple> = HashSet::new();
    let apart = |n: usize, term: Term| match term {
        Term::Blank(label) => Term::blank(format!("c{n}_{label}")),
        other => other,
    };
    let mut header = Vec::new();
    if let Some(iri) = ontology {
        header.push(Arc::new(AnnotatedComponent::from(Component::OntologyID(
            OntologyID {
                iri: Some(iri.clone()),
                viri: None,
            },
        ))));
    }
    for (n, comp) in header.iter().chain(&context).chain(comps).enumerate() {
        for triple in triples(comp, ontology)? {
            let triple = Triple {
                subject: apart(n, triple.subject),
                predicate: triple.predicate,
                object: apart(n, triple.object),
            };
            if seen.insert(triple.clone()) {
                horned.push(&mut interner, triple);
            }
        }
    }
    let file = crate::FileState::of_chunks(std::iter::empty());
    let parsed =
        crate::load::load_triples(crate::Format::Turtle, vec![(interner, horned)], &[], file)?;
    let own: HashSet<&Arc<Comp>> = comps.iter().collect();
    let context: HashSet<&Arc<Comp>> = context.iter().filter(|c| !own.contains(c)).collect();
    Ok(parsed
        .components
        .into_iter()
        .filter(|c| !context.contains(c) && !matches!(c.component, Component::OntologyID(_)))
        .collect())
}

/// Binary predicates of n-ary axioms and the class of their list form (OWL 2 Mapping to RDF, table 1).
const NARY: [(&str, &str); 3] = [
    (
        crate::owl!("disjointWith"),
        crate::owl!("AllDisjointClasses"),
    ),
    (crate::owl!("differentFrom"), crate::owl!("AllDifferent")),
    (
        crate::owl!("propertyDisjointWith"),
        crate::owl!("AllDisjointProperties"),
    ),
];

/// The list form of a two-operand `DisjointClasses`, `DifferentIndividuals` or `Disjoint*Properties` whose
/// [`triples`] are the binary form (`x owl:disjointWith y`): `_:n a owl:AllDisjointClasses ; owl:members (x y)`,
/// with the annotations directly on `_:n` instead of a reification. Both forms are valid RDF of the same axiom;
/// Horned-OWL writes the binary one. `None` for other triples.
pub fn list_form(triples: &[Triple]) -> Option<Vec<Triple>> {
    let root_indices = roots(triples);
    let (index, class) = root_indices.iter().find_map(|&i| {
        let (_, class) = NARY.iter().find(|(p, _)| **p == *triples[i].predicate)?;
        Some((i, *class))
    })?;
    let binary = &triples[index];
    let reification: Option<&Term> = triples
        .iter()
        .filter(|r| *r.predicate == *RDF_TYPE && r.object.is_iri(OWL_AXIOM))
        .map(|r| &r.subject)
        .find(|r| {
            triples
                .iter()
                .any(|t| &t.subject == *r && *t.predicate == *OWL_ANNOTATED_SOURCE)
        });
    let used: HashSet<&str> = triples
        .iter()
        .flat_map(|t| [&t.subject, &t.object])
        .filter_map(|t| match t {
            Term::Blank(label) => Some(&**label),
            _ => None,
        })
        .collect();
    let fresh = |n: usize| {
        let mut label = format!("list{n}");
        while used.contains(label.as_str()) {
            label.push('_');
        }
        Term::blank(label)
    };
    let (node, first, second) = (fresh(0), fresh(1), fresh(2));
    let triple = |subject: &Term, predicate: &str, object: Term| Triple {
        subject: subject.clone(),
        predicate: predicate.into(),
        object,
    };
    let mut out = vec![
        triple(&node, RDF_TYPE, Term::iri(class)),
        triple(&node, OWL_MEMBERS, first.clone()),
        triple(&first, RDF_FIRST, binary.subject.clone()),
        triple(&first, RDF_REST, second.clone()),
        triple(&second, RDF_FIRST, binary.object.clone()),
        triple(&second, RDF_REST, Term::iri(RDF_NIL)),
    ];
    for (i, t) in triples.iter().enumerate() {
        if i == index {
            continue;
        }
        match reification {
            Some(r) if &t.subject == r => {
                let structural = *t.predicate == *OWL_ANNOTATED_SOURCE
                    || *t.predicate == *OWL_ANNOTATED_PROPERTY
                    || *t.predicate == *OWL_ANNOTATED_TARGET
                    || (*t.predicate == *RDF_TYPE && t.object.is_iri(OWL_AXIOM));
                if !structural {
                    out.push(Triple {
                        subject: node.clone(),
                        ..t.clone()
                    });
                }
            }
            _ => out.push(t.clone()),
        }
    }
    Some(out)
}

const SWRL_IMP: &str = "http://www.w3.org/2003/11/swrl#Imp";
const SWRL_BODY: &str = "http://www.w3.org/2003/11/swrl#body";
const SWRL_HEAD: &str = "http://www.w3.org/2003/11/swrl#head";
const SWRL_ATOM_LIST: &str = "http://www.w3.org/2003/11/swrl#AtomList";

/// The form of a SWRL rule's [`triples`] that the OWL API writes: the annotations directly on the `swrl:Imp` node
/// instead of an `owl:Axiom` reification of it, and every cell of the body and head lists typed `swrl:AtomList`
/// (Horned-OWL types only the first). Both forms read to the same rule. `None` for other triples, or if the triples
/// are in that form already.
pub fn rule_form(triples: &[Triple]) -> Option<Vec<Triple>> {
    let imp_type = Term::iri(SWRL_IMP);
    let imp = &triples
        .iter()
        .find(|t| *t.predicate == *RDF_TYPE && t.object == imp_type)?
        .subject;
    let axiom = Term::iri(OWL_AXIOM);
    let reification: Option<&Term> = triples
        .iter()
        .filter(|t| *t.predicate == *OWL_ANNOTATED_SOURCE && &t.object == imp)
        .map(|t| &t.subject)
        .find(|r| {
            triples
                .iter()
                .any(|t| &t.subject == *r && *t.predicate == *RDF_TYPE && t.object == axiom)
        });
    let atom_list = Term::iri(SWRL_ATOM_LIST);
    let mut untyped: Vec<Term> = Vec::new();
    for list in triples
        .iter()
        .filter(|t| &t.subject == imp && (*t.predicate == *SWRL_BODY || *t.predicate == *SWRL_HEAD))
    {
        let mut cell = &list.object;
        let mut seen: HashSet<&Term> = HashSet::new();
        while matches!(cell, Term::Blank(_)) && seen.insert(cell) {
            let typed = triples
                .iter()
                .any(|t| &t.subject == cell && *t.predicate == *RDF_TYPE && t.object == atom_list);
            if !typed && !untyped.contains(cell) {
                untyped.push(cell.clone());
            }
            match triples
                .iter()
                .find(|t| &t.subject == cell && *t.predicate == *RDF_REST)
            {
                Some(rest) => cell = &rest.object,
                None => break,
            }
        }
    }
    if reification.is_none() && untyped.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(triples.len() + untyped.len());
    for t in triples {
        match reification {
            Some(r) if &t.subject == r => {
                let structural = *t.predicate == *OWL_ANNOTATED_SOURCE
                    || *t.predicate == *OWL_ANNOTATED_PROPERTY
                    || *t.predicate == *OWL_ANNOTATED_TARGET
                    || (*t.predicate == *RDF_TYPE && t.object == axiom);
                if !structural {
                    out.push(Triple {
                        subject: imp.clone(),
                        ..t.clone()
                    });
                }
            }
            _ => out.push(t.clone()),
        }
    }
    for cell in untyped {
        out.push(Triple {
            subject: cell,
            predicate: RDF_TYPE.into(),
            object: atom_list.clone(),
        });
    }
    Some(out)
}

/// The ontology IRI of the first `OntologyID` among `components`, the subject of imports and ontology
/// annotations in [`triples`].
pub fn ontology_iri<'a>(components: impl IntoIterator<Item = &'a Arc<Comp>>) -> Option<Iri> {
    components
        .into_iter()
        .find_map(|comp| match &comp.component {
            Component::OntologyID(id) => id.iri.clone(),
            _ => None,
        })
}

/// Collects the triples the writer formats.
struct Collect(Vec<Triple>);

impl RdfFormatter<ArcStr, io::Sink> for &mut Collect {
    fn format(&mut self, triple: PTriple<ArcStr>) -> Result<(), io::Error> {
        self.0.push(Triple {
            subject: match &triple.subject {
                PNamedOrBlankNode::NamedNode(node) => Term::Iri(Arc::clone(&node.iri)),
                PNamedOrBlankNode::BlankNode(node) => Term::Blank(Arc::clone(&node.id)),
            },
            predicate: Arc::clone(&triple.predicate.iri),
            object: match &triple.object {
                PTerm::NamedNode(node) => Term::Iri(Arc::clone(&node.iri)),
                PTerm::BlankNode(node) => Term::Blank(Arc::clone(&node.id)),
                PTerm::Literal(PLiteral::Simple { value }) => {
                    Term::literal(Literal::simple(value.as_ref()))
                }
                PTerm::Literal(PLiteral::LanguageTaggedString { value, language }) => {
                    Term::literal(Literal::with_language(value.as_ref(), language))
                }
                PTerm::Literal(PLiteral::Typed { value, datatype }) => {
                    Term::literal(Literal::typed(value.as_ref(), datatype.iri.as_ref()))
                }
            },
        });
        Ok(())
    }

    fn finish(self) -> Result<io::Sink, io::Error> {
        Ok(io::sink())
    }
}

/// A key of a triple that ignores blank node labels.
///
/// IRIs and literals count as themselves; a blank node counts as the multiset of the keys of its outgoing triples
/// (predicate and object, recursively). Two triples get the same key when they have the same structure. The key
/// is a 64-bit hash, so collisions remain possible. It is not a graph-isomorphism proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TripleKey(u64);

/// The structural key of every triple in `triples`, in the same order.
///
/// Blank nodes are described by all their triples in the slice, so the keys of a part of a graph equal those in
/// the whole graph only if its blank nodes have no further triples there. `owl:distinctMembers` counts as
/// `owl:members`.
pub fn triple_keys<T: Borrow<Triple>>(triples: &[T]) -> Vec<TripleKey> {
    let mut graph = Graph::new(triples);
    triples
        .iter()
        .map(|t| {
            let t = t.borrow();
            let subject = graph.term_hash(&t.subject);
            let object = graph.term_hash(&t.object);
            let mut h = DefaultHasher::new();
            (subject, normal_predicate(&t.predicate), object).hash(&mut h);
            TripleKey(h.finish())
        })
        .collect()
}

/// The indices of the root triples of `triples`: those whose subject is an IRI or a blank node that is no object
/// in `triples`. Every other triple hangs below a root through blank nodes.
pub fn roots(triples: &[Triple]) -> Vec<usize> {
    let objects: HashSet<&Term> = triples
        .iter()
        .map(|t| &t.object)
        .filter(|o| matches!(o, Term::Blank(_)))
        .collect();
    triples
        .iter()
        .enumerate()
        .filter(|(_, t)| !matches!(t.subject, Term::Blank(_)) || !objects.contains(&t.subject))
        .map(|(i, _)| i)
        .collect()
}

fn normal_predicate(predicate: &str) -> &str {
    if predicate == OWL_DISTINCT_MEMBERS {
        OWL_MEMBERS
    } else {
        predicate
    }
}

/// Outgoing edges of the blank nodes of a slice of triples, with memoized hashes.
struct Graph<'a> {
    out: HashMap<&'a str, Vec<(&'a str, &'a Term)>>,
    memo: HashMap<&'a str, u64>,
}

impl<'a> Graph<'a> {
    fn new<T: Borrow<Triple>>(triples: &'a [T]) -> Graph<'a> {
        let mut out: HashMap<&str, Vec<(&str, &Term)>> = HashMap::new();
        for t in triples {
            let t = t.borrow();
            if let Term::Blank(label) = &t.subject {
                out.entry(&**label)
                    .or_default()
                    .push((normal_predicate(&t.predicate), &t.object));
            }
        }
        Graph {
            out,
            memo: HashMap::new(),
        }
    }

    /// The hash of `term`; a blank node is hashed bottom-up without recursion, so long RDF lists cannot overflow
    /// the stack. A blank node that is reached again while its own hash is computed (a cycle, which OWL does not
    /// produce) counts as a constant.
    fn term_hash(&mut self, term: &'a Term) -> u64 {
        let Term::Blank(label) = term else {
            let mut h = DefaultHasher::new();
            term.hash(&mut h);
            return h.finish();
        };
        if let Some(&hash) = self.memo.get(&**label) {
            return hash;
        }
        let out = &self.out;
        let memo = &mut self.memo;
        let mut open: HashSet<&str> = HashSet::from([&**label]);
        let mut stack: Vec<(&str, usize)> = vec![(&**label, 0)];
        while let Some((node, next)) = stack.last_mut() {
            let edges = out.get(*node).map_or(&[][..], Vec::as_slice);
            if let Some((_, object)) = edges.get(*next) {
                *next += 1;
                if let Term::Blank(child) = object
                    && !memo.contains_key(&**child)
                    && open.insert(&**child)
                {
                    stack.push((&**child, 0));
                }
                continue;
            }
            let mut parts: Vec<u64> = edges
                .iter()
                .map(|(predicate, object)| {
                    let object = match object {
                        Term::Blank(child) => memo.get(&**child).copied().unwrap_or(CYCLE),
                        other => {
                            let mut h = DefaultHasher::new();
                            other.hash(&mut h);
                            h.finish()
                        }
                    };
                    let mut h = DefaultHasher::new();
                    (predicate, object).hash(&mut h);
                    h.finish()
                })
                .collect();
            parts.sort_unstable();
            let mut h = DefaultHasher::new();
            ("blank", parts).hash(&mut h);
            let node = *node;
            memo.insert(node, h.finish());
            stack.pop();
        }
        memo.get(&**label).copied().unwrap_or(CYCLE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iri(s: &str) -> Term {
        Term::iri(format!("http://e/{s}"))
    }

    fn blank(s: &str) -> Term {
        Term::blank(s)
    }

    fn t(subject: Term, predicate: &str, object: Term) -> Triple {
        Triple {
            subject,
            predicate: format!("http://e/{predicate}").into(),
            object,
        }
    }

    #[test]
    fn keys_ignore_blank_node_labels() {
        let a = [
            t(iri("A"), "sub", blank("x")),
            t(blank("x"), "on", iri("p")),
            t(blank("x"), "some", iri("B")),
        ];
        let b = [
            t(blank("y1"), "some", iri("B")),
            t(iri("A"), "sub", blank("y1")),
            t(blank("y1"), "on", iri("p")),
        ];
        assert_eq!(triple_keys(&a)[0], triple_keys(&b)[1]);
        let c = [
            t(iri("A"), "sub", blank("x")),
            t(blank("x"), "on", iri("p")),
            t(blank("x"), "some", iri("C")),
        ];
        assert_ne!(triple_keys(&a)[0], triple_keys(&c)[0]);
    }

    #[test]
    fn roots_are_iri_subjects_and_unreferenced_blank_nodes() {
        let ts = [
            t(blank("r"), "type", iri("AllDisjoint")),
            t(blank("r"), "members", blank("l")),
            t(blank("l"), "first", iri("A")),
            t(iri("A"), "label", Term::literal(Literal::simple("a"))),
        ];
        assert_eq!(roots(&ts), vec![0, 1, 3]);
    }

    #[test]
    fn literals_are_normalized() {
        assert_eq!(Literal::simple("x"), Literal::typed("x", XSD_STRING));
        assert_eq!(
            Literal::with_language("x", "de-CH").language.as_deref(),
            Some("de-CH")
        );
        let tagged = |tag: &str| {
            [t(
                iri("s"),
                "p",
                Term::literal(Literal::with_language("x", tag)),
            )]
        };
        assert_eq!(triple_keys(&tagged("de-CH")), triple_keys(&tagged("de-ch")));
    }

    #[test]
    fn cycles_terminate() {
        let ts = [
            t(blank("a"), "p", blank("b")),
            t(blank("b"), "p", blank("a")),
        ];
        assert_eq!(triple_keys(&ts).len(), 2);
    }

    #[test]
    fn long_lists_do_not_overflow_the_stack() {
        let n = 200_000;
        let mut ts: Vec<Triple> = (0..n)
            .map(|i| {
                t(
                    blank(&format!("l{i}")),
                    "rest",
                    blank(&format!("l{}", i + 1)),
                )
            })
            .collect();
        ts.push(t(iri("A"), "list", blank("l0")));
        let keys = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || triple_keys(&ts))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(keys.len(), n + 1);
    }

    #[test]
    fn imports_take_the_ontology_iri_as_subject() {
        use horned_owl::model::{Build, Import};

        let build = Build::new_arc();
        let ontology = build.iri("http://e/o");
        let import: Comp = Component::Import(Import(build.iri("http://e/other"))).into();
        let import = Arc::new(import);
        assert_eq!(
            triples(&import, Some(&ontology)).unwrap(),
            vec![Triple {
                subject: Term::iri("http://e/o"),
                predicate: "http://www.w3.org/2002/07/owl#imports".into(),
                object: Term::iri("http://e/other"),
            }]
        );
        assert_eq!(triples(&import, None).unwrap(), vec![]);
    }

    fn root_keys(triples: &[Triple]) -> Vec<TripleKey> {
        let keys = triple_keys(triples);
        let mut out: Vec<TripleKey> = roots(triples).into_iter().map(|i| keys[i]).collect();
        out.sort_unstable();
        out
    }

    fn u(subject: Term, predicate: &str, object: Term) -> Triple {
        Triple {
            subject,
            predicate: predicate.into(),
            object,
        }
    }

    #[test]
    fn list_form_of_binary_disjointness_moves_annotations_to_the_list_node() {
        let disjoint = "http://www.w3.org/2002/07/owl#disjointWith";
        let comment = Term::literal(Literal::simple("c"));
        let binary = vec![
            u(iri("A"), disjoint, iri("B")),
            u(blank("r"), RDF_TYPE, Term::iri(OWL_AXIOM)),
            u(blank("r"), OWL_ANNOTATED_SOURCE, iri("A")),
            u(blank("r"), OWL_ANNOTATED_PROPERTY, Term::iri(disjoint)),
            u(blank("r"), OWL_ANNOTATED_TARGET, iri("B")),
            t(blank("r"), "comment", comment.clone()),
        ];
        let all_disjoint = Term::iri("http://www.w3.org/2002/07/owl#AllDisjointClasses");
        let list = [
            t(blank("n"), "comment", comment),
            u(blank("n"), OWL_MEMBERS, blank("l1")),
            u(blank("n"), RDF_TYPE, all_disjoint),
            u(blank("l1"), RDF_FIRST, iri("A")),
            u(blank("l1"), RDF_REST, blank("l2")),
            u(blank("l2"), RDF_FIRST, iri("B")),
            u(blank("l2"), RDF_REST, Term::iri(RDF_NIL)),
        ];
        assert_eq!(root_keys(&list_form(&binary).unwrap()), root_keys(&list));
        assert_eq!(list_form(&list), None);
    }

    #[test]
    fn rule_form_moves_annotations_to_the_rule_and_types_every_cell() {
        let swrl = |s: &str| Term::iri(format!("http://www.w3.org/2003/11/swrl#{s}"));
        let label = t(blank("ax"), "label", Term::literal(Literal::simple("r")));
        let horned = vec![
            u(blank("imp"), RDF_TYPE, swrl("Imp")),
            u(blank("imp"), SWRL_BODY, blank("c1")),
            u(blank("c1"), RDF_TYPE, swrl("AtomList")),
            u(blank("c1"), RDF_FIRST, iri("a1")),
            u(blank("c1"), RDF_REST, blank("c2")),
            u(blank("c2"), RDF_FIRST, iri("a2")),
            u(blank("c2"), RDF_REST, Term::iri(RDF_NIL)),
            u(blank("ax"), RDF_TYPE, Term::iri(OWL_AXIOM)),
            u(blank("ax"), OWL_ANNOTATED_SOURCE, blank("imp")),
            u(blank("ax"), OWL_ANNOTATED_PROPERTY, Term::iri(RDF_TYPE)),
            u(blank("ax"), OWL_ANNOTATED_TARGET, swrl("Imp")),
            label,
        ];
        let owlapi = [
            u(blank("i"), RDF_TYPE, swrl("Imp")),
            t(blank("i"), "label", Term::literal(Literal::simple("r"))),
            u(blank("i"), SWRL_BODY, blank("d1")),
            u(blank("d1"), RDF_TYPE, swrl("AtomList")),
            u(blank("d1"), RDF_FIRST, iri("a1")),
            u(blank("d1"), RDF_REST, blank("d2")),
            u(blank("d2"), RDF_TYPE, swrl("AtomList")),
            u(blank("d2"), RDF_FIRST, iri("a2")),
            u(blank("d2"), RDF_REST, Term::iri(RDF_NIL)),
        ];
        assert_eq!(root_keys(&rule_form(&horned).unwrap()), root_keys(&owlapi));
        assert_eq!(rule_form(&owlapi), None);
    }

    #[test]
    fn distinct_members_counts_as_members() {
        let a = [Triple {
            subject: iri("x"),
            predicate: OWL_DISTINCT_MEMBERS.into(),
            object: iri("y"),
        }];
        let b = [Triple {
            subject: iri("x"),
            predicate: OWL_MEMBERS.into(),
            object: iri("y"),
        }];
        assert_eq!(triple_keys(&a), triple_keys(&b));
    }

    fn class(name: &str) -> horned_owl::model::ClassExpression<ArcStr> {
        Build::new_arc().class(format!("http://e/{name}")).into()
    }

    fn comp(component: Component<ArcStr>) -> Arc<Comp> {
        Arc::new(AnnotatedComponent::from(component))
    }

    fn equivalent(names: &[&str]) -> Arc<Comp> {
        comp(Component::EquivalentClasses(
            horned_owl::model::EquivalentClasses(names.iter().map(|n| class(n)).collect()),
        ))
    }

    fn set(comps: &[Arc<Comp>]) -> HashSet<Arc<Comp>> {
        comps.iter().cloned().collect()
    }

    #[test]
    fn pairwise_equivalence_reads_back() {
        let comps = [equivalent(&["A", "B"])];
        assert_eq!(set(&read_back(&comps, None).unwrap()), set(&comps));
    }

    #[test]
    fn equivalence_of_three_reads_back_as_pairs() {
        let comps = [equivalent(&["A", "B", "C"])];
        let read = read_back(&comps, None).unwrap();
        assert_eq!(read.len(), 2, "{read:?}");
        assert!(!read.contains(&comps[0]), "{read:?}");
    }

    #[test]
    fn components_sharing_a_triple_read_back_differently() {
        let comps = [equivalent(&["A", "B"]), equivalent(&["A", "C"])];
        assert_eq!(set(&read_back(&comps, None).unwrap()), set(&comps));
        let shared = [equivalent(&["A", "B"]), equivalent(&["A", "B", "C"])];
        assert_ne!(set(&read_back(&shared, None).unwrap()), set(&shared));
    }

    fn class_assertion(class_name: &str, anon: &str) -> Arc<Comp> {
        let build = Build::new_arc();
        comp(Component::ClassAssertion(
            horned_owl::model::ClassAssertion {
                ce: self::class(class_name),
                i: build.anon(anon).into(),
            },
        ))
    }

    fn data_assertion(anon: &str, value: &str) -> Arc<Comp> {
        let build = Build::new_arc();
        comp(Component::DataPropertyAssertion(
            horned_owl::model::DataPropertyAssertion {
                dp: build.data_property("http://e/d"),
                from: build.anon(anon).into(),
                to: horned_owl::model::Literal::Simple {
                    literal: value.into(),
                },
            },
        ))
    }

    /// Two assertions about one anonymous individual are about one blank node, also when read back together.
    #[test]
    fn anonymous_individual_keeps_one_node_across_components() {
        let comps = [class_assertion("A", "_:x"), data_assertion("_:x", "1")];
        assert_eq!(set(&read_back(&comps, None).unwrap()), set(&comps));
        assert_eq!(reads_differently(&comps, None).unwrap(), None);
        let two = [class_assertion("A", "_:x"), data_assertion("_:y", "1")];
        assert_eq!(set(&read_back(&two, None).unwrap()), set(&two));
    }

    /// An anonymous individual is named by its label; a name without `_:` reads back with it.
    #[test]
    fn anonymous_individuals_compare_by_label() {
        let normal = |c: &Arc<Comp>| with_normal_anonymous_names(c);
        assert_eq!(
            normal(&class_assertion("A", "x")),
            normal(&class_assertion("A", "_:x"))
        );
        assert_ne!(
            normal(&class_assertion("A", "_:x")),
            normal(&class_assertion("A", "_:y"))
        );
        let comps = [class_assertion("A", "x")];
        assert_eq!(reads_differently(&comps, None).unwrap(), None);
    }

    /// RDF has no ternary equivalence: it reads back as pairs.
    #[test]
    fn ternary_equivalence_reads_differently() {
        let ternary = [equivalent(&["A", "B", "C"])];
        assert!(reads_differently(&ternary, None).unwrap().is_some());
    }

    /// Turtle allows a digit first but no full stop last, RDF/XML (NCName) the other way round.
    #[test]
    fn labels_fit_the_format_they_are_written_in() {
        use crate::Format::{Functional, RdfXml, Turtle};
        assert!(label_fits(Turtle, "1x") && !label_fits(RdfXml, "1x"));
        assert!(!label_fits(Turtle, "x.") && label_fits(RdfXml, "x."));
        assert!(label_fits(Turtle, "x\u{10000}") && label_fits(RdfXml, "x\u{10000}"));
        for label in ["", "a b", "a:b"] {
            assert!(
                !label_fits(Turtle, label) && !label_fits(RdfXml, label),
                "{label:?}"
            );
        }
        assert!(label_fits(Functional, "1x"));
    }

    /// A portable label fits every format, is the same for the same label and different for different ones.
    #[test]
    fn portable_labels_fit_every_format_and_stay_apart() {
        assert_eq!(portable_label("genid1"), portable_label("genid1"));
        assert!(portable_label("genid1").starts_with("genid1-"));
        let labels: Vec<String> = ["1x", "x.", "x", "a b", "a_b", "", "\u{10000}"]
            .iter()
            .map(|l| portable_label(l))
            .collect();
        for label in &labels {
            assert!(label_fits(crate::Format::Turtle, label), "{label}");
            assert!(label_fits(crate::Format::RdfXml, label), "{label}");
        }
        let distinct: HashSet<&String> = labels.iter().collect();
        assert_eq!(distinct.len(), labels.len(), "{labels:?}");
    }

    /// A made-up label reads from the subject and predicate, in characters every RDF syntax allows.
    #[test]
    fn generated_blank_labels_are_valid_names() {
        let seed = BlankSeed::of(":1x :p [ ] .", &[]);
        let free = |_: &str| false;
        let label = seed.label(1, Some("http://e/1x"), Some("http://e/has-ä.part"), &free);
        assert!(label.starts_with("anon-1x-haspart-"), "{label}");
        let valid = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        assert!(label.chars().all(valid), "{label}");
        assert_ne!(
            label,
            seed.label(2, Some("http://e/1x"), Some("http://e/has-ä.part"), &free)
        );
        assert_eq!(
            BlankSeed::of(":1x :p [ ] .", &[])
                .label(1, None, None, &free)
                .len(),
            13
        );
    }

    /// A proposal the statement uses already is hashed again; the result depends on the statement alone.
    #[test]
    fn proposals_of_one_statement_stay_apart() {
        let seed = BlankSeed::of(":a :p [ ] .", &[]);
        let first = seed.label(1, None, None, &|_| false);
        let again = seed.label(1, None, None, &|l| l == first);
        assert_ne!(first, again);
        assert_eq!(again, seed.label(1, None, None, &|l| l == first));
        assert_eq!(again.len(), first.len());
    }

    /// A proposal, its numbered forms and an equal label share a key; a label of another form has none.
    #[test]
    fn proposal_keys_link_a_proposal_to_its_numbered_forms() {
        let keys = |l: &str| proposal_keys(l).collect::<Vec<u32>>();
        assert_eq!(keys("anon-1fc41221"), [0x1fc4_1221]);
        assert_eq!(keys("anon-1fc41221-2"), [0x1fc4_1221]);
        assert_eq!(keys("i-p-12345678"), [0x1234_5678]);
        assert_eq!(keys("i-p-12345678-12"), [0x1234_5678]);
        assert_eq!(keys("x-00000001-00000002"), [2, 1]);
        assert!(keys("x").is_empty());
        assert!(keys("x-2").is_empty());
        assert!(keys(&portable_label("x")).is_empty());
    }

    /// Numbering skips the labels taken and starts at 2; a free base stays as it is.
    #[test]
    fn numbering_takes_the_first_free_number() {
        let taken = |l: &str| ["a", "a-2", "a-4"].contains(&l);
        assert_eq!(numbered_label("a", &taken), "a-3");
        assert_eq!(free_label("a", &taken), "a-3");
        assert_eq!(free_label("b", &taken), "b");
        assert_eq!(numbered_label("b", &taken), "b-2");
    }

    /// The triples of an anonymous individual name it, also with a label the writer uses for its own blank nodes;
    /// its triples are roots and keep their keys beside the other triples of the individual.
    #[test]
    fn structural_keys_treat_anonymous_individuals_as_names() {
        let typed = triples(&class_assertion("A", "_:bn1"), None).unwrap();
        assert_eq!(typed.len(), 1, "{typed:?}");
        assert_eq!(typed[0].subject, Term::Anonymous("bn1".into()));
        assert_eq!(roots(&typed), [0]);
        let mut both = typed.clone();
        both.extend(triples(&data_assertion("_:bn1", "1"), None).unwrap());
        assert_eq!(triple_keys(&both)[0], triple_keys(&typed)[0]);
        let other = triples(&class_assertion("A", "_:bn2"), None).unwrap();
        assert_ne!(triple_keys(&other)[0], triple_keys(&typed)[0]);
    }

    /// The reader needs the kind of a property; it comes from the component, not from a declaration elsewhere.
    #[test]
    fn property_axiom_reads_back_without_declarations() {
        let build = Build::new_arc();
        let p = build.object_property("http://e/p");
        let q = build.object_property("http://e/q");
        let comps = [comp(Component::EquivalentObjectProperties(
            horned_owl::model::EquivalentObjectProperties(vec![p.into(), q.into()]),
        ))];
        assert_eq!(set(&read_back(&comps, None).unwrap()), set(&comps));
    }
}
