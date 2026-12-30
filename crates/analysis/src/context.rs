//! What `analysis` needs to know beyond the snapshot: which documents belong to the project, how imports resolve,
//! the content languages. `api` builds it from the resolver and the settings; a change rebuilds the findings.

use std::collections::{BTreeMap, BTreeSet};

use model::DocId;

/// One import of a document.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Import {
    /// The imported IRI.
    pub iri: String,
    /// The document it resolves to; `None` if it does not resolve.
    pub doc: Option<DocId>,
}

/// The context of an analysis.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// The documents of the project: they are checked. The others (imports from outside, the web) only provide
    /// declarations.
    pub project: BTreeSet<DocId>,
    /// The imports of each document, in document order.
    pub imports: BTreeMap<DocId, Vec<Import>>,
    /// The content languages of the project, the first is the default.
    pub languages: Vec<String>,
    /// The annotation properties whose values count as labels.
    pub labels: crate::names::LabelProperties,
    /// Whether the empty prefix may be unused, whatever its namespace.
    pub unused_empty_prefix: bool,
}

impl Context {
    /// The import closure of `doc`, `doc` itself first.
    pub fn closure(&self, doc: DocId) -> Vec<DocId> {
        let mut out = vec![doc];
        let mut at = 0;
        while at < out.len() {
            if let Some(imports) = self.imports.get(&out[at]) {
                for import in imports {
                    if let Some(target) = import.doc
                        && !out.contains(&target)
                    {
                        out.push(target);
                    }
                }
            }
            at += 1;
        }
        out
    }

    /// Whether `doc` knows the entity `iri`: it is built in, or its import closure declares it. An IRI `doc` does
    /// not know is `owl.undeclared-entity` wherever `doc` uses it.
    pub fn knows(&self, snapshot: &model::Snapshot, doc: DocId, iri: &model::Iri) -> bool {
        crate::names::is_built_in(iri)
            || !crate::rules::declarations(snapshot, &self.closure(doc), iri).is_empty()
    }

    /// The imports of `doc` that do not resolve.
    pub fn unresolved(&self, doc: DocId) -> impl Iterator<Item = &str> {
        self.imports
            .get(&doc)
            .into_iter()
            .flatten()
            .filter(|i| i.doc.is_none())
            .map(|i| i.iri.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closure_follows_imports_once() {
        let a = DocId::from_raw(1);
        let b = DocId::from_raw(2);
        let mut context = Context::default();
        context.imports.insert(
            a,
            vec![
                Import {
                    iri: "b".into(),
                    doc: Some(b),
                },
                Import {
                    iri: "x".into(),
                    doc: None,
                },
            ],
        );
        context.imports.insert(
            b,
            vec![Import {
                iri: "a".into(),
                doc: Some(a),
            }],
        );
        assert_eq!(context.closure(a), vec![a, b]);
        assert_eq!(context.unresolved(a).collect::<Vec<_>>(), vec!["x"]);
    }
}
