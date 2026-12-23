//! Functional Syntax model changes as edits of blocks: every axiom is a block of its own, so a changed axiom
//! replaces only the text of its block, a new one gets a line of its own after the last axiom with the same keyword
//! (else after the last block), and a removed one goes with its line. The header is edited in its parts: the
//! ontology IRI and version IRI after `Ontology(`, and each import and ontology annotation. New text is what
//! Horned-OWL writes for the component ([`model::functional_text`]), indented like its neighbour, with the line end
//! of the document.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use model::{AxiomKey, Comp, Component, ComponentKind, Document, Kinded};

use crate::blocks::BlockKind;
use crate::functional::Reader;
use crate::source::SourceText;
use crate::text::Text;
use crate::write::layout::{deletion_range, eol};
use crate::write::{NotWritable, Phase, TextEdit, describe};

/// The edits that write the change of `phase` into the Functional Syntax text of `source`.
pub(crate) fn plan(
    source: &SourceText,
    after: &Document,
    phase: &Phase<'_>,
) -> Result<Vec<TextEdit>, NotWritable> {
    let text = source.text();
    let blocks = source.blocks();
    let eol = eol(after);
    let render = |comp: &Comp| {
        model::functional_text(comp, after.prefixes())
            .map_err(|err| NotWritable::NoForm(format!("{}: {err}", describe(comp))))
    };
    let header = blocks.iter().position(|b| b.kind == BlockKind::Header);
    // The header is taken apart only for a change of it, or for a first axiom, which goes after it: a broken header
    // does not stop the change of an axiom.
    let of_header = |c: &Arc<Comp>| {
        matches!(
            c.kind(),
            ComponentKind::OntologyID | ComponentKind::Import | ComponentKind::OntologyAnnotation
        )
    };
    let needs_header = phase
        .removed
        .iter()
        .chain(&phase.added)
        .any(|(_, c)| of_header(c))
        || !blocks.iter().any(|b| b.kind == BlockKind::Axiom);
    let parts = match header {
        Some(h) if needs_header => header_parts(source, h)?,
        _ => HeaderParts::default(),
    };
    let added: HashMap<AxiomKey, &Arc<Comp>> = phase.added.iter().map(|(k, c)| (*k, c)).collect();
    let removed_keys: HashSet<AxiomKey> = phase.removed.iter().map(|(k, _)| *k).collect();

    // Replacements and deletions of whole ranges, by start; the blocks deleted take no new line after them.
    let mut replaced: BTreeMap<usize, TextEdit> = BTreeMap::new();
    let mut deleted: HashSet<usize> = HashSet::new();
    let mut deleted_parts: Vec<Range<usize>> = Vec::new();
    let mut new_head: Option<String> = None;
    for (key, comp) in &phase.removed {
        match comp.kind() {
            ComponentKind::DocIRI => continue,
            ComponentKind::OntologyID => {
                let head = match added.get(key).map(|c| &c.component) {
                    Some(Component::OntologyID(id)) => {
                        head_text(id.iri.as_deref(), id.viri.as_deref())
                    }
                    _ => String::new(),
                };
                new_head = Some(head);
                continue;
            }
            _ => {}
        }
        // The model holds an axiom once however often the text states it: the first place takes what replaces it, the
        // others go.
        let mut places: Vec<(Option<usize>, Range<usize>)> = Vec::new();
        for i in source.spans(*key).iter().map(|span| span.block) {
            if blocks[i].kind == BlockKind::Header {
                places.extend(parts.all(comp).map(|range| (None, range)));
            } else {
                syntax_ok(source, &blocks[i].range)?;
                places.push((Some(i), blocks[i].range.clone()));
            }
        }
        places.sort_by_key(|(_, range)| range.start);
        places.dedup();
        if places.is_empty() {
            return Err(NotWritable::NotLocated(describe(comp)));
        }
        let mut new = added.get(key);
        for (block, range) in places {
            let edit = match new.take() {
                Some(new) => TextEdit {
                    range,
                    text: render(new)?,
                },
                None => {
                    match block {
                        Some(block) => {
                            deleted.insert(block);
                        }
                        None => deleted_parts.push(range.clone()),
                    }
                    TextEdit {
                        range: deletion_range(text, range, None),
                        text: String::new(),
                    }
                }
            };
            replaced.insert(edit.range.start, edit);
        }
    }
    for (key, comp) in &phase.added {
        if comp.kind() == ComponentKind::OntologyID && !removed_keys.contains(key) {
            let Component::OntologyID(id) = &comp.component else {
                continue;
            };
            new_head = Some(head_text(id.iri.as_deref(), id.viri.as_deref()));
        }
    }

    // Insertions, by position.
    let mut inserted: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let kept = |i: &usize| !deleted.contains(i);
    // New parts of the header go after its last part that stays.
    let header_end = parts.end_without(&deleted_parts);
    let last_block = (0..blocks.len())
        .filter(kept)
        .filter(|&i| blocks[i].kind == BlockKind::Axiom)
        .map(|i| blocks[i].range.end)
        .max()
        .or(header_end)
        .or_else(|| header.map(|h| blocks[h].range.end));
    for (key, comp) in &phase.added {
        if removed_keys.contains(key) {
            continue;
        }
        match comp.kind() {
            ComponentKind::DocIRI | ComponentKind::OntologyID => continue,
            ComponentKind::Import | ComponentKind::OntologyAnnotation => {
                let at = header_end.ok_or_else(|| {
                    NotWritable::NoForm("an import or ontology annotation without header".into())
                })?;
                inserted.entry(at).or_default().push(render(comp)?);
            }
            _ => {
                let line = render(comp)?;
                let keyword = keyword(&line);
                let at = (0..blocks.len())
                    .filter(kept)
                    .filter(|&i| blocks[i].kind == BlockKind::Axiom)
                    .rfind(|&i| keyword_at(text, &blocks[i].range) == keyword)
                    .map(|i| blocks[i].range.end)
                    .or(last_block)
                    .ok_or_else(|| NotWritable::NoForm("an axiom without `Ontology(`".into()))?;
                inserted.entry(at).or_default().push(line);
            }
        }
    }

    let indent = axiom_indent(source);
    let mut edits: Vec<TextEdit> = replaced.into_values().collect();
    if let Some(head) = new_head {
        let range = parts
            .head
            .clone()
            .ok_or_else(|| NotWritable::NoForm("an ontology IRI without `Ontology(`".into()))?;
        edits.push(TextEdit { range, text: head });
    }
    for (at, lines) in inserted {
        let text: String = lines
            .iter()
            .map(|line| format!("{eol}{indent}{line}"))
            .collect();
        edits.push(TextEdit {
            range: at..at,
            text,
        });
    }
    edits.sort_by_key(|e| (e.range.start, e.range.end));
    Ok(edits)
}

