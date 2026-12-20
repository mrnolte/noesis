//! Positions through text edits: where a position of the old text is in the new one, and which edits reach a
//! region. Every move of a position by a change in length goes through [`Delta`].

use std::ops::{Add, AddAssign, Range};

use crate::text::Text;
use crate::write::TextEdit;

/// A change in a count (bytes, lines): what it grows and what it shrinks by. A position after the edits it sums
/// never moves below zero; one that would is a bug of the caller: it panics in debug builds and stops at zero in
/// release builds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Delta {
    grow: usize,
    shrink: usize,
}

impl Delta {
    /// The change from `old` to `new`.
    pub(crate) fn of(old: usize, new: usize) -> Delta {
        Delta {
            grow: new.saturating_sub(old),
            shrink: old.saturating_sub(new),
        }
    }

    /// `pos` in the old count moved to the new one.
    pub(crate) fn apply(self, pos: usize) -> usize {
        debug_assert!(
            pos + self.grow >= self.shrink,
            "{pos} lies before the change"
        );
        (pos + self.grow).saturating_sub(self.shrink)
    }

    /// `pos` in the new count moved back to the old one.
    pub(crate) fn unapply(self, pos: usize) -> usize {
        debug_assert!(
            pos + self.shrink >= self.grow,
            "{pos} lies before the change"
        );
        (pos + self.shrink).saturating_sub(self.grow)
    }

    /// `range` moved like [`Delta::apply`].
    pub(crate) fn apply_range(self, range: &Range<usize>) -> Range<usize> {
        self.apply(range.start)..self.apply(range.end)
    }

    /// `range` moved like [`Delta::unapply`].
    pub(crate) fn unapply_range(self, range: &Range<usize>) -> Range<usize> {
        self.unapply(range.start)..self.unapply(range.end)
    }
}

impl Add for Delta {
    type Output = Delta;

    fn add(self, other: Delta) -> Delta {
        Delta::of(self.shrink + other.shrink, self.grow + other.grow)
    }
}

impl AddAssign for Delta {
    fn add_assign(&mut self, other: Delta) {
        *self = *self + other;
    }
}

/// One edit of the old text: the replaced range and the length of its replacement. Lists of them are sorted and
/// disjoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EditShape {
    /// The replaced range of the old text.
    pub(crate) range: Range<usize>,
    /// The length of the replacement.
    pub(crate) len: usize,
}

impl EditShape {
    /// The change in length.
    pub(crate) fn delta(&self) -> Delta {
        Delta::of(self.range.len(), self.len)
    }

    /// Whether the edit changes text in `region` (see [`edit_changes`]).
    pub(crate) fn changes(&self, region: &Range<usize>) -> bool {
        edit_changes(&self.range, region)
    }
}

/// Whether an edit of `edit` changes text in `region`: it overlaps the region, or, as an insertion, lies strictly
/// inside it (an insertion at a border adds text beside the region). Unlike [`crate::blocks::error_touches`], where
/// an error at a border counts.
pub(crate) fn edit_changes(edit: &Range<usize>, region: &Range<usize>) -> bool {
    if edit.is_empty() {
        region.start < edit.start && edit.start < region.end
    } else {
        edit.start < region.end && region.start < edit.end
    }
}

/// The regions `edits` (sorted, disjoint) wrote, in the new text.
pub(crate) fn new_regions(edits: &[EditShape]) -> Vec<Range<usize>> {
    let mut delta = Delta::default();
    edits
        .iter()
        .map(|edit| {
            let start = delta.apply(edit.range.start);
            delta += edit.delta();
            start..start + edit.len
        })
        .collect()
}

/// Moves positions of the old text that are asked in ascending order through sorted, disjoint edits; one pass
/// over the edits for all of them.
pub(crate) struct Shifter<'a> {
    edits: &'a [EditShape],
    next: usize,
    delta: Delta,
}

impl<'a> Shifter<'a> {
    /// A shifter through `edits`.
    pub(crate) fn new(edits: &'a [EditShape]) -> Shifter<'a> {
        Shifter {
            edits,
            next: 0,
            delta: Delta::default(),
        }
    }

    /// The change of the edits that end at or before `pos` (an insertion at `pos` too): what moves a position at
    /// `pos` or after it, up to the next edit.
    pub(crate) fn before(&mut self, pos: usize) -> Delta {
        while let Some(edit) = self.edits.get(self.next)
            && edit.range.end <= pos
        {
            self.delta += edit.delta();
            self.next += 1;
        }
        self.delta
    }

    /// The edits not yet passed: those that end after the last position asked.
    pub(crate) fn ahead(&self) -> &'a [EditShape] {
        &self.edits[self.next..]
    }
}

