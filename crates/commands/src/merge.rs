//! Merging a file changed on disk into its document with unsaved changes („Merge“ in the conflict dialog):
//! three-way on the level of components, with the version last read or written as the base.
//!
//! In three steps, so that the writer computes neither the diff nor the text: [`External::new`] compares the base with
//! the file read again, [`External::plan`] maps that onto the document as it is then (both on a task), and
//! [`Writer::apply_merge`] applies the plan as one transaction. Components are matched by value, not by key; where the
//! document changed or removed what the file changed or removed, the document wins and the merge counts a
//! conflict. The ontology IRI and the version IRI are merged one by one like prefixes, and a declaration that one side
//! removed stays while the other side uses it. A declaration that came from an import the document removed does not
//! come back: the merge is refused then.
//!
//! A value that both sides replaced, each by another, changes no component in both: the document has both new ones. The
//! plan names the annotations where that happened ([`Plan::both`]).
//!
//! The text is the one of the file, with its comments, order and layout, and the changes of the document written into
//! it. What the document's own text holds beside its components is not in it; the plan names it ([`Plan::lost`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use model::annotation::{self as ann, ValueType};
use model::frame::Owner;
use model::prefixes::{name_fits, namespace_fits};
use model::wellformed::Malformed;
use model::{
    Annotation, AxiomId, Comp, Component, ComponentKind, DocDiff, DocId, Document, EntityKind,
    Format, Iri, Kinded, OntologyId, ParsedOntology, Prefixes, Revision,
};
use syntax::{DocChange, PendingSource, PrefixChange, SourceText, Text, TextEdit};

use crate::apply::is_ontology_id;
use crate::{Command, Rejection, Transaction, Violation, ViolationKind, Writer};

/// The label of the transaction a merge applies.
pub const LABEL: &str = "Merge External Changes";

/// The version of a document last read or written, as the writer keeps it: the base of a merge. Each time a
/// document is saved, reloaded or merged it gets a new base, even with the same content; only the writer makes one.
#[derive(Clone, Debug)]
pub struct Base {
    pub(crate) version: Arc<Document>,
    /// The first revision with this base. Each base comes with a revision of its own, so it tells the bases of a
    /// document apart, and whether something made at a revision started from this one.
    pub(crate) since: Revision,
    /// The text of the file, if the document keeps its source text.
    pub(crate) text: Option<Text>,
}

impl Base {
    /// The version of the document.
    pub fn version(&self) -> &Arc<Document> {
        &self.version
    }
}

/// The text of a file read again.
#[derive(Debug)]
pub enum ReadText {
    /// Of a language Noesis keeps the source text of.
    Source(PendingSource),
    /// Of any other format, for its comments.
    Plain(String),
}

/// What changed in a file against the version of its document last read or written: the external side of a merge.
#[derive(Debug)]
pub struct External {
    pub(crate) doc: DocId,
    /// The base the diff starts from; the merge is refused if it is not the writer's base any more (the document
    /// was saved or reloaded meanwhile).
    pub(crate) base: Base,
    /// The components of the file against `base`.
    diff: DocDiff,
    /// The prefixes of the file, if its reader reports them.
    prefixes: Option<Vec<(String, String)>>,
    /// The file as a version of the document: the base of the next merge.
    pub(crate) theirs: Arc<Document>,
    /// The source text of `theirs`.
    pub(crate) text: Option<Arc<SourceText>>,
    /// The comments of a file without source text.
    comments: Vec<String>,
    unread: Option<usize>,
}

