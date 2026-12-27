//! Reading the blocks of Manchester and Functional texts with Horned-OWL, whose blocks read alone: what a block
//! reads to alone is what it is (loading, span mapping, input and the writer share it); loading reads runs of blocks
//! in pieces of the text, which gives each block the same ([`read_run`]).

use std::ops::{ControlFlow, Range};
use std::sync::Arc;

use model::spanned::{ManchesterDeclarations, read_spanned};
use model::{Comp, Format};

use crate::blocks::{Block, BlockKind};
use crate::text::Text;
use crate::{SyntaxLanguage, SyntaxTree, functional, manchester};

/// Reads the blocks of one text.
pub(crate) enum Reader<'t> {
    Manchester(manchester::Reader<'t>),
    Functional(functional::Reader<'t>),
}

impl<'t> Reader<'t> {
    /// A reader for the blocks `blocks` of `tree`, a Manchester or Functional text; for another language a
    /// Manchester reader, which reads none of its blocks.
    pub(crate) fn new(tree: &'t SyntaxTree, blocks: &'t [Block]) -> Reader<'t> {
        match tree.language() {
            SyntaxLanguage::Functional => {
                Reader::Functional(functional::Reader::new(tree.text(), blocks))
            }
            _ => Reader::Manchester(manchester::Reader::new(tree, blocks)),
        }
    }

    /// The components of block `index`, or `None` if Horned-OWL does not read it.
    pub(crate) fn try_block(&self, index: usize) -> Option<Vec<Arc<Comp>>> {
        match self {
            Reader::Manchester(reader) => reader.try_block(index),
            Reader::Functional(reader) => reader.try_block(index),
        }
    }

    /// The components of block `index`; none if it does not read.
    pub(crate) fn block(&self, index: usize) -> Vec<Arc<Comp>> {
        self.try_block(index).unwrap_or_default()
    }
}

/// Pieces per thread a text is read in: a few, so that a thread that is done early takes another; each piece shares
/// its IRIs, so not many.
const PIECES_PER_THREAD: usize = 2;

/// What loading reads from the blocks of `text` for which `skip` does not hold: [`read_run`] in pieces for all
/// threads.
pub(crate) fn read_blocks(
    reader: &Reader<'_>,
    text: &Text,
    blocks: &[Block],
    skip: &(dyn Fn(usize) -> bool + Sync),
) -> BlockReads {
    read_run(
        reader,
        text,
        blocks,
        skip,
        crate::parallel::threads() * PIECES_PER_THREAD,
    )
}

/// Reads every block of `blocks` for which `skip` does not hold, each alone, on several threads for many blocks;
/// skipped blocks are `None`.
#[cfg(test)]
pub(crate) fn read_all(
    reader: &Reader<'_>,
    blocks: &[Block],
    skip: &(dyn Fn(usize) -> bool + Sync),
) -> BlockReads {
    let indices: Vec<usize> = (0..blocks.len()).collect();
    crate::parallel::map_chunks(&indices, |chunk| {
        chunk
            .iter()
            .map(|&i| (!skip(i)).then(|| reader.try_block(i)))
            .collect()
    })
}

/// What loading read from each block (see [`Reader::try_block`]): `None` for a block it did not read (it is in a
/// broken region). The span mapping takes these instead of reading the blocks again.
pub(crate) type BlockReads = Vec<Option<Option<Vec<Arc<Comp>>>>>;

/// The components Horned-OWL reads from each block, in block order; `None` for a block it does not read. The reads
/// in `known` are taken as they are; the other blocks are read.
pub(crate) fn block_components(
    tree: &SyntaxTree,
    blocks: &[Block],
    known: Option<BlockReads>,
) -> Vec<Option<Vec<Arc<Comp>>>> {
    let mut known = known.unwrap_or_default();
    known.resize(blocks.len(), None);
    // The context is read only if a block is left to read.
    let mut reader = None;
    known
        .into_iter()
        .enumerate()
        .map(|(i, read)| {
            read.unwrap_or_else(|| {
                reader
                    .get_or_insert_with(|| Reader::new(tree, blocks))
                    .try_block(i)
            })
        })
        .collect()
}

/// What every block is read with, line by line: the prefix declarations that read and, for Manchester, the stub
/// lines. A change of either changes how the blocks that use them read.
pub(crate) fn context_lines(tree: &SyntaxTree, blocks: &[Block]) -> (Vec<String>, Vec<String>) {
    match tree.language() {
        SyntaxLanguage::Functional => (functional::context_lines(tree.text(), blocks), Vec::new()),
        _ => manchester::context_lines(tree, blocks),
    }
}