/// Where the old range `range` is after `edit`: parts the edit replaced shrink to the replacement. An insertion at
/// the start of the range moves it; one at its end does not grow it.
pub(crate) fn map_range(range: &Range<usize>, edit: &TextEdit) -> Range<usize> {
    let e = &edit.range;
    let delta = edit.delta();
    let start = if range.start < e.start || (range.start == e.start && !e.is_empty()) {
        range.start
    } else if range.start >= e.end {
        delta.apply(range.start)
    } else {
        e.start
    };
    let end = if range.end <= e.start {
        range.end
    } else if range.end >= e.end {
        delta.apply(range.end)
    } else {
        e.start + edit.text.len()
    };
    start..end.max(start)
}

impl TextEdit {
    /// The change in length.
    pub(crate) fn delta(&self) -> Delta {
        Delta::of(self.range.len(), self.text.len())
    }

    /// The range and the length of the replacement.
    pub(crate) fn shape(&self) -> EditShape {
        EditShape {
            range: self.range.clone(),
            len: self.text.len(),
        }
    }

    /// Each of `edits` of the text `old` moved onto `new`, which differs from `old` by one change: moved where it
    /// keeps clear of the change, colliding where it touches the change or borders on it, as what it meant there is
    /// unknown. Compares the whole texts.
    pub fn rebase_each(old: &Text, new: &Text, edits: &[TextEdit]) -> Vec<Rebased> {
        if old == new {
            return edits.iter().cloned().map(Rebased::Moved).collect();
        }
        let change = TextEdit::between(&old.to_string(), &new.to_string());
        let delta = change.delta();
        edits
            .iter()
            .map(|edit| {
                if edit.range.end < change.range.start
                    || (edit.range.end == change.range.start && !edit.range.is_empty())
                {
                    Rebased::Moved(edit.clone())
                } else if edit.range.start > change.range.end {
                    Rebased::Moved(TextEdit {
                        range: delta.apply_range(&edit.range),
                        text: edit.text.clone(),
                    })
                } else {
                    // Where it began if that is before the change, else right after what the change wrote.
                    let at = if edit.range.start < change.range.start {
                        edit.range.start
                    } else {
                        change.range.start + change.text.len()
                    };
                    Rebased::Colliding {
                        at,
                        text: edit.text.clone(),
                        deleted: old.slice(edit.range.clone()).into_owned(),
                    }
                }
            })
            .collect()
    }
}

