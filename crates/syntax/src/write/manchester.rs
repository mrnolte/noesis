//! Manchester model changes as edits of frame heads and section entries.
//!
//! A frame is a head (`Class: :A`) and sections (`SubClassOf: …`), a section a keyword and entries separated by
//! commas. Every entry of a frame the change touches is read on its own (head, keyword and entry, as in the span
//! mapping), so it is known which component it stands for. Entries of removed components go with their
//! separator; all others keep their bytes, comments included. New components are written by Horned-OWL
//! ([`model::manchester`]); their section and entry are taken from its output and put into the frame of their
//! subject in the style of the text. The `Ontology:` header is handled like a frame: imports and annotations are
//! its sections, the ontology IRI and version IRI its head.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use model::manchester::{render, render_with_declarations};
use model::{Comp, Component, ComponentKind, Document, Kinded};
use tree_sitter::Node;

use crate::blocks::{Block, BlockKind, BlockNodes, FrameKind};
use crate::manchester::Reader;
use crate::source::SourceText;
use crate::text::Text;
use crate::write::layout::{Asides, List, Piece, deletion_range, eol};
use crate::write::{NotWritable, Phase, TextEdit, describe};
use crate::{SyntaxLanguage, SyntaxTree, parse};

/// Sections that hold exactly one entry (one axiom).
const SINGLE: [&str; 5] = [
    "has_key",
    "sub_property_chain",
    "disjoint_union_of",
    "datatype_equavalent_to",
    "import",
];

/// Keywords of sections that a new entry never joins.
const SINGLE_KEYWORDS: [&str; 4] = [
    "Import:",
    "HasKey:",
    "SubPropertyChain:",
    "DisjointUnionOf:",
];

/// One section of a frame or header.
#[derive(Clone, Debug)]
struct Section {
    range: Range<usize>,
    keyword: Range<usize>,
    entries: Vec<Range<usize>>,
    single: bool,
}

/// The head and sections of a frame or header.
#[derive(Clone, Debug)]
pub(crate) struct View {
    head_end: usize,
    sections: Vec<Section>,
}

impl View {
    /// Whether the frame has sections, not only a head.
    pub(crate) fn has_sections(&self) -> bool {
        !self.sections.is_empty()
    }
}

/// The layout of frames in the text.
#[derive(Clone, Debug)]
struct FrameStyle {
    eol: &'static str,
    /// Before a section (from the head or the previous section).
    section_gap: String,
    /// Between a section keyword and its first entry.
    keyword_gap: String,
    /// Between two entries of a section, if the text shows it.
    entry_gap: Option<String>,
    /// Between two frames.
    frame_gap: String,
}

impl FrameStyle {
    fn entry_gap(&self, keyword_gap: &str) -> String {
        match &self.entry_gap {
            Some(gap) => gap.clone(),
            None => derived_entry_gap(keyword_gap, self.eol),
        }
    }
}

/// `, ` for entries on one line with their keyword, else `,` and a line end with the indentation of the first
/// entry.
fn derived_entry_gap(keyword_gap: &str, eol: &str) -> String {
    match keyword_gap.rfind('\n') {
        Some(i) => format!(",{eol}{}", &keyword_gap[i + 1..]),
        None => ", ".to_owned(),
    }
}

/// Where a new component goes.
enum Target {
    /// Entries `(keyword, text)` in the frame of `subject`.
    Frame {
        kind: FrameKind,
        subject: String,
        entries: Vec<(String, String)>,
    },
    /// A new misc block.
    Misc(String),
    /// A new frame with this head, for a declaration.
    NewFrame {
        kind: FrameKind,
        subject: String,
        head: String,
    },
    /// The new head of the header (ontology IRI and version IRI).
    Head(Head),
    /// An entry of the header (import, ontology annotation).
    HeaderEntry(String, String),
}

/// A frame to create for a new declaration, with the entries of other new components of its subject.
struct NewFrame {
    key: (FrameKind, String),
    head: String,
    entries: Vec<(String, String)>,
}

/// The ontology IRI and version IRI of a new header head: the full IRI and the text Horned-OWL writes for it.
#[derive(Clone, Debug, Default)]
struct Head {
    iri: Option<(String, String)>,
    version: Option<(String, String)>,
}

