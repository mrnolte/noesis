//! Writing an input: the edit applied to the source text with the planned model changes.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;
use std::sync::Arc;

use model::rdf;
use model::{AxiomKey, ComponentKind, ComponentStore, Document, Kinded};

use crate::SyntaxLanguage;
use crate::block_read::Reader;
use crate::facts::connected_blocks;
use crate::source::{NextSource, Regions, SourceText, Stale, StaleMarks};
use crate::spans::{Location, RdfIndex, Span, SpanQuality};
use crate::write::{DocChange, NotWritable, TextEdit, Written, describe, ontology_iri};

use super::broken::overlapping;
use super::plan::{Analysis, analyze};
use super::turtle::carried_rejections;
use super::{GroupPlan, InputPlan};

/// An input to write with [`input_document`].
pub struct DocumentInput<'a> {
    /// The source text the edit applies to.
    pub source: &'a SourceText,
    /// The document the text belongs to.
    pub before: &'a Document,
    /// The document with the planned model changes ([`reparse`](super::reparse)) applied.
    pub after: &'a Document,
    /// The difference between `before` and `after`.
    pub change: &'a DocChange,
    /// The edit of the text.
    pub edit: &'a TextEdit,
    /// The stale components of the state the edit restores ([`SourceText::stale_marks`] of it), for undo and
    /// redo: whether a component is stale depends on the past, which the text alone does not tell. One the text
    /// lacks stays stale if its region is broken.
    pub restores: Option<&'a StaleMarks>,
    /// The blocks of the new text Horned-OWL rejects ([`Reparsed::rejected`](super::Reparsed::rejected)).
    pub rejected: &'a [Range<usize>],
    /// What planning the input on `source` found out ([`reparse`](super::reparse)); used if it fits the edit, it
    /// spares working out the edit again and, for Turtle read block by block, locating the components across the
    /// whole text.
    pub plan: Option<InputPlan>,
}

/// Applies the input's edit to its source text. Returns the new source text with its spans, broken regions and
/// stale components.
///
/// Manchester: the blocks read again must read to components of the model, and every changed or added
/// component must be among them; otherwise the input does not carry the model and is not writable. Turtle: the
/// writer does not run Horned-OWL, whose reading may imply components without triples of their own; it locates
/// the components where it finds their triples and trusts the planner's reading.
pub fn input_document(input: DocumentInput<'_>) -> Result<Written, NotWritable> {
    let DocumentInput {
        source,
        before,
        after,
        change,
        edit,
        restores,
        rejected,
        plan,
    } = input;
    let (an, group) = analysis(source, before.store(), edit, rejected, plan)?;
    let mut next = source.next_with(an.table.clone(), an.diff.clone());
    // Blocks read again although they did not change lose their spans too: their components are found anew.
    next.drop_new_blocks(
        (0..an.blocks().len()).filter(|&i| an.affected[i] && an.diff.new_to_old[i].is_some()),
    );
    let mut locate = Locate {
        source,
        store: after.store(),
        an: &an,
        restores,
        next,
        stale: BTreeMap::new(),
    };
    let keys = locate.sort_keys(change);
    match an.tree.language() {
        SyntaxLanguage::Turtle => locate.turtle(before, after, edit, group.as_ref(), keys),
        SyntaxLanguage::RdfXml => {}
        SyntaxLanguage::Manchester | SyntaxLanguage::Functional => locate.blocks(keys)?,
    }
    let Locate { next, stale, .. } = locate;
    let regions = Regions {
        broken: an.broken,
        stale,
        rejected: an.rejected,
        problems: an.problems,
    };
    let new = next.finish(an.tree, regions);
    // The text changed by the edit of the input itself.
    let edit = edit.clone().trimmed(source.text());
    debug_assert_eq!(
        &edit.apply_to(source.text()),
        new.text(),
        "the edit makes the new text"
    );
    let pieces = vec![edit.clone()];
    Ok(Written {
        source: new,
        edit,
        pieces,
        prefixes: Vec::new(),
    })
}

