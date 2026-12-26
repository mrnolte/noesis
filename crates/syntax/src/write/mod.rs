//! Format-preserving writing: model changes become minimal text edits.
//!
//! The writer (`commands`) changes the model first, then calls [`write_document`] for every changed document that
//! has a source text, before it commits. Only the blocks the change touches are rewritten, and inside them only
//! the parts that changed: Turtle at the level of properties and objects ([`turtle`]), Manchester at the level of
//! section entries of a frame ([`manchester`]). Everything else keeps its bytes. New text follows the style of the
//! document around it.
//!
//! Before accepting a result, the writer remaps added and touched components (RDF formats: by triples;
//! Manchester: by reading the affected blocks with Horned-OWL). Removed components must disappear unless their
//! triples still represent another component. Failure returns [`NotWritable`] and rejects the transaction.

mod fresh;
mod functional;
pub(crate) mod layout;
pub(crate) mod manchester;
pub(crate) mod prefixes;
mod problem;
mod rdf_plan;
pub(crate) mod rdf_xml;
mod reorder;
pub(crate) mod serialize;
mod serialize_xml;
mod turtle;

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use model::{AxiomKey, Comp, ComponentKind, ComponentStore, Document, Iri, Kinded};

use crate::block_read::Reader;
use crate::blocks::{Block, BlockKind, FrameKind, changed_errors};
use crate::facts::connected_blocks;
use crate::shift::{self, Delta, EditShape, edit_changes};
use crate::source::{Broken, NextSource, Regions, SourceText};
use crate::spans::{Location, RdfIndex, Span, SpanQuality};
use crate::text::Text;
use crate::{SyntaxLanguage, SyntaxTree};

pub use fresh::write_new;
pub use problem::{EditsError, Mismatch, NoForm, NoPlace, OnlyPart};
pub use reorder::{
    NoOwnOrder, Place, TextGroup, TextItem, group_items, group_of, move_before, move_in_text,
    position, reorder, reorder_text,
};

/// Blank node labels for the triples of new components, so that the blank nodes of different components and of
/// the document stay apart: each blank node of a component gets a label no earlier component got and the document
/// does not use.
pub(crate) struct FreshLabels<'a> {
    /// Whether the document uses a label.
    taken: &'a dyn Fn(&str) -> bool,
    /// The labels of the anonymous individuals written, which keep them.
    anonymous: std::collections::HashSet<Arc<str>>,
    next: usize,
}

impl<'a> FreshLabels<'a> {
    pub(crate) fn new(taken: &'a dyn Fn(&str) -> bool) -> FreshLabels<'a> {
        FreshLabels {
            taken,
            anonymous: std::collections::HashSet::new(),
            next: 0,
        }
    }

    /// Keeps the labels of the anonymous individuals of `triples` from fresh labels.
    pub(crate) fn reserve_anonymous(&mut self, triples: &[model::rdf::Triple]) {
        for term in triples.iter().flat_map(|t| [&t.subject, &t.object]) {
            if let model::rdf::Term::Anonymous(label) = term {
                self.anonymous.insert(Arc::clone(label));
            }
        }
    }

    /// The triples of one component, its blank nodes of structure relabelled; anonymous individuals keep theirs.
    pub(crate) fn relabel(&mut self, triples: Vec<model::rdf::Triple>) -> Vec<model::rdf::Triple> {
        use model::rdf::Term;
        let mut of: std::collections::HashMap<Arc<str>, Term> = std::collections::HashMap::new();
        let mut label = |term: Term| match term {
            Term::Blank(label) => of.entry(label).or_insert_with(|| self.fresh()).clone(),
            other => other,
        };
        triples
            .into_iter()
            .map(|t| model::rdf::Triple {
                subject: label(t.subject),
                predicate: t.predicate,
                object: label(t.object),
            })
            .collect()
    }

    fn fresh(&mut self) -> model::rdf::Term {
        loop {
            self.next += 1;
            let label = format!("genid{}", self.next);
            if !(self.taken)(&label) && !self.anonymous.contains(label.as_str()) {
                return model::rdf::Term::blank(label);
            }
        }
    }
}

/// One replacement in a text: the bytes in `range` become `text`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextEdit {
    /// The byte range in the old text.
    pub range: Range<usize>,
    /// The new text for it.
    pub text: String,
}

/// A text edits apply to: a string, or a source text ([`Text`]).
pub trait EditTarget {
    /// The length in bytes.
    fn byte_len(&self) -> usize;
    /// The bytes in `range`, if it fits and lies on character boundaries.
    fn part(&self, range: Range<usize>) -> Option<Cow<'_, str>>;
    /// Whether `range` fits and lies on character boundaries.
    fn holds(&self, range: Range<usize>) -> bool {
        self.part(range).is_some()
    }
}

impl EditTarget for str {
    fn byte_len(&self) -> usize {
        self.len()
    }

    fn part(&self, range: Range<usize>) -> Option<Cow<'_, str>> {
        self.get(range).map(Cow::Borrowed)
    }
}

impl EditTarget for String {
    fn byte_len(&self) -> usize {
        self.len()
    }

    fn part(&self, range: Range<usize>) -> Option<Cow<'_, str>> {
        self.get(range).map(Cow::Borrowed)
    }
}

impl EditTarget for Text {
    fn byte_len(&self) -> usize {
        self.len()
    }

    fn part(&self, range: Range<usize>) -> Option<Cow<'_, str>> {
        self.get(range)
    }

    fn holds(&self, range: Range<usize>) -> bool {
        range.start <= range.end
            && range.end <= self.len()
            && self.is_char_boundary(range.start)
            && self.is_char_boundary(range.end)
    }
}

