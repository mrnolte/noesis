//! Texts in segments: the text is cut at block boundaries into segments, each with a tree-sitter tree of its own,
//! so that an edit reparses its segment and not the document. tree-sitter's incremental parse is linear in the
//! number of top-level nodes (the repetition at the root is never reused), which a document of 10 MB cannot afford
//! per keystroke. What depends on the language is in [`SegmentSyntax`]: where a cut may be and how a segment parses.
//!
//! The segments are a function of the text, found from the left: a segment ends at the first cut candidate at least
//! [`MIN`] bytes after its start where it ends cleanly (no syntax error reaches into its last top-level node); a
//! candidate is a line start in column 0 that may start a block of the language and whose line hashes to a multiple
//! of [`EVERY`], or any such line from [`MAX_PER_MIN`] times [`MIN`] bytes after the segment start on. Each tree is
//! parsed over the whole text with the segment as its included range, so that its nodes
//! have positions in the text. For valid text the blocks and trees are those of a parse in one piece.
//!
//! A segment keeps its range, blocks and errors; its tree lives in the tree cache of the document, which keeps the
//! trees last used up to a budget and drops the others. A dropped tree is parsed again when it is asked for: a
//! segment and its tree depend on the text alone (a segment with an error is never parsed incrementally, whose
//! error recovery depends on the old tree), so the tree parsed again is the one the blocks and errors came from.

use std::cell::Cell;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use tree_sitter::{InputEdit, Node, Parser, Point, Tree};

use crate::SyntaxLanguage;
use crate::blocks::{Block, BlockKind, manchester_blocks, turtle_blocks};
use crate::shift::Delta;
use crate::text::Text;
use crate::tree::{ParseError, Position, SyntaxError};
#[cfg(test)]
use crate::xml::PlacedPart;
use crate::xml::{XmlHead, XmlPart};

/// The least size of a segment in bytes.
pub(crate) const MIN: usize = 32 * 1024;
/// One in this many candidate lines is a cut.
pub(crate) const EVERY: u64 = 4;
/// From this many times [`MIN`] bytes after its start on, a segment ends at the first line that may start a block,
/// whatever the line hashes to: in a run of lines alike (`<owl:Axiom>`), none may hash to a cut.
pub(crate) const MAX_PER_MIN: usize = 4;

thread_local! {
    static SEGMENTING: Cell<(usize, u64)> = const { Cell::new((MIN, EVERY)) };
    static TREE_BUDGET: Cell<usize> = const { Cell::new(CACHE_BUDGET) };
}

#[cfg(test)]
thread_local! {
    /// How many segments were read on this thread, for the tests.
    static READINGS: Cell<usize> = const { Cell::new(0) };
    /// How many bytes of segments were read on this thread, for the tests.
    static READ_BYTES: Cell<usize> = const { Cell::new(0) };
}

/// Sets the least segment size and how many candidate lines go to a cut, for the tests on this thread: small
/// segments let the tests run across segment boundaries.
#[doc(hidden)]
pub fn set_segmenting(min: usize, every: u64) {
    SEGMENTING.with(|s| s.set((min, every.max(1))));
}

/// Sets the estimated size of the trees the tree cache of a text parsed on this thread keeps, for the tests: with
/// none, every tree but the one in use is dropped and parsed again when asked for. Returns the size set before.
#[doc(hidden)]
pub fn set_tree_budget(bytes: usize) -> usize {
    TREE_BUDGET.with(|b| b.replace(bytes))
}

/// The least segment size and how many candidate lines go to a cut for a text of `syntax` on this thread.
fn segmenting(syntax: SegmentSyntax) -> (usize, u64) {
    let (min, every) = SEGMENTING.with(Cell::get);
    (syntax.least_size(min), every)
}

/// A tree cache for `text` in `syntax` with the budget of this thread; for RDF/XML with the head of `text`.
fn new_cache(syntax: SegmentSyntax, text: &Text) -> Arc<TreeCache> {
    TreeCache::new(syntax, text, TREE_BUDGET.with(Cell::get))
}

/// What depends on the language of a text in segments: where a cut may be, how a segment parses and which of its
/// nodes are blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SegmentSyntax {
    /// Turtle: a segment is a run of directives and statements, parsed alone.
    Turtle,
    /// Functional: a segment is a run of axioms (the first also the prefix declarations and the header), parsed in
    /// a wrapper that is not in the text: `Ontology(` right before a segment that does not start the text, `)`
    /// right after one that does not end it. A segment's tree thus depends on its own text only; its blocks are
    /// found lexically ([`crate::functional::blocks`]), not from the trees.
    Functional,
    /// Manchester: a segment is a run of frames and misc axioms (the first also the prefix declarations and the
    /// header), one that does not start the text parsed after `Ontology: ` right before it, which is not in the
    /// text.
    Manchester,
    /// RDF/XML: a segment is a run of node elements (the first also the prolog and the root start tag), read with
    /// the head of the text ([`XmlHead`]); it has no tree-sitter tree but the part of the XML index it holds.
    RdfXml,
}

/// The wrapper of a Functional segment.
const FUNCTIONAL_OPEN: &str = "Ontology(";
const FUNCTIONAL_CLOSE: &str = ")";
/// The opening of a Manchester segment.
const MANCHESTER_OPEN: &str = "Ontology: ";

impl SegmentSyntax {
    /// The language of the trees.
    pub(crate) fn language(self) -> SyntaxLanguage {
        match self {
            SegmentSyntax::Turtle => SyntaxLanguage::Turtle,
            SegmentSyntax::Functional => SyntaxLanguage::Functional,
            SegmentSyntax::Manchester => SyntaxLanguage::Manchester,
            SegmentSyntax::RdfXml => SyntaxLanguage::RdfXml,
        }
    }

    /// Whether its segments have tree-sitter trees; else the segment holds what it read ([`Segment::xml`]).
    pub(crate) fn has_trees(self) -> bool {
        self != SegmentSyntax::RdfXml
    }

    /// The segment syntax of `language`.
    pub(crate) fn of(language: SyntaxLanguage) -> SegmentSyntax {
        match language {
            SyntaxLanguage::Turtle => SegmentSyntax::Turtle,
            SyntaxLanguage::Functional => SegmentSyntax::Functional,
            SyntaxLanguage::Manchester => SegmentSyntax::Manchester,
            SyntaxLanguage::RdfXml => SegmentSyntax::RdfXml,
        }
    }

    /// Whether the line with the head `line` ([`LINE_HEAD`] bytes at most) may start a block: a cut candidate is
    /// only such a line. Functional: an axiom keyword and `(`; Manchester: the keyword of a frame or misc axiom; so
    /// that no segment starts inside the header. RDF/XML: a start tag after the indentation; whether it is one of a
    /// node element, after the root start tag, says whether the segment before ends cleanly.
    fn may_start_block(self, line: &str, head: Option<&XmlHead>) -> bool {
        match self {
            // The lexer skips a byte order mark at the start of what it reads; within the text it is an error.
            SegmentSyntax::Turtle => line
                .chars()
                .next()
                .is_some_and(|c| !c.is_ascii_whitespace() && c != '#' && c != '\u{FEFF}'),
            SegmentSyntax::Functional => {
                let line = prefix(line, crate::functional::LONGEST + 1);
                let word = line
                    .find(|c: char| !c.is_ascii_alphabetic())
                    .map_or(line, |end| &line[..end]);
                crate::functional::AXIOMS.contains(&word)
                    && line[word.len()..].trim_start().starts_with('(')
            }
            SegmentSyntax::Manchester => {
                let line = prefix(line, crate::boundaries::MANCHESTER_LONGEST + 1);
                let word = line
                    .split(|c: char| c.is_ascii_whitespace())
                    .next()
                    .unwrap_or_default();
                matches!(
                    crate::boundaries::manchester_block(word),
                    Some(BlockKind::Frame(_) | BlockKind::Misc)
                )
            }
            SegmentSyntax::RdfXml => {
                let tag = line.trim_start_matches([' ', '\t']);
                // Node elements stand at the indentation of the first; the elements inside them deeper.
                let indented = head
                    .and_then(|head| head.indent)
                    .is_none_or(|indent| line.len() - tag.len() == indent);
                let mut chars = tag.chars();
                indented
                    && chars.next() == Some('<')
                    && chars
                        .next()
                        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == ':')
            }
        }
    }

    /// The opening of the wrapper of a segment that does not start the text: its bytes are those right before the
    /// segment, so a cut is never closer to the start of the text.
    fn opening(self) -> &'static str {
        match self {
            SegmentSyntax::Turtle | SegmentSyntax::RdfXml => "",
            SegmentSyntax::Functional => FUNCTIONAL_OPEN,
            SegmentSyntax::Manchester => MANCHESTER_OPEN,
        }
    }

    /// The text of the wrapper before and after the segment `range` of a text of `len` bytes.
    fn wrapper(self, range: &Range<usize>, len: usize) -> (&'static str, &'static str) {
        // Every cut has room for the opening before it (see `is_candidate`).
        let open = if range.start > 0 && range.start >= self.opening().len() {
            self.opening()
        } else {
            ""
        };
        let close = match self {
            SegmentSyntax::Functional if range.end < len => FUNCTIONAL_CLOSE,
            _ => "",
        };
        (open, close)
    }

    /// The blocks of the tree of the segment `own`, whose root is `root`; none where blocks are found lexically.
    /// The header of the wrapper is no block.
    fn blocks(self, root: Node<'_>, own: &Range<usize>) -> Vec<Block> {
        let found = match self {
            SegmentSyntax::Turtle => turtle_blocks(root),
            SegmentSyntax::Functional | SegmentSyntax::RdfXml => Vec::new(),
            SegmentSyntax::Manchester => manchester_blocks(root),
        };
        found
            .into_iter()
            .map(|(b, _)| b)
            .filter(|b| own.start <= b.range.start && b.range.end <= own.end)
            .collect()
    }

    /// The node of `block`, one of the blocks of the tree whose root is `root`, found without walking the others:
    /// a child of the root, or of the ontology the root holds (Manchester frames, Functional axioms; the Manchester
    /// header is the ontology itself).
    pub(crate) fn block_node<'t>(self, root: Node<'t>, block: &Block) -> Option<Node<'t>> {
        let start = block.range.start;
        let top = root.first_child_for_byte(start)?;
        let found = match (self, top.kind()) {
            (SegmentSyntax::Manchester, "ontology") if block.kind == BlockKind::Header => {
                return (top.start_byte() == start && !top.is_extra()).then_some(top);
            }
            (SegmentSyntax::Manchester, "ontology") | (SegmentSyntax::Functional, "Ontology")
                if top.byte_range() != block.range =>
            {
                top.first_child_for_byte(start)?
            }
            _ => top,
        };
        (found.byte_range() == block.range && !found.is_extra()).then_some(found)
    }

    /// The last top-level node of the text of a tree whose root is `root`: a statement or directive of Turtle, the
    /// last part of the ontology of Functional (an axiom, or the header).
    fn last_top_level(self, root: Node<'_>) -> Option<Node<'_>> {
        fn last<'t>(node: Node<'t>) -> Option<Node<'t>> {
            let mut cursor = node.walk();
            node.named_children(&mut cursor)
                .filter(|n| !n.is_extra())
                .last()
        }
        let top = last(root)?;
        match self {
            SegmentSyntax::Turtle => Some(top),
            SegmentSyntax::Functional if top.kind() == "Ontology" => last(top).or(Some(top)),
            SegmentSyntax::Manchester if top.kind() == "ontology" => last(top).or(Some(top)),
            SegmentSyntax::Functional | SegmentSyntax::Manchester | SegmentSyntax::RdfXml => {
                Some(top)
            }
        }
    }

    /// What a tree takes per byte of its text, about; the tree cache estimates its trees with it, as tree-sitter
    /// does not tell.
    fn tree_bytes_per_text_byte(self) -> usize {
        match self {
            SegmentSyntax::Turtle => 48,
            // A text of 71 MB had a tree of about 900 MB.
            SegmentSyntax::Functional => 13,
            // A text of 50 MB had a tree of about 780 MB.
            SegmentSyntax::Manchester => 16,
            SegmentSyntax::RdfXml => 0,
        }
    }

    /// Whether a segment may be parsed reusing its old tree. Not for Manchester: its grammar is ambiguous (a name
    /// in a restriction may be an object or a data property), and tree-sitter may settle it otherwise when it
    /// reuses an old tree than when it parses afresh, as it does once the cache dropped the tree.
    fn parses_incrementally(self) -> bool {
        match self {
            SegmentSyntax::Turtle | SegmentSyntax::Functional => true,
            SegmentSyntax::Manchester | SegmentSyntax::RdfXml => false,
        }
    }

    /// The least segment size of this syntax where the others have `min`. Manchester:
    /// a quarter, as an edit parses its segment afresh ([`SegmentSyntax::parses_incrementally`]) and the grammar
    /// parses slowly, about 150 µs per KB.
    fn least_size(self, min: usize) -> usize {
        match self {
            SegmentSyntax::Manchester => min / 4,
            SegmentSyntax::Turtle | SegmentSyntax::Functional | SegmentSyntax::RdfXml => min,
        }
    }

    /// The estimated size of the tree of a segment of `range`.
    fn estimate(self, range: &Range<usize>) -> usize {
        range.len().max(1) * self.tree_bytes_per_text_byte()
    }
}