/// Where an edit of an old text goes in a new one ([`TextEdit::rebase_each`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rebased {
    /// Moved onto the new text.
    Moved(TextEdit),
    /// It touches the change between the texts.
    Colliding {
        /// Its place in the new text.
        at: usize,
        /// What it writes.
        text: String,
        /// What it deleted of the old text.
        deleted: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(range: Range<usize>, text: &str) -> TextEdit {
        TextEdit {
            range,
            text: text.to_owned(),
        }
    }

    /// `edits` (sorted, disjoint) applied to `old`.
    fn apply(old: &str, edits: &[TextEdit]) -> String {
        let mut out = old.to_owned();
        for edit in edits.iter().rev() {
            out.replace_range(edit.range.clone(), &edit.text);
        }
        out
    }

    /// Sorted, disjoint edits of a text of `len` bytes from (gap, removed, inserted) steps.
    fn edits_of(len: usize, steps: Vec<(usize, usize, String)>) -> Vec<TextEdit> {
        let mut at = 0;
        let mut out = Vec::new();
        for (gap, removed, inserted) in steps {
            let start = at + gap;
            if start > len {
                break;
            }
            let end = (start + removed).min(len);
            out.push(edit(start..end, &inserted));
            at = end;
        }
        out
    }

    proptest::proptest! {
        #[test]
        fn shifter_maps_like_applying_the_edits(
            old in "[a-c]{0,40}",
            steps in proptest::collection::vec((0usize..5, 0usize..4, "[x-z]{0,3}"), 0..6),
        ) {
            let edits = edits_of(old.len(), steps);
            let new = apply(&old, &edits);
            let shapes: Vec<EditShape> = edits.iter().map(TextEdit::shape).collect();
            let mut shifter = Shifter::new(&shapes);
            for pos in 0..old.len() {
                if edits.iter().any(|e| e.range.contains(&pos)) {
                    continue;
                }
                let moved = shifter.before(pos).apply(pos);
                proptest::prop_assert_eq!(old.as_bytes()[pos], new.as_bytes()[moved], "position {}", pos);
            }
            for (region, edit) in new_regions(&shapes).into_iter().zip(&edits) {
                proptest::prop_assert_eq!(&new[region], edit.text.as_str());
            }
            let total = edits.iter().fold(Delta::default(), |sum, e| sum + e.delta());
            proptest::prop_assert_eq!(total.apply(old.len()), new.len());
            proptest::prop_assert_eq!(total.unapply(new.len()), old.len());
        }
    }

    #[test]
    fn edit_changes_counts_insertions_only_inside() {
        let region = 2..5;
        assert!(edit_changes(&(3..3), &region), "insertion inside");
        assert!(!edit_changes(&(2..2), &region), "insertion at the start");
        assert!(!edit_changes(&(5..5), &region), "insertion at the end");
        assert!(edit_changes(&(0..3), &region), "overlaps the start");
        assert!(edit_changes(&(4..9), &region), "overlaps the end");
        assert!(!edit_changes(&(0..2), &region), "ends at the start");
        assert!(!edit_changes(&(5..7), &region), "starts at the end");
    }

    #[test]
    fn shifter_moves_a_position_past_an_insertion_at_it() {
        let shapes = [
            edit(2..2, "xy").shape(),
            edit(4..6, "").shape(),
            edit(8..8, "z").shape(),
        ];
        let mut shifter = Shifter::new(&shapes);
        assert_eq!(shifter.before(1).apply(1), 1);
        assert_eq!(shifter.before(2).apply(2), 4, "after the insertion at 2");
        assert_eq!(shifter.before(6).apply(6), 6, "after the deletion of 4..6");
        assert_eq!(shifter.ahead().len(), 1);
        assert_eq!(shifter.before(8).apply(8), 9, "after the insertion at 8");
    }

    #[test]
    fn map_range_moves_shrinks_and_keeps() {
        // Before, after and around a replacement of 10..14 by two bytes.
        let e = edit(10..14, "xy");
        assert_eq!(map_range(&(0..5), &e), 0..5);
        assert_eq!(map_range(&(20..30), &e), 18..28);
        assert_eq!(map_range(&(5..20), &e), 5..18);
        assert_eq!(map_range(&(11..13), &e), 10..12, "inside: the replacement");
        assert_eq!(map_range(&(0..10), &e), 0..10);
        assert_eq!(map_range(&(14..20), &e), 12..18);
        // An insertion at the start of a range moves it; at its end, it does not grow it.
        let insert = edit(10..10, "abc");
        assert_eq!(map_range(&(10..20), &insert), 13..23);
        assert_eq!(map_range(&(0..10), &insert), 0..10);
    }

    #[test]
    fn delta_sums_growth_and_shrinkage() {
        let sum = Delta::of(3, 1) + Delta::of(0, 5);
        assert_eq!(sum, Delta::of(0, 3));
        assert_eq!(sum.apply(10), 13);
        assert_eq!(sum.unapply(13), 10);
        assert_eq!(Delta::of(4, 4), Delta::default());
    }

    #[test]
    fn rebase_each_keeps_edits_apart_from_the_change() {
        let old = &Text::new("aaa\nbbb\nccc\n");
        let new = &Text::new("aaa\nBBBB\nccc\n");
        let edits = [edit(1..2, "x"), edit(5..6, "z"), edit(9..10, "y")];
        assert_eq!(
            TextEdit::rebase_each(old, new, &edits),
            vec![
                Rebased::Moved(edit(1..2, "x")),
                // Touches the change: kept apart, after what the change wrote, with what it deleted.
                Rebased::Colliding {
                    at: 8,
                    text: "z".to_owned(),
                    deleted: "b".to_owned(),
                },
                Rebased::Moved(edit(10..11, "y")),
            ]
        );
        let unchanged = TextEdit::rebase_each(old, old, &edits[..1]);
        assert_eq!(unchanged, vec![Rebased::Moved(edit(1..2, "x"))]);
    }

    #[test]
    fn rebase_each_at_the_borders_of_the_change() {
        let old = &Text::new("aaa\nbbb\nccc\n");
        let new = &Text::new("aaa\nBBBB\nccc\n");
        let colliding = |at: usize, text: &str, deleted: &str| Rebased::Colliding {
            at,
            text: text.to_owned(),
            deleted: deleted.to_owned(),
        };
        // The change is 4..7 (`bbb`), written as `BBBB` (4..8 in the new text).
        for (edit_, expected) in [
            (edit(4..4, "x"), colliding(8, "x", "")),
            (edit(7..7, "x"), colliding(8, "x", "")),
            (edit(3..4, "x"), Rebased::Moved(edit(3..4, "x"))),
            (edit(2..9, ""), colliding(2, "", "a\nbbb\nc")),
            (edit(8..9, ""), Rebased::Moved(edit(9..10, ""))),
        ] {
            assert_eq!(
                TextEdit::rebase_each(old, new, std::slice::from_ref(&edit_)),
                vec![expected],
                "{edit_:?}"
            );
        }
    }
}