impl TextEdit {
    /// `text` with this edit applied.
    pub fn apply(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len() + self.text.len());
        out.push_str(&text[..self.range.start]);
        out.push_str(&self.text);
        out.push_str(&text[self.range.end..]);
        out
    }

    /// The source text `text` with this edit applied; `text` stays.
    pub fn apply_to(&self, text: &Text) -> Text {
        text.edited(self.range.clone(), &self.text)
    }

    /// The edit that turns the result of this edit on `old` back into `old`.
    pub fn inverse<T: EditTarget + ?Sized>(&self, old: &T) -> TextEdit {
        TextEdit {
            range: self.range.start..self.range.start + self.text.len(),
            text: old
                .part(self.range.clone())
                .map(Cow::into_owned)
                .unwrap_or_default(),
        }
    }

    /// The edits that turn the result of `edits` (sorted, apart, all of `old`) back into `old`: sorted and apart in
    /// the new text.
    pub fn inverse_all<T: EditTarget + ?Sized>(edits: &[TextEdit], old: &T) -> Vec<TextEdit> {
        let mut delta = Delta::default();
        edits
            .iter()
            .map(|edit| {
                let start = delta.apply(edit.range.start);
                delta += edit.delta();
                TextEdit {
                    range: start..start + edit.text.len(),
                    text: old
                        .part(edit.range.clone())
                        .map(Cow::into_owned)
                        .unwrap_or_default(),
                }
            })
            .collect()
    }

    /// `first` (edits of a text, sorted and apart) and then `second` (edits of the text `first` makes, sorted and
    /// apart) as edits of the first text, sorted and apart; `None` if an edit of `second` touches text an edit of
    /// `first` wrote.
    pub fn compose_all(first: &[TextEdit], second: &[TextEdit]) -> Option<Vec<TextEdit>> {
        let mut out: Vec<TextEdit> = Vec::with_capacity(first.len() + second.len());
        for edit in second {
            // What the edits of `first` before it changed in length; none of them may reach it.
            let mut delta = Delta::default();
            for f in first {
                let start = delta.apply(f.range.start);
                let end = start + f.text.len();
                if edit.range.start <= end && start <= edit.range.end {
                    return None;
                }
                if end <= edit.range.start {
                    delta += f.delta();
                }
            }
            out.push(TextEdit {
                range: delta.unapply_range(&edit.range),
                text: edit.text.clone(),
            });
        }
        out.extend(first.iter().cloned());
        out.sort_by_key(|e| (e.range.start, e.range.end));
        out.windows(2)
            .all(|pair| pair[0].range.end < pair[1].range.start)
            .then_some(out)
    }

    /// The one edit that turns `old` into `new`: the region between their common prefix and suffix.
    pub fn between(old: &str, new: &str) -> TextEdit {
        difference(old, new)
    }

    /// The edits that turn `old` into `new`, sorted and apart, each of whole lines: what the texts share between
    /// distant changes is in none of them. Lines are matched by those that stand once in each text.
    pub fn by_lines(old: &str, new: &str) -> Vec<TextEdit> {
        let olds: Vec<&str> = old.split_inclusive('\n').collect();
        let news: Vec<&str> = new.split_inclusive('\n').collect();
        // How often a line stands in each text, and where last.
        let mut seen: HashMap<&str, [(usize, usize); 2]> = HashMap::new();
        for (side, lines) in [&olds, &news].into_iter().enumerate() {
            for (i, line) in lines.iter().enumerate() {
                let entry = &mut seen.entry(line).or_default()[side];
                *entry = (entry.0 + 1, i);
            }
        }
        let anchors: Vec<(usize, usize)> = olds
            .iter()
            .filter_map(|line| match seen[line] {
                [(1, i), (1, j)] => Some((i, j)),
                _ => None,
            })
            .collect();
        let mut out = Vec::new();
        let (mut i, mut j, mut at) = (0, 0, 0);
        let ends = std::iter::once((olds.len(), news.len()));
        for (next_i, next_j) in longest_rising(&anchors).into_iter().chain(ends) {
            let (gone, came) = (&olds[i..next_i], &news[j..next_j]);
            let same =
                |a: &mut dyn Iterator<Item = (&&str, &&str)>| a.take_while(|(a, b)| a == b).count();
            let head = same(&mut gone.iter().zip(came));
            let tail = same(&mut gone[head..].iter().rev().zip(came[head..].iter().rev()));
            let length = |lines: &[&str]| lines.iter().map(|line| line.len()).sum::<usize>();
            let start = at + length(&gone[..head]);
            let changed = &gone[head..gone.len() - tail];
            let edit = TextEdit {
                range: start..start + length(changed),
                text: came[head..came.len() - tail].concat(),
            };
            if !edit.is_noop() {
                out.push(edit);
            }
            at += length(gone);
            (i, j) = (next_i, next_j);
        }
        out
    }

    /// The one edit that does what `edits` do together. They all refer to `text` and must be sorted and must not
    /// overlap; insertions at the same place keep their order. The result leaves out what the edits leave as it
    /// was at the ends of the region they span; it takes time in proportion to that region.
    pub fn combine<T: EditTarget + ?Sized>(
        text: &T,
        edits: &[TextEdit],
    ) -> Result<TextEdit, EditsError> {
        let mut end = 0;
        for edit in edits {
            if !edit.fits(text) {
                return Err(EditsError::Outside(edit.range.clone()));
            }
            if edit.range.start < end {
                return Err(EditsError::OutOfOrder(edit.range.clone()));
            }
            end = edit.range.end;
        }
        let (Some(first), Some(last)) = (edits.first(), edits.last()) else {
            return Ok(TextEdit {
                range: 0..0,
                text: String::new(),
            });
        };
        let mut out = String::new();
        let mut at = first.range.start;
        for edit in edits {
            out.push_str(&text.part(at..edit.range.start).unwrap_or_default());
            out.push_str(&edit.text);
            at = edit.range.end;
        }
        Ok(TextEdit {
            range: first.range.start..last.range.end,
            text: out,
        }
        .trimmed(text))
    }

    /// The one edit of `text` that does what this edit (of `text`) and then `next` (of the text this edit makes) do;
    /// in time proportional to the region they span, trimmed like [`TextEdit::combine`]. `None` if either edit does
    /// not fit its text.
    pub fn compose<T: EditTarget + ?Sized>(&self, next: &TextEdit, text: &T) -> Option<TextEdit> {
        if !self.fits(text) {
            return None;
        }
        let delta = self.delta();
        // This edit's region in the text it makes, and the union with `next`'s region there.
        let mine = self.range.start..self.range.start + self.text.len();
        let start = mine.start.min(next.range.start);
        let end = mine.end.max(next.range.end);
        // A slice of the text this edit makes, within the union.
        let made = |from: usize, to: usize, out: &mut String| -> Option<()> {
            // Before this edit's region the made text is `text`, in it this edit's text, after it `text` moved.
            let before = from..to.min(mine.start);
            if !before.is_empty() {
                out.push_str(&text.part(before)?);
            }
            let inside = from.max(mine.start)..to.min(mine.end);
            if !inside.is_empty() {
                out.push_str(
                    self.text
                        .get(inside.start - mine.start..inside.end - mine.start)?,
                );
            }
            let after = from.max(mine.end)..to;
            if !after.is_empty() {
                out.push_str(&text.part(delta.unapply_range(&after))?);
            }
            Some(())
        };
        let made_len = delta.apply(text.byte_len());
        if next.range.start > next.range.end || next.range.end > made_len {
            return None;
        }
        let mut out = String::new();
        made(start, next.range.start, &mut out)?;
        out.push_str(&next.text);
        made(next.range.end, end, &mut out)?;
        // The union in `text`: before this edit's region positions are the same, after it they moved by `delta`.
        let old_start = start;
        let old_end = delta.unapply(end);
        Some(
            TextEdit {
                range: old_start..old_end,
                text: out,
            }
            .trimmed(text),
        )
    }

    /// This edit without the bytes at the start and the end of its range that it leaves as they were (`text` is the
    /// text it applies to).
    pub fn trimmed<T: EditTarget + ?Sized>(self, text: &T) -> TextEdit {
        let Some(old) = text.part(self.range.clone()) else {
            return self;
        };
        let inner = difference(&old, &self.text);
        TextEdit {
            range: self.range.start + inner.range.start..self.range.start + inner.range.end,
            text: inner.text,
        }
    }

    /// Whether the edit changes nothing.
    pub fn is_noop(&self) -> bool {
        self.range.is_empty() && self.text.is_empty()
    }

    /// Whether the edit is valid on `text`: in bounds and on character boundaries.
    pub fn fits<T: EditTarget + ?Sized>(&self, text: &T) -> bool {
        self.range.start <= self.range.end
            && self.range.end <= text.byte_len()
            && text.holds(self.range.clone())
    }
}

/// A prefix that a transaction set, changed or removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixChange {
    /// The prefix name; `""` is the default prefix.
    pub name: String,
    /// The namespace before, if the prefix was declared.
    pub old: Option<String>,
    /// The namespace after, if the prefix is declared.
    pub new: Option<String>,
}

/// The net change of one document in a transaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocChange {
    /// Components that went, with the value they had; a replaced component is here with its old value.
    pub removed: Vec<(AxiomKey, Arc<Comp>)>,
    /// Components that came, with their value; a replaced component is here with its new value.
    pub added: Vec<(AxiomKey, Arc<Comp>)>,
    /// Changed prefixes.
    pub prefixes: Vec<PrefixChange>,
}

impl DocChange {
    /// Whether nothing changed.
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.added.is_empty() && self.prefixes.is_empty()
    }
}

/// The source text after a change, and the change of the text as one edit of the old text.
#[derive(Clone, Debug)]
pub struct Written {
    /// The new source text with its spans.
    pub source: SourceText,
    /// The changed region of the old text and its new content; empty if the text did not change.
    pub edit: TextEdit,
    /// The same change as separate edits of the old text, sorted and apart: undo and redo replay these, so that the
    /// text between distant edits is not parsed again ([`replay_document`]).
    pub pieces: Vec<TextEdit>,
    /// Prefixes the text declares on its own (RDF/XML: namespaces of new element names, named as the OWL API
    /// names them); the writer adds them to the document's prefix table in the same transaction.
    pub prefixes: Vec<PrefixChange>,
}

