//! Moving a component or a prefix declaration in the text without changing the model (`MoveInText`).
//!
//! Only the order of the text changes: the items of a group (ontology annotations, imports, general class axioms,
//! prefixes) stand in the order the user gives them. In Turtle an ontology annotation or an import is an entry
//! `predicate object` of the header statement (an object of a list is split off into an entry of its own when it
//! goes elsewhere), a general class axiom a statement, a prefix a directive. In RDF/XML they are child elements of
//! `owl:Ontology`, node elements and `xmlns` attributes of `rdf:RDF`. A comment directly above a statement or an entry
//! moves with it. The result is checked like a replayed text step: the blocks it touches must read to the same
//! components.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use model::frame::is_general_class_axiom;
use model::{AxiomKey, Component, ComponentKind, Document, Format};
use tree_sitter::Node;

use crate::SyntaxLanguage;
use crate::blocks::{BlockNodes, children};
use crate::source::SourceText;
use crate::text::Text;
use crate::write::layout::{Asides, Item, List, column, deletion_range, eol, spaces};
use crate::write::prefixes::declarations;
use crate::write::{DocChange, NotWritable, TextEdit, Written, replay_document};
use crate::xml::parse_element;

/// What can move in the text.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TextItem {
    /// A component: an ontology annotation, an import or a general class axiom.
    Component(AxiomKey),
    /// A prefix declaration, by name (`""` is the default prefix).
    Prefix(String),
}

/// Where an item goes: right before or right after another item of its group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Right before this item.
    Before(TextItem),
    /// Right after this item.
    After(TextItem),
    /// The first place of the ontology header: right after its type (Turtle: the entry `a owl:Ontology`), or the first
    /// child of `owl:Ontology` (RDF/XML). Only for imports and ontology annotations.
    HeaderStart,
}

/// The groups whose order the text keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextGroup {
    /// The annotations of the ontology.
    OntologyAnnotations,
    /// The imports.
    Imports,
    /// The general class axioms.
    GeneralClassAxioms,
    /// The prefix declarations.
    Prefixes,
}

/// The group of `item` in `doc`; `None` for a component of no group or one that is not there.
pub fn group_of(doc: &Document, item: &TextItem) -> Option<TextGroup> {
    match item {
        TextItem::Prefix(name) => doc.prefixes().get(name).map(|_| TextGroup::Prefixes),
        TextItem::Component(key) => match &doc.store().get(*key)?.component {
            Component::OntologyAnnotation(_) => Some(TextGroup::OntologyAnnotations),
            Component::Import(_) => Some(TextGroup::Imports),
            component if is_general_class_axiom(component) => Some(TextGroup::GeneralClassAxioms),
            _ => None,
        },
    }
}

/// Why the items of a document do not move in its text: its format writes them in canonical order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("reordering needs Turtle or RDF/XML: {format} writes in canonical order")]
pub struct NoOwnOrder {
    /// The format of the document.
    pub format: Format,
}

/// Whether the text of a document in `format` keeps an order of its own to move items in: Turtle (also N-Triples)
/// and RDF/XML. Manchester has no spans of single frame entries; the other formats are written in canonical order.
pub fn reorder(format: Format) -> Result<(), NoOwnOrder> {
    match SyntaxLanguage::for_format(format) {
        Some(SyntaxLanguage::Turtle | SyntaxLanguage::RdfXml) => Ok(()),
        _ => Err(NoOwnOrder { format }),
    }
}

/// [`reorder`] for the text `source`.
pub fn reorder_text(source: &SourceText) -> Result<(), NoOwnOrder> {
    reorder(source.tree().language().format())
}