/// What the edit does to the text: the planner's analysis if it fits the edit, else worked out anew.
fn analysis(
    source: &SourceText,
    store: &ComponentStore,
    edit: &TextEdit,
    rejected: &[Range<usize>],
    plan: Option<InputPlan>,
) -> Result<(Analysis, Option<GroupPlan>), NotWritable> {
    if source.tree().language() == SyntaxLanguage::RdfXml {
        return Err(NotWritable::Check(
            "input in the RDF/XML source text is not supported".to_owned(),
        ));
    }
    let (an, group) = match plan.filter(|plan| plan.fits(edit, rejected)) {
        Some(plan) => (plan.analysis, plan.group),
        None => (
            analyze(source, store, edit, rejected)
                .map_err(|err| NotWritable::Check(err.to_string()))?,
            None,
        ),
    };
    if an.tree.language() == SyntaxLanguage::Turtle && an.rejected.len() != rejected.len() {
        return Err(NotWritable::Check(
            "a rejected range is no statement of the text".to_owned(),
        ));
    }
    Ok((an, group))
}

/// The keys whose spans an input can change, by what happens to them.
struct Keys {
    /// Keys to locate in the new text, and whether they must be found exactly.
    remap: Vec<(AxiomKey, bool)>,
    /// Keys of broken regions: found in the new text, or stale.
    candidates: Vec<AxiomKey>,
}

/// Manchester: the components blocks read to.
struct Found {
    /// The keys of the components.
    seen: HashSet<AxiomKey>,
    /// The new spans of each component, one per block that reads to it.
    fresh: BTreeMap<AxiomKey, Vec<Span>>,
}

/// Locating the components of the document in the text an input makes.
struct Locate<'a, 's> {
    source: &'s SourceText,
    /// The components after the input.
    store: &'a ComponentStore,
    an: &'a Analysis,
    restores: Option<&'a StaleMarks>,
    next: NextSource<'s>,
    stale: BTreeMap<AxiomKey, Stale>,
}

impl Locate<'_, '_> {
    /// A component that was stale in the state being restored, if its region is broken again.
    fn restored(&self, key: AxiomKey) -> Option<Stale> {
        let (range, item) = self.restores?.0.get(&key)?;
        let region = overlapping(&self.an.broken, range)?;
        Some(Stale {
            region,
            item: *item,
        })
    }

    /// Only the components of the blocks read again, the stale, added and removed ones can change their spans: drops
    /// the spans of those to find anew and sorts their keys.
    fn sort_keys(&mut self, change: &DocChange) -> Keys {
        let added: BTreeSet<AxiomKey> = change.added.iter().map(|(key, _)| *key).collect();
        let mut keys: BTreeSet<AxiomKey> = self.next.touched().clone();
        keys.extend(self.an.candidates.keys().copied());
        keys.extend(self.source.stale_map().keys().copied());
        keys.extend(added.iter().copied());
        keys.extend(change.removed.iter().map(|(key, _)| *key));
        let mut sorted = Keys {
            remap: Vec::new(),
            candidates: Vec::new(),
        };
        for key in keys {
            let Some(comp) = self.store.get(key) else {
                self.next.remove(key);
                continue;
            };
            if comp.kind() == ComponentKind::DocIRI {
                continue;
            }
            if self.an.candidates.contains_key(&key) {
                // Its spans outside the blocks read again stay.
                self.next.set_location(key, None);
                sorted.candidates.push(key);
                continue;
            }
            if added.contains(&key) || self.source.stale_map().contains_key(&key) {
                self.next.remove(key);
                sorted.remap.push((key, true));
                continue;
            }
            if self.next.touched().contains(&key) {
                self.next.set_location(key, None);
                sorted.remap.push((key, self.next.was_exact(key)));
            }
        }
        sorted
    }

