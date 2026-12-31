//! Expressivity, profiles and the Language window.

use super::*;
use crate::view::KnownNames;

/// Whether an item of the Language window passes its filter: its place, and for a violation
/// what it says.
type LanguagePass =
    Box<dyn Fn(&crate::language::key::Place, Option<&crate::violation::Told>) -> bool>;

/// The axiom `id` as the model of `locator` has it, with the mark of what it states; `None` if it is gone.
fn axiom_now(
    locator: &crate::diagnostic::locate::Locator<'_>,
    id: AxiomId,
) -> Option<(crate::language_details::AxiomNow, String)> {
    let document = locator.snapshot.document(id.doc)?;
    let comp = document.store().get(id.key)?;
    let shown = model::tokens::component(comp, document.prefixes());
    let now = crate::language_details::AxiomNow {
        row: crate::view::row(document, locator.sources, id, shown),
        location: locator.locate(&analysis::Target::Component { id, iri: None }),
    };
    Some((now, crate::language_details::axiom_mark(comp)))
}

impl Core {
    /// The expressivity and OWL 2 profiles of the ontology document `doc` and of its import closure. A
    /// value that does not fit the latest revision is computed on a task; meanwhile the previous one is returned with
    /// `pending`, and `LanguageChanged` follows.
    pub fn ontology_language(&self, doc: DocId) -> Result<crate::language::LanguageDto, ApiError> {
        use crate::language::{Computing, LanguageDto, Need};
        use model::language::Scope;

        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let document = snapshot
            .document(doc)
            .ok_or(ApiError::UnknownDocument(doc))?;
        let imports = Imports::new(&state, &snapshot, &sources);
        let closure = imports.closure(doc);
        let incomplete = closure
            .iter()
            .any(|d| imports.of(*d).iter().any(|edge| edge.target.is_none()));
        let docs = imports.closure_documents(doc);
        state
            .session
            .language
            .retain(|d| snapshot.document(d).is_some());
        let name = document
            .path()
            .file_stem()
            .unwrap_or(document.path().as_str())
            .to_owned();
        let mut pending = false;
        let mut value = |scope: Scope| {
            let (figures, need) = state.session.language.get(doc, scope, &docs);
            if matches!(need, Need::Task) {
                let weak = Arc::downgrade(&self.inner);
                let events = self.inner.events.clone();
                self.inner.tasks.submit(Computing {
                    name: name.clone(),
                    doc,
                    scope,
                    cache: Arc::clone(&state.session.language),
                    docs: Box::new(move || {
                        let inner = weak.upgrade()?;
                        Some(Core { inner }.language_documents(doc)?.1)
                    }),
                    announce: Box::new(move |doc| {
                        events.send(&Event::LanguageChanged(LanguageChanged { doc }));
                    }),
                });
            }
            pending |= !matches!(need, Need::Nothing) || figures.is_none();
            figures
        };
        let document_figures = value(Scope::Document);
        let closure_figures = value(Scope::Closure);
        let (document_targets, closure_targets) =
            crate::diagnostic::language::Targets::read(&state, &snapshot).of(doc);
        Ok(LanguageDto {
            target_unavailable: Self::target_file(&state, document)
                .err()
                .map(|e| e.message()),
            document_targets: crate::language::target_dtos(
                &document_targets,
                document_figures.as_ref(),
            ),
            closure_targets: crate::language::target_dtos(
                &closure_targets,
                closure_figures.as_ref(),
            ),
            document: document_figures,
            closure: closure_figures,
            incomplete,
            pending,
        })
    }

    /// What the Language window shows for the ontology `doc` or its imports closure:
    /// the constructs of the name and the profiles with their counts under `filter`. Never waits: a task computes
    /// them when they do not fit the latest model; until then the older ones (or none) come with `pending`, and
    /// `LanguageChanged` follows.
    pub fn language_details(
        &self,
        doc: DocId,
        side: crate::language::TargetSide,
        filter: &crate::language_details::LanguageFilter,
    ) -> Result<crate::language_details::LanguageDetails, ApiError> {
        use crate::language_details::LanguageDetails;
        let state = self.project()?;
        let snapshot = self.inner.snapshots.latest();
        let document = snapshot
            .document(doc)
            .ok_or(ApiError::UnknownDocument(doc))?;
        let scope = Self::scope_of(side);
        let (details, pending) = self.details_of(&state, &snapshot, doc, scope);
        let pass = self.language_filter(&snapshot, filter)?;
        let (groups, filtered) = details
            .as_ref()
            .map(|details| crate::language_details::groups(details, &pass))
            .unwrap_or_default();
        let targets = crate::diagnostic::language::Targets::read(&state, &snapshot).of(doc);
        let target = match side {
            crate::language::TargetSide::Ontology => targets.0,
            crate::language::TargetSide::Closure => targets.1,
        };
        let figures = details.as_ref().map(|d| crate::language::LanguageFigures {
            expressivity: d.expressivity.to_string(),
            profiles: d
                .profiles
                .iter()
                .filter(|(_, met, _)| *met)
                .map(|(p, _, _)| (*p).into())
                .collect(),
        });
        Ok(LanguageDetails {
            target_unavailable: Self::target_file(&state, document)
                .err()
                .map(|e| e.message()),
            revision: snapshot.revision().into(),
            pending,
            doc: doc.into(),
            side,
            expressivity: details.as_ref().map(|d| d.expressivity.to_string()),
            targets: crate::language::target_dtos(&target, figures.as_ref()),
            groups,
            filtered,
        })
    }