/// How a segment ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    /// Between blocks, without an error reaching into its last one: a segment may start after it.
    Clean,
    /// Inside something more text may close: it goes on to the next cut.
    Open,
    /// With an error that no text after it removes (RDF/XML is not error-tolerant): it goes on to the end of the
    /// text, read once.
    Broken,
}

/// The estimated size of the trees a tree cache keeps at most.
const CACHE_BUDGET: usize = 64 * 1024 * 1024;

/// The trees of the segments of one document (of all its revisions, which share unchanged segments): the ones used
/// last, up to [`CACHE_BUDGET`].
pub(crate) struct TreeCache {
    syntax: SegmentSyntax,
    /// RDF/XML: the head of the text, which every segment is read with. A text whose head changed is read anew,
    /// with a cache of its own.
    head: Option<Arc<XmlHead>>,
    state: Mutex<CacheState>,
    clock: AtomicU64,
    budget: usize,
}

/// The slots that hold a tree, with their estimated sizes, and the sum of these.
#[derive(Default)]
struct CacheState {
    held: Vec<(Weak<Slot>, usize)>,
    size: usize,
}

impl TreeCache {
    /// An empty cache for `text` in `syntax` that keeps up to `budget` bytes of trees, by estimate; for RDF/XML with
    /// the head of `text`.
    pub(crate) fn new(syntax: SegmentSyntax, text: &Text, budget: usize) -> Arc<TreeCache> {
        Arc::new(TreeCache {
            syntax,
            head: (syntax == SegmentSyntax::RdfXml).then(|| Arc::new(XmlHead::of_text(text))),
            state: Mutex::new(CacheState::default()),
            clock: AtomicU64::new(0),
            budget,
        })
    }

    fn tick(&self) -> u64 {
        self.clock.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Counts the tree `slot` now holds, of estimated `size`, and drops the trees used longest ago while the
    /// budget is exceeded; never the tree of `slot`. It waits for the lock of a slot it drops the tree of: no one
    /// holding a slot's lock waits for the cache. The trees are freed after the cache is unlocked, so that threads
    /// parsing at once do not wait for that.
    fn admit(&self, slot: &Arc<Slot>, size: usize) {
        let mut dropped = Vec::new();
        self.admit_dropping(slot, size, &mut dropped);
    }

    /// Like [`TreeCache::admit`], putting the trees it drops in `dropped`, for the caller to free.
    fn admit_dropping(&self, slot: &Arc<Slot>, size: usize, dropped: &mut Vec<Tree>) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.held.push((Arc::downgrade(slot), size));
        state.size += size;
        let mut gone = 0;
        state.held.retain(|(held, size)| {
            let alive = held.strong_count() > 0;
            if !alive {
                gone += size;
            }
            alive
        });
        state.size -= gone;
        while state.size > self.budget {
            let oldest = state
                .held
                .iter()
                .enumerate()
                .filter_map(|(i, (held, _))| {
                    let held = held.upgrade()?;
                    (!Arc::ptr_eq(&held, slot)).then(|| (i, held.used.load(Ordering::Relaxed)))
                })
                .min_by_key(|&(_, used)| used);
            let Some((i, _)) = oldest else {
                break;
            };
            let (held, size) = state.held.swap_remove(i);
            if let Some(held) = held.upgrade() {
                dropped.extend(
                    held.tree
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .take(),
                );
            }
            state.size -= size;
        }
    }

    /// The estimated size of the trees held; for tests.
    #[cfg(test)]
    fn size(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .size
    }
}

/// Where the tree of a segment is kept while the cache keeps it.
struct Slot {
    tree: Mutex<Option<Tree>>,
    /// When the tree was used last, by the clock of the cache.
    used: AtomicU64,
    cache: Arc<TreeCache>,
}

/// One segment: its range of the text, the row it starts in, its blocks and syntax errors, and the slot of its tree.
#[derive(Clone)]
pub(crate) struct Segment {
    pub(crate) range: Range<usize>,
    pub(crate) start_row: usize,
    pub(crate) blocks: Vec<Block>,
    pub(crate) errors: Vec<SyntaxError>,
    slot: Arc<Slot>,
    /// RDF/XML: what the segment read to, which it holds in place of a tree.
    pub(crate) xml: Option<Arc<XmlPart>>,
}

impl Segment {
    /// The tree of this segment of `text` (the text it was cut from): the one the cache keeps, or parsed again. The
    /// tree is a copy that shares the nodes, valid as long as it is held, whatever the cache drops.
    pub(crate) fn tree(&self, text: &Text) -> Result<Tree, ParseError> {
        let slot = &self.slot;
        slot.used.store(slot.cache.tick(), Ordering::Relaxed);
        let parsed = {
            let mut kept = slot.tree.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(tree) = kept.as_ref() {
                return Ok(tree.clone());
            }
            let tree = parse_tree(
                slot.cache.syntax,
                text,
                self.range.clone(),
                self.start_row,
                None,
            )?;
            *kept = Some(tree.clone());
            tree
        };
        slot.cache
            .admit(slot, slot.cache.syntax.estimate(&self.range));
        Ok(parsed)
    }

    /// The tree in the slot of this segment, or parsed and put there without being counted in the cache: for a
    /// segment just parsed, which is counted when it is taken.
    fn held_or_parsed(&self, text: &Text) -> Result<Tree, ParseError> {
        let mut held = self
            .slot
            .tree
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(tree) = held.as_ref() {
            return Ok(tree.clone());
        }
        let _reparse = tracing::debug_span!("segment_reparse").entered();
        let tree = parse_tree(
            self.slot.cache.syntax,
            text,
            self.range.clone(),
            self.start_row,
            None,
        )?;
        *held = Some(tree.clone());
        Ok(tree)
    }

    /// The tree of this segment of `text`: the one the cache keeps, or parsed again without being kept (a pass
    /// over many segments does not drop the trees in use); `None` (logged) if it does not parse.
    pub(crate) fn tree_unkept(&self, text: &Text) -> Option<Tree> {
        self.kept_tree().or_else(|| {
            parse_tree(
                self.slot.cache.syntax,
                text,
                self.range.clone(),
                self.start_row,
                None,
            )
            .inspect_err(|err| tracing::error!(%err, "a segment does not parse again"))
            .ok()
        })
    }

    /// The tree the cache keeps for this segment, if it does, without parsing it.
    pub(crate) fn kept_tree(&self) -> Option<Tree> {
        let slot = &self.slot;
        let tree = slot
            .tree
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        slot.used.store(slot.cache.tick(), Ordering::Relaxed);
        Some(tree)
    }

