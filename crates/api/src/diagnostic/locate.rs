//! Places of findings in the source texts: the token of an IRI or literal within the
//! spans of its component, else the whole statement; a prefix declaration; the ontology header.

use std::ops::Range;
use std::sync::Arc;

use analysis::{HeaderPart, Target};
use camino::Utf8Path;
use model::{AxiomId, AxiomKey, DocId, Iri, Snapshot};
use syntax::{SourceText, Sources};

use crate::diagnostic::{Anchor, Location};
use crate::edit::HeaderField;
use crate::view::ViewRef;

/// Finds places in one revision.
pub(crate) struct Locator<'a> {
    pub(crate) snapshot: &'a Snapshot,
    pub(crate) sources: &'a Sources,
}

impl Locator<'_> {
    /// Every occurrence of an entity token in its component.
    pub(crate) fn all(&self, target: &Target) -> Vec<Location> {
        let location = self.locate(target);
        let Target::Component { id, iri: Some(iri) } = target else {
            return vec![location];
        };
        let Some(source) = self.sources.get(id.doc) else {
            return vec![location];
        };
        let (anchor, view) = self.anchor_of(target);
        let mut ranges = Vec::new();
        for span in Self::ranges(source, id.key) {
            for needle in self.forms(id.doc, iri) {
                let needle = Needles::Names(vec![needle]);
                let mut from = span.start;
                while let Some(range) =
                    find(source, std::slice::from_ref(&(from..span.end)), &needle)
                {
                    from = range.end;
                    if !ranges.contains(&range) {
                        ranges.push(range);
                    }
                }
            }
        }
        ranges.sort_by_key(|r| (r.start, std::cmp::Reverse(r.len())));
        let mut end = 0;
        let mut out = Vec::new();
        for range in ranges {
            if range.start < end {
                continue;
            }
            end = range.end;
            let mut at = self.at(id.doc, source, range);
            at.axiom = Some(*id);
            at.anchor.clone_from(&anchor);
            at.view.clone_from(&view);
            out.push(at);
        }
        if out.is_empty() { vec![location] } else { out }
    }
    /// An IRI in an otherwise unrepresented RDF statement.
    pub(crate) fn in_range(&self, doc: DocId, iri: &Iri, statement: Range<usize>) -> Location {
        let Some(source) = self.sources.get(doc) else {
            return self.document(doc);
        };
        let range = find(
            source,
            std::slice::from_ref(&statement),
            &Needles::Names(self.forms(doc, iri)),
        )
        .unwrap_or(statement);
        self.at(doc, source, range)
    }
    /// The place of `target`, with its anchor and editing view.
    pub(crate) fn locate(&self, target: &Target) -> Location {
        let mut location = self.place(target);
        (location.anchor, location.view) = self.anchor_of(target);
        location
    }

    /// The anchor of `target` and the view it is edited in.
    fn anchor_of(&self, target: &Target) -> (Option<Anchor>, Option<ViewRef>) {
        let ontology = |doc: DocId| ViewRef::Ontology { doc: doc.into() };
        match target {
            Target::Component { id, iri } => (
                Some(Anchor::Row {
                    axiom: (*id).into(),
                    iri: iri.as_ref().map(Into::into),
                    literal: None,
                }),
                self.view_of(*id),
            ),
            Target::Literal { id, text } => (
                Some(Anchor::Row {
                    axiom: (*id).into(),
                    iri: None,
                    literal: Some(text.into()),
                }),
                self.view_of(*id),
            ),
            Target::Entity { doc, iri } => (
                Some(Anchor::Entity {
                    doc: (*doc).into(),
                    iri: iri.into(),
                }),
                Some(ViewRef::Entity { iri: iri.into() }),
            ),
            Target::Prefix { doc, name } => (
                Some(Anchor::Prefix {
                    doc: (*doc).into(),
                    name: name.clone(),
                }),
                Some(ontology(*doc)),
            ),
            Target::Header { doc, part } => (
                Some(Anchor::Header {
                    doc: (*doc).into(),
                    field: match part {
                        HeaderPart::OntologyIri => HeaderField::OntologyIri,
                        HeaderPart::VersionIri => HeaderField::VersionIri,
                    },
                }),
                Some(ontology(*doc)),
            ),
            Target::Import { doc, iri } => match self.import_key(*doc, iri) {
                Some(key) => (
                    Some(Anchor::Row {
                        axiom: AxiomId { doc: *doc, key }.into(),
                        iri: None,
                        literal: None,
                    }),
                    Some(ontology(*doc)),
                ),
                None => (
                    Some(Anchor::Document { doc: (*doc).into() }),
                    Some(ontology(*doc)),
                ),
            },
            Target::Document(doc) => (
                Some(Anchor::Document { doc: (*doc).into() }),
                Some(ontology(*doc)),
            ),
        }
    }

    /// The view in which the component `id` is edited: that of its first owner (column „Edit in“).
    fn view_of(&self, id: AxiomId) -> Option<ViewRef> {
        let comp = self.snapshot.component(id)?;
        model::frame::owners(comp)
            .into_iter()
            .next()
            .map(|owner| match owner {
                model::frame::Owner::Entity { iri, .. } => ViewRef::Entity { iri: iri.into() },
                model::frame::Owner::GeneralClassAxioms | model::frame::Owner::Header => {
                    ViewRef::Ontology { doc: id.doc.into() }
                }
            })
    }

    /// The import component of `doc` that imports `iri`.
    fn import_key(&self, doc: DocId, iri: &str) -> Option<AxiomKey> {
        self.snapshot.document(doc)?.store().import_of(iri)
    }

    fn place(&self, target: &Target) -> Location {
        match target {
            Target::Component { id, iri } => self.component(
                *id,
                iri.as_ref().map(|i| Needles::Names(self.forms(id.doc, i))),
            ),
            Target::Literal { id, text } => {
                self.component(*id, Some(Needles::Literal(literal_forms(text))))
            }
            Target::Entity { doc, iri } => {
                let Some(document) = self.snapshot.document(*doc) else {
                    return Location::nowhere();
                };
                let store = document.store();
                let key = store
                    .declarations(iri)
                    .map(|(_, key)| key)
                    .next()
                    .or_else(|| store.by_iri(iri).next());
                match key {
                    Some(key) => self.component(
                        AxiomId { doc: *doc, key },
                        Some(Needles::Names(self.forms(*doc, iri))),
                    ),
                    None => self.document(*doc),
                }
            }
            Target::Prefix { doc, name } => self.prefix(*doc, name),
            Target::Header { doc, part } => self.header(*doc, *part),
            Target::Import { doc, iri } => match self.import_key(*doc, iri) {
                Some(key) => self.component(
                    AxiomId { doc: *doc, key },
                    Some(Needles::Names(self.forms(*doc, &model::iri(iri)))),
                ),
                None => self.document(*doc),
            },
            Target::Document(doc) => self.document(*doc),
        }
    }

    fn document(&self, doc: DocId) -> Location {
        let mut location = Location::file(self.path(doc));
        location.doc = Some(doc);
        location
    }

    /// The path of `doc`, shared with its other places.
    fn path(&self, doc: DocId) -> Arc<Utf8Path> {
        self.snapshot
            .document(doc)
            .map_or_else(super::no_file, |d| d.shared_path().clone())
    }

    fn at(&self, doc: DocId, source: &SourceText, range: Range<usize>) -> Location {
        let mut location = Location::in_source(self.path(doc), source.text(), range);
        location.doc = Some(doc);
        location
    }

    /// The ranges of the component `key` in its source text, in text order.
    fn ranges(source: &SourceText, key: AxiomKey) -> Vec<Range<usize>> {
        let mut ranges: Vec<Range<usize>> = source
            .spans(key)
            .into_iter()
            .flat_map(|span| span.ranges)
            .collect();
        ranges.sort_by_key(|r| r.start);
        ranges
    }

    /// The component `id`: the first of `needles` within its spans, else the whole component.
    fn component(&self, id: AxiomId, needles: Option<Needles>) -> Location {
        let Some(source) = self.sources.get(id.doc) else {
            let mut location = self.document(id.doc);
            location.axiom = Some(id);
            return location;
        };
        let ranges = Self::ranges(source, id.key);
        let mut location = match needles.and_then(|needles| find(source, &ranges, &needles)) {
            Some(range) => self.at(id.doc, source, range),
            None => match (ranges.first(), ranges.iter().map(|r| r.end).max()) {
                (Some(first), Some(end)) => self.at(id.doc, source, first.start..end),
                _ => self.document(id.doc),
            },
        };
        location.axiom = Some(id);
        location
    }

    /// How `iri` may be written in the text of `doc`: prefixed names first, then in angle brackets, as is.
    fn forms(&self, doc: DocId, iri: &Iri) -> Vec<String> {
        let iri: &str = iri;
        let mut out = Vec::new();
        if let Some(document) = self.snapshot.document(doc) {
            let mut prefixes: Vec<(&str, &str)> = document.prefixes().iter().collect();
            // The longest namespace first: the most specific prefix.
            prefixes.sort_by_key(|(_, ns)| std::cmp::Reverse(ns.len()));
            for (name, namespace) in prefixes {
                if let Some(local) = iri.strip_prefix(namespace)
                    && !local.is_empty()
                {
                    out.push(format!("{name}:{local}"));
                }
            }
        }
        out.push(format!("<{iri}>"));
        out.push(iri.to_owned());
        out
    }

    fn prefix(&self, doc: DocId, name: &str) -> Location {
        let Some(source) = self.sources.get(doc) else {
            return self.document(doc);
        };
        match prefix_place(source, name) {
            Some(range) => self.at(doc, source, range),
            None => self.document(doc),
        }
    }

    fn header(&self, doc: DocId, part: HeaderPart) -> Location {
        let Some(document) = self.snapshot.document(doc) else {
            return self.document(doc);
        };
        let Some((key, id)) = document.store().ontology_ids().next() else {
            return self.document(doc);
        };
        let axiom = AxiomId { doc, key };
        let Some(source) = self.sources.get(doc) else {
            let mut location = self.document(doc);
            location.axiom = Some(axiom);
            return location;
        };
        let iri = match part {
            HeaderPart::OntologyIri => id.iri.clone(),
            HeaderPart::VersionIri => id.viri.clone(),
        };
        let ranges = Self::ranges(source, key);
        // The ontology IRI is the subject of the header block (Turtle, RDF/XML), outside the spans.
        let mut search = ranges.clone();
        if let Some(block) = source.spans(key).first().map(|s| s.block)
            && let Some(block) = source.blocks().get(block)
        {
            search.insert(0, block.range.clone());
        }
        let mut location = match iri
            .as_ref()
            .and_then(|iri| find(source, &search, &Needles::Names(self.forms(doc, iri))))
        {
            Some(range) => self.at(doc, source, range),
            None => match ranges.first() {
                Some(first) => self.at(doc, source, first.clone()),
                None => self.document(doc),
            },
        };
        location.axiom = Some(axiom);
        location
    }
}

