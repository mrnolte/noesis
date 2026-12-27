//! Components as Manchester Syntax text through Horned-OWL's writer, for the syntax layer.
//!
//! Horned-OWL writes whole documents only (`io::omn::writer::write`); the syntax layer takes the frames, sections
//! and entries it needs from the text of a small document. Layout and placement stay in `syntax`.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use horned_owl::curie::PrefixMapping;
use horned_owl::io::omn::writer::write;
use horned_owl::model::{ArcAnnotatedComponent, IRI};
use horned_owl::ontology::component_mapped::ComponentMappedOntology;
use horned_owl::visitor::mutable::{VisitMut, WalkMut};

use crate::frame::{Slot, frame_keyword, place, section_keyword};
use crate::tokens::with_built_in;
use crate::{
    ArcStr, Comp, Component, ComponentStore, EntityKind, Format, Iri, LoadError, LoadOptions,
    Prefixes, declared, load,
};

/// Why Horned-OWL could not write the components.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// A prefix that the prefix mapping does not accept.
    #[error("prefix `{0}:` cannot be used")]
    Prefix(String),
    /// The writer failed.
    #[error("Horned-OWL cannot write the components as Manchester Syntax: {0}")]
    Write(String),
}

/// The Manchester Syntax document Horned-OWL writes for `comps`, abbreviating IRIs with `prefixes` (`""` is the
/// default prefix). The document starts with the `Prefix:` lines; components without a Manchester form end up
/// in OWL Functional Syntax under `# General axioms` (not valid Manchester Syntax).
pub fn render(comps: &[Arc<Comp>], prefixes: &[(String, String)]) -> Result<String, RenderError> {
    let mut mapping = PrefixMapping::default();
    for (name, namespace) in prefixes {
        mapping
            .add_prefix(name, namespace)
            .map_err(|_| RenderError::Prefix(name.clone()))?;
    }
    let ontology: ComponentMappedOntology<ArcStr, ArcAnnotatedComponent> =
        comps.iter().map(|comp| (**comp).clone()).collect();
    let bytes = write(Vec::new(), &ontology, Some(&mapping))
        .map_err(|err| RenderError::Write(err.to_string()))?;
    String::from_utf8(bytes).map_err(|err| RenderError::Write(err.to_string()))
}

/// Like [`render`] for one component, together with the declarations in `store` of every IRI it contains, so
/// that Horned-OWL writes it in the frame of its subject.
pub fn render_with_declarations(
    comp: &Arc<Comp>,
    store: &ComponentStore,
    prefixes: &[(String, String)],
) -> Result<String, RenderError> {
    let mut comps = vec![Arc::clone(comp)];
    for iri in crate::store::component_iris(comp) {
        for (_, key) in store.declarations(&iri) {
            if let Some(declaration) = store.get(key)
                && declaration != &**comp
            {
                comps.push(Arc::new(declaration.clone()));
            }
        }
    }
    render(&comps, prefixes)
}

/// Prefixes and the closure's data properties and datatypes, needed by the reader to distinguish
/// data expressions from object properties and classes.
#[derive(Clone, Copy, Debug)]
pub struct EntryContext<'a> {
    /// The prefixes; the built-in ones (`owl`, `rdf`, `rdfs`, `xsd`, `xml`) are added where not declared.
    pub prefixes: &'a Prefixes,
    /// The IRIs of the data properties.
    pub data_properties: &'a [String],
    /// The IRIs of the datatypes.
    pub datatypes: &'a [String],
}

