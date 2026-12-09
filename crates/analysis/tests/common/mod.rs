//! Workspaces for the tests: documents in OWL Functional Syntax, imports resolved by ontology IRI.

#![allow(dead_code)]

use analysis::{Analysis, Context, Delta, Finding, Import};
use camino::Utf8PathBuf;
use model::{AxiomId, DocId, Editable, LoadOptions, Snapshot, Workspace, load};

pub const PREFIXES: &str = "Prefix(:=<http://e/>)\nPrefix(owl:=<http://www.w3.org/2002/07/owl#>)\n\
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)\nPrefix(xsd:=<http://www.w3.org/2001/XMLSchema#>)\n\
Prefix(dcterms:=<http://purl.org/dc/terms/>)\n";

pub struct Fixture {
    pub ws: Workspace,
    pub docs: Vec<DocId>,
    pub project: Vec<DocId>,
}

pub fn parse(text: &str) -> model::ParsedOntology {
    load(
        text.as_bytes(),
        &LoadOptions {
            extension: Some("ofn"),
            ..LoadOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e:?}\n{text}"))
}

/// Documents `(project?, text)`; the text is OWL Functional Syntax without the standard prefixes.
pub fn fixture(documents: &[(bool, &str)]) -> Fixture {
    let mut ws = Workspace::new();
    let mut docs = Vec::new();
    let mut project = Vec::new();
    {
        let mut change = ws.change();
        for (n, (in_project, text)) in documents.iter().enumerate() {
            let text = format!("{PREFIXES}{text}");
            let id = change.add_document(
                Utf8PathBuf::from(format!("/p/doc{n}.ofn")),
                Editable::default(),
                parse(&text),
            );
            docs.push(id);
            if *in_project {
                project.push(id);
            }
        }
        change.commit();
    }
    Fixture { ws, docs, project }
}

impl Fixture {
    pub fn snapshot(&self) -> Snapshot {
        self.ws.snapshot()
    }

    pub fn context(&self) -> Context {
        context(&self.snapshot(), &self.project)
    }

    pub fn analysis(&self) -> Analysis {
        Analysis::new(self.context(), &self.snapshot())
    }
}

/// The context of `snapshot`: imports resolve to the document with that ontology IRI.
pub fn context(snapshot: &Snapshot, project: &[DocId]) -> Context {
    let mut context = Context {
        project: project.iter().copied().collect(),
        ..Context::default()
    };
    let by_iri: Vec<(String, DocId)> = snapshot
        .documents()
        .flat_map(|d| {
            d.store()
                .ontology_ids()
                .filter_map(|(_, id)| id.iri.as_ref().map(|i| i.to_string()))
                .map(|i| (i, d.id()))
                .collect::<Vec<_>>()
        })
        .collect();
    for document in snapshot.documents() {
        let store = document.store();
        let imports: Vec<Import> = store
            .by_kind(model::ComponentKind::Import)
            .filter_map(|k| store.get(k))
            .filter_map(|c| model::annotation::imported(&c.component))
            .map(|iri| Import {
                doc: by_iri.iter().find(|(i, _)| *i == iri).map(|(_, d)| *d),
                iri,
            })
            .collect();
        context.imports.insert(document.id(), imports);
    }
    context
}

/// The findings of `rule`, sorted by key.
pub fn of<'a>(analysis: &'a Analysis, rule: &str) -> Vec<&'a Finding> {
    let mut out: Vec<&Finding> = analysis
        .findings()
        .filter(|f| f.rule == rule)
        .map(|f| &**f)
        .collect();
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

/// Every finding, sorted, for comparing two analyses.
pub fn all(analysis: &Analysis) -> Vec<Finding> {
    let mut out: Vec<Finding> = analysis.findings().map(|f| Finding::clone(f)).collect();
    out.sort_by(|a, b| (a.rule, &a.key).cmp(&(b.rule, &b.key)));
    out
}

/// Applies `edit` to the workspace and the analysis; returns the changes.
pub fn edit(
    fixture: &mut Fixture,
    analysis: &mut Analysis,
    edit: impl FnOnce(&mut model::Change<'_>, &[DocId]) -> (Vec<AxiomId>, Vec<AxiomId>),
) -> analysis::Changes {
    let old = fixture.snapshot();
    let docs = fixture.docs.clone();
    let mut change = fixture.ws.change();
    let (removed, added) = edit(&mut change, &docs);
    let new = change.commit();
    analysis.update(
        &old,
        &new,
        &Delta {
            removed,
            added,
            prefixes: Default::default(),
        },
    )
}
