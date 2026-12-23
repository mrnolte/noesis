//! Where a text has `\r\n`: the offsets of their carriage returns, which the editor counts as one position with
//! their line feed. Kept in runs that texts share until an edit reaches them; an edit rebuilds the runs it touches
//! and moves the start of those after it, so it costs the size of a run, not of the whole index.

use std::ops::Range;
use std::sync::Arc;

use ropey::Rope;

use crate::shift::Delta;

/// The most pairs in a run.
const RUN: usize = 4096;

/// The `\r\n` of a text, in offset order.
#[derive(Clone, Debug, Default)]
pub(crate) struct CrLf {
    runs: Arc<Vec<Run>>,
}

#[derive(Clone, Debug)]
struct Run {
    /// The offset the run's pairs count from.
    start: usize,
    /// The number of pairs in the runs before.
    before: usize,
    /// The offsets of its pairs after `start`, ascending; never empty.
    pairs: Arc<[usize]>,
}

impl Run {
    fn first(&self) -> usize {
        self.start + self.pairs[0]
    }

    fn last(&self) -> usize {
        self.start + self.pairs[self.pairs.len() - 1]
    }
}

impl CrLf {
    /// The pairs of `text`. Every parse reads the whole text here, and most texts have no carriage return: hence the
    /// vectorised search, and for `\r` rather than for the frequent `\n`.
    pub(crate) fn of(text: &str) -> CrLf {
        let bytes = text.as_bytes();
        CrLf::from_offsets(
            memchr::memchr_iter(b'\r', bytes)
                .filter(|&at| bytes.get(at + 1) == Some(&b'\n'))
                .collect(),
        )
    }

    fn from_offsets(offsets: Vec<usize>) -> CrLf {
        CrLf {
            runs: Arc::new(runs_of(&offsets, 0)),
        }
    }

    /// The number of pairs.
    pub(crate) fn len(&self) -> usize {
        self.runs
            .last()
            .map_or(0, |run| run.before + run.pairs.len())
    }

    /// The number of pairs whose carriage return lies before `byte`.
    pub(crate) fn before(&self, byte: usize) -> usize {
        let i = self.runs.partition_point(|run| run.last() < byte);
        self.runs.get(i).map_or(self.len(), |run| {
            run.before + run.pairs.partition_point(|&r| run.start + r < byte)
        })
    }

    /// The offset of the carriage return of pair `n`, counted from 0; `n` must be less than [`CrLf::len`].
    pub(crate) fn nth(&self, n: usize) -> usize {
        let i = self
            .runs
            .partition_point(|run| run.before + run.pairs.len() <= n);
        let run = &self.runs[i];
        run.start + run.pairs[n - run.before]
    }

    /// The pairs after `range` of the old text became `len` bytes of `rope`, the new text. Pairs wholly before or
    /// after the edit stay (the latter moved); those that touch it are looked up in the new text.
    pub(crate) fn edited(&self, rope: &Rope, range: Range<usize>, len: usize) -> CrLf {
        let delta = Delta::of(range.len(), len);
        // From the byte before the edit, whose pair may lose or gain its line feed, to the edit's new end, where the
        // untouched rest begins.
        let from = range.start.saturating_sub(1);
        let end = range.start + len;
        let mut found = Vec::new();
        if let Some(bytes) = rope.get_bytes_at(from) {
            let mut previous = None;
            for (at, byte) in (from..).zip(bytes.take(end + 1 - from)) {
                if previous == Some(b'\r') && byte == b'\n' {
                    found.push(at - 1);
                }
                previous = Some(byte);
            }
        }
        let runs = &self.runs;
        // The runs with a pair from `from` to before `range.end` are rebuilt; those wholly before stay, those after
        // move.
        let first = runs.partition_point(|run| run.last() < from);
        let last = runs.partition_point(|run| run.first() < range.end);
        if first == last && found.is_empty() && (delta == Delta::default() || last == runs.len()) {
            return self.clone();
        }
        // Small neighbours are rebuilt with them, so that runs do not get ever more and ever smaller.
        let small = |run: &Run| run.pairs.len() < RUN / 2;
        let first = if first > 0 && small(&runs[first - 1]) {
            first - 1
        } else {
            first
        };
        let last = if last < runs.len() && small(&runs[last]) {
            last + 1
        } else {
            last
        };
        let mut offsets: Vec<usize> = Vec::new();
        for run in &runs[first..last] {
            offsets.extend(
                run.pairs
                    .iter()
                    .map(|&r| run.start + r)
                    .filter(|&r| r < from),
            );
        }
        offsets.extend(found);
        for run in &runs[first..last] {
            offsets.extend(
                run.pairs
                    .iter()
                    .map(|&r| run.start + r)
                    .filter(|&r| r >= range.end)
                    .map(|r| delta.apply(r)),
            );
        }
        let mut out: Vec<Run> = Vec::with_capacity(runs.len() + 1);
        out.extend_from_slice(&runs[..first]);
        let before = out.last().map_or(0, |run| run.before + run.pairs.len());
        out.extend(runs_of(&offsets, before));
        for run in &runs[last..] {
            let before = out.last().map_or(0, |run| run.before + run.pairs.len());
            out.push(Run {
                // Its first pair lies at or after the edit: `start` is that pair.
                start: delta.apply(run.start),
                before,
                pairs: Arc::clone(&run.pairs),
            });
        }
        CrLf {
            runs: Arc::new(out),
        }
    }