/// Whether a block of `kind` is read in a run with its neighbours: an axiom, frame or misc axiom. Prefix
/// declarations and the header are few and read alone.
fn in_runs(kind: BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Axiom | BlockKind::Frame(_) | BlockKind::Misc
    )
}

/// Every block of `blocks` for which `skip` does not hold as it reads alone ([`Reader::try_block`]), the blocks of
/// runs read as pieces of the text, about `pieces` of them, each in one reading: a component goes to the block its
/// element lies in. A run holds only blocks with nothing but space and comments between them: text between blocks
/// (the rest of a broken one) would join a neighbour in a reading of both, which reading the neighbour alone does
/// not see. Where a reading stops at an error, or an element lies in no single block, the blocks from the one after
/// the last read through the one of the error are read alone and the reading starts anew after them; a new start
/// reads the prefix declarations again and the text ahead of the reader's buffer, not the rest of the piece.
pub(crate) fn read_run(
    reader: &Reader<'_>,
    text: &Text,
    blocks: &[Block],
    skip: &(dyn Fn(usize) -> bool + Sync),
    pieces: usize,
) -> BlockReads {
    let mut reads: BlockReads = vec![None; blocks.len()];
    // The runs: consecutive blocks read together, without skipped blocks; the others are read alone.
    let mut runs: Vec<Range<usize>> = Vec::new();
    let mut alone: Vec<usize> = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        if skip(i) {
            continue;
        }
        if !in_runs(block.kind) {
            alone.push(i);
            continue;
        }
        match runs.last_mut() {
            Some(run)
                if run.end == i && blank(text, blocks[i - 1].range.end..block.range.start) =>
            {
                run.end = i + 1;
            }
            _ => runs.push(i..i + 1),
        }
    }
    let read_alone =
        crate::parallel::map_each(&alone, crate::parallel::threads(), |&i| reader.try_block(i));
    for (i, read) in alone.into_iter().zip(read_alone) {
        reads[i] = Some(read);
    }
    // Pieces of about equal size in bytes.
    let total: usize = runs
        .iter()
        .map(|r| blocks[r.end - 1].range.end - blocks[r.start].range.start)
        .sum();
    let size = total.div_ceil(pieces.max(1)).max(1);
    let mut parts: Vec<Range<usize>> = Vec::new();
    for run in runs {
        let mut start = run.start;
        for i in run.clone() {
            if blocks[i].range.end - blocks[start].range.start >= size || i + 1 == run.end {
                parts.push(start..i + 1);
                start = i + 1;
            }
        }
    }
    let declarations = match reader {
        Reader::Manchester(reader) => Some(reader.declarations()),
        Reader::Functional(_) => None,
    };
    let read = crate::parallel::map_each(&parts, crate::parallel::threads(), |part| {
        read_piece(reader, declarations.as_ref(), text, blocks, part.clone())
    });
    for (part, read) in parts.iter().zip(read) {
        for (i, read) in part.clone().zip(read) {
            reads[i] = Some(read);
        }
    }
    reads
}

