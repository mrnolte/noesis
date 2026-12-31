//! The index the rules read besides the snapshot. Each component adds its facts once; removing it
//! takes them away again, so an update costs as much as the change. Only what the stores of the snapshot do
//! not index already: named subclass edges, what describes a property, annotations of an entity, labels, logical
//! uses.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use model::facts::{Characteristic, Facts, Operand, Shape, Value};
use model::{AxiomId, Iri};

use crate::names;

/// The key of a label for comparisons (P12, P30, P32): the language (`#name` for local names) and the normalized
/// text.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LabelKey {
    /// The language tag, or `#name` for a key made of the local name.
    pub lang: String,
    /// The normalized text ([`names::normalize_label`]).
    pub text: String,
}

/// What describes a property.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Property {
    /// Domain axioms.
    pub domains: BTreeMap<AxiomId, Operand>,
    /// Range axioms.
    pub ranges: BTreeMap<AxiomId, Operand>,
    /// `InverseObjectProperties` axioms with the other property.
    pub inverses: BTreeMap<AxiomId, Iri>,
    /// Characteristics.
    pub characteristics: BTreeMap<AxiomId, Characteristic>,
    /// Equivalent-property axioms with the other properties.
    pub equivalents: BTreeMap<AxiomId, Vec<Iri>>,
}

impl Property {
    fn is_empty(&self) -> bool {
        self.domains.is_empty()
            && self.ranges.is_empty()
            && self.inverses.is_empty()
            && self.characteristics.is_empty()
            && self.equivalents.is_empty()
    }

    /// Whether the property has `characteristic`.
    pub fn has(&self, characteristic: Characteristic) -> bool {
        self.characteristics.values().any(|c| *c == characteristic)
    }

    /// The properties it is inverse or equivalent to.
    pub fn neighbors(&self) -> impl Iterator<Item = &Iri> {
        self.inverses
            .values()
            .chain(self.equivalents.values().flatten())
    }
}

/// The annotations of an entity, as far as the rules need them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Annotations {
    /// Label assertions with their language.
    pub labels: BTreeMap<AxiomId, Option<String>>,
    /// Assertions of the usual label properties that the settings do not count as labels.
    pub uncounted_labels: BTreeSet<AxiomId>,
    /// Comment and definition assertions.
    pub comments: BTreeSet<AxiomId>,
    /// `owl:deprecated true` assertions.
    pub deprecated: BTreeSet<AxiomId>,
    /// Replacements (`dcterms:isReplacedBy`, `IAO_0100001`).
    pub replaced_by: BTreeMap<AxiomId, Iri>,
}

impl Annotations {
    fn is_empty(&self) -> bool {
        self.labels.is_empty()
            && self.uncounted_labels.is_empty()
            && self.comments.is_empty()
            && self.deprecated.is_empty()
            && self.replaced_by.is_empty()
    }
}

/// The index.
#[derive(Debug, Default)]
pub struct Index {
    /// Entity IRIs by namespace, counted across components for header-dependent rules.
    pub namespaces: HashMap<String, BTreeMap<Iri, u32>>,
    /// Named `SubClassOf` edges: sub → sup → axioms.
    pub supers: HashMap<Iri, BTreeMap<Iri, BTreeSet<AxiomId>>>,
    /// Named equivalent classes: class → other → axioms.
    pub equivalent: HashMap<Iri, BTreeMap<Iri, BTreeSet<AxiomId>>>,
    /// Properties.
    pub properties: HashMap<Iri, Property>,
    /// Annotations of entities.
    pub annotations: HashMap<Iri, Annotations>,
    /// Logical axioms that use an IRI (P04).
    pub logical: HashMap<Iri, u32>,
    /// Labels and local names: key → IRI → count.
    pub labels: HashMap<LabelKey, BTreeMap<Iri, u32>>,
    /// Named classes of domains and ranges → the properties → count (P05, P27–P29 compare them up to equivalence).
    pub domain_of: HashMap<Iri, BTreeMap<Iri, u32>>,
    /// Sub-annotation-property edges: sub → sup → count.
    pub sub_annotation: HashMap<Iri, BTreeMap<Iri, u32>>,
    /// The annotation properties whose values count as labels.
    pub label_properties: names::LabelProperties,
}