/// The name and colon of the declaration of the prefix `name` in `source`: in its prefix declarations, so that a
/// comment or a literal that spells one is passed over.
fn prefix_place(source: &SourceText, name: &str) -> Option<Range<usize>> {
    let declarations: Vec<Range<usize>> = source
        .blocks()
        .iter()
        .filter(|b| {
            matches!(
                b.kind,
                syntax::BlockKind::Directive
                    | syntax::BlockKind::Prefix
                    | syntax::BlockKind::Namespaces
            )
        })
        .map(|b| b.range.clone())
        .collect();
    // SPARQL's `PREFIX` in any case: the name with its colon as a token of a declaration.
    prefix_in(source.text(), &declarations, name).or_else(|| {
        find(
            source,
            &declarations,
            &Needles::Names(vec![format!("{name}:")]),
        )
    })
}

/// The name and colon of the declaration of the prefix `name` within `ranges` of `text`, in any format's form.
fn prefix_in(text: &syntax::Text, ranges: &[Range<usize>], name: &str) -> Option<Range<usize>> {
    prefix_forms(name).into_iter().find_map(|(pattern, mark)| {
        ranges.iter().find_map(|range| {
            let at = text.find_in(range.clone(), &pattern)?;
            Some(at + mark.start..at + mark.end)
        })
    })
}