impl External {
    /// The file read again as `parsed` from `text`, compared with `base` (the first two stages of the diff). Takes time
    /// on a large document: call it on a task.
    pub fn new(base: Base, mut parsed: ParsedOntology, text: ReadText) -> External {
        if parsed.prefixes.is_none()
            && let ReadText::Source(source) = &text
        {
            parsed.prefixes = Some(source.prefixes());
        }
        let components = parsed.components.clone();
        let diff = model::diff(base.version.store(), parsed.components);
        let mut theirs = (*base.version).clone();
        if diff.apply(theirs.store_mut()).is_err() {
            // The diff was computed on this store, so it fits; a version without it only costs a dirty flag.
            logging::warn!(
                "cannot rebuild the file's version for the merge base",
                doc = theirs.id()
            );
        }
        if let Some(prefixes) = &parsed.prefixes {
            *theirs.prefixes_mut() = prefixes.iter().cloned().collect();
        }
        theirs.set_file(parsed.file);
        theirs.set_dirty(false);
        let mut unread = None;
        let mut comments = Vec::new();
        let text = match text {
            ReadText::Source(source) => {
                let store = theirs.store();
                let source =
                    source.into_source_text(&components, |comp| store.find(comp), &|| false);
                unread = match &source {
                    // Not a clean text either.
                    None => Some(1),
                    Some(source) => unread_line(source),
                };
                source.map(Arc::new)
            }
            ReadText::Plain(text) => {
                comments = syntax::comments(theirs.format(), &text);
                None
            }
        };
        External {
            doc: theirs.id(),
            base,
            diff,
            prefixes: parsed.prefixes,
            theirs: Arc::new(theirs),
            text,
            comments,
            unread,
        }
    }

    /// The line (from 1) of the first region of the file that did not read. What it holds would look removed on disk:
    /// such a file must not be merged.
    pub fn unread_line(&self) -> Option<usize> {
        self.unread
    }

    /// Plans the merge into the document as `trial`, a writer on its latest state ([`Writer::trial`]), has it. Takes
    /// time on a large document: call it on a task.
    pub fn plan(self: &Arc<Self>, trial: &Writer) -> Result<Plan, MergeRejection> {
        let doc = self.doc;
        trial.check_base(self)?;
        if trial.is_pending(doc) {
            return Err(MergeRejection::Rejected(Rejection::SourcePending(doc)));
        }
        let (snapshot, sources) = (trial.snapshot(), trial.sources());
        let mine = snapshot.document(doc).ok_or(MergeRejection::Stale(doc))?;
        mine.check_editable()
            .map_err(|why| MergeRejection::Rejected(Rejection::ReadOnly(vec![why])))?;
        let source = sources.get(doc);
        // Its text is in no component, and the merged text would not have it.
        if let Some(line) = source.and_then(|source| unread_line(source)) {
            return Err(MergeRejection::Unread { doc, line });
        }
        if source.is_some() && self.text.is_none() {
            return Err(MergeRejection::NoText(doc));
        }
        let (mut commands, mut conflicts) = self.commands(mine);
        let both = self.replaced_twice(mine, &commands);
        let written = loop {
            let tx = Transaction {
                label: LABEL.into(),
                commands: commands.clone(),
                expected: snapshot.revision(),
            };
            let mut round = trial.trial();
            let result = round.apply(tx).and_then(|_| {
                let merged = round.snapshot();
                match (merged.document(doc), source, &self.text) {
                    (Some(merged), Some(_), Some(theirs)) => self
                        .write(theirs, merged, with_prefixes(mine, &commands))
                        .map(Some),
                    _ => Ok(None),
                }
            });
            match result {
                Ok(written) => break written,
                Err(rejection) => match self.settle(mine, &mut commands, &rejection) {
                    None => return Err(self.refused(mine, &commands, rejection)),
                    Some(settled) => {
                        conflicts += settled;
                    }
                },
            }
        };
        let mut edits = Vec::new();
        let mut merged = None;
        if let (Some(written), Some(source)) = (written, source) {
            // Namespaces the text declares on its own, first, as in `commands`.
            let implicit = written.prefixes.into_iter().filter_map(|prefix| {
                Some(Command::SetPrefix {
                    doc,
                    prefix: prefix.name,
                    namespace: prefix.new?,
                })
            });
            commands.splice(0..0, implicit);
            edits = TextEdit::by_lines(
                &source.text().to_contiguous(),
                &written.source.text().to_contiguous(),
            );
            merged = Some(written.source);
        }
        let lost = self.lost(mine, source.map(|source| &**source), merged.as_ref());
        Ok(Plan {
            external: Arc::clone(self),
            mine: Arc::clone(mine),
            source: source.cloned(),
            commands,
            edits,
            conflicts,
            both,
            lost,
        })
    }