/// The edits that write the change of `phase` into the Manchester text of `source`.
pub(crate) fn plan(
    source: &SourceText,
    after: &Document,
    phase: &Phase<'_>,
) -> Result<Vec<TextEdit>, NotWritable> {
    let text = source.text();
    let tree = source.tree();
    let blocks = source.blocks();
    let reader = Reader::new(tree, blocks);
    let prefixes: HashMap<String, String> = tree.prefixes().into_iter().collect();
    let render_prefixes: Vec<(String, String)> = after
        .prefixes()
        .iter()
        .map(|(name, namespace)| (name.to_owned(), namespace.to_owned()))
        .collect();
    let colon = uses_colon_default(tree);
    let style = detect_style(tree, blocks, eol(after));

    // Removed components by block.
    let mut removals: BTreeMap<usize, HashSet<Arc<Comp>>> = BTreeMap::new();
    for (key, comp) in &phase.removed {
        if comp.kind() == ComponentKind::DocIRI {
            continue;
        }
        let spans = source.spans(*key);
        if spans.is_empty() {
            return Err(NotWritable::NotLocated(describe(comp)));
        }
        for span in spans {
            removals
                .entry(span.block)
                .or_default()
                .insert(Arc::clone(comp));
        }
    }

    // Where added components go.
    let mut targets: Vec<Target> = Vec::new();
    for (_, comp) in &phase.added {
        if comp.kind() == ComponentKind::DocIRI {
            continue;
        }
        targets.push(target(comp, after, &render_prefixes, &prefixes, colon)?);
    }
    let frame_index: HashMap<(FrameKind, String), usize> = blocks
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(i, block)| match (block.kind, &block.subject) {
            (BlockKind::Frame(kind), Some(subject)) => {
                Some(((kind, expand(&text.slice(subject.clone()), &prefixes)?), i))
            }
            _ => None,
        })
        .collect();
    let header = blocks.iter().position(|b| b.kind == BlockKind::Header);
    let mut block_additions: BTreeMap<usize, Vec<(String, String)>> = BTreeMap::new();
    let mut new_head: Option<Head> = None;
    let mut new_frames: Vec<NewFrame> = Vec::new();
    let mut new_misc: Vec<String> = Vec::new();
    for t in &targets {
        if let Target::NewFrame {
            kind,
            subject,
            head,
        } = t
        {
            new_frames.push(NewFrame {
                key: (*kind, subject.clone()),
                head: head.clone(),
                entries: Vec::new(),
            });
        }
    }
    for t in targets {
        match t {
            Target::NewFrame { .. } => {}
            Target::Frame {
                kind,
                subject,
                entries,
            } => {
                let key = (kind, subject);
                if let Some(&b) = frame_index.get(&key) {
                    block_additions.entry(b).or_default().extend(entries);
                } else if let Some(frame) = new_frames.iter_mut().find(|f| f.key == key) {
                    frame.entries.extend(entries);
                } else {
                    return Err(NotWritable::NeedsDeclaration(key.1));
                }
            }
            Target::Misc(misc) => new_misc.push(misc),
            Target::Head(head) => new_head = Some(head),
            Target::HeaderEntry(keyword, entry) => {
                let Some(h) = header else {
                    return Err(NotWritable::NoForm(
                        "an import or ontology annotation without header".into(),
                    ));
                };
                block_additions.entry(h).or_default().push((keyword, entry));
            }
        }
    }

    let mut touched: Vec<usize> = removals
        .keys()
        .chain(block_additions.keys())
        .copied()
        .collect();
    if new_head.is_some()
        && let Some(h) = header
    {
        touched.push(h);
    }
    touched.sort_unstable();
    touched.dedup();

    let mut edits: Vec<TextEdit> = Vec::new();
    let mut deleted: HashSet<usize> = HashSet::new();
    let none = HashSet::new();
    let mut nodes = BlockNodes::new(tree);
    for b in touched {
        let block = &blocks[b];
        let node = nodes.node(block).ok_or_else(|| {
            NotWritable::NotLocated(format!(
                "the block in line {}",
                text.line_number(block.range.start)
            ))
        })?;
        if let Some(error) = tree
            .errors()
            .into_iter()
            .find(|e| e.range.start < block.range.end && block.range.start < e.range.end)
        {
            return Err(NotWritable::SyntaxError {
                line: error.start.line_number(),
            });
        }
        let removed = removals.get(&b).unwrap_or(&none);
        let additions = block_additions.remove(&b).unwrap_or_default();
        let rewritten = match block.kind {
            BlockKind::Misc => {
                let comps: HashSet<Arc<Comp>> = reader.block(b).into_iter().collect();
                if !additions.is_empty()
                    || comps.is_empty()
                    || !comps.iter().all(|c| removed.contains(c))
                {
                    return Err(NotWritable::Partial(format!(
                        "misc axiom in line {}",
                        crate::tree::start_line(node)
                    )));
                }
                None
            }
            BlockKind::Frame(_) | BlockKind::Header => {
                let head = if block.kind == BlockKind::Header {
                    new_head.as_ref()
                } else {
                    None
                };
                let frame = Frame {
                    text,
                    block,
                    node,
                    reader: &reader,
                    style: &style,
                    prefixes: &prefixes,
                };
                frame.rewrite(removed, additions, head)?
            }
            BlockKind::Prefix
            | BlockKind::Directive
            | BlockKind::Statement
            | BlockKind::Namespaces
            | BlockKind::Element
            | BlockKind::Axiom => continue,
        };
        match rewritten {
            Some(new) => edits.push(TextEdit {
                range: block.range.clone(),
                text: new,
            }),
            None => {
                deleted.insert(b);
                edits.push(TextEdit {
                    range: deletion_range(text, block.range.clone(), None),
                    text: String::new(),
                });
            }
        }
    }

    // New frames after the last frame of their kind, new misc axioms after the last one; else at the end.
    let last = |pred: &dyn Fn(&Block) -> bool| {
        (0..blocks.len())
            .rev()
            .find(|b| !deleted.contains(b) && pred(&blocks[*b]))
            .map(|b| blocks[b].range.end)
    };
    let end = last(&|_| true).unwrap_or(text.len());
    let mut insertions: BTreeMap<usize, String> = BTreeMap::new();
    for NewFrame {
        key: (kind, _),
        head,
        entries,
    } in new_frames
    {
        let mut frame = head;
        let mut sections: Vec<(String, Vec<String>)> = Vec::new();
        for (keyword, entry) in entries {
            match sections.iter_mut().find(|(k, _)| *k == keyword) {
                Some((k, list)) if !SINGLE_KEYWORDS.contains(&k.as_str()) => list.push(entry),
                _ => sections.push((keyword, vec![entry])),
            }
        }
        for (keyword, list) in sections {
            frame.push_str(&style.section_gap);
            frame.push_str(&keyword);
            frame.push_str(&style.keyword_gap);
            frame.push_str(&list.join(&style.entry_gap(&style.keyword_gap)));
        }
        let at = last(&|b| b.kind == BlockKind::Frame(kind)).unwrap_or(end);
        let entry = insertions.entry(at).or_default();
        entry.push_str(&style.frame_gap);
        entry.push_str(&frame);
    }
    for misc in new_misc {
        let at = last(&|b| b.kind == BlockKind::Misc).unwrap_or(end);
        let entry = insertions.entry(at).or_default();
        entry.push_str(&style.frame_gap);
        entry.push_str(&misc);
    }
    for (at, text) in insertions {
        edits.push(TextEdit {
            range: at..at,
            text,
        });
    }
    Ok(edits)
}

