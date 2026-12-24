# What the core says: problems, quick fixes, checks, errors, tasks and undo steps. English is the language shown where
# another one has no words. Titles, buttons and menu entries are in Title Case.

## Enumerations: `a, b and c`

list-comma = {", "}
list-and = {" "}and{" "}

## Enumerations: `a, b, c`

list-more = { $first }, { $rest }

## Kinds of entities

kind-lower = { $kind ->
    [Class] class
    [ObjectProperty] object property
    [DataProperty] data property
    [AnnotationProperty] annotation property
    [NamedIndividual] individual
   *[Datatype] datatype
    }
kind-title = { $kind ->
    [Class] Class
    [ObjectProperty] Object Property
    [DataProperty] Data Property
    [AnnotationProperty] Annotation Property
    [NamedIndividual] Individual
   *[Datatype] Datatype
    }
kind-the = { $kind ->
    [Class] The class
    [ObjectProperty] The object property
    [DataProperty] The data property
    [AnnotationProperty] The annotation property
    [NamedIndividual] The individual
   *[Datatype] The datatype
    }

## Problems: what is wrong

problem-version-mismatch = { $property } “{ $info }” does not match the version IRI ({ $version })
problem-no-license = The ontology declares no license
problem-no-language = Text without language tag in { $property }
problem-label-missing-language = { $entity } has no label in { $languages }
problem-import-cycle = The import of { $import } closes an import cycle
problem-import-unused = No entity of { $import } is used
problem-prefix-unused = The prefix { $prefix } is never used
problem-duplicate-namespace = The prefix { $prefix } has the same namespace as { $other }
problem-prefix-of-unresolved-import = The prefix { $prefix } belongs to the unresolved import { $import }
problem-undeclared = { $entity } is not declared
problem-deprecated = { $entity } is deprecated
problem-deprecated-replaced = { $entity } is deprecated; replaced by { $replacement }
problem-punning = { $entity } is declared as { $kinds }
problem-missing-label = { kind-the } { $entity } has no label
problem-missing-comment = { kind-the } { $entity } has no comment or definition
problem-is-relationship = { kind-the } { $entity } stands for “is”: use SubClassOf, a class assertion or SameIndividual
problem-unconnected = { kind-the } { $entity } is not connected to anything
problem-merged-concepts = { kind-the } { $entity } seems to merge several concepts
problem-miscellaneous-class = { kind-the } { $entity } seems to be a miscellaneous class
problem-missing-domain = { kind-the } { $entity } has no domain
problem-missing-range = { kind-the } { $entity } has no range
problem-missing-domain-and-range = { kind-the } { $entity } has no domain and no range
problem-missing-inverse = { kind-the } { $entity } has no inverse
problem-recursive-definition = { kind-the } { $entity } is used in its own definition
problem-self-inverse = { kind-the } { $entity } is inverse to itself
problem-wrong-symmetric = { kind-the } { $entity } is symmetric, but its domain and range differ
problem-wrong-transitive = { kind-the } { $entity } is transitive, but its domain and range differ
problem-single-property-chain = { kind-the } { $entity } has a property chain of one property
problem-duplicate-ontology-iri = Another project file has the same ontology IRI { $iris }
problem-duplicate-version-iri = Another project file has the same version IRI { $iris }
problem-synonym-classes = { $entities } are equivalent: synonyms of one concept?
problem-wrong-inverse = { $entities } are inverse, but their domains and ranges do not match
problem-inverse-of-symmetric = { $entities } are inverse, but the first is symmetric
problem-wrong-equivalent-properties = { $entities } are equivalent, but their domains or ranges differ
problem-same-label = { $entities } have the same label
problem-equivalent-missing = { $entities } have the same name or label, but are not declared equivalent
problem-namespace-hijacking = { $entities } is in the namespace of { $ontology }, which does not define it
problem-namespace-hijacking-unnamed = { $entities } is in the namespace of another ontology, which does not define it
problem-several-domains = { $property } has several domains
problem-several-ranges = { $property } has several ranges
problem-several-domains-and-ranges = { $property } has several domains and ranges
problem-class-cycle = Cycle in the class hierarchy: { $classes }
problem-misused-annotation = Label and comment of { $entity } look swapped or empty
problem-naming-convention = { $entities } { $count ->
    [one] is
   *[other] are
    } not named in { $majority } like the others