/// Why the text of a field does not read as the expected entry.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EntryProblem {
    /// The group is one the notation has no keyword for.
    #[error("This group has no Manchester form to edit")]
    NoForm,
    /// Nothing is typed.
    #[error("Type an expression")]
    Empty,
    /// The text has annotations.
    #[error("Annotations are not part of the expression; add them to the axiom")]
    Annotations,
    /// The text has frames of other entities.
    #[error("Type an expression without frames of other entities")]
    OtherFrames,
    /// The text holds no axiom.
    #[error("The text reads as nothing")]
    Nothing,
    /// The text holds several axioms.
    #[error("Type one expression; a list makes several axioms")]
    Several,
    /// The axiom of the text belongs to another group.
    #[error("The text reads as an axiom of another group")]
    OtherGroup,
    /// A side of a general class axiom is no class expression.
    #[error("Expected a class expression")]
    NoClassExpression,
    /// A general class axiom has no operator between its sides.
    #[error("Use 'SubClassOf' or 'EquivalentTo' between class expressions")]
    NoOperator,
    /// A general class axiom has a named class as a side.
    #[error("A general class axiom needs compound class expressions")]
    NotCompound,
    /// The syntax breaks at a token.
    #[error("Syntax error at `{0}`")]
    Token(String),
    /// The syntax breaks at the end.
    #[error("Syntax error: the expression is incomplete")]
    Incomplete,
    /// A prefix is not declared.
    #[error("Undefined prefix `{0}:`")]
    UndefinedPrefix(String),
    /// Anything else the reader says, in its words.
    #[error("{0}")]
    Reader(String),
}

/// Why the text of a field does not read as the expected entry, and where.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{problem}")]
pub struct EntryError {
    /// What is wrong.
    pub problem: EntryProblem,
    /// The byte range in the whole field text, if the reader names one; it starts and ends on character
    /// boundaries.
    pub range: Option<Range<usize>>,
}

/// Reads `text`, typed into a field of the frame of the entity `iri` of `kind`, as the one component of `slot`.
/// The text stands in a small frame (`Class: <iri>` and `SubClassOf: text`) and is read
/// by Horned-OWL's Manchester reader. Exactly one component other than declarations must come out, and it must
/// belong in `slot` of the entity's view ([`place`]); an object and a data property assertion count as the same
/// slot, since both are facts and the reader tells them apart.
pub fn read_entry(
    kind: EntityKind,
    iri: &Iri,
    slot: Slot,
    text: &str,
    context: &EntryContext<'_>,
) -> Result<Component, EntryError> {
    read_part(kind, iri, slot, text, 0..text.len(), context)
}

/// Words the Manchester reader takes for keywords somewhere, in any case.
const KEYWORDS: [&str; 30] = [
    "not",
    "and",
    "or",
    "that",
    "some",
    "only",
    "value",
    "Self",
    "min",
    "max",
    "exactly",
    "inverse",
    "o",
    "length",
    "minLength",
    "maxLength",
    "pattern",
    "langRange",
    "totalDigits",
    "fractionDigits",
    "true",
    "false",
    "Functional",
    "InverseFunctional",
    "Reflexive",
    "Irreflexive",
    "Symmetric",
    "Asymmetric",
    "Transitive",
    "SameAs",
];

/// The operators of a general class axiom, which split its field.
const OPERATORS: [&str; 2] = ["SubClassOf", "EquivalentTo"];

/// Whether the reader takes the declaration of the prefix `name` for `namespace`: a table read from RDF/XML may have
/// names of XML, and one it does not take would make every field unreadable.
pub(crate) fn is_declarable(name: &str, namespace: &str) -> bool {
    use crate::prefixes::{name_fits, namespace_fits};
    name_fits(Format::Manchester, name, namespace)
        && namespace_fits(Format::Manchester, name, namespace)
}

/// Whether `local` written alone reads as the name of the default prefix: it is no keyword (in any case) and no
/// number, which the reader would take for a literal.
pub fn is_bare_name(local: &str) -> bool {
    !local.is_empty()
        && !local.starts_with(|c: char| c.is_ascii_digit())
        && !KEYWORDS
            .iter()
            .chain(&OPERATORS)
            .any(|word| word.eq_ignore_ascii_case(local))
}