    /// `limit` items of the group `key` from `offset` under `filter`: axioms with their
    /// rows, violations with what they say. While they are computed for the latest model, the page is `pending` and
    /// empty: the older ones would be read in a model they are not of.
    pub fn language_page(
        &self,
        doc: DocId,
        side: crate::language::TargetSide,
        key: &crate::language_details::LanguageGroupKey,
        filter: &crate::language_details::LanguageFilter,
        offset: usize,
        limit: usize,
    ) -> Result<crate::language_details::LanguagePage, ApiError> {
        use crate::language::key::Place;
        use crate::language_details::{LanguageGroupKey, LanguageItem, LanguagePage};
        let state = self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let scope = Self::scope_of(side);
        let (details, pending) = self.details_of(&state, &snapshot, doc, scope);
        let Some(details) = details.filter(|_| !pending) else {
            return Ok(LanguagePage {
                revision: snapshot.revision().into(),
                pending: true,
                total: 0,
                items: Vec::new(),
            });
        };
        let pass = self.language_filter(&snapshot, filter)?;
        let items: Vec<(Place, Option<&crate::violation::Told>)> = match key {
            LanguageGroupKey::Construct { letter } => {
                let construct = model::language::construct(letter).ok_or_else(|| {
                    ApiError::Invalid(msg!(
                        "error-no-construct",
                        letter = text(letter.to_string())
                    ))
                })?;
                details
                    .constructs
                    .get(&construct)
                    .into_iter()
                    .flatten()
                    .map(|id| (Place::Axiom(*id), None))
                    .collect()
            }
            LanguageGroupKey::Profile { profile } => {
                let profile = model::language::Profile::from(*profile);
                details
                    .profiles
                    .iter()
                    .filter(|(p, _, _)| *p == profile)
                    .flat_map(|(_, _, items)| items)
                    .map(|(place, described)| (place.clone(), Some(described)))
                    .collect()
            }
        };
        let items: Vec<_> = items
            .into_iter()
            .filter(|(place, described)| pass(place, *described))
            .collect();
        let locator = crate::diagnostic::locate::Locator {
            snapshot: &snapshot,
            sources: &sources,
        };
        let page = items
            .iter()
            .skip(offset)
            .take(limit)
            .map(|(place, described)| {
                let message = described.map(|told| told.message.clone());
                let category = described.map(|told| told.category.clone());
                match place {
                    Place::Axiom(id) => {
                        let (now, mark) = axiom_now(&locator, *id).unzip();
                        let (row, location) = now.map(|now| (now.row, now.location)).unzip();
                        LanguageItem {
                            message,
                            row,
                            location,
                            category,
                            mark,
                        }
                    }
                    Place::Iri(doc, iri) => LanguageItem {
                        message,
                        category,
                        mark: None,
                        row: None,
                        location: snapshot.document(*doc).map(|_| {
                            locator.locate(&analysis::Target::Entity {
                                doc: *doc,
                                iri: iri.clone(),
                            })
                        }),
                    },
                }
            })
            .collect();
        Ok(LanguagePage {
            revision: snapshot.revision().into(),
            pending: false,
            total: items.len(),
            items: page,
        })
    }

    /// How the axioms of `marks`, shown by an earlier page of the Language window, read in the latest model. Never
    /// waits and counts nothing: while the pages are computed again, the items shown keep what they say and take the
    /// names of now. An axiom that states something else than its mark is `None`, as the item says nothing of it.
    pub fn language_axioms_now(
        &self,
        marks: &[crate::language_details::AxiomMark],
    ) -> Result<crate::language_details::AxiomsNow, ApiError> {
        self.project()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        let locator = crate::diagnostic::locate::Locator {
            snapshot: &snapshot,
            sources: &sources,
        };
        let axioms = marks
            .iter()
            .map(|asked| {
                axiom_now(&locator, asked.id.into())
                    .filter(|(_, mark)| *mark == asked.mark)
                    .map(|(now, _)| now)
            })
            .collect();
        Ok(crate::language_details::AxiomsNow {
            revision: snapshot.revision().into(),
            axioms,
        })
    }

