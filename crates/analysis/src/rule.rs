//! Rule metadata shared by analysis and diagnostic settings. Every rule is on by default.

/// How severe a problem is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Wrong; `noesis check` fails.
    Error,
    /// Probably wrong.
    Warning,
    /// Worth a look.
    WeakWarning,
    /// For information.
    Info,
}

impl Severity {
    /// The name as in the specification and the settings.
    pub fn name(self) -> &'static str {
        match self {
            Severity::Error => "Error",
            Severity::Warning => "Warning",
            Severity::WeakWarning => "WeakWarning",
            Severity::Info => "Info",
        }
    }

    /// The severity named `name` (as [`Severity::name`] writes it).
    pub fn from_name(name: &str) -> Option<Severity> {
        [
            Severity::Error,
            Severity::Warning,
            Severity::WeakWarning,
            Severity::Info,
        ]
        .into_iter()
        .find(|s| s.name() == name)
    }
}

/// A group of rules, switched on and off as a whole in the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    /// Syntax errors.
    Syntax,
    /// Imports.
    Imports,
    /// Prefixes.
    Prefixes,
    /// Literals.
    Literals,
    /// Entities: declarations, deprecation, punning.
    Entities,
    /// Ontology metadata and annotations.
    Metadata,
    /// XML catalogs.
    Catalog,
    /// Conflicts between files of the project.
    Project,
    /// Rejected transactions.
    Commands,
    /// Modeling pitfalls after the OOPS! catalog.
    Modeling,
    /// OWL 2 DL and the targets of ontologies.
    Language,
}

impl Group {
    /// The key in the settings.
    pub fn key(self) -> &'static str {
        match self {
            Group::Syntax => "syntax",
            Group::Imports => "imports",
            Group::Prefixes => "prefixes",
            Group::Literals => "literals",
            Group::Entities => "entities",
            Group::Metadata => "metadata",
            Group::Catalog => "catalog",
            Group::Project => "project",
            Group::Commands => "commands",
            Group::Modeling => "modeling",
            Group::Language => "language",
        }
    }

    /// The title in the settings.
    pub fn title(self) -> &'static str {
        match self {
            Group::Syntax => "Syntax",
            Group::Imports => "Imports",
            Group::Prefixes => "Prefixes",
            Group::Literals => "Literals",
            Group::Entities => "Entities",
            Group::Metadata => "Metadata",
            Group::Catalog => "Catalogs",
            Group::Project => "Project",
            Group::Commands => "Commands",
            Group::Modeling => "Modeling (OOPS!)",
            Group::Language => "Language",
        }
    }

    /// All groups in the order of the settings page.
    pub const ALL: [Group; 11] = [
        Group::Syntax,
        Group::Imports,
        Group::Prefixes,
        Group::Literals,
        Group::Entities,
        Group::Metadata,
        Group::Catalog,
        Group::Project,
        Group::Commands,
        Group::Modeling,
        Group::Language,
    ];
}

/// A rule of the catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleInfo {
    /// The id, e.g. `import.unused`.
    pub id: &'static str,
    /// The group.
    pub group: Group,
    /// The severity unless the settings change it.
    pub severity: Severity,
    /// A short title for the settings, e.g. „Unused import“.
    pub title: &'static str,
    /// What the rule finds, in one or two sentences.
    pub description: &'static str,
    /// The pitfall of the OOPS! catalog the rule follows, e.g. `P06`.
    pub pitfall: Option<&'static str>,
    /// Why a finding is a problem: what follows from it, after the reasons of the OOPS! catalog;
    /// every rule with a pitfall has one.
    pub why: Option<&'static str>,
}

