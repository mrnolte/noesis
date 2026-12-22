//! Language findings: axioms outside OWL 2 DL
//! (`owl.profile-violation`) and beyond a target of their ontology or of an imports closure they are in
//! (`project.profile-exceeded`).
//!
//! A source of its own beside the rules of the analysis, like the web probes: the check of the project does not wait
//! for it, and it does not wait for the check. A task ([`Checking`]) goes through the components and checks each by
//! itself (`model::language::breach`): what it finds is told at once, before any expressivity or profile is known.
//! The violations that need the other components (simple properties, declarations, chain cycles) follow from the
//! [`Language`](model::language::Language) of the ontology once it is built or followed. Later runs visit only the
//! components that changed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use model::language::{
    Breach, Described, Expressivity, Profile, Scope, Target, Violation, breach, construct_title,
    constructs_of, describe, is_undeclared,
};
use model::{AxiomId, Comp, DocId, Document, Snapshot};
use tasks::{Task, TaskCtx, TaskError, TaskKind};

use super::{Diagnostic, RichText, Severity, locate::Locator, rules};
use crate::language::Computed;
use crate::language::key::{Closure, ModelKey, Place};
use crate::language_details::place_in;
use crate::project::ProjectState;

/// The rules this source makes; a new run replaces their problems.
pub(crate) const RULES: [&str; 4] = [
    rules::OWL_PROFILE_VIOLATION,
    rules::PROJECT_PROFILE_EXCEEDED,
    rules::PROJECT_TARGET_UNUSABLE,
    rules::PROJECT_LANGUAGE_CHECK_FAILED,
];

/// Whose target a finding is against.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Side {
    /// The ontology itself.
    Ontology,
    /// Its imports closure.
    Closure,
}

/// What breaks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum What {
    /// Constructs beyond a description logic name.
    Beyond(Expressivity),
    /// A violation of a profile.
    Violation(Described),
}

/// One finding: an axiom (or an IRI) against the target of `owner` on `side`; `target` `None` is OWL 2 DL itself
/// (`owl.profile-violation`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Hit {
    owner: DocId,
    side: Side,
    target: Option<Target>,
    what: What,
}

/// The targets of the project's ontologies, as the settings give them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Targets {
    /// Each project document's ontology and closure targets.
    by_doc: BTreeMap<DocId, (Vec<Target>, Vec<Target>)>,
    /// Entries that do not apply: the file and why.
    unusable: Vec<(settings::FileKey, String)>,
}

impl Targets {
    /// The targets in the settings of `state` for the documents of `snapshot`.
    pub(crate) fn read(state: &ProjectState, snapshot: &Snapshot) -> Targets {
        let mut targets = Targets::default();
        let Some(root) = state.settings_root() else {
            return targets;
        };
        let entries = state.settings().language_targets();
        for entry in entries {
            let doc = snapshot
                .documents()
                .find(|d| settings::FileKey::of(root, d.path()) == entry.file);
            let Some(doc) = doc else {
                targets
                    .unusable
                    .push((entry.file, "the project has no such file".to_owned()));
                continue;
            };
            match read_entry(&entry) {
                Ok(read) => {
                    targets.by_doc.insert(doc.id(), read);
                }
                Err(why) => targets.unusable.push((entry.file, why)),
            }
        }
        targets
    }

    /// The targets of `doc`: of the ontology and of its closure.
    pub(crate) fn of(&self, doc: DocId) -> (Vec<Target>, Vec<Target>) {
        self.by_doc.get(&doc).cloned().unwrap_or_default()
    }
}

/// The targets `entry` sets, of the ontology and of its closure; an entry with a text that is no target sets none.
pub(crate) fn read_entry(
    entry: &settings::LanguageTarget,
) -> Result<(Vec<Target>, Vec<Target>), String> {
    let read = |texts: &[String]| {
        let targets = texts
            .iter()
            .map(|t| {
                t.parse::<Target>()
                    .map_err(|e| format!("„{t}“ is no profile or description logic name: {e}"))
            })
            .collect::<Result<Vec<Target>, String>>()?;
        order(targets)
    };
    Ok((read(&entry.ontology)?, read(&entry.closure)?))
}

