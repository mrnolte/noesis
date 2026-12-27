//! The source text of a document next to its model: syntax tree, blocks and the spans of its components, and the
//! persistent map of all source texts that the writer publishes with each revision.
//!
//! Spans are kept relative to their block, which has a stable id: an edit maps anew only the
//! components of the blocks it changes, and a source text shares everything else with the one before it.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;
use std::sync::Arc;

use imbl::OrdMap;
use model::{AxiomKey, Comp, DocId, Revision};

use crate::block_read::BlockReads;
use crate::block_table::{BlockDiff, BlockId, BlockSerial, BlockTable, Fingerprint};
use crate::blocks::{Block, changed_errors};
use crate::facts::{TurtleFacts, block_facts, connected_blocks};
use crate::input::broken_regions;
use crate::parallel;
use crate::shift::{Delta, EditShape};
use crate::spans::{
    FromLoading, Location, RdfIndex, Span, SpanMap, SpanQuality, map_spans_excluding,
};
use crate::text::Text;
use crate::xml_facts::{XmlFacts, xml_block_facts};
use crate::{SyntaxLanguage, SyntaxTree};

/// A region of a source text that does not read: a block with a syntax error, text the grammar cannot place, or
/// a block that does not evaluate. It contributes nothing to the model; the components it held before
/// stay as stale ones.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Broken {
    /// The byte range in the text.
    pub range: Range<usize>,
    /// The byte offset of the first error in it, or its start if it has none. An offset rather than a line, so
    /// that moving the region moves it too.
    pub(crate) first_error: usize,
}

impl Broken {
    /// A region whose first error lies at `first_error`.
    pub(crate) fn new(range: Range<usize>, first_error: usize) -> Self {
        Self { range, first_error }
    }

    /// A region without a place of its own for the error: its start counts.
    pub(crate) fn at_start(range: Range<usize>) -> Self {
        let first_error = range.start;
        Self { range, first_error }
    }

    /// The line of the first error in `text`, the text the region belongs to, counted from 1.
    pub fn line(&self, text: &Text) -> usize {
        text.line_number(self.first_error)
    }

    /// The region moved by `delta` bytes.
    pub(crate) fn moved(&self, delta: Delta) -> Self {
        Self {
            range: delta.apply_range(&self.range),
            first_error: delta.apply(self.first_error),
        }
    }
}

/// The stale components of a source text with the ranges of their broken regions: what undo needs to bring back
/// a state whose text alone does not tell which components are stale (see [`crate::input_document`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StaleMarks(pub(crate) BTreeMap<AxiomKey, (Range<usize>, usize)>);

impl StaleMarks {
    /// Whether no component is stale.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What of a source text does not read: the parts of a [`SourceText`] beside tree and spans.
pub(crate) struct Regions {
    /// The broken regions.
    pub(crate) broken: Vec<Broken>,
    /// The stale components.
    pub(crate) stale: BTreeMap<AxiomKey, Stale>,
    /// The blocks Horned-OWL rejects.
    pub(crate) rejected: Vec<Range<usize>>,
    /// Turtle: the blocks that do not evaluate.
    pub(crate) problems: Vec<Range<usize>>,
}

/// A stale component: the broken region its text is in, and its item in the block it came from (for matching it by
/// source location once the region reads again).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stale {
    /// Index into [`SourceText::broken`].
    pub(crate) region: usize,
    /// The top-level property of the block, as in [`Location::item`].
    pub(crate) item: usize,
}

/// A source text read with Horned-OWL whose spans are not mapped yet: what loading hands on, so that the document
/// is usable before its source text is. The mapping runs as a task on a snapshot of
/// the document ([`PendingSource::into_source_text`]); until then the views that need spans are partial.
#[derive(Debug)]
pub struct PendingSource {
    tree: Pending,
    /// The statements Horned-OWL rejects in context (Turtle; see [`crate::read_tolerant`]).
    rejected: Vec<Range<usize>>,
    /// What loading found that the mapping takes.
    from_loading: Option<FromLoading>,
}

/// The text of a pending source: parsed, or (Functional, read block by block) parsed only when it is mapped, so that
/// tree and model are not in memory at once while loading.
#[derive(Clone, Debug)]
enum Pending {
    Tree(SyntaxTree),
    /// The text, its language and its prefix declarations, found while it was read.
    Text(Text, SyntaxLanguage, Vec<(String, String)>),
}

impl PendingSource {
    pub(crate) fn new(
        tree: SyntaxTree,
        rejected: Vec<Range<usize>>,
        from_loading: Option<FromLoading>,
    ) -> PendingSource {
        PendingSource {
            tree: Pending::Tree(tree),
            rejected,
            from_loading,
        }
    }

    /// A source of `text` in `language` not parsed yet, with what loading read from its blocks.
    pub(crate) fn unparsed(
        text: Text,
        language: SyntaxLanguage,
        prefixes: Vec<(String, String)>,
        reads: BlockReads,
    ) -> PendingSource {
        PendingSource {
            tree: Pending::Text(text, language, prefixes),
            rejected: Vec::new(),
            from_loading: Some(FromLoading::Reads(reads)),
        }
    }

    /// The text.
    pub fn text(&self) -> &Text {
        match &self.tree {
            Pending::Tree(tree) => tree.text(),
            Pending::Text(text, _, _) => text,
        }
    }

    /// The language of the text.
    pub fn language(&self) -> SyntaxLanguage {
        match &self.tree {
            Pending::Tree(tree) => tree.language(),
            Pending::Text(_, language, _) => *language,
        }
    }

    /// The prefix declarations of the text (see [`SyntaxTree::prefixes`]).
    pub fn prefixes(&self) -> Vec<(String, String)> {
        match &self.tree {
            Pending::Tree(tree) => tree.prefixes(),
            Pending::Text(_, _, prefixes) => prefixes.clone(),
        }
    }

    /// The line (from 1) of the first region of the text that did not read into `components`, its components as
    /// read: a syntax error, or a block the reader rejected, as the source text marks them
    /// ([`SourceText::broken`]); 1 if the text does not parse at all. `None` if all of it read. Builds the source text
    /// for it: call it on a task.
    pub fn first_unread_line(self, components: &[Arc<Comp>]) -> Option<usize> {
        let Some(source) = self.into_source_text(components, |_| None, &|| false) else {
            return Some(1);
        };
        source
            .broken()
            .first()
            .map(|broken| broken.line(source.text()))
    }