/// A frame or header being rewritten.
struct Frame<'a, 't> {
    text: &'a Text,
    block: &'a Block,
    node: Node<'t>,
    reader: &'a Reader<'a>,
    style: &'a FrameStyle,
    prefixes: &'a HashMap<String, String>,
}

impl Frame<'_, '_> {
    fn is_header(&self) -> bool {
        self.block.kind == BlockKind::Header
    }

    /// The head of the header with the IRIs of `new`; an IRI that stays keeps its text.
    fn header_head(&self, new: &Head) -> String {
        let text = self.text;
        let mut cursor = self.node.walk();
        let parts: Vec<Node<'_>> = self
            .node
            .children(&mut cursor)
            .filter(|n| !n.is_extra())
            .collect();
        let find = |kind: &str| parts.iter().find(|n| n.kind() == kind).copied();
        let keyword = find("keyword_ontology");
        let start = self.block.range.start;
        let mut at = keyword.map_or(start, |k| k.end_byte());
        let mut out = match keyword {
            Some(k) => text.slice(start..k.end_byte()).into_owned(),
            None => "Ontology:".to_owned(),
        };
        // A comment whose line end went with the IRI after it: the next text brings one, or gets one.
        let mut open = false;
        let ends_line = |next: &str| {
            next.trim_start_matches([' ', '\t'])
                .starts_with(['\n', '\r'])
        };
        let mut push = |open: &mut bool, next: &str| {
            if std::mem::take(open) && !ends_line(next) {
                out.push_str(self.style.eol);
            }
            out.push_str(next);
        };
        for (old, new) in [
            (find("ontology_iri"), &new.iri),
            (find("version_iri"), &new.version),
        ] {
            match (old, new) {
                (Some(node), Some((full, written))) => {
                    let gap = text.slice(at..node.start_byte());
                    let old_text = &*text.slice(node.byte_range());
                    let same = expand(old_text, self.prefixes).as_deref() == Some(full.as_str());
                    push(
                        &mut open,
                        &format!("{gap}{}", if same { old_text } else { written.as_str() }),
                    );
                    at = node.end_byte();
                }
                (None, Some((_, written))) => push(&mut open, &format!(" {written}")),
                // The IRI goes with the gap before it, but for the comments in it.
                (Some(node), None) => {
                    let gap = text.slice(at..node.start_byte());
                    if gap.contains('#') {
                        push(&mut open, gap.trim_end());
                        open = true;
                    }
                    at = node.end_byte();
                }
                (None, None) => {}
            }
        }
        let follows = (at..text.len())
            .filter_map(|i| text.byte(i))
            .find(|b| !matches!(b, b' ' | b'\t'));
        if open && !matches!(follows, Some(b'\n' | b'\r')) {
            out.push_str(self.style.eol);
        }
        out
    }

