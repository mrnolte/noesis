//! Statements written twice: a Turtle statement or an RDF/XML node element below the root with the same text as an
//! earlier one that resolves its names with the same bindings. Both read as the same triples, except that a blank
//! node without a label is a fresh one in each: the second may make another anonymous individual, so the text is
//! the same, not necessarily the meaning.

use std::collections::HashMap;
use std::ops::Range;

use crate::blocks::{Block, BlockKind};
use crate::text::Text;

/// A statement with the same text as an earlier one, under the same bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateStatement {
    /// The statement written again.
    pub range: Range<usize>,
    /// The first statement with its text.
    pub first: Range<usize>,
}

/// The prefix bindings and the base a statement resolves its names with, as name and IRI.
pub(crate) type Bound = Vec<(String, String)>;

/// The [`Bound`] of a statement; `None` if it does not evaluate.
pub(crate) type Bindings = Option<Bound>;

/// The statements of `blocks` written again, in text order; `hash` gives the hash of the text of a block by its
/// index, `bindings` the [`Bindings`] of the blocks it is given (ascending), asked once for the statements whose text
/// hash occurs more than once. Blocks overlapping `broken` and statements that do not evaluate do not count.
pub(crate) fn duplicate_statements(
    text: &Text,
    blocks: &[Block],
    hash: impl Fn(usize) -> u64,
    broken: &[Range<usize>],
    bindings: impl FnOnce(&[usize]) -> Vec<Bindings>,
) -> Vec<DuplicateStatement> {
    // The statements outside broken regions, in text order: their block and the hash of their text.
    let mut statements: Vec<(usize, u64)> = Vec::new();
    let mut broken = broken.iter().peekable();
    for (index, block) in blocks.iter().enumerate() {
        if !matches!(block.kind, BlockKind::Statement | BlockKind::Element) {
            continue;
        }
        let range = &block.range;
        while broken.next_if(|r| r.end <= range.start).is_some() {}
        if broken.peek().is_some_and(|r| r.start < range.end) {
            continue;
        }
        statements.push((index, hash(index)));
    }
    let mut count: HashMap<u64, usize> = HashMap::new();
    for (_, h) in &statements {
        *count.entry(*h).or_default() += 1;
    }
    let candidates: Vec<(usize, u64)> = statements
        .into_iter()
        .filter(|(_, h)| count[h] > 1)
        .collect();
    let wanted: Vec<usize> = candidates.iter().map(|(index, _)| *index).collect();
    let bound = bindings(&wanted);
    // The first statement of each text hash and bindings: equal hashes of other texts keep a list.
    let mut firsts: HashMap<(u64, &Bound), Vec<usize>> = HashMap::new();
    let mut out = Vec::new();
    for ((index, h), bound) in candidates.iter().zip(&bound) {
        let Some(bound) = bound else {
            continue;
        };
        let range = &blocks[*index].range;
        let statement = text.slice(range.clone());
        let seen = firsts.entry((*h, bound)).or_default();
        match seen
            .iter()
            .find(|&&first| text.slice(blocks[first].range.clone()) == statement)
        {
            Some(&first) => out.push(DuplicateStatement {
                range: range.clone(),
                first: blocks[first].range.clone(),
            }),
            None => seen.push(*index),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_in_broken_regions_do_not_count() {
        let text = ":a :p [ ] .\n:a :p [ ] .\n:a :p [ ] .\n";
        let block = |start: usize| Block {
            kind: BlockKind::Statement,
            range: start..start + 11,
            subject: None,
        };
        let blocks = [block(0), block(12), block(24)];
        let found = duplicate_statements(
            &Text::new(text),
            &blocks,
            |_| 7,
            std::slice::from_ref(&(0..11)),
            |wanted| {
                assert_eq!(wanted, [1, 2]);
                vec![Some(Vec::new()); wanted.len()]
            },
        );
        assert_eq!(
            found,
            [DuplicateStatement {
                range: 24..35,
                first: 12..23
            }]
        );
    }

    #[test]
    fn a_statement_that_does_not_evaluate_is_no_duplicate() {
        let text = "x:a x:p 1 .\nx:a x:p 1 .\n";
        let block = |start: usize| Block {
            kind: BlockKind::Statement,
            range: start..start + 11,
            subject: None,
        };
        let found = duplicate_statements(
            &Text::new(text),
            &[block(0), block(12)],
            |_| 7,
            &[],
            |wanted| vec![None; wanted.len()],
        );
        assert_eq!(found, []);
    }
}