/// `targets` in their order (profiles DL, EL, QL, RL, then the name), each once; more than one description logic name
/// is no target.
pub(crate) fn order(mut targets: Vec<Target>) -> Result<Vec<Target>, String> {
    let rank = |t: &Target| match t {
        Target::Profile(p) => [Profile::OWL2DL, Profile::EL, Profile::QL, Profile::RL]
            .iter()
            .position(|q| q == p)
            .unwrap_or(4),
        Target::Name(_) => 5,
    };
    targets.sort_by_key(rank);
    targets.dedup();
    if targets
        .iter()
        .filter(|t| matches!(t, Target::Name(_)))
        .count()
        > 1
    {
        return Err("more than one description logic name".to_owned());
    }
    Ok(targets)
}

/// What the findings are of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Frame {
    targets: Targets,
    /// The project documents (checked against OWL 2 DL and their targets).
    project: BTreeSet<DocId>,
    /// The closures of the documents with a closure target, the document first.
    closures: BTreeMap<DocId, Vec<DocId>>,
}

impl Frame {
    /// The documents whose components are checked.
    fn documents(&self) -> BTreeSet<DocId> {
        self.project
            .iter()
            .copied()
            .chain(self.closures.values().flatten().copied())
            .collect()
    }

    /// The findings of `comp` in `doc` by itself.
    fn hits(&self, doc: DocId, comp: &Comp) -> Vec<Hit> {
        let mut out = Vec::new();
        let mut push = |owner, side, target: Option<Target>| {
            let checked = target.unwrap_or(Target::Profile(Profile::OWL2DL));
            match breach(checked, comp) {
                Some(Breach::Beyond(beyond)) => out.push(Hit {
                    owner,
                    side,
                    target,
                    what: What::Beyond(beyond),
                }),
                Some(Breach::Violations(violations)) => {
                    for violation in violations {
                        out.push(Hit {
                            owner,
                            side,
                            target,
                            what: What::Violation(describe(&violation)),
                        });
                    }
                }
                None => {}
            }
        };
        let dl = Target::Profile(Profile::OWL2DL);
        let (ontology, _) = self.targets.of(doc);
        if self.project.contains(&doc) {
            push(doc, Side::Ontology, None);
            for target in ontology.iter().filter(|t| **t != dl) {
                push(doc, Side::Ontology, Some(*target));
            }
        }
        for (owner, closure) in &self.closures {
            if !closure.contains(&doc) {
                continue;
            }
            for target in self.targets.of(*owner).1 {
                // Said already: OWL 2 DL of a project document, the same target of the ontology itself.
                let said = (target == dl && self.project.contains(&doc))
                    || (*owner == doc && ontology.contains(&target));
                if !said {
                    push(*owner, Side::Closure, Some(target));
                }
            }
        }
        out
    }
}

/// The findings and what they are of.
#[derive(Default)]
struct State {
    frame: Frame,
    /// The version of each document the findings are of.
    docs: HashMap<DocId, Arc<Document>>,
    /// The findings of each component by itself.
    local: HashMap<AxiomId, Vec<Hit>>,
    /// The findings that need the other components: at an axiom, or at an IRI in a document.
    global: Vec<(Place, Hit)>,
    /// The global checks that failed in the last finished run: shown as problems, tried again with the next run.
    failed: Vec<Failure>,
    /// What the last finished run was of; `None` while none finished.
    done: Option<RunKey>,
    /// Whether a run is under way, and what was asked for while it ran.
    run: Run,
}

/// What a run is of: the model and the targets. A run is done for a key, and one asked for
/// with another key runs again.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RunKey {
    model: ModelKey,
    targets: Targets,
}

impl RunKey {
    fn of(snapshot: &Snapshot, targets: &Targets) -> RunKey {
        RunKey {
            model: ModelKey::of(snapshot),
            targets: targets.clone(),
        }
    }
}

/// Whether a run is under way. Kept under the same lock as `done`, so that a request while a run ends is either seen
/// by that run or starts the next.
#[derive(Default)]
struct Run {
    running: bool,
    /// The latest key asked for while running.
    wanted: Option<RunKey>,
}

/// A global check that did not finish: the language of `doc` in `scope` could not be computed for `profile`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Failure {
    doc: DocId,
    side: Side,
    profile: Profile,
}

/// The language findings of a project; shared by the states of one opening (reloads), like the web probes.
#[derive(Default)]
pub(crate) struct LanguageFindings {
    state: Mutex<State>,
}