/// The items of `group` in `doc`, in the order of the text of `source`; items the text does not place come last, in
/// the order of the store or of their names.
pub fn group_items(doc: &Document, source: &SourceText, group: TextGroup) -> Vec<TextItem> {
    #[cfg(test)]
    tests::GROUPS_READ.with(|read| read.set(read.get() + 1));
    let store = doc.store();
    let mut placed: Vec<((usize, usize), TextItem)> = Vec::new();
    let mut rest: Vec<TextItem> = Vec::new();
    let mut add = |item: TextItem, at: Option<(usize, usize)>| match at {
        Some(at) => placed.push((at, item)),
        None => rest.push(item),
    };
    match group {
        TextGroup::Prefixes => {
            let positions = prefix_positions(source);
            for (name, _) in doc.prefixes().iter() {
                let at = positions
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, at)| (0, *at));
                add(TextItem::Prefix(name.to_owned()), at);
            }
        }
        TextGroup::OntologyAnnotations | TextGroup::Imports => {
            let kind = if group == TextGroup::Imports {
                ComponentKind::Import
            } else {
                ComponentKind::OntologyAnnotation
            };
            for key in store.by_kind(kind) {
                add(TextItem::Component(key), position(source, key));
            }
        }
        TextGroup::GeneralClassAxioms => {
            for kind in [ComponentKind::SubClassOf, ComponentKind::EquivalentClasses] {
                for key in store.by_kind(kind) {
                    if store
                        .get(key)
                        .is_some_and(|c| is_general_class_axiom(&c.component))
                    {
                        add(TextItem::Component(key), position(source, key));
                    }
                }
            }
        }
    }
    placed.sort();
    placed
        .into_iter()
        .map(|(_, item)| item)
        .chain(rest)
        .collect()
}

/// Where the component `key` stands in the text: the block of its first span and the last start of a range in it
/// (objects of one list share their predicate, so its own object decides).
pub fn position(source: &SourceText, key: AxiomKey) -> Option<(usize, usize)> {
    source.position(key)
}

/// The prefix declarations of the text with where they start, in text order.
fn prefix_positions(source: &SourceText) -> Vec<(String, usize)> {
    let tree = source.tree();
    match tree.language() {
        SyntaxLanguage::RdfXml => {
            let Some(root) = tree.xml().and_then(|x| x.root.as_ref()) else {
                return Vec::new();
            };
            let text = tree.text();
            root.attrs
                .iter()
                .filter_map(|a| {
                    let name = text.slice(a.name.clone());
                    let prefix = match name.strip_prefix("xmlns") {
                        Some("") => String::new(),
                        Some(rest) => rest.strip_prefix(':')?.to_owned(),
                        None => return None,
                    };
                    Some((prefix, a.range.start))
                })
                .collect()
        }
        _ => declarations(tree)
            .into_iter()
            .map(|d| (d.name, d.block.start))
            .collect(),
    }
}

/// A move of `MoveInText`: `item` goes right before `before`, or to the end of its group. Returns the new
/// source text (checked) and the item that followed `item` before (the inverse's `before`). Rejects formats without
/// an order of their own, unknown items and items of different groups.
pub fn move_before(
    source: &SourceText,
    doc: &Document,
    item: &TextItem,
    before: Option<&TextItem>,
) -> Result<(Written, Option<TextItem>), NotWritable> {
    reorder_text(source)?;
    let group = group_of(doc, item).ok_or_else(|| NotWritable::NotLocated(format!("{item:?}")))?;
    if let Some(target) = before
        && group_of(doc, target) != Some(group)
    {
        return Err(NotWritable::Partial(
            "the two items belong to different groups".to_owned(),
        ));
    }
    let items = group_items(doc, source, group);
    let index = items
        .iter()
        .position(|i| i == item)
        .ok_or_else(|| NotWritable::NotLocated(format!("{item:?}")))?;
    let old_next = items.get(index + 1).cloned();
    let unchanged = || Written {
        source: source.clone(),
        edit: TextEdit {
            range: 0..0,
            text: String::new(),
        },
        pieces: Vec::new(),
        prefixes: Vec::new(),
    };
    if before == old_next.as_ref() || before == Some(item) {
        return Ok((unchanged(), old_next));
    }
    let place = match before {
        Some(target) => Place::Before(target.clone()),
        None => match items.iter().rev().find(|i| *i != item) {
            Some(last) => Place::After(last.clone()),
            None => return Ok((unchanged(), old_next)),
        },
    };
    Ok((move_in_text(source, doc, item, &place)?, old_next))
}