/// Why a change cannot be written into the text. The writer rejects the transaction.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotWritable {
    /// A block the change touches has a syntax error, or the new text has one.
    #[error("the text has a syntax error in line {line}")]
    SyntaxError {
        /// The line, counted from 1.
        line: usize,
    },
    /// A removed or changed component has no exact place in the text.
    #[error("the component is not found in the text: {0}")]
    NotLocated(NoPlace),
    /// The component has no form in the syntax of the document (e.g. a general class axiom in Manchester Syntax).
    #[error("the component cannot be written in this syntax: {0}")]
    NoForm(NoForm),
    /// The text of the document keeps no order of its own to move items in.
    #[error(transparent)]
    NoOwnOrder(#[from] NoOwnOrder),
    /// A Manchester frame would lose its declaration but keep other entries, or a new frame lacks one.
    #[error("the frame of {0} needs its declaration")]
    NeedsDeclaration(String),
    /// The prefix is declared more than once in the text.
    #[error("prefix `{0}:` is declared more than once")]
    AmbiguousPrefix(String),
    /// The change touches only part of a nested structure of the text.
    #[error("the change touches only part of a nested structure: {0}")]
    Partial(OnlyPart),
    /// The written text does not map back to the model.
    #[error("the written text does not match the model: {0}")]
    Check(Mismatch),
    /// RDF has no form for the changed components as they are: their triples read back as other components (an
    /// equivalence of three classes as two equivalences of two).
    #[error(
        "RDF cannot hold these axioms as they are: {}; the text would read as: {}. Change the axioms, or keep them \
         in a format that holds them (Functional Syntax, OWL/XML)",
        describe_all(.components),
        describe_all(.reads_as)
    )]
    ReadsDifferently {
        /// The components the change adds or shares a triple with, sorted.
        components: Vec<Arc<Comp>>,
        /// What their triples read back as, sorted.
        reads_as: Vec<Arc<Comp>>,
    },
    /// The change would make text outside it read differently, which it leaves as it is.
    #[error("the change would make line {line} read differently")]
    ChangesElsewhere {
        /// The line, counted from 1.
        line: usize,
    },
    /// Manchester: a declaration the change adds or removes would make a frame that uses the entity, and that it
    /// leaves as it is, read differently.
    #[error("`{entity}` is used as {} in the frame in line {line}; change that use first", with_article(*used_as))]
    UsedElsewhere {
        /// The entity, as its declaration writes it.
        entity: String,
        /// What the frame takes it for.
        used_as: model::EntityKind,
        /// The first line of the frame, counted from 1.
        line: usize,
    },
}

/// Writes `change` into `source`: `before` is the document the text belongs to, `after` the document with the
/// change applied. Returns the new source text with its spans.
pub fn write_document(
    source: &SourceText,
    before: &Document,
    after: &Document,
    change: &DocChange,
) -> Result<Written, NotWritable> {
    write_document_with(source, before, after, change, true)
}

/// The edits of `source` that write the components of `phase`, by the planner of its language; prefixes RDF/XML
/// declares on its own go to `implicit`.
fn plan_components(
    source: &SourceText,
    after: &Document,
    phase: &Phase<'_>,
    implicit: &mut Vec<(String, String)>,
) -> Result<Vec<TextEdit>, NotWritable> {
    let language = source.tree().language();
    if matches!(language, SyntaxLanguage::Turtle | SyntaxLanguage::RdfXml) {
        check_reads_back(phase)?;
    }
    Ok(match language {
        SyntaxLanguage::Turtle => turtle::plan(source, after, phase)?,
        SyntaxLanguage::Manchester => manchester::plan(source, after, phase)?,
        SyntaxLanguage::Functional => functional::plan(source, after, phase)?,
        SyntaxLanguage::RdfXml => {
            let planned = rdf_xml::plan(source, after, phase)?;
            implicit.extend(planned.prefixes);
            planned.edits
        }
    })
}

/// The text of `source` with `change` written into it, as [`write_document`] writes it, and the prefixes RDF/XML
/// declares on its own; without the new source text: no spans, and no check that the text reads to `after` (the
/// caller reads the whole text back). For a whole document written anew, where mapping every block again would cost
/// as much as reading the text.
pub(crate) fn write_text(
    source: &SourceText,
    before: &Document,
    after: &Document,
    change: &DocChange,
) -> Result<(String, Vec<(String, String)>), NotWritable> {
    let language = source.tree().language();
    if after.format() == model::Format::NTriples && !change.prefixes.is_empty() {
        return Err(NotWritable::NoForm(NoForm::NTriplesPrefix));
    }
    let mut implicit: Vec<(String, String)> = Vec::new();
    let mut prefixed = None;
    if !change.prefixes.is_empty() {
        let edits = match language {
            SyntaxLanguage::RdfXml => {
                let planned = rdf_xml::plan_prefixes(source, after, &change.prefixes)?;
                implicit.extend(planned.prefixes);
                planned.edits
            }
            _ => prefixes::plan(source, after, &change.prefixes)?,
        };
        // The text with its prefixes is small and parsed again: the component planner abbreviates with them.
        prefixed = Some(finish(source, edits, &Phase::unchanged(before))?.0);
    }
    let base = prefixed.as_ref().unwrap_or(source);
    if change.removed.is_empty() && change.added.is_empty() {
        return Ok((base.text().to_string(), implicit));
    }
    let phase = Phase::new(language, before, after, change, &|label| {
        base.writes_blank_label(label)
    });
    let edits = plan_components(base, after, &phase, &mut implicit)?;
    let text = base.text();
    let edits = normalize(text, edits)?;
    let edit = TextEdit::combine(text, &edits).map_err(|err| NotWritable::Check(err.into()))?;
    Ok((edit.apply_to(text).to_string(), implicit))
}