impl std::fmt::Debug for LanguageFindings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LanguageFindings")
    }
}

impl LanguageFindings {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a run is under way.
    pub(crate) fn is_running(&self) -> bool {
        self.lock().run.running
    }

    /// Whether a run must start for `snapshot` and `targets` (none runs, and the last one was of another model or
    /// other targets); marks one as running if so. While one runs, it notes the request: that run goes on until it
    /// is done for it.
    pub(crate) fn needs_run(&self, snapshot: &Snapshot, targets: &Targets) -> bool {
        let key = RunKey::of(snapshot, targets);
        let mut state = self.lock();
        if state.run.running {
            // A request for what the last run was of is no new request; one for another state is.
            if state.done.as_ref() != Some(&key) {
                state.run.wanted = Some(key);
            }
            return false;
        }
        if state.done.as_ref() == Some(&key) {
            return false;
        }
        state.run.running = true;
        true
    }

    /// Ends the run if it is done for `now` and for what was asked meanwhile; `false` if it must go on.
    fn finish(&self, now: &RunKey) -> bool {
        let mut state = self.lock();
        let wanted = state.run.wanted.take();
        let done = state.done.as_ref();
        if done == Some(now) && wanted.as_ref().is_none_or(|w| Some(w) == done) {
            state.run.running = false;
            true
        } else {
            false
        }
    }

    /// The run ended otherwise (closed, failed): the next request may start one.
    fn abandon(&self) {
        let mut state = self.lock();
        state.run = Run::default();
    }

    /// The problems of the findings in `snapshot` (findings of components that are gone are left out).
    pub(crate) fn diagnostics(
        &self,
        state: &ProjectState,
        snapshot: &Snapshot,
        sources: &syntax::Sources,
    ) -> Vec<Diagnostic> {
        let locator = Locator { snapshot, sources };
        let found = self.lock();
        let mut out = Vec::new();
        for (file, why) in &found.frame.targets.unusable {
            out.push(unusable(state, file, why));
        }
        // Read-only imports: once per import, owner and target.
        let mut imports: BTreeMap<(DocId, DocId, String), (BTreeSet<AxiomId>, Hit)> =
            BTreeMap::new();
        let project = &found.frame.project;
        // OWL 2 DL is about the project's own ontologies; what lies in an import alone shows the Language window.
        let shown = |doc: DocId, hit: &Hit| hit.target.is_some() || project.contains(&doc);
        let mut at_axiom = |id: AxiomId, hit: &Hit, out: &mut Vec<Diagnostic>| {
            if snapshot.component(id).is_none() || !shown(id.doc, hit) {
                return;
            }
            let editable = snapshot
                .document(id.doc)
                .is_some_and(|d| d.editable().is_editable());
            if hit.side == Side::Closure && !editable && id.doc != hit.owner {
                let target = hit.target.map(|t| t.to_string()).unwrap_or_default();
                // An axiom can violate a profile in several ways.
                imports
                    .entry((id.doc, hit.owner, target))
                    .or_insert_with(|| (BTreeSet::new(), hit.clone()))
                    .0
                    .insert(id);
                return;
            }
            let location = locator.locate(&analysis::Target::Component { id, iri: None });
            out.push(diagnostic(snapshot, hit, location, None));
        };
        for (id, hits) in &found.local {
            for hit in hits {
                at_axiom(*id, hit, &mut out);
            }
        }
        for (place, hit) in &found.global {
            match place {
                Place::Axiom(id) => at_axiom(*id, hit, &mut out),
                Place::Iri(doc, iri) => {
                    if snapshot.document(*doc).is_none() || !shown(*doc, hit) {
                        continue;
                    }
                    let location = locator.locate(&analysis::Target::Entity {
                        doc: *doc,
                        iri: iri.clone(),
                    });
                    out.push(diagnostic(snapshot, hit, location, None));
                }
            }
        }
        for ((import, _, _), (axioms, hit)) in imports {
            let location = locator.locate(&analysis::Target::Header {
                doc: import,
                part: analysis::HeaderPart::OntologyIri,
            });
            out.push(diagnostic(snapshot, &hit, location, Some(axioms.len())));
        }
        for failure in &found.failed {
            if snapshot.document(failure.doc).is_none() {
                continue;
            }
            let location = locator.locate(&analysis::Target::Header {
                doc: failure.doc,
                part: analysis::HeaderPart::OntologyIri,
            });
            out.push(check_failed(snapshot, failure, location));
        }
        out
    }