    /// The components of the head together with `section` (`keyword entry`), or of the head alone.
    fn read(&self, head: &str, section: Option<&str>) -> HashSet<Arc<Comp>> {
        let body = match section {
            Some(section) if self.is_header() => format!("{head}\n{section}"),
            Some(section) => format!("{head}\n    {section}"),
            None => head.to_owned(),
        };
        let comps = if self.is_header() {
            self.reader.header_text(&body)
        } else {
            self.reader.frame_text(&body)
        };
        comps.into_iter().collect()
    }

    /// The new text of the frame without `removed` and with `additions`; `None` if the frame goes. `head` replaces
    /// the head of a header.
    fn rewrite(
        &self,
        removed: &HashSet<Arc<Comp>>,
        additions: Vec<(String, String)>,
        new_head: Option<&Head>,
    ) -> Result<Option<String>, NotWritable> {
        let text = self.text;
        let Some(view) = view(self.node, self.block) else {
            return Err(NotWritable::Partial(format!(
                "frame in line {}",
                crate::tree::start_line(self.node)
            )));
        };
        let head = &*text.slice(self.block.range.start..view.head_end);
        let base = self.read(head, None);
        let head_comps: HashSet<Arc<Comp>> = if self.is_header() {
            base.clone()
        } else {
            self.reader.frame_head(head).into_iter().collect()
        };

        // Which entries go.
        let mut found: HashSet<Arc<Comp>> = HashSet::new();
        let mut fates: Vec<Vec<bool>> = Vec::with_capacity(view.sections.len());
        for section in &view.sections {
            let keyword = &*text.slice(section.keyword.clone());
            let mut keep = Vec::with_capacity(section.entries.len());
            for entry in &section.entries {
                let entry_text = &*text.slice(entry.clone());
                let comps: HashSet<Arc<Comp>> = self
                    .read(head, Some(&format!("{keyword} {entry_text}")))
                    .difference(&base)
                    .cloned()
                    .collect();
                let gone = comps.iter().filter(|c| removed.contains(*c)).count();
                if gone == 0 {
                    keep.push(true);
                } else if gone == comps.len() {
                    keep.push(false);
                    found.extend(comps);
                } else {
                    return Err(NotWritable::Partial(format!(
                        "entry in line {}",
                        text.line_number(entry.start)
                    )));
                }
            }
            fates.push(keep);
        }
        let head_removed: Vec<&Arc<Comp>> =
            head_comps.iter().filter(|c| removed.contains(*c)).collect();
        found.extend(head_removed.iter().map(|c| Arc::clone(c)));
        if let Some(missing) = removed.iter().find(|c| !found.contains(*c)) {
            return Err(NotWritable::NotLocated(describe(missing)));
        }
        let all_gone = fates.iter().flatten().all(|keep| !keep);
        if !head_removed.is_empty() && !self.is_header() {
            if all_gone && additions.is_empty() {
                return Ok(None);
            }
            return Err(NotWritable::NeedsDeclaration(head.to_owned()));
        }
        let head_text: String = match new_head {
            Some(new) => self.header_head(new),
            None if !head_removed.is_empty() => self.header_head(&Head::default()),
            None => head.to_owned(),
        };

        // Place the additions: into a slot of a removed entry of the same keyword, else at the end of the last
        // section with that keyword, else into a new section.
        let mut fill: HashMap<(usize, usize), String> = HashMap::new();
        let mut append: HashMap<usize, Vec<String>> = HashMap::new();
        let mut new_sections: Vec<(String, Vec<String>)> = Vec::new();
        for (keyword, entry) in additions {
            let joinable = !SINGLE_KEYWORDS.contains(&keyword.as_str());
            let slot = view.sections.iter().enumerate().find_map(|(i, s)| {
                (!s.single && text.slice(s.keyword.clone()) == keyword)
                    .then(|| {
                        (0..s.entries.len())
                            .find(|&j| !fates[i][j] && !fill.contains_key(&(i, j)))
                            .map(|j| (i, j))
                    })
                    .flatten()
            });
            if joinable && let Some(slot) = slot {
                fill.insert(slot, entry);
                continue;
            }
            let last = view
                .sections
                .iter()
                .rposition(|s| !s.single && text.slice(s.keyword.clone()) == keyword);
            match last {
                Some(i) if joinable => append.entry(i).or_default().push(entry),
                _ => match new_sections.iter_mut().find(|(k, _)| *k == keyword) {
                    Some((_, list)) if joinable => list.push(entry),
                    _ => new_sections.push((keyword, vec![entry])),
                },
            }
        }

        // Rebuild.
        let keyword_gap = view
            .sections
            .iter()
            .find_map(|s| {
                s.entries
                    .first()
                    .map(|e| Asides::Hash.white(&text.slice(s.keyword.end..e.start)))
            })
            .unwrap_or_else(|| {
                if self.is_header() {
                    " ".to_owned()
                } else {
                    self.style.keyword_gap.clone()
                }
            });
        let section_gap = match view.sections.len() {
            0 if self.is_header() => self.style.eol.to_owned(),
            0 => self.style.section_gap.clone(),
            1 => Asides::Hash.white(&text.slice(view.head_end..view.sections[0].range.start)),
            n => Asides::Hash.white(
                &text.slice(view.sections[n - 2].range.end..view.sections[n - 1].range.start),
            ),
        };
        let new_section = |keyword: &str, entries: &[String]| {
            let gap = self.style.entry_gap(&keyword_gap);
            format!("{keyword}{keyword_gap}{}", entries.join(&gap))
        };
        let (imports, others): (Vec<_>, Vec<_>) = new_sections
            .into_iter()
            .partition(|(keyword, _)| keyword == "Import:");
        let last_import = view
            .sections
            .iter()
            .rposition(|s| text.slice(s.keyword.clone()) == "Import:");
        let first_annotations = view
            .sections
            .iter()
            .position(|s| text.slice(s.keyword.clone()) == "Annotations:");
        let import_at = match (last_import, first_annotations) {
            (Some(i), _) => Some(i + 1),
            (None, Some(i)) => Some(i),
            (None, None) => None,
        };
        let mut pieces: Vec<Piece> = Vec::new();
        for (i, section) in view.sections.iter().enumerate() {
            if import_at == Some(i) {
                for (keyword, entries) in &imports {
                    pieces.push(Piece::New(new_section(keyword, entries)));
                }
            }
            let mut entry_pieces: Vec<Piece> = Vec::new();
            let mut changed = false;
            for (j, keep) in fates[i].iter().enumerate() {
                if *keep {
                    entry_pieces.push(Piece::Keep(j));
                } else if let Some(entry) = fill.remove(&(i, j)) {
                    entry_pieces.push(Piece::Replace(j, entry));
                    changed = true;
                } else {
                    changed = true;
                }
            }
            if let Some(list) = append.remove(&i) {
                for entry in list {
                    entry_pieces.push(Piece::New(entry));
                }
                changed = true;
            }
            if !changed {
                pieces.push(Piece::Keep(i));
                continue;
            }
            let (Some(first), Some(last)) = (section.entries.first(), section.entries.last())
            else {
                return Err(NotWritable::Partial("a section without entries".to_owned()));
            };
            let entries = List::read(
                text,
                section.keyword.end..last.end,
                &section.entries,
                Asides::Hash,
                self.style.eol,
            );
            let gap = if section.entries.len() >= 2 {
                Asides::Hash.white(&text.slice(section.entries[0].end..section.entries[1].start))
            } else {
                self.style
                    .entry_gap(&Asides::Hash.white(&text.slice(section.keyword.end..first.start)))
            };
            if entry_pieces.is_empty() {
                pieces.push(Piece::Drop(i, entries.asides(&gap)));
                continue;
            }
            pieces.push(Piece::Replace(
                i,
                format!(
                    "{}{}{}",
                    text.slice(section.range.start..entries.range.start),
                    entries.splice(&entry_pieces, &gap),
                    text.slice(last.end..section.range.end)
                ),
            ));
        }
        if import_at.is_none() || import_at == Some(view.sections.len()) {
            for (keyword, entries) in &imports {
                pieces.push(Piece::New(new_section(keyword, entries)));
            }
        }
        for (keyword, entries) in &others {
            pieces.push(Piece::New(new_section(keyword, entries)));
        }

        let tail = &*text.slice(
            view.sections.last().map_or(view.head_end, |s| s.range.end)..self.block.range.end,
        );
        if view.sections.is_empty() {
            let mut out = format!("{head_text}{tail}");
            for piece in &pieces {
                if let Piece::New(section) = piece {
                    out.push_str(&section_gap);
                    out.push_str(section);
                }
            }
            return Ok(Some(out));
        }
        let slots: Vec<Range<usize>> = view.sections.iter().map(|s| s.range.clone()).collect();
        let within = view.head_end..slots.last().map_or(view.head_end, |last| last.end);
        let list = List::read(text, within, &slots, Asides::Hash, self.style.eol);
        let head_text = format!("{head_text}{}", text.slice(view.head_end..list.range.start));
        let body = list.splice(&pieces, &section_gap);
        Ok(Some(format!("{head_text}{body}{tail}")))
    }
}