/// The declarations of the prefix `name` as the formats write them, each with the part to mark: the name with its
/// colon (`p:`, `:`), in XML the colon with the name (`:p`) or, for the default namespace, `xmlns`.
fn prefix_forms(name: &str) -> Vec<(String, Range<usize>)> {
    let named = |lead: &str, tail: &str| {
        (
            format!("{lead}{name}:{tail}"),
            lead.len()..lead.len() + name.len() + 1,
        )
    };
    let mut forms = vec![
        named("@prefix ", ""),
        named("PREFIX ", ""),
        named("prefix ", ""),
        named("Prefix(", "="),
        named("Prefix: ", ""),
    ];
    forms.push(if name.is_empty() {
        ("xmlns=".to_owned(), 0.."xmlns".len())
    } else {
        (format!("xmlns:{name}="), 5..6 + name.len())
    });
    forms
}

/// How a literal may start in the text: its first line, up to 40 characters, after a quote.
fn literal_forms(text: &str) -> Vec<String> {
    let first: String = text
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(40)
        .collect();
    vec![
        format!("\"{first}"),
        format!("'{first}"),
        format!(">{first}"),
        first,
    ]
}

/// Whether `needle` at `range` of `text` is a whole token, not part of a longer name: `:A` neither in `:AB`,
/// `:Aé`, `:A.B` nor in `x:A`. A side the needle ends with a delimiter (`<…>`) needs no check.
fn is_token(text: &syntax::Text, range: Range<usize>, needle: &str) -> bool {
    let name = |c: char| model::prefixes::is_name_char(c) || c == ':';
    let char_at = |offset: usize| {
        text.slice(offset..text.ceil_char_boundary(offset + 1))
            .chars()
            .next()
    };
    let before = text.floor_char_boundary(range.start.saturating_sub(1));
    let left_open = needle.chars().next().is_some_and(name);
    if left_open && range.start > 0 && char_at(before).is_some_and(name) {
        return false;
    }
    let right_open = needle.chars().next_back().is_some_and(name);
    let next = char_at(range.end);
    let after_dot = || char_at(range.end + 1).is_some_and(name);
    !(right_open && (next.is_some_and(name) || (next == Some('.') && after_dot())))
}