    /// The annotations `mine` and the file replaced, each by another value, which `mine` has beside its own after
    /// `commands`.
    fn replaced_twice(&self, mine: &Document, commands: &[Command]) -> Vec<ReplacedTwice> {
        let has = |document: &Document, comp: &Comp| {
            let mut equal = document.store().logically_equal(&comp.component);
            equal.next().is_some()
        };
        let gone: BTreeSet<Place> = self
            .diff
            .removed
            .iter()
            .filter(|(_, old)| !has(mine, old))
            .filter_map(|(_, old)| place(old))
            .collect();
        let mut both: BTreeMap<Place, (Vec<Annotation>, Vec<Annotation>)> = BTreeMap::new();
        for command in commands {
            if let Command::AddComponent { component, .. } = command
                && let Some(annotation) = ann::of_component(&component.component)
                && let Some(place) = place(component).filter(|place| gone.contains(place))
            {
                both.entry(place).or_default().1.push(annotation.clone());
            }
        }
        if both.is_empty() {
            return Vec::new();
        }
        let store = mine.store();
        let annotations = store
            .by_kind(ComponentKind::OntologyAnnotation)
            .chain(store.by_kind(ComponentKind::AnnotationAssertion));
        for comp in annotations.filter_map(|key| store.get(key)) {
            if let Some(annotation) = ann::of_component(&comp.component)
                && let Some((own, _)) = place(comp).and_then(|place| both.get_mut(&place))
                && !has(&self.base.version, comp)
                && !has(&self.theirs, comp)
            {
                own.push(annotation.clone());
            }
        }
        both.into_iter()
            .filter(|(_, (own, _))| !own.is_empty())
            .map(|((subject, ..), (mine, theirs))| ReplacedTwice {
                subject,
                mine,
                theirs,
            })
            .collect()
    }

    /// The text of the file, `theirs`, changed to hold the components of `merged` and `prefixes`.
    fn write(
        &self,
        theirs: &SourceText,
        merged: &Document,
        prefixes: Prefixes,
    ) -> Result<syntax::Written, Rejection> {
        let refused = |reason| {
            let kind = ViolationKind::NotWritable {
                doc: self.doc,
                reason,
            };
            Rejection::Invalid(vec![Violation { command: 0, kind }])
        };
        let before = &*self.theirs;
        let mut after = before.clone();
        let components = merged
            .store()
            .iter_shared()
            .map(|(_, comp)| Arc::clone(comp));
        let diff = model::diff(before.store(), components);
        let added = diff.apply(after.store_mut()).map_err(|_| {
            // The diff was computed on this store, so it fits.
            refused(syntax::NotWritable::NoForm(syntax::NoForm::NoSource))
        })?;
        let names: BTreeSet<&str> = before
            .prefixes()
            .iter()
            .chain(prefixes.iter())
            .map(|(name, _)| name)
            .collect();
        let changed = names
            .into_iter()
            .map(|name| PrefixChange {
                name: name.to_owned(),
                old: before.prefixes().get(name).map(str::to_owned),
                new: prefixes.get(name).map(str::to_owned),
            })
            .filter(|change| change.old != change.new)
            .collect();
        *after.prefixes_mut() = prefixes;
        let mut change = DocChange {
            removed: diff.removed,
            added: added.into_iter().zip(diff.added).collect(),
            prefixes: changed,
        };
        for changed in diff.changed {
            change.removed.push((changed.key, changed.old));
            change.added.push((changed.key, changed.new));
        }
        syntax::write_document(theirs, before, &after, &change).map_err(refused)
    }

