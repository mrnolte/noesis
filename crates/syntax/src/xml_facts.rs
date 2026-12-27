//! RDF/XML: the rubric of each node element, which places new node elements. The OWL API
//! writes node elements in rubrics (classes, object properties, …), sorted by IRI; where a new one goes depends on
//! all node elements of the text. A block's rubric depends only on its own element and the root element, so it is
//! kept per block and an edit updates the rubrics of its blocks only, instead of reading every node element.
//!
//! The subject IRI of a node element, by which a rubric is sorted, is in the XML index already
//! ([`crate::xml::XmlBlockRef::subject_iri`]).

use std::collections::HashMap;

use imbl::{OrdMap, OrdSet};

use crate::SyntaxTree;
use crate::block_table::{BlockDiff, BlockId, BlockTable};
use crate::parallel;
use crate::write::rdf_xml::{Rubric, block_rubric};

/// What one block contributes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct XmlBlockFacts {
    /// The rubric of the node element; `None` for the root element and for reifications (`owl:Axiom`,
    /// `owl:Annotation`), which belong to the node element before them.
    pub(crate) rubric: Option<Rubric>,
    /// The proposal keys of its blank nodes ([`crate::rdf_xml::element_keys`]).
    pub(crate) keys: Box<[u32]>,
}

/// The facts of all blocks of an RDF/XML text, in text order (ids are ordered like the blocks). Every block of the
/// text has an entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct XmlFacts {
    blocks: OrdMap<BlockId, XmlBlockFacts>,
    /// The blocks with each proposal key, kept with `blocks` by [`XmlFacts::set`] and [`XmlFacts::remove`].
    keys: OrdMap<u32, OrdSet<BlockId>>,
}

impl XmlFacts {
    /// The facts of `blocks` (block indices and facts) with the ids of `table`.
    pub(crate) fn new(table: &BlockTable, blocks: Vec<(usize, XmlBlockFacts)>) -> XmlFacts {
        let mut facts = XmlFacts::default();
        for (block, block_facts) in blocks {
            if let Some(id) = table.id(block) {
                facts.set(id, block_facts);
            }
        }
        facts
    }

    /// Sets the facts of `block`, in place of those it had.
    fn set(&mut self, block: BlockId, facts: XmlBlockFacts) {
        self.remove(block);
        for key in &facts.keys {
            self.keys.entry(*key).or_default().insert(block);
        }
        self.blocks.insert(block, facts);
    }

    /// Removes the facts of `block`.
    fn remove(&mut self, block: BlockId) {
        let Some(old) = self.blocks.remove(&block) else {
            return;
        };
        for key in old.keys.iter() {
            if let Some(set) = self.keys.get_mut(key) {
                set.remove(&block);
                if set.is_empty() {
                    self.keys.remove(key);
                }
            }
        }
    }

    /// The number of blocks with facts.
    pub(crate) fn len(&self) -> usize {
        self.blocks.len()
    }