    /// Maps `components`, read from the text, to their spans and builds the source text, once `key` gives their
    /// keys (from the store of the document). The keys, the block table and the mapping run in parallel. `None` if
    /// `cancelled` says so between the stages.
    pub fn into_source_text(
        self,
        components: &[Arc<Comp>],
        key: impl Fn(&Comp) -> Option<AxiomKey> + Sync,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<SourceText> {
        if cancelled() {
            return None;
        }
        let tree = match self.tree {
            Pending::Tree(tree) => tree,
            Pending::Text(text, language, _) => {
                match logging::span!("syntax_parse")
                    .in_scope(|| crate::tree::parse_text(language, text))
                {
                    Ok(tree) => tree,
                    Err(err) => {
                        // Reported by whoever waits for the text.
                        logging::debug!("the source text does not parse", why = err);
                        return None;
                    }
                }
            }
        };
        if cancelled() {
            return None;
        }
        let blocks = tree.blocks();
        // The rope is shared, not copied; the tree goes to the mapping.
        let text = tree.text().clone();
        let (table, keys, loaded) = std::thread::scope(|scope| {
            let table_blocks = blocks.clone();
            let text = &text;
            let table = scope.spawn(move || BlockTable::new(table_blocks, text));
            let keys = scope.spawn(|| keys_of(components, &key));
            let loaded = LoadedSource::build(
                tree,
                blocks.clone(),
                components,
                &self.rejected,
                self.from_loading,
            );
            let table = table
                .join()
                .unwrap_or_else(|_| BlockTable::new(blocks, text));
            let keys = keys.join().unwrap_or_else(|_| keys_of(components, &key));
            (table, keys, loaded)
        });
        if cancelled() {
            return None;
        }
        Some(loaded.finish(table, &keys))
    }
}

/// The key of each of `components`, on several threads for large documents.
fn keys_of(
    components: &[Arc<Comp>],
    key: &(impl Fn(&Comp) -> Option<AxiomKey> + Sync),
) -> Vec<Option<AxiomKey>> {
    parallel::map_chunks(components, |chunk| {
        chunk.iter().map(|comp| key(comp)).collect()
    })
}

/// A parsed source text with the spans of the components read from it, before the components have keys.
///
/// The writer turns it into a [`SourceText`] once the keys exist. Loading maps on a snapshot instead
/// ([`PendingSource::into_source_text`]), off the writer thread.
#[derive(Clone, Debug)]
pub struct LoadedSource {
    tree: SyntaxTree,
    map: SpanMap,
    broken: Vec<Broken>,
    rejected: Vec<Range<usize>>,
    problems: Vec<Range<usize>>,
}

impl LoadedSource {
    /// Maps `components`, read from the text of `tree`, to their spans.
    pub fn new(tree: SyntaxTree, components: &[Arc<Comp>]) -> LoadedSource {
        LoadedSource::with_rejected(tree, components, &[])
    }

    /// Like [`LoadedSource::new`], with the statements Horned-OWL rejects in context (see
    /// [`crate::read_tolerant`]); they count as broken.
    pub fn with_rejected(
        tree: SyntaxTree,
        components: &[Arc<Comp>],
        rejected: &[Range<usize>],
    ) -> LoadedSource {
        let blocks = tree.blocks();
        LoadedSource::build(tree, blocks, components, rejected, None)
    }

    /// `all`: the blocks of `tree`; `from_loading`: what loading found that the mapping takes.
    pub(crate) fn build(
        tree: SyntaxTree,
        all: Vec<Block>,
        components: &[Arc<Comp>],
        rejected: &[Range<usize>],
        from_loading: Option<FromLoading>,
    ) -> LoadedSource {
        let rejected_blocks: Vec<usize> = (0..all.len())
            .filter(|&i| rejected.contains(&all[i].range))
            .collect();
        let map = map_spans_excluding(&tree, all, components, &rejected_blocks, from_loading);
        let blocks = map.blocks();
        let mut unreadable = map.unreadable().to_vec();
        unreadable.extend(&rejected_blocks);
        let broken = broken_regions(&tree, blocks, &unreadable);
        // Manchester and Functional: every block Horned-OWL does not read is rejected; Turtle: the statements given
        // (the blocks that do not evaluate are found anew each time).
        let mut rejected_blocks = match tree.language() {
            SyntaxLanguage::Turtle | SyntaxLanguage::RdfXml => rejected_blocks,
            SyntaxLanguage::Manchester | SyntaxLanguage::Functional => unreadable,
        };
        rejected_blocks.sort_unstable();
        rejected_blocks.dedup();
        let rejected = rejected_blocks
            .into_iter()
            .map(|i| blocks[i].range.clone())
            .collect();
        let problems = match tree.language() {
            SyntaxLanguage::Turtle | SyntaxLanguage::RdfXml => map
                .unreadable()
                .iter()
                .map(|&i| blocks[i].range.clone())
                .collect(),
            SyntaxLanguage::Manchester | SyntaxLanguage::Functional => Vec::new(),
        };
        LoadedSource {
            tree,
            map,
            broken,
            rejected,
            problems,
        }
    }

    /// The syntax tree.
    pub fn tree(&self) -> &SyntaxTree {
        &self.tree
    }

    /// The spans by index into the components given to [`LoadedSource::new`].
    pub fn map(&self) -> &SpanMap {
        &self.map
    }

    /// The regions of the text that do not read.
    pub fn broken(&self) -> &[Broken] {
        &self.broken
    }

    /// The prefix declarations of the text (see [`SyntaxTree::prefixes`]).
    pub fn prefixes(&self) -> Vec<(String, String)> {
        self.tree.prefixes()
    }

    /// The source text for `components` (the same list as for [`LoadedSource::new`]) once `key` gives their keys.
    /// Components without key are left out; equal components share one key and their spans.
    pub fn into_source_text(
        self,
        components: &[Arc<Comp>],
        key: impl Fn(&Comp) -> Option<AxiomKey> + Sync,
    ) -> SourceText {
        let blocks = self.map.blocks();
        let text = self.tree.text();
        let (table, keys) = std::thread::scope(|scope| {
            let table = scope.spawn(|| BlockTable::new(blocks.to_vec(), text));
            let keys = keys_of(components, &key);
            let table = table
                .join()
                .unwrap_or_else(|_| BlockTable::new(blocks.to_vec(), text));
            (table, keys)
        });
        self.finish(table, &keys)
    }

    /// The source text with the block table of its blocks and the key of each component.
    fn finish(mut self, table: BlockTable, keys: &[Option<AxiomKey>]) -> SourceText {
        let fingerprint = table.fingerprint(self.tree.text().len());
        let mut facts = TurtleFacts::default();
        for (block, block_facts) in std::mem::take(&mut self.map.facts) {
            if let Some(id) = table.id(block) {
                facts.set(id, block_facts);
            }
        }
        let xml_facts = XmlFacts::new(&table, std::mem::take(&mut self.map.xml_facts));
        // The components with spans by key; equal components share one key.
        let mut keyed: Vec<(AxiomKey, usize)> = keys
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.map.spans(*i).is_empty())
            .filter_map(|(i, key)| Some(((*key)?, i)))
            .collect();
        keyed.sort_unstable();
        let maps = SpanMaps::bulk(&table, &self.map, &keyed);
        // What the mapping found without an owning component, for every statement; none in a broken region, which
        // does not count.
        let residual = ResidualCache::default();
        if let Some((context, mut by_block)) = self.map.residual.take() {
            let mut cache = residual
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (i, block) in self.map.blocks().iter().enumerate() {
                if let Some(serial) = table.serial(i)
                    && is_statement(block)
                {
                    let triples = if in_broken(&self.broken, block) {
                        Vec::new()
                    } else {
                        by_block.remove(&i).unwrap_or_default()
                    };
                    cache.insert((serial, context), triples);
                }
            }
        }
        SourceText {
            residual,
            tree: self.tree,
            table,
            fingerprint,
            maps,
            facts,
            xml_facts,
            broken: self.broken,
            stale: BTreeMap::new(),
            rejected: self.rejected,
            problems: self.problems,
            duplicates: std::sync::OnceLock::new(),
        }
    }
}

