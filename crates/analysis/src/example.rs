//! A short example of what each rule finds: a part of a file as its author would write it. The words are those of a
//! file and so the same in every language of the app.

use crate::rule::ids;

/// What `rule` finds, in Turtle, or in the format of the file the rule is about; `None` for a rejected change, which
/// is in no file.
///
/// A part of a Turtle file leaves out the usual prefixes and, unless it is about it, the header of the ontology.
pub fn example(rule: &str) -> Option<&'static str> {
    Some(match rule {
        ids::SYNTAX_PARSE_ERROR => ":Mill a owl:Class ;\n    rdfs:label .",
        ids::SYNTAX_DUPLICATE_STATEMENT => {
            ":Mill rdfs:subClassOf :Machine .\n:Mill rdfs:subClassOf :Machine ."
        }
        ids::IMPORT_UNRESOLVED => {
            "# No catalog, no file and no server has it.\n<https://example.org/factory> a owl:Ontology ;\n    owl:imports <https://example.org/no-such-ontology> ."
        }
        ids::IMPORT_UNUSED => {
            "# Nothing below uses a term of PROV-O.\n<https://example.org/factory> a owl:Ontology ;\n    owl:imports <http://www.w3.org/ns/prov-o> .\n:Machine a owl:Class ."
        }
        ids::PREFIX_UNUSED => {
            "# No IRI below starts with prov:.\n@prefix prov: <http://www.w3.org/ns/prov#> .\n:Machine a owl:Class ."
        }
        ids::PREFIX_DUPLICATE_NAMESPACE => {
            "@prefix schema: <https://schema.org/> .\n@prefix sdo: <https://schema.org/> ."
        }
        ids::PREFIX_FROM_UNRESOLVED_IMPORT => {
            "# The import does not resolve.\n@prefix qa: <https://example.org/qa#> .\n<https://example.org/factory> a owl:Ontology ;\n    owl:imports <https://example.org/qa> ."
        }
        ids::LITERAL_NO_LANGUAGE => ":Machine a owl:Class ;\n    rdfs:label \"machine\" .",
        ids::LABEL_MISSING_LANGUAGE => {
            "# The project has the languages en and de.\n:Machine a owl:Class ;\n    rdfs:label \"machine\"@en ."
        }
        ids::OWL_UNDECLARED_ENTITY => {
            "# Only :Machine is declared.\n:Machine a owl:Class .\n:Mill a owl:Class ;\n    rdfs:subClassOf :Machin ."
        }
        ids::OWL_DEPRECATED_USAGE => {
            ":Lathe a owl:Class ;\n    owl:deprecated true .\n:CncLathe a owl:Class ;\n    rdfs:subClassOf :Lathe ."
        }
        ids::OWL_PUNNING => ":Mill a owl:Class .\n:Mill a owl:NamedIndividual .",
        ids::META_VERSION_MISMATCH => {
            "<https://example.org/factory> a owl:Ontology ;\n    owl:versionIRI <https://example.org/factory/2.0.0> ;\n    owl:versionInfo \"1.9.0\" ."
        }
        ids::META_NO_LICENSE => {
            "# No dcterms:license.\n<https://example.org/factory> a owl:Ontology ;\n    rdfs:label \"Factory\"@en ."
        }
        ids::ANNOTATION_MISSING_LABEL => {
            ":Machine a owl:Class ;\n    rdfs:comment \"A device that works on parts.\"@en ."
        }
        ids::ANNOTATION_MISSING_COMMENT => {
            ":Machine a owl:Class ;\n    rdfs:label \"machine\"@en ."
        }
        ids::CATALOG_TARGET_MISSING => {
            "<!-- There is no file imports/units.ttl. -->\n<uri name=\"https://example.org/units\"\n     uri=\"imports/units.ttl\"/>"
        }
        ids::CATALOG_REWRITE_TARGET_MISSING => {
            "<!-- There is no folder imports/obo. -->\n<rewriteURI uriStartString=\"http://purl.obolibrary.org/obo/\"\n            rewritePrefix=\"imports/obo/\"/>"
        }
        ids::CATALOG_NO_LOCAL_COPY => {
            "# No catalog entry leads to a file of the project.\n<https://example.org/factory> a owl:Ontology ;\n    owl:imports <http://www.w3.org/2006/time> ."
        }
        ids::CATALOG_SHADOWED => {
            "<!-- An earlier catalog maps this IRI to the same file already. -->\n<uri name=\"https://example.org/units\"\n     uri=\"units.ttl\"/>"
        }
        ids::PROJECT_DUPLICATE_ONTOLOGY_IRI => {
            "# machines.ttl\n<https://example.org/factory> a owl:Ontology .\n\n# machines-old.ttl\n<https://example.org/factory> a owl:Ontology ."
        }
        ids::PROJECT_DUPLICATE_VERSION_IRI => {
            "# machines.ttl\n<https://example.org/machines> a owl:Ontology ;\n    owl:versionIRI <https://example.org/1.0.0> .\n\n# tools.ttl\n<https://example.org/tools> a owl:Ontology ;\n    owl:versionIRI <https://example.org/1.0.0> ."
        }
        ids::PROJECT_CATALOG_DUPLICATE => {
            "<uri name=\"https://example.org/units\" uri=\"units.ttl\"/>\n<uri name=\"https://example.org/units\" uri=\"units-old.ttl\"/>"
        }
        ids::PROJECT_CATALOG_REPEATED => {
            "<uri name=\"https://example.org/units\" uri=\"units.ttl\"/>\n<uri name=\"https://example.org/units\" uri=\"units.ttl\"/>"
        }
        ids::PROJECT_CATALOG_CONFLICT => {
            "<!-- catalog-v001.xml -->\n<uri name=\"https://example.org/units\" uri=\"units.ttl\"/>\n\n<!-- imports/catalog-v001.xml -->\n<uri name=\"https://example.org/units\" uri=\"units-old.ttl\"/>"
        }
        ids::PROJECT_CATALOG_IRI_MISMATCH => {
            "<!-- units.ttl declares <https://example.org/measures>. -->\n<uri name=\"https://example.org/units\" uri=\"units.ttl\"/>"
        }
        ids::PROJECT_IMPORT_CYCLE => {
            "# machines.ttl\n<https://example.org/machines> a owl:Ontology ;\n    owl:imports <https://example.org/tools> .\n\n# tools.ttl\n<https://example.org/tools> a owl:Ontology ;\n    owl:imports <https://example.org/machines> ."
        }
        ids::PROJECT_MISSING_ONTOLOGY_IRI => {
            "# The ontology has no IRI.\n[] a owl:Ontology .\n:Machine a owl:Class ."
        }
        ids::PROJECT_UNREADABLE => {
            "# Saved as Latin-1, not as UTF-8.\n:Machine rdfs:label \"Fr\u{fffd}smaschine\"@de ."
        }
        ids::PROJECT_PROFILE_EXCEEDED => {
            "# The target is OWL 2 EL, which has no universal restriction.\n:Mill rdfs:subClassOf [ a owl:Restriction ;\n    owl:onProperty :processes ;\n    owl:allValuesFrom :Metal ] ."
        }
        ids::OWL_PROFILE_VIOLATION => {
            "# OWL 2 DL allows no cardinality of a transitive property.\n:hasPart a owl:ObjectProperty , owl:TransitiveProperty .\n:Machine a owl:Class ;\n    rdfs:subClassOf [ a owl:Restriction ;\n        owl:onProperty :hasPart ;\n        owl:minCardinality \"2\"^^xsd:nonNegativeInteger ] ."
        }
        ids::PROJECT_TARGET_UNUSABLE => {
            "# There is no profile and no description logic XY.\n[[language.target]]\nfile = \"machines.ttl\"\nontology = \"XY\""
        }
        ids::PROJECT_LANGUAGE_CHECK_FAILED => return None,
        ids::SETTINGS_INVALID => "[diagnostics.rules]\n\"prefix.unused\" = \"Fatal\"",
        ids::SETTINGS_UNKNOWN => "[diagnostics]\nrulez = true",
        ids::PROJECT_DUPLICATE_ANNOTATION => {
            "# machines.ttl, which imports base.ttl\n:Machine rdfs:label \"machine\"@en .\n\n# base.ttl\n:Machine rdfs:label \"machine\"@en ."
        }
        ids::PROJECT_FUNCTIONAL_ANNOTATION => {
            ":Mill a owl:Class ;\n    rdfs:label \"mill\"@en , \"milling machine\"@en ."
        }
        ids::MODELING_SYNONYM_CLASSES => {
            ":Car a owl:Class .\n:Automobile a owl:Class ;\n    owl:equivalentClass :Car ."
        }
        ids::MODELING_IS_RELATIONSHIP => {
            ":is a owl:ObjectProperty .\n:mill1 a owl:NamedIndividual ;\n    :is :machine ."
        }
        ids::MODELING_UNCONNECTED => {
            "# No axiom uses it.\n:Machine a owl:Class ;\n    rdfs:label \"machine\"@en ."
        }
        ids::MODELING_WRONG_INVERSE => {
            "# The range of :usedBy should be :Machine.\n:Machine a owl:Class .\n:Tool a owl:Class .\n:uses a owl:ObjectProperty ;\n    rdfs:domain :Machine ; rdfs:range :Tool .\n:usedBy a owl:ObjectProperty ;\n    owl:inverseOf :uses ;\n    rdfs:domain :Tool ; rdfs:range :Tool ."
        }
        ids::MODELING_CLASS_CYCLE => {
            ":Machine a owl:Class ;\n    rdfs:subClassOf :Device .\n:Device a owl:Class ;\n    rdfs:subClassOf :Machine ."
        }
        ids::MODELING_MERGED_CONCEPTS => ":ProductAndProcess a owl:Class .",
        ids::MODELING_MISSING_DISJOINTNESS => {
            "# Nothing says that no machine is a person.\n:Machine a owl:Class .\n:Person a owl:Class ."
        }
        ids::MODELING_MISSING_DOMAIN_RANGE => {
            ":uses a owl:ObjectProperty ;\n    rdfs:label \"uses\"@en ."
        }
        ids::MODELING_EQUIVALENT_PROPERTIES_MISSING => {
            "@prefix other: <https://example.com/other#> .\n:hasPart a owl:ObjectProperty .\nother:hasPart a owl:ObjectProperty ."
        }
        ids::MODELING_MISSING_INVERSE => ":uses a owl:ObjectProperty .",
        ids::MODELING_MULTIPLE_DOMAINS => {
            "# Only what is both a machine and a person uses something.\n:Machine a owl:Class .\n:Person a owl:Class .\n:uses a owl:ObjectProperty ;\n    rdfs:domain :Machine , :Person ."
        }
        ids::MODELING_MISUSED_ANNOTATION => {
            ":Machine a owl:Class ;\n    rdfs:label \"A device that works on parts\"@en ;\n    rdfs:comment \"Machine\"@en ."
        }
        ids::MODELING_MISCELLANEOUS_CLASS => {
            ":OtherMachine a owl:Class ;\n    rdfs:subClassOf :Machine .\n:Machine a owl:Class ."
        }
        ids::MODELING_NAMING_CONVENTION => {
            ":MillingMachine a owl:Class .\n:TurningMachine a owl:Class .\n:drilling_machine a owl:Class ."
        }
        ids::MODELING_RECURSIVE_DEFINITION => {
            ":hasPart a owl:ObjectProperty .\n:Machine a owl:Class ;\n    owl:equivalentClass [ a owl:Restriction ;\n        owl:onProperty :hasPart ;\n        owl:someValuesFrom :Machine ] ."
        }
        ids::MODELING_SELF_INVERSE => {
            ":touches a owl:ObjectProperty ;\n    owl:inverseOf :touches ."
        }
        ids::MODELING_INVERSE_OF_SYMMETRIC => {
            ":touches a owl:ObjectProperty , owl:SymmetricProperty .\n:touchedBy a owl:ObjectProperty .\n:touches owl:inverseOf :touchedBy ."
        }
        ids::MODELING_WRONG_EQUIVALENT_PROPERTIES => {
            ":Machine a owl:Class .\n:Person a owl:Class .\n:uses a owl:ObjectProperty ;\n    rdfs:domain :Machine .\n:employs a owl:ObjectProperty ;\n    rdfs:domain :Person ;\n    owl:equivalentProperty :uses ."
        }
        ids::MODELING_WRONG_SYMMETRIC => {
            ":Machine a owl:Class .\n:Tool a owl:Class .\n:fits a owl:ObjectProperty , owl:SymmetricProperty ;\n    rdfs:domain :Tool ;\n    rdfs:range :Machine ."
        }
        ids::MODELING_WRONG_TRANSITIVE => {
            ":Machine a owl:Class .\n:Tool a owl:Class .\n:contains a owl:ObjectProperty , owl:TransitiveProperty ;\n    rdfs:domain :Machine ;\n    rdfs:range :Tool ."
        }
        ids::MODELING_EQUIVALENT_CLASSES_MISSING => {
            "@prefix other: <https://example.com/other#> .\n:Machine a owl:Class ;\n    rdfs:label \"machine\"@en .\nother:Device a owl:Class ;\n    rdfs:label \"machine\"@en ."
        }
        ids::MODELING_SAME_LABEL => {
            ":Mill a owl:Class ;\n    rdfs:label \"mill\"@en .\n:MillBuilding a owl:Class ;\n    rdfs:label \"mill\"@en ."
        }
        ids::MODELING_SINGLE_PROPERTY_CHAIN => {
            ":hasPart a owl:ObjectProperty .\n:contains a owl:ObjectProperty ;\n    owl:propertyChainAxiom ( :hasPart ) ."
        }
        ids::MODELING_IRI_FILE_EXTENSION => "<https://example.org/factory.owl> a owl:Ontology .",
        ids::MODELING_NOT_ON_WEB => {
            "# The server answers 404.\n<https://example.org/factory> a owl:Ontology ."
        }
        ids::MODELING_NAMESPACE_HIJACKING => {
            "# FOAF defines no Robot.\n@prefix foaf: <http://xmlns.com/foaf/0.1/> .\n<https://example.org/factory> a owl:Ontology ;\n    owl:imports <http://xmlns.com/foaf/0.1/> .\nfoaf:Robot a owl:Class ."
        }
        _ => return None,
    })
}