problem-values-without-language = { $entity } has { $count } values without a language tag of { $property }
problem-values-in-language = { $entity } has { $count } values @{ $language } of { $property }
problem-duplicate-annotation = The same annotation of { $entity } is in { $count } ontologies
problem-missing-ontology-iri = The document has no ontology IRI
problem-missing-disjointness = The ontology has no disjointness axioms
problem-iri-file-extension = The ontology IRI ends with a file extension
problem-not-on-web = { $iri } serves neither RDF nor HTML
problem-import-unresolved = The import { $import } does not resolve
problem-no-local-copy = The import { $import } of { $importers } resolves only from the web
problem-catalog-repeated = { $iri } is mapped again to the same file as in line { $line }
problem-catalog-mapped-twice = { $iri } is mapped to different targets
problem-catalog-iri-mismatch = The catalog maps { $iri } to { $file }, which declares { $declared }
problem-catalog-unreadable = The catalog is not a well-formed XML catalog: { $why }
problem-catalog-target-missing = The catalog maps { $iri } to { $file }, which does not exist
problem-next-catalog-missing = The next catalog { $file } does not exist
problem-catalog-rewrite-target-missing = IRIs starting with { $start } are rewritten to the folder { $folder }, which does not exist
problem-catalog-shadowed = { $iri } is mapped to the same file before, in { $file } line { $line }; this entry is never used
problem-unreadable = The file cannot be read: { $why }
problem-load-failed = The file does not load: { $why }
problem-duplicate-statement = This statement is the same as the one in line { $line }
problem-target-unusable = The language target of { $file } does not apply
problem-language-check-failed = Language check of { $name } failed for OWL 2 { $profile }
problem-language-check-failed-closure = Language check of { $name } failed for OWL 2 { $profile } (imports closure)
problem-outside-dl = { $what }, outside OWL 2 DL
problem-beyond-target = { $what }, beyond the target { $target } of { $name }
problem-beyond-target-closure = { $what }, beyond the target { $target } of the imports closure of { $name }
problem-axioms-beyond-target = { $count ->
    [one] 1 axiom is
   *[other] { $count } axioms are
    } beyond the target { $target } of { $name }
problem-axioms-beyond-target-closure = { $count ->
    [one] 1 axiom is
   *[other] { $count } axioms are
    } beyond the target { $target } of the imports closure of { $name }
problem-command-read-only = The command changes read-only documents
problem-command-conflict = The command conflicts with newer changes
problem-command-invalid = The command was rejected
problem-syntax-expected = Syntax error: { $expected } expected
problem-syntax = Syntax error: the text cannot be parsed here
problem-not-owl = The statement does not read as OWL; Horned-OWL rejects it

## Problems: more about them

detail-pitfall = { $why } OOPS! { $pitfall }.
detail-no-language = Labels, comments and definitions are text in a language.
detail-import-cycle = The cycle is loaded once.
detail-import-unused = Neither the ontology nor its imports declare an entity this document refers to.
detail-prefix-unused = No IRI of the document starts with { $namespace }.
detail-namespace = { $namespace }
detail-undeclared = Used as { kind-lower }, but declared nowhere in the import closure.
detail-undeclared-similar = Used as { kind-lower }, but declared nowhere in the import closure. Similar: { $similar }.
detail-duplicate-iri = Imports of it resolve through the catalog, else to the file with the shortest path.
detail-functional-annotation = A label is functional per language: keep one.
detail-not-on-web = The ontology IRI should identify a web page or an RDF representation. OOPS! P37. Offline cache misses and transport failures are not reported.
detail-catalog-repeated = Within one catalog the first entry wins; this one has no effect and can go.
detail-catalog-mapped-twice = The nearest catalog wins; within one catalog the first entry wins.
detail-catalog-iri-mismatch = The target is loaded despite the mismatch.
detail-unreadable = The last version that loaded stays loaded.
foreign = { $text }
detail-web-fetched = Resolved from the web, fetched now.
detail-web-cached = Resolved from the web, cached { $age }.
detail-web-confirmed = Resolved from the web, cached { $age }, confirmed by the server.
detail-web-stale = Resolved from the web, cached { $age }, which may be out of date.
age-moments = less than a minute ago
age-minutes = { $count } min ago
age-hours = { $count } h ago
age-days = { $count ->
    [one] 1 day ago
   *[other] { $count } days ago
    }