#[cfg(test)]
thread_local! {
    /// Bytes of the text the readings on this thread took.
    static PULLED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Counts `bytes` of the text a reading took, for the tests.
fn pulled(bytes: usize) {
    #[cfg(test)]
    PULLED.with(|p| p.set(p.get() + bytes));
    let _ = bytes;
}

/// Whether `range` of `text` holds only space and comment lines (`#` to the end of the line, in Functional and
/// Manchester Syntax alike).
fn blank(text: &Text, range: Range<usize>) -> bool {
    text.slice(range).lines().all(|line| {
        let line = line.trim_start();
        line.is_empty() || line.starts_with('#')
    })
}

/// What the blocks `part`, consecutive blocks of `text` read in runs, read to (see [`read_run`]).
fn read_piece(
    reader: &Reader<'_>,
    declarations: Option<&ManchesterDeclarations>,
    text: &Text,
    blocks: &[Block],
    part: Range<usize>,
) -> Vec<Option<Vec<Arc<Comp>>>> {
    let (opening, closing, format) = match reader {
        Reader::Functional(reader) => {
            let (opening, closing) = reader.wrapper();
            (opening, closing, Format::Functional)
        }
        Reader::Manchester(reader) => (reader.opening(), "\n", Format::Manchester),
    };
    let keeps = |comp: &Arc<Comp>| match reader {
        Reader::Functional(reader) => reader.keeps(comp),
        Reader::Manchester(_) => true,
    };
    let mut out: Vec<Option<Vec<Arc<Comp>>>> = vec![None; part.len()];
    let mut from = part.start;
    while from < part.end {
        let body = blocks[from].range.start..blocks[part.end - 1].range.end;
        let base = opening.len();
        // The offset in the text of an offset of the input, if it is in the body.
        let in_text = |offset: usize| {
            offset
                .checked_sub(base)
                .map(|o| o + body.start)
                .filter(|o| *o <= body.end)
        };
        // The components read, with their blocks: a reading stopped early costs only what it read.
        let mut found: Vec<(usize, Arc<Comp>)> = Vec::new();
        let mut last: Option<usize> = None;
        let mut stray: Option<usize> = None;
        let input = std::iter::once(opening.as_bytes())
            .chain(
                text.chunks_in(body.clone())
                    .inspect(|chunk| pulled(chunk.len()))
                    .map(str::as_bytes),
            )
            .chain(std::iter::once(closing.as_bytes()));
        let result = read_spanned(format, input, declarations, |span, comp| {
            let (Some(start), Some(end)) = (in_text(span.start), in_text(span.end)) else {
                stray = Some(body.start);
                return ControlFlow::Break(());
            };
            let holder = blocks[from..part.end]
                .partition_point(|b| b.range.start <= start)
                .checked_sub(1)
                .map(|k| from + k)
                .filter(|&k| blocks[k].range.end >= end);
            match holder {
                Some(k) => {
                    found.push((k, comp));
                    last = Some(k);
                    ControlFlow::Continue(())
                }
                None => {
                    logging::warn!(
                        "an element lies in no single block",
                        start = start,
                        end = end
                    );
                    stray = Some(start);
                    ControlFlow::Break(())
                }
            }
        });
        let stop = match (result, stray) {
            (_, Some(at)) => Some(at),
            (Err(err), None) => Some(err.offset.and_then(in_text).unwrap_or(body.end)),
            (Ok(()), None) => None,
        };
        let read = last.map_or(from, |k| k + 1);
        // The block of the error, or the last that starts before it. It may be the last block read: one element
        // of it read, the next did not.
        let broken = stop.map(|at| {
            (from..part.end)
                .rev()
                .find(|&k| blocks[k].range.start <= at)
                .unwrap_or(from)
        });
        let alone = broken.map_or(part.end..part.end, |broken| {
            read.min(broken)..broken.max(read) + 1
        });
        let alone = alone.start..alone.end.min(part.end);
        for k in from..alone.start {
            out[k - part.start] = Some(Vec::new());
        }
        for (k, comp) in found {
            if k < alone.start && keeps(&comp) {
                out[k - part.start].get_or_insert_with(Vec::new).push(comp);
            }
        }
        if broken.is_none() {
            break;
        }
        for k in alone.clone() {
            out[k - part.start] = reader.try_block(k);
        }
        from = alone.end;
    }
    out
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// Functional and Manchester files of the corpus, with and without errors.
    const FILES: &[(SyntaxLanguage, &str)] = &[
        (
            SyntaxLanguage::Functional,
            "edge-cases/ofn/all-constructs.ofn",
        ),
        (
            SyntaxLanguage::Functional,
            "edge-cases/ofn/axiom-annotations.ofn",
        ),
        (SyntaxLanguage::Functional, "edge-cases/ofn/bom-crlf.ofn"),
        (SyntaxLanguage::Functional, "edge-cases/ofn/broken.ofn"),
        (SyntaxLanguage::Functional, "edge-cases/ofn/comments.ofn"),
        (SyntaxLanguage::Functional, "edge-cases/ofn/unicode.ofn"),
        (SyntaxLanguage::Manchester, "pizza/pizza.omn"),
        (SyntaxLanguage::Manchester, "edge-cases/omn/annotations.omn"),
        (
            SyntaxLanguage::Manchester,
            "edge-cases/omn/broken-frame.omn",
        ),
        (SyntaxLanguage::Manchester, "edge-cases/omn/comments.omn"),
        (SyntaxLanguage::Manchester, "edge-cases/omn/crlf.omn"),
        (SyntaxLanguage::Manchester, "edge-cases/omn/expressions.omn"),
        (SyntaxLanguage::Manchester, "edge-cases/omn/unicode.omn"),
    ];

    /// Insertions that break axioms and frames, or the reading of a piece.
    const BREAKS: &[&str] = &[
        "(",
        ")",
        "\"",
        "<",
        "#",
        "\n",
        "\u{e4}\u{1F600}",
        "\nDeclaration(",
        "\nClass:",
        " ,",
        " and",
    ];

    type Sets = Vec<Option<Option<Vec<String>>>>;

    /// The components of each block, each as often as it is read, in an order the order of reading does not change.
    fn sets(reads: &BlockReads) -> Sets {
        reads
            .iter()
            .map(|r| {
                r.as_ref().map(|c| {
                    c.as_ref().map(|c| {
                        let mut all: Vec<String> = c.iter().map(|c| format!("{c:?}")).collect();
                        all.sort();
                        all
                    })
                })
            })
            .collect()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(96))]

        // Reading the runs in pieces gives each block what reading it alone gives, also around errors that break a
        // piece and in pieces of any size.
        #[test]
        fn reading_runs_equals_reading_blocks_alone(
            (language, path) in prop::sample::select(FILES),
            breaks in prop::collection::vec((any::<usize>(), prop::sample::select(BREAKS)), 0..4),
            pieces in 1usize..40,
            skipped in any::<u64>(),
        ) {
            let mut text = String::from_utf8(testkit::entry(path).read()).unwrap_or_else(|e| panic!("{e}"));
            for (at, insert) in breaks {
                let mut at = at % (text.len() + 1);
                while !text.is_char_boundary(at) {
                    at -= 1;
                }
                text.insert_str(at, insert);
            }
            let tree = crate::parse(language, text).unwrap_or_else(|e| panic!("{e}"));
            let blocks = tree.blocks();
            let reader = Reader::new(&tree, &blocks);
            // Some blocks are skipped, as broken regions are.
            let skip = |i: usize| skipped.rotate_left(i as u32 % 64) % 7 == 0;
            let alone = read_all(&reader, &blocks, &skip);
            let run = read_run(&reader, tree.text(), &blocks, &skip, pieces);
            prop_assert_eq!(sets(&run), sets(&alone));
        }
    }

    /// How much of the text a new start of a reading takes at most: the reader's buffer and a piece of the rope.
    const AHEAD: usize = 96 * 1024;

    // Every broken block starts the reading anew after it; a new start takes the text ahead of the reader, not the
    // rest of the piece, so the reading takes a bounded amount of text per broken block.
    #[test]
    fn many_broken_blocks_read_in_linear_time() {
        let n = 20_000;
        let axioms: String = (0..n)
            .map(|i| {
                if i % 50 == 25 {
                    format!("SubClassOf(:A{i} ,)\n")
                } else {
                    format!("SubClassOf(:A{i} :B)\n")
                }
            })
            .collect();
        let text = format!("Prefix(:=<http://e/>)\nOntology(<http://o>\n{axioms})\n");
        let broken = n / 50;
        let tree = crate::parse(SyntaxLanguage::Functional, text.clone())
            .unwrap_or_else(|e| panic!("{e}"));
        let blocks = tree.blocks();
        let reader = Reader::new(&tree, &blocks);
        PULLED.with(|p| p.set(0));
        let run = read_run(&reader, tree.text(), &blocks, &|_| false, 1);
        let taken = PULLED.with(std::cell::Cell::get);
        assert_eq!(sets(&run), sets(&read_all(&reader, &blocks, &|_| false)));
        assert!(
            taken <= text.len() + broken * AHEAD,
            "{taken} bytes taken from {} bytes with {broken} broken blocks",
            text.len()
        );
    }

    #[test]
    fn data_property_declared_in_a_later_piece_reads_as_data() {
        let frames: String = (0..200)
            .map(|i| format!("Class: :C{i}\n    SubClassOf: :B\n\n"))
            .collect();
        let text = format!(
            "Prefix: : <http://e/>\nOntology: <http://o>\n\nClass: :A\n    SubClassOf: :p some :D\n\n\
             {frames}DataProperty: :p\n\nDatatype: :D\n"
        );
        let tree = crate::parse(SyntaxLanguage::Manchester, text).unwrap_or_else(|e| panic!("{e}"));
        let blocks = tree.blocks();
        let reader = Reader::new(&tree, &blocks);
        let run = read_run(&reader, tree.text(), &blocks, &|_| false, 50);
        assert_eq!(sets(&run), sets(&read_all(&reader, &blocks, &|_| false)));
        let data = run.iter().flatten().flatten().flatten().any(|c| {
            matches!(&c.component, model::Component::SubClassOf(s) if format!("{:?}", s.sup).starts_with("DataSomeValuesFrom"))
        });
        assert!(data);
    }
}