    /// Turtle: locates the components where their triples are found.
    fn turtle(
        &mut self,
        before: &Document,
        after: &Document,
        edit: &TextEdit,
        group: Option<&GroupPlan>,
        keys: Keys,
    ) {
        let an = self.an;
        let ontology = ontology_iri(after);
        let (index, again) = self.turtle_index(group, &keys);
        let index = &index;
        let Keys {
            mut remap,
            candidates,
        } = keys;
        // Also those without a span so far: their triples may be back (undo of an edit that changed them).
        for key in again {
            if !remap.iter().any(|(k, _)| *k == key)
                && !an.candidates.contains_key(&key)
                && self.source.stale(key).is_none()
            {
                remap.push((key, false));
            }
        }
        // Imports and ontology annotations have the ontology IRI as subject: their triples are others once it
        // changes, and may be found nowhere.
        if ontology_iri(before) != ontology {
            for kind in [ComponentKind::Import, ComponentKind::OntologyAnnotation] {
                for key in self.store.by_kind(kind) {
                    if !remap.iter().any(|(k, _)| *k == key) && !an.candidates.contains_key(&key) {
                        remap.push((key, false));
                    }
                }
            }
        }
        // Horned-OWL's reading of Turtle may hold components whose own triples are not in the text (a
        // declaration implied by `rdf:type owl:TransitiveProperty`), and the writer does not run Horned-OWL:
        // components are located where their triples are found, else they have no span, as after loading.
        // The planner's reading is checked by the fuzz test against Horned-OWL's.
        for (key, _) in remap {
            let Some(comp) = self.store.get(key) else {
                continue;
            };
            let comp = Arc::new(comp.clone());
            let (found, location) = index.spans(&comp, ontology.as_ref(), an.blocks());
            let complete =
                !found.is_empty() && found.iter().all(|s| s.quality == SpanQuality::Exact);
            if !complete && let Some(at) = self.restored(key) {
                self.next.remove(key);
                self.stale.insert(key, at);
                continue;
            }
            self.next.set(key, found, location);
        }
        // A broken header leaves a stale id; other triples about its IRI no longer read as imports or
        // ontology annotations. Those components must stay stale too.
        let header_broken = self.store.ontology_ids().any(|(key, _)| {
            an.candidates.contains_key(&key) && {
                let found = self
                    .store
                    .get(key)
                    .map(|comp| {
                        index
                            .spans(&Arc::new(comp.clone()), ontology.as_ref(), an.blocks())
                            .0
                    })
                    .unwrap_or_default();
                found.is_empty() || found.iter().any(|s| s.quality != SpanQuality::Exact)
            }
        });
        for key in candidates {
            let Some(comp) = self.store.get(key) else {
                continue;
            };
            let about_ontology = matches!(
                comp.kind(),
                ComponentKind::OntologyAnnotation | ComponentKind::Import
            );
            let comp = Arc::new(comp.clone());
            let (found, location) = index.spans(&comp, ontology.as_ref(), an.blocks());
            if !(header_broken && about_ontology)
                && !found.is_empty()
                && found.iter().all(|s| s.quality == SpanQuality::Exact)
            {
                self.next.set(key, found, location);
            } else if let Some(at) = an.candidates.get(&key) {
                self.next.remove(key);
                self.stale.insert(key, *at);
            }
        }
        self.turtle_facts(edit, index);
    }

    /// Turtle: the triples to locate components in, and the components a statement read again may now hold too
    /// (a copied line): those the planner read from the statements read again, if it read them block by block,
    /// else every component with an IRI of a statement read again.
    fn turtle_index(
        &self,
        group: Option<&GroupPlan>,
        keys: &Keys,
    ) -> (RdfIndex, BTreeSet<AxiomKey>) {
        let an = self.an;
        let mut again: BTreeSet<AxiomKey> = BTreeSet::new();
        let index = match group {
            Some(group) => {
                again.extend(group.found.iter().copied());
                // The statements read, and those of the components to locate: their triples are there.
                let mut only: BTreeSet<usize> = group.blocks.clone();
                for key in keys
                    .remap
                    .iter()
                    .map(|(key, _)| *key)
                    .chain(keys.candidates.iter().copied())
                    .chain(again.iter().copied())
                {
                    only.extend(self.next.spans(key).iter().map(|s| s.block));
                }
                let changed: Vec<usize> = an.diff.changed_new().collect();
                connected_blocks(
                    &an.tree,
                    &an.table,
                    self.next.facts(),
                    &changed,
                    &mut only,
                    |_| true,
                );
                let only: Vec<usize> = only.into_iter().collect();
                RdfIndex::of_blocks(&an.tree, an.blocks(), &an.excluded, &only)
                    .name_individuals(&|label| self.store.has_anonymous(label))
            }
            None => {
                // The writer locates components across the whole text: the full index.
                let index = RdfIndex::excluding(&an.tree, &an.excluded)
                    .name_individuals(&|label| self.store.has_anonymous(label));
                let mut iris: HashSet<&str> = HashSet::new();
                for located in &index.located {
                    if !an.affected[located.block] {
                        continue;
                    }
                    // The predicate too: an ontology annotation has no other IRI.
                    iris.insert(&located.triple.predicate);
                    for term in [&located.triple.subject, &located.triple.object] {
                        if let rdf::Term::Iri(iri) = term {
                            iris.insert(iri);
                        }
                    }
                }
                for iri in iris {
                    again.extend(self.store.by_iri(&model::iri(iri)));
                }
                index
            }
        };
        (index, again)
    }