    fn scope_of(side: crate::language::TargetSide) -> model::language::Scope {
        match side {
            crate::language::TargetSide::Ontology => model::language::Scope::Document,
            crate::language::TargetSide::Closure => model::language::Scope::Closure,
        }
    }

    /// The details of `doc` in `scope` as kept, and whether they are pending; starts a task if they do not fit the
    /// model of `snapshot`, the latest.
    fn details_of(
        &self,
        state: &Arc<ProjectState>,
        snapshot: &model::Snapshot,
        doc: DocId,
        scope: model::language::Scope,
    ) -> (Option<Arc<crate::language_details::Details>>, bool) {
        use crate::language::key::ModelKey;
        use crate::language_details::{Building, compute};
        let session = Arc::clone(&state.session);
        let details = session.language_details.get(doc, scope);
        let fits = details
            .as_ref()
            .is_some_and(|d| d.model == ModelKey::of(snapshot));
        if !fits && let Some(reservation) = session.language_details.start(doc, scope) {
            let language = Arc::clone(&session.language);
            let weak = Arc::downgrade(&self.inner);
            let closed = Arc::clone(&state.closed);
            let events = self.inner.events.clone();
            let name = crate::names::doc_label(snapshot, doc);
            self.inner.tasks.submit(Building {
                name,
                reservation,
                run: Box::new(move || {
                    let core = Core {
                        inner: weak.upgrade()?,
                    };
                    let (snapshot, docs) = core.language_documents(doc)?;
                    let stop = move || closed.load(Ordering::SeqCst);
                    language
                        .with(doc, scope, docs, &stop, |language| {
                            compute(language, &snapshot)
                        })
                        .done()
                        .map(|(details, _)| details)
                }),
                announce: Box::new(move || {
                    events.send(&Event::LanguageChanged(LanguageChanged { doc: doc.into() }));
                }),
            });
        }
        (details, !fits)
    }