    /// Forgets the findings of documents that are no longer checked and of components that changed between the
    /// version checked and `now`; returns the components to check. Everything with another frame.
    fn prepare(&self, frame: &Frame, snapshot: &Snapshot) -> Vec<(DocId, Vec<AxiomId>)> {
        let mut state = self.lock();
        if state.frame != *frame {
            *state = State {
                frame: frame.clone(),
                run: std::mem::take(&mut state.run),
                ..State::default()
            };
        }
        let wanted = frame.documents();
        state.docs.retain(|doc, _| wanted.contains(doc));
        state.local.retain(|id, _| wanted.contains(&id.doc));
        let mut visit = Vec::new();
        for doc in wanted {
            let Some(new) = snapshot.document(doc) else {
                continue;
            };
            let keys = match state.docs.get(&doc).cloned() {
                Some(old) if Arc::ptr_eq(&old, new) => continue,
                Some(old) => {
                    let mut keys = Vec::new();
                    for (comp, added) in old.store().changes(new.store()) {
                        if added {
                            keys.extend(new.store().find(comp));
                        } else if let Some(key) = old.store().find(comp) {
                            state.local.remove(&AxiomId { doc, key });
                        }
                    }
                    keys
                }
                None => new.store().iter().map(|(key, _)| key).collect(),
            };
            state.docs.insert(doc, Arc::clone(new));
            visit.push((
                doc,
                keys.into_iter().map(|key| AxiomId { doc, key }).collect(),
            ));
        }
        visit
    }

    /// Keeps findings of components checked.
    fn add(&self, found: Vec<(AxiomId, Vec<Hit>)>) {
        let mut state = self.lock();
        for (id, hits) in found {
            if hits.is_empty() {
                state.local.remove(&id);
            } else {
                state.local.insert(id, hits);
            }
        }
    }
}

/// The problem of a target entry that does not apply.
fn unusable(state: &ProjectState, file: &settings::FileKey, why: &str) -> Diagnostic {
    let path = state.root.join(settings::PROJECT_SETTINGS);
    let location = super::Location {
        file: path.into(),
        line: None,
        column: None,
        range: None,
        doc: None,
        axiom: None,
        anchor: None,
        view: None,
    };
    Diagnostic::new(
        rules::PROJECT_TARGET_UNUSABLE,
        Severity::WeakWarning,
        location,
        RichText::new().text(format!("The language target of {file} does not apply")),
        RichText::new().text(format!(
            "{why}. Set the target again in the metrics of the ontology, or remove the entry from \
             .noesis/settings.toml."
        )),
    )
}

/// The problem of a global check that did not finish: its findings may be missing until the next run.
fn check_failed(snapshot: &Snapshot, failure: &Failure, location: super::Location) -> Diagnostic {
    let scope = match failure.side {
        Side::Ontology => "",
        Side::Closure => " (imports closure)",
    };
    Diagnostic::new(
        rules::PROJECT_LANGUAGE_CHECK_FAILED,
        Severity::Error,
        location,
        RichText::new().text(format!(
            "Language check of {} failed for OWL 2 {}{scope}",
            crate::names::doc_label(snapshot, failure.doc),
            model::language::profile_name(failure.profile),
        )),
        RichText::new().text(
            "An internal error. Findings for this target may be missing; it runs again after the next change.",
        ),
    )
}

/// The text of `described` with its IRIs as references.
pub(crate) fn rich(described: &Described) -> RichText {
    let mut text = RichText::new();
    let mut iris = described.iris.iter();
    for (i, part) in described.text.split("{}").enumerate() {
        if i > 0
            && let Some(iri) = iris.next()
        {
            text = text.entity(iri);
        }
        if !part.is_empty() {
            text = text.text(part.to_owned());
        }
    }
    text
}

