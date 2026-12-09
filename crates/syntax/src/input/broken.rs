//! Broken regions: the parts of a text that do not read and contribute nothing.

use std::ops::Range;

use crate::SyntaxTree;
use crate::blocks::Block;
use crate::shift::edit_changes;
use crate::source::Broken;
use crate::text::Text;

/// The broken regions of `tree`: each syntax error widened to its block (or alone, if no block holds it), and the
/// blocks `unreadable`; overlapping and touching regions merged, in text order.
pub(crate) fn broken_regions(
    tree: &SyntaxTree,
    blocks: &[Block],
    unreadable: &[usize],
) -> Vec<Broken> {
    // Each region with the offset of its first syntax error, if it has one.
    let mut regions: Vec<(Range<usize>, Option<usize>)> = Vec::new();
    // Every block an error touches is broken (as `blocks_with_errors` has it), and the error itself where it
    // reaches beyond them. Functional: only an unreadable block, which the error then locates.
    let breaks = tree.language().errors_break_blocks();
    for error in tree.errors() {
        let at = Some(error.range.start);
        let mut held = false;
        for (i, block) in blocks.iter().enumerate() {
            if crate::blocks::error_touches(&error.range, &block.range) {
                if breaks || unreadable.contains(&i) {
                    regions.push((block.range.clone(), at));
                }
                held |=
                    block.range.start <= error.range.start && error.range.end <= block.range.end;
            }
        }
        if !held {
            regions.push((error.range.clone(), at));
        }
    }
    for &i in unreadable {
        if let Some(block) = blocks.get(i) {
            regions.push((block.range.clone(), None));
        }
    }
    regions.sort_by_key(|(range, _)| (range.start, range.end));
    let mut merged: Vec<(Range<usize>, Option<usize>)> = Vec::with_capacity(regions.len());
    for (range, error) in regions {
        match merged.last_mut() {
            Some(last) if range.start <= last.0.end => {
                last.0.end = last.0.end.max(range.end);
                last.1 = match (last.1, error) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
            }
            _ => merged.push((range, error)),
        }
    }
    merged
        .into_iter()
        .map(|(range, error)| match error {
            Some(at) => Broken::new(range, at),
            None => Broken::at_start(range),
        })
        .collect()
}

/// `text` with every broken region blanked out: each byte but line breaks becomes a space, so positions stay.
pub fn readable_text(text: &Text, broken: &[Broken]) -> String {
    if broken.is_empty() {
        return text.to_string();
    }
    let mut bytes = text.to_string().into_bytes();
    for region in broken {
        for byte in &mut bytes[region.range.clone()] {
            if *byte != b'\n' && *byte != b'\r' {
                *byte = b' ';
            }
        }
    }
    // Regions are node ranges, which lie on character boundaries; whole characters became spaces.
    String::from_utf8(bytes)
        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned())
}

/// The index of the first region of `broken` that overlaps `range`; an empty range counts if it lies strictly
/// inside a region.
pub(crate) fn overlapping(broken: &[Broken], range: &Range<usize>) -> Option<usize> {
    broken
        .iter()
        .position(|region| edit_changes(range, &region.range))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spans::RdfIndex;
    use crate::{SyntaxLanguage, parse};

    #[test]
    fn readable_text_blanks_regions_and_keeps_lines() {
        let text = "a ä\r\nb c\nd";
        let broken = vec![Broken::at_start(2..7)];
        let rope = Text::new(text);
        assert_eq!(readable_text(&rope, &broken), "a   \r\n  c\nd");
        assert_eq!(readable_text(&rope, &broken).len(), text.len());
    }

    #[test]
    fn errors_widen_to_their_block() {
        let text = "@prefix : <http://e/> .\n:A a :C .\n:B a :C \n:D a :C .\n";
        let tree = parse(SyntaxLanguage::Turtle, text).unwrap();
        let blocks = tree.blocks();
        let broken = broken_regions(&tree, &blocks, &[]);
        assert!(!broken.is_empty());
        for region in &broken {
            assert!(region.line(tree.text()) >= 3, "{region:?}");
            assert!(!text[region.range.clone()].contains(":A"), "{region:?}");
        }
    }

    #[test]
    fn undefined_prefix_is_a_problem_block() {
        let text = "@prefix : <http://e/> .\n:A a :C .\n:B a ex:C .\n";
        let tree = parse(SyntaxLanguage::Turtle, text).unwrap();
        assert!(tree.errors().is_empty());
        let index = RdfIndex::new(&tree);
        assert_eq!(index.problems, vec![2]);
        let broken = broken_regions(&tree, &tree.blocks(), &index.problems);
        assert_eq!(broken, vec![Broken::at_start(34..45)]);
        assert_eq!(broken[0].line(tree.text()), 3);
    }
}
