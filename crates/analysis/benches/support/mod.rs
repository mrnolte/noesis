//! Corpus fixture shared by the benchmark and the nightly limit test.

use std::sync::Arc;
use std::time::{Duration, Instant};

use analysis::{Analysis, Context, Delta};
use camino::Utf8PathBuf;
use model::{AxiomId, Editable, LoadOptions, Workspace};

pub struct Fixture {
    workspace: Workspace,
    analysis: Analysis,
    doc: model::DocId,
    added: Option<AxiomId>,
    target: model::Iri,
    pub build: Duration,
}

impl Fixture {
    pub fn load(path: &str) -> Self {
        let entry = testkit::entry(path);
        testkit::require_present(std::slice::from_ref(&entry));
        let parsed = model::load(
            &entry.read(),
            &LoadOptions {
                extension: entry.extension(),
                ..LoadOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{path}: {e}"));
        let mut workspace = Workspace::new();
        let mut change = workspace.change();
        let doc = change.add_document(Utf8PathBuf::from(path), Editable::default(), parsed);
        change.commit();
        let start = Instant::now();
        let analysis = Analysis::new(
            Context {
                project: [doc].into(),
                ..Context::default()
            },
            &workspace.snapshot(),
        );
        let build = start.elapsed();
        let snapshot = workspace.snapshot();
        let store = snapshot
            .document(doc)
            .unwrap_or_else(|| panic!("document"))
            .store();
        let root = model::iri("http://purl.obolibrary.org/obo/GO_0008150");
        let target = if store.declarations(&root).next().is_some() {
            root
        } else {
            store
                .declared_iris()
                .find(|(kind, _)| *kind == model::EntityKind::Class)
                .map(|(_, iri)| iri.clone())
                .unwrap_or_else(|| model::iri("http://noesis.test/Measured"))
        };
        Self {
            workspace,
            analysis,
            doc,
            target,
            added: None,
            build,
        }
    }

    /// Alternate adding and removing a label; time only `Analysis::update`, excluding workspace changes.
    pub fn follow(&mut self) -> Duration {
        let old = self.workspace.snapshot();
        let mut change = self.workspace.change();
        let store = change
            .document_mut(self.doc)
            .unwrap_or_else(|| panic!("document"))
            .store_mut();
        let (removed, added) = if let Some(id) = self.added.take() {
            let _ = store.remove(id.key);
            (vec![id], Vec::new())
        } else {
            let annotation = model::annotation::build(
                "http://www.w3.org/2000/01/rdf-schema#label",
                "Measured entity",
                &model::annotation::ValueType::Language("en".into()),
            );
            let comp = model::annotation::assertion(&self.target, annotation);
            let key = store
                .insert(Arc::new(model::annotation::annotated(
                    comp,
                    model::Annotations::new(),
                )))
                .unwrap_or_else(|e| panic!("insert: {e}"));
            let id = AxiomId { doc: self.doc, key };
            self.added = Some(id);
            (Vec::new(), vec![id])
        };
        change.commit();
        let new = self.workspace.snapshot();
        let start = Instant::now();
        std::hint::black_box(self.analysis.update(
            &old,
            &new,
            &Delta {
                removed,
                added,
                ..Delta::default()
            },
        ));
        start.elapsed()
    }
}