fn bump<K: Ord>(map: &mut BTreeMap<K, u32>, key: K, add: bool) {
    if add {
        *map.entry(key).or_default() += 1;
    } else if let Some(count) = map.get_mut(&key) {
        *count -= 1;
        if *count == 0 {
            map.remove(&key);
        }
    }
}

/// The label key of a declared IRI's local name, unless the name is an identifier.
pub fn name_key(iri: &Iri) -> Option<LabelKey> {
    let name = names::readable_name(iri);
    if names::is_identifier(&name) {
        return None;
    }
    let text = names::normalize_label(&name);
    (!text.is_empty()).then(|| LabelKey {
        lang: "#name".into(),
        text,
    })
}

/// The label keys of an annotation assertion or a declaration, with `labels` the properties of labels.
pub fn label_keys(facts: &Facts, labels: &names::LabelProperties) -> Vec<(LabelKey, Iri)> {
    let mut out = Vec::new();
    if let Some((_, iri)) = &facts.declares
        && let Some(key) = name_key(iri)
    {
        out.push((key, iri.clone()));
    }
    if let Shape::AnnotationAssertion {
        subject: Some(subject),
        property,
        value: value @ Value::Literal { .. },
    } = &facts.shape
        && labels.contains(property)
    {
        let text = names::normalize_label(value.text().unwrap_or_default());
        if !text.is_empty() {
            out.push((
                LabelKey {
                    lang: value.lang().unwrap_or_default().to_lowercase(),
                    text,
                },
                subject.clone(),
            ));
        }
    }
    out
}