/// Moves `item` to `place` in the text of `source`, the text of `doc`: the new source text, checked.
pub fn move_in_text(
    source: &SourceText,
    doc: &Document,
    item: &TextItem,
    place: &Place,
) -> Result<Written, NotWritable> {
    let edits = move_edits(source, doc, item, place)?;
    replay_document(source, doc, doc, &DocChange::default(), &edits)
}

/// The edits that move `item` to `place`; none if it stands there already.
pub(crate) fn move_edits(
    source: &SourceText,
    doc: &Document,
    item: &TextItem,
    place: &Place,
) -> Result<Vec<TextEdit>, NotWritable> {
    reorder_text(source)?;
    let (target, after) = match place {
        Place::Before(target) => (target, false),
        Place::After(target) => (target, true),
        Place::HeaderStart => return header_start_edits(source, doc, item),
    };
    if target == item {
        return Ok(Vec::new());
    }
    for it in [item, target] {
        if let TextItem::Component(key) = it
            && let Some(broken) = source.stale(*key)
        {
            return Err(NotWritable::SyntaxError {
                line: broken.line(source.text()),
            });
        }
    }
    let from = slot(source, doc, item)?;
    let to = slot(source, doc, target)?;
    let eol = eol(doc);
    match (from, to) {
        (
            Slot::Entry {
                block,
                property,
                object,
            },
            Slot::Entry {
                block: b2,
                property: p2,
                object: o2,
            },
        ) if block == b2 => turtle_entries(source, block, (property, object), (p2, o2), after, eol),
        (
            Slot::Child { block, child },
            Slot::Child {
                block: b2,
                child: c2,
            },
        ) if block == b2 => xml_children(source, block, child, c2, after, eol),
        (Slot::Block(from), Slot::Block(to)) => Ok(move_block(source, from, to, after, eol)),
        (Slot::Attr(from), Slot::Attr(to)) => xml_attrs(source, from, to, after, eol),
        _ => Err(NotWritable::Partial(
            "the two items stand in different places".to_owned(),
        )),
    }
}

/// The edits that move `item` (an import or an ontology annotation) to the first place of the ontology header.
fn header_start_edits(
    source: &SourceText,
    doc: &Document,
    item: &TextItem,
) -> Result<Vec<TextEdit>, NotWritable> {
    if let TextItem::Component(key) = item
        && let Some(broken) = source.stale(*key)
    {
        return Err(NotWritable::SyntaxError {
            line: broken.line(source.text()),
        });
    }
    let eol = eol(doc);
    match slot(source, doc, item)? {
        Slot::Entry {
            block,
            property,
            object,
        } => {
            let tree = source.tree();
            let text = tree.text();
            let mut nodes = BlockNodes::new(tree);
            let node = nodes
                .node(&source.blocks()[block])
                .ok_or_else(|| NotWritable::NotLocated("the ontology header".to_owned()))?;
            let typed = properties(node)
                .iter()
                .enumerate()
                .find_map(|(p, property)| {
                    let (predicate, objects) = parts(*property)?;
                    let predicate = text.slice(predicate.byte_range());
                    let is_type = predicate == "a"
                        || predicate == "rdf:type"
                        || predicate.contains("rdf-syntax-ns#type");
                    let ontology = objects
                        .iter()
                        .any(|o| text.slice(o.byte_range()).contains("Ontology"));
                    (is_type && ontology).then(|| (p, objects.len() - 1))
                });
            match typed {
                Some(_) if property == 0 && object == 0 => Ok(Vec::new()),
                Some(to) if to.0 + 1 == property && object == 0 => Ok(Vec::new()),
                Some(to) => turtle_entries(source, block, (property, object), to, true, eol),
                None if property == 0 && object == 0 => Ok(Vec::new()),
                None => turtle_entries(source, block, (property, object), (0, 0), false, eol),
            }
        }
        Slot::Child { block, child } => {
            if child == 0 {
                return Ok(Vec::new());
            }
            xml_children(source, block, child, 0, false, eol)
        }
        _ => Err(NotWritable::Partial(format!(
            "{item:?} is not in the ontology header"
        ))),
    }
}

/// The items a change adds, and the item each group begins with beside them: new ones go before it. Moving new items
/// leaves the old ones in their order, so each group is searched for it once.
pub(crate) struct NewItems<'a> {
    new: HashSet<&'a TextItem>,
    first_old: HashMap<TextGroup, Option<TextItem>>,
}

