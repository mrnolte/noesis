//! The source text of an entity tab: a virtual Manchester file with the
//! frame of the entity over the documents of the closure, one for each kind it is, and the axioms of other frames
//! below a separator. Every line knows the document it comes from. The virtual file is read-only.
//!
//! Each component is written by Horned-OWL ([`model::manchester`]), as in a Manchester document; its entries in the
//! frames of the entity go into the sections of one frame per kind, everything else (frames of other entities, misc
//! axioms) below.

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

/// A frame of the entity: one for each kind it is.
#[derive(Clone, Copy, Debug)]
pub struct EntityFrame {
    /// The kind.
    pub kind: EntityKind,
    /// The document of the head line: the one that declares the entity as this kind.
    pub head: Option<DocId>,
}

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

/// The sections of a frame by their place in [`SECTIONS`]: keyword and entries, each with its document.
type Sections = BTreeMap<usize, (String, Vec<(DocId, String)>)>;

/// The virtual source text of an entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameText {
    /// The text.
    pub text: String,
    /// The document of each line; `None` for lines of no single document (the head, section keywords, the
    /// separator).
    pub origins: Vec<Option<DocId>>,
}

/// The frame text of the entity `iri` from `parts`, all in names of `prefixes` that read back, with the entries of each
/// of its `frames` below the head line of that kind. Annotations are about the IRI, whatever it is: they stand once, in the
/// first frame. A frame that no document declares and no part fills is left out, unless it is the only one.
pub fn frame_text(
    frames: &[EntityFrame],
    iri: &Iri,
    parts: &[FramePart<'_>],
    prefixes: &[(String, String)],
) -> FrameText {
    let names: HashMap<String, String> = prefixes.iter().cloned().collect();
    // Entries of the frames by section, and the blocks of other frames, each with its document.
    let mut sections: Vec<Sections> = vec![Sections::new(); frames.len()];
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
        let mut annotated = false;
        let mut nodes = BlockNodes::new(&tree);
        for block in tree.blocks() {
            match block.kind {
                BlockKind::Frame(kind) => {
                    let Some(view) = nodes.node(&block).and_then(|node| view(node, &block)) else {
                        continue;
                    };
                    let subject = block
                        .subject
                        .as_ref()
                        .and_then(|s| expand(&text.slice(s.clone()), &names));
                    let mine = subject.as_deref() == Some(iri.as_ref());
                    if mine && part.own {
                        let own = frames
                            .iter()
                            .position(|f| model::frame::frame_keyword(f.kind) == kind.keyword())
                            .unwrap_or_default();
                        let mut has_annotations = false;
                        for (keyword, entry) in entries_of(&tree, &view, false) {
                            let order = SECTIONS
                                .iter()
                                .position(|s| *s == keyword)
                                .unwrap_or(SECTIONS.len());
                            let annotation = order == 0;
                            // Written again for the next kind of the IRI.
                            if annotation && annotated {
                                continue;
                            }
                            has_annotations |= annotation;
                            let Some(sections) = sections.get_mut(if annotation { 0 } else { own })
                            else {
                                continue;
                            };
                            sections
                                .entry(order)
                                .or_insert_with(|| (keyword.clone(), Vec::new()))
                                .1
                                .push((part.doc, entry));
                            placed = true;
                        }
                        annotated |= has_annotations;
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

    let name = model::tokens::field_name(iri, &prefix_table(prefixes));
    let mut out = Lines::default();
    let mut shown: Vec<(&EntityFrame, Sections)> = frames.iter().zip(sections).collect();
    if shown.iter().any(|(frame, sections)| says(frame, sections)) {
        shown.retain(|(frame, sections)| says(frame, sections));
    } else {
        shown.truncate(1);
    }
    for (i, (frame, sections)) in shown.into_iter().enumerate() {
        if i > 0 {
            out.push(None, "");
        }
        out.push(
            frame.head,
            &format!("{} {name}", model::frame::frame_keyword(frame.kind)),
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

/// Whether `frame` has a declaration or entries.
fn says(frame: &EntityFrame, sections: &Sections) -> bool {
    frame.head.is_some() || !sections.is_empty()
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
        let frames = [EntityFrame {
            kind: EntityKind::Class,
            head: Some(doc),
        }];
        let frame = frame_text(&frames, &c, &parts, &prefixes);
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
        let frames = [EntityFrame {
            kind: EntityKind::Class,
            head: Some(doc),
        }];
        let frame = frame_text(&frames, &a, &parts, &prefixes);
        let (own, other) = frame
            .text
            .split_once(OTHER_FRAMES)
            .unwrap_or_else(|| panic!("{}", frame.text));
        assert_eq!(own.trim(), "Class: A", "{}", frame.text);
        assert!(other.contains("Class: B"), "{}", frame.text);
        assert!(other.contains("Class: C"), "{}", frame.text);
    }
}