    /// What of the texts of `mine` (`source`) and of the file goes with the merge into `merged`, beside components:
    /// comments either side has against the base, comments both still have, and own statements that state no
    /// component.
    fn lost(
        &self,
        mine: &Document,
        source: Option<&SourceText>,
        merged: Option<&SourceText>,
    ) -> Vec<String> {
        let of =
            |text: Option<&SourceText>| text.map_or_else(Vec::new, |text| text.tree().comments());
        let theirs = match &self.text {
            Some(text) => text.tree().comments(),
            None => self.comments.clone(),
        };
        let own = of(source);
        let merged_comments = of(merged);
        // In both, so neither side gave it up: a comment inside an axiom goes when the axiom is written anew.
        let shared = without(&own, &without(&own, &theirs));
        let mut lost: Vec<String> = Vec::new();
        for comment in without(&shared, &merged_comments) {
            if !lost.contains(&comment) {
                lost.push(comment);
            }
        }
        // No one types into RDF/XML: what `mine` has more there, Noesis wrote with an element.
        let own = match mine.format() {
            Format::RdfXml => Vec::new(),
            _ => own,
        };
        let store = mine.store();
        let both = self
            .base
            .text
            .as_ref()
            .filter(|_| merged.is_some())
            .map_or_else(Vec::new, |base| {
                // Also one the own text has: the same words may stand there for another comment.
                let gone = without(&theirs, &merged_comments);
                if gone.is_empty() {
                    return gone;
                }
                let base = syntax::comments(mine.format(), &base.to_contiguous());
                without(&gone, &without(&gone, &base))
            });
        // An own change of an axiom wrote it anew and dropped the comment: the axiom has the key it had, or another one
        // was added in its place. A comment that went with its axiom, or from an axiom that is as it was, was given up.
        if let (false, Some(text)) = (both.is_empty(), &self.text) {
            let base = self.base.version.store();
            let own_spots: HashSet<Spot> = store
                .iter_shared()
                .filter(|(key, comp)| {
                    let same = base.get_shared(*key).is_some_and(|b| Arc::ptr_eq(b, comp));
                    !same && base.find(comp).is_none()
                })
                .flat_map(|(_, comp)| spots(comp))
                .collect();
            let rewritten = base
                .iter_shared()
                .filter(|(key, old)| match store.get_shared(*key) {
                    Some(now) => !Arc::ptr_eq(now, old) && now != *old,
                    None => {
                        let mut same = store.logically_equal(&old.component);
                        same.any(|key| store.get(key).is_some_and(|now| base.find(now).is_none()))
                            || spots(old).iter().any(|spot| own_spots.contains(spot))
                    }
                });
            let blocks: BTreeSet<usize> = rewritten
                .flat_map(|(key, _)| text.spans(key))
                .map(|span| span.block)
                .collect();
            let around = |comment: &String| {
                let mut blocks = blocks.iter().filter_map(|block| text.blocks().get(*block));
                blocks.any(|block| text.text().find_in(block.range.clone(), comment).is_some())
            };
            for comment in both {
                if around(&comment) && !lost.contains(&comment) {
                    lost.push(comment);
                }
            }
        }
        let missing = |side: &[String]| !without(side, &merged_comments).is_empty();
        let base = self.base.text.as_ref().map(Text::to_contiguous);
        if missing(&own) || missing(&theirs) {
            let base = base
                .as_ref()
                .map_or_else(Vec::new, |text| syntax::comments(mine.format(), text));
            let kept = without(&merged_comments, &base);
            for side in [&own, &theirs] {
                for comment in without(&without(side, &base), &kept) {
                    if !lost.contains(&comment) {
                        lost.push(comment);
                    }
                }
            }
        }
        if let (Some(source), Some(merged), Some(text), Format::Turtle | Format::NTriples) =
            (source, merged, &self.text, mine.format())
        {
            let there: HashSet<_> = text
                .residual_triples(&self.theirs)
                .into_iter()
                .map(|residual| residual.triple)
                .collect();
            for residual in source.residual_triples(mine) {
                let statement = source.text().slice(residual.statement.clone());
                let elsewhere = there.contains(&residual.triple)
                    || base.as_ref().is_some_and(|base| base.contains(&*statement))
                    || merged
                        .text()
                        .find_in(0..merged.text().len(), &statement)
                        .is_some();
                let statement = statement.into_owned();
                if !elsewhere && !lost.contains(&statement) {
                    lost.push(statement);
                }
            }
        }
        lost
    }

