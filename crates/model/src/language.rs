//! Expressivity (description logic name) and OWL 2 profiles of a document and of its import closure,
//! from Horned-OWL's `horned-profile`.
//!
//! A [`Language`] is built once from the documents and then follows their changes: [`Language::follow`] visits
//! only what differs between two versions of a document (`ComponentStore::changes`), and the analysis checks again
//! only what a change touches.

use std::sync::Arc;

use horned_owl::model::ArcStr;
use horned_profile::Analysis;

pub use horned_profile::{Construct, Expressivity, ParseExpressivityError, Profile};

use crate::{AxiomId, Comp, Component, DocId, Document};

/// One way components break an OWL 2 profile, naming the axiom where there is one.
pub type Violation = horned_profile::Violation<ArcStr>;

/// What an ontology or its import closure should stay within: an OWL 2 profile or a description logic name
/// such as `ALC`, read as a limit (a letter allows what the name absorbs into it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// An OWL 2 profile.
    Profile(Profile),
    /// A description logic name.
    Name(Expressivity),
}

/// Why a text is not a target.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason} (at {at})")]
pub struct TargetError {
    /// The byte offset where it goes wrong.
    pub at: usize,
    /// What is wrong.
    pub reason: &'static str,
}

impl std::str::FromStr for Target {
    type Err = TargetError;

    /// `DL`, `EL`, `QL` or `RL` (also with `OWL 2 ` before) for a profile, else a description logic name.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        let profile = text.strip_prefix("OWL 2 ").unwrap_or(text);
        Ok(match profile {
            "DL" => Target::Profile(Profile::OWL2DL),
            "EL" => Target::Profile(Profile::EL),
            "QL" => Target::Profile(Profile::QL),
            "RL" => Target::Profile(Profile::RL),
            _ => Target::Name(
                text.parse()
                    .map_err(|e: ParseExpressivityError| TargetError {
                        at: e.at,
                        reason: e.reason,
                    })?,
            ),
        })
    }
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Target::Profile(profile) => f.write_str(profile_name(*profile)),
            Target::Name(name) => name.fmt(f),
        }
    }
}

/// The short name of a profile: `DL`, `EL`, `QL`, `RL`.
pub fn profile_name(profile: Profile) -> &'static str {
    match profile {
        Profile::OWL2DL => "DL",
        Profile::EL => "EL",
        Profile::QL => "QL",
        Profile::RL => "RL",
    }
}

/// The violations of `profile`'s rules that `comp` has by itself (for EL, QL and RL with those of OWL 2 DL).
pub fn local_violations(profile: Profile, comp: &Comp) -> Vec<Violation> {
    horned_profile::local_violations(profile, comp)
}

/// What one component breaks of a target by itself, whatever the other components are.
#[derive(Clone, Debug)]
pub enum Breach {
    /// The constructs it uses beyond a description logic name.
    Beyond(Expressivity),
    /// The violations of a profile's rules that look at one component alone.
    Violations(Vec<Violation>),
}

/// What `comp` breaks of `target` by itself; `None` if nothing. Needs no [`Language`]: a check can tell these as it
/// goes, and the rest ([`Language::global_violations`]) once the language is built.
pub fn breach(target: Target, comp: &Comp) -> Option<Breach> {
    match target {
        Target::Name(name) => {
            let beyond = Expressivity::of_component(&comp.component).beyond(name);
            (beyond != Expressivity::default()).then_some(Breach::Beyond(beyond))
        }
        Target::Profile(profile) => {
            let violations = horned_profile::local_violations(profile, comp);
            (!violations.is_empty()).then_some(Breach::Violations(violations))
        }
    }
}

/// A violation in words: `text` with one `{}` per IRI of `iris`, in order, for the UI to make references of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Described {
    /// The sentence, starting with a verb („Uses …“), with `{}` where an IRI goes.
    pub text: String,
    /// The IRIs, in the order of the `{}`.
    pub iris: Vec<crate::Iri>,
    /// What kind of violation, in a few words („Inverse Property“), as a list shows it beside the sentence.
    pub category: &'static str,
}

impl Described {
    fn plain(text: &str) -> Described {
        Described {
            text: text.to_owned(),
            iris: Vec::new(),
            category: "",
        }
    }