/// [`write_document`]; `on_top` puts new items first in groups whose text order is preserved.
/// Fresh documents instead keep OWL API order.
pub(crate) fn write_document_with(
    source: &SourceText,
    before: &Document,
    after: &Document,
    change: &DocChange,
    on_top: bool,
) -> Result<Written, NotWritable> {
    check_not_stale(source, change)?;
    let language = source.tree().language();
    if after.format() == model::Format::NTriples && !change.prefixes.is_empty() {
        return Err(NotWritable::NoForm(NoForm::NTriplesPrefix));
    }
    // The source text so far, and its change as one edit of `source`'s text.
    let mut current: Option<(SourceText, TextEdit, Vec<TextEdit>)> = None;
    let mut implicit: Vec<(String, String)> = Vec::new();
    if !change.prefixes.is_empty() {
        let edits = match language {
            SyntaxLanguage::RdfXml => {
                let planned = rdf_xml::plan_prefixes(source, after, &change.prefixes)?;
                implicit.extend(planned.prefixes);
                planned.edits
            }
            _ => prefixes::plan(source, after, &change.prefixes)?,
        };
        let same = Phase::unchanged(before);
        current = Some(finish(source, edits, &same)?);
    }
    if !change.removed.is_empty() || !change.added.is_empty() {
        let base = current.as_ref().map_or(source, |(text, _, _)| text);
        let phase = Phase::new(language, before, after, change, &|label| {
            base.writes_blank_label(label)
        });
        let edits = plan_components(base, after, &phase, &mut implicit)?;
        let (next, edit, pieces) = finish(base, edits, &phase)?;
        current = Some(match current {
            // Prefixes and components changed: the pieces of both, or one piece where they meet.
            Some((_, before, first)) => {
                let edit = before
                    .compose(&edit, source.text())
                    .ok_or_else(|| NotWritable::Check(EditsError::NotComposed.into()))?;
                let pieces =
                    TextEdit::compose_all(&first, &pieces).unwrap_or_else(|| vec![edit.clone()]);
                (next, edit, pieces)
            }
            None => (next, edit, pieces),
        });
    }
    // Reordering is best effort: an item stays at its planned location if moving it fails validation.
    if on_top && matches!(language, SyntaxLanguage::Turtle | SyntaxLanguage::RdfXml) {
        let removed: HashSet<AxiomKey> = change.removed.iter().map(|(key, _)| *key).collect();
        let new_items: Vec<reorder::TextItem> = change
            .added
            .iter()
            .filter(|(key, _)| !removed.contains(key))
            .map(|(key, _)| reorder::TextItem::Component(*key))
            .chain(
                change
                    .prefixes
                    .iter()
                    .filter(|p| p.old.is_none() && p.new.is_some())
                    .map(|p| reorder::TextItem::Prefix(p.name.clone())),
            )
            .filter(|item| reorder::group_of(after, item).is_some())
            .collect();
        let mut new = reorder::NewItems::new(&new_items);
        for item in &new_items {
            let base = current.as_ref().map_or(source, |(text, _, _)| text);
            let Some(place) = reorder::place_of_new(base, after, item, &mut new) else {
                continue;
            };
            let edits = match reorder::move_edits(base, after, item, &place) {
                Ok(edits) if !edits.is_empty() => edits,
                Ok(_) => continue,
                Err(err) => {
                    tracing::debug!(%err, ?item, "a new item stays where it was written");
                    continue;
                }
            };
            let same = Phase::unchanged(after);
            let Ok((next, edit, pieces)) = finish(base, edits, &same) else {
                tracing::debug!(?item, "moving a new item does not check; it stays");
                continue;
            };
            current = Some(match current {
                Some((_, before, first)) => {
                    let Some(edit) = before.compose(&edit, source.text()) else {
                        return Err(NotWritable::Check(EditsError::NotComposed.into()));
                    };
                    let pieces = TextEdit::compose_all(&first, &pieces)
                        .unwrap_or_else(|| vec![edit.clone()]);
                    (next, edit, pieces)
                }
                None => (next, edit, pieces),
            });
        }
    }
    let (new, edit, pieces) = current.unwrap_or_else(|| {
        (
            source.clone(),
            TextEdit {
                range: 0..0,
                text: String::new(),
            },
            Vec::new(),
        )
    });
    debug_assert_eq!(
        &edit.apply_to(source.text()),
        new.text(),
        "the edit makes the new text"
    );
    let prefixes = implicit
        .into_iter()
        .filter(|(name, _)| after.prefixes().get(name).is_none())
        .map(|(name, namespace)| PrefixChange {
            name,
            old: None,
            new: Some(namespace),
        })
        .collect();
    Ok(Written {
        source: new,
        edit,
        pieces,
        prefixes,
    })
}

/// Like [`write_document`], but with the text edits given (undo and redo replay the pieces of the step, sorted and
/// apart): the result is checked like a written one.
pub fn replay_document(
    source: &SourceText,
    before: &Document,
    after: &Document,
    change: &DocChange,
    edits: &[TextEdit],
) -> Result<Written, NotWritable> {
    check_not_stale(source, change)?;
    if let Some(edit) = edits.iter().find(|edit| !edit.fits(source.text())) {
        return Err(NotWritable::Check(
            EditsError::Outside(edit.range.clone()).into(),
        ));
    }
    let phase = Phase::new(source.tree().language(), before, after, change, &|label| {
        source.writes_blank_label(label)
    });
    let (new, edit, pieces) = finish(source, edits.to_vec(), &phase)?;
    debug_assert_eq!(
        &edit.apply_to(source.text()),
        new.text(),
        "the edit makes the new text"
    );
    Ok(Written {
        source: new,
        edit,
        pieces,
        prefixes: Vec::new(),
    })
}

/// A command cannot change a stale component in a broken region.
fn check_not_stale(source: &SourceText, change: &DocChange) -> Result<(), NotWritable> {
    for (key, _) in &change.removed {
        if let Some(broken) = source.stale(*key) {
            return Err(NotWritable::SyntaxError {
                line: broken.line(source.text()),
            });
        }
    }
    Ok(())
}

/// What one round of edits changes: the components the old text stands for, those the new text must stand for,
/// and the difference.
pub(crate) struct Phase<'a> {
    /// The components of the old text.
    pub(crate) old: &'a ComponentStore,
    /// The components of the new text.
    pub(crate) new: &'a ComponentStore,
    /// The ontology IRI of the old and the new text (subject of imports and ontology annotations in Turtle).
    pub(crate) ontology_old: Option<Iri>,
    pub(crate) ontology_new: Option<Iri>,
    /// Removed components (old values).
    pub(crate) removed: Vec<(AxiomKey, Arc<Comp>)>,
    /// Added components (new values).
    pub(crate) added: Vec<(AxiomKey, Arc<Comp>)>,
}

impl<'a> Phase<'a> {
    fn unchanged(doc: &'a Document) -> Phase<'a> {
        let ontology = ontology_iri(doc);
        Phase {
            old: doc.store(),
            new: doc.store(),
            ontology_old: ontology.clone(),
            ontology_new: ontology,
            removed: Vec::new(),
            added: Vec::new(),
        }
    }

    /// `labelled`: whether a blank node label is written in the text of `before`.
    fn new(
        language: SyntaxLanguage,
        before: &'a Document,
        after: &'a Document,
        change: &DocChange,
        labelled: &dyn Fn(&str) -> bool,
    ) -> Phase<'a> {
        let ontology_old = ontology_iri(before);
        let ontology_new = ontology_iri(after);
        let mut removed = change.removed.clone();
        let mut added = change.added.clone();
        if !language.reads_blocks() {
            // Turtle, RDF/XML: an anonymous individual the text writes without label (`[ … ]`) is one node only
            // there; a triple about it elsewhere needs its label. Its name comes from its statement and from those
            // proposing the same label before it ([`model::rdf::BlankSeed`]), which the change may alter, so its
            // components are written anew, under the label; so are those of the individuals without label that
            // share a proposal key with it.
            let store = before.store();
            let mut inline: BTreeSet<Arc<str>> = BTreeSet::new();
            let touched =
                model::rdf::anonymous_labels(added.iter().chain(removed.iter()).map(|(_, c)| c));
            for label in touched {
                if store.has_anonymous(&label) && !labelled(&label) {
                    inline.insert(label);
                }
            }
            let keys: HashSet<u32> = inline
                .iter()
                .flat_map(|label| model::rdf::proposal_keys(label))
                .collect();
            if !keys.is_empty() {
                for label in store.anonymous_labels() {
                    if !labelled(label)
                        && model::rdf::proposal_keys(label).any(|key| keys.contains(&key))
                    {
                        inline.insert(Arc::clone(label));
                    }
                }
            }
            for label in inline {
                for (store, out) in [(before.store(), &mut removed), (after.store(), &mut added)] {
                    for key in store.by_anonymous(&label) {
                        if out.iter().all(|(k, _)| *k != key)
                            && let Some(comp) = store.get(key)
                        {
                            out.push((key, Arc::new(comp.clone())));
                        }
                    }
                }
            }
        }
        if !language.reads_blocks() && ontology_old != ontology_new {
            // Turtle, RDF/XML: imports and ontology annotations have the ontology IRI as subject; their triples change
            // with it.
            for kind in [ComponentKind::Import, ComponentKind::OntologyAnnotation] {
                for (store, out) in [(before.store(), &mut removed), (after.store(), &mut added)] {
                    for key in store.by_kind(kind) {
                        if out.iter().all(|(k, _)| *k != key)
                            && let Some(comp) = store.get(key)
                        {
                            out.push((key, Arc::new(comp.clone())));
                        }
                    }
                }
            }
        }
        Phase {
            old: before.store(),
            new: after.store(),
            ontology_old,
            ontology_new,
            removed,
            added,
        }
    }
}