    /// The commands that bring the changes of the file into `mine`, and the number of conflicts, where `mine`
    /// changed or removed what the file changed or removed in another way, or cannot take a prefix of the file, and is
    /// kept.
    pub(crate) fn commands(&self, mine: &Document) -> (Vec<Command>, usize) {
        let doc = self.doc;
        let store = mine.store();
        let id = |key| AxiomId { doc, key };
        let mut conflicts = 0;
        let mut removed = Vec::new();
        let mut replaced = Vec::new();
        let mut added = Vec::new();
        // Values added in `mine` by this merge: a file may change two components into one.
        let mut adding: HashSet<&Comp> = HashSet::new();
        // Whether `mine` holds a variant of `comp` (logically equal, other annotations) of its own: one the base did
        // not have. A variant from the base is no change of `mine` and competes with nothing.
        let base = self.base.version.store();
        let own_variant = |comp: &Comp| {
            store.logically_equal(&comp.component).any(|key| {
                store
                    .get(key)
                    .is_some_and(|mine| mine != comp && base.find(mine).is_none())
            })
        };
        for (_, old) in self.diff.removed.iter().filter(|(_, c)| !is_ontology_id(c)) {
            match store.find(old) {
                Some(key) => removed.push(Command::RemoveComponent { id: id(key) }),
                // Changed in `mine` (only its annotations, else it would not be found logically): kept.
                None if own_variant(old) => conflicts += 1,
                // Removed in both.
                None => {}
            }
        }
        for changed in self.diff.changed.iter().filter(|c| !is_ontology_id(&c.old)) {
            match (store.find(&changed.old), store.find(&changed.new)) {
                (Some(key), None) if adding.insert(&changed.new) => {
                    replaced.push(Command::ReplaceComponent {
                        id: id(key),
                        component: Arc::clone(&changed.new),
                    });
                }
                (Some(key), _) => removed.push(Command::RemoveComponent { id: id(key) }),
                // Changed alike in both.
                (None, Some(_)) => {}
                // Changed otherwise or removed in `mine`: kept.
                (None, None) => conflicts += 1,
            }
        }
        for new in self.diff.added.iter().filter(|c| !is_ontology_id(c)) {
            if store.find(new).is_some() || adding.contains(&**new) {
                continue;
            }
            if own_variant(new) {
                // Added in both with other annotations: `mine` is kept.
                conflicts += 1;
                continue;
            }
            adding.insert(new);
            added.push(Command::AddComponent {
                doc,
                component: Arc::clone(new),
            });
        }
        let (header, header_conflict) = self.header(mine);
        conflicts += usize::from(header_conflict);
        let mut prefixes = Vec::new();
        if let Some(theirs) = &self.prefixes {
            let theirs: model::Prefixes = theirs.iter().cloned().collect();
            let base = self.base.version.prefixes();
            let names: BTreeSet<&str> = base.iter().chain(theirs.iter()).map(|(n, _)| n).collect();
            for name in names {
                let (old, new) = (base.get(name), theirs.get(name));
                let now = mine.prefixes().get(name);
                if old == new || now == new {
                    continue;
                }
                // Changed in `mine` too, or to what no command may set (a relative namespace, say): kept.
                let fits = new.is_none_or(|namespace| {
                    name_fits(mine.format(), name, namespace)
                        && namespace_fits(mine.format(), name, namespace)
                });
                if now != old || !fits {
                    conflicts += 1;
                    continue;
                }
                prefixes.push(match new {
                    Some(namespace) => Command::SetPrefix {
                        doc,
                        prefix: name.to_owned(),
                        namespace: namespace.to_owned(),
                    },
                    None => Command::RemovePrefix {
                        doc,
                        prefix: name.to_owned(),
                    },
                });
            }
        }
        // Prefixes first, so that added components can be written with them.
        let mut commands = prefixes;
        commands.extend(header);
        commands.extend(removed);
        commands.extend(replaced);
        commands.extend(added);
        (commands, conflicts)
    }

    /// The command that brings the ontology IRI and the version IRI of the file into `mine`, each on its own, and
    /// whether both sides changed one of them in different ways: then `mine` is kept. Also if what comes out were a
    /// version IRI without an ontology IRI.
    fn header(&self, mine: &Document) -> (Option<Command>, bool) {
        let doc = self.doc;
        let of = |document: &Document| {
            let (key, _) = document.store().ontology_ids().next()?;
            Some((key, document.store().get_shared(key).cloned()?))
        };
        let base = of(&self.base.version).map(|(_, comp)| comp);
        let diff = &self.diff;
        let added = diff.added.iter().find(|c| is_ontology_id(c));
        let changed = diff.changed.iter().find(|c| is_ontology_id(&c.old));
        let theirs = if let Some(new) = added {
            Some(Arc::clone(new))
        } else if let Some(changed) = changed {
            Some(Arc::clone(&changed.new))
        } else if diff.removed.iter().any(|(_, c)| is_ontology_id(c)) {
            None
        } else {
            base.clone()
        };
        let (key, mine) = of(mine).unzip();
        if theirs == base || theirs == mine {
            return (None, false);
        }
        let mut conflict = false;
        let merged = if mine == base {
            theirs
        } else {
            let iris = |comp: &Option<Arc<Comp>>| match comp.as_ref().map(|c| &c.component) {
                Some(Component::OntologyID(id)) => (id.iri.clone(), id.viri.clone()),
                _ => (None, None),
            };
            let (old, new, now) = (iris(&base), iris(&theirs), iris(&mine));
            let mut field = |old: Option<Iri>, new: Option<Iri>, now: Option<Iri>| {
                if now == old {
                    return new;
                }
                conflict |= new != old && new != now;
                now
            };
            let id = OntologyId {
                iri: field(old.0, new.0, now.0),
                viri: field(old.1, new.1, now.1),
            };
            if id.iri.is_none() && id.viri.is_some() {
                return (None, true);
            }
            let ann = mine.as_ref().map(|c| c.ann.clone()).unwrap_or_default();
            Some(Arc::new(Comp {
                component: Component::OntologyID(id),
                ann,
            }))
        };
        let id = key.map(|key| AxiomId { doc, key });
        let command = match (id, merged) {
            (_, merged) if merged == mine => None,
            (Some(id), Some(component)) => Some(Command::ReplaceComponent { id, component }),
            (Some(id), None) => Some(Command::RemoveComponent { id }),
            (None, Some(component)) => Some(Command::AddComponent { doc, component }),
            (None, None) => None,
        };
        (command, conflict)
    }