/// The head and sections of the frame or header `block` (its syntax node `node`).
pub(crate) fn view(node: Node<'_>, block: &Block) -> Option<View> {
    let mut cursor = node.walk();
    let parts: Vec<Node<'_>> = node
        .children(&mut cursor)
        .filter(|n| !n.is_extra())
        .collect();
    match block.kind {
        BlockKind::Header => {
            let head_end = parts
                .iter()
                .take_while(|n| {
                    matches!(
                        n.kind(),
                        "keyword_ontology" | "ontology_iri" | "version_iri"
                    )
                })
                .last()?
                .end_byte();
            let sections = parts
                .iter()
                .filter(|n| matches!(n.kind(), "import" | "annotations"))
                .filter(|n| n.end_byte() <= block.range.end)
                .map(|n| section(*n))
                .collect::<Option<Vec<_>>>()?;
            Some(View { head_end, sections })
        }
        BlockKind::Frame(_) => {
            let head_end = node.child_by_field_name("iri")?.end_byte();
            let sections = parts
                .iter()
                .filter(|n| n.start_byte() >= head_end && n.is_named())
                .map(|n| section(*n))
                .collect::<Option<Vec<_>>>()?;
            Some(View { head_end, sections })
        }
        _ => None,
    }
}

fn section(node: Node<'_>) -> Option<Section> {
    let mut cursor = node.walk();
    let parts: Vec<Node<'_>> = node
        .children(&mut cursor)
        .filter(|n| !n.is_extra())
        .collect();
    let keyword = parts.first().filter(|n| n.kind().starts_with("keyword_"))?;
    let rest = &parts[1..];
    let single = SINGLE.contains(&node.kind());
    let mut entries: Vec<Range<usize>> = Vec::new();
    if single {
        if let (Some(first), Some(last)) = (rest.first(), rest.last()) {
            entries.push(first.start_byte()..last.end_byte());
        }
    } else {
        let mut run: Option<Range<usize>> = None;
        for part in rest {
            if part.kind() == "," {
                entries.extend(run.take());
            } else {
                run = Some(match run {
                    Some(r) => r.start..part.end_byte(),
                    None => part.byte_range(),
                });
            }
        }
        entries.extend(run);
    }
    Some(Section {
        range: node.byte_range(),
        keyword: keyword.byte_range(),
        entries,
        single,
    })
}