/// The problem of `hit` at `location`; with `count`, the axioms of a read-only import together.
fn diagnostic(
    snapshot: &Snapshot,
    hit: &Hit,
    location: super::Location,
    count: Option<usize>,
) -> Diagnostic {
    let what = match &hit.what {
        What::Beyond(beyond) => {
            let constructs: Vec<String> = constructs_of(*beyond)
                .into_iter()
                .map(|c| format!("{} ({c})", construct_title(c)))
                .collect();
            RichText::new().text(format!("Uses {}", constructs.join(", ")))
        }
        What::Violation(described) => rich(described),
    };
    let (rule, message, detail) = match hit.target {
        None => (
            rules::OWL_PROFILE_VIOLATION,
            what.text(", outside OWL 2 DL"),
            RichText::new().text(
                "DL reasoners accept only OWL 2 DL; outside it most tools read the ontology as OWL 2 Full.",
            ),
        ),
        Some(target) => {
            let whose = match hit.side {
                Side::Ontology => format!("of {}", crate::names::doc_label(snapshot, hit.owner)),
                Side::Closure => {
                    format!("of the imports closure of {}", crate::names::doc_label(snapshot, hit.owner))
                }
            };
            let message = match count {
                Some(n) => RichText::new().text(format!(
                    "{n} axiom{} beyond the target {target} {whose}",
                    if n == 1 { " is" } else { "s are" }
                )),
                None => what.text(format!(", beyond the target {target} {whose}")),
            };
            (
                rules::PROJECT_PROFILE_EXCEEDED,
                message,
                RichText::new().text(
                    "The target says which reasoners and tools the ontology is meant for. Change it in the \
                     metrics of the ontology, or in the Language window.",
                ),
            )
        }
    };
    let mut d = Diagnostic::new(rule, Severity::Warning, location.clone(), message, detail);
    d.id = format!(
        "{:016x}",
        analysis::FindingId::of(
            rule,
            // OWL 2 DL is one problem wherever it is seen from; a target's is one per owner, an import's whatever its
            // axioms violate.
            &match (hit.target, count) {
                (None, _) => format!("{:?}|{:?}|{:?}", location.axiom, location.file, hit.what),
                (Some(_), None) => format!("{:?}|{:?}|{:?}", location.axiom, location.file, hit),
                (Some(target), Some(_)) => format!("{:?}|{:?}|{target}", location.file, hit.owner),
            }
        )
        .0
    );
    d.origin = super::Origin::Fixed(vec![super::fixes::Planned::go("Go to Axiom", location)]);
    d
}

/// Checks language findings on a task: first each component by itself, told in
/// batches as they come; then what needs the other components, from the languages of the ontologies.
pub(crate) struct Checking {
    pub(crate) state: Arc<ProjectState>,
    /// The latest snapshot (each round takes it anew).
    pub(crate) snapshot: Box<dyn Fn() -> Snapshot + Send>,
    /// The closure of a document in a snapshot, the document first (as the languages count it).
    pub(crate) closure: Box<dyn Fn(DocId) -> Option<Closure> + Send>,
    /// Runs `f` on the language of a document in a scope, built or followed to its closure as it is now;
    /// [`Computed::Gone`] if the document or the project is gone, [`Computed::Failed`] if the computation panicked.
    #[allow(clippy::type_complexity)]
    pub(crate) language: Box<
        dyn Fn(
                DocId,
                Scope,
                &mut dyn FnMut(&mut model::language::Language) -> Vec<Violation>,
            ) -> Computed<Vec<Violation>>
            + Send,
    >,
    /// Tells the views that findings came (not more often than every 250 ms but at the end).
    pub(crate) announce: Box<dyn Fn() + Send>,
}

/// How often findings are told while a run goes.
const TELL: Duration = Duration::from_millis(250);

impl Checking {
    /// The frame of `snapshot`: targets, project documents, closures.
    fn frame(&self, snapshot: &Snapshot) -> Frame {
        let targets = Targets::read(&self.state, snapshot);
        let project = super::context::context(&self.state, snapshot).project;
        let closures = targets
            .by_doc
            .iter()
            .filter(|(doc, (_, closure))| !closure.is_empty() && project.contains(doc))
            .filter_map(|(doc, _)| {
                let docs = (self.closure)(*doc)?;
                Some((*doc, docs.into_iter().map(|(d, _)| d).collect()))
            })
            .collect();
        Frame {
            targets,
            project,
            closures,
        }
    }