    /// All offsets, in order.
    #[cfg(test)]
    pub(crate) fn offsets(&self) -> Vec<usize> {
        self.runs
            .iter()
            .flat_map(|run| run.pairs.iter().map(move |&r| run.start + r))
            .collect()
    }
}

/// `offsets` (ascending) in runs of at most [`RUN`], the first after `before` pairs.
fn runs_of(offsets: &[usize], before: usize) -> Vec<Run> {
    offsets
        .chunks(RUN)
        .enumerate()
        .map(|(i, chunk)| {
            let start = chunk[0];
            Run {
                start,
                before: before + i * RUN,
                pairs: chunk.iter().map(|&r| r - start).collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(text: &str, range: Range<usize>, new: &str) -> (Vec<usize>, Vec<usize>) {
        let mut raw = text.to_owned();
        raw.replace_range(range.clone(), new);
        let rope = Rope::from_str(&raw);
        let moved = CrLf::of(text).edited(&rope, range, new.len()).offsets();
        (moved, CrLf::of(&raw).offsets())
    }

    #[test]
    fn only_a_carriage_return_before_a_line_feed_makes_a_pair() {
        for (text, offsets) in [
            ("", vec![]),
            ("\r", vec![]),
            ("\n\r", vec![]),
            ("\r\n", vec![0]),
            ("\r\r\n\n", vec![1]),
            ("\u{1F980}\r\n\rb\n\r\n", vec![4, 9]),
        ] {
            assert_eq!(CrLf::of(text).offsets(), offsets, "{text:?}");
        }
    }

    #[test]
    fn edits_at_the_borders_of_a_pair() {
        for (text, range, new) in [
            ("a\r\nb", 0..0, "x"),
            ("\r\nb", 0..0, ""),
            ("a\r\nb", 2..2, "x"),
            ("a\rx\nb", 2..3, ""),
            ("a\r", 2..2, "\n"),
            ("a\n", 1..1, "\r"),
            ("a\r\nb\r\n", 1..3, ""),
            ("\r\n\r\n", 0..4, "\r\n"),
        ] {
            let (moved, fresh) = edit(text, range.clone(), new);
            assert_eq!(moved, fresh, "{text:?} {range:?} {new:?}");
        }
    }

    #[test]
    fn small_runs_merge_with_their_neighbours() {
        let mut raw = "a\r\n".repeat(3 * RUN);
        let mut crlf = CrLf::of(&raw);
        // Most of the second run, then most of the first: two small runs side by side, unless they merge.
        for at in [3 * RUN + 100, 100] {
            let range = at..at + 3 * (RUN - 100);
            raw.replace_range(range.clone(), "");
            crlf = crlf.edited(&Rope::from_str(&raw), range, 0);
            assert_eq!(crlf.offsets(), CrLf::of(&raw).offsets());
            assert!(
                crlf.runs
                    .windows(2)
                    .all(|pair| pair[0].pairs.len() + pair[1].pairs.len() > RUN / 2),
                "{:?}",
                crlf.runs
                    .iter()
                    .map(|run| run.pairs.len())
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn runs_are_shared_and_moved() {
        let text = "a\r\n".repeat(3 * RUN);
        let crlf = CrLf::of(&text);
        assert_eq!(crlf.runs.len(), 3);
        let mut raw = text.clone();
        raw.insert_str(1, "xy");
        let edited = crlf.edited(&Rope::from_str(&raw), 1..1, 2);
        assert_eq!(edited.offsets(), CrLf::of(&raw).offsets());
        assert!(
            Arc::ptr_eq(&edited.runs[2].pairs, &crlf.runs[2].pairs),
            "a run the edit does not reach is shared"
        );
        assert_eq!(edited.len(), 3 * RUN);
        assert_eq!(edited.nth(RUN), 3 * RUN + 1 + 2);
        assert_eq!(edited.before(3 * RUN + 3), RUN);
    }
}