    fn with(text: &str, iri: &crate::Iri) -> Described {
        Described {
            text: text.to_owned(),
            iris: vec![iri.clone()],
            category: "",
        }
    }
}

/// What kind of violation `violation` is, in a few words in Title Case.
pub fn violation_category(violation: &Violation) -> &'static str {
    use horned_profile::Violation as V;
    match violation {
        V::UseOfNonAtomicClassExpression { .. } | V::UseOfIllegalClassExpression { .. } => {
            "Class Expression"
        }
        V::UseOfNonSubClassExpression { .. } => "Left of SubClassOf",
        V::UseOfNonSuperClassExpression { .. } => "Right of SubClassOf",
        V::UseOfClassExpressionWithTooFewOperands { .. }
        | V::UseOfDataRangeWithTooFewOperands { .. } => "Too Few Operands",
        V::UseOfBuiltinDatatypeInDatatypeDefinition { .. } => "Datatype Definition",
        V::UseOfNonSimplePropertyInObjectHasSelf { .. }
        | V::UseOfNonSimplePropertyInCardinalityRestriction { .. }
        | V::UseOfNonSimplePropertyInDisjointPropertiesAxiom { .. }
        | V::UseOfNonSimplePropertyInIrreflexivePropertyAxiom { .. }
        | V::UseOfNonSimplePropertyInAsymmetricPropertyAxiom { .. }
        | V::UseOfNonSimplePropertyInFunctionalPropertyAxiom { .. }
        | V::UseOfNonSimplePropertyInInverseFunctionalPropertyAxiom { .. } => "Non-Simple Property",
        V::UseOfPropertyInChainCausingCycle { .. } => "Property Chain Cycle",
        V::UseOfUndeclaredClass { .. }
        | V::UseOfUndeclaredObjectProperty { .. }
        | V::UseOfUndeclaredDataProperty { .. }
        | V::UseOfUndeclaredAnnotationProperty { .. }
        | V::UseOfUndeclaredDatatype { .. } => "Undeclared Entity",
        V::UseOfIllegalPunning { .. } => "Punning",
        V::UseOfReservedVocabulary { .. } => "Reserved Vocabulary",
        V::UseOfDataOneOfWithMultipleLiterals { .. } => "Data Enumeration",
        V::UseOfObjectPropertyInverse { .. } => "Inverse Property",
        V::UseOfAnonymousIndividual { .. } => "Anonymous Individual",
        V::UseOfPropertyChainWithoutRangeOnLastProperty { .. } => "Property Chain Range",
        V::UseOfIllegalAxiomKind { .. } => "Axiom Kind",
    }
}

/// What a violation says, in words.
pub fn describe(violation: &Violation) -> Described {
    Described {
        category: violation_category(violation),
        ..sentence(violation)
    }
}

