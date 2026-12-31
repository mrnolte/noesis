//! Examples of what each rule finds, and of the same corrected: parts of files as their author would write them. The
//! words are those of files and so the same in every language of the app.

use crate::rule::ids;

/// An example of a rule, in Turtle or in the format of the file the rule is about. Several files are apart by an empty
/// line, each with its name on top.
///
/// A part of a Turtle file leaves out the usual prefixes and what else the rule is not about, such as the header of the
/// ontology or labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Example {
    /// What the rule finds.
    pub found: &'static str,
    /// The least change after which the rule finds nothing; `None` where nothing in the file would change.
    pub corrected: Option<&'static str>,
    /// Whether `found` is wrong: it does not work, or says what is hardly meant. Else it works and could be better.
    pub wrong: bool,
}

/// `found` is wrong, and `corrected` right.
const fn wrong(found: &'static str, corrected: &'static str) -> Example {
    Example {
        found,
        corrected: Some(corrected),
        wrong: true,
    }
}

/// `found` works, and `corrected` is better.
const fn advice(found: &'static str, corrected: &'static str) -> Example {
    Example {
        found,
        corrected: Some(corrected),
        wrong: false,
    }
}

/// The example of `rule`; `None` for what no text shows: a rejected change, a check that failed, a file the system does
/// not let read.
pub fn example(rule: &str) -> Option<Example> {
    Some(match rule {
        ids::SYNTAX_PARSE_ERROR => wrong(
            ":Mill a owl:Class ;
    rdfs:label .",
            r#":Mill a owl:Class ;
    rdfs:label "mill"@en ."#,
        ),
        ids::SYNTAX_DUPLICATE_STATEMENT => advice(
            ":Mill rdfs:subClassOf :Machine .
:Mill rdfs:subClassOf :Machine .",
            ":Mill rdfs:subClassOf :Machine .",
        ),
        ids::IMPORT_UNRESOLVED => wrong(
            "# The IRI of units.ttl is https://example.org/units.
<https://example.org/factory> a owl:Ontology ;
    owl:imports <https://example.org/unit> .",
            "# The IRI of units.ttl is https://example.org/units.
<https://example.org/factory> a owl:Ontology ;
    owl:imports <https://example.org/units> .",
        ),
        ids::IMPORT_UNUSED => advice(
            "# Nothing below uses a term of PROV-O.
<https://example.org/factory> a owl:Ontology ;
    owl:imports <http://www.w3.org/ns/prov-o> .
:Machine a owl:Class .",
            "<https://example.org/factory> a owl:Ontology .
:Machine a owl:Class .",
        ),
        ids::PREFIX_UNUSED => advice(
            "# No IRI below starts with prov:.
@prefix : <https://example.org/factory#> .
@prefix prov: <http://www.w3.org/ns/prov#> .
:Machine a owl:Class .",
            "@prefix : <https://example.org/factory#> .
:Machine a owl:Class .",
        ),
        ids::PREFIX_DUPLICATE_NAMESPACE => advice(
            "@prefix schema: <https://schema.org/> .
@prefix sdo: <https://schema.org/> .",
            "@prefix schema: <https://schema.org/> .",
        ),
        ids::PREFIX_FROM_UNRESOLVED_IMPORT => wrong(
            "# The IRI of quality.ttl is https://example.org/quality.
@prefix qa: <https://example.org/qa#> .
<https://example.org/factory> a owl:Ontology ;
    owl:imports <https://example.org/qa> .",
            "# The IRI of quality.ttl is https://example.org/quality.
@prefix qa: <https://example.org/quality#> .
<https://example.org/factory> a owl:Ontology ;
    owl:imports <https://example.org/quality> .",
        ),
        ids::LITERAL_NO_LANGUAGE => advice(
            r#":Machine a owl:Class ;
    rdfs:label "machine" ."#,
            r#":Machine a owl:Class ;
    rdfs:label "machine"@en ."#,
        ),
        ids::LABEL_MISSING_LANGUAGE => advice(
            r#"# The project has the languages en and de.
:Machine a owl:Class ;
    rdfs:label "machine"@en ."#,
            r#"# The project has the languages en and de.
:Machine a owl:Class ;
    rdfs:label "machine"@en , "Maschine"@de ."#,
        ),
        ids::OWL_UNDECLARED_ENTITY => wrong(
            "# There is no :Machin.
:Machine a owl:Class .
:Mill a owl:Class ;
    rdfs:subClassOf :Machin .",
            ":Machine a owl:Class .
:Mill a owl:Class ;
    rdfs:subClassOf :Machine .",
        ),
        ids::OWL_DEPRECATED_USAGE => advice(
            "# :TurningMachine replaces :Lathe.
:Lathe a owl:Class ;
    owl:deprecated true .
:TurningMachine a owl:Class .
:CncLathe a owl:Class ;
    rdfs:subClassOf :Lathe .",
            "# :TurningMachine replaces :Lathe.
:Lathe a owl:Class ;
    owl:deprecated true .
:TurningMachine a owl:Class .
:CncLathe a owl:Class ;
    rdfs:subClassOf :TurningMachine .",
        ),
        ids::OWL_PUNNING => advice(
            ":Mill a owl:Class .
:Mill a owl:NamedIndividual .",
            ":Mill a owl:Class .
:mill1 a owl:NamedIndividual , :Mill .",
        ),
        ids::META_VERSION_MISMATCH => wrong(
            r#"<https://example.org/factory> a owl:Ontology ;
    owl:versionIRI <https://example.org/factory/2.0.0> ;
    owl:versionInfo "1.9.0" ."#,
            r#"<https://example.org/factory> a owl:Ontology ;
    owl:versionIRI <https://example.org/factory/2.0.0> ;
    owl:versionInfo "2.0.0" ."#,
        ),
        ids::META_NO_LICENSE => advice(
            r#"<https://example.org/factory> a owl:Ontology ;
    rdfs:label "Factory"@en ."#,
            r#"<https://example.org/factory> a owl:Ontology ;
    rdfs:label "Factory"@en ;
    dcterms:license <https://creativecommons.org/licenses/by/4.0/> .
dcterms:license a owl:AnnotationProperty ."#,
        ),
        ids::ANNOTATION_MISSING_LABEL => advice(
            r#":Machine a owl:Class ;
    rdfs:comment "A device that works on parts."@en ."#,
            r#":Machine a owl:Class ;
    rdfs:label "machine"@en ;
    rdfs:comment "A device that works on parts."@en ."#,
        ),
        ids::ANNOTATION_MISSING_COMMENT => advice(
            r#":Machine a owl:Class ;
    rdfs:label "machine"@en ."#,
            r#":Machine a owl:Class ;
    rdfs:label "machine"@en ;
    rdfs:comment "A device that works on parts."@en ."#,
        ),
        ids::CATALOG_TARGET_MISSING => wrong(
            r#"<!-- The file is vendor/units.ttl. -->
<uri name="https://example.org/units"
    uri="imports/units.ttl"/>"#,
            r#"<!-- The file is vendor/units.ttl. -->
<uri name="https://example.org/units"
    uri="vendor/units.ttl"/>"#,
        ),
        ids::CATALOG_REWRITE_TARGET_MISSING => wrong(
            r#"<!-- The folder is vendor/obo. -->
<rewriteURI uriStartString="http://purl.obolibrary.org/obo/"
    rewritePrefix="imports/obo/"/>"#,
            r#"<!-- The folder is vendor/obo. -->
<rewriteURI uriStartString="http://purl.obolibrary.org/obo/"
    rewritePrefix="vendor/obo/"/>"#,
        ),
        ids::CATALOG_NO_LOCAL_COPY => advice(
            "# machines.ttl; no catalog has the import
<https://example.org/factory> a owl:Ontology ;
    owl:imports <http://www.w3.org/2006/time> .",
            r#"# machines.ttl
<https://example.org/factory> a owl:Ontology ;
    owl:imports <http://www.w3.org/2006/time> .

<!-- catalog-v001.xml -->
<uri name="http://www.w3.org/2006/time" uri="imports/time.ttl"/>"#,
        ),
        ids::CATALOG_SHADOWED => advice(
            r#"<!-- catalog-v001.xml -->
<uri name="https://example.org/units" uri="imports/units.ttl"/>
<nextCatalog catalog="imports/catalog-v001.xml"/>

<!-- imports/catalog-v001.xml; the entry above comes first -->
<uri name="https://example.org/units" uri="units.ttl"/>"#,
            r#"<!-- catalog-v001.xml -->
<nextCatalog catalog="imports/catalog-v001.xml"/>

<!-- imports/catalog-v001.xml -->
<uri name="https://example.org/units" uri="units.ttl"/>"#,
        ),
        ids::PROJECT_DUPLICATE_ONTOLOGY_IRI => wrong(
            "# machines.ttl
<https://example.org/factory> a owl:Ontology .

# machines-old.ttl
<https://example.org/factory> a owl:Ontology .",
            "# machines.ttl
<https://example.org/factory> a owl:Ontology .

# machines-old.ttl
<https://example.org/factory-old> a owl:Ontology .",
        ),
        ids::PROJECT_DUPLICATE_VERSION_IRI => wrong(
            "# machines.ttl
<https://example.org/machines> a owl:Ontology ;
    owl:versionIRI <https://example.org/1.0.0> .

# tools.ttl
<https://example.org/tools> a owl:Ontology ;
    owl:versionIRI <https://example.org/1.0.0> .",
            "# machines.ttl
<https://example.org/machines> a owl:Ontology ;
    owl:versionIRI <https://example.org/machines/1.0.0> .

# tools.ttl
<https://example.org/tools> a owl:Ontology ;
    owl:versionIRI <https://example.org/tools/1.0.0> .",
        ),
        ids::PROJECT_CATALOG_DUPLICATE => wrong(
            r#"<uri name="https://example.org/units" uri="units.ttl"/>
<uri name="https://example.org/units" uri="units-old.ttl"/>"#,
            r#"<uri name="https://example.org/units" uri="units.ttl"/>"#,
        ),
        ids::PROJECT_CATALOG_REPEATED => advice(
            r#"<uri name="https://example.org/units" uri="units.ttl"/>
<uri name="https://example.org/units" uri="units.ttl"/>"#,
            r#"<uri name="https://example.org/units" uri="units.ttl"/>"#,
        ),
        ids::PROJECT_CATALOG_CONFLICT => wrong(
            r#"<!-- catalog-v001.xml -->
<uri name="https://example.org/units" uri="units.ttl"/>

<!-- old/catalog-v001.xml -->
<uri name="https://example.org/units" uri="units.ttl"/>"#,
            r#"<!-- catalog-v001.xml, the only one with this IRI -->
<uri name="https://example.org/units" uri="units.ttl"/>"#,
        ),
        ids::PROJECT_CATALOG_IRI_MISMATCH => wrong(
            r#"<!-- The IRI of units.ttl is https://example.org/measures. -->
<uri name="https://example.org/units" uri="units.ttl"/>"#,
            r#"<!-- The IRI of units.ttl is https://example.org/measures. -->
<uri name="https://example.org/measures" uri="units.ttl"/>"#,
        ),
        ids::PROJECT_IMPORT_CYCLE => advice(
            "# machines.ttl
<https://example.org/machines> a owl:Ontology ;
    owl:imports <https://example.org/tools> .

# tools.ttl
<https://example.org/tools> a owl:Ontology ;
    owl:imports <https://example.org/machines> .",
            "# machines.ttl
<https://example.org/machines> a owl:Ontology ;
    owl:imports <https://example.org/tools> .

# tools.ttl
<https://example.org/tools> a owl:Ontology .",
        ),
        ids::PROJECT_MISSING_ONTOLOGY_IRI => advice(
            "# The ontology has no IRI.
[] a owl:Ontology .
:Machine a owl:Class .",
            "<https://example.org/factory> a owl:Ontology .
:Machine a owl:Class .",
        ),
        ids::PROJECT_PROFILE_EXCEEDED => wrong(
            "# The target is OWL 2 EL, which has no union.
[ a owl:Class ; owl:unionOf ( :Mill :Lathe ) ]
    rdfs:subClassOf :Machine .",
            "# The target is OWL 2 EL.
:Mill rdfs:subClassOf :Machine .
:Lathe rdfs:subClassOf :Machine .",
        ),
        ids::OWL_PROFILE_VIOLATION => wrong(
            r#"# OWL 2 DL allows no cardinality of a transitive property.
:hasPart a owl:ObjectProperty , owl:TransitiveProperty .
:Machine a owl:Class ;
    rdfs:subClassOf [ a owl:Restriction ;
        owl:onProperty :hasPart ;
        owl:minCardinality "2"^^xsd:nonNegativeInteger ] ."#,
            r#"# :hasDirectPart is not transitive.
:hasPart a owl:ObjectProperty , owl:TransitiveProperty .
:hasDirectPart a owl:ObjectProperty ;
    rdfs:subPropertyOf :hasPart .
:Machine a owl:Class ;
    rdfs:subClassOf [ a owl:Restriction ;
        owl:onProperty :hasDirectPart ;
        owl:minCardinality "2"^^xsd:nonNegativeInteger ] ."#,
        ),
        ids::PROJECT_TARGET_UNUSABLE => wrong(
            r#"# There is no profile and no description logic XY.
[[language.target]]
file = "machines.ttl"
ontology = "XY""#,
            r#"# The profile OWL 2 EL.
[[language.target]]
file = "machines.ttl"
ontology = "EL""#,
        ),
        ids::SETTINGS_INVALID => wrong(
            r#"[diagnostics.rules]
"prefix.unused" = "Fatal""#,
            r#"[diagnostics.rules]
"prefix.unused" = "Error""#,
        ),
        ids::SETTINGS_UNKNOWN => wrong(
            "[diagnostics]
user_rule = false",
            "[diagnostics]
user_rules = false",
        ),
        ids::PROJECT_DUPLICATE_ANNOTATION => advice(
            r#"# machines.ttl, which imports base.ttl
:Mill rdfs:subClassOf :Machine .
:Machine rdfs:label "machine"@en .

# base.ttl
:Machine rdfs:label "machine"@en ."#,
            r#"# machines.ttl, which imports base.ttl
:Mill rdfs:subClassOf :Machine .

# base.ttl
:Machine rdfs:label "machine"@en ."#,
        ),
        ids::PROJECT_FUNCTIONAL_ANNOTATION => advice(
            r#":Mill a owl:Class ;
    rdfs:label "mill"@en , "milling machine"@en ."#,
            r#":Mill a owl:Class ;
    rdfs:label "mill"@en ;
    skos:altLabel "milling machine"@en .
skos:altLabel a owl:AnnotationProperty ."#,
        ),
        ids::MODELING_SYNONYM_CLASSES => advice(
            ":Car a owl:Class .
:Automobile a owl:Class ;
    owl:equivalentClass :Car .",
            r#":Car a owl:Class ;
    rdfs:label "car"@en ;
    skos:altLabel "automobile"@en .
skos:altLabel a owl:AnnotationProperty ."#,
        ),
        ids::MODELING_IS_RELATIONSHIP => wrong(
            ":is a owl:ObjectProperty .
:machine a owl:NamedIndividual .
:mill1 a owl:NamedIndividual ;
    :is :machine .",
            ":Machine a owl:Class .
:mill1 a owl:NamedIndividual , :Machine .",
        ),
        ids::MODELING_UNCONNECTED => advice(
            r#"# No axiom uses it.
:Machine a owl:Class ;
    rdfs:label "machine"@en ."#,
            r#":Machine a owl:Class ;
    rdfs:label "machine"@en ;
    rdfs:subClassOf :Device ."#,
        ),
        ids::MODELING_WRONG_INVERSE => wrong(
            ":Machine a owl:Class .
:Tool a owl:Class .
:uses a owl:ObjectProperty ;
    rdfs:domain :Machine ; rdfs:range :Tool .
:usedBy a owl:ObjectProperty ;
    owl:inverseOf :uses ;
    rdfs:domain :Tool ; rdfs:range :Tool .",
            ":Machine a owl:Class .
:Tool a owl:Class .
:uses a owl:ObjectProperty ;
    rdfs:domain :Machine ; rdfs:range :Tool .
:usedBy a owl:ObjectProperty ;
    owl:inverseOf :uses ;
    rdfs:domain :Tool ; rdfs:range :Machine .",
        ),
        ids::MODELING_CLASS_CYCLE => wrong(
            ":Machine a owl:Class ;
    rdfs:subClassOf :Device .
:Device a owl:Class ;
    rdfs:subClassOf :Machine .",
            ":Machine a owl:Class ;
    rdfs:subClassOf :Device .
:Device a owl:Class .",
        ),
        ids::MODELING_MERGED_CONCEPTS => advice(
            ":ProductAndProcess a owl:Class .",
            ":Product a owl:Class .
:Process a owl:Class .",
        ),
        ids::MODELING_MISSING_DISJOINTNESS => advice(
            "# Nothing says that no machine is a person.
:Machine a owl:Class .
:Person a owl:Class .",
            ":Machine a owl:Class ;
    owl:disjointWith :Person .
:Person a owl:Class .",
        ),
        ids::MODELING_MISSING_DOMAIN_RANGE => advice(
            r#":uses a owl:ObjectProperty ;
    rdfs:label "uses"@en ."#,
            r#":uses a owl:ObjectProperty ;
    rdfs:label "uses"@en ;
    rdfs:domain :Machine ;
    rdfs:range :Tool ."#,
        ),
        ids::MODELING_EQUIVALENT_PROPERTIES_MISSING => advice(
            "@prefix other: <https://example.com/other#> .
:hasPart a owl:ObjectProperty .
other:hasPart a owl:ObjectProperty .",
            "@prefix other: <https://example.com/other#> .
:hasPart a owl:ObjectProperty ;
    owl:equivalentProperty other:hasPart .
other:hasPart a owl:ObjectProperty .",
        ),
        ids::MODELING_MISSING_INVERSE => advice(
            ":uses a owl:ObjectProperty .",
            ":uses a owl:ObjectProperty .
:usedBy a owl:ObjectProperty ;
    owl:inverseOf :uses .",
        ),
        ids::MODELING_MULTIPLE_DOMAINS => wrong(
            "# Only what is both a machine and a person uses something.
:Machine a owl:Class .
:Person a owl:Class .
:uses a owl:ObjectProperty ;
    rdfs:domain :Machine , :Person .",
            "# Machines and persons use something.
:Machine a owl:Class .
:Person a owl:Class .
:uses a owl:ObjectProperty ;
    rdfs:domain [ a owl:Class ;
        owl:unionOf ( :Machine :Person ) ] .",
        ),
        ids::MODELING_MISUSED_ANNOTATION => wrong(
            r#":Machine a owl:Class ;
    rdfs:label "A device that works on parts."@en ;
    rdfs:comment "machine"@en .
:Mill a owl:Class ;
    rdfs:label "A machine that cuts metal with a tool that turns."@en ."#,
            r#":Machine a owl:Class ;
    rdfs:label "machine"@en ;
    rdfs:comment "A device that works on parts."@en .
:Mill a owl:Class ;
    rdfs:label "mill"@en ;
    rdfs:comment "A machine that cuts metal with a tool that turns."@en ."#,
        ),
        ids::MODELING_MISCELLANEOUS_CLASS => advice(
            ":Machine a owl:Class .
:Mill a owl:Class ;
    rdfs:subClassOf :Machine .
:OtherMachine a owl:Class ;
    rdfs:subClassOf :Machine .",
            "# Any other machine is just a :Machine.
:Machine a owl:Class .
:Mill a owl:Class ;
    rdfs:subClassOf :Machine .",
        ),
        ids::MODELING_NAMING_CONVENTION => advice(
            ":MillingMachine a owl:Class .
:TurningMachine a owl:Class .
:drilling_machine a owl:Class .",
            ":MillingMachine a owl:Class .
:TurningMachine a owl:Class .
:DrillingMachine a owl:Class .",
        ),
        ids::MODELING_RECURSIVE_DEFINITION => advice(
            ":hasPart a owl:ObjectProperty .
:Drive a owl:Class .
:Machine a owl:Class ;
    owl:equivalentClass [ a owl:Restriction ;
        owl:onProperty :hasPart ;
        owl:someValuesFrom :Machine ] .",
            ":hasPart a owl:ObjectProperty .
:Drive a owl:Class .
:Machine a owl:Class ;
    owl:equivalentClass [ a owl:Restriction ;
        owl:onProperty :hasPart ;
        owl:someValuesFrom :Drive ] .",
        ),
        ids::MODELING_SELF_INVERSE => advice(
            ":touches a owl:ObjectProperty ;
    owl:inverseOf :touches .",
            ":touches a owl:ObjectProperty , owl:SymmetricProperty .",
        ),
        ids::MODELING_INVERSE_OF_SYMMETRIC => advice(
            ":touches a owl:ObjectProperty , owl:SymmetricProperty .
:touchedBy a owl:ObjectProperty ;
    owl:inverseOf :touches .",
            ":touches a owl:ObjectProperty , owl:SymmetricProperty .",
        ),
        ids::MODELING_WRONG_EQUIVALENT_PROPERTIES => wrong(
            ":Machine a owl:Class .
:Person a owl:Class .
:uses a owl:ObjectProperty ;
    rdfs:domain :Machine .
:employs a owl:ObjectProperty ;
    rdfs:domain :Person ;
    owl:equivalentProperty :uses .",
            ":Machine a owl:Class .
:Person a owl:Class .
:uses a owl:ObjectProperty ;
    rdfs:domain :Machine .
:employs a owl:ObjectProperty ;
    rdfs:domain :Person .",
        ),
        ids::MODELING_WRONG_SYMMETRIC => wrong(
            ":Machine a owl:Class .
:Tool a owl:Class .
:fits a owl:ObjectProperty , owl:SymmetricProperty ;
    rdfs:domain :Tool ;
    rdfs:range :Machine .",
            ":Machine a owl:Class .
:Tool a owl:Class .
:fits a owl:ObjectProperty ;
    rdfs:domain :Tool ;
    rdfs:range :Machine .",
        ),
        ids::MODELING_WRONG_TRANSITIVE => wrong(
            ":Machine a owl:Class .
:Tool a owl:Class .
:contains a owl:ObjectProperty , owl:TransitiveProperty ;
    rdfs:domain :Machine ;
    rdfs:range :Tool .",
            ":Machine a owl:Class .
:Tool a owl:Class .
:contains a owl:ObjectProperty ;
    rdfs:domain :Machine ;
    rdfs:range :Tool .",
        ),
        ids::MODELING_EQUIVALENT_CLASSES_MISSING => advice(
            r#"@prefix other: <https://example.com/other#> .
:Machine a owl:Class ;
    rdfs:label "machine"@en .
other:Device a owl:Class ;
    rdfs:label "machine"@en ."#,
            r#"@prefix other: <https://example.com/other#> .
:Machine a owl:Class ;
    rdfs:label "machine"@en ;
    owl:equivalentClass other:Device .
other:Device a owl:Class ;
    rdfs:label "machine"@en ."#,
        ),
        ids::MODELING_SAME_LABEL => advice(
            r#":Mill a owl:Class ;
    rdfs:label "mill"@en .
:MillBuilding a owl:Class ;
    rdfs:label "mill"@en ."#,
            r#":Mill a owl:Class ;
    rdfs:label "mill"@en .
:MillBuilding a owl:Class ;
    rdfs:label "mill building"@en ."#,
        ),
        ids::MODELING_SINGLE_PROPERTY_CHAIN => wrong(
            ":hasPart a owl:ObjectProperty .
:contains a owl:ObjectProperty ;
    owl:propertyChainAxiom ( :hasPart ) .",
            ":hasPart a owl:ObjectProperty ;
    rdfs:subPropertyOf :contains .
:contains a owl:ObjectProperty .",
        ),
        ids::MODELING_IRI_FILE_EXTENSION => advice(
            "<https://example.org/factory.owl> a owl:Ontology .",
            "<https://example.org/factory> a owl:Ontology .",
        ),
        // Its correction is on the server.
        ids::MODELING_NOT_ON_WEB => Example {
            found: "# The server answers 404.
<https://example.org/factory> a owl:Ontology .",
            corrected: None,
            wrong: false,
        },
        ids::MODELING_NAMESPACE_HIJACKING => wrong(
            "# FOAF defines no Robot.
@prefix foaf: <http://xmlns.com/foaf/0.1/> .
<https://example.org/factory> a owl:Ontology ;
    owl:imports <http://xmlns.com/foaf/0.1/> .
foaf:Robot a owl:Class ;
    rdfs:subClassOf foaf:Agent .",
            "# FOAF defines no Robot.
@prefix foaf: <http://xmlns.com/foaf/0.1/> .
<https://example.org/factory> a owl:Ontology ;
    owl:imports <http://xmlns.com/foaf/0.1/> .
:Robot a owl:Class ;
    rdfs:subClassOf foaf:Agent .",
        ),
        _ => return None,
    })
}