/// The first of `words` that stands in `text` as a word of its own outside literals, full IRIs and brackets, with
/// its range.
fn top_level_word<'w>(text: &str, words: &[&'w str]) -> Option<(Range<usize>, &'w str)> {
    let delimiter = |c: char| c.is_whitespace() || "()[]{},\"<>".contains(c);
    let mut depth = 0usize;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => {
                // A literal up to its closing quote; a backslash escapes the next character.
                while let Some((_, c)) = chars.next() {
                    match c {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        _ => {}
                    }
                }
            }
            // A full IRI runs to `>` without white space, quotes or brackets; any other `<` is a facet (`<= 10`).
            '<' if text[at + 1..]
                .find(|c: char| c == '>' || c.is_whitespace() || "\"<[]".contains(c))
                .is_some_and(|end| text[at + 1 + end..].starts_with('>')) =>
            {
                for (_, c) in chars.by_ref() {
                    if c == '>' {
                        break;
                    }
                }
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            c if delimiter(c) => {}
            _ => {
                let mut end = at + c.len_utf8();
                while let Some(&(next, c)) = chars.peek() {
                    if delimiter(c) {
                        break;
                    }
                    end = next + c.len_utf8();
                    chars.next();
                }
                if depth == 0
                    && let Some(word) = words.iter().find(|w| **w == &text[at..end])
                {
                    return Some((at..end, word));
                }
            }
        }
    }
    None
}

/// The token of `text` at byte `at` for an error mark: up to the next white space, at least one character, empty
/// at the end. `None` if `at` is outside `text` or splits a character.
fn token_at(text: &str, at: usize) -> Option<Range<usize>> {
    let rest = text.get(at..)?;
    let first = rest.chars().next().map_or(0, char::len_utf8);
    let len = rest[first..]
        .find(char::is_whitespace)
        .map_or(rest.len(), |n| first + n);
    Some(at..at + len)
}

/// [`read_entry`] for the part `part` of the field text `text`; error ranges are in `text`, so a part never
/// reports a place relative to itself.
fn read_part(
    kind: EntityKind,
    iri: &Iri,
    slot: Slot,
    text: &str,
    part: Range<usize>,
    context: &EntryContext<'_>,
) -> Result<Component, EntryError> {
    let error = |problem| EntryError {
        problem,
        range: None,
    };
    let section = section_keyword(kind, slot).ok_or_else(|| error(EntryProblem::NoForm))?;
    let Some(part_text) = text.get(part.clone()) else {
        return Err(error(EntryProblem::Empty));
    };
    if part_text.trim().is_empty() {
        return Err(error(EntryProblem::Empty));
    }
    let mut document = String::new();
    let prefixes = with_built_in(context.prefixes);
    for (name, namespace) in prefixes.iter().filter(|(n, ns)| is_declarable(n, ns)) {
        let name = if name.is_empty() {
            ":".to_owned()
        } else {
            format!("{name}:")
        };
        document.push_str(&format!("Prefix: {name} <{namespace}>\n"));
    }
    document.push_str("Ontology:\n");
    for dp in context.data_properties {
        document.push_str(&format!("DataProperty: <{dp}>\n"));
    }
    for datatype in context.datatypes {
        document.push_str(&format!("Datatype: <{datatype}>\n"));
    }
    document.push_str(&format!("{} <{iri}>\n    {section} ", frame_keyword(kind)));
    let start = document.len();
    document.push_str(part_text);
    document.push('\n');
    let options = LoadOptions {
        format: Some(Format::Manchester),
        ..LoadOptions::default()
    };
    let parsed = load(document.as_bytes(), &options).map_err(|err| {
        let (message, offset) = match err {
            LoadError::Parse {
                message, offset, ..
            } => (message, offset),
            other => (other.to_string(), None),
        };
        let range = offset
            .and_then(|o| usize::try_from(o).ok())
            .and_then(|o| o.checked_sub(start))
            // Only the line end follows the part: a place past it is the end of the part.
            .map(|o| o.min(part_text.len()))
            .and_then(|o| token_at(&text[..part.end], part.start + o));
        let problem = reader_problem(&message, range.clone().and_then(|r| text.get(r)));
        EntryError { problem, range }
    })?;
    // Only the declarations written above are not of the text; it may name the same ones again.
    let mut above: HashSet<(EntityKind, &str)> = HashSet::from([(kind, &**iri)]);
    above.extend(
        context
            .data_properties
            .iter()
            .map(|dp| (EntityKind::DataProperty, dp.as_str())),
    );
    above.extend(
        context
            .datatypes
            .iter()
            .map(|dt| (EntityKind::Datatype, dt.as_str())),
    );
    let mut found: Vec<Component> = Vec::new();
    for comp in &parsed.components {
        if !comp.ann.is_empty() {
            return Err(error(EntryProblem::Annotations));
        }
        match declared(&comp.component) {
            Some((kind, iri)) if above.contains(&(kind, &**iri)) => {}
            Some(_) => return Err(error(EntryProblem::OtherFrames)),
            None => found.push(comp.component.clone()),
        }
    }
    match found.len() {
        1 => {}
        0 => return Err(error(EntryProblem::Nothing)),
        _ => return Err(error(EntryProblem::Several)),
    }
    let component = found.remove(0);
    let comp: Comp = component.clone().into();
    if let Some(range) = word_as_name(&comp, text, part, context.prefixes) {
        let problem = EntryProblem::Token(text[range.clone()].to_owned());
        return Err(EntryError {
            problem,
            range: Some(range),
        });
    }
    let placed = place(&comp, iri, context.prefixes);
    let facts = |s: Slot| {
        matches!(
            s,
            Slot::ObjectPropertyAssertion | Slot::DataPropertyAssertion
        )
    };
    let negative = |s: Slot| {
        matches!(
            s,
            Slot::NegativeObjectPropertyAssertion | Slot::NegativeDataPropertyAssertion
        )
    };
    let same = placed.slot == slot
        || (facts(placed.slot) && facts(slot))
        || (negative(placed.slot) && negative(slot));
    if !same || placed.kind != Some(kind) {
        return Err(error(EntryProblem::OtherGroup));
    }
    Ok(component)
}

