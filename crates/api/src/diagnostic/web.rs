//! Whether the ontology IRIs of the project serve RDF or HTML on the web: probed on a task, and the answers kept
//! for the reloads of one opening.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use model::Snapshot;
use tasks::{Task, TaskCtx, TaskError, TaskKind};

use super::{Diagnostic, RichText, Severity, locate::Locator, rules};
use crate::project::ProjectState;

/// How long the answer of a probe stands. Not the validity of cached imports: a short one would probe at every check.
const PROBE_STANDS: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The answer of a probe: since when it stands (`None`: until the next check), and whether the IRI serves RDF or
/// HTML (`None`: no answer).
type Answer = (Option<Instant>, Option<bool>);

/// Whether an answer given `since` still stands.
fn stands_now(since: Option<Instant>) -> bool {
    since.is_some_and(|since| since.elapsed() < PROBE_STANDS)
}

/// The answers by IRI.
#[derive(Debug, Default)]
pub(crate) struct Probes(Mutex<HashMap<String, Answer>>);

impl Probes {
    /// Probes the ontology IRIs not probed lately; whether what the diagnostics show changed: an IRI that newly serves
    /// neither RDF nor HTML, or one that did and serves something now or cannot be asked any more.
    pub(crate) fn check(&self, state: &ProjectState, snapshot: &Snapshot) -> bool {
        let mut changed = false;
        let settings = state.diagnostic_settings();
        if super::settings::effective(&settings, rules::MODELING_NOT_ON_WEB, Severity::Warning)
            .is_none()
        {
            return changed;
        }
        let options = crate::project::web_options(&state.options, &state.settings());
        let Some(cache) = options.cache else {
            return changed;
        };
        let web = resolver::Web::new(resolver::Cache::new(cache), &options.web);
        for doc in super::context::context(state, snapshot).project {
            let Some(iri) = snapshot
                .document(doc)
                .and_then(|d| d.store().ontology_ids().find_map(|(_, id)| id.iri.as_ref()))
                .map(ToString::to_string)
            else {
                continue;
            };
            if iri.starts_with("file:") {
                continue;
            }
            let fresh = self
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&iri)
                .is_some_and(|(since, _)| stands_now(*since));
            if fresh {
                continue;
            }
            let result = web.probe(&iri);
            // Offline only the cache answers; what it cannot answer is asked again once online, at the next check.
            let stands = !(options.web.offline && result.is_none());
            let mut answers = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            // A probe that ran offline and ends after one that ran online keeps the online answer.
            if !stands
                && answers
                    .get(&iri)
                    .is_some_and(|(since, _)| stands_now(*since))
            {
                continue;
            }
            let before = answers.insert(iri, (stands.then(Instant::now), result));
            drop(answers);
            // Only `Some(false)` shows as a problem.
            let shown = |r: Option<bool>| r == Some(false);
            changed |= shown(result) != before.is_some_and(|(_, was)| shown(was));
        }
        changed
    }

    pub(crate) fn diagnostics(
        &self,
        state: &ProjectState,
        snapshot: &Snapshot,
        sources: &syntax::Sources,
    ) -> Vec<Diagnostic> {
        let probes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let locator = Locator { snapshot, sources };
        let mut out = Vec::new();
        for doc in super::context::context(state, snapshot).project {
            let Some(iri) = snapshot
                .document(doc)
                .and_then(|d| d.store().ontology_ids().find_map(|(_, id)| id.iri.as_ref()))
            else {
                continue;
            };
            if !probes
                .get(iri.as_ref())
                .is_some_and(|(_, result)| *result == Some(false))
            {
                continue;
            }
            let location = locator.locate(&analysis::Target::Header {
                doc,
                part: analysis::HeaderPart::OntologyIri,
            });
            let mut d = Diagnostic::new(rules::MODELING_NOT_ON_WEB, Severity::Warning, location.clone(), RichText::new().ontology(iri.to_string()).text(" serves neither RDF nor HTML"), RichText::new().text("The ontology IRI should identify a web page or an RDF representation. OOPS! P37. Offline cache misses and transport failures are not reported."));
            d.id = format!(
                "{:016x}",
                analysis::FindingId::of(d.rule, &format!("{doc:?}|{iri}")).0
            );
            d.origin = super::Origin::Fixed(vec![super::fixes::Planned::go(
                "Go to Ontology IRI",
                location,
            )]);
            out.push(d);
        }
        out
    }
}

/// Probes ontology IRIs beside an interactive check so network delays do not block its result.
pub(crate) struct Probing {
    pub(crate) state: Arc<ProjectState>,
    pub(crate) snapshot: Snapshot,
    /// Called at the end with whether what the diagnostics show changed.
    pub(crate) done: Box<dyn FnOnce(bool) + Send>,
}

impl Task for Probing {
    type Output = ();
    fn title(&self) -> String {
        "Check Ontology IRIs on the Web".into()
    }
    fn kind(&self) -> TaskKind {
        TaskKind::Network
    }
    fn cancellable(&self) -> bool {
        false
    }
    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<(), TaskError> {
        ctx.indeterminate();
        let changed = self.state.web.check(&self.state, &self.snapshot);
        (self.done)(changed);
        Ok(())
    }
}