    /// One run over `snapshot`; `Err` when the project closed.
    fn round(&self, ctx: &TaskCtx<()>, snapshot: &Snapshot) -> Result<(), TaskError> {
        let findings = &self.state.language_findings;
        let frame = self.frame(snapshot);
        let visit = findings.prepare(&frame, snapshot);
        let total: usize = visit.iter().map(|(_, ids)| ids.len()).sum::<usize>().max(1);
        let mut done = 0;
        let mut batch: Vec<(AxiomId, Vec<Hit>)> = Vec::new();
        let mut told = Instant::now();
        for (doc, ids) in visit {
            ctx.step(format!("Check {}", crate::names::doc_label(snapshot, doc)));
            for id in ids {
                done += 1;
                if done % 1024 == 0 {
                    ctx.checkpoint()?;
                    if self.state.is_closed() {
                        return Err(TaskError::Cancelled);
                    }
                    ctx.progress(0.8 * done as f32 / total as f32);
                    if told.elapsed() >= TELL && !batch.is_empty() {
                        findings.add(std::mem::take(&mut batch));
                        (self.announce)();
                        told = Instant::now();
                    }
                }
                if let Some(comp) = snapshot.component(id) {
                    batch.push((id, frame.hits(doc, comp)));
                }
            }
        }
        findings.add(batch);
        (self.announce)();
        // What needs the other components: OWL 2 DL and the profile targets of each project document.
        ctx.step("Check Simple Properties and Declarations");
        let mut global = Vec::new();
        let mut failed = Vec::new();
        for doc in &frame.project {
            if self.state.is_closed() {
                return Err(TaskError::Cancelled);
            }
            // The documents of its languages, in their order: their violations are placed within their scope's.
            let docs: Vec<DocId> = (self.closure)(*doc)
                .map(|docs| docs.into_iter().map(|(d, _)| d).collect())
                .unwrap_or_else(|| vec![*doc]);
            let (ontology, closure) = frame.targets.of(*doc);
            let mut wanted: Vec<(Scope, Side, Option<Target>, Profile)> =
                vec![(Scope::Document, Side::Ontology, None, Profile::OWL2DL)];
            for target in ontology {
                if let Target::Profile(p) = target
                    && p != Profile::OWL2DL
                {
                    wanted.push((Scope::Document, Side::Ontology, Some(target), p));
                }
            }
            for target in closure {
                if let Target::Profile(p) = target {
                    wanted.push((Scope::Closure, Side::Closure, Some(target), p));
                }
            }
            for (scope, side, target, profile) in wanted {
                let violations = match (self.language)(*doc, scope, &mut |language| {
                    language.global_violations(profile)
                }) {
                    Computed::Done(violations) => violations,
                    // The project closed: nothing to keep. Otherwise the document is gone from the latest model
                    // (closed, reloaded): its findings go with it.
                    Computed::Gone if self.state.is_closed() => return Err(TaskError::Cancelled),
                    Computed::Gone => continue,
                    Computed::Failed => {
                        failed.push(Failure {
                            doc: *doc,
                            side,
                            profile,
                        });
                        continue;
                    }
                };
                // Undeclared IRIs have their own rule (`owl.undeclared-entity`).
                for violation in violations.into_iter().filter(|v| !is_undeclared(v)) {
                    if let Some(place) = place_in(snapshot, scope, &docs, &violation, None) {
                        global.push((
                            place,
                            Hit {
                                owner: *doc,
                                side,
                                target,
                                what: What::Violation(describe(&violation)),
                            },
                        ));
                    }
                }
            }
        }
        {
            let mut state = findings.lock();
            state.global = global;
            state.failed = failed;
            state.done = Some(RunKey::of(snapshot, &frame.targets));
        }
        ctx.progress(1.0);
        (self.announce)();
        Ok(())
    }
}

impl Task for Checking {
    type Output = ();

    fn title(&self) -> String {
        "Check Language Targets".to_owned()
    }

    fn kind(&self) -> TaskKind {
        TaskKind::Index
    }

    fn cancellable(&self) -> bool {
        false
    }

