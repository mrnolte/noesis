//! The blocks of a source text with stable ids: spans refer to a block by id and lie relative
//! to its start, so an edit moves no span outside the blocks it changes.
//!
//! The table is flat: an edit copies it and moves the blocks after the change (a few milliseconds for the largest
//! documents). Ids are ordered like the blocks, so a block is found by binary search and
//! comparing ids compares places in the text.
//!
//! The table also keeps a hash of each tile of the text, from a block's start to the next block's start (and of the
//! text before the first block): an edit hashes the tiles it changes, and the [`Fingerprint`] of the text folds the
//! tile hashes.

use std::hash::{DefaultHasher, Hasher};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::blocks::{Block, error_touches};
use crate::shift::{EditShape, Shifter, new_regions};
use crate::text::Text;

/// The id of a block, stable while the block is unchanged. Ids grow with the place in the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct BlockId(u64);

impl BlockId {
    /// The stable numeric id of the block.
    pub(crate) fn value(self) -> u64 {
        self.0
    }
}

/// The identity of one version of a block: a block gets a new serial whenever its text or the components it states
/// change, and no serial is given twice in the process. Its [`BlockId`] orders it and may come again for another block; what keeps results of a
/// block (caches, what changed between two texts) keys on the serial.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct BlockSerial(u64);

impl BlockSerial {
    /// A serial no block had before.
    fn fresh() -> BlockSerial {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        BlockSerial(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// The distance of neighbouring ids when they are numbered afresh.
const GAP: u64 = 1 << 32;
/// The largest distance of a new id from the block before it: repeated insertions after one another (typing
/// statements one after the other) use up the gap slowly.
const STEP: u64 = 1 << 20;

/// The blocks of a text, in text order, each with its id and the hash of its tile. Cloning is cheap.
#[derive(Clone, Debug, Default)]
pub(crate) struct BlockTable {
    blocks: Arc<Vec<Block>>,
    ids: Arc<Vec<BlockId>>,
    /// The version of each block.
    serials: Arc<Vec<BlockSerial>>,
    /// The hash of the text before the first block (all of it if there is none).
    head: u64,
    /// For each block, the hash of the text from its start to the next block's start (or the end).
    tiles: Arc<Vec<u64>>,
    /// For each block, the hash of its own text: equal blocks have equal hashes.
    hashes: Arc<Vec<u64>>,
}

/// A fingerprint of a text, to recognize it again without comparing it (dirty flag; undo of a written text
/// edit): its length and two polynomial hashes over 64-bit tile hashes. Equal text with the same block partition
/// has the same fingerprint. This is a non-cryptographic identity check; tile-hash collisions affect both hashes.
/// Kept up to date edit by edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fingerprint {
    len: usize,
    a: u64,
    b: u64,
}

/// The modulus of the fingerprint's hashes, 2^61 - 1, and its two bases.
const MODULUS: u64 = (1 << 61) - 1;
const BASE_A: u64 = 0x0a3c_59e1_f2b4_7d19 % MODULUS;
const BASE_B: u64 = 0x1d27_83c4_a95f_e063 % MODULUS;

fn mul_mod(x: u64, y: u64) -> u64 {
    ((u128::from(x) * u128::from(y)) % u128::from(MODULUS)) as u64
}

/// The hashes of the tile of `block` (from its start to `end`) and of the block alone, in one pass: the hash of the
/// block is the state of the hasher at its end.
fn tile_and_block_hash(text: &Text, block: &Range<usize>, end: usize) -> (u64, u64) {
    let mut hasher = DefaultHasher::new();
    for chunk in text.chunks_in(block.clone()) {
        hasher.write(chunk.as_bytes());
    }
    let own = hasher.finish();
    for chunk in text.chunks_in(block.end..end) {
        hasher.write(chunk.as_bytes());
    }
    (hasher.finish(), own)
}

/// The hash of one tile.
fn tile_hash(text: &Text, range: Range<usize>) -> u64 {
    // The hasher reads a stream: the chunks give the hash of the bytes in one piece.
    let mut hasher = DefaultHasher::new();
    for chunk in text.chunks_in(range) {
        hasher.write(chunk.as_bytes());
    }
    hasher.finish()
}

/// How the blocks of the old text became those of the new one: which stayed (moved, not changed) and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BlockDiff {
    /// For each old block, its index in the new text if no edit touched it and it is still a block there.
    pub(crate) old_to_new: Vec<Option<usize>>,
    /// For each new block, the old block it is, if it stayed.
    pub(crate) new_to_old: Vec<Option<usize>>,
    /// Whether the ids were numbered afresh: every id changed.
    pub(crate) renumbered: bool,
}

impl BlockDiff {
    /// The old blocks that changed or went.
    pub(crate) fn changed_old(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.old_to_new.len()).filter(|&i| self.old_to_new[i].is_none())
    }