detail-duplicate-statement = Both read as the same triples, except that a blank node without a label is a fresh one in each: the second may make another anonymous individual.
detail-block-left-out = Only the block from line { $line } is left out; the rest of the document is loaded.
detail-target-unusable = { $why }. Set the target again in the metrics of the ontology, or remove the entry from .noesis/settings.toml.
target-no-file = the project has no such file
target-no-name = „{ $text }“ is no profile or description logic name: { $why }
target-several-names = more than one description logic name
detail-language-check-failed = An internal error. Findings for this target may be missing; it runs again after the next change.
detail-outside-dl = DL reasoners accept only OWL 2 DL; outside it most tools read the ontology as OWL 2 Full.
detail-beyond-target = The target says which reasoners and tools the ontology is meant for. Change it in the metrics of the ontology, or in the Language window.
detail-setting-invalid = The value does not count: the one of the layer before, or the default, does.
detail-setting-unknown = Noesis leaves it as it is and does not use it.

## Why an import does not resolve

attempts = { $attempts }.
attempts-more = { $first }; { $rest }
attempt-catalog = { $place ->
    [first] The
   *[later] the
    } catalog { $catalog } line { $line } maps it to { $file }, which does not exist
attempt-not-http = { $place ->
    [first] It
   *[later] it
    } is neither a file nor a web IRI
attempt-offline = { $place ->
    [first] Offline
   *[later] offline
    }, and the cache has no copy
attempt-http = { $place ->
    [first] The
   *[later] the
    } web returns HTTP { $status }
attempt-network = { $place ->
    [first] The
   *[later] the
    } request fails: { $why }

## Places of a problem in the model, for the search

place-prefix = prefix { $prefix }
place-ontology = ontology

## Quick fixes

fix-set-version-info = Set owl:versionInfo to “{ $version }”
fix-set-version-iri = Set the version IRI to { $iri }
fix-add-license = Add License…
fix-tag-as = Tag as @{ $language }
fix-add-label-in = Add Label @{ $language }…
fix-add-label = Add Label “{ $label }”@{ $language }
fix-add-comment = Add Comment…
fix-remove-import = Remove Import
fix-remove-prefix = Remove Prefix { $prefix }
fix-remove-unused-prefixes = Remove All { $count } Unused Prefixes
fix-merge-prefix = Merge into { $prefix }
fix-declare-as = Declare as { kind-title } in { $file }
fix-declare-as-instead = Declare as { kind-title } Instead
fix-replace-with = Replace with { $entity }
fix-replace-with-here = Replace with { $entity } here
fix-replace-with-everywhere = Replace with { $entity } in all { $count } axioms
fix-remove-axiom = Remove Axiom
fix-remove-declaration = Remove Declaration as { kind-title }
fix-delete-entity = Delete { $entity }
fix-replace-with-subclass = Replace with SubClassOf
fix-replace-with-subproperty = Replace with SubPropertyOf
fix-add-domain = Add Domain…
fix-add-range = Add Range…
fix-create-inverse = Create Inverse { $entity }
fix-remove-symmetric = Remove Symmetric
fix-remove-transitive = Remove Transitive
fix-make-symmetric = Make Symmetric
fix-remove-inverse = Remove InverseOf
fix-remove-equivalence = Remove Equivalence
fix-declare-equivalent = Declare { $first } and { $second } Equivalent
fix-combine-domains-union = Combine Domains into Union
fix-combine-domains-intersection = Combine Domains into Intersection
fix-combine-ranges-union = Combine Ranges into Union
fix-combine-ranges-intersection = Combine Ranges into Intersection
fix-remove-subclass = Remove { $class } SubClassOf { $parent }
fix-make-classes-equivalent = Make the Classes Equivalent
fix-swap-label-and-comment = Swap Label and Comment
fix-remove-duplicate-in = Remove Duplicate in { $file }
fix-keep-value = Keep “{ $value }”
fix-set-ontology-iri = Set Ontology IRI…
fix-change-ontology-iri = Change Ontology IRI…
fix-change-version-iri = Change Version IRI…
fix-create-folder = Create Folder
fix-remove-catalog-entry = Remove Entry in { $file } (Line { $line })
fix-correct-catalog-mapping = Correct Catalog Mapping
fix-map-to-local-file = Map to Local File…
fix-create-local-copy = Create Local Copy and Mapping
fix-resolve-imports-from = Resolve Imports from { $file }
fix-exclude-named = Exclude { $file } from Project
fix-exclude = Exclude File from Project
fix-keep-what-rdf-reads = Keep What RDF Reads

