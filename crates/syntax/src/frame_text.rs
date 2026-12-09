//! The source text of an entity tab: a virtual Manchester file with the
//! frame of the entity over the documents of the closure, and the axioms of other frames below a separator. Every
//! line knows the document it comes from. The virtual file is read-only.
//!
//! Each component is written by Horned-OWL ([`model::manchester`]), as in a Manchester document; its entries in the
//! frame of the entity go into the sections of one frame, everything else (frames of other entities, misc axioms)
//! below.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use model::manchester::render_with_declarations;
use model::{Comp, ComponentStore, DocId, EntityKind, Iri};

use crate::blocks::{BlockKind, BlockNodes};
use crate::write::manchester::{entries_of, expand, view, with_header};
use crate::{SyntaxLanguage, parse};

/// The comment line between the frame of the entity and the axioms of other frames.
pub const OTHER_FRAMES: &str = "# Axioms in other frames (read-only)";

/// The order of the sections in the frame, after the Manchester grammar.
const SECTIONS: [&str; 20] = [
    "Annotations:",
    "Characteristics:",
    "EquivalentTo:",
    "SubClassOf:",
    "SubPropertyOf:",
    "SubPropertyChain:",
    "InverseOf:",
    "Domain:",
    "Range:",
    "DisjointWith:",
    "DisjointUnionOf:",
    "HasKey:",
    "Types:",
    "Facts:",
    "SameAs:",
    "DifferentFrom:",
    "DisjointClasses:",
    "EquivalentClasses:",
    "Import:",
    "Rule:",
];

/// One component of the closure for the frame text.
pub struct FramePart<'a> {
    /// Its document.
    pub doc: DocId,
    /// The store of the document, for the declarations Horned-OWL needs to write the component in a frame.
    pub store: &'a ComponentStore,
    /// The component.
    pub comp: &'a Arc<Comp>,
    /// Whether the entity's view places it in the entity's frame (not a usage or general class axiom).
    pub own: bool,
}

/// The virtual source text of an entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameText {
    /// The text.
    pub text: String,
    /// The document of each line; `None` for lines of no single document (the head, section keywords, the
    /// separator).
    pub origins: Vec<Option<DocId>>,
}