/// The first of `needles` (in their order, then of the ranges) within `ranges` of `source`; literals and comments
/// as the parser reads them.
fn find(source: &SourceText, ranges: &[Range<usize>], needles: &Needles) -> Option<Range<usize>> {
    let text = source.text();
    let (needles, names) = match needles {
        Needles::Names(names) => (names, true),
        Needles::Literal(forms) => (forms, false),
    };
    // The literals and comments of a range, read when a name is first found in it.
    let mut quoted: Vec<Option<Vec<Range<usize>>>> = vec![None; ranges.len()];
    for needle in needles.iter().filter(|n| !n.is_empty()) {
        for (r, range) in ranges.iter().enumerate() {
            let mut from = range.start;
            while let Some(at) = text.find_in(from..range.end, needle) {
                let end = at + needle.len();
                let mut in_quotes = || {
                    quoted[r]
                        .get_or_insert_with(|| quoted_in(source, range.clone()))
                        .iter()
                        .any(|q| q.start <= at && end <= q.end)
                };
                if names && (!is_token(text, at..end, needle) || in_quotes()) {
                    // One byte on: the search leaves out the character it splits.
                    from = at + 1;
                    continue;
                }
                // A literal's form after its quote: the mark starts with the text.
                let start = if !names && needle.starts_with(['"', '\'', '>']) {
                    at + 1
                } else {
                    at
                };
                return Some(start..end);
            }
        }
    }
    None
}