/// The sentence of `violation`, without its category.
fn sentence(violation: &Violation) -> Described {
    use horned_owl::model::ObjectPropertyExpression as Ope;
    use horned_profile::Violation as V;
    let property = |ope: &Ope<ArcStr>| match ope {
        Ope::ObjectProperty(p) | Ope::InverseObjectProperty(p) => p.0.clone(),
    };
    match violation {
        V::UseOfNonAtomicClassExpression { .. } => {
            Described::plain("Uses a class expression where only a class is allowed")
        }
        V::UseOfNonSubClassExpression { .. } => Described::plain(
            "Uses a class expression the profile does not allow on the left of a subclass axiom",
        ),
        V::UseOfNonSuperClassExpression { .. } => Described::plain(
            "Uses a class expression the profile does not allow on the right of a subclass axiom",
        ),
        V::UseOfIllegalClassExpression { .. } => {
            Described::plain("Uses a class expression the profile does not allow")
        }
        V::UseOfClassExpressionWithTooFewOperands { .. } => {
            Described::plain("Uses an intersection or union with fewer than two classes")
        }
        V::UseOfDataRangeWithTooFewOperands { .. } => {
            Described::plain("Uses a data intersection or union with fewer than two ranges")
        }
        V::UseOfBuiltinDatatypeInDatatypeDefinition { .. } => {
            Described::plain("Defines a built-in datatype anew")
        }
        V::UseOfNonSimplePropertyInObjectHasSelf { ope, .. } => Described::with(
            "Uses the non-simple property {} in a self restriction",
            &property(ope),
        ),
        V::UseOfNonSimplePropertyInCardinalityRestriction { ope, .. } => Described::with(
            "Uses the non-simple property {} in a cardinality restriction",
            &property(ope),
        ),
        V::UseOfNonSimplePropertyInDisjointPropertiesAxiom { .. } => {
            Described::plain("Makes a non-simple property disjoint")
        }
        V::UseOfNonSimplePropertyInIrreflexivePropertyAxiom { .. } => {
            Described::plain("Makes a non-simple property irreflexive")
        }
        V::UseOfNonSimplePropertyInAsymmetricPropertyAxiom { .. } => {
            Described::plain("Makes a non-simple property asymmetric")
        }
        V::UseOfNonSimplePropertyInFunctionalPropertyAxiom { .. } => {
            Described::plain("Makes a non-simple property functional")
        }
        V::UseOfNonSimplePropertyInInverseFunctionalPropertyAxiom { .. } => {
            Described::plain("Makes a non-simple property inverse functional")
        }
        V::UseOfPropertyInChainCausingCycle { cycle } => Described {
            text: format!(
                "Makes the property chains cyclic: {}",
                vec!["{}"; cycle.len()].join(" → ")
            ),
            iris: cycle.iter().map(|p| p.0.clone()).collect(),
            category: "",
        },
        V::UseOfUndeclaredClass { iri } => Described::with("Uses the undeclared class {}", iri),
        V::UseOfUndeclaredObjectProperty { iri } => {
            Described::with("Uses the undeclared object property {}", iri)
        }
        V::UseOfUndeclaredDataProperty { iri } => {
            Described::with("Uses the undeclared data property {}", iri)
        }
        V::UseOfUndeclaredAnnotationProperty { iri } => {
            Described::with("Uses the undeclared annotation property {}", iri)
        }
        V::UseOfUndeclaredDatatype { iri } => {
            Described::with("Uses the undeclared datatype {}", iri)
        }
        V::UseOfIllegalPunning { iri, kinds } => Described {
            text: format!("Declares {{}} as {}", kinds.join(" and ")),
            iris: vec![iri.clone()],
            category: "",
        },
        V::UseOfReservedVocabulary { iri } => Described::with("Declares the reserved IRI {}", iri),
        V::UseOfDataOneOfWithMultipleLiterals { .. } => {
            Described::plain("Uses an enumeration of more than one literal")
        }
        V::UseOfObjectPropertyInverse { .. } => Described::plain("Uses an inverse property"),
        V::UseOfAnonymousIndividual { .. } => Described::plain("Uses an anonymous individual"),
        V::UseOfPropertyChainWithoutRangeOnLastProperty { .. } => Described::plain(
            "Uses a property chain whose super-property has a range the last property lacks",
        ),
        V::UseOfIllegalAxiomKind { reason, .. } => Described {
            text: format!("Is an axiom the profile does not allow ({reason})"),
            iris: Vec::new(),
            category: "",
        },
    }
}

/// Whether a violation is the use of an undeclared IRI (Noesis reports those with its own rule).
pub fn is_undeclared(violation: &Violation) -> bool {
    use horned_profile::Violation as V;
    matches!(
        violation,
        V::UseOfUndeclaredClass { .. }
            | V::UseOfUndeclaredObjectProperty { .. }
            | V::UseOfUndeclaredDataProperty { .. }
            | V::UseOfUndeclaredAnnotationProperty { .. }
            | V::UseOfUndeclaredDatatype { .. }
    )
}

/// The IRI a violation without an axiom is about (an undeclared, punned or reserved IRI, the first property of a
/// cycle).
pub fn violation_iri(violation: &Violation) -> Option<&crate::Iri> {
    use horned_profile::Violation as V;
    match violation {
        V::UseOfUndeclaredClass { iri }
        | V::UseOfUndeclaredObjectProperty { iri }
        | V::UseOfUndeclaredDataProperty { iri }
        | V::UseOfUndeclaredAnnotationProperty { iri }
        | V::UseOfUndeclaredDatatype { iri }
        | V::UseOfIllegalPunning { iri, .. }
        | V::UseOfReservedVocabulary { iri } => Some(iri),
        V::UseOfPropertyInChainCausingCycle { cycle } => cycle.first().map(|p| &p.0),
        _ => None,
    }
}