pub(crate) fn ontology_iri(doc: &Document) -> Option<Iri> {
    doc.store()
        .ontology_ids()
        .next()
        .and_then(|(_, id)| id.iri.clone())
}

/// The name of `kind` with its article, for messages.
fn with_article(kind: model::EntityKind) -> &'static str {
    use model::EntityKind;
    match kind {
        EntityKind::Class => "a class",
        EntityKind::Datatype => "a datatype",
        EntityKind::ObjectProperty => "an object property",
        EntityKind::DataProperty => "a data property",
        EntityKind::AnnotationProperty => "an annotation property",
        EntityKind::NamedIndividual => "an individual",
    }
}

/// A short description of a component for messages.
pub fn describe(comp: &Comp) -> String {
    let text = format!("{:?}", comp.component);
    let mut short: String = text.chars().take(160).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    short
}

fn describe_all(comps: &[Arc<Comp>]) -> String {
    if comps.is_empty() {
        return "nothing".to_owned();
    }
    comps
        .iter()
        .map(|c| describe(c))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Turtle and RDF/XML: checks that the components `phase` adds, with the components of the new model that share a
/// triple with them, read back as themselves from their triples written once each. RDF has no form for some
/// components (an equivalence of three classes is two triples of two), and two components sharing a triple leave it
/// once in the text: the text would read as other components than the model has.
fn check_reads_back(phase: &Phase<'_>) -> Result<(), NotWritable> {
    use model::rdf::{RdfError, ReadBackError, Term, Triple};
    let checked = |c: &Comp| model::rdf::has_own_triples(c);
    let mut components: Vec<Arc<Comp>> = Vec::new();
    let mut keys: HashSet<AxiomKey> = HashSet::new();
    for (key, comp) in &phase.added {
        if checked(comp) && keys.insert(*key) {
            components.push(Arc::clone(comp));
        }
    }
    if components.is_empty() {
        return Ok(());
    }
    let ontology = phase.ontology_new.as_ref();
    // Only triples without blank nodes of structure can be shared: every component has those of its own; an
    // anonymous individual is a name like an IRI.
    let ground = |comp: &Arc<Comp>| -> Result<HashSet<Triple>, NotWritable> {
        Ok(model::rdf::triples(comp, ontology)
            .map_err(|_| NotWritable::NoForm(NoForm::Component(describe(comp))))?
            .into_iter()
            .filter(|t| !matches!(t.subject, Term::Blank(_)) && !matches!(t.object, Term::Blank(_)))
            .collect())
    };
    let mut shared: HashSet<Triple> = HashSet::new();
    for comp in &components {
        shared.extend(ground(comp)?);
    }
    // A component with one of these triples mentions its subject, and its object if that is an IRI: look among
    // the components mentioning the rarer of the two, each once; for an anonymous individual as subject, among those
    // mentioning it. Imports and ontology annotations have the ontology IRI as subject without mentioning it.
    let mut looked: HashSet<AxiomKey> = keys.clone();
    let mut uses: HashMap<Iri, usize> = HashMap::new();
    let mut count = |iri: &Iri| {
        *uses
            .entry(iri.clone())
            .or_insert_with(|| phase.new.by_iri(iri).count())
    };
    for triple in &shared {
        let subject = match &triple.subject {
            Term::Iri(subject) => subject,
            Term::Anonymous(label) => {
                for key in phase.new.by_anonymous(label) {
                    if looked.insert(key)
                        && let Some(other) = phase.new.get_shared(key)
                        && checked(other)
                        && !ground(other)?.is_disjoint(&shared)
                    {
                        components.push(Arc::clone(other));
                    }
                }
                continue;
            }
            Term::Blank(_) | Term::Literal(_) => continue,
        };
        let candidates: Vec<AxiomKey> = if ontology.is_some_and(|o| **o == **subject) {
            phase
                .new
                .by_kind(ComponentKind::Import)
                .chain(phase.new.by_kind(ComponentKind::OntologyAnnotation))
                .chain(phase.new.by_iri(&model::iri(subject)))
                .collect()
        } else {
            let subject = model::iri(subject);
            let rarer = match &triple.object {
                Term::Iri(object) => {
                    let object = model::iri(object);
                    if count(&object) < count(&subject) {
                        object
                    } else {
                        subject
                    }
                }
                _ => subject,
            };
            phase.new.by_iri(&rarer).collect()
        };
        for key in candidates {
            if !looked.insert(key) {
                continue;
            }
            let Some(other) = phase.new.get_shared(key) else {
                continue;
            };
            if checked(other) && !ground(other)?.is_disjoint(&shared) {
                components.push(Arc::clone(other));
            }
        }
    }
    match model::rdf::reads_differently(&components, ontology) {
        Ok(None) => Ok(()),
        // Sorted, so that the same reading back is the same value however the components were found.
        Ok(Some(mut reads_as)) => {
            components.sort();
            reads_as.sort();
            Err(NotWritable::ReadsDifferently {
                components,
                reads_as,
            })
        }
        Err(ReadBackError::Write(RdfError::Horned(err))) => {
            Err(NotWritable::NoForm(NoForm::Rdf(err.to_string())))
        }
        Err(ReadBackError::Write(RdfError::Panic(why))) => {
            Err(NotWritable::NoForm(NoForm::Rdf(why)))
        }
        Err(ReadBackError::Read(err)) => Err(NotWritable::Check(err.into())),
    }
}

/// The one edit that turns `old` into `new`: the region between their common prefix and suffix.
pub(crate) fn difference(old: &str, new: &str) -> TextEdit {
    let mut prefix = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(prefix) || !new.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let max_suffix = old.len().min(new.len()) - prefix;
    let mut suffix = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - suffix) || !new.is_char_boundary(new.len() - suffix) {
        suffix -= 1;
    }
    TextEdit {
        range: prefix..old.len() - suffix,
        text: new[prefix..new.len() - suffix].to_owned(),
    }
}

/// The longest run of `pairs`, sorted by their first value, whose second values rise too.
fn longest_rising(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    // For each length, the pair with the smallest second value that ends a run of it; for each pair, the one before.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::with_capacity(pairs.len());
    for (n, (_, second)) in pairs.iter().enumerate() {
        let length = ends.partition_point(|&end| pairs[end].1 < *second);
        before.push(length.checked_sub(1).map(|l| ends[l]));
        if length == ends.len() {
            ends.push(n);
        } else {
            ends[length] = n;
        }
    }
    let mut run: Vec<(usize, usize)> = std::iter::successors(ends.last().copied(), |&n| before[n])
        .map(|n| pairs[n])
        .collect();
    run.reverse();
    run
}

/// Sorts `edits`, merges touching ones and drops those without effect. Deletions may overlap: neighbours that both go
/// each take the blank line between them. Other overlapping edits are a bug of the caller.
fn normalize<T: EditTarget + ?Sized>(
    text: &T,
    mut edits: Vec<TextEdit>,
) -> Result<Vec<TextEdit>, NotWritable> {
    edits.retain(|e| text.part(e.range.clone()).is_none_or(|old| old != e.text));
    edits.sort_by_key(|e| (e.range.start, e.range.end));
    let mut out: Vec<TextEdit> = Vec::with_capacity(edits.len());
    for edit in edits {
        if !edit.fits(text) {
            return Err(NotWritable::Check(EditsError::Outside(edit.range).into()));
        }
        match out.last_mut() {
            Some(last)
                if edit.range.start < last.range.end
                    && edit.text.is_empty()
                    && last.text.is_empty() =>
            {
                last.range.end = last.range.end.max(edit.range.end);
            }
            Some(last) if edit.range.start < last.range.end => {
                return Err(NotWritable::Check(
                    EditsError::OutOfOrder(edit.range).into(),
                ));
            }
            Some(last) if edit.range.start == last.range.end => {
                last.range.end = edit.range.end;
                last.text.push_str(&edit.text);
            }
            _ => out.push(edit),
        }
    }
    Ok(out)
}