## Quick fixes that only jump

fix-go-to-entity = Go to { $entity }
fix-go-to-import = Go to Import
fix-go-to-file = Go to File
fix-go-to-setting = Go to Setting
fix-go-to-error = Go to Error
fix-go-to-catalog-entry = Go to Catalog Entry
fix-go-to-problem = Go to Problem
fix-go-to-other-file = Go to the Other File
fix-go-to-imported-ontology = Go to Imported Ontology
fix-go-to-ontology-header = Go to Ontology Header
fix-go-to-first-statement = Go to First Statement
fix-go-to-axiom = Go to Axiom
fix-go-to-ontology-iri = Go to Ontology IRI
fix-go-to-command-target = Go to Command Target

## Quick fixes: what they ask for

prompt-license = License IRI
prompt-label = Label @{ $language }
prompt-comment = Comment
prompt-ontology-iri = Ontology IRI
prompt-version-iri = Version IRI
prompt-class = Class
prompt-datatype = Datatype
prompt-local-file = Local ontology file

## Quick fixes: changes besides axioms, in their preview

change-version-iri = Version IRI: { $iri }
change-version-iri-none = Version IRI: none
change-ontology-iri = Ontology IRI: { $iri }
change-ontology-iri-none = Ontology IRI: none
change-remove-prefix = Remove prefix { $prefix }
change-set-prefix = Prefix { $prefix } { $namespace }
change-update-file = Update { $file }

## What an axiom breaks of a language target

violation-non-atomic-class = Uses a class expression where only a class is allowed
violation-non-sub-class = Uses a class expression the profile does not allow on the left of a subclass axiom
violation-non-super-class = Uses a class expression the profile does not allow on the right of a subclass axiom
violation-class-expression = Uses a class expression the profile does not allow
violation-few-classes = Uses an intersection or union with fewer than two classes
violation-few-ranges = Uses a data intersection or union with fewer than two ranges
violation-builtin-datatype = Defines a built-in datatype anew
violation-non-simple-self = Uses the non-simple property { $entity } in a self restriction
violation-non-simple-cardinality = Uses the non-simple property { $entity } in a cardinality restriction
violation-non-simple-disjoint = Makes a non-simple property disjoint
violation-non-simple-irreflexive = Makes a non-simple property irreflexive
violation-non-simple-asymmetric = Makes a non-simple property asymmetric
violation-non-simple-functional = Makes a non-simple property functional
violation-non-simple-inverse-functional = Makes a non-simple property inverse functional
violation-chain-cycle = Makes the property chains cyclic: { $cycle }
violation-undeclared = Uses the undeclared { kind-lower } { $entity }
violation-punning = Declares { $entity } as { $kinds }
violation-reserved = Declares the reserved IRI { $entity }
violation-several-literals = Uses an enumeration of more than one literal
violation-inverse = Uses an inverse property
violation-anonymous = Uses an anonymous individual
violation-chain-range = Uses a property chain whose super-property has a range the last property lacks
violation-axiom-kind = Is an axiom the profile does not allow ({ $why })
violation-constructs = Uses { $constructs }
violation-construct = { construct } ({ $letter })
violation-chain-step = { $first } → { $rest }
category-class-expression = Class Expression
category-left = Left of SubClassOf
category-right = Right of SubClassOf
category-few-operands = Too Few Operands
category-datatype-definition = Datatype Definition
category-non-simple = Non-Simple Property
category-chain-cycle = Property Chain Cycle
category-undeclared = Undeclared Entity
category-punning = Punning
category-reserved = Reserved Vocabulary
category-data-enumeration = Data Enumeration
category-inverse = Inverse Property
category-anonymous = Anonymous Individual
category-chain-range = Property Chain Range
category-axiom-kind = Axiom Kind