/// Where Horned-OWL puts the component `comp`, with the text it writes for it.
fn target(
    comp: &Arc<Comp>,
    after: &Document,
    render_prefixes: &[(String, String)],
    prefixes: &HashMap<String, String>,
    colon: bool,
) -> Result<Target, NotWritable> {
    let no_form = || NotWritable::NoForm(describe(comp));
    let output = match &comp.component {
        Component::Import(_) | Component::OntologyAnnotation(_) => {
            let mut comps = vec![Arc::clone(comp)];
            if let Some((key, _)) = after.store().ontology_ids().next()
                && let Some(id) = after.store().get(key)
            {
                comps.push(Arc::new(id.clone()));
            }
            render(&comps, render_prefixes)
        }
        _ if is_declaration(comp) || comp.kind() == ComponentKind::OntologyID => {
            render(&[Arc::clone(comp)], render_prefixes)
        }
        _ => render_with_declarations(comp, after.store(), render_prefixes),
    }
    .map_err(|_| no_form())?;
    if output.contains("# General axioms") {
        return Err(no_form());
    }
    let tree = parse(SyntaxLanguage::Manchester, with_header(output)).map_err(|_| no_form())?;
    if !tree.errors().is_empty() {
        return Err(no_form());
    }
    let out = tree.text();
    let blocks = tree.blocks();
    let mut nodes = BlockNodes::new(&tree);
    let header = blocks.iter().find(|b| b.kind == BlockKind::Header);
    if let Component::OntologyID(id) = &comp.component {
        let mut head = Head::default();
        if let Some(node) = header.and_then(|b| nodes.node(b)) {
            let mut cursor = node.walk();
            for part in node.children(&mut cursor) {
                let written = || snippet(&tree, part.byte_range(), colon);
                match part.kind() {
                    "ontology_iri" => {
                        head.iri = id.iri.as_ref().map(|iri| (iri.to_string(), written()));
                    }
                    "version_iri" => {
                        head.version = id.viri.as_ref().map(|iri| (iri.to_string(), written()));
                    }
                    _ => {}
                }
            }
        }
        return Ok(Target::Head(head));
    }
    if matches!(
        comp.component,
        Component::Import(_) | Component::OntologyAnnotation(_)
    ) {
        let block = header.ok_or_else(no_form)?;
        let node = nodes.node(block).ok_or_else(no_form)?;
        let view = view(node, block).ok_or_else(no_form)?;
        let mut entries = entries_of(&tree, &view, colon);
        if entries.len() != 1 {
            return Err(no_form());
        }
        let (keyword, entry) = entries.remove(0);
        return Ok(Target::HeaderEntry(keyword, entry));
    }
    let mut candidates = Vec::new();
    for block in &blocks {
        match block.kind {
            BlockKind::Frame(kind) => {
                let node = nodes.node(block).ok_or_else(no_form)?;
                let view = view(node, block).ok_or_else(no_form)?;
                let subject = block
                    .subject
                    .as_ref()
                    .and_then(|s| expand(&out.slice(s.clone()), prefixes))
                    .ok_or_else(no_form)?;
                if is_declaration(comp) {
                    candidates.push(Target::NewFrame {
                        kind,
                        subject,
                        head: snippet(&tree, block.range.start..view.head_end, colon),
                    });
                } else if !view.sections.is_empty() {
                    candidates.push(Target::Frame {
                        kind,
                        subject,
                        entries: entries_of(&tree, &view, colon),
                    });
                }
            }
            BlockKind::Misc => {
                candidates.push(Target::Misc(snippet(&tree, block.range.clone(), colon)))
            }
            _ => {}
        }
    }
    if candidates.len() == 1 {
        return candidates.pop().ok_or_else(no_form);
    }
    Err(no_form())
}