    /// The new blocks that are new or changed.
    pub(crate) fn changed_new(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.new_to_old.len()).filter(|&i| self.new_to_old[i].is_none())
    }
}

impl BlockTable {
    /// The table of `blocks`, the blocks of `text`, numbered afresh.
    pub(crate) fn new(blocks: Vec<Block>, text: &Text) -> BlockTable {
        let ids = (0..blocks.len() as u64)
            .map(|i| BlockId((i + 1) * GAP))
            .collect();
        let head = tile_hash(
            text,
            0..blocks.first().map_or(text.len(), |b| b.range.start),
        );
        let (tiles, hashes) = (0..blocks.len())
            .map(|i| tile_and_block_hash(text, &blocks[i].range, tile(&blocks, i, text.len()).end))
            .unzip();
        let serials = blocks.iter().map(|_| BlockSerial::fresh()).collect();
        BlockTable {
            blocks: Arc::new(blocks),
            ids: Arc::new(ids),
            serials: Arc::new(serials),
            head,
            tiles: Arc::new(tiles),
            hashes: Arc::new(hashes),
        }
    }

    /// The fingerprint of the text of `len` bytes these blocks are of.
    pub(crate) fn fingerprint(&self, len: usize) -> Fingerprint {
        let mut a = 0;
        let mut b = 0;
        for hash in std::iter::once(&self.head).chain(self.tiles.iter()) {
            let hash = hash % MODULUS;
            a = (mul_mod(a, BASE_A) + hash) % MODULUS;
            b = (mul_mod(b, BASE_B) + hash) % MODULUS;
        }
        Fingerprint { len, a, b }
    }

    /// The blocks, in text order.
    pub(crate) fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The id of block `index`.
    pub(crate) fn id(&self, index: usize) -> Option<BlockId> {
        self.ids.get(index).copied()
    }

    /// The hash of the text of block `index`: blocks of equal text have equal hashes.
    pub(crate) fn hash(&self, index: usize) -> Option<u64> {
        self.hashes.get(index).copied()
    }

    /// The version of block `index`.
    pub(crate) fn serial(&self, index: usize) -> Option<BlockSerial> {
        self.serials.get(index).copied()
    }

    /// Makes the blocks `ids` new versions: their text stayed, but not what it says.
    pub(crate) fn renew(&mut self, ids: impl IntoIterator<Item = BlockId>) {
        for id in ids {
            if let Some(index) = self.index(id) {
                Arc::make_mut(&mut self.serials)[index] = BlockSerial::fresh();
            }
        }
    }

    /// The index of the block `id`, if it is in the table.
    pub(crate) fn index(&self, id: BlockId) -> Option<usize> {
        self.ids.binary_search(&id).ok()
    }

    /// The table of `text`, the text after `edits`, whose blocks are `new`: an old block that no edit touches, that
    /// is still a block where the edits moved it and that no changed syntax error (`errors`, see
    /// [`crate::blocks::changed_errors`]) touches keeps its id; the others get new ones between their neighbours.
    pub(crate) fn next(
        &self,
        new: Vec<Block>,
        edits: &[EditShape],
        errors: &[Range<usize>],
        text: &Text,
    ) -> (BlockTable, BlockDiff) {
        let diff = align(self.blocks(), &new, edits, errors);
        let (head, tiles, hashes) = self.tiles_after(&new, &diff, edits, text);
        // A block that stayed keeps its version, also when the ids are numbered afresh.
        let serials: Arc<Vec<BlockSerial>> = Arc::new(
            diff.new_to_old
                .iter()
                .map(|old| old.map_or_else(BlockSerial::fresh, |old| self.serials[old]))
                .collect(),
        );
        let mut ids: Vec<BlockId> = Vec::with_capacity(new.len());
        let mut i = 0;
        while i < new.len() {
            if let Some(old) = diff.new_to_old[i] {
                ids.push(self.ids[old]);
                i += 1;
                continue;
            }
            // A run of new blocks between two kept ones.
            let end = (i..new.len())
                .find(|&j| diff.new_to_old[j].is_some())
                .unwrap_or(new.len());
            let low = ids.last().map_or(0, |id| id.0);
            let high = diff
                .new_to_old
                .get(end)
                .copied()
                .flatten()
                .map_or(u64::MAX, |old| self.ids[old].0);
            let count = (end - i) as u64;
            let step = (high - low) / (count + 1);
            if step == 0 {
                let ids = (0..new.len() as u64)
                    .map(|i| BlockId((i + 1) * GAP))
                    .collect();
                return (
                    BlockTable {
                        blocks: Arc::new(new),
                        ids: Arc::new(ids),
                        serials,
                        head,
                        tiles: Arc::new(tiles),
                        hashes: Arc::new(hashes),
                    },
                    BlockDiff {
                        renumbered: true,
                        ..diff
                    },
                );
            }
            let step = step.min(STEP);
            ids.extend((1..=count).map(|n| BlockId(low + n * step)));
            i = end;
        }
        (
            BlockTable {
                blocks: Arc::new(new),
                ids: Arc::new(ids),
                serials,
                head,
                tiles: Arc::new(tiles),
                hashes: Arc::new(hashes),
            },
            diff,
        )
    }