/// Applies `edits` to `source`, maps the components of `phase.new` to the new text and checks the result. Only the
/// components of the blocks the edits change, and the added ones, are mapped anew. Returns the
/// new source text, the edits as one edit of the old text and as separate edits.
fn finish(
    source: &SourceText,
    edits: Vec<TextEdit>,
    phase: &Phase<'_>,
) -> Result<(SourceText, TextEdit, Vec<TextEdit>), NotWritable> {
    let text = source.text();
    let edits = normalize(text, edits)?;
    let edit = TextEdit::combine(text, &edits).map_err(|err| NotWritable::Check(err.into()))?;
    // Separate edits avoid reparsing the text between distant changes.
    let tree: SyntaxTree = source
        .tree()
        .edited_all(edits.iter().map(|e| (e.range.clone(), e.text.as_str())))
        .map_err(|err| NotWritable::Check(err.into()))?;
    let shapes: Vec<EditShape> = edits.iter().map(TextEdit::shape).collect();
    let mut next = source.next(&tree, &shapes);
    let table = next.table();
    let new_blocks = table.blocks();
    let old_to_new = next.diff().old_to_new.clone();
    let affected_new: Vec<usize> = next.diff().changed_new().collect();

    let new_regions = shift::new_regions(&shapes);

    // XML is well-formed or not at all: an ill-formed text rejects the change.
    if let Some(error) = tree.unreadable() {
        return Err(NotWritable::SyntaxError {
            line: error.start.line_number(),
        });
    }
    for error in tree.errors() {
        let overlaps = |r: &Range<usize>| error.range.start <= r.end && r.start <= error.range.end;
        if new_regions.iter().any(overlaps)
            || affected_new.iter().any(|&i| overlaps(&new_blocks[i].range))
        {
            return Err(NotWritable::SyntaxError {
                line: error.start.line_number(),
            });
        }
    }
    // The broken regions outside the written text stay as they were; a change that would make one of them read
    // differently would leave the model apart from the text. RDF/XML: an `rdf:ID` that stops or starts to repeat
    // another. Turtle and Manchester errors belong to the text around them; their ranges move with error
    // recovery, which says nothing about how the text reads.
    let written = |range: &Range<usize>| {
        new_regions
            .iter()
            .any(|r| r.start <= range.start && range.end <= r.end)
    };
    if tree.language() == SyntaxLanguage::RdfXml
        && let Some(error) = changed_errors(source.tree(), &tree, &shapes)
            .into_iter()
            .find(|range| !written(range))
    {
        return Err(NotWritable::ChangesElsewhere {
            line: tree.text().line_number(error.start),
        });
    }

    let added: BTreeSet<AxiomKey> = phase.added.iter().map(|(key, _)| *key).collect();
    // Keys to map anew, and whether they must map exactly.
    let mut remap: Vec<(AxiomKey, bool)> = Vec::new();
    for (key, _) in &phase.removed {
        if phase.new.get(*key).is_none() {
            next.remove(*key);
        }
    }
    for &key in &added {
        next.remove(key);
        remap.push((key, true));
    }
    let touched: Vec<AxiomKey> = next.touched().iter().copied().collect();
    for key in touched {
        if added.contains(&key) {
            continue;
        }
        if phase.new.get(key).is_none() {
            next.remove(key);
            continue;
        }
        // The spans in unchanged blocks stay; the mapping finds the others.
        next.set_location(key, None);
        remap.push((key, next.was_exact(key)));
    }
    // Turtle: a directive that came, went, changed or moved changes how the statements using it read, however far
    // from the edit; their components must read as before.
    if tree.language() == SyntaxLanguage::Turtle {
        let diff = next.diff();
        let changed: Vec<(&SyntaxTree, &Block)> = affected_new
            .iter()
            .map(|&i| (&tree, &new_blocks[i]))
            .chain(
                diff.changed_old()
                    .map(|i| (source.tree(), &source.blocks()[i])),
            )
            .filter(|(_, block)| block.kind == BlockKind::Directive)
            .collect();
        if !changed.is_empty() {
            let names: Option<BTreeSet<String>> = changed
                .iter()
                .map(|(tree, block)| directive_prefix(&tree.text().slice(block.range.clone())))
                .collect();
            let using = (0..new_blocks.len()).filter(|&i| {
                new_blocks[i].kind != BlockKind::Directive
                    && !affected_new.contains(&i)
                    && names.as_ref().is_none_or(|names| {
                        uses_prefix(&tree.text().slice(new_blocks[i].range.clone()), names)
                    })
            });
            let old_blocks: Vec<usize> = using.filter_map(|i| diff.new_to_old[i]).collect();
            let present: BTreeSet<AxiomKey> = remap.iter().map(|(key, _)| *key).collect();
            for key in source.keys_in_blocks(old_blocks) {
                if !present.contains(&key) && phase.new.get(key).is_some() {
                    remap.push((key, next.was_exact(key)));
                }
            }
        }
    }

    if tree.language() == SyntaxLanguage::Manchester {
        let diff = next.diff();
        let came = affected_new.iter().map(|&i| new_blocks[i].kind);
        let went = diff.changed_old().map(|i| source.blocks()[i].kind);
        if came.chain(went).any(|kind| {
            matches!(
                kind,
                BlockKind::Frame(FrameKind::DataProperty | FrameKind::Datatype)
            )
        }) {
            check_frames_elsewhere(source, &tree, new_blocks, &diff.new_to_old)?;
        }
    }

    let text = source.text();
    let broken = shift_broken(source.broken(), &edits, text)?;
    let rejected: Vec<Range<usize>> = shift_broken(
        &source
            .rejected()
            .iter()
            .map(|range| Broken::at_start(range.clone()))
            .collect::<Vec<_>>(),
        &edits,
        text,
    )?
    .into_iter()
    .map(|region| region.range)
    .collect();
    let problems: Vec<Range<usize>> = shift_broken(
        &source
            .problems()
            .iter()
            .map(|range| Broken::at_start(range.clone()))
            .collect::<Vec<_>>(),
        &edits,
        text,
    )?
    .into_iter()
    .map(|region| region.range)
    .collect();
    let excluded: Vec<usize> = if rejected.is_empty() {
        Vec::new()
    } else {
        (0..new_blocks.len())
            .filter(|&i| rejected.contains(&new_blocks[i].range))
            .collect()
    };

    match tree.language() {
        SyntaxLanguage::Turtle | SyntaxLanguage::RdfXml => {
            let turtle = tree.language() == SyntaxLanguage::Turtle;
            // Turtle: changed directives change how every statement reads; then all of them are evaluated.
            let directives = turtle
                && (affected_new
                    .iter()
                    .any(|&i| new_blocks[i].kind == BlockKind::Directive)
                    || next
                        .diff()
                        .changed_old()
                        .any(|i| source.blocks()[i].kind == BlockKind::Directive));
            let facts = turtle && !affected_new.is_empty();
            if !remap.is_empty() || !phase.removed.is_empty() || facts || directives {
                let index = if directives {
                    RdfIndex::excluding(&tree, &excluded)
                } else {
                    // Include the blocks of remapped and removed components as well as directly edited blocks.
                    let mut only: BTreeSet<usize> = affected_new.iter().copied().collect();
                    for (key, _) in &remap {
                        only.extend(next.spans(*key).iter().map(|s| s.block));
                    }
                    for (key, _) in &phase.removed {
                        only.extend(
                            source
                                .spans(*key)
                                .iter()
                                .filter_map(|s| old_to_new.get(s.block).copied().flatten()),
                        );
                    }
                    let only: Vec<usize> = if turtle {
                        connected_blocks(
                            &tree,
                            &table,
                            next.facts(),
                            &affected_new,
                            &mut only,
                            |_| true,
                        );
                        only.into_iter().collect()
                    } else {
                        let only: Vec<usize> = only.into_iter().collect();
                        source
                            .xml_facts()
                            .kept(source.block_table(), &table, next.diff())
                            .connected(&tree, &table, &affected_new, &only)
                    };
                    RdfIndex::of_blocks(&tree, new_blocks, &excluded, &only)
                };
                let index = index.name_individuals(&|label| phase.new.has_anonymous(label));
                remap_rdf(phase, &remap, &index, new_blocks, &mut next)?;
                if turtle {
                    let which: Vec<usize> = if directives {
                        (0..new_blocks.len()).collect()
                    } else {
                        affected_new.clone()
                    };
                    next.update_facts(&tree, &index, &which, directives, &new_regions);
                }
            }
        }
        SyntaxLanguage::Manchester | SyntaxLanguage::Functional => {
            remap_blocks(&tree, new_blocks, &affected_new, phase, &remap, &mut next)?
        }
    }
    let stale = source
        .stale_map()
        .iter()
        .filter(|(key, _)| phase.new.get(**key).is_some())
        .map(|(key, stale)| (*key, *stale))
        .collect();
    let regions = Regions {
        broken,
        stale,
        rejected,
        problems,
    };
    Ok((next.finish(tree, regions), edit, edits))
}