/// A span relative to its block: the form in which a [`SourceText`] keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RelSpan {
    block: BlockId,
    /// Byte ranges relative to the start of the block.
    ranges: Box<[Range<usize>]>,
    quality: SpanQuality,
}

/// A map in two layers: what loading built, in one go and shared by every later source text, and the changes since,
/// in a persistent map that each source text shares with the one before. Building a persistent
/// map key by key takes a second for the largest documents; the layers keep loading as fast as a plain map.
#[derive(Clone, Debug)]
struct Layered<K: Ord + Clone, V: Clone> {
    base: Arc<BTreeMap<K, V>>,
    /// Changed and new entries; `None` where an entry of `base` went.
    changes: OrdMap<K, Option<V>>,
    len: usize,
}

impl<K: Ord + Clone, V: Clone> Default for Layered<K, V> {
    fn default() -> Self {
        Layered {
            base: Arc::new(BTreeMap::new()),
            changes: OrdMap::new(),
            len: 0,
        }
    }
}

impl<K: Ord + Clone, V: Clone> FromIterator<(K, V)> for Layered<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(entries: I) -> Self {
        let base: BTreeMap<K, V> = entries.into_iter().collect();
        Layered {
            len: base.len(),
            base: Arc::new(base),
            changes: OrdMap::new(),
        }
    }
}

impl<K: Ord + Clone, V: Clone> Layered<K, V> {
    fn get(&self, key: &K) -> Option<&V> {
        match self.changes.get(key) {
            Some(changed) => changed.as_ref(),
            None => self.base.get(key),
        }
    }

    fn contains_key(&self, key: &K) -> bool {
        self.get(key).is_some()
    }

    fn len(&self) -> usize {
        self.len
    }

    fn insert(&mut self, key: K, value: V) {
        if !self.contains_key(&key) {
            self.len += 1;
        }
        self.changes.insert(key, Some(value));
    }

    fn remove(&mut self, key: &K) -> Option<V> {
        let old = self.get(key).cloned()?;
        self.len -= 1;
        self.changes.insert(key.clone(), None);
        Some(old)
    }

    /// All entries, in no particular order.
    fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.base
            .iter()
            .filter(|(key, _)| !self.changes.contains_key(*key))
            .chain(
                self.changes
                    .iter()
                    .filter_map(|(key, value)| value.as_ref().map(|value| (key, value))),
            )
    }
}

/// The entries of [`SpanMaps`] for a part of the components, in key order.
struct BulkPart {
    spans: Vec<(AxiomKey, Arc<[RelSpan]>)>,
    locations: Vec<(AxiomKey, (BlockId, usize))>,
    by_block: BTreeMap<BlockId, Vec<AxiomKey>>,
}

/// Where a component stands in a source text, for ordering ([`SourceText::order_key`]): comparing two keys of the
/// same text compares the places of their components.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextOrderKey {
    /// The id of the block of the first span.
    block: u64,
    /// The last start of a range of that span, relative to the block.
    offset: usize,
}

/// The spans and locations of the components, by key and by block.
#[derive(Clone, Debug, Default)]
struct SpanMaps {
    spans: Layered<AxiomKey, Arc<[RelSpan]>>,
    /// The keys with a span in each block.
    by_block: Layered<BlockId, Arc<[AxiomKey]>>,
    locations: Layered<AxiomKey, (BlockId, usize)>,
}

