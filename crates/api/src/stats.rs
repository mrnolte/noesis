//! Figures of documents and of the import closure (`noesis stats`).

use std::collections::{BTreeMap, HashMap, HashSet};

use camino::Utf8PathBuf;
use model::{ComponentKind, Document, EntityKind, Format, Iri, is_logical, kind_name};

use crate::project::{Origin, Project};

/// The entity kinds in the order the figures list them.
pub(crate) const ENTITY_KINDS: [EntityKind; 6] = [
    EntityKind::Class,
    EntityKind::ObjectProperty,
    EntityKind::DataProperty,
    EntityKind::AnnotationProperty,
    EntityKind::NamedIndividual,
    EntityKind::Datatype,
];

/// Counts of a set of components.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// All components.
    pub components: usize,
    /// Logical axioms, as the OWL API counts them.
    pub logical_axioms: usize,
    /// Components per kind (`SubClassOf`, …), in Horned-OWL's order of kinds, without kinds that do not occur.
    pub by_kind: Vec<(String, usize)>,
    /// Declared entities per kind (`Class`, …), each IRI once.
    pub entities: Vec<(String, usize)>,
}

/// The figures of one document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentStats {
    /// The file.
    pub path: Utf8PathBuf,
    /// Where it comes from.
    pub origin: Origin,
    /// The format.
    pub format: Format,
    /// The ontology IRI.
    pub ontology: Option<String>,
    /// The version IRI.
    pub version: Option<String>,
    /// The counts.
    pub counts: Counts,
    /// The number of imports.
    pub imports: usize,
    /// The number of prefix declarations.
    pub prefixes: usize,
}

/// The figures of a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stats {
    /// The project's own documents.
    pub documents: Vec<DocumentStats>,
    /// All loaded documents together (project and import closure), if there is more than one.
    pub closure: Option<Counts>,
}

impl Project {
    /// The figures of the project's documents and of the whole closure.
    pub fn stats(&self) -> Stats {
        let snapshot = self.writer.snapshot();
        let mut documents = Vec::new();
        let mut all: Vec<&Document> = Vec::new();
        for info in &self.state.documents {
            let Some(document) = snapshot.document(info.id) else {
                continue;
            };
            all.push(document);
            if info.origin != Origin::Project {
                continue;
            }
            let (ontology, version) = document
                .store()
                .ontology_ids()
                .next()
                .map(|(_, id)| {
                    (
                        id.iri.as_ref().map(|i| i.to_string()),
                        id.viri.as_ref().map(|i| i.to_string()),
                    )
                })
                .unwrap_or_default();
            documents.push(DocumentStats {
                path: info.path.clone(),
                origin: info.origin.clone(),
                format: document.format(),
                ontology,
                version,
                counts: crate::view::DocFigures::of(document).counts(),
                imports: document.store().by_kind(ComponentKind::Import).count(),
                prefixes: document.prefixes().len(),
            });
        }
        let closure = (all.len() > 1).then(|| counts(&all));
        Stats { documents, closure }
    }
}

pub(crate) fn counts(documents: &[&Document]) -> Counts {
    // From the kind index of each store: visiting each of the 1.5 million components of go-base took 0.4 s. The
    // ontology view reads the figures carried along by the writer instead; this builds them
    // anew, for the closure and to compare.
    let mut by_kind: BTreeMap<ComponentKind, usize> = BTreeMap::new();
    // Each kind and IRI once per store; only several documents need the IRIs to count one declared in two once.
    let mut entities: HashMap<EntityKind, HashSet<&Iri>> = HashMap::new();
    let mut declared: HashMap<EntityKind, usize> = HashMap::new();
    let one = documents.len() == 1;
    let mut components = 0;
    for document in documents {
        let store = document.store();
        components += store.len();
        for kind in ComponentKind::all_kinds() {
            let n = store.count(kind);
            if n > 0 {
                *by_kind.entry(kind).or_default() += n;
            }
        }
        for (entity, iri) in store.declared_iris() {
            if one {
                *declared.entry(entity).or_default() += 1;
            } else {
                entities.entry(entity).or_default().insert(iri);
            }
        }
    }
    declared.extend(entities.into_iter().map(|(kind, iris)| (kind, iris.len())));
    let logical_axioms = by_kind
        .iter()
        .filter(|(kind, _)| is_logical(**kind))
        .map(|(_, n)| n)
        .sum();
    let by_kind = ComponentKind::all_kinds()
        .into_iter()
        .filter_map(|kind| by_kind.get(&kind).map(|&n| (kind_name(kind), n)))
        .collect();
    let entities = ENTITY_KINDS
        .iter()
        .filter_map(|kind| declared.get(kind).map(|&n| (format!("{kind:?}"), n)))
        .collect();
    Counts {
        components,
        logical_axioms,
        by_kind,
        entities,
    }
}

#[cfg(test)]
mod tests {
    use camino::Utf8PathBuf;
    use model::{DocId, Editable, Kinded, LoadOptions, declared, load};

    use super::*;

    fn document(id: u32, text: &str) -> Document {
        let options = LoadOptions {
            format: Some(Format::Functional),
            ..LoadOptions::default()
        };
        let parsed = load(text.as_bytes(), &options).unwrap_or_else(|e| panic!("{e}"));
        Document::from_parsed(
            DocId::from_raw(id),
            Utf8PathBuf::from(format!("{id}.ofn")),
            Editable::default(),
            parsed,
        )
    }

    /// Counting each component, as `counts` did before it used the kind index.
    fn visited(documents: &[&Document]) -> Counts {
        let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
        let mut entities: BTreeMap<String, HashSet<String>> = BTreeMap::new();
        let (mut components, mut logical_axioms) = (0, 0);
        for document in documents {
            for (_, comp) in document.store().iter() {
                components += 1;
                if is_logical(comp.kind()) {
                    logical_axioms += 1;
                }
                *by_kind.entry(kind_name(comp.kind())).or_default() += 1;
                if let Some((entity, iri)) = declared(&comp.component) {
                    entities
                        .entry(format!("{entity:?}"))
                        .or_default()
                        .insert(iri.to_string());
                }
            }
        }
        Counts {
            components,
            logical_axioms,
            by_kind: ComponentKind::all_kinds()
                .into_iter()
                .map(kind_name)
                .filter_map(|name| by_kind.get(&name).map(|&n| (name, n)))
                .collect(),
            entities: ENTITY_KINDS
                .iter()
                .map(|kind| format!("{kind:?}"))
                .filter_map(|name| entities.get(&name).map(|iris| (name, iris.len())))
                .collect(),
        }
    }

    /// The figures from the kind index are those of visiting every component, puns and an entity
    /// declared in two documents included.
    #[test]
    fn counts_from_the_index_as_by_visiting() {
        let a = document(
            1,
            "Prefix(:=<http://e/>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<http://e/a>
Declaration(Class(:A))
Declaration(Class(:B))
Declaration(NamedIndividual(:A))
Declaration(ObjectProperty(:r))
SubClassOf(:A :B)
SubClassOf(ObjectSomeValuesFrom(:r :A) :B)
ClassAssertion(:B :A)
AnnotationAssertion(rdfs:label :A \"A\")
)",
        );
        let b = document(
            2,
            "Prefix(:=<http://e/>)
Ontology(<http://e/b>
Declaration(Class(:A))
Declaration(Class(:C))
DisjointClasses(:A :C)
)",
        );
        for documents in [vec![&a], vec![&b], vec![&a, &b]] {
            assert_eq!(counts(&documents), visited(&documents));
        }
    }
}