    /// The tile hashes of `text` with the blocks `new`, and the hashes of the blocks: a tile whose block and next
    /// block stayed and that no edit reaches keeps its hashes; the others are hashed.
    fn tiles_after(
        &self,
        new: &[Block],
        diff: &BlockDiff,
        edits: &[EditShape],
        text: &Text,
    ) -> (u64, Vec<u64>, Vec<u64>) {
        let regions = new_regions(edits);
        let reached = |tile: &Range<usize>| {
            regions
                .iter()
                .any(|r| r.start <= tile.end && tile.start <= r.end)
        };
        let old_len = self.blocks.len();
        let head_range = 0..new.first().map_or(text.len(), |b| b.range.start);
        let head = if !new.is_empty() && diff.new_to_old[0] == Some(0) && !reached(&head_range) {
            self.head
        } else {
            tile_hash(text, head_range)
        };
        let (tiles, hashes) = (0..new.len())
            .map(|i| {
                let range = tile(new, i, text.len());
                let kept = diff.new_to_old[i].filter(|&old| {
                    let next_kept = if i + 1 == new.len() {
                        old + 1 == old_len
                    } else {
                        diff.new_to_old[i + 1] == Some(old + 1)
                    };
                    next_kept && !reached(&range)
                });
                match kept {
                    Some(old) => (self.tiles[old], self.hashes[old]),
                    None => tile_and_block_hash(text, &new[i].range, range.end),
                }
            })
            .unzip();
        (head, tiles, hashes)
    }
}

/// The tile of block `i` among `blocks` in a text of `len` bytes.
fn tile(blocks: &[Block], i: usize, len: usize) -> Range<usize> {
    blocks[i].range.start..blocks.get(i + 1).map_or(len, |b| b.range.start)
}

