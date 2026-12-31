//! Findings: what a rule reports, on the level of the model. `api` turns them into diagnostics
//! with places in the source texts and messages.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use model::{AxiomId, DocId, EntityKind, Iri};

/// What part of the ontology header a finding points to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum HeaderPart {
    /// The ontology IRI.
    OntologyIri,
    /// The version IRI.
    VersionIri,
}

/// Where a finding is, on the level of the model. A diagnostic shows each target.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// A component; with an IRI, the token of that IRI in it.
    Component {
        /// The component.
        id: AxiomId,
        /// The IRI in it, if the finding is about one.
        iri: Option<Iri>,
    },
    /// A literal in a component: the token of its text.
    Literal {
        /// The component.
        id: AxiomId,
        /// The lexical form, shared with the finding's kind and its places.
        text: Arc<str>,
    },
    /// An entity in a document: its declaration, else its first use there.
    Entity {
        /// The document.
        doc: DocId,
        /// The entity.
        iri: Iri,
    },
    /// The prefix declaration `name` of a document.
    Prefix {
        /// The document.
        doc: DocId,
        /// The prefix name (`""` for the default prefix).
        name: String,
    },
    /// A part of the ontology header.
    Header {
        /// The document.
        doc: DocId,
        /// Which part.
        part: HeaderPart,
    },
    /// The import of `iri` in a document.
    Import {
        /// The document.
        doc: DocId,
        /// The imported IRI.
        iri: String,
    },
    /// A whole document.
    Document(DocId),
}

impl Target {
    /// The document the target is in.
    pub fn doc(&self) -> DocId {
        match self {
            Target::Component { id, .. } | Target::Literal { id, .. } => id.doc,
            Target::Entity { doc, .. }
            | Target::Prefix { doc, .. }
            | Target::Header { doc, .. }
            | Target::Import { doc, .. }
            | Target::Document(doc) => *doc,
        }
    }
}