## The constructs of description logic names

construct = { $construct ->
    [S] ALC with transitive roles
    [AL] attributive language
    [C] complex concept negation
    [U] concept union
    [E] full existential restrictions
    [R] complex role inclusions and role properties
    [H] role hierarchy
    [O] nominals
    [I] inverse roles
    [N] unqualified cardinality restrictions
    [Q] qualified cardinality restrictions
    [F] functional roles
    [Transitive] transitive roles
   *[D] datatypes
    }
construct-title = { $construct ->
    [S] ALC with Transitive Roles
    [AL] Attributive Language
    [C] Complex Concept Negation
    [U] Concept Union
    [E] Full Existential Restrictions
    [R] Complex Role Inclusions and Role Properties
    [H] Role Hierarchy
    [O] Nominals
    [I] Inverse Roles
    [N] Unqualified Cardinality Restrictions
    [Q] Qualified Cardinality Restrictions
    [F] Functional Roles
    [Transitive] Transitive Roles
   *[D] Datatypes
    }
construct-shown-as = Shown as { $letter } in the name
profile-group = OWL 2 { $profile }
profile-met = Met
profile-not-met = Not Met

## Groups of rules

rule-group-syntax = Syntax
rule-group-imports = Imports
rule-group-prefixes = Prefixes
rule-group-literals = Literals
rule-group-entities = Entities
rule-group-metadata = Metadata
rule-group-catalog = Catalogs
rule-group-project = Project
rule-group-commands = Commands
rule-group-modeling = Modeling (OOPS!)
rule-group-language = Language

## Rules: title, what they find, why it is a problem

rule-syntax-parse-error = Syntax error
rule-syntax-parse-error-description = A block of a source text that does not parse, or a file that does not load.

rule-syntax-duplicate-statement = Duplicate statement
rule-syntax-duplicate-statement-description = A Turtle statement or RDF/XML node element with the same text and bindings as an earlier one. Both read as the same triples, except that a blank node without a label is a fresh one in each: the second may make another anonymous individual.

rule-import-unresolved = Unresolved import
rule-import-unresolved-description = An import that neither a catalog, a project file nor the web resolves.

rule-import-unused = Unused import
rule-import-unused-description = An import none of whose entities the ontology uses.

rule-prefix-unused = Unused prefix
rule-prefix-unused-description = A prefix no IRI of the document starts with.

rule-prefix-duplicate-namespace = Duplicate namespace
rule-prefix-duplicate-namespace-description = Two prefixes of a document with the same namespace.

rule-prefix-from-unresolved-import = Prefix of an unresolved import
rule-prefix-from-unresolved-import-description = A prefix for the namespace of an import that does not resolve.

rule-literal-no-language = Text without language
rule-literal-no-language-description = A literal of a text property (label, comment, definition) without language tag.

rule-label-missing-language = Label missing in a language
rule-label-missing-language-description = An entity with labels, but none in one of the project's content languages.

rule-owl-undeclared-entity = Undeclared entity
rule-owl-undeclared-entity-description = An entity used, but declared nowhere in the import closure.
rule-owl-undeclared-entity-why = Without a declaration, tools cannot tell whether the IRI names a class, a property or an individual, readers and reasoners may take it differently, and a mistyped IRI goes unnoticed.

rule-owl-deprecated-usage = Deprecated entity in use
rule-owl-deprecated-usage-description = An entity marked owl:deprecated used in an axiom.

rule-owl-punning = Punning
rule-owl-punning-description = One IRI declared as entities of several kinds.