    /// Block ids and facts in text order; the ordinal of an entry is its block index.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (BlockId, &XmlBlockFacts)> + '_ {
        self.blocks.iter().map(|(id, facts)| (*id, facts))
    }

    /// `blocks` and every node element that shares an `rdf:nodeID` or a proposal key with one of them, transitively,
    /// sorted: what must be evaluated together for the blank nodes to be complete and labelled as in the whole text.
    /// `table` is the block table of `tree`; these facts are those of its blocks except the `changed` ones, which are
    /// read from `tree`.
    pub(crate) fn connected(
        &self,
        tree: &SyntaxTree,
        table: &BlockTable,
        changed: &[usize],
        blocks: &[usize],
    ) -> Vec<usize> {
        let changed_keys = crate::rdf_xml::element_keys(tree, changed);
        let keys_of = |b: usize| -> &[u32] {
            match changed_keys.get(&b) {
                Some(keys) => keys,
                None => table
                    .id(b)
                    .and_then(|id| self.blocks.get(&id))
                    .map_or(&[], |facts| &facts.keys),
            }
        };
        let mut out = crate::rdf_xml::connected(tree, blocks);
        let mut seen: std::collections::HashSet<u32> = std::collections::HashSet::new();
        loop {
            let fresh: std::collections::HashSet<u32> = out
                .iter()
                .flat_map(|&b| keys_of(b).iter().copied())
                .filter(|key| seen.insert(*key))
                .collect();
            if fresh.is_empty() {
                return out;
            }
            let shares = |keys: &[u32]| keys.iter().any(|key| fresh.contains(key));
            let mut more: Vec<usize> = fresh
                .iter()
                .filter_map(|key| self.keys.get(key))
                .flat_map(|set| set.iter())
                .filter_map(|id| table.index(*id))
                .filter(|b| !changed_keys.contains_key(b))
                .chain(
                    changed_keys
                        .iter()
                        .filter(|(_, keys)| shares(keys))
                        .map(|(b, _)| *b),
                )
                .filter(|b| out.binary_search(b).is_err())
                .collect();
            more.sort_unstable();
            more.dedup();
            if more.is_empty() {
                return out;
            }
            more.extend(out.iter().copied());
            out = crate::rdf_xml::connected(tree, &more);
        }
    }

    /// The facts after the edit that made `table` from the old table and `diff`: the changed blocks' are gone, the
    /// others' carry their new ids.
    pub(crate) fn kept(&self, old: &BlockTable, table: &BlockTable, diff: &BlockDiff) -> XmlFacts {
        let mut kept = self.clone();
        for id in diff.changed_old().filter_map(|i| old.id(i)) {
            kept.remove(id);
        }
        if !diff.renumbered {
            return kept;
        }
        let mut renumbered = XmlFacts::default();
        for (id, facts) in kept.blocks {
            if let Some(new) = old
                .index(id)
                .and_then(|i| diff.old_to_new[i])
                .and_then(|i| table.id(i))
            {
                renumbered.set(new, facts);
            }
        }
        renumbered
    }

    /// The facts of the text of `tree` after an edit, from these (see [`XmlFacts::kept`]): the changed blocks
    /// (`diff`) get their facts. A namespace of the root element that came, went or changed (`old`: the tree
    /// before) adds the blocks that write its prefix; all blocks get their facts if anything else of the root
    /// element or the DTD changed, or the default namespace, on which every name depends, or if blocks are missing.
    pub(crate) fn updated(
        mut self,
        old: &SyntaxTree,
        tree: &SyntaxTree,
        table: &BlockTable,
        diff: &BlockDiff,
    ) -> XmlFacts {
        let blocks = table.blocks().len();
        let prefixes = match (old.xml(), tree.xml()) {
            (Some(old), Some(new)) => new.changed_prefixes(old),
            _ => None,
        };
        let Some(prefixes) = prefixes else {
            let all: Vec<usize> = (0..blocks).collect();
            return XmlFacts::new(table, xml_block_facts(tree, &all));
        };
        let mut changed: Vec<usize> = diff.changed_new().collect();
        changed.extend(blocks_writing(tree, table, &prefixes));
        changed.sort_unstable();
        changed.dedup();
        for (block, facts) in xml_block_facts(tree, &changed) {
            if let Some(id) = table.id(block) {
                self.set(id, facts);
            }
        }
        if self.blocks.len() != blocks {
            logging::debug!(
                "RDF/XML facts incomplete; all made anew",
                kept = self.blocks.len(),
                blocks = blocks
            );
            let all: Vec<usize> = (0..blocks).collect();
            return XmlFacts::new(table, xml_block_facts(tree, &all));
        }
        self
    }
}

/// The blocks of `tree` whose text has `prefix:` for one of `prefixes`: the blocks whose names a namespace of these
/// prefixes may resolve, and some more (the text of a literal or a comment).
fn blocks_writing(tree: &SyntaxTree, table: &BlockTable, prefixes: &[String]) -> Vec<usize> {
    let blocks = table.blocks();
    prefixes
        .iter()
        .flat_map(|prefix| {
            tree.text().ranges_with(
                blocks.len(),
                |i| blocks[i].range.clone(),
                &format!("{prefix}:"),
            )
        })
        .collect()
}

/// The facts of the blocks `which` (indices into the blocks of `tree`); in parallel for many blocks.
pub(crate) fn xml_block_facts(tree: &SyntaxTree, which: &[usize]) -> Vec<(usize, XmlBlockFacts)> {
    xml_block_facts_with(tree, which, None)
}

