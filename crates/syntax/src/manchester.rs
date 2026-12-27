//! Components of Manchester blocks, read independently by Horned-OWL for loading and span mapping.
//!
//! A block alone is no valid document, so it is wrapped in a small one: the prefix declarations, an `Ontology:`
//! keyword, and one stub line per `DataProperty:` and `Datatype:` frame of the text. Horned-OWL needs the stubs to
//! tell data from object properties (its reader collects them in a pre-pass over the whole document). The stubs'
//! own declarations are dropped again, except in the block that declares the same entity. A block gets only the stubs
//! whose local name occurs in it, to avoid parsing every data declaration again for every block.
//!
//! The writer reads parts of frames the same way: the head of a frame with one section entry tells which
//! component the entry stands for.

use std::collections::HashSet;
use std::sync::Arc;

use model::spanned::ManchesterDeclarations;
use model::{Comp, Format, LoadOptions, load};

use std::borrow::Cow;

use crate::SyntaxTree;
use crate::blocks::{Block, BlockKind, FrameKind, error_touches};
use crate::text::Text;

/// Reads blocks and parts of blocks of one Manchester text.
pub(crate) struct Reader<'t> {
    text: &'t Text,
    blocks: &'t [Block],
    prefixes: String,
    /// The stub lines that read, each with the local name a text must contain to need it.
    stubs: Vec<(String, String)>,
    stub_components: HashSet<Arc<Comp>>,
    /// Every block gets every stub, the simple former way (the oracle of the tests).
    #[cfg(test)]
    all_stubs: bool,
}

/// A `DataProperty:` or `Datatype:` frame that only one of two versions of a text has.
pub(crate) struct ChangedStub {
    line: String,
    name: String,
    /// Whether the newer version has it.
    came: bool,
}

impl ChangedStub {
    /// Whether `body` may use its entity.
    pub(crate) fn may_be_in(&self, body: &str) -> bool {
        body.contains(&self.name)
    }

    /// Its entity as the frame writes it.
    pub(crate) fn entity(&self) -> &str {
        self.line.split_whitespace().nth(1).unwrap_or_default()
    }

    /// What the frames that use its entity took it for before.
    pub(crate) fn used_as(&self) -> model::EntityKind {
        let datatype = self.line.starts_with(FrameKind::Datatype.keyword());
        match (datatype, self.came) {
            (true, true) => model::EntityKind::Class,
            (true, false) => model::EntityKind::Datatype,
            (false, true) => model::EntityKind::ObjectProperty,
            (false, false) => model::EntityKind::DataProperty,
        }
    }
}