/// Manchester: a `DataProperty:` or `Datatype:` frame that came or went decides how every frame that uses its entity
/// reads (`:p some :D` is an object or a data restriction). The change leaves those frames as they are, so they must
/// read as before.
fn check_frames_elsewhere(
    source: &SourceText,
    tree: &SyntaxTree,
    blocks: &[Block],
    new_to_old: &[Option<usize>],
) -> Result<(), NotWritable> {
    let (old, new) = (
        crate::manchester::Reader::new(source.tree(), source.blocks()),
        crate::manchester::Reader::new(tree, blocks),
    );
    let changed = old.changed_stubs(&new);
    if changed.is_empty() {
        return Ok(());
    }
    // A read gives the axioms of a frame in any order.
    let reads = |reader: &crate::manchester::Reader<'_>, i| {
        reader
            .try_block(i)
            .map(|axioms| axioms.into_iter().collect::<HashSet<_>>())
    };
    for (i, block) in blocks.iter().enumerate() {
        let Some(before) = new_to_old[i] else {
            continue;
        };
        let body = tree.text().slice(block.range.clone());
        let used: Vec<_> = changed.iter().filter(|s| s.may_be_in(&body)).collect();
        if used.is_empty() {
            continue;
        }
        let was = reads(&old, before);
        if was != reads(&new, i) {
            // In the text as it stays.
            let line = source
                .text()
                .line_number(source.blocks()[before].range.start);
            // A name can be there for another reason (in a comment, as part of a longer one); if only several changes
            // together decide, none is named.
            let alone = used
                .iter()
                .find(|stub| reads(&old.after(stub), before) != was);
            return Err(match alone {
                Some(stub) => NotWritable::UsedElsewhere {
                    entity: stub.entity().to_owned(),
                    used_as: stub.used_as(),
                    line,
                },
                None => NotWritable::ChangesElsewhere { line },
            });
        }
    }
    Ok(())
}

/// The prefix name the Turtle directive `text` declares; `None` for a base directive, which every relative IRI
/// uses.
fn directive_prefix(text: &str) -> Option<String> {
    let trimmed = text.trim_start();
    let keyword = trimmed.split_whitespace().next()?.to_ascii_lowercase();
    if keyword.ends_with("base") {
        return None;
    }
    let rest = trimmed[keyword.len()..].trim_start();
    Some(rest.split(':').next().unwrap_or_default().trim().to_owned())
}