impl SpanMaps {
    /// The maps of the spans in `map` (block indices of `table`) of the components `keyed` (key and index into the
    /// components of `map`, sorted), built in one go: loading sets every key once. Parts of `keyed` are built on
    /// several threads for large documents.
    fn bulk(table: &BlockTable, map: &SpanMap, keyed: &[(AxiomKey, usize)]) -> SpanMaps {
        let parts = parallel::split_runs(keyed, |(key, _)| *key);
        let built: Vec<BulkPart> = if parts.len() > 1 {
            std::thread::scope(|scope| {
                let handles: Vec<_> = parts
                    .iter()
                    .map(|part| {
                        (
                            *part,
                            scope.spawn(move || SpanMaps::bulk_part(table, map, part)),
                        )
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|(part, handle)| {
                        handle
                            .join()
                            .unwrap_or_else(|_| SpanMaps::bulk_part(table, map, part))
                    })
                    .collect()
            })
        } else {
            vec![SpanMaps::bulk_part(table, map, keyed)]
        };
        // The parts are in key order and no key is in two of them: the keys of each block stay sorted and unique.
        let mut by_block: BTreeMap<BlockId, Vec<AxiomKey>> = BTreeMap::new();
        let mut rel_spans = Vec::with_capacity(keyed.len());
        let mut locations = Vec::with_capacity(keyed.len());
        for part in built {
            rel_spans.extend(part.spans);
            locations.extend(part.locations);
            for (block, keys) in part.by_block {
                by_block.entry(block).or_default().extend(keys);
            }
        }
        SpanMaps {
            spans: rel_spans.into_iter().collect(),
            by_block: by_block
                .into_iter()
                .map(|(block, keys)| (block, Arc::<[AxiomKey]>::from(keys)))
                .collect(),
            locations: locations.into_iter().collect(),
        }
    }

    /// The entries of the maps for a part of `keyed` (see [`SpanMaps::bulk`]).
    fn bulk_part(table: &BlockTable, map: &SpanMap, keyed: &[(AxiomKey, usize)]) -> BulkPart {
        let mut by_block: BTreeMap<BlockId, Vec<AxiomKey>> = BTreeMap::new();
        let mut rel_spans: Vec<(AxiomKey, Arc<[RelSpan]>)> = Vec::with_capacity(keyed.len());
        let mut locations: Vec<(AxiomKey, (BlockId, usize))> = Vec::with_capacity(keyed.len());
        for group in keyed.chunk_by(|a, b| a.0 == b.0) {
            let key = group[0].0;
            let mut found: Vec<&Span> = Vec::new();
            for &(_, i) in group {
                for span in map.spans(i) {
                    if group.len() == 1 || !found.contains(&span) {
                        found.push(span);
                    }
                }
            }
            if let Some(location) = group.iter().filter_map(|&(_, i)| map.location(i)).min()
                && let Some(id) = table.id(location.block)
            {
                locations.push((key, (id, location.item)));
            }
            found.sort_by_key(|s| (s.block, s.ranges.first().map(|r| r.start)));
            let rel: Vec<RelSpan> = found
                .iter()
                .filter_map(|span| {
                    let id = table.id(span.block)?;
                    let start = table.blocks()[span.block].range.start;
                    Some(RelSpan {
                        block: id,
                        ranges: span
                            .ranges
                            .iter()
                            .map(|r| r.start - start..r.end - start)
                            .collect(),
                        quality: span.quality,
                    })
                })
                .collect();
            if rel.is_empty() {
                continue;
            }
            for span in &rel {
                let keys = by_block.entry(span.block).or_default();
                if keys.last() != Some(&key) {
                    keys.push(key);
                }
            }
            rel_spans.push((key, rel.into()));
        }
        BulkPart {
            spans: rel_spans,
            locations,
            by_block,
        }
    }

    /// Sets the spans of `key` (block indices of `table`, absolute ranges) and its location; no spans removes
    /// it. Spans and locations outside the table are dropped.
    fn set(
        &mut self,
        table: &BlockTable,
        key: AxiomKey,
        spans: &[Span],
        location: Option<Location>,
    ) {
        self.remove(key);
        let rel: Vec<RelSpan> = spans
            .iter()
            .filter_map(|span| {
                let id = table.id(span.block)?;
                let start = table.blocks()[span.block].range.start;
                Some(RelSpan {
                    block: id,
                    ranges: span
                        .ranges
                        .iter()
                        .map(|r| r.start - start..r.end - start)
                        .collect(),
                    quality: span.quality,
                })
            })
            .collect();
        if rel.is_empty() {
            return;
        }
        let blocks: BTreeSet<BlockId> = rel.iter().map(|s| s.block).collect();
        for block in blocks {
            self.add_to_block(block, key);
        }
        self.spans.insert(key, rel.into());
        if let Some(location) = location
            && let Some(id) = table.id(location.block)
        {
            self.locations.insert(key, (id, location.item));
        }
    }

    /// Removes the spans and the location of `key`.
    fn remove(&mut self, key: AxiomKey) {
        self.locations.remove(&key);
        let Some(old) = self.spans.remove(&key) else {
            return;
        };
        let blocks: BTreeSet<BlockId> = old.iter().map(|s| s.block).collect();
        for block in blocks {
            self.remove_from_block(block, key);
        }
    }

    fn add_to_block(&mut self, block: BlockId, key: AxiomKey) {
        let keys = match self.by_block.get(&block) {
            Some(keys) if keys.contains(&key) => return,
            Some(keys) => {
                let mut keys = keys.to_vec();
                keys.push(key);
                keys
            }
            None => vec![key],
        };
        self.by_block.insert(block, keys.into());
    }

    fn remove_from_block(&mut self, block: BlockId, key: AxiomKey) {
        let Some(keys) = self.by_block.get(&block) else {
            return;
        };
        let rest: Vec<AxiomKey> = keys.iter().copied().filter(|k| *k != key).collect();
        if rest.is_empty() {
            self.by_block.remove(&block);
        } else {
            self.by_block.insert(block, rest.into());
        }
    }

    /// Removes from every key the spans in `blocks`, and the locations there; the keys are returned.
    fn drop_blocks(&mut self, blocks: &[BlockId]) -> BTreeSet<AxiomKey> {
        let mut keys = BTreeSet::new();
        for block in blocks {
            if let Some(held) = self.by_block.remove(block) {
                keys.extend(held.iter().copied());
            }
        }
        let gone: BTreeSet<BlockId> = blocks.iter().copied().collect();
        for &key in &keys {
            if let Some(spans) = self.spans.get(&key) {
                let rest: Vec<RelSpan> = spans
                    .iter()
                    .filter(|s| !gone.contains(&s.block))
                    .cloned()
                    .collect();
                if rest.is_empty() {
                    self.spans.remove(&key);
                } else {
                    self.spans.insert(key, rest.into());
                }
            }
            if self
                .locations
                .get(&key)
                .is_some_and(|(block, _)| gone.contains(block))
            {
                self.locations.remove(&key);
            }
        }
        keys
    }

    /// The spans of `key` with block indices and absolute ranges in `table`.
    fn resolve(&self, table: &BlockTable, key: AxiomKey) -> Vec<Span> {
        let Some(spans) = self.spans.get(&key) else {
            return Vec::new();
        };
        spans
            .iter()
            .filter_map(|span| {
                let index = table.index(span.block)?;
                let start = table.blocks()[index].range.start;
                Some(Span {
                    block: index,
                    ranges: span
                        .ranges
                        .iter()
                        .map(|r| r.start + start..r.end + start)
                        .collect(),
                    quality: span.quality,
                })
            })
            .collect()
    }

    /// The same maps for a table numbered afresh: `diff` tells where each kept block of `old` went.
    fn renumbered(&self, old: &BlockTable, new: &BlockTable, diff: &BlockDiff) -> SpanMaps {
        let id = |block: BlockId| {
            let index = diff.old_to_new[old.index(block)?]?;
            new.id(index)
        };
        let mut maps = SpanMaps::default();
        for (key, spans) in self.spans.iter() {
            let moved: Vec<RelSpan> = spans
                .iter()
                .filter_map(|s| {
                    Some(RelSpan {
                        block: id(s.block)?,
                        ..s.clone()
                    })
                })
                .collect();
            if moved.is_empty() {
                continue;
            }
            for block in moved.iter().map(|s| s.block).collect::<BTreeSet<_>>() {
                maps.add_to_block(block, *key);
            }
            maps.spans.insert(*key, moved.into());
            if let Some((block, item)) = self.locations.get(key)
                && let Some(block) = id(*block)
            {
                maps.locations.insert(*key, (block, *item));
            }
        }
        maps
    }
}

/// An RDF triple without an owning OWL component, with source ranges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResidualTriple {
    /// The RDF terms.
    pub triple: model::rdf::Triple,
    /// The predicate token or XML property name.
    pub predicate: Range<usize>,
    /// The object token or XML property element.
    pub object: Range<usize>,
    /// The owning top-level statement.
    pub statement: Range<usize>,
}

/// The residual triples of each block version, by its serial and the signature of the document context.
type ResidualCache = Arc<std::sync::Mutex<BTreeMap<(BlockSerial, u64), Vec<ResidualTriple>>>>;

/// The signature of what the residual triples of a block depend on besides its text: the prefix bindings of the
/// document, in whatever order (of a name declared again, the last), and its ontology IRI.
pub(crate) fn residual_context<'a>(
    prefixes: impl IntoIterator<Item = (&'a str, &'a str)>,
    ontology: Option<&model::Iri>,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let bindings: BTreeMap<&str, &str> = prefixes.into_iter().collect();
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for (name, namespace) in bindings {
        name.hash(&mut hash);
        namespace.hash(&mut hash);
    }
    ontology.hash(&mut hash);
    hash.finish()
}

/// Whether `block` is a statement or node element, which have residual triples.
fn is_statement(block: &Block) -> bool {
    matches!(
        block.kind,
        crate::BlockKind::Statement | crate::BlockKind::Element
    )
}

/// Whether `block` overlaps one of the `broken` regions, whose triples do not count.
fn in_broken(broken: &[Broken], block: &Block) -> bool {
    broken
        .iter()
        .any(|r| r.range.start < block.range.end && block.range.start < r.range.end)
}

/// The triples of `index` that `owned` does not claim (by their position in it), by block, with ranges relative to
/// the start of their block in `blocks`.
pub(crate) fn residual_by_block(
    index: &RdfIndex,
    blocks: &[Block],
    owned: &dyn Fn(usize) -> bool,
) -> BTreeMap<usize, Vec<ResidualTriple>> {
    let mut by_block: BTreeMap<usize, Vec<ResidualTriple>> = BTreeMap::new();
    for (n, t) in index.located.iter().enumerate() {
        if owned(n) {
            continue;
        }
        let start = blocks[t.block].range.start;
        by_block.entry(t.block).or_default().push(ResidualTriple {
            triple: t.triple.clone(),
            statement: 0..blocks[t.block].range.len(),
            predicate: t.predicate.start.saturating_sub(start)
                ..t.predicate.end.saturating_sub(start),
            object: t.object.start.saturating_sub(start)..t.object.end.saturating_sub(start),
        });
    }
    by_block
}