/// Horned-OWL's output with an `Ontology:` line after the prefixes if it has none (it writes none for an
/// ontology without IRI, imports and annotations); the grammar needs one.
pub(crate) fn with_header(output: String) -> String {
    if output.lines().any(|line| line.starts_with("Ontology:")) {
        return output;
    }
    let mut at = 0;
    for line in output.split_inclusive('\n') {
        if !line.starts_with("Prefix:") {
            break;
        }
        at += line.len();
    }
    format!("{}Ontology:\n{}", &output[..at], &output[at..])
}

fn is_declaration(comp: &Comp) -> bool {
    matches!(
        comp.component,
        Component::DeclareClass(_)
            | Component::DeclareObjectProperty(_)
            | Component::DeclareDataProperty(_)
            | Component::DeclareAnnotationProperty(_)
            | Component::DeclareNamedIndividual(_)
            | Component::DeclareDatatype(_)
    )
}

/// The `(keyword, entry)` pairs of all sections of `view` in the text of `tree`.
pub(crate) fn entries_of(tree: &SyntaxTree, view: &View, colon: bool) -> Vec<(String, String)> {
    let text = tree.text();
    view.sections
        .iter()
        .flat_map(|s| {
            let keyword = text.slice(s.keyword.clone()).into_owned();
            s.entries.iter().map(move |e| (keyword.clone(), e.clone()))
        })
        .map(|(keyword, e)| (keyword, snippet(tree, e, colon)))
        .collect()
}

/// The text of `range` in `tree`; with `colon`, IRIs abbreviated with the default prefix as bare names
/// (`Machine`, as Horned-OWL writes them) become `:Machine`, as the document writes them.
fn snippet(tree: &SyntaxTree, range: Range<usize>, colon: bool) -> String {
    let text = tree.text();
    if !colon {
        return text.slice(range).into_owned();
    }
    let mut simple: Vec<Range<usize>> = Vec::new();
    tree.for_each_tree_in(&range, |held, own| {
        collect_kind(
            held.root_node(),
            "simple_iri",
            &clip(&range, own),
            &mut simple,
        );
    });
    simple.sort_by_key(|r| r.start);
    let mut out = String::new();
    let mut at = range.start;
    for r in simple {
        out.push_str(&text.slice(at..r.start));
        out.push(':');
        out.push_str(&text.slice(r.clone()));
        at = r.end;
    }
    out.push_str(&text.slice(at..range.end));
    out
}