    /// Changes `commands`, which `rejection` refused for `mine`, so that a declaration one side removed stays while
    /// the other side uses it, and returns the further conflicts; `None` if nothing changed, as the refusal has another
    /// reason. Each round takes a removal away or brings a declaration back, so the rounds end.
    pub(crate) fn settle(
        &self,
        mine: &Document,
        commands: &mut Vec<Command>,
        rejection: &Rejection,
    ) -> Option<usize> {
        let Rejection::Invalid(violations) = rejection else {
            return None;
        };
        let before = commands.clone();
        let mut conflicts = 0;
        for violation in violations {
            match &violation.kind {
                ViolationKind::DeclarationStillUsed { entities, .. } => {
                    for (kind, iri) in entities {
                        conflicts += keep_declaration(mine, commands, *kind, iri);
                    }
                }
                ViolationKind::MissingDeclarations { doc, entities, .. } if *doc == self.doc => {
                    for (kind, iri) in entities {
                        conflicts += self.bring_back(commands, *kind, iri);
                    }
                }
                // A text of frames has none for what is said of an entity without declaration.
                ViolationKind::NotWritable {
                    doc,
                    reason:
                        syntax::NotWritable::NeedsDeclaration(_) | syntax::NotWritable::NoForm(_),
                } if *doc == self.doc => {
                    for (kind, iri) in still_used(mine, commands) {
                        conflicts += keep_declaration(mine, commands, kind, &iri);
                    }
                    for (kind, iri) in self.newly_used(mine, commands) {
                        conflicts += self.bring_back(commands, kind, &iri);
                    }
                }
                _ => {}
            }
        }
        (*commands != before).then_some(conflicts)
    }

    /// Adds the declaration of `iri` that the document removed, as the file has it, and returns the conflicts: none if
    /// it counts already, as the file changed what the document removed.
    fn bring_back(&self, commands: &mut Vec<Command>, kind: EntityKind, iri: &Iri) -> usize {
        let changed = self.diff.changed.iter().map(|c| &c.new);
        let base = self.base.version.store();
        let (component, counts) =
            if let Some(new) = changed.into_iter().find(|c| declares(c, kind, iri)) {
                (Arc::clone(new), 0)
            } else if let Some(old) = base
                .declarations(iri)
                .filter(|(k, _)| *k == kind)
                .find_map(|(_, key)| base.get_shared(key))
            {
                (Arc::clone(old), 1)
            } else {
                return 0;
            };
        let add = Command::AddComponent {
            doc: self.doc,
            component,
        };
        if commands.contains(&add) {
            return 0;
        }
        commands.push(add);
        counts
    }

    /// The entities that components added by `commands` need and only the base declares.
    fn newly_used(&self, mine: &Document, commands: &[Command]) -> Vec<(EntityKind, Iri)> {
        let added: Vec<&Comp> = commands
            .iter()
            .filter_map(|command| match command {
                Command::AddComponent { component, .. } => Some(&**component),
                _ => None,
            })
            .collect();
        let base = self.base.version.store();
        base.declared_iris()
            .filter(|(kind, iri)| {
                !mine.store().declarations(iri).any(|(k, _)| k == *kind)
                    && added.iter().any(|comp| needs(comp, *kind, iri))
            })
            .map(|(kind, iri)| (kind, iri.clone()))
            .collect()
    }