/// The source text of one document: its syntax tree, blocks, and the spans of its components by key.
///
/// It is immutable and shared (`Arc`); a change of the text makes a new one, which shares the spans of the
/// unchanged blocks with it. The writer writes every change of the model into the text in the same transaction
/// ([`crate::write_document`]), and reads input into the model ([`crate::input_document`]), so the spans refer to
/// the components of the same revision. Components whose text is in a broken region are stale: they stay in the
/// model without spans.
#[derive(Clone, Debug)]
pub struct SourceText {
    residual: ResidualCache,
    tree: SyntaxTree,
    table: BlockTable,
    fingerprint: Fingerprint,
    maps: SpanMaps,
    /// Turtle: the facts of the blocks (empty for the other languages).
    facts: TurtleFacts,
    /// RDF/XML: the facts of the blocks (empty for the other languages).
    xml_facts: XmlFacts,
    broken: Vec<Broken>,
    stale: BTreeMap<AxiomKey, Stale>,
    rejected: Vec<Range<usize>>,
    /// Turtle, RDF/XML: the blocks that do not evaluate (see `triples::Evaluated::problems`); kept, so that an
    /// input evaluates only the blocks it changed.
    problems: Vec<Range<usize>>,
    /// The statements written again, found when first asked for.
    duplicates: std::sync::OnceLock<Vec<crate::DuplicateStatement>>,
}

impl SourceText {
    /// The statements written again: Turtle statements and RDF/XML node elements with the same text as an earlier
    /// one that resolves its names with the same prefixes and base, outside broken regions, in text order.
    pub fn duplicate_statements(&self) -> &[crate::DuplicateStatement] {
        self.duplicates.get_or_init(|| {
            let broken: Vec<Range<usize>> = self.broken.iter().map(|b| b.range.clone()).collect();
            crate::duplicates::duplicate_statements(
                self.tree.text(),
                self.blocks(),
                |index| self.table.hash(index).unwrap_or_default(),
                &broken,
                |wanted| match self.tree.language() {
                    SyntaxLanguage::Turtle => crate::turtle::statement_bindings(&self.tree, wanted),
                    // A node element directly below the root: the namespaces and base of the root, and its own in
                    // its text.
                    SyntaxLanguage::RdfXml => vec![Some(Vec::new()); wanted.len()],
                    // Without statements or node elements there is nothing to compare.
                    _ => vec![None; wanted.len()],
                },
            )
        })
    }

    /// Whether the text writes the blank node label `label` (`_:x`, `rdf:nodeID="x"`), as an anonymous individual or
    /// as structure; a node without label in the text has none.
    pub fn writes_blank_label(&self, label: &str) -> bool {
        match self.tree.language() {
            SyntaxLanguage::RdfXml => self.tree.xml().is_some_and(|xml| {
                xml.blocks()
                    .iter()
                    .any(|b| b.node_ids().iter().any(|id| **id == *label))
            }),
            _ => self
                .facts()
                .label_blocks(&format!("_:{label}"))
                .next()
                .is_some(),
        }
    }

    /// RDF triples not represented by any OWL component. Results are shared by unchanged
    /// blocks across source revisions; ranges are resolved against the current block positions.
    pub fn residual_triples(&self, document: &model::Document) -> Vec<ResidualTriple> {
        self.residual_with(&self.residual, document)
    }

    /// Like [`SourceText::residual_triples`], read afresh from the text, without what the mapping or an earlier
    /// call found; for tests.
    #[doc(hidden)]
    pub fn residual_triples_afresh(&self, document: &model::Document) -> Vec<ResidualTriple> {
        self.residual_with(&ResidualCache::default(), document)
    }

    /// Whether the residual triples of every statement are known for the context of `document`, so that
    /// [`SourceText::residual_triples`] reads nothing; for tests.
    #[doc(hidden)]
    pub fn residual_known(&self, document: &model::Document) -> bool {
        let ontology = document
            .store()
            .ontology_ids()
            .find_map(|(_, id)| id.iri.clone());
        let context = residual_context(document.prefixes().iter(), ontology.as_ref());
        let cache = self
            .residual
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.blocks().iter().enumerate().all(|(i, block)| {
            !is_statement(block)
                || self
                    .table
                    .serial(i)
                    .is_some_and(|serial| cache.contains_key(&(serial, context)))
        })
    }