/// What is looked for: the forms of a name, found as a token of its own outside literals and comments, or the forms
/// of the start of a literal.
enum Needles {
    Names(Vec<String>),
    Literal(Vec<String>),
}

/// The literals and comments of `source` that overlap `range`, without the datatype a literal names.
fn quoted_in(source: &SourceText, range: Range<usize>) -> Vec<Range<usize>> {
    source
        .tree()
        .highlights_in(range)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|h| match h.capture {
            // Functional and Manchester Syntax capture a literal with a datatype as a whole.
            "constant.builtin" => {
                let text = source.text().slice(h.range.clone());
                let end = text.rfind('"')?;
                Some(h.range.start..h.range.start + end + 1)
            }
            capture => (capture == "string" || capture.starts_with("comment")).then_some(h.range),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(text: &str) -> (commands::Writer, DocId) {
        let (parsed, source) = syntax::read_tolerant(syntax::SyntaxLanguage::Turtle, text, &[])
            .unwrap_or_else(|e| panic!("{e}"));
        let mut writer = commands::Writer::new();
        let doc = writer.add_document_with_source(
            "places.ttl".into(),
            Default::default(),
            parsed,
            source,
        );
        (writer, doc)
    }

    /// The bytes `locate` marks in `text`.
    fn marked(text: &str, locate: impl Fn(&Locator<'_>, DocId) -> Location) -> Option<String> {
        let (writer, doc) = loaded(text);
        let snapshot = writer.snapshot();
        let sources = writer.sources();
        let locator = Locator {
            snapshot: &snapshot,
            sources: &sources,
        };
        locate(&locator, doc)
            .range
            .map(|range| text[range].to_owned())
    }

    #[test]
    fn an_entity_without_declaration_has_the_same_place_each_time_its_file_opens() {
        let classes: String = ('A'..='H')
            .map(|c| format!(":{c} a owl:Class ; rdfs:subClassOf :Gone .\n"))
            .collect();
        let text = format!(
            "@prefix : <http://e/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
             @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n{classes}"
        );
        let place = || {
            let (writer, doc) = loaded(&text);
            let snapshot = writer.snapshot();
            let sources = writer.sources();
            let locator = Locator {
                snapshot: &snapshot,
                sources: &sources,
            };
            let iri = model::iri("http://e/Gone");
            locator.locate(&Target::Entity { doc, iri }).range
        };
        let first = place();
        assert_eq!(first.clone().map(|range| &text[range]), Some(":Gone"));
        for _ in 0..8 {
            assert_eq!(place(), first);
        }
    }

    #[test]
    fn locations_in_one_document_share_its_path() {
        let (writer, doc) =
            loaded("@prefix : <http://e/> .\n:A a <http://www.w3.org/2002/07/owl#Class> .\n");
        let snapshot = writer.snapshot();
        let sources = writer.sources();
        let locator = Locator {
            snapshot: &snapshot,
            sources: &sources,
        };
        let held = snapshot
            .document(doc)
            .map(|d| d.shared_path().clone())
            .unwrap_or_else(|| panic!("document"));
        let places = [
            locator.prefix(doc, ""),
            locator.document(doc),
            locator.locate(&Target::Entity {
                doc,
                iri: model::iri("http://e/A"),
            }),
        ];
        for place in &places {
            assert_eq!(place.file.as_str(), "places.ttl");
            assert!(Arc::ptr_eq(&place.file, &held));
        }
    }

    #[test]
    fn prefix_marks_its_name() {
        let text = "@prefix p: <http://e/p/> .\n@prefix : <http://e/> .\nPREFIX pr: <http://e/r/>\n\
                    @prefix zz: <http://e/z/> .\n";
        for (name, expected) in [("p", "p:"), ("", ":"), ("pr", "pr:"), ("zz", "zz:")] {
            let got = marked(text, |locator, doc| locator.prefix(doc, name));
            assert_eq!(got.as_deref(), Some(expected), "{name:?}");
        }
    }

    #[test]
    fn prefix_place_in_every_format() {
        for (text, name, expected) in [
            ("Prefix(p:=<http://e/>)", "p", "p:"),
            ("Prefix(:=<http://e/>)", "", ":"),
            ("Prefix: p: <http://e/>", "p", "p:"),
            ("Prefix: : <http://e/>", "", ":"),
            ("<rdf:RDF xmlns:p=\"http://e/\">", "p", ":p"),
            ("<rdf:RDF xmlns=\"http://e/\">", "", "xmlns"),
            ("prefix é: <http://e/>", "é", "é:"),
            ("@prefix 𝐀: <http://e/>", "𝐀", "𝐀:"),
        ] {
            let range = prefix_in(
                &syntax::Text::new(text),
                std::slice::from_ref(&(0..text.len())),
                name,
            )
            .unwrap_or_else(|| panic!("{text}"));
            assert_eq!(&text[range], expected, "{text}");
        }
    }

    #[test]
    fn a_prefix_declared_after_a_long_comment_is_found_in_its_declaration() {
        let mut text = "# @prefix zz: <http://old/> . ".to_owned();
        text.push_str(&"é".repeat(1 << 20));
        text.push_str("\n@prefix zz: <http://e/> .\nzz:a zz:p 1 .\n");
        let got = marked(&text, |locator, doc| {
            let location = locator.prefix(doc, "zz");
            assert_eq!(
                location.range.as_ref().map(|r| r.start),
                text.find("zz: <http://e/>")
            );
            location
        });
        assert_eq!(got.as_deref(), Some("zz:"));
    }

    #[test]
    fn the_start_of_a_literal_is_found_inside_its_quotes() {
        let text = "@prefix : <http://e/> .\n:a :p \"say hello\" .\n";
        let (writer, doc) = loaded(text);
        let sources = writer.sources();
        let source = sources.get(doc).unwrap_or_else(|| panic!("source"));
        let found = find(
            source,
            std::slice::from_ref(&(0..text.len())),
            &Needles::Literal(vec!["hello".to_owned()]),
        );
        let at = text.find("hello").unwrap_or_default();
        assert_eq!(found, Some(at..at + "hello".len()));
    }

    #[test]
    fn a_sparql_prefix_in_any_case_is_found() {
        let text = "Prefix zz: <http://e/>\nzz:a zz:p 1 .\n";
        assert_eq!(
            marked(text, |locator, doc| locator.prefix(doc, "zz")).as_deref(),
            Some("zz:")
        );
    }

    #[test]
    fn token_search_respects_characters_and_name_boundaries() {
        assert_eq!(
            {
                let text = "@prefix : <http://e/> .\n# :A\n:B :p \":A\" , :A .\n";
                let (writer, doc) = loaded(text);
                let sources = writer.sources();
                let source = sources.get(doc).unwrap_or_else(|| panic!("source"));
                find(
                    source,
                    std::slice::from_ref(&(0..text.len())),
                    &Needles::Names(vec![":A".to_owned()]),
                )
                .map(|r| r.start)
            },
            Some("@prefix : <http://e/> .\n# :A\n:B :p \":A\" , ".len()),
            "a name in a comment or a literal is passed over"
        );
        for (line, needle) in [
            ("é:AB é:A", "é:A"),
            (":Aé :A", ":A"),
            ("x:A :A", ":A"),
            (":AB :A", ":A"),
            (":A.B :A", ":A"),
            ("NonPizza Pizza", "Pizza"),
            ("PizzaBase Pizza", "Pizza"),
            ("𝐀:AB 𝐀:A", "𝐀:A"),
        ] {
            let text = format!("{line}\n");
            let (writer, doc) = loaded(&text);
            let sources = writer.sources();
            let source = sources.get(doc).unwrap_or_else(|| panic!("source"));
            let range = 0..line.len();
            let found = find(
                source,
                std::slice::from_ref(&range),
                &Needles::Names(vec![needle.to_owned()]),
            );
            let last = line.rfind(needle).unwrap_or_default();
            assert_eq!(found, Some(last..last + needle.len()), "{line:?}");
        }
    }
}