/// The IRIs of a header head: the ontology IRI and the version IRI as full IRIs.
fn head_text(iri: Option<&str>, version: Option<&str>) -> String {
    [iri, version]
        .into_iter()
        .flatten()
        .map(|iri| format!("<{iri}>"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A syntax error in `range` makes it unwritable.
fn syntax_ok(source: &SourceText, range: &Range<usize>) -> Result<(), NotWritable> {
    match source
        .tree()
        .errors()
        .into_iter()
        .find(|e| crate::blocks::error_touches(&e.range, range))
    {
        Some(error) => Err(NotWritable::SyntaxError {
            line: error.start.line_number(),
        }),
        None => Ok(()),
    }
}

/// The parts of the header: the range of its IRIs after `Ontology(` and each import and ontology annotation with its
/// component.
#[derive(Default)]
struct HeaderParts {
    head: Option<Range<usize>>,
    parts: Vec<(Range<usize>, Vec<Arc<Comp>>)>,
}

impl HeaderParts {
    /// Where a new part goes: after the last part not in `deleted`, else after the IRIs.
    fn end_without(&self, deleted: &[Range<usize>]) -> Option<usize> {
        let head = self.head.as_ref()?;
        Some(
            self.parts
                .iter()
                .filter(|(range, _)| {
                    !deleted
                        .iter()
                        .any(|d| d.start <= range.start && range.end <= d.end)
                })
                .map(|(range, _)| range.end)
                .fold(head.end, usize::max),
        )
    }

    /// The parts that state `comp`.
    fn all(&self, comp: &Comp) -> impl Iterator<Item = Range<usize>> {
        self.parts
            .iter()
            .filter(|(_, comps)| comps.iter().any(|c| **c == *comp))
            .map(|(range, _)| range.clone())
    }
}

/// The parts of the header block `h` of `source`, from its syntax nodes; each part is read on its own.
fn header_parts(source: &SourceText, h: usize) -> Result<HeaderParts, NotWritable> {
    let tree = source.tree();
    let text = source.text();
    let blocks = source.blocks();
    let header = &blocks[h];
    syntax_ok(source, &header.range)?;
    let paren = text
        .find_in(header.range.clone(), "(")
        .ok_or_else(|| NotWritable::NoForm("a header without `Ontology(`".into()))?;
    // The header is in the tree that starts the text: it comes before the first axiom.
    let nodes = tree.with_first_tree(|root| {
        let ontology = crate::blocks::children(root)
            .into_iter()
            .find(|n| n.kind() == "Ontology")?;
        Some(
            crate::blocks::children(ontology)
                .into_iter()
                .take_while(|child| child.start_byte() < header.range.end)
                .map(|child| (child.kind().to_owned(), child.byte_range()))
                .collect::<Vec<_>>(),
        )
    });
    let nodes = nodes
        .flatten()
        .ok_or_else(|| NotWritable::NoForm("a header the grammar does not place".into()))?;
    let mut head = paren + 1..paren + 1;
    let mut parts = Vec::new();
    let reader = Reader::new(tree.text(), blocks);
    for (kind, range) in nodes {
        match kind.as_str() {
            "ontologyIRI" | "versionIRI" => head.end = range.end,
            "Import" | "Annotation" => {
                let comps = reader
                    .read_part(&text.slice(range.clone()))
                    .unwrap_or_default();
                parts.push((range, comps));
            }
            _ => {}
        }
    }
    Ok(HeaderParts {
        head: Some(head),
        parts,
    })
}

/// The keyword a line of Functional Syntax starts with.
fn keyword(line: &str) -> &str {
    let line = line.trim_start();
    let end = line
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(line.len());
    &line[..end]
}

fn keyword_at(text: &Text, range: &Range<usize>) -> String {
    let end = (range.start + 40).min(range.end);
    let end = text.floor_char_boundary(end);
    keyword(&text.slice(range.start..end)).to_owned()
}

/// The indentation of the axioms of the text: that of the line of the first axiom, if only blanks precede it.
fn axiom_indent(source: &SourceText) -> String {
    let text = source.text();
    source
        .blocks()
        .iter()
        .find(|b| b.kind == BlockKind::Axiom)
        .map(|b| {
            let start = text.line_start(b.range.start);
            text.slice(start..b.range.start).into_owned()
        })
        .filter(|indent| indent.chars().all(|c| c == ' ' || c == '\t'))
        .unwrap_or_default()
}