impl<'t> Reader<'t> {
    /// A reader for the blocks `blocks` of `tree`.
    pub(crate) fn new(tree: &'t SyntaxTree, blocks: &'t [Block]) -> Reader<'t> {
        let (prefixes, stubs) = context_parts(tree, blocks);
        Reader::with_context(tree.text(), blocks, prefixes, stubs)
    }

    /// A reader for `blocks` of `text` with the prefix declarations `prefixes` and the stub lines `stubs`.
    fn with_context(
        text: &'t Text,
        blocks: &'t [Block],
        prefixes: String,
        stubs: Vec<String>,
    ) -> Reader<'t> {
        let stub_components: HashSet<Arc<Comp>> =
            read(&format!("{prefixes}Ontology:\n{}", stubs.concat()))
                .into_iter()
                .collect();
        let stubs = stubs
            .into_iter()
            .map(|line| {
                let needle = local_name(&line).to_owned();
                (line, needle)
            })
            .collect();
        Reader {
            text,
            blocks,
            prefixes,
            stubs,
            stub_components,
            #[cfg(test)]
            all_stubs: false,
        }
    }

    /// The stub lines only one of `self` and `other` has: a block without any of their names reads alike with both, as
    /// far as the stubs go.
    pub(crate) fn changed_stubs(&self, other: &Reader<'_>) -> Vec<ChangedStub> {
        let only = |a: &[(String, String)], b: &[(String, String)], came: bool| {
            let lines: HashSet<&String> = b.iter().map(|(line, _)| line).collect();
            a.iter()
                .filter(|(line, _)| !lines.contains(line))
                .map(|(line, name)| ChangedStub {
                    line: line.clone(),
                    name: name.clone(),
                    came,
                })
                .collect::<Vec<_>>()
        };
        let mut changed = only(&self.stubs, &other.stubs, false);
        changed.extend(only(&other.stubs, &self.stubs, true));
        changed
    }

    /// This reader once the frame of `stub` alone came or went.
    pub(crate) fn after(&self, stub: &ChangedStub) -> Reader<'t> {
        let mut lines: Vec<String> = self.stubs.iter().map(|(line, _)| line.clone()).collect();
        if stub.came {
            lines.push(stub.line.clone());
        } else {
            lines.retain(|line| *line != stub.line);
        }
        Reader::with_context(self.text, self.blocks, self.prefixes.clone(), lines)
    }

    /// The stub lines `body` needs: those whose local name it contains.
    fn stubs_for(&self, body: &str) -> String {
        #[cfg(test)]
        if self.all_stubs {
            return self.stubs.iter().map(|(line, _)| line.as_str()).collect();
        }
        self.stubs
            .iter()
            .filter(|(_, needle)| body.contains(needle.as_str()))
            .map(|(line, _)| line.as_str())
            .collect()
    }

    /// The components of block `index`. A block that does not read (a syntax error, or a construct Horned-OWL
    /// cannot read) has none.
    pub(crate) fn block(&self, index: usize) -> Vec<Arc<Comp>> {
        self.try_block(index).unwrap_or_default()
    }

    /// The components of block `index`, or `None` if Horned-OWL does not read it.
    pub(crate) fn try_block(&self, index: usize) -> Option<Vec<Arc<Comp>>> {
        let block = &self.blocks[index];
        let body = &*self.text.slice(block.range.clone());
        match block.kind {
            BlockKind::Prefix => prefix_reads(body).then(Vec::new),
            BlockKind::Directive
            | BlockKind::Statement
            | BlockKind::Namespaces
            | BlockKind::Element
            | BlockKind::Axiom => Some(Vec::new()),
            BlockKind::Header => try_read(&format!("{}{body}\n", self.prefixes)),
            BlockKind::Frame(_) | BlockKind::Misc => {
                let own: HashSet<Arc<Comp>> = match stub(self.text, block) {
                    Some(line) => read(&format!("{}Ontology:\n{line}", self.prefixes))
                        .into_iter()
                        .collect(),
                    None => HashSet::new(),
                };
                let comps = try_read(&format!(
                    "{}Ontology:\n{}{body}\n",
                    self.prefixes,
                    self.stubs_for(body)
                ))?;
                Some(
                    comps
                        .into_iter()
                        .filter(|c| !self.stub_components.contains(c) || own.contains(c))
                        .collect(),
                )
            }
        }
    }

    /// The components of `body`, a frame or misc axiom, read in the context of the text; the stubs' components
    /// are included, all of them: the writer subtracts the components of a frame's head from those of one of its
    /// entries, which works only if both are read with the same stubs.
    pub(crate) fn frame_text(&self, body: &str) -> Vec<Arc<Comp>> {
        let stubs: String = self.stubs.iter().map(|(line, _)| line.as_str()).collect();
        read(&format!("{}Ontology:\n{stubs}{body}\n", self.prefixes))
    }

    /// The components of the frame head `head` (`Class: :A`) alone, without the stubs: its declaration.
    pub(crate) fn frame_head(&self, head: &str) -> Vec<Arc<Comp>> {
        read(&format!("{}Ontology:\n{head}\n", self.prefixes))
    }

    /// The components of `body`, an `Ontology:` header.
    pub(crate) fn header_text(&self, body: &str) -> Vec<Arc<Comp>> {
        read(&format!("{}{body}\n", self.prefixes))
    }

    /// What a run of frames and misc axioms is read after: the prefix declarations and `Ontology:`.
    pub(crate) fn opening(&self) -> String {
        format!("{}Ontology:\n", self.prefixes)
    }

    /// The data properties and datatypes of the text, which a run of its blocks is read with: those the stub lines
    /// declare.
    pub(crate) fn declarations(&self) -> ManchesterDeclarations {
        let stubs: String = self.stubs.iter().map(|(line, _)| line.as_str()).collect();
        ManchesterDeclarations::of(&format!("{}Ontology:\n{stubs}", self.prefixes))
    }
}

/// What every block of a Manchester text is read with, line by line: the prefix declarations that read and the
/// stub lines. A change of either changes how the blocks that use them read.
pub(crate) fn context_lines(tree: &SyntaxTree, blocks: &[Block]) -> (Vec<String>, Vec<String>) {
    let (prefixes, stubs) = context_parts(tree, blocks);
    let lines = |text: String| text.lines().map(str::to_owned).collect();
    (lines(prefixes), lines(stubs.concat()))
}

/// The local name of the entity a stub line declares: what a block that uses the entity contains, whether it writes
/// a prefixed name or the full IRI. Empty if there is none, which every block contains.
fn local_name(line: &str) -> &str {
    let subject = line.split_whitespace().nth(1).unwrap_or_default();
    let subject = subject.trim_start_matches('<').trim_end_matches('>');
    subject.rsplit(['#', '/', ':']).next().unwrap_or_default()
}