/// What a construct of a description logic name means, e.g. „complex concept negation“ for `C`.
pub fn construct_title(construct: Construct) -> &'static str {
    match construct {
        Construct::S => "ALC with transitive roles",
        Construct::AL => "attributive language",
        Construct::C => "complex concept negation",
        Construct::U => "concept union",
        Construct::E => "full existential restrictions",
        Construct::R => "complex role inclusions and role properties",
        Construct::H => "role hierarchy",
        Construct::O => "nominals",
        Construct::I => "inverse roles",
        Construct::N => "unqualified cardinality restrictions",
        Construct::Q => "qualified cardinality restrictions",
        Construct::F => "functional roles",
        Construct::Transitive => "transitive roles",
        Construct::D => "datatypes",
    }
}

/// The constructs a document can use, each on its own, in the order a name lists them; `S` is no construct of its
/// own but stands for `ALC` with `+`.
const CONSTRUCTS: [Construct; 13] = [
    Construct::AL,
    Construct::C,
    Construct::U,
    Construct::E,
    Construct::R,
    Construct::H,
    Construct::O,
    Construct::I,
    Construct::N,
    Construct::Q,
    Construct::F,
    Construct::Transitive,
    Construct::D,
];

/// The constructs of an expressivity, each on its own (not simplified like the name): `C` and `E` stay apart.
pub fn constructs_of(expressivity: Expressivity) -> Vec<Construct> {
    CONSTRUCTS
        .into_iter()
        .filter(|c| expressivity.has(*c))
        .collect()
}

/// The construct written `letter` as a name writes it (`C`, `+`, `(D)`); `None` for any other text and for `S`.
pub fn construct(letter: &str) -> Option<Construct> {
    CONSTRUCTS.into_iter().find(|c| c.as_str() == letter)
}

/// The axiom a violation is about; `None` for one about an IRI or a cycle of properties.
pub fn violation_axiom(violation: &Violation) -> Option<&Comp> {
    use horned_profile::Violation as V;
    match violation {
        V::UseOfNonAtomicClassExpression { axiom, .. }
        | V::UseOfNonSubClassExpression { axiom, .. }
        | V::UseOfNonSuperClassExpression { axiom, .. }
        | V::UseOfIllegalClassExpression { axiom, .. }
        | V::UseOfClassExpressionWithTooFewOperands { axiom, .. }
        | V::UseOfDataRangeWithTooFewOperands { axiom, .. }
        | V::UseOfBuiltinDatatypeInDatatypeDefinition { axiom }
        | V::UseOfNonSimplePropertyInObjectHasSelf { axiom, .. }
        | V::UseOfNonSimplePropertyInCardinalityRestriction { axiom, .. }
        | V::UseOfNonSimplePropertyInDisjointPropertiesAxiom { axiom }
        | V::UseOfNonSimplePropertyInIrreflexivePropertyAxiom { axiom }
        | V::UseOfNonSimplePropertyInAsymmetricPropertyAxiom { axiom }
        | V::UseOfNonSimplePropertyInFunctionalPropertyAxiom { axiom }
        | V::UseOfNonSimplePropertyInInverseFunctionalPropertyAxiom { axiom }
        | V::UseOfDataOneOfWithMultipleLiterals { axiom }
        | V::UseOfObjectPropertyInverse { axiom }
        | V::UseOfAnonymousIndividual { axiom }
        | V::UseOfPropertyChainWithoutRangeOnLastProperty { axiom, .. }
        | V::UseOfIllegalAxiomKind { axiom, .. } => Some(axiom),
        V::UseOfPropertyInChainCausingCycle { .. }
        | V::UseOfUndeclaredClass { .. }
        | V::UseOfUndeclaredObjectProperty { .. }
        | V::UseOfUndeclaredDataProperty { .. }
        | V::UseOfUndeclaredAnnotationProperty { .. }
        | V::UseOfUndeclaredDatatype { .. }
        | V::UseOfIllegalPunning { .. }
        | V::UseOfReservedVocabulary { .. } => None,
    }
}

/// Which components of the documents count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    /// All components of the first document; of the others (the rest of its import closure) only the declarations,
    /// as context: entities declared in an import count as declared, and the declarations themselves count for
    /// nothing else (no construct, no violation; as the OWL API checks an ontology without its imports).
    Document,
    /// All components of all documents: the import closure.
    Closure,
}