    /// What `filter` lets through: the axioms the views show (an entity view its axioms,
    /// an ontology view its document), within the ontologies of its scope.
    fn language_filter(
        &self,
        snapshot: &model::Snapshot,
        filter: &crate::language_details::LanguageFilter,
    ) -> Result<LanguagePass, ApiError> {
        use crate::language::key::Place;
        use std::collections::HashSet;
        let docs = self.problem_docs(&ProblemFilter {
            scope: filter.scope.clone(),
            ..ProblemFilter::default()
        })?;
        let snapshot = snapshot.clone();
        let views = filter.views.clone().map(|views| {
            let mut comps: HashSet<AxiomId> = HashSet::new();
            let mut shown_docs: HashSet<DocId> = HashSet::new();
            let mut iris: HashSet<model::Iri> = HashSet::new();
            for view in views {
                match view {
                    ViewRef::Entity { iri } => {
                        let iri = model::iri(&iri);
                        for document in snapshot.documents() {
                            for key in document.store().by_iri(&iri) {
                                comps.insert(AxiomId {
                                    doc: document.id(),
                                    key,
                                });
                            }
                        }
                        iris.insert(iri);
                    }
                    ViewRef::Ontology { doc } => {
                        shown_docs.insert(DocId::from(doc));
                    }
                }
            }
            (comps, shown_docs, iris)
        });
        let text = filter
            .text
            .as_deref()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty());
        let language = filter.language;
        let state = self.project()?;
        let names = RefCell::new(KnownNames::new(self.naming(&state, &snapshot)));
        // The text of an item as the window shows it: the axiom in its row's words, the IRI, the sentence. Entities are
        // found by the name they show and as they are written.
        let says = move |place: &Place, described: Option<&crate::violation::Told>| {
            let Some(text) = &text else {
                return true;
            };
            let found = |s: &str| s.to_lowercase().contains(text.as_str());
            let mut names = names.borrow_mut();
            let in_place = match place {
                Place::Axiom(id) => snapshot.document(id.doc).is_some_and(|document| {
                    document.store().get(id.key).is_some_and(|comp| {
                        let tokens = model::tokens::component(comp, document.prefixes());
                        found(&model::tokens::plain(&tokens)) || found(&names.words(&tokens))
                    })
                }),
                Place::Iri(_, iri) => found(iri),
            };
            in_place
                || described.is_some_and(|told| {
                    [&told.message, &told.category].into_iter().any(|message| {
                        let file = |path: &camino::Utf8Path| path.to_string();
                        let segments = message.segments(language);
                        found(&crate::message::plain(&segments, file))
                            || found(&crate::message::shown(&segments, file, |iri| {
                                names.of(iri).shown().to_owned()
                            }))
                    })
                })
        };
        Ok(Box::new(move |place: &Place, described| {
            let doc = match place {
                Place::Axiom(id) => id.doc,
                Place::Iri(doc, _) => *doc,
            };
            docs.as_ref().is_none_or(|docs| docs.contains(&doc))
                && views.as_ref().is_none_or(|(comps, shown_docs, iris)| {
                    shown_docs.contains(&doc)
                        || match place {
                            Place::Axiom(id) => comps.contains(id),
                            Place::Iri(_, iri) => iris.contains(iri),
                        }
                })
                && says(place, described)
        }))
    }

    /// Starts checking the language findings if they do not fit `snapshot` and no check
    /// runs. Never waits: the task tells what it finds as it goes.
    pub(super) fn check_language(&self, state: &Arc<ProjectState>, snapshot: &model::Snapshot) {
        use crate::diagnostic::language::{Checking, Targets};
        let targets = Targets::read(state, snapshot);
        if !state.language_findings.needs_run(snapshot, &targets) {
            return;
        }
        let core = |weak: &std::sync::Weak<Inner>| weak.upgrade().map(|inner| Core { inner });
        let (w1, w2, w3, w4) = (
            Arc::downgrade(&self.inner),
            Arc::downgrade(&self.inner),
            Arc::downgrade(&self.inner),
            Arc::downgrade(&self.inner),
        );
        let closed = Arc::clone(&state.closed);
        let events = self.inner.events.clone();
        let findings = Arc::clone(&state.language_findings);
        let cache = Arc::clone(&state.session.language);
        self.inner.tasks.submit(Checking {
            state: Arc::clone(state),
            snapshot: Box::new(move || {
                core(&w1).map_or_else(model::Snapshot::default, |c| c.inner.snapshots.latest())
            }),
            closure: Box::new(move |doc| Some(core(&w2)?.language_documents(doc)?.1)),
            language: Box::new(move |doc, scope, f| {
                use crate::language::Computed;
                let Some((_, docs)) = core(&w3).and_then(|core| core.language_documents(doc))
                else {
                    return Computed::Gone;
                };
                let closed = Arc::clone(&closed);
                let stop = move || closed.load(Ordering::SeqCst);
                match cache.with(doc, scope, docs, &stop, |language| f(language)) {
                    Computed::Done((violations, changed)) => {
                        if changed {
                            events
                                .send(&Event::LanguageChanged(LanguageChanged { doc: doc.into() }));
                        }
                        Computed::Done(violations)
                    }
                    Computed::Gone => Computed::Gone,
                    Computed::Failed => Computed::Failed,
                }
            }),
            announce: Box::new(move || {
                if let Some(core) = core(&w4) {
                    core.language_announce(&findings);
                }
            }),
        });
    }

    /// The language findings changed: their problems replace those in the index of the latest model (the rest
    /// stays), and the views are told.
    pub(super) fn language_announce(
        &self,
        findings: &Arc<crate::diagnostic::language::LanguageFindings>,
    ) {
        // The project as it is now: a reload (a target set writes the settings) makes a new state, which shares the
        // findings with the one the task was started with; the task's own state would match no index any more. A
        // project opened since has findings of its own and is left alone.
        if let Ok(state) = self.project()
            && Arc::ptr_eq(&state.language_findings, findings)
        {
            // Under the lock: an index stored meanwhile takes the findings itself (`store_index`), none is lost.
            let mut shown = state
                .session
                .shown
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(shown) = shown.as_mut().filter(|shown| shown.key.is_of(&state)) {
                let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
                let new = state.language_diagnostics(&snapshot, &sources);
                shown.index = Arc::new(shown.index.replacing(
                    &crate::diagnostic::language::RULES,
                    new,
                    &state.root,
                ));
            }
        }
        self.diagnostics_announce();
    }

    /// The latest snapshot and the import closure of `doc` in it, `doc` first; `None` if it is gone.
    fn language_documents(
        &self,
        doc: DocId,
    ) -> Option<(model::Snapshot, crate::language::key::Closure)> {
        let state = self.project().ok()?;
        let (snapshot, sources) = self.inner.snapshots.latest_with_sources();
        snapshot.document(doc)?;
        let docs = Imports::new(&state, &snapshot, &sources).closure_documents(doc);
        Some((snapshot, docs))
    }
}