/// The prefix declarations without syntax errors, and the stub lines that read.
fn context_parts(tree: &SyntaxTree, blocks: &[Block]) -> (String, Vec<String>) {
    let text = tree.text();
    let errors = tree.errors();
    let lines: Vec<Cow<'_, str>> = blocks
        .iter()
        .filter(|b| b.kind == BlockKind::Prefix)
        .filter(|b| {
            // An error touching the declaration makes it part of a broken region (see `input::broken_regions`).
            !errors.iter().any(|e| error_touches(&e.range, &b.range))
        })
        .map(|b| text.slice(b.range.clone()))
        .collect();
    let all: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let stub_lines: Vec<String> = blocks.iter().filter_map(|b| stub(text, b)).collect();
    let all_stubs: String = stub_lines.concat();
    // Mostly everything reads: one read for all, one per line only if not. A prefix or stub line that does not
    // read (an IRI Horned-OWL rejects, a stub with a prefix that is gone) would break every block read with it.
    if try_read(&format!("{all}Ontology:\n{all_stubs}")).is_some() {
        return (all, stub_lines);
    }
    let prefixes: String = if try_read(&format!("{all}Ontology:\n")).is_some() {
        all
    } else {
        lines
            .into_iter()
            .filter(|line| prefix_reads(line))
            .map(|line| format!("{line}\n"))
            .collect()
    };
    let stubs: Vec<String> = stub_lines
        .into_iter()
        .filter(|line| try_read(&format!("{prefixes}Ontology:\n{line}")).is_some())
        .collect();
    (prefixes, stubs)
}

/// Whether Horned-OWL reads the prefix declaration `line` (it rejects some IRIs tree-sitter takes). One it does
/// not read is left out of the context of the other blocks: it does not break them all.
fn prefix_reads(line: &str) -> bool {
    try_read(&format!("{line}\nOntology:\n")).is_some()
}

/// The stub line of a `DataProperty:` or `Datatype:` frame.
fn stub(text: &Text, block: &Block) -> Option<String> {
    match (block.kind, &block.subject) {
        (
            BlockKind::Frame(kind @ (FrameKind::DataProperty | FrameKind::Datatype)),
            Some(subject),
        ) => Some(format!(
            "{} {}\n",
            kind.keyword(),
            text.slice(subject.clone())
        )),
        _ => None,
    }
}

fn read(document: &str) -> Vec<Arc<Comp>> {
    try_read(document).unwrap_or_default()
}

fn try_read(document: &str) -> Option<Vec<Arc<Comp>>> {
    let options = LoadOptions {
        format: Some(Format::Manchester),
        ..LoadOptions::default()
    };
    match load(document.as_bytes(), &options) {
        Ok(parsed) => Some(parsed.components),
        Err(err) => {
            logging::debug!("a Manchester block does not read on its own", why = err);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_name_of_stubs() {
        assert_eq!(local_name("DataProperty: :hasAge\n"), "hasAge");
        assert_eq!(local_name("DataProperty: ex:hasAge\n"), "hasAge");
        assert_eq!(local_name("Datatype: <http://e/o#Age>\n"), "Age");
        assert_eq!(local_name("Datatype: <http://e/age>\n"), "age");
        assert_eq!(local_name("DataProperty: ex:\n"), "");
    }

    /// Every block of the Manchester files of the corpus reads to the same components with only the stubs it
    /// needs as with all of them.
    #[test]
    fn manchester_spans_unchanged_with_shared_reader() {
        let entries: Vec<testkit::Entry> = testkit::manifest()
            .into_iter()
            .filter(|e| e.format == "manchester")
            .collect();
        testkit::require_present(&entries);
        let mut blocks_read = 0;
        for entry in &entries {
            let Ok(text) = String::from_utf8(entry.read()) else {
                continue;
            };
            let Ok(tree) = crate::parse(crate::SyntaxLanguage::Manchester, text) else {
                continue;
            };
            let blocks = tree.blocks();
            let reader = Reader::new(&tree, &blocks);
            let mut oracle = Reader::new(&tree, &blocks);
            oracle.all_stubs = true;
            for i in 0..blocks.len() {
                let set = |comps: Option<Vec<Arc<Comp>>>| {
                    comps.map(|comps| comps.into_iter().collect::<HashSet<_>>())
                };
                assert_eq!(
                    set(reader.try_block(i)),
                    set(oracle.try_block(i)),
                    "{entry}, block {i}"
                );
                blocks_read += 1;
            }
        }
        assert!(blocks_read > 100, "only {blocks_read} blocks");
    }
}