/// The rule ids.
pub mod ids {
    /// A broken block, or a file that does not load.
    pub const SYNTAX_PARSE_ERROR: &str = "syntax.parse-error";
    /// A statement with the same text as an earlier one: both read as the same triples.
    pub const SYNTAX_DUPLICATE_STATEMENT: &str = "syntax.duplicate-statement";
    /// An import that does not resolve.
    pub const IMPORT_UNRESOLVED: &str = "import.unresolved";
    /// An import none of whose entities the document uses.
    pub const IMPORT_UNUSED: &str = "import.unused";
    /// A prefix no IRI of the document uses.
    pub const PREFIX_UNUSED: &str = "prefix.unused";
    /// Two prefixes with the same namespace.
    pub const PREFIX_DUPLICATE_NAMESPACE: &str = "prefix.duplicate-namespace";
    /// A prefix for the namespace of an import that does not resolve.
    pub const PREFIX_FROM_UNRESOLVED_IMPORT: &str = "prefix.from-unresolved-import";
    /// A literal of a text property without language tag.
    pub const LITERAL_NO_LANGUAGE: &str = "literal.no-language";
    /// An entity used but declared nowhere in the import closure.
    pub const OWL_UNDECLARED_ENTITY: &str = "owl.undeclared-entity";
    /// A deprecated entity in use.
    pub const OWL_DEPRECATED_USAGE: &str = "owl.deprecated-usage";
    /// An IRI declared as entities of several kinds.
    pub const OWL_PUNNING: &str = "owl.punning";
    /// `owl:versionInfo` does not match the version IRI.
    pub const META_VERSION_MISMATCH: &str = "meta.version-mismatch";
    /// The ontology declares no license.
    pub const META_NO_LICENSE: &str = "meta.no-license";
    /// An entity without label.
    pub const ANNOTATION_MISSING_LABEL: &str = "annotation.missing-label";
    /// An entity without comment or definition.
    pub const ANNOTATION_MISSING_COMMENT: &str = "annotation.missing-comment";
    /// A label missing in a content language.
    pub const LABEL_MISSING_LANGUAGE: &str = "label.missing-language";
    /// A catalog entry whose target file does not exist.
    pub const CATALOG_TARGET_MISSING: &str = "catalog.target-missing";
    /// A `rewriteURI` whose target folder does not exist.
    pub const CATALOG_REWRITE_TARGET_MISSING: &str = "catalog.rewrite-target-missing";
    /// An import resolved only from the web.
    pub const CATALOG_NO_LOCAL_COPY: &str = "catalog.no-local-copy";
    /// A catalog entry that is never used.
    pub const CATALOG_SHADOWED: &str = "catalog.shadowed";
    /// Several project files with the same ontology IRI.
    pub const PROJECT_DUPLICATE_ONTOLOGY_IRI: &str = "project.duplicate-ontology-iri";
    /// Several project files with the same version IRI.
    pub const PROJECT_DUPLICATE_VERSION_IRI: &str = "project.duplicate-version-iri";
    /// Two entries of one catalog map the same IRI to different targets.
    pub const PROJECT_CATALOG_DUPLICATE: &str = "project.catalog-duplicate";
    /// One catalog maps the same IRI to the same target twice.
    pub const PROJECT_CATALOG_REPEATED: &str = "project.catalog-repeated";
    /// Two catalogs map the same IRI differently.
    pub const PROJECT_CATALOG_CONFLICT: &str = "project.catalog-conflict";
    /// A catalog target declares another ontology IRI than mapped.
    pub const PROJECT_CATALOG_IRI_MISMATCH: &str = "project.catalog-iri-mismatch";
    /// A cycle of imports.
    pub const PROJECT_IMPORT_CYCLE: &str = "project.import-cycle";
    /// A project file without ontology IRI.
    pub const PROJECT_MISSING_ONTOLOGY_IRI: &str = "project.missing-ontology-iri";
    /// A file that cannot be read.
    pub const PROJECT_UNREADABLE: &str = "project.unreadable";
    /// An axiom beyond a target of its ontology or closure.
    pub const PROJECT_PROFILE_EXCEEDED: &str = "project.profile-exceeded";
    /// A target in the settings for a file the project does not have, or that is no profile or DL name.
    pub const PROJECT_TARGET_UNUSABLE: &str = "project.target-unusable";
    /// A check of the language targets that could not be computed: its findings may be missing.
    pub const PROJECT_LANGUAGE_CHECK_FAILED: &str = "project.language-check-failed";
    /// A settings file that does not read, or a value that does not fit its option: the value does not count.
    pub const SETTINGS_INVALID: &str = "settings.invalid";
    /// A key no option has, or a settings file of a newer version.
    pub const SETTINGS_UNKNOWN: &str = "settings.unknown";
    /// An axiom outside OWL 2 DL.
    pub const OWL_PROFILE_VIOLATION: &str = "owl.profile-violation";
    /// The same annotation in several ontologies of the closure.
    pub const PROJECT_DUPLICATE_ANNOTATION: &str = "project.duplicate-annotation";
    /// A functional annotation with several values.
    pub const PROJECT_FUNCTIONAL_ANNOTATION: &str = "project.functional-annotation";
    /// A transaction that was rejected.
    pub const COMMAND_INVALID: &str = "command.invalid";
    /// A transaction that would change a read-only document.
    pub const COMMAND_READ_ONLY: &str = "command.read-only";
    /// A transaction planned on an older revision that conflicts.
    pub const COMMAND_CONFLICT: &str = "command.conflict";
    /// P02.
    pub const MODELING_SYNONYM_CLASSES: &str = "modeling.synonym-classes";
    /// P03.
    pub const MODELING_IS_RELATIONSHIP: &str = "modeling.is-relationship";
    /// P04.
    pub const MODELING_UNCONNECTED: &str = "modeling.unconnected";
    /// P05.
    pub const MODELING_WRONG_INVERSE: &str = "modeling.wrong-inverse";
    /// P06.
    pub const MODELING_CLASS_CYCLE: &str = "modeling.class-cycle";
    /// P07.
    pub const MODELING_MERGED_CONCEPTS: &str = "modeling.merged-concepts";
    /// P10.
    pub const MODELING_MISSING_DISJOINTNESS: &str = "modeling.missing-disjointness";
    /// P11.
    pub const MODELING_MISSING_DOMAIN_RANGE: &str = "modeling.missing-domain-range";
    /// P12.
    pub const MODELING_EQUIVALENT_PROPERTIES_MISSING: &str =
        "modeling.equivalent-properties-missing";
    /// P13.
    pub const MODELING_MISSING_INVERSE: &str = "modeling.missing-inverse";
    /// P19.
    pub const MODELING_MULTIPLE_DOMAINS: &str = "modeling.multiple-domains";
    /// P20.
    pub const MODELING_MISUSED_ANNOTATION: &str = "modeling.misused-annotation";
    /// P21.
    pub const MODELING_MISCELLANEOUS_CLASS: &str = "modeling.miscellaneous-class";
    /// P22.
    pub const MODELING_NAMING_CONVENTION: &str = "modeling.naming-convention";
    /// P24.
    pub const MODELING_RECURSIVE_DEFINITION: &str = "modeling.recursive-definition";
    /// P25.
    pub const MODELING_SELF_INVERSE: &str = "modeling.self-inverse";
    /// P26.
    pub const MODELING_INVERSE_OF_SYMMETRIC: &str = "modeling.inverse-of-symmetric";
    /// P27.
    pub const MODELING_WRONG_EQUIVALENT_PROPERTIES: &str = "modeling.wrong-equivalent-properties";
    /// P28.
    pub const MODELING_WRONG_SYMMETRIC: &str = "modeling.wrong-symmetric";
    /// P29.
    pub const MODELING_WRONG_TRANSITIVE: &str = "modeling.wrong-transitive";
    /// P30.
    pub const MODELING_EQUIVALENT_CLASSES_MISSING: &str = "modeling.equivalent-classes-missing";
    /// P32.
    pub const MODELING_SAME_LABEL: &str = "modeling.same-label";
    /// P33.
    pub const MODELING_SINGLE_PROPERTY_CHAIN: &str = "modeling.single-property-chain";
    /// P36.
    pub const MODELING_IRI_FILE_EXTENSION: &str = "modeling.iri-file-extension";
    /// P37.
    pub const MODELING_NOT_ON_WEB: &str = "modeling.not-on-web";
    /// P40.
    pub const MODELING_NAMESPACE_HIJACKING: &str = "modeling.namespace-hijacking";
}