rule-meta-version-mismatch = Version mismatch
rule-meta-version-mismatch-description = owl:versionInfo does not match the version in the version IRI.

rule-meta-no-license = No license
rule-meta-no-license-description = The ontology declares no license.
rule-meta-no-license-why = Without a license, others cannot tell whether and how they may reuse the ontology, so it is reused less or against the authors' intent.

rule-annotation-missing-label = Missing label
rule-annotation-missing-label-description = A class or property without label.
rule-annotation-missing-label-why = Without a label, people see only the IRI: the ontology is hard to read, to search and to reuse.

rule-annotation-missing-comment = Missing comment
rule-annotation-missing-comment-description = A class or property without comment or definition.
rule-annotation-missing-comment-why = Without a definition, readers must guess the meaning from the name, and different people end up using the term differently.

rule-catalog-target-missing = Missing catalog target
rule-catalog-target-missing-description = A catalog entry whose file does not exist.

rule-catalog-rewrite-target-missing = Missing rewrite folder
rule-catalog-rewrite-target-missing-description = A rewrite rule whose folder does not exist.

rule-catalog-no-local-copy = No local copy
rule-catalog-no-local-copy-description = An import resolved only from the web.

rule-catalog-shadowed = Shadowed catalog entry
rule-catalog-shadowed-description = A catalog entry an earlier one makes unused.

rule-project-duplicate-ontology-iri = Duplicate ontology IRI
rule-project-duplicate-ontology-iri-description = Several project files with the same ontology IRI.

rule-project-duplicate-version-iri = Duplicate version IRI
rule-project-duplicate-version-iri-description = Several project files with the same version IRI.

rule-project-catalog-duplicate = Duplicate catalog entry
rule-project-catalog-duplicate-description = Two entries of one catalog map the same IRI to different files.

rule-project-catalog-repeated = Repeated catalog entry
rule-project-catalog-repeated-description = Two entries of one catalog map the same IRI to the same file; the later one has no effect.

rule-project-catalog-conflict = Conflicting catalogs
rule-project-catalog-conflict-description = Two catalogs map the same IRI to different files.

rule-project-catalog-iri-mismatch = Catalog target with other IRI
rule-project-catalog-iri-mismatch-description = A catalog maps an IRI to a file that declares another ontology IRI.

rule-project-import-cycle = Import cycle
rule-project-import-cycle-description = Ontologies that import each other, or one that imports itself.

rule-project-missing-ontology-iri = No ontology IRI
rule-project-missing-ontology-iri-description = A project file without owl:Ontology or without ontology IRI.
rule-project-missing-ontology-iri-why = Without an ontology declaration and IRI, other ontologies cannot import it and tools cannot tell which ontology the file holds.

rule-project-unreadable = Unreadable file
rule-project-unreadable-description = A project file that cannot be read.

rule-project-profile-exceeded = Beyond the target
rule-project-profile-exceeded-description = An axiom that uses more than the target of its ontology or imports closure allows (a profile or a description logic name).
rule-project-profile-exceeded-why = The target says which reasoners and tools the ontology is meant for; an axiom beyond it may make them slow, incomplete or refuse the ontology.

rule-owl-profile-violation = Outside OWL 2 DL
rule-owl-profile-violation-description = An axiom, or a use of an IRI, that OWL 2 DL does not allow.
rule-owl-profile-violation-why = DL reasoners only accept OWL 2 DL; outside it, reasoning is undecidable and most tools treat the ontology as OWL 2 Full.

rule-project-target-unusable = Unusable target
rule-project-target-unusable-description = The project settings set a target for a file the project does not have (renamed or deleted outside Noesis), or one that is no profile or description logic name.

rule-project-language-check-failed = Language check failed
rule-project-language-check-failed-description = A check of OWL 2 DL or of a profile target could not be computed because of an internal error; its findings may be missing until the next change.

rule-settings-invalid = Invalid setting
rule-settings-invalid-description = A settings file that does not read, or a value that does not fit its option; the value does not count, and the one of the layer before or the default does.

rule-settings-unknown = Unknown setting
rule-settings-unknown-description = A key in a settings file that no option has, often a typo, or a settings file written by a newer Noesis.