    /// The residual triples of `document`, with the triples of the blocks `cache` knows taken from it.
    fn residual_with(
        &self,
        cache: &ResidualCache,
        document: &model::Document,
    ) -> Vec<ResidualTriple> {
        if !matches!(
            self.tree.language(),
            crate::SyntaxLanguage::Turtle | crate::SyntaxLanguage::RdfXml
        ) {
            return Vec::new();
        }
        let ontology = document
            .store()
            .ontology_ids()
            .find_map(|(_, id)| id.iri.clone());
        let context = residual_context(document.prefixes().iter(), ontology.as_ref());
        let mut cache = cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Old snapshots may refill evicted entries, but a long edit session must not retain
        // every previous version of a changed block.
        if cache.len() > self.blocks().len().saturating_mul(2) + 128 {
            let live: BTreeSet<_> = (0..self.blocks().len())
                .filter_map(|i| self.table.serial(i))
                .collect();
            cache.retain(|(id, signature), _| live.contains(id) && *signature == context);
        }
        let wanted: Vec<usize> = self
            .blocks()
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let serial = self.table.serial(i)?;
                (is_statement(b) && !cache.contains_key(&(serial, context))).then_some(i)
            })
            .collect();
        if !wanted.is_empty() {
            let excluded: Vec<usize> = self
                .blocks()
                .iter()
                .enumerate()
                .filter(|(_, b)| in_broken(&self.broken, b))
                .map(|(i, _)| i)
                .collect();
            // With the statements that decide the labels of their blank nodes without label, which the
            // components carry.
            let evaluated: Vec<usize> = match self.tree.language() {
                SyntaxLanguage::RdfXml => {
                    self.xml_facts
                        .connected(&self.tree, &self.table, &[], &wanted)
                }
                _ => {
                    let mut set: BTreeSet<usize> = wanted.iter().copied().collect();
                    connected_blocks(&self.tree, &self.table, &self.facts, &[], &mut set, |_| {
                        true
                    });
                    set.into_iter().collect()
                }
            };
            // The anonymous individuals of the document as the mapping names them, so that their triples belong to
            // the components that state them; looked for only if a blank node was read.
            let index = RdfIndex::of_blocks(&self.tree, self.blocks(), &excluded, &evaluated);
            let blank = |term: &model::rdf::Term| matches!(term, model::rdf::Term::Blank(_));
            let index = if index
                .located
                .iter()
                .any(|t| blank(&t.triple.subject) || blank(&t.triple.object))
            {
                let individuals: std::collections::HashSet<Arc<str>> = document
                    .store()
                    .iter()
                    .flat_map(|(_, comp)| model::rdf::anonymous_names(comp))
                    .map(|name| Arc::from(model::rdf::anonymous_label(&name)))
                    .collect();
                index.name_individuals(&|label| individuals.contains(label))
            } else {
                index
            };
            let mut owned = std::collections::HashSet::new();
            let keys: BTreeSet<_> = wanted
                .iter()
                .filter_map(|i| self.table.id(*i))
                .filter_map(|id| self.maps.by_block.get(&id))
                .flat_map(|keys| keys.iter().copied())
                .collect();
            for key in keys {
                if let Some(comp) = document.store().get_shared(key) {
                    owned.extend(index.find(comp, ontology.as_ref()).triples);
                }
            }
            let mut by_block = residual_by_block(&index, self.blocks(), &|n| owned.contains(&n));
            for i in wanted {
                if let Some(serial) = self.table.serial(i) {
                    cache.insert((serial, context), by_block.remove(&i).unwrap_or_default());
                }
            }
        }
        let mut out = Vec::new();
        for (i, block) in self.blocks().iter().enumerate() {
            if let Some(serial) = self.table.serial(i)
                && let Some(triples) = cache.get(&(serial, context))
            {
                out.extend(triples.iter().cloned().map(|mut t| {
                    t.statement = block.range.clone();
                    t.predicate =
                        t.predicate.start + block.range.start..t.predicate.end + block.range.start;
                    t.object = t.object.start + block.range.start..t.object.end + block.range.start;
                    t
                }));
            }
        }
        out
    }
    /// The syntax tree, with the text.
    pub fn tree(&self) -> &SyntaxTree {
        &self.tree
    }

    /// The text.
    pub fn text(&self) -> &Text {
        self.tree.text()
    }

    /// The blocks, in text order.
    pub fn blocks(&self) -> &[Block] {
        self.table.blocks()
    }

    /// The id of block `index`.
    pub(crate) fn block_id(&self, index: usize) -> Option<BlockId> {
        self.table.id(index)
    }

    /// The fingerprint of the text, to recognize it again (the dirty flag compares it with the text as last read or
    /// written).
    pub fn fingerprint(&self) -> Fingerprint {
        self.fingerprint
    }

    /// The spans of the component `key`, ordered by block; empty if it has none.
    pub fn spans(&self, key: AxiomKey) -> Vec<Span> {
        self.maps.resolve(&self.table, key)
    }

    /// Whether the component `key` has spans.
    pub fn has_spans(&self, key: AxiomKey) -> bool {
        self.maps.spans.contains_key(&key)
    }

    /// Where the component `key` stands: the block of its first span and the last start of a range in it, as
    /// [`spans`](Self::spans) gives them, without building them.
    pub fn position(&self, key: AxiomKey) -> Option<(usize, usize)> {
        self.maps.spans.get(&key)?.iter().find_map(|span| {
            let index = self.table.index(span.block)?;
            let start = self.table.blocks()[index].range.start;
            let last = span
                .ranges
                .iter()
                .map(|r| r.start + start)
                .max()
                .unwrap_or(0);
            Some((index, last))
        })
    }

    /// Where the component `key` stands, as a key that orders like [`position`](Self::position) and stays valid in
    /// a later version of the text as long as the block of the component is unchanged (block ids grow with the place
    /// in the text, spans lie relative to their block). The ontology view keeps the general class axioms in this order
    /// and updates only those of [`changed_keys`](Self::changed_keys).
    pub fn order_key(&self, key: AxiomKey) -> Option<TextOrderKey> {
        self.maps.spans.get(&key)?.iter().find_map(|span| {
            self.table.index(span.block)?;
            Some(TextOrderKey {
                block: span.block.value(),
                offset: span.ranges.iter().map(|r| r.start).max().unwrap_or(0),
            })
        })
    }

    /// The components whose [`order_key`](Self::order_key) may differ from the one in `old`, an earlier version of
    /// this text: those with a span in a block of only one of the two versions (changed, new, gone or renumbered
    /// blocks, and those whose components were mapped anew). For another text that is every component.
    pub fn changed_keys(&self, old: &SourceText) -> BTreeSet<AxiomKey> {
        // A block keeps its order key while it keeps both its id and its version: an id may come again for an
        // edited block.
        let versions = |text: &SourceText| -> HashSet<(BlockId, BlockSerial)> {
            (0..text.blocks().len())
                .filter_map(|i| Some((text.table.id(i)?, text.table.serial(i)?)))
                .collect()
        };
        let (before, after) = (versions(old), versions(self));
        let mut keys = BTreeSet::new();
        for (text, others) in [(old, &after), (self, &before)] {
            for i in 0..text.blocks().len() {
                let (Some(id), Some(serial)) = (text.table.id(i), text.table.serial(i)) else {
                    continue;
                };
                if !others.contains(&(id, serial))
                    && let Some(held) = text.maps.by_block.get(&id)
                {
                    keys.extend(held.iter().copied());
                }
            }
        }
        keys
    }

    /// The location of `key`, for matching by source location in the diff.
    pub fn location(&self, key: AxiomKey) -> Option<Location> {
        let (block, item) = self.maps.locations.get(&key)?;
        Some(Location {
            block: self.table.index(*block)?,
            item: *item,
        })
    }

    /// The keys with spans in text order of their first span: the order in which views show the components of
    /// the document (the store's keys follow the loader, not the file).
    pub fn keys_in_order(&self) -> Vec<AxiomKey> {
        let mut keys: Vec<(BlockId, usize, AxiomKey)> = self
            .maps
            .spans
            .iter()
            .filter_map(|(key, spans)| {
                let first = spans.first()?;
                Some((
                    first.block,
                    first.ranges.first().map_or(0, |r| r.start),
                    *key,
                ))
            })
            .collect();
        keys.sort_unstable();
        keys.into_iter().map(|(_, _, key)| key).collect()
    }

    /// The number of keys with spans.
    pub fn mapped(&self) -> usize {
        self.maps.spans.len()
    }

    /// The regions of the text that do not read, in text order.
    pub fn broken(&self) -> &[Broken] {
        &self.broken
    }

    /// The id of the block overlapping `range`: it stays while the block moves, and a fresh reading of the same
    /// text gives the same ids, so it can name a finding across reloads. It may come again for another block after
    /// edits; what must tell block versions apart keys on their serial.
    pub fn stable_block_id(&self, range: Range<usize>) -> Option<u64> {
        self.blocks()
            .iter()
            .enumerate()
            .find(|(_, block)| range.start < block.range.end && block.range.start < range.end)
            .and_then(|(index, _)| self.table.id(index))
            .map(BlockId::value)
    }

    /// The statements Horned-OWL rejects in the context of the text although they parse (Turtle); each is a
    /// broken region.
    pub fn rejected(&self) -> &[Range<usize>] {
        &self.rejected
    }

    /// The broken region the stale component `key` is in, if it is stale: the model keeps its last valid value
    /// while the text has an error there.
    pub fn stale(&self, key: AxiomKey) -> Option<&Broken> {
        self.stale
            .get(&key)
            .and_then(|stale| self.broken.get(stale.region))
    }

    /// The stale components.
    pub fn stale_keys(&self) -> impl Iterator<Item = AxiomKey> + '_ {
        self.stale.keys().copied()
    }

    /// The stale components with their regions, to restore this state later.
    pub fn stale_marks(&self) -> StaleMarks {
        StaleMarks(
            self.stale
                .iter()
                .filter_map(|(key, stale)| {
                    let region = self.broken.get(stale.region)?;
                    Some((*key, (region.range.clone(), stale.item)))
                })
                .collect(),
        )
    }

    /// Manchester and Functional: the components of the blocks outside the broken regions, each block read on its
    /// own in the context of the text, as input reads them. Empty for Turtle and RDF/XML, which are read as a whole.
    pub fn read_blocks(&self) -> Vec<Arc<Comp>> {
        if !matches!(
            self.tree.language(),
            SyntaxLanguage::Manchester | SyntaxLanguage::Functional
        ) {
            return Vec::new();
        }
        let blocks = self.blocks();
        let reader = crate::block_read::Reader::new(&self.tree, blocks);
        (0..blocks.len())
            .filter(|&i| crate::input::overlapping(&self.broken, &blocks[i].range).is_none())
            .flat_map(|i| reader.try_block(i).unwrap_or_default())
            .collect()
    }

    /// The text with every broken region blanked out: what Horned-OWL reads (line breaks stay, so positions do
    /// too).
    pub fn readable_text(&self) -> String {
        crate::input::readable_text(self.text(), &self.broken)
    }

    /// The source text after `edits` (sorted, disjoint), which made `tree`: the spans of the blocks that stay are
    /// kept; [`NextSource`] sets those of the others.
    pub(crate) fn next(&self, tree: &SyntaxTree, edits: &[EditShape]) -> NextSource<'_> {
        let errors = changed_errors(&self.tree, tree, edits);
        let (table, diff) = self.table.next(tree.blocks(), edits, &errors, tree.text());
        self.next_with(table, diff)
    }

    /// The blocks of the text and their ids.
    pub(crate) fn block_table(&self) -> &BlockTable {
        &self.table
    }

    /// Like [`SourceText::next`], with the new table made already (by [`BlockTable::next`] on
    /// [`SourceText::block_table`]).
    pub(crate) fn next_with(&self, table: BlockTable, diff: BlockDiff) -> NextSource<'_> {
        let touched = self.keys_in_blocks(diff.changed_old());
        let facts = if self.facts.is_empty() {
            TurtleFacts::default()
        } else {
            let mut facts = self.facts.clone();
            for id in diff.changed_old().filter_map(|i| self.table.id(i)) {
                facts.remove(id);
            }
            if diff.renumbered {
                facts.renumbered(|id| {
                    let index = diff.old_to_new[self.table.index(id)?]?;
                    table.id(index)
                })
            } else {
                facts
            }
        };
        let maps = if diff.renumbered {
            self.maps.renumbered(&self.table, &table, &diff)
        } else {
            let mut maps = self.maps.clone();
            let gone: Vec<BlockId> = diff
                .changed_old()
                .filter_map(|i| self.table.id(i))
                .collect();
            maps.drop_blocks(&gone);
            maps
        };
        NextSource {
            old: self,
            table,
            diff,
            maps,
            facts,
            touched,
            remapped: BTreeSet::new(),
        }
    }

    /// The keys with spans in the blocks `blocks` (indices).
    pub(crate) fn keys_in_blocks(
        &self,
        blocks: impl IntoIterator<Item = usize>,
    ) -> BTreeSet<AxiomKey> {
        blocks
            .into_iter()
            .filter_map(|i| self.table.id(i))
            .filter_map(|id| self.maps.by_block.get(&id))
            .flat_map(|keys| keys.iter().copied())
            .collect()
    }

    /// Turtle: the facts of the blocks.
    pub(crate) fn facts(&self) -> &TurtleFacts {
        &self.facts
    }

    /// RDF/XML: the facts of the blocks.
    pub(crate) fn xml_facts(&self) -> &XmlFacts {
        &self.xml_facts
    }

    /// Turtle and RDF/XML: whether the facts of the blocks, kept up to date edit by edit, are those a fresh
    /// evaluation of the text gives; the error names the first block that
    /// differs. For the tests.
    #[doc(hidden)]
    pub fn check_facts(&self) -> Result<(), String> {
        if self.tree.language() == SyntaxLanguage::RdfXml {
            return self.check_xml_facts();
        }
        if self.tree.language() != SyntaxLanguage::Turtle {
            return Ok(());
        }
        let blocks = self.blocks();
        let excluded: Vec<usize> = (0..blocks.len())
            .filter(|&i| self.rejected.contains(&blocks[i].range))
            .collect();
        let index = RdfIndex::excluding(&self.tree, &excluded);
        let all: Vec<usize> = (0..blocks.len()).collect();
        let mut fresh = TurtleFacts::default();
        for (block, facts) in block_facts(&self.tree, blocks, &index, &all) {
            let Some(id) = self.table.id(block) else {
                continue;
            };
            if self.facts.get(id) != Some(&facts) {
                return Err(format!(
                    "block {block} at {:?}: kept {:?}, fresh {facts:?}",
                    blocks[block].range,
                    self.facts.get(id)
                ));
            }
            fresh.set(id, facts);
        }
        if self.facts.len() != fresh.len() {
            return Err(format!(
                "{} blocks with facts, {} fresh",
                self.facts.len(),
                fresh.len()
            ));
        }
        // Both styles with the same line end: it comes from the file, not the text.
        let eol = "\n";
        if self.facts.style(eol) != fresh.style(eol) {
            return Err(format!(
                "style: kept {:?}, fresh {:?}",
                self.facts.style(eol),
                fresh.style(eol)
            ));
        }
        Ok(())
    }

    fn check_xml_facts(&self) -> Result<(), String> {
        let blocks = self.blocks();
        let all: Vec<usize> = (0..blocks.len()).collect();
        let fresh = XmlFacts::new(&self.table, xml_block_facts(&self.tree, &all));
        if let Some(((block, (_, kept)), (_, fresh))) = self
            .xml_facts
            .iter()
            .enumerate()
            .zip(fresh.iter())
            .find(|((_, kept), fresh)| kept != fresh)
        {
            return Err(format!(
                "block {block} at {:?}: kept {kept:?}, fresh {fresh:?}",
                blocks.get(block).map(|b| b.range.clone())
            ));
        }
        if self.xml_facts.len() != fresh.len() || fresh.len() != blocks.len() {
            return Err(format!(
                "{} blocks with facts, {} fresh, {} blocks",
                self.xml_facts.len(),
                fresh.len(),
                blocks.len()
            ));
        }
        Ok(())
    }

    /// Turtle: the blocks that do not evaluate.
    pub(crate) fn problems(&self) -> &[Range<usize>] {
        &self.problems
    }

    /// All stale components with their region.
    pub(crate) fn stale_map(&self) -> &BTreeMap<AxiomKey, Stale> {
        &self.stale
    }
}