    /// `rejection` of `commands`; with the component if one of the file is malformed, which a document takes only
    /// when it is read anew.
    pub(crate) fn refused(
        &self,
        mine: &Document,
        commands: &[Command],
        rejection: Rejection,
    ) -> MergeRejection {
        let malformed = match &rejection {
            Rejection::Invalid(violations) => violations.iter().find_map(|v| {
                let ViolationKind::Malformed(reason) = &v.kind else {
                    return None;
                };
                match commands.get(v.command)? {
                    Command::AddComponent { component, .. }
                    | Command::ReplaceComponent { component, .. } => Some((component, reason)),
                    _ => None,
                }
            }),
            _ => None,
        };
        match malformed {
            Some((component, reason)) => MergeRejection::Malformed {
                component: model::describe(component, mine.prefixes()),
                reason: reason.clone(),
            },
            None => MergeRejection::Rejected(rejection),
        }
    }
}

/// The line (from 1) of the first region of `source` that does not read.
fn unread_line(source: &SourceText) -> Option<usize> {
    let broken = source.broken().first()?;
    Some(broken.line(source.text()))
}

/// The prefixes of `mine` after `commands`.
fn with_prefixes(mine: &Document, commands: &[Command]) -> Prefixes {
    let mut prefixes = mine.prefixes().clone();
    for command in commands {
        match command {
            Command::SetPrefix {
                prefix, namespace, ..
            } => {
                prefixes.set(prefix.clone(), namespace.clone());
            }
            Command::RemovePrefix { prefix, .. } => {
                prefixes.remove(prefix);
            }
            _ => {}
        }
    }
    prefixes
}

/// `texts` without those of `others`, each taken out as often as it is there.
fn without(texts: &[String], others: &[String]) -> Vec<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for other in others {
        *counts.entry(other).or_default() += 1;
    }
    texts
        .iter()
        .filter(|text| match counts.get_mut(text.as_str()) {
            Some(count) if *count > 0 => {
                *count -= 1;
                false
            }
            _ => true,
        })
        .cloned()
        .collect()
}

/// What a component says something of: its kind and an entity whose frame it stands in; for an annotation its subject and
/// property. An own component at the spot of one that went may be that one, written anew.
#[derive(PartialEq, Eq, Hash)]
enum Spot {
    Annotation(Option<String>, String),
    Axiom(ComponentKind, Owner),
}

fn spots(comp: &Comp) -> Vec<Spot> {
    if let Some((subject, property, _)) = place(comp) {
        return vec![Spot::Annotation(subject, property)];
    }
    let owners = model::frame::owners(comp).into_iter();
    owners
        .map(|owner| Spot::Axiom(comp.kind(), owner))
        .collect()
}

/// Where an annotation stands: subject (`None`: the ontology), property and language. Two annotations at one place say
/// the same in other words.
type Place = (Option<String>, String, String);

/// The place of `comp`, an annotation. An individual without an IRI is its node here (`_:x`); one the text gives no label
/// has another in each version of the document, so nothing is at its place in two of them.
fn place(comp: &Comp) -> Option<Place> {
    let parts = ann::parts(ann::of_component(&comp.component)?);
    let subject = match &comp.component {
        Component::OntologyAnnotation(_) => None,
        assertion => {
            Some(ann::assertion_subject(assertion).or_else(|| ann::assertion_node(assertion))?)
        }
    };
    let language = match parts.value_type {
        ValueType::Language(tag) => tag.to_lowercase(),
        _ => String::new(),
    };
    Some((subject, parts.property, language))
}

fn declares(comp: &Comp, kind: EntityKind, iri: &Iri) -> bool {
    model::declared(&comp.component) == Some((kind, iri))
}

/// Whether `comp` uses the entity or says something of it in an annotation, which stands in its frame.
fn needs(comp: &Comp, kind: EntityKind, iri: &Iri) -> bool {
    let facts = model::facts::facts(comp);
    let subject = match &facts.shape {
        model::facts::Shape::AnnotationAssertion { subject, .. } => subject.as_ref(),
        _ => None,
    };
    subject == Some(iri) || facts.uses.iter().any(|(k, i)| *k == kind && i == iri)
}