/// The frame text of the entity `iri` of `kind` (its name `name` in `prefixes`) from `parts`; `head` is the
/// document of the head line (the declaring one).
pub fn frame_text(
    kind: EntityKind,
    iri: &Iri,
    name: &str,
    head: Option<DocId>,
    parts: &[FramePart<'_>],
    prefixes: &[(String, String)],
) -> FrameText {
    let names: HashMap<String, String> = prefixes.iter().cloned().collect();
    // Entries of the frame by section, and the blocks of other frames, each with its document.
    let mut sections: BTreeMap<usize, (String, Vec<(DocId, String)>)> = BTreeMap::new();
    let mut others: Vec<(DocId, String)> = Vec::new();
    for part in parts {
        let Ok(output) = render_with_declarations(part.comp, part.store, prefixes) else {
            continue;
        };
        if output.contains("# General axioms") {
            others.push((
                part.doc,
                model::functional(part.comp, &prefix_table(prefixes)),
            ));
            continue;
        }
        let Ok(tree) = parse(SyntaxLanguage::Manchester, with_header(output)) else {
            continue;
        };
        let text = tree.text();
        let mut placed = false;
        let mut nodes = BlockNodes::new(&tree);
        for block in tree.blocks() {
            match block.kind {
                BlockKind::Frame(_) => {
                    let Some(view) = nodes.node(&block).and_then(|node| view(node, &block)) else {
                        continue;
                    };
                    let subject = block
                        .subject
                        .as_ref()
                        .and_then(|s| expand(&text.slice(s.clone()), &names));
                    let mine = subject.as_deref() == Some(iri.as_ref());
                    if mine && part.own {
                        for (keyword, entry) in entries_of(&tree, &view, false) {
                            let order = SECTIONS
                                .iter()
                                .position(|s| *s == keyword)
                                .unwrap_or(SECTIONS.len());
                            sections
                                .entry(order)
                                .or_insert_with(|| (keyword.clone(), Vec::new()))
                                .1
                                .push((part.doc, entry));
                            placed = true;
                        }
                    } else if view.has_sections() && !mine {
                        others.push((
                            part.doc,
                            text.slice(block.range.clone()).trim_end().to_owned(),
                        ));
                        placed = true;
                    }
                }
                BlockKind::Misc => {
                    others.push((
                        part.doc,
                        text.slice(block.range.clone()).trim_end().to_owned(),
                    ));
                    placed = true;
                }
                _ => {}
            }
        }
        if !placed && !part.own {
            others.push((
                part.doc,
                model::functional(part.comp, &prefix_table(prefixes)),
            ));
        }
    }

    let mut out = Lines::default();
    out.push(
        head,
        &format!("{} {name}", model::frame::frame_keyword(kind)),
    );
    for (keyword, entries) in sections.into_values() {
        out.push(None, &format!("    {keyword}"));
        let last = entries.len().saturating_sub(1);
        for (i, (doc, entry)) in entries.into_iter().enumerate() {
            let comma = if i < last { "," } else { "" };
            out.push(
                Some(doc),
                &format!("        {}{comma}", indent(&entry, "        ")),
            );
        }
    }
    if !others.is_empty() {
        out.push(None, "");
        out.push(None, OTHER_FRAMES);
        for (doc, block) in others {
            out.push(None, "");
            out.push(Some(doc), &block);
        }
    }
    FrameText {
        text: out.text,
        origins: out.origins,
    }
}

/// The text of an entry on its lines after the first, indented by `by`.
fn indent(entry: &str, by: &str) -> String {
    entry
        .lines()
        .map(str::trim_start)
        .collect::<Vec<_>>()
        .join(&format!("\n{by}    "))
}

fn prefix_table(prefixes: &[(String, String)]) -> model::Prefixes {
    prefixes.iter().cloned().collect()
}

/// Text lines with their documents.
#[derive(Default)]
struct Lines {
    text: String,
    origins: Vec<Option<DocId>>,
}

impl Lines {
    /// Appends `lines` (one or more), all from `doc`.
    fn push(&mut self, doc: Option<DocId>, lines: &str) {
        for line in lines.split('\n') {
            self.text.push_str(line);
            self.text.push('\n');
            self.origins.push(doc);
        }
    }
}

#[cfg(test)]
mod tests {
    use model::{Format, LoadOptions, load};

    use super::*;

    const MAIN: &str = "Prefix: : <http://e/>
Prefix: rdfs: <http://www.w3.org/2000/01/rdf-schema#>
Ontology: <http://e/o>
Class: A
Class: B
    SubClassOf: A
Class: C
    Annotations: rdfs:label \"C\"@en
    SubClassOf: A, hasPart some B
ObjectProperty: hasPart
";

    #[test]
    fn frame_lines_carry_their_document() {
        let parsed = load(
            MAIN.as_bytes(),
            &LoadOptions {
                format: Some(Format::Manchester),
                ..LoadOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let (store, _) = ComponentStore::from_components(parsed.components.clone());
        let doc = DocId::from_raw(1);
        let c = model::iri("http://e/C");
        let prefixes = vec![
            ("".to_owned(), "http://e/".to_owned()),
            (
                "rdfs".to_owned(),
                "http://www.w3.org/2000/01/rdf-schema#".to_owned(),
            ),
        ];
        let comps: Vec<Arc<Comp>> = parsed
            .components
            .iter()
            .filter(|comp| model::component_iris(comp).contains(&c))
            .cloned()
            .collect();
        let parts: Vec<FramePart<'_>> = comps
            .iter()
            .map(|comp| FramePart {
                doc,
                store: &store,
                comp,
                own: true,
            })
            .collect();
        let frame = frame_text(EntityKind::Class, &c, "C", Some(doc), &parts, &prefixes);
        let lines: Vec<&str> = frame.text.lines().collect();
        assert_eq!(lines[0], "Class: C", "{}", frame.text);
        assert!(frame.text.contains("    SubClassOf:\n"), "{}", frame.text);
        assert!(frame.text.contains("hasPart some B"), "{}", frame.text);
        assert!(frame.text.contains("rdfs:label \"C\"@en"), "{}", frame.text);
        assert_eq!(frame.origins.len(), lines.len(), "one per line");
        for (line, origin) in lines.iter().zip(&frame.origins) {
            let entry = line.starts_with("        ");
            assert_eq!(
                origin.is_some(),
                entry || line.starts_with("Class:"),
                "{line}"
            );
        }
    }

    #[test]
    fn axioms_of_other_frames_below_the_separator() {
        let parsed = load(
            MAIN.as_bytes(),
            &LoadOptions {
                format: Some(Format::Manchester),
                ..LoadOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let (store, _) = ComponentStore::from_components(parsed.components.clone());
        let doc = DocId::from_raw(1);
        let a = model::iri("http://e/A");
        let prefixes = vec![
            ("".to_owned(), "http://e/".to_owned()),
            (
                "rdfs".to_owned(),
                "http://www.w3.org/2000/01/rdf-schema#".to_owned(),
            ),
        ];
        let comps: Vec<Arc<Comp>> = parsed
            .components
            .iter()
            .filter(|comp| model::component_iris(comp).contains(&a))
            .cloned()
            .collect();
        let parts: Vec<FramePart<'_>> = comps
            .iter()
            .map(|comp| FramePart {
                doc,
                store: &store,
                comp,
                own: model::frame::place(comp, &a, &model::Prefixes::default()).slot
                    != model::frame::Slot::Usage,
            })
            .collect();
        let frame = frame_text(EntityKind::Class, &a, "A", Some(doc), &parts, &prefixes);
        let (own, other) = frame
            .text
            .split_once(OTHER_FRAMES)
            .unwrap_or_else(|| panic!("{}", frame.text));
        assert_eq!(own.trim(), "Class: A", "{}", frame.text);
        assert!(other.contains("Class: B"), "{}", frame.text);
        assert!(other.contains("Class: C"), "{}", frame.text);
    }
}