impl<'a> NewItems<'a> {
    pub(crate) fn new(items: &'a [TextItem]) -> NewItems<'a> {
        NewItems {
            new: items.iter().collect(),
            first_old: HashMap::new(),
        }
    }

    fn first_old(
        &mut self,
        source: &SourceText,
        doc: &Document,
        group: TextGroup,
    ) -> Option<TextItem> {
        let new = &self.new;
        self.first_old
            .entry(group)
            .or_insert_with(|| {
                let mut items = group_items(doc, source, group).into_iter();
                items.find(|item| !new.contains(item))
            })
            .clone()
    }
}

/// Where the new item `item` goes in a group whose text order is preserved; `new` are all that the change adds.
/// `None` keeps the location chosen by the format writer.
pub(crate) fn place_of_new(
    source: &SourceText,
    doc: &Document,
    item: &TextItem,
    new: &mut NewItems<'_>,
) -> Option<Place> {
    let group = group_of(doc, item)?;
    if let Some(first) = new.first_old(source, doc, group) {
        return Some(Place::Before(first));
    }
    match group {
        TextGroup::Imports => Some(Place::HeaderStart),
        TextGroup::OntologyAnnotations => {
            let imports = group_items(doc, source, TextGroup::Imports);
            match imports.last() {
                Some(last) => Some(Place::After(last.clone())),
                None => Some(Place::HeaderStart),
            }
        }
        TextGroup::GeneralClassAxioms | TextGroup::Prefixes => None,
    }
}

/// The place of an item in the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    /// Turtle: object `object` of the entry `property` of the statement `block`.
    Entry {
        block: usize,
        property: usize,
        object: usize,
    },
    /// RDF/XML: child element `child` of the node element of `block`.
    Child { block: usize, child: usize },
    /// A whole block: a statement, a node element, a directive; by its range.
    Block(Block),
    /// RDF/XML: attribute `attr` of the root start tag.
    Attr(usize),
}

/// A block by its range, and the range of what moves with it (comments right above it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Block {
    start: usize,
    end: usize,
}

fn slot(source: &SourceText, doc: &Document, item: &TextItem) -> Result<Slot, NotWritable> {
    let tree = source.tree();
    let not_found = || NotWritable::NotLocated(format!("{item:?}"));
    match item {
        TextItem::Prefix(name) => match tree.language() {
            SyntaxLanguage::RdfXml => {
                let root = tree
                    .xml()
                    .and_then(|x| x.root.as_ref())
                    .ok_or_else(not_found)?;
                let text = tree.text();
                let wanted = if name.is_empty() {
                    "xmlns".to_owned()
                } else {
                    format!("xmlns:{name}")
                };
                let found: Vec<usize> = root
                    .attrs
                    .iter()
                    .enumerate()
                    .filter(|(_, a)| text.slice(a.name.clone()) == wanted)
                    .map(|(i, _)| i)
                    .collect();
                match found.as_slice() {
                    [one] => Ok(Slot::Attr(*one)),
                    [] => Err(not_found()),
                    _ => Err(NotWritable::AmbiguousPrefix(name.clone())),
                }
            }
            _ => {
                let found: Vec<Range<usize>> = declarations(tree)
                    .into_iter()
                    .filter(|d| d.name == *name)
                    .map(|d| d.block)
                    .collect();
                match found.as_slice() {
                    [one] => Ok(Slot::Block(Block {
                        start: one.start,
                        end: one.end,
                    })),
                    [] => Err(not_found()),
                    _ => Err(NotWritable::AmbiguousPrefix(name.clone())),
                }
            }
        },
        TextItem::Component(key) => {
            let comp = doc.store().get(*key).ok_or_else(not_found)?;
            let spans = source.spans(*key);
            let blocks = source.blocks();
            let entry = matches!(
                comp.component,
                Component::OntologyAnnotation(_) | Component::Import(_)
            );
            if !entry {
                // A statement or node element of its own; reifications of its annotations stay where they are.
                let first = spans.first().ok_or_else(not_found)?;
                let block = &blocks[first.block];
                return Ok(Slot::Block(Block {
                    start: block.range.start,
                    end: block.range.end,
                }));
            }
            for span in &spans {
                let block = &blocks[span.block];
                match tree.language() {
                    SyntaxLanguage::Turtle => {
                        let mut nodes = BlockNodes::new(tree);
                        let Some(node) = nodes.node(block) else {
                            continue;
                        };
                        for (p, property) in properties(node).iter().enumerate() {
                            let Some((predicate, objects)) = parts(*property) else {
                                continue;
                            };
                            if !span.ranges.contains(&predicate.byte_range()) {
                                continue;
                            }
                            if let Some(o) = objects
                                .iter()
                                .position(|o| span.ranges.contains(&o.byte_range()))
                            {
                                return Ok(Slot::Entry {
                                    block: span.block,
                                    property: p,
                                    object: o,
                                });
                            }
                        }
                    }
                    SyntaxLanguage::RdfXml => {
                        let text = tree.text();
                        let window = text.window(block.range.clone());
                        let Ok(element) = parse_element(&window, block.range.clone()) else {
                            continue;
                        };
                        if let Some(c) = element
                            .children()
                            .position(|child| span.ranges.contains(&child.range))
                        {
                            return Ok(Slot::Child {
                                block: span.block,
                                child: c,
                            });
                        }
                    }
                    SyntaxLanguage::Manchester | SyntaxLanguage::Functional => {}
                }
            }
            Err(NotWritable::Partial(format!(
                "{item:?} is not an entry of its own"
            )))
        }
    }
}