/// The words that join the parts of an expression.
const CONNECTIVES: [&str; 9] = [
    "and", "or", "not", "that", "some", "only", "min", "max", "exactly",
];

/// Where `part` of `text` has a word of [`CONNECTIVES`] that the reader took for a name of the default prefix in
/// `comp`: a word typed twice, as a rule. With its colon (`:and`) it is a name.
fn word_as_name(
    comp: &Comp,
    text: &str,
    part: Range<usize>,
    prefixes: &Prefixes,
) -> Option<Range<usize>> {
    let namespace = prefixes.get("")?;
    let iris = crate::component_iris(comp);
    CONNECTIVES.iter().find_map(|word| {
        let iri = format!("{namespace}{word}");
        let named = iris.iter().any(|used| **used == iri);
        let typed = text.get(part.clone())?;
        let ends = |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || "()[]{},".contains(c));
        let mut words = typed
            .match_indices(word)
            .filter(|(at, _)| ends(typed[at + word.len()..].chars().next()));
        if !named || words.any(|(at, _)| typed[..at].ends_with(':')) || typed.contains(&iri) {
            return None;
        }
        let (at, _) = typed
            .match_indices(word)
            .filter(|(at, _)| {
                ends(typed[..*at].chars().next_back())
                    && ends(typed[at + word.len()..].chars().next())
            })
            .last()?;
        Some(part.start + at..part.start + at + word.len())
    })
}

/// Reads a general class axiom in Manchester notation.
pub fn read_general_class_axiom(
    text: &str,
    context: &EntryContext<'_>,
) -> Result<Component, EntryError> {
    use horned_owl::model::{EquivalentClasses, SubClassOf};
    let subject = crate::iri("urn:noesis:general-class-axiom-subject");
    let expression = |part: Range<usize>| -> Result<_, EntryError> {
        match read_part(
            EntityKind::Class,
            &subject,
            Slot::SubClassOf,
            text,
            part,
            context,
        )? {
            Component::SubClassOf(axiom) => Ok(axiom.sup),
            _ => Err(EntryError {
                problem: EntryProblem::NoClassExpression,
                range: None,
            }),
        }
    };
    let operator = top_level_word(text, &OPERATORS);
    let component = match operator {
        Some((at, "SubClassOf")) => Component::SubClassOf(SubClassOf {
            sub: expression(0..at.start)?,
            sup: expression(at.end..text.len())?,
        }),
        Some((at, _)) => Component::EquivalentClasses(EquivalentClasses(vec![
            expression(0..at.start)?,
            expression(at.end..text.len())?,
        ])),
        None => {
            return Err(EntryError {
                problem: EntryProblem::NoOperator,
                range: None,
            });
        }
    };
    if !crate::frame::is_general_class_axiom(&component) {
        return Err(EntryError {
            problem: EntryProblem::NotCompound,
            range: None,
        });
    }
    Ok(component)
}