/// What a check needs before it can read the findings: the web probes (for `noesis check`, which waits for them) and
/// the RDF statements without an axiom (they need the source texts).
pub(crate) struct Checking {
    pub(crate) state: Arc<ProjectState>,
    pub(crate) snapshot: Snapshot,
    pub(crate) sources: syntax::Sources,
    /// Probe the ontology IRIs on the web first.
    pub(crate) probes: bool,
    /// Read the RDF statements that have no axiom.
    pub(crate) residual: bool,
}

impl Task for Checking {
    type Output = ();
    fn title(&self) -> String {
        match (self.probes, self.residual) {
            (true, false) => "Check Ontology IRIs on the Web".into(),
            (false, _) => "Locate Problems in Source Texts".into(),
            (true, true) => "Find RDF Statements Without an Axiom".into(),
        }
    }
    fn kind(&self) -> TaskKind {
        TaskKind::Index
    }
    fn cancellable(&self) -> bool {
        false
    }
    fn run(self: Box<Self>, ctx: &TaskCtx<Self::Output>) -> Result<(), TaskError> {
        if self.probes {
            let _span = tracing::info_span!("web_probes").entered();
            ctx.indeterminate();
            self.state.web.check(&self.state, &self.snapshot);
        }
        if !self.residual {
            return Ok(());
        }
        let _span = tracing::info_span!("residual_triples").entered();
        let docs = super::context::context(&self.state, &self.snapshot).project;
        let total = docs.len().max(1);
        for (done, doc) in docs.into_iter().enumerate() {
            ctx.checkpoint()?;
            if self.state.is_closed() {
                return Err(TaskError::Cancelled);
            }
            ctx.progress(done as f32 / total as f32);
            if let (Some(document), Some(source)) =
                (self.snapshot.document(doc), self.sources.get(doc))
            {
                ctx.step(format!("Read {}", crate::names::file_label(document)));
                source.residual_triples(document);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How long ago a probe counts as stale: a day longer than its answer stands.
    const STALE: Duration = PROBE_STANDS.saturating_add(Duration::from_secs(24 * 60 * 60));

    #[test]
    fn web_probe_reports_a_vanished_finding() {
        let html = ("text/html", "<html>Now available</html>");
        let plain = ("text/plain", "nothing to read");
        // What the last probe said, what the cache answers now (media type, body), whether the shown problems changed.
        type Case<'a> = (Option<bool>, Option<(&'a str, &'a str)>, bool);
        let cases: [Case<'_>; 6] = [
            (Some(false), Some(html), true),
            (Some(false), None, true),
            (Some(true), Some(plain), true),
            (None, Some(plain), true),
            (Some(false), Some(plain), false),
            (Some(true), Some(html), false),
        ];
        for (was, cached, changed) in cases {
            let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
            let root = camino::Utf8Path::from_path(dir.path()).unwrap_or_else(|| panic!("UTF-8"));
            let iri = "http://e/ontology";
            let (parsed, source) = syntax::read_tolerant(
                syntax::SyntaxLanguage::Turtle,
                "@prefix owl: <http://www.w3.org/2002/07/owl#> . <http://e/ontology> a owl:Ontology .",
                &[],
            )
            .unwrap_or_else(|e| panic!("{e:?}"));
            let mut writer = commands::Writer::new();
            let doc = writer.add_document_with_source(
                root.join("main.ttl"),
                Default::default(),
                parsed,
                source,
            );
            let snapshot = writer.snapshot();
            let sources = writer.sources();
            let state = ProjectState {
                root: root.to_owned(),
                documents: vec![crate::DocumentRecord::new(
                    doc,
                    root.join("main.ttl"),
                    crate::Origin::Project,
                )],
                options: crate::OpenOptions {
                    offline: true,
                    cache: Some(root.join("cache")),
                    ..Default::default()
                },
                ..Default::default()
            };
            if let Some((content_type, body)) = cached {
                resolver::Cache::new(root.join("cache"))
                    .store(
                        &resolver::Response {
                            requested: iri,
                            iri,
                            bytes: body.as_bytes(),
                            content_type: Some(content_type.into()),
                            ..Default::default()
                        },
                        std::time::SystemTime::now(),
                    )
                    .unwrap_or_else(|e| panic!("{e:?}"));
            }
            state
                .web
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(iri.into(), (Some(Instant::now() - STALE), was));
            let shown_before = !state
                .web
                .diagnostics(&state, &snapshot, &sources)
                .is_empty();
            assert_eq!(
                state.web.check(&state, &snapshot),
                changed,
                "{was:?} → {cached:?}"
            );
            let shown_after = !state
                .web
                .diagnostics(&state, &snapshot, &sources)
                .is_empty();
            assert_eq!(shown_before != shown_after, changed, "{was:?} → {cached:?}");
        }
    }
}