rule-project-duplicate-annotation = Duplicate annotation
rule-project-duplicate-annotation-description = The same annotation in several ontologies of the closure.

rule-project-functional-annotation = Several values of a functional annotation
rule-project-functional-annotation-description = An entity with several labels in one language.

rule-command-invalid = Invalid change
rule-command-invalid-description = A change that was rejected because it is not valid.

rule-command-read-only = Read-only document
rule-command-read-only-description = A change of a document that is read-only.

rule-command-conflict = Conflicting change
rule-command-conflict-description = A change planned on an older revision that conflicts with the current one.

rule-modeling-synonym-classes = Synonyms as classes
rule-modeling-synonym-classes-description = Named classes of one namespace declared equivalent: probably synonyms of one concept.
rule-modeling-synonym-classes-why = Equivalent classes in one namespace usually repeat one concept under two names; the duplicate confuses users and invites diverging annotations. A synonym is better a second label of one class.

rule-modeling-is-relationship = Relationship „is“
rule-modeling-is-relationship-description = An object property named „is“ instead of subclass, type or sameAs.
rule-modeling-is-relationship-why = A reasoner treats „is“ as an ordinary relation and draws nothing from it; subclass, type or sameAs carry the meaning that was intended.

rule-modeling-unconnected = Unconnected element
rule-modeling-unconnected-description = A class or property that no axiom relates to anything.
rule-modeling-unconnected-why = An element nothing relates to adds nothing a reasoner can use and is easily overlooked; often it was left over or forgotten.

rule-modeling-wrong-inverse = Wrong inverse
rule-modeling-wrong-inverse-description = Inverse properties whose domain and range do not match.
rule-modeling-wrong-inverse-why = Inverse properties swap domain and range; when they do not match, the reasoner puts individuals into the wrong classes.

rule-modeling-class-cycle = Cycle in the class hierarchy
rule-modeling-class-cycle-description = Classes that are subclasses of each other.
rule-modeling-class-cycle-why = Classes that are subclasses of each other are equivalent, which is rarely meant; the hierarchy no longer says which is more general.

rule-modeling-merged-concepts = Merged concepts
rule-modeling-merged-concepts-description = A class whose name joins concepts with „And“ or „Or“.
rule-modeling-merged-concepts-why = A class for „A and B“ or „A or B“ mixes two concepts; two classes, combined by intersection or union where needed, can each be reused.

rule-modeling-missing-disjointness = Missing disjointness
rule-modeling-missing-disjointness-description = An ontology with classes, but no disjointness axiom.
rule-modeling-missing-disjointness-why = Without disjointness the reasoner cannot notice an individual or class placed in categories that exclude each other, so many modeling errors stay hidden.

rule-modeling-missing-domain-range = Missing domain or range
rule-modeling-missing-domain-range-description = An object or data property without domain or range.
rule-modeling-missing-domain-range-why = Without domain and range the property says nothing about what it connects: a reasoner infers nothing from its use, and users may apply it to anything.

rule-modeling-equivalent-properties-missing = Equivalent properties not declared
rule-modeling-equivalent-properties-missing-description = Properties with the same name or label in different namespaces, not declared equivalent.
rule-modeling-equivalent-properties-missing-why = Two properties meant alike but not declared equivalent split the data: a query over one misses what was said with the other.

rule-modeling-missing-inverse = Missing inverse
rule-modeling-missing-inverse-description = An object property without inverse that is not symmetric.
rule-modeling-missing-inverse-why = Without an inverse the relation is named in one direction only; queries and readers going the other way have to spell it out themselves.

rule-modeling-multiple-domains = Several domains or ranges
rule-modeling-multiple-domains-description = A property with more than one domain or range axiom: they mean the intersection.
rule-modeling-multiple-domains-why = Several domain or range axioms mean their intersection, not their union: subject or object must belong to all the classes, which usually was not intended.

rule-modeling-misused-annotation = Misused annotation
rule-modeling-misused-annotation-description = A label longer than the comment, equal to it, or empty.
rule-modeling-misused-annotation-why = Label and comment have different jobs, a short name and an explanation; swapped, equal or empty texts leave readers without an explanation.

