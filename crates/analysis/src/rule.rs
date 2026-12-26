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

/// A rule of the catalog. Its title, description and reason are words of the API, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleInfo {
    /// The id, e.g. `import.unused`.
    pub id: &'static str,
    /// The group.
    pub group: Group,
    /// The severity unless the settings change it.
    pub severity: Severity,
    /// The pitfall of the OOPS! catalog the rule follows, e.g. `P06`.
    pub pitfall: Option<&'static str>,
    /// Whether its words say why a finding is a problem, after the reasons of the OOPS! catalog; so does every rule
    /// with a pitfall.
    pub reason: bool,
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

const fn rule(id: &'static str, group: Group, severity: Severity) -> RuleInfo {
    RuleInfo {
        id,
        group,
        severity,
        pitfall: None,
        reason: false,
    }
}

impl RuleInfo {
    /// The rule after `pitfall` of the OOPS! catalog.
    const fn pitfall(mut self, pitfall: &'static str) -> RuleInfo {
        self.pitfall = Some(pitfall);
        self
    }

    /// The rule whose words say why.
    const fn with_reason(mut self) -> RuleInfo {
        self.reason = true;
        self
    }
}

/// Every rule, in the order of the settings page.
pub const RULES: &[RuleInfo] = &[
    rule(ids::SYNTAX_PARSE_ERROR, G::Syntax, S::Error),
    rule(ids::SYNTAX_DUPLICATE_STATEMENT, G::Syntax, S::Warning),
    rule(ids::IMPORT_UNRESOLVED, G::Imports, S::Error),
    rule(ids::IMPORT_UNUSED, G::Imports, S::Warning),
    rule(ids::PREFIX_UNUSED, G::Prefixes, S::Warning),
    rule(ids::PREFIX_DUPLICATE_NAMESPACE, G::Prefixes, S::Warning),
    rule(
        ids::PREFIX_FROM_UNRESOLVED_IMPORT,
        G::Prefixes,
        S::WeakWarning,
    ),
    rule(ids::LITERAL_NO_LANGUAGE, G::Literals, S::WeakWarning),
    rule(ids::LABEL_MISSING_LANGUAGE, G::Literals, S::Info),
    rule(ids::OWL_UNDECLARED_ENTITY, G::Entities, S::Warning)
        .pitfall("P34, P35")
        .with_reason(),
    rule(ids::OWL_DEPRECATED_USAGE, G::Entities, S::Warning),
    rule(ids::OWL_PUNNING, G::Entities, S::WeakWarning),
    rule(ids::META_VERSION_MISMATCH, G::Metadata, S::Warning),
    rule(ids::META_NO_LICENSE, G::Metadata, S::WeakWarning)
        .pitfall("P41")
        .with_reason(),
    rule(ids::ANNOTATION_MISSING_LABEL, G::Metadata, S::Info)
        .pitfall("P08")
        .with_reason(),
    rule(ids::ANNOTATION_MISSING_COMMENT, G::Metadata, S::Info)
        .pitfall("P08")
        .with_reason(),
    rule(ids::CATALOG_TARGET_MISSING, G::Catalog, S::Error),
    rule(ids::CATALOG_REWRITE_TARGET_MISSING, G::Catalog, S::Warning),
    rule(ids::CATALOG_NO_LOCAL_COPY, G::Catalog, S::WeakWarning),
    rule(ids::CATALOG_SHADOWED, G::Catalog, S::WeakWarning),
    rule(ids::PROJECT_DUPLICATE_ONTOLOGY_IRI, G::Project, S::Error),
    rule(ids::PROJECT_DUPLICATE_VERSION_IRI, G::Project, S::Warning),
    rule(ids::PROJECT_CATALOG_DUPLICATE, G::Project, S::Error),
    rule(ids::PROJECT_CATALOG_REPEATED, G::Project, S::Warning),
    rule(ids::PROJECT_CATALOG_CONFLICT, G::Project, S::Error),
    rule(ids::PROJECT_CATALOG_IRI_MISMATCH, G::Project, S::Error),
    rule(ids::PROJECT_IMPORT_CYCLE, G::Project, S::Warning),
    rule(ids::PROJECT_MISSING_ONTOLOGY_IRI, G::Project, S::Warning)
        .pitfall("P38, P39")
        .with_reason(),
    rule(ids::PROJECT_UNREADABLE, G::Project, S::Error),
    rule(ids::PROJECT_PROFILE_EXCEEDED, G::Language, S::Warning).with_reason(),
    rule(ids::OWL_PROFILE_VIOLATION, G::Language, S::Warning).with_reason(),
    rule(ids::PROJECT_TARGET_UNUSABLE, G::Language, S::WeakWarning),
    rule(ids::PROJECT_LANGUAGE_CHECK_FAILED, G::Language, S::Error),
    rule(ids::SETTINGS_INVALID, G::Project, S::Warning),
    rule(ids::SETTINGS_UNKNOWN, G::Project, S::WeakWarning),
    rule(
        ids::PROJECT_DUPLICATE_ANNOTATION,
        G::Project,
        S::WeakWarning,
    ),
    rule(ids::PROJECT_FUNCTIONAL_ANNOTATION, G::Project, S::Warning),
    rule(ids::COMMAND_INVALID, G::Commands, S::Error),
    rule(ids::COMMAND_READ_ONLY, G::Commands, S::Error),
    rule(ids::COMMAND_CONFLICT, G::Commands, S::Error),
    rule(ids::MODELING_SYNONYM_CLASSES, G::Modeling, S::Info)
        .pitfall("P02")
        .with_reason(),
    rule(ids::MODELING_IS_RELATIONSHIP, G::Modeling, S::Warning)
        .pitfall("P03")
        .with_reason(),
    rule(ids::MODELING_UNCONNECTED, G::Modeling, S::Info)
        .pitfall("P04")
        .with_reason(),
    rule(ids::MODELING_WRONG_INVERSE, G::Modeling, S::Warning)
        .pitfall("P05")
        .with_reason(),
    rule(ids::MODELING_CLASS_CYCLE, G::Modeling, S::Warning)
        .pitfall("P06")
        .with_reason(),
    rule(ids::MODELING_MERGED_CONCEPTS, G::Modeling, S::Info)
        .pitfall("P07")
        .with_reason(),
    rule(
        ids::MODELING_MISSING_DISJOINTNESS,
        G::Modeling,
        S::WeakWarning,
    )
    .pitfall("P10")
    .with_reason(),
    rule(
        ids::MODELING_MISSING_DOMAIN_RANGE,
        G::Modeling,
        S::WeakWarning,
    )
    .pitfall("P11")
    .with_reason(),
    rule(
        ids::MODELING_EQUIVALENT_PROPERTIES_MISSING,
        G::Modeling,
        S::WeakWarning,
    )
    .pitfall("P12")
    .with_reason(),
    rule(ids::MODELING_MISSING_INVERSE, G::Modeling, S::Info)
        .pitfall("P13")
        .with_reason(),
    rule(ids::MODELING_MULTIPLE_DOMAINS, G::Modeling, S::Warning)
        .pitfall("P19")
        .with_reason(),
    rule(ids::MODELING_MISUSED_ANNOTATION, G::Modeling, S::Info)
        .pitfall("P20")
        .with_reason(),
    rule(ids::MODELING_MISCELLANEOUS_CLASS, G::Modeling, S::Info)
        .pitfall("P21")
        .with_reason(),
    rule(ids::MODELING_NAMING_CONVENTION, G::Modeling, S::Info)
        .pitfall("P22")
        .with_reason(),
    rule(
        ids::MODELING_RECURSIVE_DEFINITION,
        G::Modeling,
        S::WeakWarning,
    )
    .pitfall("P24")
    .with_reason(),
    rule(ids::MODELING_SELF_INVERSE, G::Modeling, S::WeakWarning)
        .pitfall("P25")
        .with_reason(),
    rule(
        ids::MODELING_INVERSE_OF_SYMMETRIC,
        G::Modeling,
        S::WeakWarning,
    )
    .pitfall("P26")
    .with_reason(),
    rule(
        ids::MODELING_WRONG_EQUIVALENT_PROPERTIES,
        G::Modeling,
        S::Warning,
    )
    .pitfall("P27")
    .with_reason(),
    rule(ids::MODELING_WRONG_SYMMETRIC, G::Modeling, S::Warning)
        .pitfall("P28")
        .with_reason(),
    rule(ids::MODELING_WRONG_TRANSITIVE, G::Modeling, S::Warning)
        .pitfall("P29")
        .with_reason(),
    rule(
        ids::MODELING_EQUIVALENT_CLASSES_MISSING,
        G::Modeling,
        S::WeakWarning,
    )
    .pitfall("P30")
    .with_reason(),
    rule(ids::MODELING_SAME_LABEL, G::Modeling, S::Info)
        .pitfall("P32")
        .with_reason(),
    rule(ids::MODELING_SINGLE_PROPERTY_CHAIN, G::Modeling, S::Info)
        .pitfall("P33")
        .with_reason(),
    rule(ids::MODELING_IRI_FILE_EXTENSION, G::Modeling, S::Info)
        .pitfall("P36")
        .with_reason(),
    rule(ids::MODELING_NOT_ON_WEB, G::Modeling, S::Warning)
        .pitfall("P37")
        .with_reason(),
    rule(ids::MODELING_NAMESPACE_HIJACKING, G::Modeling, S::Warning)
        .pitfall("P40")
        .with_reason(),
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