/// The expressivity and profiles of documents, kept up to date.
pub struct Language {
    scope: Scope,
    /// The documents, the first one being the one asked about, in the versions the analysis holds.
    docs: Vec<(DocId, Arc<Document>)>,
    analysis: Analysis<ArcStr, Arc<Comp>>,
}

impl Language {
    /// The language of `docs` (the first one being the one asked about) in `scope`.
    /// Build it on a task: large import closures take seconds.
    pub fn build(scope: Scope, docs: Vec<(DocId, Arc<Document>)>) -> Language {
        let mut language = Language {
            scope,
            docs: Vec::new(),
            analysis: Analysis::new(),
        };
        for (i, (_, document)) in docs.iter().enumerate() {
            for (_, comp) in document.store().iter_shared() {
                match language.role(i == 0, &comp.component) {
                    Role::Member => {
                        language.analysis.insert(Arc::clone(comp));
                    }
                    Role::Context => {
                        language.analysis.insert_context(Arc::clone(comp));
                    }
                    Role::None => {}
                }
            }
        }
        language.docs = docs;
        language
    }

    /// Whether it is of the document asked about or of its imports closure.
    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// The documents it is about, the first one being the one asked about.
    pub fn documents(&self) -> impl Iterator<Item = DocId> + '_ {
        self.docs.iter().map(|(id, _)| *id)
    }

    /// Whether it holds for these versions of the documents.
    pub fn fits(&self, docs: &[(DocId, Arc<Document>)]) -> bool {
        self.docs.len() == docs.len()
            && self.docs.iter().zip(docs).all(|((a, x), (b, y))| {
                a == b && (Arc::ptr_eq(x, y) || x.store().same_components(y.store()))
            })
    }

    /// Follows the documents to these versions; `false` (and unchanged) if they are other documents, or in another
    /// order: then build anew.
    pub fn follow(&mut self, docs: &[(DocId, Arc<Document>)]) -> bool {
        if self.docs.len() != docs.len()
            || self.docs.iter().zip(docs).any(|((a, _), (b, _))| a != b)
        {
            return false;
        }
        for i in 0..docs.len() {
            let (old, new) = (&self.docs[i].1, &docs[i].1);
            if Arc::ptr_eq(old, new) {
                continue;
            }
            for (comp, added) in old.store().changes(new.store()) {
                let role = self.role(i == 0, &comp.component);
                match (role, added) {
                    (Role::None, _) => {}
                    (Role::Member, true) => {
                        self.analysis.insert(Arc::clone(comp));
                    }
                    (Role::Context, true) => {
                        self.analysis.insert_context(Arc::clone(comp));
                    }
                    (_, false) if self.held(comp, role, docs) => {}
                    (Role::Member, false) => {
                        self.analysis.remove(comp);
                    }
                    (Role::Context, false) => {
                        self.analysis.remove_context(comp);
                    }
                }
            }
        }
        self.docs = docs.to_vec();
        true
    }

    /// The expressivity, e.g. `SROIQ(D)`.
    pub fn expressivity(&self) -> Expressivity {
        self.analysis.expressivity()
    }

    /// The OWL 2 profiles the components conform to, in the order DL, EL, QL, RL.
    pub fn profiles(&mut self) -> Vec<Profile> {
        self.analysis.profiles()
    }

    /// The violations of `profile` that need the other components (simple properties, declarations, punning, chain
    /// cycles, EL's chain ranges); with [`breach`] of each component, all of them. Takes time in what violates.
    pub fn global_violations(&mut self, profile: Profile) -> Vec<Violation> {
        self.analysis.global_violations(profile)
    }

    /// The components that count in this scope, with where they are.
    pub fn components(&self) -> impl Iterator<Item = (AxiomId, &Comp)> + '_ {
        self.docs
            .iter()
            .enumerate()
            .flat_map(move |(i, (doc, document))| {
                document
                    .store()
                    .iter()
                    .filter(move |(_, comp)| self.role(i == 0, &comp.component) == Role::Member)
                    .map(move |(key, comp)| (AxiomId { doc: *doc, key }, comp))
            })
    }

    /// How a component of the document at position `first` (0: the one asked about) counts in this scope.
    fn role(&self, first: bool, component: &Component) -> Role {
        if first || self.scope == Scope::Closure {
            Role::Member
        } else if crate::declared(component).is_some() {
            Role::Context
        } else {
            Role::None
        }
    }

    /// Whether a document (in `docs`, the new versions) holds `comp` in the same `role`: another one, or the same one
    /// under another key (a reload gives new keys, and its additions may come before its removals).
    fn held(&self, comp: &Comp, role: Role, docs: &[(DocId, Arc<Document>)]) -> bool {
        docs.iter().enumerate().any(|(i, (_, document))| {
            self.role(i == 0, &comp.component) == role && document.store().find(comp).is_some()
        })
    }
}