/// The source text being built after an edit: the blocks are known, the spans of the unchanged blocks are kept,
/// and the components of the changed blocks ([`NextSource::touched`]) wait to be mapped anew.
pub(crate) struct NextSource<'a> {
    old: &'a SourceText,
    table: BlockTable,
    diff: BlockDiff,
    maps: SpanMaps,
    facts: TurtleFacts,
    touched: BTreeSet<AxiomKey>,
    /// The blocks whose components were mapped anew. What a block states may depend on others (a declaration, the
    /// other triples of a blank node), so they are new versions, whether their text changed or not.
    remapped: BTreeSet<BlockId>,
}

impl NextSource<'_> {
    /// The blocks of the new text (a cheap clone of the table, so that they can be read while spans are set).
    pub(crate) fn table(&self) -> BlockTable {
        self.table.clone()
    }

    /// Which blocks changed.
    pub(crate) fn diff(&self) -> &BlockDiff {
        &self.diff
    }

    /// The components that had spans in the changed blocks: their spans there are gone.
    pub(crate) fn touched(&self) -> &BTreeSet<AxiomKey> {
        &self.touched
    }

    /// Drops the spans in the new blocks `blocks`, which stayed but are read again; their components count as
    /// touched.
    pub(crate) fn drop_new_blocks(&mut self, blocks: impl IntoIterator<Item = usize>) {
        let ids: Vec<BlockId> = blocks
            .into_iter()
            .filter_map(|i| self.table.id(i))
            .collect();
        if ids.is_empty() {
            return;
        }
        let keys = self.maps.drop_blocks(&ids);
        self.touched.extend(keys);
        self.remapped.extend(ids);
    }

    /// The spans of `key` so far, in the blocks of the new text.
    pub(crate) fn spans(&self, key: AxiomKey) -> Vec<Span> {
        self.maps.resolve(&self.table, key)
    }

    /// Whether `key` has spans so far.
    pub(crate) fn has_spans(&self, key: AxiomKey) -> bool {
        self.maps.spans.contains_key(&key)
    }

    /// Whether all old spans of `key` were exact.
    pub(crate) fn was_exact(&self, key: AxiomKey) -> bool {
        self.old
            .maps
            .spans
            .get(&key)
            .is_some_and(|spans| spans.iter().all(|s| s.quality == SpanQuality::Exact))
    }

    /// The location of `key` so far, in the blocks of the new text.
    pub(crate) fn location(&self, key: AxiomKey) -> Option<Location> {
        let (block, item) = self.maps.locations.get(&key)?;
        Some(Location {
            block: self.table.index(*block)?,
            item: *item,
        })
    }

    /// Sets the spans (block indices of the new text) and the location of `key`, replacing what it had.
    pub(crate) fn set(&mut self, key: AxiomKey, mut spans: Vec<Span>, location: Option<Location>) {
        spans.sort_by_key(|s| (s.block, s.ranges.first().map(|r| r.start)));
        spans.dedup();
        self.remap(key);
        self.maps.set(&self.table, key, &spans, location);
        self.remap(key);
    }

    /// Sets the location of `key` alone.
    pub(crate) fn set_location(&mut self, key: AxiomKey, location: Option<Location>) {
        match location.and_then(|l| Some((self.table.id(l.block)?, l.item))) {
            Some(at) => {
                self.maps.locations.insert(key, at);
            }
            None => {
                self.maps.locations.remove(&key);
            }
        }
    }

    /// Removes the spans and the location of `key`.
    pub(crate) fn remove(&mut self, key: AxiomKey) {
        self.remap(key);
        self.maps.remove(key);
    }

    /// Counts the blocks `key` has spans in as mapped anew.
    fn remap(&mut self, key: AxiomKey) {
        if let Some(spans) = self.maps.spans.get(&key) {
            self.remapped.extend(spans.iter().map(|span| span.block));
        }
    }

    /// Turtle: the facts so far; those of the changed blocks are missing.
    pub(crate) fn facts(&self) -> &TurtleFacts {
        &self.facts
    }

    /// Turtle: sets the facts of the blocks `which` of `tree` (the new text), whose statements `index` evaluated,
    /// and what the text before the statements after the changed blocks and the `edited` regions (of the new text)
    /// shows. With `all`, every block's facts are made anew (the prefixes changed, so every subject may read
    /// differently).
    pub(crate) fn update_facts(
        &mut self,
        tree: &SyntaxTree,
        index: &RdfIndex,
        which: &[usize],
        all: bool,
        edited: &[Range<usize>],
    ) {
        let blocks = self.table.blocks();
        if all {
            self.facts = TurtleFacts::default();
        }
        for (block, facts) in block_facts(tree, blocks, index, which) {
            if let Some(id) = self.table.id(block) {
                self.facts.set(id, facts);
            }
        }
        if all {
            return;
        }
        // The text before a statement changes when a block between it and the counted statement before it changed
        // or went, or an edit changed the text between the blocks: the first counted statement after each change
        // takes its gap and banner anew.
        let mut pending = false;
        let mut last_old: Option<usize> = None;
        for (i, old) in self.diff.new_to_old.iter().enumerate() {
            let lead = i.checked_sub(1).map_or(0, |p| blocks[p].range.end)..blocks[i].range.start;
            if edited
                .iter()
                .any(|r| r.start <= lead.end && lead.start <= r.end)
            {
                pending = true;
            }
            match old {
                None => pending = true,
                Some(old) => {
                    // Old blocks between this one and the kept one before it went.
                    if *old != last_old.map_or(0, |last| last + 1) {
                        pending = true;
                    }
                    last_old = Some(*old);
                    let Some(id) = self.table.id(i) else {
                        continue;
                    };
                    if pending && self.facts.get(id).is_some_and(|f| f.style.counted) {
                        self.facts.refresh_lead(id, tree, blocks, i);
                        pending = false;
                    }
                }
            }
        }
    }

    /// The source text with `tree` and `regions`.
    pub(crate) fn finish(mut self, tree: SyntaxTree, regions: Regions) -> SourceText {
        self.table.renew(std::mem::take(&mut self.remapped));
        let fingerprint = self.table.fingerprint(tree.text().len());
        let xml_facts = if tree.language() == SyntaxLanguage::RdfXml {
            self.old
                .xml_facts
                .kept(&self.old.table, &self.table, &self.diff)
                .updated(self.old.tree(), &tree, &self.table, &self.diff)
        } else {
            XmlFacts::default()
        };
        SourceText {
            residual: Arc::clone(&self.old.residual),
            tree,
            fingerprint,
            table: self.table,
            maps: self.maps,
            facts: self.facts,
            xml_facts,
            broken: regions.broken,
            stale: regions.stale,
            rejected: regions.rejected,
            problems: regions.problems,
            duplicates: std::sync::OnceLock::new(),
        }
    }
}