/// Whether `text` may use one of the prefixes `names`: a `name:` not preceded by a character of a longer name.
/// A use inside a string counts too; checking one statement more does no harm.
fn uses_prefix(text: &str, names: &BTreeSet<String>) -> bool {
    names.iter().any(|name| {
        let pattern = format!("{name}:");
        text.match_indices(&pattern).any(|(at, _)| {
            text[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')))
        })
    })
}

/// The broken regions of `text` moved by `edits`; an edit into a broken region is a syntax error.
fn shift_broken(
    broken: &[Broken],
    edits: &[TextEdit],
    text: &Text,
) -> Result<Vec<Broken>, NotWritable> {
    broken
        .iter()
        .map(|region| {
            let r = &region.range;
            if edits.iter().any(|e| edit_changes(&e.range, r)) {
                return Err(NotWritable::SyntaxError {
                    line: region.line(text),
                });
            }
            let delta = edits
                .iter()
                .filter(|e| e.range.end <= r.start)
                .fold(Delta::default(), |sum, e| sum + e.delta());
            Ok(region.moved(delta))
        })
        .collect()
}

/// Turtle and RDF/XML: maps `remap` anew in the triples of `index` and checks that no removed component is still
/// in it.
fn remap_rdf(
    phase: &Phase<'_>,
    remap: &[(AxiomKey, bool)],
    index: &RdfIndex,
    blocks: &[Block],
    next: &mut NextSource<'_>,
) -> Result<(), NotWritable> {
    for &(key, exact) in remap {
        let Some(comp) = phase.new.get(key) else {
            continue;
        };
        if model::says_nothing(comp) {
            continue;
        }
        let comp = Arc::new(comp.clone());
        let (found, location) = index.spans(&comp, phase.ontology_new.as_ref(), blocks);
        let complete = !found.is_empty() && found.iter().all(|s| s.quality == SpanQuality::Exact);
        if exact && !complete {
            return Err(NotWritable::Check(Mismatch::Missing(describe(&comp))));
        }
        next.set(key, found, location);
    }
    for (_, comp) in &phase.removed {
        let still_modelled = phase.new.find(comp).is_some()
            || phase.new.logically_equal(&comp.component).next().is_some()
            || same_header_triple(phase.new, comp)
            || same_ontology_iri(phase.new, comp);
        if !still_modelled && index.find(comp, phase.ontology_old.as_ref()).complete {
            return Err(NotWritable::Check(Mismatch::StillThere(describe(comp))));
        }
    }
    Ok(())
}

/// Whether `new` has an ontology annotation with the triple of the ontology annotation `comp`: annotating it only
/// adds a reification, its triple stays.
fn same_header_triple(new: &ComponentStore, comp: &Comp) -> bool {
    let Some(triple) = model::annotation::header_triple(&comp.component) else {
        return false;
    };
    new.by_kind(ComponentKind::OntologyAnnotation).any(|key| {
        new.get(key)
            .and_then(|c| model::annotation::header_triple(&c.component))
            == Some(triple)
    })
}

/// Whether `comp` is an ontology id whose ontology IRI `new` still has: changing only the version IRI keeps the
/// triple `<iri> a owl:Ontology`.
fn same_ontology_iri(new: &ComponentStore, comp: &Comp) -> bool {
    let model::Component::OntologyID(old) = &comp.component else {
        return false;
    };
    old.iri.is_some() && new.ontology_ids().any(|(_, id)| id.iri == old.iri)
}

fn remap_blocks(
    tree: &SyntaxTree,
    blocks: &[Block],
    affected: &[usize],
    phase: &Phase<'_>,
    remap: &[(AxiomKey, bool)],
    next: &mut NextSource<'_>,
) -> Result<(), NotWritable> {
    let readable: Vec<usize> = affected
        .iter()
        .copied()
        .filter(|&i| {
            matches!(
                blocks[i].kind,
                BlockKind::Frame(_) | BlockKind::Misc | BlockKind::Header | BlockKind::Axiom
            )
        })
        .collect();
    let mut seen: HashSet<AxiomKey> = HashSet::new();
    if !readable.is_empty() {
        let reader = Reader::new(tree, blocks);
        for &i in &readable {
            for comp in reader.block(i) {
                if comp.kind() == ComponentKind::DocIRI {
                    continue;
                }
                let Some(key) = phase.new.find(&comp) else {
                    // An empty header the model does not keep (a stale ontology id stays) needs no place.
                    if model::says_nothing(&comp) {
                        continue;
                    }
                    return Err(NotWritable::Check(Mismatch::Unknown(describe(&comp))));
                };
                seen.insert(key);
                let mut spans = next.spans(key);
                spans.push(Span {
                    block: i,
                    ranges: vec![blocks[i].range.clone()],
                    quality: SpanQuality::Exact,
                });
                let location = Location { block: i, item: 0 };
                let location = next.location(key).map_or(location, |l| l.min(location));
                next.set(key, spans, Some(location));
            }
        }
    }
    for &(key, _) in remap {
        let Some(comp) = phase.new.get(key) else {
            continue;
        };
        if !model::says_nothing(comp) && !seen.contains(&key) {
            return Err(NotWritable::Check(Mismatch::Missing(describe(comp))));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply_all(text: &str, edits: &[TextEdit]) -> String {
        let mut out = text.to_owned();
        for edit in edits.iter().rev() {
            out.replace_range(edit.range.clone(), &edit.text);
        }
        out
    }

    #[test]
    fn composed_pieces_stay_apart_and_invert() {
        let text = "aaaa bbbb cccc dddd";
        let first = [TextEdit {
            range: 0..4,
            text: "AAAAAA".to_owned(),
        }];
        let middle = apply_all(text, &first);
        let second = [
            TextEdit {
                range: 12..16,
                text: "C".to_owned(),
            },
            TextEdit {
                range: 17..21,
                text: "DDDDD".to_owned(),
            },
        ];
        let after = apply_all(&middle, &second);
        let Some(pieces) = TextEdit::compose_all(&first, &second) else {
            panic!("the edits are apart");
        };
        assert_eq!(pieces.len(), 3);
        assert_eq!(apply_all(text, &pieces), after);
        assert_eq!(
            apply_all(&after, &TextEdit::inverse_all(&pieces, text)),
            text
        );
        // An edit of what `first` wrote is no separate piece.
        let into = [TextEdit {
            range: 2..3,
            text: "x".to_owned(),
        }];
        assert!(TextEdit::compose_all(&first, &into).is_none());
    }

    #[test]
    fn difference_is_the_changed_region() {
        let edit = difference("abcäxyz", "abcäQxyz");
        assert_eq!(edit.range, 5..5);
        assert_eq!(edit.text, "Q");
        assert_eq!(edit.apply("abcäxyz"), "abcäQxyz");
        assert_eq!(edit.inverse("abcäxyz").apply("abcäQxyz"), "abcäxyz");
        let edit = difference("aaa", "aa");
        assert_eq!(edit.apply("aaa"), "aa");
        let edit = difference("ä", "ö");
        assert_eq!(edit.range, 0..2);
    }

    #[test]
    fn combine_makes_one_edit_of_several() {
        let edit = |range: Range<usize>, text: &str| TextEdit {
            range,
            text: text.to_owned(),
        };
        let text = "abcdef";
        let one =
            TextEdit::combine(text, &[edit(1..2, "X"), edit(4..4, "Y"), edit(4..4, "Z")]).unwrap();
        assert_eq!(
            one.apply(text),
            "aXcdYZef",
            "insertions at one place keep their order"
        );
        assert_eq!(one, edit(1..4, "XcdYZ"));
        assert!(TextEdit::combine(text, &[edit(2..4, ""), edit(3..5, "")]).is_err());
        assert!(TextEdit::combine(text, &[edit(4..5, ""), edit(1..2, "")]).is_err());
        assert!(TextEdit::combine(text, &[edit(5..9, "")]).is_err());
        assert!(TextEdit::combine(text, &[]).unwrap().is_noop());
    }

    proptest::proptest! {
        #[test]
        fn compose_equals_applying_both(
            text in "[a-cä
    ]{0,24}",
            a in (0usize..30, 0usize..30, "[a-cä]{0,4}"),
            b in (0usize..30, 0usize..30, "[a-cä]{0,4}"),
        ) {
            // Two edits snapped to character boundaries of the texts they apply to.
            let snap = |text: &str, x: usize| text.floor_char_boundary(x);
            let edit = |text: &str, (x, y, new): (usize, usize, String)| {
                let (x, y) = (snap(text, x), snap(text, y));
                TextEdit {
                    range: x.min(y)..x.max(y),
                    text: new,
                }
            };
            let first = edit(&text, a);
            let middle = first.apply(&text);
            let second = edit(&middle, b);
            let both = first.compose(&second, &text).unwrap();
            proptest::prop_assert_eq!(both.apply(&text), second.apply(&middle));
            proptest::prop_assert!(both.fits(&text));
        }
    }

    #[test]
    fn combine_trims_what_stays() {
        let edit = |range: Range<usize>, text: &str| TextEdit {
            range,
            text: text.to_owned(),
        };
        // Replacing `bcd` by `bXd` changes only `c`.
        assert_eq!(
            TextEdit::combine("abcde", &[edit(1..4, "bXd")]).unwrap(),
            edit(2..3, "X")
        );
    }

    #[test]
    fn edits_by_lines_make_the_new_text_and_leave_shared_lines_alone() {
        let old = "a\nb\nc\nd\ne\nf\n";
        let edits = TextEdit::by_lines(old, "x\na\nb\nc\nd\ny\nf\n");
        let edit = |range, text: &str| TextEdit {
            range,
            text: text.to_owned(),
        };
        assert_eq!(edits, [edit(0..0, "x\n"), edit(8..10, "y\n")]);
        let texts = [
            "",
            "a",
            "a\n",
            "a\nb\nc",
            "c\nb\na\n",
            "a\na\nb\na\n",
            "a\na\na\n",
            "a\r\nb\r\n",
            "\u{feff}a\nb\n",
            "ä\n😀\nb\n",
            old,
        ];
        for old in texts {
            for new in texts {
                let edits = TextEdit::by_lines(old, new);
                assert!(
                    edits.windows(2).all(|w| w[0].range.end < w[1].range.start),
                    "{edits:?}"
                );
                let edit = TextEdit::combine(old, &edits).unwrap();
                assert_eq!(edit.apply(old), new, "{old:?}");
            }
        }
    }

    #[test]
    fn normalize_merges_touching_edits() {
        let edits = vec![
            TextEdit {
                range: 3..3,
                text: "y".into(),
            },
            TextEdit {
                range: 1..3,
                text: "x".into(),
            },
        ];
        assert_eq!(
            normalize("abcd", edits).unwrap(),
            vec![TextEdit {
                range: 1..3,
                text: "xy".into()
            }]
        );
        let overlapping = |text: &str| {
            vec![
                TextEdit {
                    range: 0..2,
                    text: String::new(),
                },
                TextEdit {
                    range: 1..3,
                    text: text.into(),
                },
            ]
        };
        assert!(normalize("abcd", overlapping("x")).is_err());
        assert_eq!(
            normalize("abcd", overlapping("")).unwrap(),
            vec![TextEdit {
                range: 0..3,
                text: String::new()
            }],
            "deletions of neighbours"
        );
    }

    #[test]
    fn directives_name_their_prefix_and_statements_their_uses() {
        assert_eq!(
            directive_prefix("@prefix ex: <http://e/> ."),
            Some("ex".to_owned())
        );
        assert_eq!(
            directive_prefix("PREFIX : <http://e/>"),
            Some(String::new())
        );
        assert_eq!(directive_prefix("@base <http://e/> ."), None);
        assert_eq!(directive_prefix("BASE <http://e/>"), None);
        let ex: BTreeSet<String> = ["ex".to_owned()].into();
        let default: BTreeSet<String> = [String::new()].into();
        assert!(uses_prefix("ex:A a owl:Class .", &ex));
        assert!(uses_prefix(":B rdfs:subClassOf ( ex:A ) .", &ex));
        assert!(!uses_prefix("dex:A a owl:Class .", &ex));
        assert!(uses_prefix(":A a owl:Class .", &default));
        assert!(!uses_prefix("<http://e/A> a owl:Class .", &default));
    }
}