    /// Turtle: the facts of the statements the input changed. Unlike after a command, a removed component may still
    /// have its triples in the text: the same triples can mean something else after the input (a changed ontology
    /// IRI, a removed declaration), and what they mean is Horned-OWL's reading, which the planner made.
    fn turtle_facts(&mut self, edit: &TextEdit, index: &RdfIndex) {
        let an = self.an;
        let which: Vec<usize> = if an.prefixes_changed {
            (0..an.blocks().len()).collect()
        } else {
            // Also the statements whose rejection changed although they did not (a rejected statement has no
            // facts): those rejected before or now.
            let blocks = an.blocks();
            let mut which: BTreeSet<usize> = an.diff.changed_new().collect();
            for range in carried_rejections(self.source, edit)
                .iter()
                .chain(&an.rejected)
            {
                if let Ok(i) = blocks.binary_search_by_key(&range.start, |b| b.range.start) {
                    which.insert(i);
                }
            }
            which.into_iter().collect()
        };
        let edited = edit.range.start..edit.range.start + edit.text.len();
        self.next
            .update_facts(&an.tree, index, &which, an.prefixes_changed, &[edited]);
    }

    /// Manchester and Functional: locates each component in the blocks that read to it; one the model changed must
    /// be found.
    fn blocks(&mut self, keys: Keys) -> Result<(), NotWritable> {
        let Found { seen, fresh } = self.block_reads(&keys)?;
        let mut moved: BTreeSet<AxiomKey> = fresh.keys().copied().collect();
        for (key, spans) in fresh {
            let mut all = self.next.spans(key);
            all.extend(spans);
            self.next.set(key, all, None);
        }
        for &(key, _) in &keys.remap {
            moved.insert(key);
            if !seen.contains(&key) {
                if let Some(at) = self.restored(key) {
                    self.next.remove(key);
                    self.stale.insert(key, at);
                    continue;
                }
                let what = self.store.get(key).map(describe).unwrap_or_default();
                return Err(NotWritable::Check(format!(
                    "not found after the input: {what}"
                )));
            }
        }
        for key in keys.candidates {
            moved.insert(key);
            if !seen.contains(&key)
                && !self.next.has_spans(key)
                && let Some(at) = self.an.candidates.get(&key)
            {
                self.stale.insert(key, *at);
            }
        }
        // A Manchester location is the first block of the component.
        for key in moved {
            let location = self.next.spans(key).first().map(|first| Location {
                block: first.block,
                item: 0,
            });
            self.next.set_location(key, location);
        }
        Ok(())
    }

    /// Manchester and Functional: the components the blocks read again read to, with their new spans; an error if
    /// one is not in the model.
    fn block_reads(&self, keys: &Keys) -> Result<Found, NotWritable> {
        let an = self.an;
        let blocks = an.blocks();
        let mut seen: HashSet<AxiomKey> = HashSet::new();
        let mut fresh: BTreeMap<AxiomKey, Vec<Span>> = BTreeMap::new();
        for (block, comps) in an.reads.iter().enumerate() {
            let Some(comps) = comps else {
                continue;
            };
            for comp in comps {
                if comp.kind() == ComponentKind::DocIRI {
                    continue;
                }
                let Some(key) = self.store.find(comp) else {
                    // An empty header the model does not keep (a stale ontology id stays) needs no place.
                    if model::says_nothing(comp) {
                        continue;
                    }
                    return Err(NotWritable::Check(format!(
                        "the text has a component the model has not: {}",
                        describe(comp)
                    )));
                };
                seen.insert(key);
                fresh.entry(key).or_default().push(Span {
                    block,
                    ranges: vec![blocks[block].range.clone()],
                    quality: SpanQuality::Exact,
                });
            }
        }
        // A component brought back by undo may stand in a block the edit did not touch (an input in between
        // changed the prefixes, and every block was read again): look there too.
        if keys.remap.iter().any(|(key, _)| !seen.contains(key)) {
            let reader = Reader::new(&an.tree, blocks);
            for (block, b) in blocks.iter().enumerate() {
                if an.reads[block].is_some() || overlapping(&an.broken, &b.range).is_some() {
                    continue;
                }
                for comp in reader.try_block(block).unwrap_or_default() {
                    if let Some(key) = self.store.find(&comp) {
                        seen.insert(key);
                        fresh.entry(key).or_default().push(Span {
                            block,
                            ranges: vec![b.range.clone()],
                            quality: SpanQuality::Exact,
                        });
                    }
                }
            }
        }
        Ok(Found { seen, fresh })
    }
}