/// What the reader's message says about the field: its line numbers and byte spans refer to the small document around
/// the field, and its syntax errors list what the grammar expected; `at` is the text at the place of the error.
fn reader_problem(message: &str, at: Option<&str>) -> EntryProblem {
    let line = message.lines().next().unwrap_or(message).trim();
    let line = line.strip_prefix("Manchester Syntax: ").unwrap_or(line);
    if line.starts_with("Parsing Error") {
        return match at {
            Some(token) if !token.is_empty() => EntryProblem::Token(token.to_owned()),
            _ => EntryProblem::Incomplete,
        };
    }
    let line = line.strip_prefix("Validity Error: ").unwrap_or(line);
    let line = line.split(" at Byte").next().unwrap_or(line);
    let line = match line.rsplit_once(" (line ") {
        Some((message, place)) if place.ends_with(')') && place.contains(", column ") => message,
        _ => line,
    };
    match (line, at) {
        ("undefined prefix", Some(token)) => {
            let prefix = token.split(':').next().unwrap_or(token);
            EntryProblem::UndefinedPrefix(prefix.to_owned())
        }
        _ => {
            let mut chars = line.chars();
            EntryProblem::Reader(chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            }))
        }
    }
}

/// `comp` with every occurrence of the IRI `old` replaced by `new`, annotations included.
pub fn replace_iri(comp: &Comp, old: &Iri, new: &Iri) -> Comp {
    struct Replace<'a> {
        old: &'a Iri,
        new: &'a Iri,
    }
    impl VisitMut<ArcStr> for Replace<'_> {
        fn visit_iri(&mut self, iri: &mut IRI<ArcStr>) {
            if iri == self.old {
                *iri = self.new.clone();
            }
        }
    }
    let mut out = comp.clone();
    WalkMut::new(Replace { old, new }).annotated_component(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use horned_owl::model::{Build, Class, ClassExpression, Component, DeclareClass, SubClassOf};

    use super::*;

    #[test]
    fn reads_general_class_axioms() {
        let prefixes = Prefixes::default();
        let context = EntryContext {
            prefixes: &prefixes,
            data_properties: &[],
            datatypes: &[],
        };
        let a = "<http://e/A> and <http://e/B>";
        let b = "<http://e/C> or <http://e/D>";
        assert!(read_general_class_axiom(&format!("{a} SubClassOf {b}"), &context).is_ok());
        assert!(read_general_class_axiom(&format!("{a} EquivalentTo {b}"), &context).is_ok());
        assert!(
            read_general_class_axiom("<http://e/A> SubClassOf <http://e/B>", &context).is_err()
        );
    }

    fn sub_class_of(build: &horned_owl::model::Build<ArcStr>, sub: &str, sup: &str) -> Arc<Comp> {
        let class = |name: &str| ClassExpression::Class(build.class(format!("http://e/{name}")));
        Arc::new(
            Component::SubClassOf(SubClassOf {
                sub: class(sub),
                sup: class(sup),
            })
            .into(),
        )
    }

    #[test]
    fn render_writes_frames_with_prefixes() {
        let build = Build::new_arc();
        let declare: Arc<Comp> =
            Arc::new(Component::DeclareClass(DeclareClass(Class(build.iri("http://e/A")))).into());
        let text = render(
            &[declare, sub_class_of(&build, "A", "B")],
            &[("e".to_owned(), "http://e/".to_owned())],
        )
        .unwrap();
        assert!(text.contains("Class: e:A"), "{text}");
        assert!(text.contains("SubClassOf: e:B"), "{text}");
    }

    #[test]
    fn replace_iri_replaces_every_occurrence() {
        let build = Build::new_arc();
        let old = build.iri("http://e/B");
        let new = build.iri("http://e/C");
        let replaced = replace_iri(&sub_class_of(&build, "B", "B"), &old, &new);
        assert_eq!(replaced, *sub_class_of(&build, "C", "C"));
    }
}