    /// Whether the cache keeps the tree of this segment; for tests.
    #[cfg(test)]
    fn has_tree(&self) -> bool {
        self.slot
            .tree
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Moves a segment and any cached tree into the new revision, with a slot of `cache`. The caller admits the new
    /// slots after moving the whole tail, so admitting one cannot evict a tree still needed for a move.
    fn moved(&self, delta: Delta, rows: Delta, cache: &Arc<TreeCache>) -> Segment {
        let shift = |r: &Range<usize>| delta.apply_range(r);
        let range = shift(&self.range);
        let start_row = rows.apply(self.start_row);
        let slot = empty_slot(cache);
        let mut tree = self
            .slot
            .tree
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(tree) = &mut tree {
            // Replace the prefix before the included ranges. A real edit near the cut may overlap the virtual
            // opening of the segment, whose contents have stayed the same.
            let opening = cache.syntax.opening().len();
            move_start(
                tree,
                (self.range.start - opening, Point::new(self.start_row, 0)),
                (range.start - opening, Point::new(start_row, 0)),
            );
        }
        *slot.tree.lock().unwrap_or_else(PoisonError::into_inner) = tree;
        Segment {
            range,
            start_row,
            slot,
            xml: self.xml.clone(),
            blocks: self
                .blocks
                .iter()
                .map(|b| Block {
                    kind: b.kind,
                    range: shift(&b.range),
                    subject: b.subject.as_ref().map(shift),
                })
                .collect(),
            errors: self
                .errors
                .iter()
                .map(|e| SyntaxError {
                    range: shift(&e.range),
                    start: Position {
                        line: rows.apply(e.start.line),
                        column: e.start.column,
                    },
                    kind: e.kind.clone(),
                })
                .collect(),
        }
    }
}

/// The head of the RDF/XML text whose segments `segments` are, which they were read with; `None` for another
/// language.
pub(crate) fn head_of(segments: &[Segment]) -> Option<Arc<XmlHead>> {
    segments.first()?.slot.cache.head.clone()
}

/// The segments of `text`, a text of `syntax`, parsed on several threads.
pub(crate) fn parse(syntax: SegmentSyntax, text: &Text) -> Result<Vec<Segment>, ParseError> {
    parse_visiting(syntax, text, &mut |_, _| {})
}

/// What [`parse_visiting`] calls with the segments taken next, in text order, and their trees.
pub(crate) type SegmentVisit<'v> = dyn FnMut(&[Segment], &[Tree]) + 'v;

/// Like [`parse`], calling `visit` with the segments and their trees in text order, a run of them at a time, on this
/// thread, while the next segments are parsed: what needs every tree once sees it while it is there.
pub(crate) fn parse_visiting(
    syntax: SegmentSyntax,
    text: &Text,
    visit: &mut SegmentVisit<'_>,
) -> Result<Vec<Segment>, ParseError> {
    let (min, every) = segmenting(syntax);
    parse_with(
        text,
        min,
        every,
        crate::parallel::threads(),
        &new_cache(syntax, text),
        visit,
    )
}

/// Segments parsed alone, one per range, with whether each ends cleanly.
type Parsed = Vec<Result<(Segment, Ending), ParseError>>;

/// Segments parsed ahead in the background: the ranges they are parsed for and the job, which stops parsing once
/// the batch is dropped unjoined (its segments are not taken).
struct Batch {
    ranges: Vec<Range<usize>>,
    job: Option<std::thread::JoinHandle<Parsed>>,
    cancelled: Arc<AtomicBool>,
}

impl Batch {
    /// The segments of the batch, one per range: those the job parsed, or, if it failed, parsed here.
    fn join(
        mut self,
        text: &Text,
        threads: usize,
        cache: &Arc<TreeCache>,
    ) -> (Vec<Range<usize>>, Parsed) {
        let ranges = std::mem::take(&mut self.ranges);
        let parsed = self
            .job
            .take()
            .and_then(|job| {
                let _wait = tracing::debug_span!("segment_wait").entered();
                job.join().ok()
            })
            .filter(|parsed| parsed.len() == ranges.len())
            .unwrap_or_else(|| {
                parse_ranges(text, &ranges, threads, cache, &AtomicBool::new(false))
            });
        (ranges, parsed)
    }
}

impl Drop for Batch {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

/// The segments of `text` as [`cut_from`] finds them from the start, in the syntax of `cache`, on up to `threads`
/// threads: the segments that follow are parsed ahead in batches, as if each ended at its first candidate, and taken
/// in order while they end cleanly; the first that does not is cut on as [`cut_from`] does, and the parsing ahead
/// starts again after it. While a batch parses, the next one is cut; while it is taken and visited, the next one is
/// parsed. The segments taken from a batch are visited together, and counted in the cache after: their trees stay
/// until then. The trees the cache drops are freed on another thread.
fn parse_with(
    text: &Text,
    min: usize,
    every: u64,
    threads: usize,
    cache: &Arc<TreeCache>,
    visit: &mut SegmentVisit<'_>,
) -> Result<Vec<Segment>, ParseError> {
    let len = text.len();
    let threads = threads.max(1);
    let syntax = cache.syntax;
    // The ranges of the next batch from `start`, as if every segment ended cleanly.
    let ahead_from = |start: usize| -> Vec<Range<usize>> {
        let _cut = tracing::debug_span!("segment_cut").entered();
        cut_ahead(
            cache,
            text,
            start,
            min,
            every,
            threads,
            threads * AHEAD_PER_THREAD,
        )
    };
    let spawn = |ranges: Vec<Range<usize>>| -> Batch {
        let (text, cache) = (text.clone(), Arc::clone(cache));
        let cancelled = Arc::new(AtomicBool::new(false));
        let (job_ranges, job_cancelled) = (ranges.clone(), Arc::clone(&cancelled));
        let job = std::thread::spawn(move || {
            parse_ranges(&text, &job_ranges, threads, &cache, &job_cancelled)
        });
        Batch {
            ranges,
            job: Some(job),
            cancelled,
        }
    };
    let mut out: Vec<Segment> = Vec::new();
    let mut batch = Some(spawn(ahead_from(0)));
    while let Some(current) = batch.take() {
        // The next batch is cut while this one parses; it is dropped if a segment of this one does not end cleanly.
        let after = current.ranges.last().map_or(len, |r| r.end);
        let next = (after < len).then(|| ahead_from(after));
        let (ranges, parsed) = current.join(text, threads, cache);
        batch = next.map(spawn);
        let first = out.len();
        let mut trees: Vec<Tree> = Vec::new();
        // The segments taken from the batch, without the one cut on, which the cutting counted in the cache.
        let mut taken = 0;
        for (range, parsed) in ranges.iter().zip(parsed) {
            let (segment, ending) = parsed?;
            if range.end == len || ending == Ending::Clean {
                if syntax.has_trees() {
                    trees.push(segment.held_or_parsed(text)?);
                }
                out.push(segment);
                taken += 1;
                continue;
            }
            // The batch parsed ahead started from a cut that is none: cut on from here and parse ahead anew.
            let row = text.line_of(range.start);
            let end = match ending {
                Ending::Broken => len,
                Ending::Clean | Ending::Open => {
                    next_cut(cache, text, range.start, range.end + 1, min, every)
                }
            };
            let (cut, _) = cut_one(text, range.start, row, end, min, every, cache)?;
            let start = cut.range.end;
            if syntax.has_trees() {
                trees.push(cut.tree(text)?);
            }
            out.push(cut);
            batch = (start < len).then(|| spawn(ahead_from(start)));
            break;
        }
        if syntax.has_trees() {
            visit(&out[first..], &trees);
            drop(trees);
            let _admit = tracing::debug_span!("segment_admit").entered();
            let mut dropped = Vec::new();
            for segment in &out[first..first + taken] {
                cache.admit_dropping(&segment.slot, syntax.estimate(&segment.range), &mut dropped);
            }
            if !dropped.is_empty() {
                // Without a thread, the trees are freed here, with the closure.
                let _ = std::thread::Builder::new().spawn(move || drop(dropped));
            }
        }
    }
    Ok(out)
}

/// The trees of `segments`, segments of `text` in order, on several threads: the ones the cache keeps, the others
/// parsed again without being kept (a pass over many segments does not drop the trees in use); `None` (logged) for
/// one that does not parse, and for the ones not parsed yet once `cancelled` holds.
pub(crate) fn trees_of(
    text: &Text,
    segments: &[Segment],
    cancelled: &AtomicBool,
) -> Vec<Option<Tree>> {
    crate::parallel::map_each(segments, crate::parallel::threads(), |segment| {
        if cancelled.load(Ordering::Relaxed) {
            return segment.kept_tree();
        }
        segment.tree_unkept(text)
    })
}

/// Segments parsed ahead per thread at a time while cutting: enough work per thread that the threads pay off, few
/// enough that little is parsed in vain after a segment that does not end cleanly.
const AHEAD_PER_THREAD: usize = 8;

/// The segments `ranges` of `text`, each parsed alone, in order, with whether each ends cleanly; on up to `threads`
/// threads. Their trees are not counted in `cache` yet: only the segments taken are. Once `cancelled` holds, the
/// ranges not parsed yet are left out.
fn parse_ranges(
    text: &Text,
    ranges: &[Range<usize>],
    threads: usize,
    cache: &Arc<TreeCache>,
    cancelled: &AtomicBool,
) -> Vec<Result<(Segment, Ending), ParseError>> {
    crate::parallel::map_each(ranges, threads, |range| {
        (!cancelled.load(Ordering::Relaxed)).then(|| {
            parse_segment(
                text,
                range.clone(),
                text.line_of(range.start),
                None,
                cache,
                false,
            )
        })
    })
    .into_iter()
    .flatten()
    .collect()
}

/// The segments of `new`, the text `old` of `syntax` with `range` replaced by `inserted` bytes, from the segments
/// `segments` of `old`: the segments before the edit stay, from the one it touches the text is cut anew until a cut
/// meets an old one, and the segments after that are moved.
pub(crate) fn edit(
    syntax: SegmentSyntax,
    segments: &[Segment],
    old: &Text,
    new: &Text,
    range: Range<usize>,
    inserted: usize,
) -> Result<Vec<Segment>, ParseError> {
    // RDF/XML: every segment is read with the head; an edit of it reads the text anew with its new head, or, if only
    // namespaces of prefixes changed, the segments that write them.
    if let Some(head) = head_of(segments)
        && head.end().is_none_or(|end| range.start < end)
    {
        let cache = new_cache(syntax, new);
        let edited = match cache
            .head
            .as_deref()
            .and_then(|h| h.changed_prefixes(&head))
        {
            Some(prefixes) => {
                edit_namespaces(segments, old, new, range, inserted, &cache, &prefixes)?
            }
            None => None,
        };
        return match edited {
            Some(edited) => Ok(edited),
            None => {
                let (min, every) = segmenting(syntax);
                parse_with(
                    new,
                    min,
                    every,
                    crate::parallel::threads(),
                    &cache,
                    &mut |_, _| {},
                )
            }
        };
    }
    let delta = Delta::of(range.len(), inserted);
    // The segment to cut anew from: the one holding the byte before the edit, or the one before it if the edit
    // reaches into its first line (which decides whether its start is a cut).
    let at = |pos: usize| {
        segments
            .partition_point(|s| s.range.start <= pos)
            .saturating_sub(1)
    };
    let mut first = at(range.start.saturating_sub(1));
    if first > 0 {
        let start = segments[first].range.start;
        let first_line_end = (old.line_end(start) + 1).min(old.len());
        if range.start <= first_line_end {
            first -= 1;
        }
    }
    let input = input_edit(old, new, &range, inserted);
    let rows = Delta::of(input.old_end_position.row, input.new_end_position.row);
    let new_end = range.start + inserted;
    // A segment before the edit keeps its tree; the one holding it reuses its tree, edited.
    let reuse = |r: Range<usize>| -> Option<Tree> {
        let old_range = if r.end <= range.start {
            r.clone()
        } else if r.start <= range.start && r.end >= new_end {
            r.start..delta.unapply(r.end)
        } else {
            return None;
        };
        let found = segments.iter().find(|s| s.range == old_range)?;
        let mut tree = found
            .slot
            .tree
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        if r.end > range.start {
            tree.edit(&input);
        }
        Some(tree)
    };
    let resync = |cut: usize| old_segment_at(segments, delta, new_end, new.len(), first, cut);
    let start = segments.get(first).map_or(0, |s| s.range.start);
    let row = segments.get(first).map_or(0, |s| s.start_row);
    let (min, every) = segmenting(syntax);
    let cache = segments
        .first()
        .map_or_else(|| new_cache(syntax, new), |s| Arc::clone(&s.slot.cache));
    let (cut, tail) = cut_from(new, start, row, min, every, &cache, reuse, resync)?;
    let mut out: Vec<Segment> = segments[..first].to_vec();
    out.extend(cut);
    if let Some(k) = tail {
        if delta == Delta::default() && rows == Delta::default() {
            out.extend_from_slice(&segments[k..]);
        } else {
            let first_moved = out.len();
            out.extend(segments[k..].iter().map(|s| s.moved(delta, rows, &cache)));
            for segment in &out[first_moved..] {
                if segment.kept_tree().is_some() {
                    cache.admit(&segment.slot, syntax.estimate(&segment.range));
                }
            }
        }
    }
    Ok(out)
}

/// A cut `cut` of the new text (`len` bytes) after the edit, which ends at `new_end` there, where an old segment of
/// `segments` after `first` starts: its index. From there on, the old segments are the new ones, moved by `delta`.
fn old_segment_at(
    segments: &[Segment],
    delta: Delta,
    new_end: usize,
    len: usize,
    first: usize,
    cut: usize,
) -> Option<usize> {
    if cut < new_end || cut >= len {
        return None;
    }
    let old_cut = delta.unapply(cut);
    let k = segments.partition_point(|s| s.range.start < old_cut);
    (segments.get(k).is_some_and(|s| s.range.start == old_cut) && k > first).then_some(k)
}

/// The segments of `new`, the RDF/XML text `old` with its head edited (`range` replaced by `inserted` bytes) so that
/// only the namespaces of `prefixes` changed, read with the new head of `cache`: the text is cut anew from its start
/// until a cut meets an old segment; of the segments after that, those whose text has `prefix:` for one of
/// `prefixes` are read anew, the others moved. `None` if a segment read anew, before or now, does not end cleanly
/// or has an error: then where the text is cut may change, and it is read anew as a whole.
fn edit_namespaces(
    segments: &[Segment],
    old: &Text,
    new: &Text,
    range: Range<usize>,
    inserted: usize,
    cache: &Arc<TreeCache>,
    prefixes: &[String],
) -> Result<Option<Vec<Segment>>, ParseError> {
    let delta = Delta::of(range.len(), inserted);
    let input = input_edit(old, new, &range, inserted);
    let rows = Delta::of(input.old_end_position.row, input.new_end_position.row);
    let new_end = range.start + inserted;
    let (min, every) = segmenting(SegmentSyntax::RdfXml);
    let resync = |cut: usize| old_segment_at(segments, delta, new_end, new.len(), 0, cut);
    let (mut out, tail) = cut_from(new, 0, 0, min, every, cache, |_| None, resync)?;
    let Some(k) = tail else {
        return Ok(Some(out));
    };
    let moved: Vec<Segment> = segments[k..]
        .iter()
        .map(|s| s.moved(delta, rows, cache))
        .collect();
    let mut stale: Vec<usize> = prefixes
        .iter()
        .flat_map(|p| new.ranges_with(moved.len(), |i| moved[i].range.clone(), &format!("{p}:")))
        .collect();
    stale.sort_unstable();
    stale.dedup();
    if stale
        .iter()
        .any(|&i| segments[k + i].xml.as_ref().is_none_or(|p| p.has_error()))
    {
        return Ok(None);
    }
    let ranges: Vec<Range<usize>> = stale.iter().map(|&i| moved[i].range.clone()).collect();
    let mut read = parse_ranges(
        new,
        &ranges,
        crate::parallel::threads(),
        cache,
        &AtomicBool::new(false),
    )
    .into_iter();
    for (i, segment) in moved.into_iter().enumerate() {
        if stale.binary_search(&i).is_err() {
            out.push(segment);
            continue;
        }
        let Some(parsed) = read.next() else {
            return Ok(None);
        };
        let (segment, ending) = parsed?;
        if !matches!(ending, Ending::Clean) || segment.xml.as_ref().is_none_or(|p| p.has_error()) {
            return Ok(None);
        }
        out.push(segment);
    }
    Ok(Some(out))
}

/// The tree-sitter edit for replacing `range` of `old` by `inserted` bytes, which made `new`.
fn input_edit(old: &Text, new: &Text, range: &Range<usize>, inserted: usize) -> InputEdit {
    let new_end = range.start + inserted;
    InputEdit {
        start_byte: range.start,
        old_end_byte: range.end,
        new_end_byte: new_end,
        start_position: point(old, range.start),
        old_end_position: point(old, range.end),
        new_end_position: point(new, new_end),
    }
}

/// The tree-sitter point of `offset` in `text`.
fn point(text: &Text, offset: usize) -> Point {
    let position = text.position(offset);
    Point::new(position.line, position.column)
}

/// Cuts `text` into segments in the syntax of `cache` from `start` (a cut, in row `row`) to the end, or until `resync`
/// names an old segment to go on with at a cut. `reuse` gives the old tree for a segment range, edited, if there is
/// one. A segment ends at the first candidate at least `min` bytes after its start where it ends cleanly; one in
/// `every` candidate lines is a cut, and every one from `MAX_PER_MIN * min` bytes after its start on.
#[allow(clippy::too_many_arguments)]
fn cut_from(
    text: &Text,
    start: usize,
    row: usize,
    min: usize,
    every: u64,
    cache: &Arc<TreeCache>,
    reuse: impl Fn(Range<usize>) -> Option<Tree>,
    resync: impl Fn(usize) -> Option<usize>,
) -> Result<(Vec<Segment>, Option<usize>), ParseError> {
    let mut out = Vec::new();
    let mut start = start;
    let mut row = row;
    loop {
        // A segment has at least one byte (and `min`), so that the cutting moves on.
        let end = next_cut(
            cache,
            text,
            start,
            start.saturating_add(min.max(1)),
            min,
            every,
        );
        let (segment, end) = cut_one_with(text, start, row, end, min, every, cache, &reuse)?;
        let end_row = text.line_of(end);
        out.push(segment);
        if end >= text.len() {
            return Ok((out, None));
        }
        if let Some(k) = resync(end) {
            return Ok((out, Some(k)));
        }
        start = end;
        row = end_row;
    }
}

/// The segment from `start` (in row `row`) that ends at `end` or the first later candidate where it ends cleanly,
/// and its end.
fn cut_one(
    text: &Text,
    start: usize,
    row: usize,
    end: usize,
    min: usize,
    every: u64,
    cache: &Arc<TreeCache>,
) -> Result<(Segment, usize), ParseError> {
    cut_one_with(text, start, row, end, min, every, cache, &|_| None)
}

/// Like [`cut_one`], with the old tree `reuse` gives for a segment range.
#[allow(clippy::too_many_arguments)]
fn cut_one_with(
    text: &Text,
    start: usize,
    row: usize,
    mut end: usize,
    min: usize,
    every: u64,
    cache: &Arc<TreeCache>,
    reuse: &impl Fn(Range<usize>) -> Option<Tree>,
) -> Result<(Segment, usize), ParseError> {
    loop {
        let (segment, ending) = parse_segment(
            text,
            start..end,
            row,
            reuse(start..end).as_ref(),
            cache,
            true,
        )?;
        match ending {
            _ if end == text.len() => return Ok((segment, end)),
            Ending::Clean => return Ok((segment, end)),
            Ending::Open => end = next_cut(cache, text, start, end + 1, min, every),
            Ending::Broken => end = text.len(),
        }
    }
}

/// The ranges of up to `want` segments from `start` (at least one), each ending where [`next_cut`] puts its end:
/// the lines where a block may start are read in windows, each on up to `threads` threads, and each segment takes
/// its end from them.
fn cut_ahead(
    cache: &TreeCache,
    text: &Text,
    start: usize,
    min: usize,
    every: u64,
    threads: usize,
    want: usize,
) -> Vec<Range<usize>> {
    let len = text.len();
    let step = min.max(1);
    // One segment per thread at first, then twice as much each time: little is read in vain when the batch is cut
    // short, and the windows of a whole batch are few.
    let mut window = step.saturating_mul(threads.max(1));
    let mut starts: Vec<BlockStart> = Vec::new();
    // The block starts from `start + step` up to `read` are in `starts`; the ones before `seen` lie before the
    // segment being cut.
    let mut read = start.saturating_add(step).min(len);
    let mut seen = 0;
    let mut ahead = Vec::new();
    let mut at = start;
    while ahead.len() < want && (at < len || ahead.is_empty()) {
        let from = at.saturating_add(step);
        let forced = at.saturating_add(min.saturating_mul(MAX_PER_MIN));
        let end = loop {
            seen += starts[seen..].partition_point(|b| b.at < from);
            if let Some(b) = starts[seen..].iter().find(|b| b.hashes || b.at >= forced) {
                break b.at;
            }
            if read >= len {
                break len;
            }
            let until = read.saturating_add(window).min(len);
            starts.extend(block_starts(cache, text, read..until, every, threads));
            read = until;
            window = window.saturating_mul(2);
        };
        ahead.push(at..end);
        at = end;
    }
    ahead
}

/// A line where a block may start: a cut candidate if it hashes to a cut, or once forced.
struct BlockStart {
    at: usize,
    /// Whether its head hashes to a cut.
    hashes: bool,
}

/// Bytes of text below which [`block_starts`] reads on one thread only.
const PIECE: usize = 64 * 1024;

/// The lines starting in `range` of `text` where a block of the syntax of `cache` may start, in order; read in
/// pieces of `range` on up to `threads` threads.
fn block_starts(
    cache: &TreeCache,
    text: &Text,
    range: Range<usize>,
    every: u64,
    threads: usize,
) -> Vec<BlockStart> {
    let pieces = threads.min(range.len() / PIECE).max(1);
    let size = range.len().div_ceil(pieces);
    let pieces: Vec<Range<usize>> = (0..pieces)
        .map(|i| {
            let from = range.start + i * size;
            from..(from + size).min(range.end)
        })
        .collect();
    crate::parallel::map_each(&pieces, threads, |piece| {
        text.line_heads(piece.start, LINE_HEAD)
            .take_while(|(at, _)| *at < piece.end)
            .filter(|(at, line)| may_start_at(cache, *at, line))
            .map(|(at, line)| BlockStart {
                at,
                hashes: hashes_to_a_cut(&line, every),
            })
            .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect()
}

/// The first cut candidate at or after `from` for a segment of the syntax of `cache` that starts at `start`, or the
/// end of the text.
fn next_cut(
    cache: &TreeCache,
    text: &Text,
    start: usize,
    from: usize,
    min: usize,
    every: u64,
) -> usize {
    let forced = start.saturating_add(min.saturating_mul(MAX_PER_MIN));
    text.line_heads(from, LINE_HEAD)
        .find(|(at, line)| is_candidate(cache, *at, line, every, *at >= forced))
        .map_or(text.len(), |(at, _)| at)
}

/// The bytes of a line that decide whether it is a cut candidate.
const LINE_HEAD: usize = 256;

/// The longest prefix of `line` with at most `max` bytes that ends on a character boundary.
fn prefix(line: &str, max: usize) -> &str {
    let mut end = line.len().min(max);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    &line[..end]
}

/// Whether the line at `at` (a line start) with the head `line` is a cut candidate of the syntax of `cache`: one
/// that may start a block and hashes to a cut, or is `forced` to be one.
fn is_candidate(cache: &TreeCache, at: usize, line: &str, every: u64, forced: bool) -> bool {
    may_start_at(cache, at, line) && (forced || hashes_to_a_cut(line, every))
}

/// Whether a block of the syntax of `cache` may start at the line at `at` with the head `line`, with room for the
/// opening before it.
fn may_start_at(cache: &TreeCache, at: usize, line: &str) -> bool {
    let syntax = cache.syntax;
    at >= syntax.opening().len() && syntax.may_start_block(line, cache.head.as_deref())
}

/// Whether FNV-1a over the head `line` of a line, at most 64 bytes (cut back to a character boundary), is a
/// multiple of `every`.
fn hashes_to_a_cut(line: &str, every: u64) -> bool {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in prefix(line, 64).bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash.is_multiple_of(every)
}

/// Whether no syntax error of `errors` (those of the tree `root` in `syntax`, also in its wrapper) reaches into its
/// last top-level node (or follows it).
fn ends_cleanly(syntax: SegmentSyntax, root: Node<'_>, errors: &[SyntaxError]) -> bool {
    match syntax.last_top_level(root) {
        Some(last) if last.is_error() || last.has_error() => false,
        Some(last) => errors.iter().all(|e| e.range.end <= last.start_byte()),
        None => errors.is_empty(),
    }
}

/// A slot of `cache` without a tree.
fn empty_slot(cache: &Arc<TreeCache>) -> Arc<Slot> {
    Arc::new(Slot {
        tree: Mutex::new(None),
        used: AtomicU64::new(0),
        cache: Arc::clone(cache),
    })
}

/// Parses the segment `range` of `text`, which starts in row `row` at a line start, with its tree in a slot of
/// `cache`, counted there if `admit`; with how it ends. `old` is reused for a segment without errors
/// of a syntax that parses incrementally only: else the segment is parsed afresh, so that its tree is the one a
/// parse after the cache dropped it gives.
fn parse_segment(
    text: &Text,
    range: Range<usize>,
    row: usize,
    old: Option<&Tree>,
    cache: &Arc<TreeCache>,
    admit: bool,
) -> Result<(Segment, Ending), ParseError> {
    let syntax = cache.syntax;
    #[cfg(test)]
    READINGS.with(|r| r.set(r.get() + 1));
    #[cfg(test)]
    READ_BYTES.with(|r| r.set(r.get() + range.len()));
    if !syntax.has_trees() {
        let head = cache.head.clone().unwrap_or_default();
        let window = text.window(if range.start == 0 {
            0..range.end
        } else {
            range.clone()
        });
        let read = head.read_part(&window, range.clone(), text.len());
        return Ok((
            Segment {
                range,
                start_row: row,
                blocks: Vec::new(),
                errors: Vec::new(),
                slot: empty_slot(cache),
                xml: Some(Arc::new(read.part)),
            },
            read.ending,
        ));
    }
    let old = old.filter(|_| syntax.parses_incrementally());
    let mut tree = parse_tree(syntax, text, range.clone(), row, old)?;
    if old.is_some() && tree.root_node().has_error() {
        tree = parse_tree(syntax, text, range.clone(), row, None)?;
    }
    let root = tree.root_node();
    let blocks = syntax.blocks(root, &range);
    let mut errors = Vec::new();
    crate::tree::collect_errors(root, &mut errors);
    let ending = if ends_cleanly(syntax, root, &errors) {
        Ending::Clean
    } else {
        Ending::Open
    };
    let mut errors = own_errors(text, &range, errors);
    if syntax == SegmentSyntax::Manchester && range.start > 0 {
        // A later segment starts at a frame or axiom. Error recovery can recognize a new prologue inside it.
        errors.extend(
            blocks
                .iter()
                .filter(|block| matches!(block.kind, BlockKind::Prefix | BlockKind::Header))
                .map(|block| SyntaxError {
                    start: text.position(block.range.start),
                    range: block.range.clone(),
                    kind: crate::SyntaxErrorKind::Error,
                }),
        );
        errors.sort_by_key(|error| (error.range.start, error.range.end));
    }
    let slot = empty_slot(cache);
    slot.used.store(cache.tick(), Ordering::Relaxed);
    *slot.tree.lock().unwrap_or_else(PoisonError::into_inner) = Some(tree);
    if admit {
        cache.admit(&slot, syntax.estimate(&range));
    }
    Ok((
        Segment {
            range,
            start_row: row,
            blocks,
            errors,
            slot,
            xml: None,
        },
        ending,
    ))
}

/// The errors of `errors` in the segment `range` of `text`, cut to it: the wrapper of a segment is not in the text.
/// An empty error at the end of the segment is the next segment's, unless the text ends there.
fn own_errors(text: &Text, range: &Range<usize>, errors: Vec<SyntaxError>) -> Vec<SyntaxError> {
    let last = range.end == text.len();
    errors
        .into_iter()
        .filter_map(|mut e| {
            let start = e.range.start.clamp(range.start, range.end);
            let end = e.range.end.clamp(range.start, range.end);
            let inside = if e.range.is_empty() {
                range.start <= e.range.start
                    && (e.range.start < range.end || (last && e.range.start == range.end))
            } else {
                start < end
            };
            if !inside {
                return None;
            }
            if start != e.range.start {
                e.start = text.position(start);
            }
            e.range = start..end;
            Some(e)
        })
        .collect()
}

/// The tree of the segment `range` of `text` in `syntax`, which starts in row `row` at a line start, in its
/// wrapper; `old` is the tree of the text before an edit, edited, to reuse.
///
/// The segment is parsed as if its wrapper started the text, and the tree moved to its place after: tree-sitter counts
/// the lines and bytes before the first node as skipped when it weighs ways to recover from an error, so the tree of a
/// broken segment would depend on where the segment stands.
fn parse_tree(
    syntax: SegmentSyntax,
    text: &Text,
    range: Range<usize>,
    row: usize,
    old: Option<&Tree>,
) -> Result<Tree, ParseError> {
    let _parse = tracing::debug_span!("segment_parse").entered();
    let language = syntax.language();
    let Some(grammar) = language.grammar() else {
        return Err(ParseError::NoTree { language });
    };
    let mut parser = Parser::new();
    parser
        .set_language(&grammar)
        .map_err(|err| ParseError::IncompatibleGrammar {
            language,
            message: err.to_string(),
        })?;
    let (open, close) = syntax.wrapper(&range, text.len());
    // The wrapper takes the bytes right before and after the segment; the input serves its text there.
    let base = range.start - open.len();
    let place = Point::new(row, 0);
    let opening = 0..open.len();
    let closing = range.end - base..range.end - base + close.len();
    if range != (0..text.len()) {
        let start = Point::new(0, 0);
        let end = point(text, range.end);
        let end = Point::new(end.row - row, end.column);
        let mut ranges = Vec::with_capacity(3);
        if !open.is_empty() {
            ranges.push(tree_sitter::Range {
                start_byte: opening.start,
                end_byte: opening.end,
                start_point: start,
                end_point: start,
            });
        }
        ranges.push(tree_sitter::Range {
            start_byte: opening.end,
            end_byte: closing.start,
            start_point: start,
            end_point: end,
        });
        if !close.is_empty() {
            ranges.push(tree_sitter::Range {
                start_byte: closing.start,
                end_byte: closing.end,
                start_point: end,
                end_point: end,
            });
        }
        parser
            .set_included_ranges(&ranges)
            .map_err(|err| ParseError::IncompatibleGrammar {
                language,
                message: format!("included range: {err:?}"),
            })?;
    }
    let mut input = |offset: usize, _: Point| -> &[u8] {
        if opening.contains(&offset) {
            return &open.as_bytes()[offset..];
        }
        if closing.contains(&offset) {
            return &close.as_bytes()[offset - closing.start..];
        }
        let chunk = text.input_at(base + offset);
        // A chunk that reaches into the closing would be read in its place.
        if !close.is_empty() && offset < closing.start {
            &chunk[..chunk.len().min(closing.start - offset)]
        } else {
            chunk
        }
    };
    let old = old.map(|old| {
        let mut old = old.clone();
        move_start(&mut old, (base, place), (0, Point::new(0, 0)));
        old
    });
    let mut tree = parser
        .parse_with_options(&mut input, old.as_ref(), None)
        .ok_or(ParseError::NoTree { language })?;
    move_start(&mut tree, (0, Point::new(0, 0)), (base, place));
    Ok(tree)
}

/// Moves `tree`, whose first included range starts at `from`, so that it starts at `to`.
fn move_start(tree: &mut Tree, from: (usize, Point), to: (usize, Point)) {
    if from == to {
        return;
    }
    tree.edit(&InputEdit {
        start_byte: 0,
        old_end_byte: from.0,
        new_end_byte: to.0,
        start_position: Point::new(0, 0),
        old_end_position: from.1,
        new_end_position: to.1,
    });
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::xml::XmlIndex;

    /// A tree cache for `text` in `syntax` that keeps up to `budget` bytes of trees; for RDF/XML with its head.
    fn cache_for(syntax: SegmentSyntax, budget: usize, text: &Text) -> Arc<TreeCache> {
        TreeCache::new(syntax, text, budget)
    }

    /// A tree cache for Turtle that keeps up to `budget` bytes of trees.
    fn turtle_cache(budget: usize) -> Arc<TreeCache> {
        TreeCache::new(SegmentSyntax::Turtle, &Text::new(""), budget)
    }

    /// The segments of `text` of `syntax` cut one after the other from the left, as the definition says.
    fn one_by_one(syntax: SegmentSyntax, text: &Text, min: usize, every: u64) -> Vec<Segment> {
        let (segments, _) = cut_from(
            text,
            0,
            0,
            min,
            every,
            &cache_for(syntax, usize::MAX, text),
            |_| None,
            |_| None,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        segments
    }

    /// What two segmentations must agree on for one segment: range, row, blocks, errors and tree.
    type Summary = (Range<usize>, usize, Vec<Block>, Vec<SyntaxError>, String);

    fn summary(text: &Text, segments: &[Segment]) -> Vec<Summary> {
        segments
            .iter()
            .map(|s| {
                (
                    s.range.clone(),
                    s.start_row,
                    s.blocks.clone(),
                    s.errors.clone(),
                    match &s.xml {
                        Some(part) => {
                            format!("{:?}", PlacedPart::new(Arc::clone(part), s.range.start))
                        }
                        None => {
                            let tree = s.tree(text).unwrap_or_else(|e| panic!("{e}"));
                            tree_summary(&tree)
                        }
                    },
                )
            })
            .collect()
    }

    fn tree_summary(tree: &Tree) -> String {
        let root = tree.root_node();
        format!(
            "{:?} {:?} {}",
            tree.included_ranges(),
            root.range(),
            root.to_sexp()
        )
    }

    /// Turtle, Functional, Manchester and RDF/XML files of the corpus, with and without errors.
    const FILES: &[(SegmentSyntax, &str)] = &[
        (SegmentSyntax::Turtle, "acme-mfg/ontologies/mfg.ttl"),
        (SegmentSyntax::Turtle, "pizza/pizza.ttl"),
        (SegmentSyntax::Turtle, "edge-cases/ttl/blank-node-lists.ttl"),
        (SegmentSyntax::Turtle, "edge-cases/ttl/broken-blocks.ttl"),
        (SegmentSyntax::Turtle, "edge-cases/ttl/crlf.ttl"),
        (SegmentSyntax::Turtle, "edge-cases/ttl/literals.ttl"),
        (SegmentSyntax::Turtle, "edge-cases/ttl/unicode.ttl"),
        (
            SegmentSyntax::Functional,
            "edge-cases/ofn/all-constructs.ofn",
        ),
        (
            SegmentSyntax::Functional,
            "edge-cases/ofn/axiom-annotations.ofn",
        ),
        (SegmentSyntax::Functional, "edge-cases/ofn/bom-crlf.ofn"),
        (SegmentSyntax::Functional, "edge-cases/ofn/broken.ofn"),
        (SegmentSyntax::Functional, "edge-cases/ofn/comments.ofn"),
        (SegmentSyntax::Functional, "edge-cases/ofn/unicode.ofn"),
        (SegmentSyntax::Manchester, "pizza/pizza.omn"),
        (SegmentSyntax::Manchester, "edge-cases/omn/annotations.omn"),
        (SegmentSyntax::Manchester, "edge-cases/omn/broken-frame.omn"),
        (SegmentSyntax::Manchester, "edge-cases/omn/comments.omn"),
        (SegmentSyntax::Manchester, "edge-cases/omn/crlf.omn"),
        (SegmentSyntax::Manchester, "edge-cases/omn/expressions.omn"),
        (SegmentSyntax::Manchester, "edge-cases/omn/unicode.omn"),
        (SegmentSyntax::RdfXml, "fetched/pizza/pizza.owl"),
        (SegmentSyntax::RdfXml, "acme-mfg/imports/bfo-core.owl"),
    ];

    /// Insertions that break or end statements and axioms, so that segments do not end cleanly.
    const BREAKS: &[&str] = &[
        "",
        ".",
        ";",
        "[",
        "]",
        "\"",
        "(",
        ")",
        "<",
        "#",
        "\n",
        "ä😀",
        "\nDeclaration(",
    ];

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn parallel_cutting_equals_cutting_one_by_one(
            (syntax, path) in prop::sample::select(FILES),
            breaks in prop::collection::vec((any::<usize>(), prop::sample::select(BREAKS)), 0..4),
            min in 0usize..2000,
            every in prop_oneof![1u64..4, Just(1_000_003)],
        ) {
            let mut text = String::from_utf8(testkit::entry(path).read()).unwrap_or_else(|e| panic!("{e}"));
            for (at, insert) in breaks {
                let mut at = at % (text.len() + 1);
                while !text.is_char_boundary(at) {
                    at -= 1;
                }
                text.insert_str(at, insert);
            }
            let text = Text::new(&text);
            // The visitor sees each segment taken, in order, with its tree.
            let mut visited = Vec::new();
            let parallel = parse_with(&text, min, every, 3, &cache_for(syntax, 0, &text), &mut |segments, trees| {
                assert_eq!(segments.len(), trees.len());
                for (segment, tree) in segments.iter().zip(trees) {
                    visited.push((segment.range.clone(), tree_summary(tree)));
                }
            })
            .unwrap_or_else(|e| panic!("{e}"));
            let expected = summary(&text, &one_by_one(syntax, &text, min, every));
            prop_assert_eq!(summary(&text, &parallel), expected.clone());
            let seen: Vec<_> = expected.into_iter().map(|(range, _, _, _, tree)| (range, tree)).collect();
            if syntax.has_trees() {
                prop_assert_eq!(visited, seen);
            }
        }
    }

    #[test]
    fn an_edit_of_manchester_reads_less_than_the_least_segment_of_the_others() {
        set_segmenting(MIN, EVERY);
        let syntax = SegmentSyntax::Manchester;
        let old = Text::new(
            &String::from_utf8(testkit::entry("pizza/pizza.omn").read())
                .unwrap_or_else(|e| panic!("{e}")),
        );
        let segments = parse(syntax, &old).unwrap_or_else(|e| panic!("{e}"));
        let at = old.floor_char_boundary(old.len() / 2);
        let new = old.edited(at..at, "x");
        READ_BYTES.with(|r| r.set(0));
        edit(syntax, &segments, &old, &new, at..at, 1).unwrap_or_else(|e| panic!("{e}"));
        let read = READ_BYTES.with(Cell::get);
        assert!(read < MIN / 2, "{read} bytes read");
    }

    #[test]
    fn an_edit_of_rdf_xml_keeps_the_parts_after_it() {
        set_segmenting(MIN, EVERY);
        let syntax = SegmentSyntax::RdfXml;
        let old = Text::new(
            &String::from_utf8(testkit::entry("fetched/pizza/pizza.owl").read())
                .unwrap_or_else(|e| panic!("{e}")),
        );
        let (min, every) = (2000, 1);
        let segments = parse_with(
            &old,
            min,
            every,
            1,
            &cache_for(syntax, 0, &old),
            &mut |_, _| {},
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(segments.len() > 4, "{} segments", segments.len());
        let at = segments[1].range.start + 100;
        let at = (at..old.len())
            .find(|&i| old.byte(i - 1) == Some(b'>') && old.byte(i) == Some(b'\n'))
            .unwrap_or_else(|| panic!("no line end after {at}"));
        let new = old.edited(at..at, "\n");
        set_segmenting(min, every);
        let edited =
            edit(syntax, &segments, &old, &new, at..at, 1).unwrap_or_else(|e| panic!("{e}"));
        let tail = 3;
        for (moved, kept) in edited.iter().rev().zip(segments.iter().rev()).take(tail) {
            assert_eq!(moved.range.start, kept.range.start + 1);
            let (Some(moved), Some(kept)) = (&moved.xml, &kept.xml) else {
                panic!("a segment of RDF/XML without its part");
            };
            assert!(Arc::ptr_eq(moved, kept));
        }
    }

    /// An RDF/XML text of `n` node elements whose root declares `ex:`, `é:` and `unused:`; `ex:` and `é:` are used in
    /// a few of them, `ex:` also in the last. With a BOM and CRLF if `windows`, without the end tag of the root unless
    /// `closed`.
    fn namespaced_xml(n: usize, windows: bool, closed: bool) -> String {
        let eol = if windows { "\r\n" } else { "\n" };
        let mut text = format!(
            "{}<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:ex=\"http://e/x#\" \
             xmlns:é=\"http://e/é#\" xmlns:unused=\"http://e/u#\">{eol}",
            if windows { "\u{feff}" } else { "" }
        );
        for i in 0..n {
            let element = match i % 100 {
                _ if i + 1 == n => "ex:Thing",
                50 => "ex:Thing",
                70 => "é:Thing",
                _ => "rdf:Description",
            };
            text.push_str(&format!("  <{element} rdf:about=\"#C{i}\"/>{eol}"));
        }
        if closed {
            text.push_str(&format!("</rdf:RDF>{eol}"));
        }
        text
    }

    // An edit of the root start tag reads again only the segments whose text has a prefix whose namespace came,
    // went or changed; the others move. A change of anything else of the head, or a segment read anew with an error,
    // reads the whole text. Either way the segments are those of a fresh parse.
    #[test]
    fn an_edit_of_a_namespace_reads_only_the_segments_that_write_its_prefix() {
        let syntax = SegmentSyntax::RdfXml;
        // Cuts by hash, so that cuts after an edit that moves them meet the old ones again.
        let (min, every) = (200, 4);
        set_segmenting(min, every);
        let ex = " xmlns:ex=\"http://e/x#\"";
        let unused = " xmlns:unused=\"http://e/u#\"";
        let accented = " xmlns:é=\"http://e/é#\"";
        let rdf = " xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"";
        let into_body = format!("{unused}>");
        let into_body_to = format!("{unused} >");
        // At most this many segments read anew; `None`: all of them.
        let edits: &[(&str, &str, Option<usize>)] = &[
            (unused, " xmlns:unused=\"http://e/v#\"", Some(2)),
            (unused, "", Some(2)),
            (ex, " xmlns:ex=\"http://e/y#\"", Some(9)),
            (ex, "", Some(9)),
            (accented, " xmlns:é=\"http://e/è#\"", Some(8)),
            (rdf, " xmlns:rdf=\"http://e/r#\"", None),
            (unused, " xml:lang=\"en\"", None),
            (&into_body, &into_body_to, Some(2)),
        ];
        for (n, windows, closed) in [
            (400, false, true),
            (400, true, true),
            (400, false, false),
            (2, false, true),
        ] {
            let old = Text::new(&namespaced_xml(n, windows, closed));
            let segments = parse(syntax, &old).unwrap_or_else(|e| panic!("{e}"));
            assert!(n < 10 || segments.len() > 40, "{} segments", segments.len());
            for &(from, to, most) in edits {
                let case =
                    format!("{n} elements, windows {windows}, closed {closed}: {from:?} → {to:?}");
                let at = old
                    .to_string()
                    .find(from)
                    .unwrap_or_else(|| panic!("{case}: not found"));
                let range = at..at + from.len();
                let new = old.edited(range.clone(), to);
                let edited = edit(syntax, &segments, &old, &new, range, to.len())
                    .unwrap_or_else(|e| panic!("{e}"));
                // The segments read anew have parts of their own; the moved ones share the old parts.
                let read = edited
                    .iter()
                    .filter(|s| {
                        !segments.iter().any(|o| match (&s.xml, &o.xml) {
                            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                            _ => false,
                        })
                    })
                    .count();
                // Without the end tag of the root, the last segment has an error and writes `ex:`.
                let most = most.filter(|_| closed || !from.contains("xmlns:ex"));
                match most {
                    Some(most) => assert!(read <= most, "{case}: {read} segments read"),
                    None => assert_eq!(read, edited.len(), "{case}"),
                }
                let fresh = parse_with(
                    &new,
                    min,
                    every,
                    1,
                    &cache_for(syntax, usize::MAX, &new),
                    &mut |_, _| {},
                )
                .unwrap_or_else(|e| panic!("{e}"));
                assert_eq!(summary(&new, &edited), summary(&new, &fresh), "{case}");
                assert_eq!(
                    head_of(&edited).map(|h| format!("{:?}", h.namespaces)),
                    head_of(&fresh).map(|h| format!("{:?}", h.namespaces)),
                    "{case}"
                );
            }
        }
        set_segmenting(MIN, EVERY);
    }

    #[test]
    fn a_run_of_lines_that_never_hash_to_a_cut_is_still_cut() {
        let line = ":s :p :o .";
        let every = 1_000_003;
        assert!(!hashes_to_a_cut(line, every));
        let text = Text::new(&format!("{line}\n").repeat(4000));
        let min = 1000;
        for segments in [
            one_by_one(SegmentSyntax::Turtle, &text, min, every),
            parse_with(
                &text,
                min,
                every,
                3,
                &turtle_cache(usize::MAX),
                &mut |_, _| {},
            )
            .unwrap_or_else(|e| panic!("{e}")),
        ] {
            assert!(segments.len() > 1);
            assert!(
                segments
                    .iter()
                    .all(|s| s.range.len() <= MAX_PER_MIN * min + line.len() + 1),
                "{:?}",
                segments.iter().map(|s| s.range.len()).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn cutting_ahead_on_threads_finds_the_cuts_one_after_the_other_finds() {
        let mut turtle = String::new();
        let mut xml = String::from(
            "<?xml version=\"1.0\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
             xmlns:owl=\"http://www.w3.org/2002/07/owl#\">\n",
        );
        for i in 0..100_000 {
            match i % 5 {
                0 => turtle.push_str(&format!(":s{i} :p \"é😀\" ;\n")),
                1 => turtle.push_str("    :q :o .\r\n"),
                2 => turtle.push_str("# note\n"),
                3 => turtle.push_str(&format!("<http://example.org/{i}> a :C .\n")),
                _ => turtle.push('\n'),
            }
            match i % 3 {
                0 => xml.push_str(&format!("    <owl:Class rdf:about=\"#é😀{i}\">\r\n")),
                1 => xml.push_str("        <rdf:type rdf:resource=\"#T\"/>\n"),
                _ => xml.push_str("    </owl:Class>\n"),
            }
        }
        xml.push_str("</rdf:RDF>\n");
        for (syntax, raw) in [
            (SegmentSyntax::Turtle, turtle),
            (SegmentSyntax::RdfXml, xml),
        ] {
            let text = Text::new(&raw);
            // Large enough that the windows of the larger `min` are read in pieces on several threads.
            assert!(text.len() > 16 * PIECE);
            let cache = cache_for(syntax, usize::MAX, &text);
            for every in [4, 1_000_003] {
                for min in [0, 1, 300, 5000, 20_000] {
                    // Line starts, and one inside a line.
                    let starts = [
                        0,
                        text.line_start(raw.len() / 3),
                        raw.len() / 2 + 3,
                        raw.len() - 50,
                        raw.len(),
                    ];
                    for start in starts {
                        let want = 40;
                        let mut by_one = Vec::new();
                        let mut at = start;
                        while by_one.len() < want && (at < text.len() || by_one.is_empty()) {
                            let end = next_cut(
                                &cache,
                                &text,
                                at,
                                at.saturating_add(min.max(1)),
                                min,
                                every,
                            );
                            by_one.push(at..end);
                            at = end;
                        }
                        for threads in [1, 4] {
                            assert_eq!(
                                cut_ahead(&cache, &text, start, min, every, threads, want),
                                by_one,
                                "{syntax:?}, every {every}, min {min}, start {start}, threads {threads}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn parallel_cutting_of_empty_and_tiny_text() {
        for text in ["", "\n", ":a :b :c .", ":a :b :c .\n:d :e [ ."] {
            let text = Text::new(text);
            for threads in [1, 2, 5] {
                let parallel = parse_with(
                    &text,
                    0,
                    1,
                    threads,
                    &turtle_cache(usize::MAX),
                    &mut |_, _| {},
                )
                .unwrap_or_else(|e| panic!("{e}"));
                assert_eq!(
                    summary(&text, &parallel),
                    summary(&text, &one_by_one(SegmentSyntax::Turtle, &text, 0, 1))
                );
            }
        }
    }

    /// A text of many statements, cut into many segments.
    fn statements(n: usize) -> Text {
        Text::new(
            &(0..n)
                .map(|i| format!(":s{i} :p [ :q \"{i}\" ] .\n"))
                .collect::<String>(),
        )
    }

    /// The estimated size of the tree of a segment of Turtle of `range`.
    fn estimate(range: &Range<usize>) -> usize {
        SegmentSyntax::Turtle.estimate(range)
    }

    #[test]
    fn moving_turtle_segments_keeps_their_trees_and_positions() {
        set_segmenting(1, 1);
        let text = statements(8);
        let segments = parse(SegmentSyntax::Turtle, &text).unwrap();
        assert_eq!(segments.len(), 8);

        let insert = "# 😀\r\n";
        let new = text.edited(0..0, insert);
        let edited = edit(
            SegmentSyntax::Turtle,
            &segments,
            &text,
            &new,
            0..0,
            insert.len(),
        )
        .unwrap();
        let fresh = parse(SegmentSyntax::Turtle, &new).unwrap();
        assert_eq!(edited.len(), fresh.len());
        for ((old, moved), expected) in segments[1..]
            .iter()
            .rev()
            .zip(edited.iter().rev())
            .zip(fresh.iter().rev())
        {
            let old_tree = old
                .kept_tree()
                .expect("the original snapshot keeps its tree");
            let tree = moved.kept_tree().expect("the shifted segment keeps a tree");
            let fresh_tree = expected.kept_tree().unwrap();
            let old_node = SegmentSyntax::Turtle
                .block_node(old_tree.root_node(), &old.blocks[0])
                .unwrap();
            let node = SegmentSyntax::Turtle
                .block_node(tree.root_node(), &moved.blocks[0])
                .unwrap();
            let fresh_node = SegmentSyntax::Turtle
                .block_node(fresh_tree.root_node(), &expected.blocks[0])
                .unwrap();

            assert_eq!(
                node.byte_range(),
                old_node.start_byte() + insert.len()..old_node.end_byte() + insert.len()
            );
            assert_eq!(node.byte_range(), fresh_node.byte_range());
            assert_eq!(node.start_position(), fresh_node.start_position());
            assert_eq!(node.end_position(), fresh_node.end_position());
            assert_eq!(node.to_sexp(), fresh_node.to_sexp());
            assert_eq!(tree.included_ranges(), fresh_tree.included_ranges());
        }
    }

    #[test]
    fn tree_cache_stays_within_its_budget() {
        let text = statements(400);
        let budget = estimate(&(0..20 * 64));
        let cache = turtle_cache(budget);
        let segments =
            parse_with(&text, 64, 1, 4, &cache, &mut |_, _| {}).unwrap_or_else(|e| panic!("{e}"));
        assert!(segments.len() > 40, "{} segments", segments.len());
        let largest = segments
            .iter()
            .map(|s| estimate(&s.range))
            .max()
            .unwrap_or(0);
        assert!(
            cache.size() <= budget + largest,
            "{} > {budget}",
            cache.size()
        );
        for segment in &segments {
            segment.tree(&text).unwrap_or_else(|e| panic!("{e}"));
            assert!(
                cache.size() <= budget + largest,
                "{} > {budget}",
                cache.size()
            );
        }
        let kept = segments.iter().filter(|s| s.has_tree()).count();
        assert!(kept < segments.len(), "all {kept} trees kept");
    }

    #[test]
    fn dropped_tree_is_parsed_again_alike() {
        let text = statements(200);
        let kept = parse_with(&text, 64, 1, 2, &turtle_cache(usize::MAX), &mut |_, _| {})
            .unwrap_or_else(|e| panic!("{e}"));
        let dropping = parse_with(&text, 64, 1, 2, &turtle_cache(0), &mut |_, _| {})
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!dropping[0].has_tree());
        assert_eq!(summary(&text, &dropping), summary(&text, &kept));
    }

    #[test]
    fn held_tree_outlives_its_eviction() {
        let text = statements(200);
        let segments = parse_with(&text, 64, 1, 1, &turtle_cache(0), &mut |_, _| {})
            .unwrap_or_else(|e| panic!("{e}"));
        let held = segments[0].tree(&text).unwrap_or_else(|e| panic!("{e}"));
        let before = held.root_node().to_sexp();
        for segment in &segments[1..] {
            segment.tree(&text).unwrap_or_else(|e| panic!("{e}"));
        }
        assert!(!segments[0].has_tree());
        assert_eq!(held.root_node().to_sexp(), before);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        // After any edits, also into text with errors, the segments with their trees are those of a fresh parse:
        // a tree the cache dropped is parsed again as it was.
        #[test]
        fn edited_segments_equal_a_fresh_parse(
            (syntax, path) in prop::sample::select(FILES),
            edits in prop::collection::vec(
                (any::<usize>(), 0usize..12, prop::sample::select(BREAKS)),
                1..6,
            ),
            min in 0usize..600,
            every in prop_oneof![1u64..4, Just(1_000_003)],
        ) {
            set_segmenting(min, every);
            let min = syntax.least_size(min);
            let text = String::from_utf8(testkit::entry(path).read()).unwrap_or_else(|e| panic!("{e}"));
            let mut text = Text::new(&text);
            let mut segments = parse_with(&text, min, every, 1, &cache_for(syntax, usize::MAX, &text), &mut |_, _| {})
                .unwrap_or_else(|e| panic!("{e}"));
            for (at, delete, insert) in edits {
                let start = text.floor_char_boundary(at % (text.len() + 1));
                let end = text.floor_char_boundary((start + delete).min(text.len()));
                let new = text.edited(start..end, insert);
                segments = edit(syntax, &segments, &text, &new, start..end, insert.len())
                    .unwrap_or_else(|e| panic!("{e}"));
                text = new;
                let fresh = parse_with(&text, min, every, 1, &cache_for(syntax, usize::MAX, &text), &mut |_, _| {})
                    .unwrap_or_else(|e| panic!("{e}"));
                prop_assert_eq!(summary(&text, &segments), summary(&text, &fresh));
            }
        }
    }

    /// The estimated sizes of the trees the slots of `segments` hold.
    fn held_size(segments: &[Segment]) -> usize {
        segments
            .iter()
            .filter(|s| s.has_tree())
            .map(|s| estimate(&s.range))
            .sum()
    }

    #[test]
    fn cache_counts_the_trees_it_holds_under_concurrent_use() {
        let text = statements(400);
        let cache = turtle_cache(estimate(&(0..10 * 64)));
        let segments =
            parse_with(&text, 64, 1, 4, &cache, &mut |_, _| {}).unwrap_or_else(|e| panic!("{e}"));
        std::thread::scope(|scope| {
            for first in 0..4 {
                let (text, segments) = (&text, &segments);
                scope.spawn(move || {
                    for _ in 0..20 {
                        for segment in segments.iter().skip(first).step_by(3) {
                            segment.tree(text).unwrap_or_else(|e| panic!("{e}"));
                            segment.kept_tree();
                        }
                    }
                });
            }
        });
        assert_eq!(cache.size(), held_size(&segments));
    }

    /// What a view and the writers see of `tree`: blocks, highlights, folds, errors and prefix declarations.
    fn seen(tree: &crate::SyntaxTree) -> String {
        format!(
            "{:?}\n{:?}\n{:?}\n{:?}\n{:?}",
            tree.blocks(),
            tree.highlights().unwrap_or_else(|e| panic!("{e}")),
            tree.folds().unwrap_or_else(|e| panic!("{e}")),
            tree.errors(),
            tree.prefixes(),
        )
    }

    #[test]
    fn in_small_segments_a_text_is_seen_as_in_one_tree() {
        for (syntax, path) in FILES {
            let text =
                String::from_utf8(testkit::entry(path).read()).unwrap_or_else(|e| panic!("{e}"));
            let language = syntax.language();
            set_segmenting(usize::MAX, 1);
            let whole = crate::parse(language, text.clone()).unwrap_or_else(|e| panic!("{e}"));
            set_segmenting(0, 1);
            let segmented = crate::parse(language, text).unwrap_or_else(|e| panic!("{e}"));
            set_segmenting(MIN, EVERY);
            assert_eq!(whole.segments().len(), 1, "{path}");
            assert!(segmented.segments().len() > 2, "{path}");
            assert_eq!(seen(&segmented), seen(&whole), "{path}");
        }
    }

    /// Texts with a literal whose lines look like blocks, with blocks after it.
    const BLOCKS_IN_LITERALS: &[(SegmentSyntax, &str)] = &[
        (
            SegmentSyntax::Manchester,
            "Prefix: : <http://e/>\nPrefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>\nOntology: <http://e/o>\n\
             AnnotationProperty: rdfs:comment\nClass: :A\n    Annotations: rdfs:comment \"Example \\\" of:\n\
             Class: Pizza\n    SubClassOf: Food\nClass: Base\n    SubClassOf: Food\nClass: Topping\n\"\n\
             Class: :B\n    SubClassOf: :A\nClass: :C\n",
        ),
        (
            SegmentSyntax::Functional,
            "Prefix(:=<http://e/>)\nPrefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nOntology(<http://e/o>\n\
             Declaration(Class(:A))\nAnnotationAssertion(rdfs:comment :A \"Example \\\" of:\n\
             Declaration(Class(:Pizza))\nSubClassOf(:Pizza :Food)\nSubClassOf(:Base :Food)\n\")\n\
             Declaration(Class(:B))\nSubClassOf(:B :A)\n)\n",
        ),
        (
            SegmentSyntax::Turtle,
            "@prefix : <http://e/> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n:A a :C .\n\
             :A rdfs:comment \"\"\"Example \" of:\n:Pizza a :C .\n:Pizza rdfs:subClassOf :Food .\n:Base a :C .\n\"\"\" .\n\
             :B a :C .\n:B rdfs:subClassOf :A .\n",
        ),
    ];

    #[test]
    fn no_segment_ends_in_a_literal_whose_lines_look_like_blocks() {
        for (syntax, text) in BLOCKS_IN_LITERALS {
            let language = syntax.language();
            set_segmenting(usize::MAX, 1);
            let whole =
                crate::parse(language, (*text).to_owned()).unwrap_or_else(|e| panic!("{e}"));
            set_segmenting(0, 1);
            let segmented =
                crate::parse(language, (*text).to_owned()).unwrap_or_else(|e| panic!("{e}"));
            set_segmenting(MIN, EVERY);
            assert!(segmented.segments().len() > 2, "{syntax:?}");
            let ends: Vec<&str> = segmented
                .segments()
                .iter()
                .map(|s| &text[s.range.clone()])
                .collect();
            assert_eq!(seen(&segmented), seen(&whole), "{syntax:?}: {ends:#?}");
        }
    }

    // A segment that comes to end the text, or no longer does, is parsed in another wrapper; reusing its old tree
    // gives the tree of a fresh parse, as tree-sitter parses again what the changed included ranges cover.
    #[test]
    fn functional_segment_that_comes_to_end_the_text_is_parsed_anew() {
        let text = "Prefix(:=<http://e/>)\nOntology(<http://o>\nDeclaration(Class(:A))\n\
                    Declaration(Class(:B))\nSubClassOf(:A :B)\n)\n";
        set_segmenting(0, 1);
        let syntax = SegmentSyntax::Functional;
        let parse = |text: &Text| {
            parse_with(
                text,
                0,
                1,
                1,
                &cache_for(syntax, usize::MAX, text),
                &mut |_, _| {},
            )
            .unwrap_or_else(|e| panic!("{e}"))
        };
        let start = Text::new(text);
        let segments = parse(&start);
        assert!(segments.len() > 3, "{} segments", segments.len());
        let mut edits: Vec<(Range<usize>, &str)> = segments
            .iter()
            .map(|s| s.range.end..start.len())
            .map(|tail| (tail, ""))
            .collect();
        edits.push((start.len()..start.len(), "Declaration(Class(:C))\n"));
        edits.push((start.len() - 2..start.len(), "Declaration(Class(:C))\n"));
        for (range, insert) in edits {
            let new = start.edited(range.clone(), insert);
            let edited = edit(syntax, &segments, &start, &new, range.clone(), insert.len())
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                summary(&new, &edited),
                summary(&new, &parse(&new)),
                "{range:?} {insert:?}"
            );
            // And back: the segment that ended the text no longer does.
            let back = edit(
                syntax,
                &edited,
                &new,
                &start,
                range.start..range.start + insert.len(),
                range.len(),
            )
            .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                summary(&start, &back),
                summary(&start, &segments),
                "{range:?} {insert:?}"
            );
        }
        set_segmenting(MIN, EVERY);
    }

    // The Manchester grammar is ambiguous (`p only D`: an object or a data property); a segment parsed again after an
    // edit, even one that changes nothing, has the tree of a fresh parse.
    #[test]
    fn manchester_segment_parsed_again_equals_a_fresh_parse() {
        let syntax = SegmentSyntax::Manchester;
        let text = String::from_utf8(testkit::entry("pizza/pizza.omn").read())
            .unwrap_or_else(|e| panic!("{e}"));
        let text = Text::new(&text);
        set_segmenting(0, 3);
        let parse = || {
            parse_with(
                &text,
                0,
                3,
                1,
                &cache_for(syntax, usize::MAX, &text),
                &mut |_, _| {},
            )
            .unwrap_or_else(|e| panic!("{e}"))
        };
        let fresh = parse();
        for segment in &fresh {
            let at = segment.range.start + 1;
            let edited =
                edit(syntax, &parse(), &text, &text, at..at, 0).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(summary(&text, &edited), summary(&text, &fresh), "{at}");
        }
        set_segmenting(MIN, EVERY);
    }

    /// RDF/XML texts with what a part of one must read as the whole does: a prolog with a declaration, a DOCTYPE
    /// with an entity and a BOM, CRLF and characters beyond U+FFFF, `rdf:nodeID`s shared across node elements, a
    /// repeated `rdf:ID`; a root that is a node element, an empty root with an epilog, an unclosed root, a wrong end
    /// tag, text after the root.
    const XML_TEXTS: &[&str] = &[
        "\u{FEFF}<?xml version=\"1.0\"?>\r\n<!DOCTYPE rdf:RDF [<!ENTITY ex \"http://e/x#\">]>\r\n\
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:ex=\"http://e/x#\" \
         xml:base=\"http://e/x\">\r\n\
         <rdf:Description rdf:about=\"&ex;A\">\r\n  <ex:p rdf:nodeID=\"n\"/>\r\n</rdf:Description>\r\n\
         <rdf:Description rdf:nodeID=\"n\">\r\n  <ex:q>\u{1F600}</ex:q>\r\n</rdf:Description>\r\n\
         <rdf:Description rdf:ID=\"R\"/>\r\n<rdf:Description rdf:ID=\"R\"/>\r\n\
         <rdf:Description rdf:about=\"#B\">\r\n  <ex:r rdf:resource=\"#A\"/>\r\n</rdf:Description>\r\n\
         </rdf:RDF>\r\n<!-- end -->\r\n",
        "<ex:C xmlns:ex=\"http://e/x#\" xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
         rdf:about=\"http://e/x#C\">\n<ex:p>1</ex:p>\n</ex:C>\n",
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"/>\n<!-- c -->\n",
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
         <rdf:Description rdf:about=\"#A\"/>\n<rdf:Description rdf:about=\"#B\"/>\n",
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
         <rdf:Description rdf:about=\"#A\"/>\n<rdf:Description rdf:about=\"#B\">\n</rdf:Wrong>\n\
         <rdf:Description rdf:about=\"#C\"/>\n</rdf:RDF>\n",
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
         <rdf:Description rdf:about=\"#A\"/>\n</rdf:RDF>\n<rdf:Description rdf:about=\"#B\"/>\n",
    ];

    /// What a reading of an RDF/XML text must agree on: node elements, end of the root, error, repeated `rdf:ID`s.
    fn xml_summary(index: &XmlIndex) -> String {
        format!(
            "{:?}\n{:?}\n{:?}\n{:?}",
            index.blocks().iter().collect::<Vec<_>>(),
            index.end,
            index.error.as_ref().map(|e| (e.offset, &e.problem)),
            index.repeated_ids().collect::<Vec<_>>()
        )
    }

    /// Insertions that break or end XML markup.
    const XML_BREAKS: &[&str] = &[
        "",
        "<",
        ">",
        "/",
        "\"",
        "</x>",
        "\n<a/>\n",
        "<!--",
        "-->",
        "\u{1F600}",
    ];

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        // An RDF/XML text in segments, also after edits that break it or that change its head, reads as reading it
        // in one part does.
        #[test]
        fn xml_segments_read_as_one_part(
            text in prop::sample::select(XML_TEXTS),
            edits in prop::collection::vec(
                (any::<usize>(), 0usize..8, prop::sample::select(XML_BREAKS)),
                0..4,
            ),
            min in 0usize..200,
            every in 1u64..3,
        ) {
            set_segmenting(min, every);
            let mut tree = crate::parse(SyntaxLanguage::RdfXml, text).unwrap_or_else(|e| panic!("{e}"));
            let mut text = text.to_owned();
            for (at, delete, insert) in edits {
                let mut start = at % (text.len() + 1);
                while !text.is_char_boundary(start) {
                    start -= 1;
                }
                let mut end = (start + delete).min(text.len());
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.replace_range(start..end, insert);
                tree = tree.edited(start..end, insert).unwrap_or_else(|e| panic!("{e}"));
                let segmented = tree.xml().map(xml_summary);
                prop_assert_eq!(segmented, Some(xml_summary(&XmlIndex::new(&text))), "{}", text);
            }
            let fresh = crate::parse(SyntaxLanguage::RdfXml, text.clone()).unwrap_or_else(|e| panic!("{e}"));
            prop_assert_eq!(fresh.xml().map(xml_summary), Some(xml_summary(&XmlIndex::new(&text))));
            set_segmenting(MIN, EVERY);
        }
    }

    // An error that no text after it removes ends the cutting: the segment with it goes on to the end of the text in
    // one reading, not one reading per later cut candidate.
    #[test]
    fn a_broken_xml_text_is_cut_in_few_readings() {
        let mut text =
            String::from("<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n");
        for i in 0..2000 {
            text.push_str(&format!("<rdf:Description rdf:about=\"#C{i}\"/>\n"));
            if i == 10 {
                text.push_str("</rdf:Wrong>\n");
            }
        }
        text.push_str("</rdf:RDF>\n");
        let text = Text::new(&text);
        READINGS.with(|r| r.set(0));
        let segments = one_by_one(SegmentSyntax::RdfXml, &text, 0, 1);
        let readings = READINGS.with(Cell::get);
        assert!(segments.len() < 20, "{} segments", segments.len());
        assert!(readings < 40, "{readings} readings");
    }
}