/// The data of a finding, by rule: what `api` needs for the message and the quick fixes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FindingKind {
    /// `meta.version-mismatch`.
    VersionMismatch {
        /// The version in the version IRI.
        version: String,
        /// Where `version` is in the version IRI, in bytes ([`crate::names::version_span`]).
        span: std::ops::Range<usize>,
        /// The `owl:versionInfo` text.
        info: String,
        /// The ontology annotation with `owl:versionInfo`.
        annotation: AxiomId,
        /// The version IRI.
        version_iri: Iri,
    },
    /// `meta.no-license`.
    NoLicense,
    /// `literal.no-language`.
    NoLanguage {
        /// The annotation indices below the row, empty for the row itself.
        path: Vec<u32>,
        /// The property.
        property: Iri,
        /// The text.
        text: Arc<str>,
    },
    /// `label.missing-language`.
    LabelMissingLanguage {
        /// The entity.
        iri: Iri,
        /// The languages without label.
        languages: Vec<String>,
    },
    /// `import.unused`.
    UnusedImport {
        /// The imported IRI.
        import: String,
        /// The import component.
        component: AxiomId,
    },
    /// `prefix.unused`.
    UnusedPrefix {
        /// The prefix name.
        name: String,
        /// Its namespace.
        namespace: String,
        /// The unused prefixes of the document, this one among them, by name.
        unused: Vec<String>,
    },
    /// `prefix.duplicate-namespace`.
    DuplicateNamespace {
        /// The prefix found.
        name: String,
        /// The first prefix with the namespace.
        other: String,
        /// The namespace.
        namespace: String,
    },
    /// `prefix.from-unresolved-import`.
    PrefixOfUnresolvedImport {
        /// The prefix name.
        name: String,
        /// The namespace.
        namespace: String,
        /// The unresolved import.
        import: String,
        /// Whether nothing in the document uses the namespace (`prefix.unused` holds too, unless the settings allow it).
        unused: bool,
    },
    /// `owl.undeclared-entity`.
    Undeclared {
        /// The entity.
        iri: Iri,
        /// How it is used.
        kind: EntityKind,
        /// Declared entities in project documents of the closure with a similar name, the closest first.
        similar: Vec<Iri>,
        /// The document to declare it in.
        doc: DocId,
    },
    /// `owl.deprecated-usage`.
    Deprecated {
        /// The deprecated entity.
        iri: Iri,
        /// Its replacement (`dcterms:isReplacedBy`, `IAO_0100001`), if given.
        replacement: Option<Iri>,
    },
    /// `owl.punning`.
    Punning {
        /// The IRI.
        iri: Iri,
        /// The kinds it is declared as, with the declaration.
        kinds: Vec<(EntityKind, AxiomId)>,
    },
    /// `annotation.missing-label`, `annotation.missing-comment`.
    MissingAnnotation {
        /// The entity.
        iri: Iri,
        /// Its kind.
        kind: EntityKind,
    },
    /// A modeling pitfall about one entity (P03, P04, P07, P11, P13, P21, P33, P36), with the axioms involved.
    Entity {
        /// The entity.
        iri: Iri,
        /// Its kind.
        kind: EntityKind,
        /// Axioms the quick fixes change, if any.
        axioms: Vec<AxiomId>,
        /// For P11: what is missing (`domain`, `range`).
        missing: Vec<&'static str>,
    },
    /// A modeling pitfall about two or more entities (P02, P05, P12, P26, P27, P30, P32, P40), with the axioms
    /// involved.
    Entities {
        /// The entities.
        iris: Vec<Iri>,
        /// Axioms the quick fixes change, if any.
        axioms: Vec<AxiomId>,
    },
    /// `modeling.multiple-domains`.
    MultipleDomains {
        /// The property.
        property: Iri,
        /// Its kind.
        kind: EntityKind,
        /// The domain axioms, if there are several.
        domains: Vec<AxiomId>,
        /// The range axioms, if there are several.
        ranges: Vec<AxiomId>,
    },
    /// `modeling.class-cycle`: the classes of the cycle and its `SubClassOf` axioms.
    Cycle {
        /// The classes, in order.
        classes: Vec<Iri>,
        /// The axioms, one per edge.
        axioms: Vec<AxiomId>,
    },
    /// `modeling.misused-annotation`: a label and a comment that look swapped, are the same or empty.
    MisusedAnnotation {
        /// The entity.
        iri: Iri,
        /// The label axiom.
        label: AxiomId,
        /// The comment axiom.
        comment: AxiomId,
    },
    /// `modeling.misused-annotation`: the only label of an entity, which describes it.
    DescribingLabel {
        /// The entity.
        iri: Iri,
        /// The label axiom.
        label: AxiomId,
        /// The empty `rdfs:comment`s in its document, in its language or without one.
        empty: Vec<AxiomId>,
    },
    /// `modeling.naming-convention`: the convention most entities follow and the entities that do not.
    NamingConvention {
        /// The convention of the majority.
        majority: &'static str,
        /// The entities that differ.
        iris: Vec<Iri>,
    },
    /// `project.duplicate-annotation`, `project.functional-annotation`: annotations of one subject and property.
    AnnotationValues {
        /// The subject.
        subject: Iri,
        /// The property.
        property: Iri,
        /// The language, for a functional annotation.
        lang: Option<String>,
        /// The annotation assertions by value: one group per value, ordered by value, each in document order of its
        /// documents; for the same annotation in several documents, one group.
        values: Vec<Vec<AxiomId>>,
    },
    /// `project.missing-ontology-iri`.
    MissingOntologyIri,
    /// A document-wide finding without data (P10).
    Document,
}

/// One finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The rule.
    pub rule: &'static str,
    /// What identifies the problem across revisions within the rule, e.g. the document and the IRI.
    pub key: String,
    /// Where it is shown; the first is the main place.
    pub targets: Vec<Target>,
    /// Places that are named, not marked.
    pub related: Vec<Target>,
    /// The data of the rule.
    pub kind: FindingKind,
}

impl Finding {
    /// A stable id from rule and key.
    pub fn id(&self) -> FindingId {
        FindingId::of(self.rule, &self.key)
    }
}

/// A deterministic hash of a finding's rule and semantic key, independent of its source location.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FindingId(pub u64);

impl FindingId {
    /// The id of the finding of `rule` with `key`.
    pub fn of(rule: &str, key: &str) -> FindingId {
        // FNV-1a: stable across runs and platforms, unlike the default hasher.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in rule.bytes().chain([0]).chain(key.bytes()) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        FindingId(hash)
    }
}

impl Hash for Finding {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.rule.hash(state);
        self.key.hash(state);
    }
}