/// `range` cut to `own`, the part of the text a tree is of.
fn clip(range: &Range<usize>, own: &Range<usize>) -> Range<usize> {
    range.start.max(own.start)..range.end.min(own.end).max(range.start.max(own.start))
}

fn collect_kind(node: Node<'_>, kind: &str, within: &Range<usize>, out: &mut Vec<Range<usize>>) {
    if node.end_byte() <= within.start || node.start_byte() >= within.end {
        return;
    }
    if node.kind() == kind && node.start_byte() >= within.start && node.end_byte() <= within.end {
        out.push(node.byte_range());
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_kind(child, kind, within, out);
    }
}

/// How much of the start of a text its style is taken from: the style of a large text is that of its start, so
/// that writing a change does not go over the whole text.
const STYLE_SAMPLE: usize = 1024 * 1024;

/// Whether the text writes names of the default prefix as `:name` rather than as bare `name`, as its start does.
fn uses_colon_default(tree: &SyntaxTree) -> bool {
    let text = tree.text();
    let sample = 0..text.len().min(STYLE_SAMPLE);
    let mut abbreviated = Vec::new();
    let mut simple = Vec::new();
    tree.for_each_tree_in(&sample, |held, own| {
        let part = clip(&sample, own);
        collect_kind(held.root_node(), "abbreviated_iri", &part, &mut abbreviated);
        collect_kind(held.root_node(), "simple_iri", &part, &mut simple);
    });
    let colon = abbreviated
        .iter()
        .filter(|r| text.byte(r.start) == Some(b':'))
        .count();
    colon > simple.len()
}

/// The full IRI of a Manchester IRI (`<…>`, `p:x` or a bare name of the default prefix).
pub(crate) fn expand(iri: &str, prefixes: &HashMap<String, String>) -> Option<String> {
    if let Some(full) = iri.strip_prefix('<').and_then(|i| i.strip_suffix('>')) {
        return Some(full.to_owned());
    }
    match iri.split_once(':') {
        Some((prefix, local)) => Some(format!("{}{local}", prefixes.get(prefix)?)),
        None => Some(format!("{}{iri}", prefixes.get("")?)),
    }
}

/// The layout of the frames of `tree`, whose blocks are `blocks`, as the frames at its start show it; defaults where
/// they give no evidence.
fn detect_style(tree: &SyntaxTree, blocks: &[Block], eol: &'static str) -> FrameStyle {
    let text = tree.text();
    let mut nodes = BlockNodes::new(tree);
    let mut style = FrameStyle {
        eol,
        section_gap: format!("{eol}    "),
        keyword_gap: " ".to_owned(),
        entry_gap: None,
        frame_gap: format!("{eol}{eol}"),
    };
    let mut section_found = false;
    let mut keyword_found = false;
    let mut previous_end: Option<usize> = None;
    let mut frame_gap_found = false;
    for block in blocks.iter().take_while(|b| b.range.start < STYLE_SAMPLE) {
        if section_found && keyword_found && style.entry_gap.is_some() && frame_gap_found {
            break;
        }
        let node = match block.kind {
            BlockKind::Frame(_) | BlockKind::Misc => nodes.node(block),
            _ => None,
        };
        let Some(node) = node.filter(|n| !n.has_error()) else {
            previous_end = None;
            continue;
        };
        if !frame_gap_found && let Some(end) = previous_end {
            let gap = &*text.slice(end..block.range.start);
            if gap.trim().is_empty() && gap.contains('\n') {
                style.frame_gap = gap.to_owned();
                frame_gap_found = true;
            }
        }
        previous_end = Some(block.range.end);
        let Some(view) = view(node, block) else {
            continue;
        };
        if !section_found && !view.sections.is_empty() {
            let before = if view.sections.len() >= 2 {
                view.sections[0].range.end..view.sections[1].range.start
            } else {
                view.head_end..view.sections[0].range.start
            };
            style.section_gap = Asides::Hash.white(&text.slice(before));
            section_found = view.sections.len() >= 2;
        }
        for section in &view.sections {
            if !keyword_found && let Some(first) = section.entries.first() {
                style.keyword_gap =
                    Asides::Hash.white(&text.slice(section.keyword.end..first.start));
                keyword_found = true;
            }
            if style.entry_gap.is_none() && !section.single && section.entries.len() >= 2 {
                style.entry_gap = Some(
                    Asides::Hash
                        .white(&text.slice(section.entries[0].end..section.entries[1].start)),
                );
            }
        }
    }
    style
}