rule-modeling-miscellaneous-class = Miscellaneous class
rule-modeling-miscellaneous-class-description = A class for everything its siblings do not cover („Other…“, „Misc…“).
rule-modeling-miscellaneous-class-why = A catch-all class has no meaning of its own: it collects what does not fit elsewhere and changes meaning whenever its siblings change.

rule-modeling-naming-convention = Mixed naming conventions
rule-modeling-naming-convention-description = Entities of one ontology named after different conventions.
rule-modeling-naming-convention-why = Mixed conventions make names hard to guess and to read, and lead to near-duplicate entities.

rule-modeling-recursive-definition = Recursive definition
rule-modeling-recursive-definition-description = A class used in its own definition.
rule-modeling-recursive-definition-why = A class defined through itself gives the reasoner nothing to go on: the definition says less than it seems to.

rule-modeling-self-inverse = Inverse to itself
rule-modeling-self-inverse-description = A property defined as inverse of itself: it is symmetric.
rule-modeling-self-inverse-why = A property inverse to itself is symmetric; saying so directly is clearer and avoids misreading it as an oversight.

rule-modeling-inverse-of-symmetric = Inverse of a symmetric property
rule-modeling-inverse-of-symmetric-description = A symmetric property with an inverse.
rule-modeling-inverse-of-symmetric-why = A symmetric property is its own inverse, so a declared inverse becomes equivalent to it, which is rarely meant.

rule-modeling-wrong-equivalent-properties = Wrong equivalent properties
rule-modeling-wrong-equivalent-properties-description = Equivalent properties with different domains or ranges.
rule-modeling-wrong-equivalent-properties-why = Equivalent properties share their domains and ranges; when these differ, the reasoner puts individuals into the classes of both.

rule-modeling-wrong-symmetric = Wrong symmetric property
rule-modeling-wrong-symmetric-description = A symmetric property whose domain and range differ.
rule-modeling-wrong-symmetric-why = Each statement of a symmetric property also holds the other way round, so subject and object must fit both domain and range; otherwise the reasoner puts them into both classes.

rule-modeling-wrong-transitive = Wrong transitive property
rule-modeling-wrong-transitive-description = A transitive property whose domain and range differ.
rule-modeling-wrong-transitive-why = A transitive property links a subject to objects further along the chain; with differing domain and range the reasoner infers wrong class memberships.

rule-modeling-equivalent-classes-missing = Equivalent classes not declared
rule-modeling-equivalent-classes-missing-description = Classes with the same label in different namespaces, not declared equivalent.
rule-modeling-equivalent-classes-missing-why = Classes meant alike in different namespaces but not declared equivalent split the data: a query over one misses the individuals of the other.

rule-modeling-same-label = Same label
rule-modeling-same-label-description = Several classes with the same label in one language, not declared equivalent.
rule-modeling-same-label-why = Classes with the same label cannot be told apart by people: in lists, search results and documentation they look the same.

rule-modeling-single-property-chain = Chain of one property
rule-modeling-single-property-chain-description = A property chain with just one property.
rule-modeling-single-property-chain-why = A chain of one property only says that it is a subproperty of the other; a SubPropertyOf axiom says that plainly.

rule-modeling-iri-file-extension = File extension in the ontology IRI
rule-modeling-iri-file-extension-description = An ontology IRI that ends with a file extension like .owl.
rule-modeling-iri-file-extension-why = The IRI names the ontology, not a file in one format; with an extension it breaks when format or place changes, and the server cannot offer other formats.

rule-modeling-not-on-web = Ontology not on the web
rule-modeling-not-on-web-description = The ontology IRI returns neither the ontology nor its documentation.
rule-modeling-not-on-web-why = Others cannot look the ontology up at its IRI: tools resolving imports and readers following links find nothing.

rule-modeling-namespace-hijacking = Namespace hijacking
rule-modeling-namespace-hijacking-description = A term in the namespace of another ontology that this ontology does not define.
rule-modeling-namespace-hijacking-why = A term in another ontology's namespace looks like part of that ontology, though it does not define it; others may rely on a meaning it never had.