/// Like [`xml_block_facts`], with the proposal keys of the blocks taken from `keys` where it has them
/// ([`crate::rdf_xml::index_keys`]); the others' are found.
pub(crate) fn xml_block_facts_with(
    tree: &SyntaxTree,
    which: &[usize],
    keys: Option<&HashMap<usize, Vec<u32>>>,
) -> Vec<(usize, XmlBlockFacts)> {
    let Some(xml) = tree.xml() else {
        return which
            .iter()
            .map(|&b| (b, XmlBlockFacts::default()))
            .collect();
    };
    let first = crate::rdf_xml::first_element(xml);
    let text = tree.text();
    parallel::map_chunks(which, |chunk| {
        let missing: Vec<usize> = chunk
            .iter()
            .copied()
            .filter(|b| keys.is_none_or(|keys| !keys.contains_key(b)))
            .collect();
        let mut found = crate::rdf_xml::element_keys(tree, &missing);
        chunk
            .iter()
            .map(|&b| {
                let rubric = b
                    .checked_sub(first)
                    .and_then(|i| xml.blocks().get(i))
                    .and_then(|block| block_rubric(text, xml, block));
                let keys = match keys.and_then(|keys| keys.get(&b)) {
                    Some(keys) => keys.clone(),
                    None => found.remove(&b).unwrap_or_default(),
                };
                (
                    b,
                    XmlBlockFacts {
                        rubric,
                        keys: keys.into_boxed_slice(),
                    },
                )
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SyntaxLanguage, parse};

    /// [`XmlFacts::connected`] with all blocks scanned for each new key.
    fn connected_by_scan(
        facts: &XmlFacts,
        tree: &SyntaxTree,
        table: &BlockTable,
        blocks: &[usize],
    ) -> Vec<usize> {
        let keys_of = |b: usize| -> &[u32] {
            table
                .id(b)
                .and_then(|id| facts.blocks.get(&id))
                .map_or(&[], |facts| &facts.keys)
        };
        let mut out = crate::rdf_xml::connected(tree, blocks);
        let mut seen: std::collections::HashSet<u32> = std::collections::HashSet::new();
        loop {
            let fresh: std::collections::HashSet<u32> = out
                .iter()
                .flat_map(|&b| keys_of(b).iter().copied())
                .filter(|key| seen.insert(*key))
                .collect();
            let mut more: Vec<usize> = facts
                .blocks
                .iter()
                .filter(|(_, f)| f.keys.iter().any(|key| fresh.contains(key)))
                .filter_map(|(id, _)| table.index(*id))
                .filter(|b| out.binary_search(b).is_err())
                .collect();
            if more.is_empty() {
                return out;
            }
            more.extend(out.iter().copied());
            out = crate::rdf_xml::connected(tree, &more);
        }
    }

    /// The facts after `from` in the root element became `to`, as kept and updated, and as made anew.
    fn after_root_edit(text: &str, from: &str, to: &str) -> (XmlFacts, XmlFacts) {
        let tree = parse(SyntaxLanguage::RdfXml, text).unwrap_or_else(|e| panic!("{e}"));
        let table = BlockTable::new(tree.blocks(), tree.text());
        let all: Vec<usize> = (0..table.blocks().len()).collect();
        let facts = XmlFacts::new(&table, xml_block_facts(&tree, &all));
        let at = text.find(from).unwrap_or_else(|| panic!("{from}"));
        let edit = crate::TextEdit {
            range: at..at + from.len(),
            text: to.to_owned(),
        };
        let edited = tree
            .edited(edit.range.clone(), &edit.text)
            .unwrap_or_else(|e| panic!("{e}"));
        let (next, diff) = table.next(edited.blocks(), &[edit.shape()], &[], edited.text());
        let updated = facts
            .kept(&table, &next, &diff)
            .updated(&tree, &edited, &next, &diff);
        let all: Vec<usize> = (0..next.blocks().len()).collect();
        let fresh = XmlFacts::new(&next, xml_block_facts(&edited, &all));
        (updated, fresh)
    }

    #[test]
    fn a_changed_namespace_updates_the_blocks_that_write_its_prefix() {
        let text = r#"<?xml version="1.0"?>
<rdf:RDF xml:base="http://example.org/o"
     xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
     xmlns:owl="http://www.w3.org/2002/07/owl#"
     xmlns:k="http://www.w3.org/2002/07/owl#">
    <owl:Ontology rdf:about="http://example.org/o"/>

    <k:Class rdf:about="http://example.org/o#A"/>

    <owl:ObjectProperty rdf:about="http://example.org/o#p"/>
</rdf:RDF>
"#;
        let own = r#"xmlns:k="http://www.w3.org/2002/07/owl#""#;
        for to in [
            // `k:Class` names something else: its block reads otherwise though its text stays.
            r#"xmlns:k="http://example.org/k#""#,
            // A namespace no element uses.
            r#"xmlns:k="http://www.w3.org/2002/07/owl#" xmlns:unused="http://example.org/u#""#,
            // Gone: `k:Class` no longer reads.
            "",
            // A prefix that ends another one, which keeps its namespace.
            r#"xmlns:k="http://example.org/k#" xmlns:xk="http://www.w3.org/2002/07/owl#""#,
            // The default namespace: every block.
            r#"xmlns:k="http://www.w3.org/2002/07/owl#" xmlns="http://example.org/d#""#,
        ] {
            let (updated, fresh) = after_root_edit(text, own, to);
            assert_eq!(updated, fresh, "{to}");
        }
    }

    #[test]
    fn closure_over_the_key_index_equals_the_scan_over_all_blocks() {
        let entries: Vec<testkit::Entry> = testkit::manifest()
            .into_iter()
            .filter(|e| e.format == "rdfxml" && e.group == testkit::Group::Small && !e.is_copy())
            .collect();
        testkit::require_present(&entries);
        let mut checked = 0;
        for entry in &entries {
            let Ok(text) = String::from_utf8(entry.read()) else {
                continue;
            };
            // Small files: every block of each is checked.
            if text.len() > 512 * 1024 {
                continue;
            }
            let path = entry.to_string();
            let tree = parse(SyntaxLanguage::RdfXml, text).unwrap_or_else(|e| panic!("{e}"));
            let table = BlockTable::new(tree.blocks(), tree.text());
            let all: Vec<usize> = (0..table.blocks().len()).collect();
            let facts = XmlFacts::new(&table, xml_block_facts(&tree, &all));
            for b in &all {
                assert_eq!(
                    facts.connected(&tree, &table, &[], &[*b]),
                    connected_by_scan(&facts, &tree, &table, &[*b]),
                    "{path}, block {b}"
                );
                checked += 1;
            }
        }
        assert!(checked > 100, "only {checked} blocks");
    }
}