impl Index {
    /// Adds (`add`) or removes the facts of component `id`.
    pub fn apply(&mut self, id: AxiomId, facts: &Facts, add: bool) {
        let iris: BTreeSet<_> = facts
            .uses
            .iter()
            .map(|(_, iri)| iri)
            .chain(facts.declares.iter().map(|(_, iri)| iri))
            .collect();
        for iri in iris {
            let namespace = names::namespace(iri).to_owned();
            let set = self.namespaces.entry(namespace.clone()).or_default();
            bump(set, iri.clone(), add);
            if set.is_empty() {
                self.namespaces.remove(&namespace);
            }
        }
        if model::is_logical(facts.kind) {
            for (_, iri) in &facts.uses {
                let count = self.logical.entry(iri.clone()).or_default();
                if add {
                    *count += 1;
                } else {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        self.logical.remove(iri);
                    }
                }
            }
        }
        for (key, iri) in label_keys(facts, &self.label_properties) {
            let entry = self.labels.entry(key.clone()).or_default();
            bump(entry, iri.clone(), add);
            if entry.is_empty() {
                self.labels.remove(&key);
            }
        }
        match &facts.shape {
            Shape::SubClassOf { sub, sup } => {
                if let (Some(sub), Some(sup)) = (&sub.named, &sup.named)
                    && sub != sup
                {
                    edge(&mut self.supers, sub, sup, id, add);
                }
            }
            Shape::EquivalentClasses(operands) => {
                let named: Vec<&Iri> = operands.iter().filter_map(|o| o.named.as_ref()).collect();
                for a in &named {
                    for b in &named {
                        if a != b {
                            edge(&mut self.equivalent, a, b, id, add);
                        }
                    }
                }
            }
            Shape::SubPropertyOf {
                kind: model::EntityKind::AnnotationProperty,
                sub,
                sup,
            } => {
                let entry = self.sub_annotation.entry(sub.clone()).or_default();
                bump(entry, sup.clone(), add);
                if entry.is_empty() {
                    self.sub_annotation.remove(sub);
                }
            }
            Shape::Domain {
                property, class, ..
            } => {
                self.domain_of_class(class.named.as_ref(), property, add);
                self.property(property, add, |p| {
                    set(&mut p.domains, id, class.clone(), add)
                });
            }
            Shape::Range {
                property, range, ..
            } => {
                self.domain_of_class(range.named.as_ref(), property, add);
                self.property(property, add, |p| {
                    set(&mut p.ranges, id, range.clone(), add)
                });
            }
            Shape::Inverse(a, b) => {
                self.property(a, add, |p| set(&mut p.inverses, id, b.clone(), add));
                if a != b {
                    self.property(b, add, |p| set(&mut p.inverses, id, a.clone(), add));
                }
            }
            Shape::Characteristic {
                property,
                characteristic,
            } => self.property(property, add, |p| {
                set(&mut p.characteristics, id, *characteristic, add);
            }),
            Shape::EquivalentProperties { properties, .. } => {
                for p in properties {
                    let others: Vec<Iri> = properties.iter().filter(|o| *o != p).cloned().collect();
                    self.property(p, add, |entry| set(&mut entry.equivalents, id, others, add));
                }
            }
            Shape::AnnotationAssertion {
                subject: Some(subject),
                property,
                value,
            } => {
                let property = &**property;
                let is_label = self.label_properties.contains(property);
                let is_uncounted = !is_label && names::LABEL_PROPERTIES.contains(&property);
                let is_comment = names::COMMENT_PROPERTIES.contains(&property);
                let is_deprecated = model::facts::deprecates(property, value);
                let replacement = match value {
                    Value::Iri(iri) if names::REPLACEMENT_PROPERTIES.contains(&property) => {
                        Some(iri.clone())
                    }
                    _ => None,
                };
                if is_label || is_uncounted || is_comment || is_deprecated || replacement.is_some()
                {
                    let entry = self.annotations.entry(subject.clone()).or_default();
                    if is_label {
                        set(
                            &mut entry.labels,
                            id,
                            value.lang().map(str::to_lowercase),
                            add,
                        );
                    }
                    if is_uncounted {
                        if add {
                            entry.uncounted_labels.insert(id);
                        } else {
                            entry.uncounted_labels.remove(&id);
                        }
                    }
                    if is_comment {
                        if add {
                            entry.comments.insert(id);
                        } else {
                            entry.comments.remove(&id);
                        }
                    }
                    if is_deprecated {
                        if add {
                            entry.deprecated.insert(id);
                        } else {
                            entry.deprecated.remove(&id);
                        }
                    }
                    if let Some(replacement) = replacement {
                        set(&mut entry.replaced_by, id, replacement, add);
                    }
                    if entry.is_empty() {
                        self.annotations.remove(subject);
                    }
                }
            }
            _ => {}
        }
    }

    fn domain_of_class(&mut self, class: Option<&Iri>, property: &Iri, add: bool) {
        if let Some(class) = class {
            let entry = self.domain_of.entry(class.clone()).or_default();
            bump(entry, property.clone(), add);
            if entry.is_empty() {
                self.domain_of.remove(class);
            }
        }
    }

    fn property(&mut self, iri: &Iri, add: bool, change: impl FnOnce(&mut Property)) {
        if !add && !self.properties.contains_key(iri) {
            return;
        }
        let entry = self.properties.entry(iri.clone()).or_default();
        change(entry);
        if entry.is_empty() {
            self.properties.remove(iri);
        }
    }

    /// Whether `iri` is an annotation property whose literals are text in a language: a known one or a
    /// sub-property of one.
    pub fn is_text_property(&self, iri: &Iri) -> bool {
        let mut seen = vec![iri.clone()];
        let mut at = 0;
        while at < seen.len() {
            if names::is_text_property(&seen[at]) {
                return true;
            }
            if let Some(sups) = self.sub_annotation.get(&seen[at]) {
                for sup in sups.keys() {
                    if !seen.contains(sup) {
                        seen.push(sup.clone());
                    }
                }
            }
            at += 1;
        }
        false
    }

    /// Whether classes `a` and `b` are declared equivalent.
    pub fn equivalent(&self, a: &Iri, b: &Iri) -> bool {
        self.equivalent.get(a).is_some_and(|m| m.contains_key(b))
    }

    /// Whether properties `a` and `b` are declared equivalent.
    pub fn equivalent_properties(&self, a: &Iri, b: &Iri) -> bool {
        self.properties
            .get(a)
            .is_some_and(|p| p.equivalents.values().flatten().any(|o| o == b))
    }
}