/// The properties of a Turtle statement with an IRI subject; empty for others.
fn properties(node: Node<'_>) -> Vec<Node<'_>> {
    let parts = children(node);
    if parts
        .first()
        .is_some_and(|n| n.kind() == "blank_node_property_list")
    {
        return Vec::new();
    }
    parts
        .iter()
        .find(|n| n.kind() == "property_list")
        .map(|list| {
            children(*list)
                .into_iter()
                .filter(|n| n.kind() == "property")
                .collect()
        })
        .unwrap_or_default()
}

/// The predicate and the objects of a property.
fn parts(property: Node<'_>) -> Option<(Node<'_>, Vec<Node<'_>>)> {
    let parts = children(property);
    let (predicate, objects) = (parts.first()?, parts.get(1)?);
    Some((*predicate, children(*objects)))
}

/// One entry of a property list while it is rebuilt.
struct Entry {
    /// The entry it was (by index), if it is one of the text.
    old: Option<usize>,
    predicate: String,
    /// Between the predicate and the first object.
    between: String,
    /// The objects, numbered by the entry and place they had, and how to write them.
    objects: Vec<Item>,
    list: List,
    /// Between two objects.
    gap: String,
    changed: bool,
}

impl Entry {
    fn text(&self) -> String {
        format!(
            "{}{}{}",
            self.predicate,
            self.between,
            self.list.arrange(self.objects.clone(), &self.gap)
        )
    }
}

/// Moves object `from` (entry, object) of the statement in `block` before (or after) object `to`.
fn turtle_entries(
    source: &SourceText,
    block: usize,
    from: (usize, usize),
    to: (usize, usize),
    after: bool,
    eol: &'static str,
) -> Result<Vec<TextEdit>, NotWritable> {
    let tree = source.tree();
    let text = tree.text();
    let range = source.blocks()[block].range.clone();
    let mut nodes = BlockNodes::new(tree);
    let node = nodes.node(&source.blocks()[block]).ok_or_else(|| {
        NotWritable::Check(format!("no statement at {}..{}", range.start, range.end))
    })?;
    if node.has_error() {
        return Err(NotWritable::SyntaxError {
            line: crate::tree::start_line(node),
        });
    }
    let nodes = properties(node);
    let slots: Vec<Range<usize>> = nodes.iter().map(|n| n.byte_range()).collect();
    let multiline = slots.len() >= 2 && text.slice(slots[0].end..slots[1].start).contains('\n');
    let mut entries: Vec<Entry> = Vec::new();
    for (i, property) in nodes.iter().enumerate() {
        let (predicate, objects) = parts(*property).ok_or_else(|| {
            NotWritable::Partial(format!(
                "statement in line {}",
                crate::tree::start_line(node)
            ))
        })?;
        let (Some(first), Some(last)) = (objects.first(), objects.last()) else {
            return Err(NotWritable::Partial("an entry without objects".to_owned()));
        };
        if last.end_byte() != property.end_byte() {
            return Err(NotWritable::Partial(
                "an entry with text after its objects".to_owned(),
            ));
        }
        let gap = if objects.len() >= 2 {
            Asides::Hash.white(&text.slice(objects[0].end_byte()..objects[1].start_byte()))
        } else if multiline {
            format!(" ,{eol}{}", spaces(column(text, first.start_byte())))
        } else {
            ", ".to_owned()
        };
        let object_slots: Vec<Range<usize>> = objects.iter().map(|o| o.byte_range()).collect();
        let list = List::read(
            text,
            first.start_byte()..last.end_byte(),
            &object_slots,
            Asides::Hash,
            eol,
        )
        .numbered(i);
        entries.push(Entry {
            old: Some(i),
            predicate: text.slice(predicate.byte_range()).into_owned(),
            between: text
                .slice(predicate.end_byte()..first.start_byte())
                .into_owned(),
            objects: list.items.clone(),
            list,
            gap,
            changed: false,
        });
    }
    let all = slots[0].start..slots[slots.len() - 1].end;
    let rows = List::read(text, all, &slots, Asides::Hash, eol);
    let find = |entries: &[Entry], id: (usize, usize)| -> Option<(usize, usize)> {
        entries.iter().enumerate().find_map(|(e, entry)| {
            entry
                .objects
                .iter()
                .position(|o| o.old == Some(id))
                .map(|j| (e, j))
        })
    };
    // Take the object out.
    let (e, j) = find(&entries, from)
        .ok_or_else(|| NotWritable::NotLocated("the moved entry".to_owned()))?;
    let moved = entries[e].objects.remove(j);
    let predicate = entries[e].predicate.clone();
    // A comment between predicate and object stays with the old entry.
    let between = Asides::Hash.white(&entries[e].between);
    let list = entries[e].list.clone();
    let gap = entries[e].gap.clone();
    // An entry of one object moves whole: it keeps its text and the gap before it, and with that a comment above it.
    let whole = if entries[e].objects.is_empty() && !entries[e].changed {
        Some(entries.remove(e))
    } else {
        entries[e].changed = true;
        if entries[e].objects.is_empty() {
            entries.remove(e);
        }
        None
    };
    // Put it in at the target: into the target's list if the predicate is the same, else as an entry of its own,
    // splitting the target's list if the target is not at its edge.
    let (t, k) =
        find(&entries, to).ok_or_else(|| NotWritable::NotLocated("the target entry".to_owned()))?;
    let at = if after { k + 1 } else { k };
    if entries[t].predicate == predicate {
        // The comments of an entry that goes stay with its object.
        let moved = match &whole {
            Some(entry) => moved.instead_of(&rows.items[from.0], &entry.between),
            None => moved,
        };
        entries[t].objects.insert(at, moved);
        entries[t].changed = true;
    } else {
        let own = match whole {
            Some(mut entry) => {
                entry.objects = vec![moved];
                entry
            }
            None => Entry {
                old: None,
                predicate,
                between,
                objects: vec![moved],
                list,
                gap,
                changed: true,
            },
        };
        let count = entries[t].objects.len();
        if at == 0 {
            entries.insert(t, own);
        } else if at == count {
            entries.insert(t + 1, own);
        } else {
            let rest = entries[t].objects.split_off(at);
            entries[t].changed = true;
            let tail = Entry {
                old: None,
                predicate: entries[t].predicate.clone(),
                between: Asides::Hash.white(&entries[t].between),
                objects: rest,
                list: entries[t].list.clone(),
                gap: entries[t].gap.clone(),
                changed: true,
            };
            entries.insert(t + 1, own);
            entries.insert(t + 2, tail);
        }
    }
    let property_gap = if slots.len() >= 2 {
        text.slice(slots[0].end..slots[1].start).into_owned()
    } else {
        format!(" ;{eol}{}", spaces(column(text, slots[0].start)))
    };
    let entries = entries
        .iter()
        .map(|entry| match entry.old {
            Some(i) if !entry.changed => rows.items[i].clone(),
            Some(i) => rows.items[i].with_text(entry.text()),
            None => Item::new(entry.text()),
        })
        .collect();
    Ok(vec![TextEdit {
        text: rows.arrange(entries, &property_gap),
        range: rows.range,
    }])
}

/// Moves child element `from` of the node element of `block` before (or after) child `to`.
fn xml_children(
    source: &SourceText,
    block: usize,
    from: usize,
    to: usize,
    after: bool,
    eol: &'static str,
) -> Result<Vec<TextEdit>, NotWritable> {
    let text = source.text();
    let range = source.blocks()[block].range.clone();
    let window = text.window(range.clone());
    let element = parse_element(&window, range).map_err(|e| NotWritable::Check(e.message))?;
    let slots: Vec<Range<usize>> = element.children().map(|c| c.range.clone()).collect();
    let gap = if slots.len() >= 2 {
        text.slice(slots[0].end..slots[1].start).into_owned()
    } else {
        format!("{eol}{}", spaces(column(text, slots[0].start)))
    };
    let content = element.tag.end..element.end_tag.map_or(element.range.end, |end| end.start);
    let list = List::read(text, content, &slots, Asides::Xml, eol);
    Ok(vec![reordered(list, from, to, after, &gap)])
}

/// Moves attribute `from` of the root start tag before (or after) attribute `to`.
fn xml_attrs(
    source: &SourceText,
    from: usize,
    to: usize,
    after: bool,
    eol: &'static str,
) -> Result<Vec<TextEdit>, NotWritable> {
    let tree = source.tree();
    let root = tree
        .xml()
        .and_then(|x| x.root.as_ref())
        .ok_or_else(|| NotWritable::NoForm("no root element".to_owned()))?;
    let slots: Vec<Range<usize>> = root.attrs.iter().map(|a| a.range.clone()).collect();
    let text = tree.text();
    let gap = if slots.len() >= 2 {
        text.slice(slots[0].end..slots[1].start).into_owned()
    } else {
        " ".to_owned()
    };
    let attrs = slots[0].start..slots[slots.len() - 1].end;
    let list = List::read(text, attrs, &slots, Asides::Xml, eol);
    Ok(vec![reordered(list, from, to, after, &gap)])
}

/// `list` with item `from` moved before (or after) item `to`, as one edit: every item keeps the comments above and
/// beside it; an item that was first and now is not gets `gap`.
fn reordered(list: List, from: usize, to: usize, after: bool, gap: &str) -> TextEdit {
    let mut order: Vec<usize> = (0..list.items.len()).filter(|&i| i != from).collect();
    let at = order
        .iter()
        .position(|&i| i == to)
        .map_or(order.len(), |p| if after { p + 1 } else { p });
    order.insert(at, from);
    let items = order.iter().map(|&i| list.items[i].clone()).collect();
    TextEdit {
        text: list.arrange(items, gap),
        range: list.range,
    }
}

/// Moves the block `from` (with the comment lines right above it) before (or after) the block `to`, the blank line
/// between blocks as the text has it there.
fn move_block(
    source: &SourceText,
    from: Block,
    to: Block,
    after: bool,
    eol: &str,
) -> Vec<TextEdit> {
    let text = source.text();
    let xml = source.tree().language() == SyntaxLanguage::RdfXml;
    let lead = comment_lead(text, from.start, xml);
    let moved = text.slice(lead..from.end).into_owned();
    let cut = deletion_range(text, lead..from.end, None);
    let target_lead = comment_lead(text, to.start, xml);
    // A blank line before the target: blocks stand apart.
    let blank = target_lead >= 2
        && text
            .slice(text.line_start(target_lead.saturating_sub(2))..target_lead)
            .trim()
            .is_empty()
        && text
            .slice(target_lead.saturating_sub(2)..target_lead)
            .contains('\n');
    let separator = if blank {
        format!("{eol}{eol}")
    } else {
        eol.to_owned()
    };
    let insert = if after {
        TextEdit {
            range: to.end..to.end,
            text: format!("{separator}{moved}"),
        }
    } else {
        TextEdit {
            range: target_lead..target_lead,
            text: format!("{moved}{separator}"),
        }
    };
    vec![
        TextEdit {
            range: cut,
            text: String::new(),
        },
        insert,
    ]
}

/// Where the comment lines right above `start` begin (Turtle `#`, XML `<!-- -->`), at the start of a line; `start`'s
/// line start if there are none.
fn comment_lead(text: &Text, start: usize, xml: bool) -> usize {
    let mut lead = text.line_start(start);
    if !text.slice(lead..start).trim().is_empty() {
        return start;
    }
    while lead > 0 {
        let previous = text.line_start(lead - 1);
        let line = text.slice(previous..lead);
        let line = line.trim();
        let comment = if xml {
            line.starts_with("<!--") && line.ends_with("-->")
        } else {
            line.starts_with('#')
        };
        if !comment {
            break;
        }
        lead = previous;
    }
    lead
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::Arc;

    use model::Kinded;

    use super::*;
    use crate::{read_tolerant, write_document};

    thread_local! {
        /// How often a group was read as a whole.
        pub(super) static GROUPS_READ: Cell<usize> = const { Cell::new(0) };
    }

    const HEAD: &str = "@prefix : <http://e/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://e/> a owl:Ontology .
:p a owl:ObjectProperty .
:A a owl:Class .
";

    /// An annotated general class axiom of its own for each number.
    fn axioms(numbers: Range<usize>) -> String {
        numbers
            .map(|n| {
                format!(
                    "_:g{n} a owl:Restriction ; owl:onProperty :p ; owl:minCardinality \"{n}\"^^<http://www.w3.org/2001/XMLSchema#nonNegativeInteger> ;\n  rdfs:subClassOf :A .\n\
                     [] a owl:Axiom ; owl:annotatedSource _:g{n} ; owl:annotatedProperty rdfs:subClassOf ;\n  owl:annotatedTarget :A ; rdfs:comment \"why\" .\n"
                )
            })
            .collect()
    }

    /// How often a group is read when `new` axioms join `old` ones in one change.
    fn groups_read(old: usize, new: usize) -> usize {
        let read = |text: String| {
            read_tolerant(SyntaxLanguage::Turtle, text, &[]).unwrap_or_else(|e| panic!("{e}"))
        };
        let (parsed, loaded) = read(format!("{HEAD}{}", axioms(0..old)));
        let components = parsed.components.clone();
        let before = Document::from_parsed(
            model::DocId::from_raw(1),
            "o.ttl".into(),
            Default::default(),
            parsed,
        );
        let source = loaded.into_source_text(&components, |comp| before.store().find(comp));
        let mut after = before.clone();
        let added: Vec<_> = read(format!("{HEAD}{}", axioms(old..old + new)))
            .0
            .components
            .iter()
            .filter(|c| c.kind() == ComponentKind::SubClassOf)
            .map(|comp| {
                assert!(!comp.ann.is_empty());
                let key = after.store_mut().insert(Arc::clone(comp));
                (key.unwrap_or_else(|e| panic!("{e}")), Arc::clone(comp))
            })
            .collect();
        assert_eq!(added.len(), new);
        let change = DocChange {
            added,
            ..DocChange::default()
        };
        GROUPS_READ.set(0);
        let written =
            write_document(&source, &before, &after, &change).unwrap_or_else(|e| panic!("{e}"));
        let reads = GROUPS_READ.get();
        let order = group_items(&after, &written.source, TextGroup::GeneralClassAxioms);
        assert_eq!(order.len(), old + new);
        let is_new = |item: &TextItem| {
            change
                .added
                .iter()
                .any(|(k, _)| *item == TextItem::Component(*k))
        };
        assert!(order[..new].iter().all(is_new), "the new ones come first");
        reads
    }

    #[test]
    fn many_new_axioms_read_their_group_once() {
        for old in [0, 3] {
            assert_eq!(groups_read(old, 2), groups_read(old, 24), "beside {old}");
        }
    }
}