/// How a component counts in a [`Language`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// With all it says.
    Member,
    /// A declaration of an import of the document asked about: it only declares.
    Context,
    /// Not at all.
    None,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Editable, Format, LoadOptions, load};

    #[test]
    fn construct_parses_every_letter() {
        for construct in CONSTRUCTS {
            assert_eq!(super::construct(construct.as_str()), Some(construct));
        }
        let letters: Vec<&str> = CONSTRUCTS.iter().map(|c| c.as_str()).collect();
        assert_eq!(
            letters,
            [
                "AL", "C", "U", "E", "R", "H", "O", "I", "N", "Q", "F", "+", "(D)"
            ]
        );
        for other in ["S", "", "c", "D", "X"] {
            assert_eq!(super::construct(other), None, "{other}");
        }
    }

    fn doc(text: &str) -> Arc<Document> {
        let src = format!(
            "Prefix(:=<http://example.com/>)\nPrefix(owl:=<http://www.w3.org/2002/07/owl#>)\n\
             Ontology(<http://example.com/o>\n{text}\n)"
        );
        let options = LoadOptions {
            format: Some(Format::Functional),
            ..LoadOptions::default()
        };
        let parsed = load(src.as_bytes(), &options).unwrap_or_else(|e| panic!("{e}"));
        Arc::new(Document::from_parsed(
            DocId::from_raw(0),
            "o.ofn".into(),
            Editable::default(),
            parsed,
        ))
    }

    #[test]
    fn closure_counts_a_component_until_no_document_has_it() {
        let a = doc("Declaration(Class(:A)) DisjointClasses(:A ObjectComplementOf(:B))");
        let b = doc("Declaration(Class(:B)) DisjointClasses(:A ObjectComplementOf(:B))");
        let docs = vec![
            (DocId::from_raw(0), Arc::clone(&a)),
            (DocId::from_raw(1), Arc::clone(&b)),
        ];
        let mut closure = Language::build(Scope::Closure, docs);
        assert_eq!(closure.expressivity().to_string(), "ALC");

        let a2 = doc("Declaration(Class(:A))");
        assert!(closure.follow(&[
            (DocId::from_raw(0), a2),
            (DocId::from_raw(1), Arc::clone(&b))
        ]));
        assert_eq!(
            closure.expressivity().to_string(),
            "ALC",
            "the import still has it"
        );

        let b2 = doc("Declaration(Class(:B))");
        assert!(closure.follow(&[
            (DocId::from_raw(0), doc("Declaration(Class(:A))")),
            (DocId::from_raw(1), b2)
        ]));
        assert_eq!(closure.expressivity().to_string(), "AL");
    }

    #[test]
    fn document_counts_declarations_of_its_imports() {
        let a = doc("Declaration(Class(:A)) SubClassOf(:A :B)");
        let b = doc("Declaration(Class(:B)) DisjointClasses(:B :C) Declaration(Class(:C))");
        let mut document = Language::build(
            Scope::Document,
            vec![
                (DocId::from_raw(0), Arc::clone(&a)),
                (DocId::from_raw(1), Arc::clone(&b)),
            ],
        );
        assert_eq!(
            document.expressivity().to_string(),
            "AL",
            "the import's axioms do not count"
        );
        assert_eq!(
            document.profiles(),
            vec![Profile::OWL2DL, Profile::EL, Profile::QL, Profile::RL],
            ":B is declared in the import"
        );
        let alone = Language::build(Scope::Document, vec![(DocId::from_raw(0), a)]).profiles();
        assert!(alone.is_empty(), ":B is undeclared without the import");
    }

    /// A declaration in an import outside a profile does not take the document out of it (GO: `xsd:date` declared in
    /// an import made the root ontology „not EL“).
    #[test]
    fn document_is_not_judged_by_its_imports_declarations() {
        let root = doc("Declaration(Class(:A))");
        let import = doc("Declaration(Datatype(<http://www.w3.org/2001/XMLSchema#date>))");
        let docs = vec![
            (DocId::from_raw(0), Arc::clone(&root)),
            (DocId::from_raw(1), Arc::clone(&import)),
        ];
        let mut document = Language::build(Scope::Document, docs.clone());
        assert_eq!(
            document.profiles(),
            vec![Profile::OWL2DL, Profile::EL, Profile::QL, Profile::RL]
        );
        assert!(
            document
                .components()
                .all(|(id, _)| id.doc == DocId::from_raw(0)),
            "only the root's own"
        );
        let mut closure = Language::build(Scope::Closure, docs);
        assert!(
            !closure.profiles().contains(&Profile::EL),
            "the closure has it"
        );
        // Followed: the import's declaration goes, and comes again.
        assert!(document.follow(&[
            (DocId::from_raw(0), Arc::clone(&root)),
            (DocId::from_raw(1), doc(""))
        ]));
        assert!(document.follow(&[(DocId::from_raw(0), root), (DocId::from_raw(1), import)]));
        assert!(document.profiles().contains(&Profile::EL));
    }

    #[test]
    fn a_component_under_a_new_key_stays() {
        let a = doc("Declaration(Class(:A)) DisjointClasses(:A ObjectComplementOf(:B))");
        let mut language = Language::build(Scope::Closure, vec![(DocId::from_raw(0), a)]);
        // Loaded again: the same components under new keys, in another order.
        let again = doc(
            "DisjointClasses(:A ObjectComplementOf(:B)) Declaration(Class(:A)) SubClassOf(:A :B)",
        );
        assert!(language.follow(&[(DocId::from_raw(0), again)]));
        assert_eq!(language.expressivity().to_string(), "ALC");
    }

    #[test]
    fn targets_read_and_show() {
        for (text, shown) in [
            ("EL", "EL"),
            ("OWL 2 DL", "DL"),
            ("ALC", "ALC"),
            ("SHIQD", "SHIQ(D)"),
        ] {
            let target: Target = text.parse().unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(target.to_string(), shown);
        }
        assert_eq!("ALX".parse::<Target>().map_err(|e| e.at), Err(2));
    }

    #[test]
    fn a_component_breaches_a_target_by_itself() {
        let a = doc("Declaration(Class(:A)) Declaration(ObjectProperty(:p))\n\
             SubClassOf(:A ObjectAllValuesFrom(ObjectInverseOf(:p) :A))\nSubClassOf(:A :A)");
        let alc: Target = "ALC".parse().unwrap_or_else(|e| panic!("{e}"));
        let el: Target = "EL".parse().unwrap_or_else(|e| panic!("{e}"));
        let mut found = Vec::new();
        for (_, comp) in a.store().iter() {
            match breach(alc, comp) {
                Some(Breach::Beyond(beyond)) => found.push(beyond.to_string()),
                Some(Breach::Violations(_)) => panic!("a name gives constructs"),
                None => {}
            }
        }
        // The inverse is beyond ALC; `only` is in it; the rest is nothing.
        assert_eq!(found, vec!["ALI".to_owned()]);
        let el_breaches = a
            .store()
            .iter()
            .filter(|(_, comp)| breach(el, comp).is_some())
            .count();
        assert_eq!(el_breaches, 1);
    }

    #[test]
    fn global_violations_name_no_local_ones() {
        let a = doc(
            "Declaration(Class(:A)) Declaration(ObjectProperty(:p)) TransitiveObjectProperty(:p)\n\
             SubClassOf(:A ObjectMaxCardinality(1 :p))",
        );
        let mut language = Language::build(Scope::Document, vec![(DocId::from_raw(0), a)]);
        let global = language.global_violations(Profile::OWL2DL);
        assert_eq!(global.len(), 1);
        assert!(violation_axiom(&global[0]).is_some());
        assert_eq!(language.components().count(), 5);
    }

    #[test]
    fn other_documents_build_anew() {
        let a = doc("Declaration(Class(:A))");
        let mut language =
            Language::build(Scope::Closure, vec![(DocId::from_raw(0), Arc::clone(&a))]);
        assert!(!language.follow(&[
            (DocId::from_raw(0), Arc::clone(&a)),
            (DocId::from_raw(1), a)
        ]));
    }
}