/// Which old blocks stay, and where they are among `new`; one pass over both lists. A block that a changed syntax
/// error (`errors`, in the new text) touches does not stay: whether it reads changed.
fn align(old: &[Block], new: &[Block], edits: &[EditShape], errors: &[Range<usize>]) -> BlockDiff {
    let mut old_to_new = vec![None; old.len()];
    let mut new_to_old = vec![None; new.len()];
    let mut shifter = Shifter::new(edits);
    let mut j = 0;
    for (i, block) in old.iter().enumerate() {
        // The edits wholly before the block move it (an insertion at its start too).
        let delta = shifter.before(block.range.start);
        let touched = shifter
            .ahead()
            .iter()
            .take_while(|edit| edit.range.start < block.range.end)
            .any(|edit| edit.changes(&block.range));
        if touched {
            continue;
        }
        let moved = |r: &Range<usize>| delta.apply_range(r);
        // Changed errors are few (those of an edit's region), so each block looks at all of them.
        if errors
            .iter()
            .any(|e| error_touches(e, &moved(&block.range)))
        {
            continue;
        }
        let start = moved(&block.range).start;
        while j < new.len() && new[j].range.start < start {
            j += 1;
        }
        if let Some(candidate) = new.get(j)
            && candidate.kind == block.kind
            && candidate.range == moved(&block.range)
            && candidate.subject == block.subject.as_ref().map(moved)
        {
            old_to_new[i] = Some(j);
            new_to_old[j] = Some(i);
            j += 1;
        }
    }
    BlockDiff {
        old_to_new,
        new_to_old,
        renumbered: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::BlockKind;

    fn shape(range: Range<usize>, len: usize) -> EditShape {
        EditShape { range, len }
    }

    /// A text long enough for the blocks of the tests.
    fn text() -> Text {
        Text::new(&"x".repeat(2000))
    }

    #[test]
    fn tile_hash_does_not_depend_on_chunks() {
        // A long text is a rope of many chunks; its tiles hash as if in one piece.
        let raw: String = (0..20_000)
            .map(|i| char::from(b"abcdefghijklmnopqrstuvwxyz"[i % 26]))
            .collect();
        let text = Text::new(&raw);
        assert!(text.chunks().count() > 1);
        let mut whole = DefaultHasher::new();
        whole.write(&raw.as_bytes()[100..15_000]);
        assert_eq!(tile_hash(&text, 100..15_000), whole.finish());
    }

    fn block(start: usize, end: usize) -> Block {
        Block {
            kind: BlockKind::Statement,
            range: start..end,
            subject: Some(start..start + 1),
        }
    }

    #[test]
    fn untouched_blocks_keep_their_ids() {
        let table = BlockTable::new(vec![block(0, 10), block(12, 20), block(22, 30)], &text());
        // Two bytes inserted into the middle block.
        let (next, diff) = table.next(
            vec![block(0, 10), block(12, 22), block(24, 32)],
            &[shape(15..15, 2)],
            &[],
            &text(),
        );
        assert_eq!(diff.old_to_new, vec![Some(0), None, Some(2)]);
        assert_eq!(diff.changed_new().collect::<Vec<_>>(), vec![1]);
        assert_eq!(next.id(0), table.id(0));
        assert_eq!(next.id(2), table.id(2));
        assert_ne!(next.id(1), table.id(1));
        assert!(next.id(0) < next.id(1) && next.id(1) < next.id(2));
        assert_eq!(next.index(next.id(2).unwrap()), Some(2));
    }

    #[test]
    fn a_block_keeps_its_serial_until_it_changes() {
        let table = BlockTable::new(vec![block(0, 10), block(12, 20), block(22, 30)], &text());
        // The middle block changes twice; the first stays, the last moves.
        let (once, _) = table.next(
            vec![block(0, 10), block(12, 22), block(24, 32)],
            &[shape(15..15, 2)],
            &[],
            &text(),
        );
        let (twice, _) = once.next(
            vec![block(0, 10), block(12, 24), block(26, 34)],
            &[shape(15..15, 2)],
            &[],
            &text(),
        );
        assert_eq!(twice.serial(0), table.serial(0));
        assert_eq!(twice.serial(2), table.serial(2));
        let middle = [table.serial(1), once.serial(1), twice.serial(1)];
        assert!(middle[0] != middle[1] && middle[1] != middle[2] && middle[0] != middle[2]);
    }

    #[test]
    fn an_edit_of_equal_length_changes_its_block() {
        let table = BlockTable::new(vec![block(0, 10), block(12, 20)], &text());
        let (_, diff) = table.next(
            vec![block(0, 10), block(12, 20)],
            &[shape(14..16, 2)],
            &[],
            &text(),
        );
        assert_eq!(diff.old_to_new, vec![Some(0), None]);
    }

    #[test]
    fn block_a_changed_error_touches_changes() {
        let table = BlockTable::new(vec![block(0, 10), block(12, 20), block(22, 30)], &text());
        // An edit in the last block whose error reaches back over the middle one.
        let (_, diff) = table.next(
            vec![block(0, 10), block(12, 20), block(22, 31)],
            &[shape(25..25, 1)],
            std::slice::from_ref(&(14..31)),
            &text(),
        );
        assert_eq!(diff.old_to_new, vec![Some(0), None, None]);
    }

    #[test]
    fn insertion_between_blocks_moves_the_one_after() {
        let table = BlockTable::new(vec![block(0, 10), block(12, 20)], &text());
        // Inserted at the start of the second block, and at the end of the first one: neither is touched.
        let (_, diff) = table.next(
            vec![block(0, 10), block(15, 23)],
            &[shape(12..12, 3)],
            &[],
            &text(),
        );
        assert_eq!(diff.old_to_new, vec![Some(0), Some(1)]);
        let (_, diff) = table.next(
            vec![block(0, 10), block(15, 23)],
            &[shape(10..10, 3)],
            &[],
            &text(),
        );
        assert_eq!(diff.old_to_new, vec![Some(0), Some(1)]);
    }

    #[test]
    fn block_ids_renumber_when_gap_is_exhausted() {
        let mut table = BlockTable::new(vec![block(0, 1), block(1000, 1001)], &text());
        let mut renumbered = false;
        // Insert a block right after the first one, again and again: each takes half of what is left between the
        // first block and the one inserted before.
        for _ in 0..200 {
            let mut blocks = vec![block(0, 1), block(2, 3)];
            blocks.extend(table.blocks()[1..].iter().map(|b| Block {
                range: b.range.start + 3..b.range.end + 3,
                subject: b.subject.clone().map(|s| s.start + 3..s.end + 3),
                ..b.clone()
            }));
            let last = table.serial(table.blocks().len() - 1);
            let (next, diff) = table.next(blocks, &[shape(1..1, 3)], &[], &text());
            renumbered |= diff.renumbered;
            // Numbered afresh or not, a block that stayed is the same version.
            assert_eq!(next.serial(next.blocks().len() - 1), last);
            let ids: Vec<_> = (0..next.blocks().len())
                .map(|i| next.id(i).unwrap())
                .collect();
            assert!(ids.windows(2).all(|w| w[0] < w[1]), "ids out of order");
            table = next;
        }
        assert!(renumbered, "the gap never ran out");
    }
}