use Group as G;
use Severity as S;

const fn rule(
    id: &'static str,
    group: Group,
    severity: Severity,
    title: &'static str,
    description: &'static str,
    pitfall: Option<&'static str>,
) -> RuleInfo {
    RuleInfo {
        id,
        group,
        severity,
        title,
        description,
        pitfall,
        why: None,
    }
}

impl RuleInfo {
    /// The rule with `why`.
    const fn because(mut self, why: &'static str) -> RuleInfo {
        self.why = Some(why);
        self
    }
}

/// Every rule, in the order of the settings page.
pub const RULES: &[RuleInfo] = &[
    rule(
        ids::SYNTAX_PARSE_ERROR,
        G::Syntax,
        S::Error,
        "Syntax error",
        "A block of a source text that does not parse, or a file that does not load.",
        None,
    ),
    rule(
        ids::SYNTAX_DUPLICATE_STATEMENT,
        G::Syntax,
        S::Warning,
        "Duplicate statement",
        "A Turtle statement or RDF/XML node element with the same text and bindings as an earlier one. Both read as \
         the same triples, except that a blank node without a label is a fresh one in each: the second may make \
         another anonymous individual.",
        None,
    ),
    rule(
        ids::IMPORT_UNRESOLVED,
        G::Imports,
        S::Error,
        "Unresolved import",
        "An import that neither a catalog, a project file nor the web resolves.",
        None,
    ),
    rule(
        ids::IMPORT_UNUSED,
        G::Imports,
        S::Warning,
        "Unused import",
        "An import none of whose entities the ontology uses.",
        None,
    ),
    rule(
        ids::PREFIX_UNUSED,
        G::Prefixes,
        S::Warning,
        "Unused prefix",
        "A prefix no IRI of the document starts with.",
        None,
    ),
    rule(
        ids::PREFIX_DUPLICATE_NAMESPACE,
        G::Prefixes,
        S::Warning,
        "Duplicate namespace",
        "Two prefixes of a document with the same namespace.",
        None,
    ),
    rule(
        ids::PREFIX_FROM_UNRESOLVED_IMPORT,
        G::Prefixes,
        S::WeakWarning,
        "Prefix of an unresolved import",
        "A prefix for the namespace of an import that does not resolve.",
        None,
    ),
    rule(
        ids::LITERAL_NO_LANGUAGE,
        G::Literals,
        S::WeakWarning,
        "Text without language",
        "A literal of a text property (label, comment, definition) without language tag.",
        None,
    ),
    rule(
        ids::LABEL_MISSING_LANGUAGE,
        G::Literals,
        S::Info,
        "Label missing in a language",
        "An entity with labels, but none in one of the project's content languages.",
        None,
    ),
    rule(
        ids::OWL_UNDECLARED_ENTITY,
        G::Entities,
        S::Warning,
        "Undeclared entity",
        "An entity used, but declared nowhere in the import closure.",
        Some("P34, P35"),
    )
    .because("Without a declaration, tools cannot tell whether the IRI names a class, a property or an individual, readers and reasoners may take it differently, and a mistyped IRI goes unnoticed."),
    rule(
        ids::OWL_DEPRECATED_USAGE,
        G::Entities,
        S::Warning,
        "Deprecated entity in use",
        "An entity marked owl:deprecated used in an axiom.",
        None,
    ),
    rule(
        ids::OWL_PUNNING,
        G::Entities,
        S::WeakWarning,
        "Punning",
        "One IRI declared as entities of several kinds.",
        None,
    ),
    rule(
        ids::META_VERSION_MISMATCH,
        G::Metadata,
        S::Warning,
        "Version mismatch",
        "owl:versionInfo does not match the version in the version IRI.",
        None,
    ),
    rule(
        ids::META_NO_LICENSE,
        G::Metadata,
        S::WeakWarning,
        "No license",
        "The ontology declares no license.",
        Some("P41"),
    )
    .because("Without a license, others cannot tell whether and how they may reuse the ontology, so it is reused less or against the authors' intent."),
    rule(
        ids::ANNOTATION_MISSING_LABEL,
        G::Metadata,
        S::Info,
        "Missing label",
        "A class or property without label.",
        Some("P08"),
    )
    .because("Without a label, people see only the IRI: the ontology is hard to read, to search and to reuse."),
    rule(
        ids::ANNOTATION_MISSING_COMMENT,
        G::Metadata,
        S::Info,
        "Missing comment",
        "A class or property without comment or definition.",
        Some("P08"),
    )
    .because("Without a definition, readers must guess the meaning from the name, and different people end up using the term differently."),
    rule(
        ids::CATALOG_TARGET_MISSING,
        G::Catalog,
        S::Error,
        "Missing catalog target",
        "A catalog entry whose file does not exist.",
        None,
    ),
    rule(
        ids::CATALOG_REWRITE_TARGET_MISSING,
        G::Catalog,
        S::Warning,
        "Missing rewrite folder",
        "A rewrite rule whose folder does not exist.",
        None,
    ),
    rule(
        ids::CATALOG_NO_LOCAL_COPY,
        G::Catalog,
        S::WeakWarning,
        "No local copy",
        "An import resolved only from the web.",
        None,
    ),
    rule(
        ids::CATALOG_SHADOWED,
        G::Catalog,
        S::WeakWarning,
        "Shadowed catalog entry",
        "A catalog entry an earlier one makes unused.",
        None,
    ),
    rule(
        ids::PROJECT_DUPLICATE_ONTOLOGY_IRI,
        G::Project,
        S::Error,
        "Duplicate ontology IRI",
        "Several project files with the same ontology IRI.",
        None,
    ),
    rule(
        ids::PROJECT_DUPLICATE_VERSION_IRI,
        G::Project,
        S::Warning,
        "Duplicate version IRI",
        "Several project files with the same version IRI.",
        None,
    ),
    rule(
        ids::PROJECT_CATALOG_DUPLICATE,
        G::Project,
        S::Error,
        "Duplicate catalog entry",
        "Two entries of one catalog map the same IRI to different files.",
        None,
    ),
    rule(
        ids::PROJECT_CATALOG_REPEATED,
        G::Project,
        S::Warning,
        "Repeated catalog entry",
        "Two entries of one catalog map the same IRI to the same file; the later one has no effect.",
        None,
    ),
    rule(
        ids::PROJECT_CATALOG_CONFLICT,
        G::Project,
        S::Error,
        "Conflicting catalogs",
        "Two catalogs map the same IRI to different files.",
        None,
    ),
    rule(
        ids::PROJECT_CATALOG_IRI_MISMATCH,
        G::Project,
        S::Error,
        "Catalog target with other IRI",
        "A catalog maps an IRI to a file that declares another ontology IRI.",
        None,
    ),
    rule(
        ids::PROJECT_IMPORT_CYCLE,
        G::Project,
        S::Warning,
        "Import cycle",
        "Ontologies that import each other, or one that imports itself.",
        None,
    ),
    rule(
        ids::PROJECT_MISSING_ONTOLOGY_IRI,
        G::Project,
        S::Warning,
        "No ontology IRI",
        "A project file without owl:Ontology or without ontology IRI.",
        Some("P38, P39"),
    )
    .because("Without an ontology declaration and IRI, other ontologies cannot import it and tools cannot tell which ontology the file holds."),
    rule(
        ids::PROJECT_UNREADABLE,
        G::Project,
        S::Error,
        "Unreadable file",
        "A project file that cannot be read.",
        None,
    ),
    rule(
        ids::PROJECT_PROFILE_EXCEEDED,
        G::Language,
        S::Warning,
        "Beyond the target",
        "An axiom that uses more than the target of its ontology or imports closure allows (a profile or a description logic name).",
        None,
    )
    .because("The target says which reasoners and tools the ontology is meant for; an axiom beyond it may make them slow, incomplete or refuse the ontology."),
    rule(
        ids::OWL_PROFILE_VIOLATION,
        G::Language,
        S::Warning,
        "Outside OWL 2 DL",
        "An axiom, or a use of an IRI, that OWL 2 DL does not allow.",
        None,
    )
    .because("DL reasoners only accept OWL 2 DL; outside it, reasoning is undecidable and most tools treat the ontology as OWL 2 Full."),
    rule(
        ids::PROJECT_TARGET_UNUSABLE,
        G::Language,
        S::WeakWarning,
        "Unusable target",
        "The project settings set a target for a file the project does not have (renamed or deleted outside Noesis), or one that is no profile or description logic name.",
        None,
    ),
    rule(
        ids::PROJECT_LANGUAGE_CHECK_FAILED,
        G::Language,
        S::Error,
        "Language check failed",
        "A check of OWL 2 DL or of a profile target could not be computed because of an internal error; its findings may be missing until the next change.",
        None,
    ),
    rule(
        ids::SETTINGS_INVALID,
        G::Project,
        S::Warning,
        "Invalid setting",
        "A settings file that does not read, or a value that does not fit its option; the value does not count, and the one of the layer before or the default does.",
        None,
    ),
    rule(
        ids::SETTINGS_UNKNOWN,
        G::Project,
        S::WeakWarning,
        "Unknown setting",
        "A key in a settings file that no option has, often a typo, or a settings file written by a newer Noesis.",
        None,
    ),
    rule(
        ids::PROJECT_DUPLICATE_ANNOTATION,
        G::Project,
        S::WeakWarning,
        "Duplicate annotation",
        "The same annotation in several ontologies of the closure.",
        None,
    ),
    rule(
        ids::PROJECT_FUNCTIONAL_ANNOTATION,
        G::Project,
        S::Warning,
        "Several values of a functional annotation",
        "An entity with several labels in one language.",
        None,
    ),
    rule(
        ids::COMMAND_INVALID,
        G::Commands,
        S::Error,
        "Invalid change",
        "A change that was rejected because it is not valid.",
        None,
    ),
    rule(
        ids::COMMAND_READ_ONLY,
        G::Commands,
        S::Error,
        "Read-only document",
        "A change of a document that is read-only.",
        None,
    ),
    rule(
        ids::COMMAND_CONFLICT,
        G::Commands,
        S::Error,
        "Conflicting change",
        "A change planned on an older revision that conflicts with the current one.",
        None,
    ),
    rule(
        ids::MODELING_SYNONYM_CLASSES,
        G::Modeling,
        S::Info,
        "Synonyms as classes",
        "Named classes of one namespace declared equivalent: probably synonyms of one concept.",
        Some("P02"),
    )
    .because("Equivalent classes in one namespace usually repeat one concept under two names; the duplicate confuses users and invites diverging annotations. A synonym is better a second label of one class."),
    rule(
        ids::MODELING_IS_RELATIONSHIP,
        G::Modeling,
        S::Warning,
        "Relationship „is“",
        "An object property named „is“ instead of subclass, type or sameAs.",
        Some("P03"),
    )
    .because("A reasoner treats „is“ as an ordinary relation and draws nothing from it; subclass, type or sameAs carry the meaning that was intended."),
    rule(
        ids::MODELING_UNCONNECTED,
        G::Modeling,
        S::Info,
        "Unconnected element",
        "A class or property that no axiom relates to anything.",
        Some("P04"),
    )
    .because("An element nothing relates to adds nothing a reasoner can use and is easily overlooked; often it was left over or forgotten."),
    rule(
        ids::MODELING_WRONG_INVERSE,
        G::Modeling,
        S::Warning,
        "Wrong inverse",
        "Inverse properties whose domain and range do not match.",
        Some("P05"),
    )
    .because("Inverse properties swap domain and range; when they do not match, the reasoner puts individuals into the wrong classes."),
    rule(
        ids::MODELING_CLASS_CYCLE,
        G::Modeling,
        S::Warning,
        "Cycle in the class hierarchy",
        "Classes that are subclasses of each other.",
        Some("P06"),
    )
    .because("Classes that are subclasses of each other are equivalent, which is rarely meant; the hierarchy no longer says which is more general."),
    rule(
        ids::MODELING_MERGED_CONCEPTS,
        G::Modeling,
        S::Info,
        "Merged concepts",
        "A class whose name joins concepts with „And“ or „Or“.",
        Some("P07"),
    )
    .because("A class for „A and B“ or „A or B“ mixes two concepts; two classes, combined by intersection or union where needed, can each be reused."),
    rule(
        ids::MODELING_MISSING_DISJOINTNESS,
        G::Modeling,
        S::WeakWarning,
        "Missing disjointness",
        "An ontology with classes, but no disjointness axiom.",
        Some("P10"),
    )
    .because("Without disjointness the reasoner cannot notice an individual or class placed in categories that exclude each other, so many modeling errors stay hidden."),
    rule(
        ids::MODELING_MISSING_DOMAIN_RANGE,
        G::Modeling,
        S::WeakWarning,
        "Missing domain or range",
        "An object or data property without domain or range.",
        Some("P11"),
    )
    .because("Without domain and range the property says nothing about what it connects: a reasoner infers nothing from its use, and users may apply it to anything."),
    rule(
        ids::MODELING_EQUIVALENT_PROPERTIES_MISSING,
        G::Modeling,
        S::WeakWarning,
        "Equivalent properties not declared",
        "Properties with the same name or label in different namespaces, not declared equivalent.",
        Some("P12"),
    )
    .because("Two properties meant alike but not declared equivalent split the data: a query over one misses what was said with the other."),
    rule(
        ids::MODELING_MISSING_INVERSE,
        G::Modeling,
        S::Info,
        "Missing inverse",
        "An object property without inverse that is not symmetric.",
        Some("P13"),
    )
    .because("Without an inverse the relation is named in one direction only; queries and readers going the other way have to spell it out themselves."),
    rule(
        ids::MODELING_MULTIPLE_DOMAINS,
        G::Modeling,
        S::Warning,
        "Several domains or ranges",
        "A property with more than one domain or range axiom: they mean the intersection.",
        Some("P19"),
    )
    .because("Several domain or range axioms mean their intersection, not their union: subject or object must belong to all the classes, which usually was not intended."),
    rule(
        ids::MODELING_MISUSED_ANNOTATION,
        G::Modeling,
        S::Info,
        "Misused annotation",
        "A label longer than the comment, equal to it, or empty.",
        Some("P20"),
    )
    .because("Label and comment have different jobs, a short name and an explanation; swapped, equal or empty texts leave readers without an explanation."),
    rule(
        ids::MODELING_MISCELLANEOUS_CLASS,
        G::Modeling,
        S::Info,
        "Miscellaneous class",
        "A class for everything its siblings do not cover („Other…“, „Misc…“).",
        Some("P21"),
    )
    .because("A catch-all class has no meaning of its own: it collects what does not fit elsewhere and changes meaning whenever its siblings change."),
    rule(
        ids::MODELING_NAMING_CONVENTION,
        G::Modeling,
        S::Info,
        "Mixed naming conventions",
        "Entities of one ontology named after different conventions.",
        Some("P22"),
    )
    .because("Mixed conventions make names hard to guess and to read, and lead to near-duplicate entities."),
    rule(
        ids::MODELING_RECURSIVE_DEFINITION,
        G::Modeling,
        S::WeakWarning,
        "Recursive definition",
        "A class used in its own definition.",
        Some("P24"),
    )
    .because("A class defined through itself gives the reasoner nothing to go on: the definition says less than it seems to."),
    rule(
        ids::MODELING_SELF_INVERSE,
        G::Modeling,
        S::WeakWarning,
        "Inverse to itself",
        "A property defined as inverse of itself: it is symmetric.",
        Some("P25"),
    )
    .because("A property inverse to itself is symmetric; saying so directly is clearer and avoids misreading it as an oversight."),
    rule(
        ids::MODELING_INVERSE_OF_SYMMETRIC,
        G::Modeling,
        S::WeakWarning,
        "Inverse of a symmetric property",
        "A symmetric property with an inverse.",
        Some("P26"),
    )
    .because("A symmetric property is its own inverse, so a declared inverse becomes equivalent to it, which is rarely meant."),
    rule(
        ids::MODELING_WRONG_EQUIVALENT_PROPERTIES,
        G::Modeling,
        S::Warning,
        "Wrong equivalent properties",
        "Equivalent properties with different domains or ranges.",
        Some("P27"),
    )
    .because("Equivalent properties share their domains and ranges; when these differ, the reasoner puts individuals into the classes of both."),
    rule(
        ids::MODELING_WRONG_SYMMETRIC,
        G::Modeling,
        S::Warning,
        "Wrong symmetric property",
        "A symmetric property whose domain and range differ.",
        Some("P28"),
    )
    .because("Each statement of a symmetric property also holds the other way round, so subject and object must fit both domain and range; otherwise the reasoner puts them into both classes."),
    rule(
        ids::MODELING_WRONG_TRANSITIVE,
        G::Modeling,
        S::Warning,
        "Wrong transitive property",
        "A transitive property whose domain and range differ.",
        Some("P29"),
    )
    .because("A transitive property links a subject to objects further along the chain; with differing domain and range the reasoner infers wrong class memberships."),
    rule(
        ids::MODELING_EQUIVALENT_CLASSES_MISSING,
        G::Modeling,
        S::WeakWarning,
        "Equivalent classes not declared",
        "Classes with the same label in different namespaces, not declared equivalent.",
        Some("P30"),
    )
    .because("Classes meant alike in different namespaces but not declared equivalent split the data: a query over one misses the individuals of the other."),
    rule(
        ids::MODELING_SAME_LABEL,
        G::Modeling,
        S::Info,
        "Same label",
        "Several classes with the same label in one language, not declared equivalent.",
        Some("P32"),
    )
    .because("Classes with the same label cannot be told apart by people: in lists, search results and documentation they look the same."),
    rule(
        ids::MODELING_SINGLE_PROPERTY_CHAIN,
        G::Modeling,
        S::Info,
        "Chain of one property",
        "A property chain with just one property.",
        Some("P33"),
    )
    .because("A chain of one property only says that it is a subproperty of the other; a SubPropertyOf axiom says that plainly."),
    rule(
        ids::MODELING_IRI_FILE_EXTENSION,
        G::Modeling,
        S::Info,
        "File extension in the ontology IRI",
        "An ontology IRI that ends with a file extension like .owl.",
        Some("P36"),
    )
    .because("The IRI names the ontology, not a file in one format; with an extension it breaks when format or place changes, and the server cannot offer other formats."),
    rule(
        ids::MODELING_NOT_ON_WEB,
        G::Modeling,
        S::Warning,
        "Ontology not on the web",
        "The ontology IRI returns neither the ontology nor its documentation.",
        Some("P37"),
    )
    .because("Others cannot look the ontology up at its IRI: tools resolving imports and readers following links find nothing."),
    rule(
        ids::MODELING_NAMESPACE_HIJACKING,
        G::Modeling,
        S::Warning,
        "Namespace hijacking",
        "A term in the namespace of another ontology that this ontology does not define.",
        Some("P40"),
    )
    .because("A term in another ontology's namespace looks like part of that ontology, though it does not define it; others may rely on a meaning it never had."),
];

/// The rule `id`.
pub fn rule_info(id: &str) -> Option<&'static RuleInfo> {
    RULES.iter().find(|r| r.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_ids_are_unique_and_known() {
        let mut seen = std::collections::HashSet::new();
        for rule in RULES {
            assert!(seen.insert(rule.id), "{} twice", rule.id);
            assert!(rule.id.starts_with(&format!(
                "{}.",
                rule.id.split('.').next().unwrap_or_default()
            )));
        }
        assert_eq!(
            rule_info(ids::IMPORT_UNUSED).map(|r| r.severity),
            Some(Severity::Warning)
        );
        assert_eq!(
            Severity::from_name("WeakWarning"),
            Some(Severity::WeakWarning)
        );
    }
}