/// The source texts of all documents that have one, at one revision.
///
/// Published by the writer together with the model snapshot of the same revision. Cloning is cheap.
#[derive(Clone, Debug, Default)]
pub struct Sources {
    revision: Revision,
    docs: OrdMap<DocId, Arc<SourceText>>,
}

impl Sources {
    /// No source texts, at revision 0.
    pub fn new() -> Sources {
        Sources::default()
    }

    /// The revision.
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// The source text of `doc`, if it has one.
    pub fn get(&self, doc: DocId) -> Option<&Arc<SourceText>> {
        self.docs.get(&doc)
    }

    /// All source texts in `DocId` order.
    pub fn iter(&self) -> impl Iterator<Item = (DocId, &Arc<SourceText>)> {
        self.docs.iter().map(|(doc, source)| (*doc, source))
    }

    /// Sets the source text of `doc`.
    pub fn insert(&mut self, doc: DocId, source: Arc<SourceText>) {
        self.docs.insert(doc, source);
    }

    /// Removes the source text of `doc`.
    pub fn remove(&mut self, doc: DocId) -> Option<Arc<SourceText>> {
        self.docs.remove(&doc)
    }

    /// The same source texts at `revision`.
    pub fn at(&self, revision: Revision) -> Sources {
        Sources {
            revision,
            docs: self.docs.clone(),
        }
    }
}