/// Takes the removals of the declaration of `iri` in `mine` out of `commands`; returns how many.
fn keep_declaration(
    mine: &Document,
    commands: &mut Vec<Command>,
    kind: EntityKind,
    iri: &Iri,
) -> usize {
    let before = commands.len();
    commands.retain(|command| match command {
        Command::RemoveComponent { id } => !mine
            .store()
            .get(id.key)
            .is_some_and(|comp| declares(comp, kind, iri)),
        _ => true,
    });
    before - commands.len()
}

/// The entities whose declaration `commands` remove from `mine` while something else in it needs them.
fn still_used(mine: &Document, commands: &[Command]) -> Vec<(EntityKind, Iri)> {
    let store = mine.store();
    let removed: HashSet<_> = commands
        .iter()
        .filter_map(|command| match command {
            Command::RemoveComponent { id } => Some(id.key),
            _ => None,
        })
        .collect();
    commands
        .iter()
        .filter_map(|command| match command {
            Command::RemoveComponent { id } => model::declared(&store.get(id.key)?.component),
            _ => None,
        })
        .filter(|(kind, iri)| {
            let mut left = store.by_iri(iri).filter(|key| !removed.contains(key));
            left.any(|key| store.get(key).is_some_and(|comp| needs(comp, *kind, iri)))
        })
        .map(|(kind, iri)| (kind, iri.clone()))
        .collect()
}

/// A merge worked out for a document as it was then ([`External::plan`]), for [`Writer::apply_merge`].
#[derive(Debug)]
pub struct Plan {
    pub(crate) external: Arc<External>,
    /// The document it was planned on.
    pub(crate) mine: Arc<Document>,
    /// The source text it was planned on.
    pub(crate) source: Option<Arc<SourceText>>,
    pub(crate) commands: Vec<Command>,
    /// What makes the merged text of `source`.
    pub(crate) edits: Vec<TextEdit>,
    pub(crate) conflicts: usize,
    pub(crate) both: Vec<ReplacedTwice>,
    lost: Vec<String>,
}

impl Plan {
    /// The text that goes with the merge and that no component holds: comments and statements typed in the document
    /// since its base, comments of the file where its text is not kept, and those inside an axiom that is written anew
    /// for a change of the document. The user has to agree.
    pub fn lost(&self) -> &[String] {
        &self.lost
    }

    /// The annotations both sides replaced: no conflict, as the document has the values of both afterwards.
    pub fn both(&self) -> &[ReplacedTwice] {
        &self.both
    }
}

/// An annotation that the document and its file replaced since the base, each by another value: in the same language, if
/// it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplacedTwice {
    /// The IRI it is said of, or the node (`_:x`) of an individual without one; `None` for the ontology.
    pub subject: Option<String>,
    /// The new values of the document; all of one property.
    pub mine: Vec<Annotation>,
    /// The new values of the file, of the same property.
    pub theirs: Vec<Annotation>,
}

/// What a merge did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merged {
    /// The applied transaction; empty if the file brought nothing new.
    pub applied: crate::Applied,
    /// The changes where the document was kept against the file.
    pub conflicts: usize,
    /// The annotations of which it has the values of both now.
    pub both: Vec<ReplacedTwice>,
}

/// Why a merge was refused. Nothing changed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MergeRejection {
    /// The document was saved, reloaded or removed since the file was compared: compare again.
    #[error("{0} was saved or reloaded since its file was compared")]
    Stale(DocId),
    /// The document changed since the merge was planned: plan again.
    #[error("{0} changed since its merge was planned")]
    Changed(DocId),
    /// The document has a source text, and the file is one Noesis cannot keep the text of (another encoding).
    #[error("the file of {0} has no source text")]
    NoText(DocId),
    /// The document's own text has a region that does not read, which the merged text would not have.
    #[error("the text of {doc} has a syntax error in line {line}")]
    Unread {
        /// The document.
        doc: DocId,
        /// The line, counted from 1.
        line: usize,
    },
    /// The file holds a malformed component that the merge would have to add.
    #[error(
        "the file holds {component}, which is malformed ({reason}); correct it there, or take the file"
    )]
    Malformed {
        /// The component in Functional Syntax.
        component: String,
        /// The first structural rule it violates.
        reason: Malformed,
    },
    /// The writer refused the transaction.
    #[error(transparent)]
    Rejected(Rejection),
}