    fn run(self: Box<Self>, ctx: &TaskCtx<()>) -> Result<(), TaskError> {
        let _span = tracing::info_span!("language_check").entered();
        // However the run leaves otherwise (closed, panicked), the next request may start one.
        struct Abandon<'a> {
            findings: &'a LanguageFindings,
            finished: bool,
        }
        impl Drop for Abandon<'_> {
            fn drop(&mut self) {
                if !self.finished {
                    self.findings.abandon();
                }
            }
        }
        let findings = &self.state.language_findings;
        let mut abandon = Abandon {
            findings,
            finished: false,
        };
        ctx.progress(0.0);
        // Again while the model or the targets moved meanwhile, or a request asked for another state.
        loop {
            let snapshot = (self.snapshot)();
            self.round(ctx, &snapshot)?;
            let latest = (self.snapshot)();
            let now = RunKey::of(&latest, &Targets::read(&self.state, &latest));
            // A request between reading the state and ending the run is noted, so the run goes on for it.
            tasks::pause::point("language_check.finishing");
            if findings.finish(&now) {
                abandon.finished = true;
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use tasks::{Outcome, TaskManager};

    use super::*;
    use crate::{Core, OpenOptions};

    /// A project with `main.ttl`: the core, its state and the document.
    fn setup() -> (tempfile::TempDir, Core, Arc<ProjectState>, DocId) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = camino::Utf8Path::from_path(dir.path()).unwrap_or_else(|| panic!("UTF-8"));
        std::fs::write(
            root.join("main.ttl"),
            "@prefix : <http://e/> . @prefix owl: <http://www.w3.org/2002/07/owl#> . <http://e/o> a owl:Ontology . :A a owl:Class .",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let core = Core::new().unwrap_or_else(|e| panic!("{e}"));
        let info = core
            .open_project(
                root,
                &OpenOptions {
                    offline: true,
                    cache: Some(root.join("cache")),
                    ..OpenOptions::default()
                },
            )
            .unwrap_or_else(|e| panic!("{e}"));
        core.wait_for_sources().unwrap_or_else(|e| panic!("{e}"));
        let doc = info
            .documents
            .iter()
            .find(|d| d.path.path().ends_with("main.ttl"))
            .map(|d| d.id)
            .unwrap_or_else(|| panic!("main.ttl"));
        let state = core.project().unwrap_or_else(|e| panic!("{e}"));
        (dir, core, state, doc)
    }

    /// A check of the latest model of `core` whose languages `language` gives.
    fn checking(
        core: &Core,
        state: &Arc<ProjectState>,
        language: impl Fn() -> Computed<Vec<Violation>> + Send + 'static,
        announce: impl Fn() + Send + 'static,
    ) -> Checking {
        let snapshots = core.snapshots();
        Checking {
            state: Arc::clone(state),
            snapshot: Box::new(move || snapshots.latest()),
            closure: Box::new(|_| None),
            language: Box::new(move |_, _, _| language()),
            announce: Box::new(announce),
        }
    }

    fn failures(core: &Core, state: &ProjectState) -> usize {
        let (snapshot, sources) = core.snapshots().latest_with_sources();
        state
            .language_findings
            .diagnostics(state, &snapshot, &sources)
            .iter()
            .filter(|d| d.rule == rules::PROJECT_LANGUAGE_CHECK_FAILED)
            .count()
    }

    /// Writes the project settings `text`, as an editor would, and has `core` read them, as its watcher would.
    fn set_targets(core: &Core, state: &ProjectState, text: &str) {
        std::fs::create_dir_all(state.root.join(".noesis")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(state.root.join(settings::PROJECT_SETTINGS), text)
            .unwrap_or_else(|e| panic!("{e}"));
        core.refresh_settings(true);
    }

    fn wanted(core: &Core, state: &ProjectState) -> bool {
        let snapshot = core.snapshots().latest();
        state
            .language_findings
            .needs_run(&snapshot, &Targets::read(state, &snapshot))
    }

    #[test]
    fn failed_global_language_check_is_shown_and_retried() {
        let (_dir, core, state, _) = setup();
        let manager = TaskManager::new().unwrap_or_else(|e| panic!("{e}"));
        let fail = Arc::new(AtomicBool::new(true));
        assert!(wanted(&core, &state));
        let failing = Arc::clone(&fail);
        let run = manager.submit(checking(
            &core,
            &state,
            move || {
                if failing.load(Ordering::SeqCst) {
                    Computed::Failed
                } else {
                    Computed::Done(Vec::new())
                }
            },
            || {},
        ));
        assert!(matches!(run.wait(), Outcome::Done(_)));
        assert!(failures(&core, &state) > 0, "the failure shows");
        assert!(!wanted(&core, &state), "no new run for the same state");
        // The next change runs again, and this time the check computes.
        set_targets(
            &core,
            &state,
            "[[language.target]]\nfile = \"main.ttl\"\nontology = [\"EL\"]\n",
        );
        assert!(wanted(&core, &state));
        fail.store(false, Ordering::SeqCst);
        let run = manager.submit(checking(
            &core,
            &state,
            || Computed::Done(Vec::new()),
            || {},
        ));
        assert!(matches!(run.wait(), Outcome::Done(_)));
        assert_eq!(failures(&core, &state), 0);
    }

    #[test]
    fn language_check_skips_a_gone_document() {
        let (_dir, core, state, _) = setup();
        let manager = TaskManager::new().unwrap_or_else(|e| panic!("{e}"));
        assert!(wanted(&core, &state));
        let run = manager.submit(checking(&core, &state, || Computed::Gone, || {}));
        assert!(matches!(run.wait(), Outcome::Done(_)));
        assert_eq!(failures(&core, &state), 0, "a gone document is no failure");
        assert!(!wanted(&core, &state), "the run is done for this state");
    }

    #[test]
    fn language_check_after_close_is_dropped() {
        let (_dir, core, state, _) = setup();
        let manager = TaskManager::new().unwrap_or_else(|e| panic!("{e}"));
        assert!(wanted(&core, &state));
        state.closed.store(true, Ordering::SeqCst);
        let run = manager.submit(checking(&core, &state, || Computed::Gone, || {}));
        assert!(matches!(run.wait(), Outcome::Cancelled));
        assert!(!state.language_findings.is_running());
        assert!(state.language_findings.lock().done.is_none());
    }

    #[test]
    fn targets_changed_during_check_run_again() {
        let (_dir, core, state, doc) = setup();
        let manager = TaskManager::new().unwrap_or_else(|e| panic!("{e}"));
        assert!(wanted(&core, &state));
        let changed = Arc::new(AtomicBool::new(false));
        let (once, inner) = (Arc::clone(&changed), Arc::clone(&state));
        let snapshots = core.snapshots();
        let editor = core.clone();
        let run = manager.submit(checking(
            &core,
            &state,
            || Computed::Done(Vec::new()),
            move || {
                // While the run goes: the targets change, and a request for them bounces off the running run.
                if !once.swap(true, Ordering::SeqCst) {
                    set_targets(
                        &editor,
                        &inner,
                        "[[language.target]]\nfile = \"main.ttl\"\nontology = [\"EL\"]\n",
                    );
                    let snapshot = snapshots.latest();
                    let targets = Targets::read(&inner, &snapshot);
                    assert!(!inner.language_findings.needs_run(&snapshot, &targets));
                }
            },
        ));
        assert!(matches!(run.wait(), Outcome::Done(_)));
        assert!(changed.load(Ordering::SeqCst));
        assert_eq!(
            state.language_findings.lock().frame.targets.of(doc).0,
            vec![Target::Profile(Profile::EL)],
            "the run went again for the new targets"
        );
        assert!(!state.language_findings.is_running());
        assert!(!wanted(&core, &state));
    }

    #[test]
    fn request_while_a_run_ends_runs_again() {
        let (_dir, core, state, doc) = setup();
        let manager = TaskManager::new().unwrap_or_else(|e| panic!("{e}"));
        assert!(wanted(&core, &state));
        let finishing = tasks::pause::hold("language_check.finishing");
        let run = manager.submit(checking(
            &core,
            &state,
            || Computed::Done(Vec::new()),
            || {},
        ));
        assert!(
            finishing.reached(Duration::from_secs(20)),
            "the run comes to its end"
        );
        // The run has read the state it ends with; the targets change after that, and the request bounces off.
        set_targets(
            &core,
            &state,
            "[[language.target]]
file = \"main.ttl\"
ontology = [\"EL\"]
",
        );
        assert!(!wanted(&core, &state));
        finishing.release();
        assert!(matches!(run.wait(), Outcome::Done(_)));
        assert_eq!(
            state.language_findings.lock().frame.targets.of(doc).0,
            vec![Target::Profile(Profile::EL)],
            "the run went again for the request"
        );
        assert!(!wanted(&core, &state));
    }
}