fn edge(
    map: &mut HashMap<Iri, BTreeMap<Iri, BTreeSet<AxiomId>>>,
    from: &Iri,
    to: &Iri,
    id: AxiomId,
    add: bool,
) {
    if add {
        map.entry(from.clone())
            .or_default()
            .entry(to.clone())
            .or_default()
            .insert(id);
    } else if let Some(targets) = map.get_mut(from) {
        if let Some(ids) = targets.get_mut(to) {
            ids.remove(&id);
            if ids.is_empty() {
                targets.remove(to);
            }
        }
        if targets.is_empty() {
            map.remove(from);
        }
    }
}

fn set<V>(map: &mut BTreeMap<AxiomId, V>, id: AxiomId, value: V, add: bool) {
    if add {
        map.insert(id, value);
    } else {
        map.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::{AxiomKey, DocId};

    fn facts_of(text: &str) -> Vec<Facts> {
        let text = format!(
            "Prefix(:=<http://e/>)
Ontology(<http://e/o>
{text}
)"
        );
        let parsed = model::load(text.as_bytes(), &model::LoadOptions::default())
            .unwrap_or_else(|e| panic!("{e}"));
        parsed
            .components
            .iter()
            .map(|comp| model::facts::facts(comp))
            .collect()
    }

    #[test]
    fn only_logical_axioms_connect_an_entity() {
        let mut index = Index::default();
        let facts = facts_of(
            "SubAnnotationPropertyOf(:note :remark)
AnnotationPropertyDomain(:note :Doc)
             AnnotationPropertyRange(:note :Doc)
SubClassOf(:A :B)",
        );
        for (n, facts) in facts.iter().enumerate() {
            let id = AxiomId {
                doc: DocId::from_raw(0),
                key: AxiomKey::from_raw(n as u64),
            };
            index.apply(id, facts, true);
        }
        let connected: BTreeSet<String> = index.logical.keys().map(ToString::to_string).collect();
        assert_eq!(
            connected,
            ["http://e/A", "http://e/B"].map(str::to_owned).into()
        );
    }

    #[test]
    fn label_keys_come_from_the_label_annotations_the_index_holds() {
        // Every label key of an assertion belongs to one the index keeps in `Annotations::labels`, so that the keys
        // of an IRI can be derived from those.
        let facts = facts_of(
            "AnnotationAssertion(rdfs:label :A \"Thing\"@en)
AnnotationAssertion(<http://www.w3.org/2004/02/skos/core#prefLabel> :A \"other\")
AnnotationAssertion(rdfs:label :A :B)
AnnotationAssertion(rdfs:comment :A \"no label\")
AnnotationAssertion(rdfs:label _:x \"blank\")",
        );
        let mut index = Index::default();
        for (n, facts) in facts.iter().enumerate() {
            let id = AxiomId {
                doc: DocId::from_raw(0),
                key: AxiomKey::from_raw(n as u64),
            };
            index.apply(id, facts, true);
            for (_, subject) in label_keys(facts, &names::LabelProperties::default()) {
                assert!(
                    index
                        .annotations
                        .get(&subject)
                        .is_some_and(|a| a.labels.contains_key(&id)),
                    "{facts:?}"
                );
            }
        }
        assert_eq!(index.labels.len(), 2);
    }
}
