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
kind-a = { $kind ->
    [Class] a class
    [ObjectProperty] an object property
    [DataProperty] a data property
    [AnnotationProperty] an annotation property
    [NamedIndividual] an individual
   *[Datatype] a datatype
    }
kind-plural-title = { $kind ->
    [Class] Classes
    [ObjectProperty] Object Properties
    [DataProperty] Data Properties
    [AnnotationProperty] Annotation Properties
    [NamedIndividual] Individuals
   *[Datatype] Datatypes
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
problem-duplicate-ontology-iri = { $file } has the same ontology IRI as another project file: { $iris }
problem-duplicate-version-iri = { $file } has the same version IRI as another project file: { $iris }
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
problem-describing-label = The only label “{ $label }” reads like a description
problem-naming-convention = { $entities } { $count ->
    [one] is
   *[other] are
    } not named in { $majority } like the others
problem-values-without-language = { $entity } has { $count } values without a language tag of { $property }
problem-values-in-language = { $entity } has { $count } values @{ $language } of { $property }
problem-duplicate-annotation = The same annotation of { $entity } is in { $count } ontologies
problem-missing-ontology-iri = { $file } has no ontology IRI
problem-missing-disjointness = The ontology has no disjointness axioms
problem-iri-file-extension = The ontology IRI ends with a file extension
problem-not-on-web = { $iri } serves neither RDF nor HTML
problem-import-unresolved = The import { $import } does not resolve
problem-no-local-copy = The import { $import } of { $importers } resolves only from the web
problem-catalog-repeated = { $iri } is mapped again to the same file as in line { $line }
problem-catalog-mapped-twice = { $iri } is mapped to different targets
problem-catalog-iri-mismatch = The catalog maps { $iri } to { $file }, which declares { $declared }
problem-catalog-iri-case = The catalog maps { $iri } to { $file }, which declares { $declared }. The IRIs differ only in case.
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
problem-command-conflict = “{ $command }” was not applied: { $why }
problem-change-conflict = The change was not applied: { $why }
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
detail-target-unusable = { $why }. Set the target again in the metrics of the ontology or on the page “Project” of the settings, or remove it.
target-no-file = the project has no such file
target-no-name = “{ $text }” is no profile or description logic name: { $why }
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
fix-keep-value = { $language ->
    [en] Delete all English labels except { $value }
    [de] Delete all German labels except { $value }
    [untagged] Delete all labels without a language tag except { $value }
   *[other] Delete all labels tagged “{ $language }” except { $value }
    }
fix-make-comment = Make { $value } a Comment
fix-make-comment-and-label = { $language ->
    [untagged] Make { $value } a Comment and Set Label “{ $label }”
   *[other] Make { $value } a Comment and Set Label “{ $label }”@{ $language }
    }
value-quoted = “{ $value }”
value-of-type = “{ $value }” ({ $type })
fix-loses-annotations = { $count ->
    [one] With it, this annotation is lost: { $annotations }
   *[other] With it, { $count } annotations are lost: { $annotations }
}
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
fix-remove-target = Remove Target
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

rule-modeling-is-relationship = Relationship “is”
rule-modeling-is-relationship-description = An object property named “is” instead of subclass, type or sameAs.
rule-modeling-is-relationship-why = A reasoner treats “is” as an ordinary relation and draws nothing from it; subclass, type or sameAs carry the meaning that was intended.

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
rule-modeling-merged-concepts-description = A class whose name joins concepts with “And” or “Or”.
rule-modeling-merged-concepts-why = A class for “A and B” or “A or B” mixes two concepts; two classes, combined by intersection or union where needed, can each be reused.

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
rule-modeling-misused-annotation-description = A label longer than the comment, equal to it, or empty, or a sole label that reads like a description.
rule-modeling-misused-annotation-why = Label and comment have different jobs, a short name and an explanation; swapped, equal or empty texts leave readers without an explanation, and a description as the only label leaves them without a name.

rule-modeling-miscellaneous-class = Miscellaneous class
rule-modeling-miscellaneous-class-description = A class for everything its siblings do not cover (“Other…”, “Misc…”).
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

## Fields: why an input is not taken

field-document-gone = The document is no longer loaded
field-row-gone = The row no longer exists
field-takes-text = This field takes a text
field-takes-annotation = This field takes an annotation
field-takes-prefix = This field takes a prefix
field-property-unknown = Type the property as prefixed name or <IRI>; the prefix is not known
field-no-language-tag = { $tag } is no language tag (BCP 47)
field-datatype-not-absolute = { $datatype } is no absolute IRI
field-anonymous = Anonymous individuals cannot be typed in
field-anonymous-type = An anonymous individual has no value type
field-iri-invalid = { $text } is no valid IRI; type it as <IRI> or as prefixed name
field-type-iri = Type the IRI as prefixed name or <IRI>
field-not-in-place = This row cannot be edited in place
field-type-absolute-iri = Type an absolute IRI
field-annotation-gone = The annotation no longer exists
field-nesting = Annotations nest at most three deep
check-no-current-ontology = No working ontology; choose one in the status bar
field-group-closed = Nothing can be added to this group
field-no-characteristic = Not a characteristic
field-nothing-to-add = Nothing can be added here
field-type-prefix = Type a prefix name
field-prefix-exists = Prefix { $prefix } already exists; edit its row
field-prefix-invalid = { $name } is no prefix name
field-namespace-reserved = XML reserves this namespace for its own prefix

## Undo steps: what they did

undo-delete-row = Delete
undo-edit = Edit { $name }
undo-edit-import = Edit Import { $iri }
undo-delete-annotation = Delete Annotation
undo-edit-annotation = Edit Annotation
undo-add-annotation = Add Annotation
undo-add-to = Add { $name } to { $entity }
undo-make-characteristic = Make { $entity } { $characteristic }
undo-unmake-characteristic = Make { $entity } Not { $characteristic }
undo-add = Add { $name }
undo-add-import = Add Import { $iri }
undo-add-general-class-axiom = Add General Class Axiom
undo-edit-ontology-iri = Edit Ontology IRI
undo-edit-version-iri = Edit Version IRI
undo-delete-prefix = Delete Prefix { $prefix }
undo-edit-prefix = Edit Prefix { $prefix }
undo-add-prefix = Add Prefix { $prefix }
error-axioms-there = { $file } has { $count ->
    [one] the axiom
   *[other] these axioms
    } already
undo-copy-axioms = Copy { $count ->
    [one] Axiom
   *[other] { $count } Axioms
    } to { $file }
undo-move-annotation = Move Annotation
undo-move-import = Move Import
undo-move-general-class-axiom = Move General Class Axiom
undo-move-prefix = Move Prefix
undo-move = Move

## Checks before a change

check-settings-namespace = The namespace { $namespace } of the settings names no known prefix
check-read-only = { $file } is read-only
check-no-namespace = { $file } has no IRI and no default prefix; give the full IRI
check-name-missing = Enter a name
check-entity-exists = { $entity } already exists in { $file }
check-entity-numbered = { $entity } already exists in { $file }; the new one becomes { $new }
check-no-first-id = The settings name no first ID for { $file }
check-range-full = No number is left in your range { $range }
check-range-unread = Your range of numbers cannot be read; check the settings
check-digits-used-up = No number is left after { $last }; the first ID needs more digits
check-target-unclear = { $name } in the settings names no single loaded ontology; choose one
check-name-lost = The name is not kept: labels are off
check-no-creator = No creator is added: your settings have no IRI for you
error-no-time = { $time } is no time in UTC
check-punning = { $entity } is already { kind-a } in { $file } (punning)
error-parent-kind = { $parent } is not { kind-a } and cannot be the parent
check-iri-not-absolute = The IRI is not an absolute IRI
check-namespace-not-absolute = The namespace { $namespace } is not an absolute IRI
check-name-characters = The name has characters an IRI does not take
error-nothing-to-make = Nothing to make
undo-new-entity = New { kind-title } { $entity }
error-ontology-not-editable = The ontology cannot be changed
error-declared-already = The ontology declares it already
undo-declare = Declare { $entity } in { $file }
error-axiom-gone = An axiom is gone
check-ontology-iri-stays = The ontology IRI belongs to its document and cannot move
check-import-cycle = Importing { $name } into { $file } closes an import cycle
check-not-importable = { $name } has no ontology IRI and cannot be imported; entities it declares stay undeclared in { $file }
check-nothing-to-move = Nothing to move: the axioms are in { $file } already
undo-move-axioms = Move { $count ->
    [one] Axiom
   *[other] { $count } Axioms
    } to { $file }
check-read-only-stays = { $file } is read-only; its { $count ->
    [one] { $count } axiom
   *[other] { $count } axioms
    } stay
check-nothing-to-delete-entities = Nothing to delete in an editable ontology
undo-delete-entity = Delete { kind-title } { $entity }
undo-delete = Delete { $name }
undo-delete-entities = Delete { $count } Entities
error-no-hierarchy = { kind-plural-title } have no hierarchy
error-below-itself = { $entity } cannot go below itself or one of its descendants
error-other-kind = { $entity } is not { kind-a }
error-below-in-read-only = { $entity } is below { $parent } in the read-only { $file }
error-below-by-other-axiom = { $entity } is below { $parent } through another axiom (an equivalence or intersection); edit it in its view
error-below-already = { $entity } is below { $parent } already
error-current-read-only = The working ontology { $file } is read-only
error-nothing-changes = Nothing changes
undo-one = { $name }
undo-entities = { $count } Entities
undo-add-under = Add { $what } under { $parent }
undo-move-under = Move { $what } under { $parent }
undo-move-to-top = Move { $what } to the Top Level
check-name-separator = A name has no / or \
check-folder-outside = The folder is not in the project
check-file-exists = { $file } exists already
check-still-open = { $file } is still open though its file is gone; save it or close its tab
check-ontology-iri-not-absolute = The ontology IRI is not an absolute IRI
error-new-file-not-written = Cannot write the new { $format } file: { $why }
undo-new-file = New { $what ->
    [Ontology] Ontology
    [Folder] Folder
    [Catalog] Catalog
   *[File] File
    } { $name }
check-gone = { $file } is gone
check-outside = { $file } is not in the project
check-nothing-to-delete = Nothing to delete
names-more = { $count } more

## What deleting files means

note-unsaved-lost = Its unsaved changes are lost.
note-current-ontology = It is the working ontology; there will be none.
note-declares = It declares { $count ->
    [one] { $count } entity
   *[other] { $count } entities
    }.
note-become-undeclared = { $count } declared only here { $count ->
    [one] is
   *[other] are
    } still used in other files and become undeclared: { $names }.
note-imported = { $files } { $count ->
    [one] imports
   *[other] import
    } it ({ $iri }); the import will be resolved anew, from the web or not at all.
note-catalog-unused = No import of the project resolves through it now.
note-imports-affected = { $count ->
    [one] { $count } import
   *[other] { $count } imports
    } in { $files ->
    [one] { $files } ontology
   *[other] { $files } ontologies
    } { $count ->
    [one] depends on it. Noesis will try to resolve it again after deletion.
   *[other] depend on it. Noesis will try to resolve them again after deletion.
    }
note-catalog-used = The import of { $iri } in { $files } resolves through it; it will be resolved anew, from another catalog, the web or not at all.
note-project-settings = These are the project settings: name, content languages, rendering and the rules for new entities go back to their defaults.
note-holds = It holds { $count ->
    [one] { $count } file
   *[other] { $count } files
    }.
note-of-file = { $file }: { $note }
note-gone-stays-open = { $file }: Its file is gone already; it stays open, unsaved.
note-nothing-depends = No other file depends on it.
check-cannot-keep = Holds a link or a name that is not UTF-8, which cannot be kept for undo; delete it outside Noesis
check-too-large = More than 64 MB: too large to keep for undo; delete it outside Noesis
undo-delete-files = Delete { $count } Files

## Steps on files that fail

error-link-not-kept = { $file } is a link, which cannot be kept for undo
error-name-not-kept = { $file } holds { $name }, whose name cannot be kept for undo
error-in-trash = { $file } is in the trash; it comes back as a whole
error-trash-missing = { $file } is in the trash, which is not at hand
error-gone-from-trash = { $file } is no longer in the trash
error-not-restored = Cannot take { $file } back from the trash: { $why }
error-trash-refused = The trash refused { $file }, and without undo it would be gone for good; it stays ({ $why })
error-trash-untracked = { $file } went to the trash, but the trash cannot say where; the other files were put back, take it back from the trash yourself ({ $why })
error-trash-refused-too-large = { $file }: the trash refused, and it is too large to keep for undo
error-too-large-to-keep = { $file } is too large to keep for undo
undo-merge = Merge External Changes

## Tasks: titles, steps and failures

task-load = Load { $file }
task-fetch = Fetch { $iri }
task-step-of = { $step } · { $ended } of { $count }

## Errors

error-tasks = cannot start the task manager: { $why }
error-stopped = the core has stopped
error-cancelled = cancelled
error-source-mapping = the source text of { $doc } could not be prepared: { $why }
error-reload = reloading failed: { $why }
error-no-project = no project is open
error-no-project-settings = a project opened as a single file has no project settings
error-settings = settings: { $why }
error-already-open = a project is open already
error-unsaved-changes = { $count ->
    [one] { $count } document has
   *[other] { $count } documents have
    } unsaved changes
error-not-loaded = { $file } is not loaded
error-unknown-entity = no loaded document mentions <{ $iri }>
error-unknown-task = task { $id } does not exist or cannot be cancelled
error-syntax = { $file } has a syntax error in line { $line }; fix it first
error-not-writable = { $file } cannot be written as { $format }: { $why }
error-encoding = { $file } is stored as { $encoding }; Noesis only writes UTF-8 and US-ASCII
error-read-only = { $file } is read-only
error-rows-in-own-order = Rows move only while they show in the order of the document.
error-io = { $file }: { $why }
system-not-found = it does not exist
system-denied = access is denied
system-unreachable = the drive or network folder cannot be reached
system-in-use = another program is using it
system-full = there is no space left
system-read-only = the drive is read-only
system-no-folder = it is not a folder
error-outside-project = { $file } is not inside the project folder
error-not-found = { $file } does not exist
error-not-utf8 = { $file } is not UTF-8 text
error-binary = { $file } is a binary file
error-too-large = { $file } has { $size } bytes, more than the text tab opens
error-no-project-path = { $link } is not a relative path to a file of the project
error-link-to-folder = { $link } leads to a folder. Only files can be opened here.
error-no-image = { $file } is not an image Noesis can show (PNG, JPEG, GIF, WebP or SVG)
error-image-too-large = { $file } is larger than 10 MB
error-markdown-too-large = This document is too large to render. You can still edit the source text.
error-rollback = { $why }; not put back: { $files }
error-changed-on-disk = { $file } changed on disk
error-exists = { $file } exists already
error-preview-changed = Changed since the preview; look again
error-missing-declarations = { $format } needs declarations of { $iris }
error-open = Cannot open { $file }: { $why }
error-no-cache-folder = There is no cache folder; give one
error-settings-newer = { $file } is of version { $version }, written by a newer Noesis; it is not changed

## Why a file is not saved

save-unknown = { $doc } does not exist
save-rewrite = saving { $doc } rewrites its { $format } file in a new layout; this needs a confirmation
save-encoding = { $doc } is stored as { $encoding }; Noesis only saves UTF-8 and US-ASCII
save-character = { $file } declares { $encoding }, which cannot hold "{ $character }"; declare UTF-8 or leave the character out
save-changed = { $file } was changed by another program
save-deleted = { $file } was deleted or moved by another program
save-io = cannot save { $file }: { $why }
save-no-writer = { $format } documents are saved from their source text, not rewritten
save-writer-failed = Horned-OWL cannot write the document as { $format }: { $why }
save-malformed = { $component } cannot be saved as { $format } ({ $why }); correct or delete it
save-lost = { $format } cannot hold { $components }
save-unreadable = the { $format } written does not read back: { $why }

## Why the core refuses a change

refused-invalid = invalid: { $why }
refused-read-only = { $doc } is read-only ({ $reasons })
refused-read-only-documents = read-only: { $documents }
read-only-reason = { $reason ->
    [OutsideProject] outside the project
    [WriteProtected] write-protected
   *[LockedBySetting] locked by a setting
    }
refused-conflict = newer changes conflict with it ({ $changes })
refused-history = there are too many newer changes to rule out a conflict
refused-history-in = there are too many newer changes to rule out a conflict in { $files }
refused-revision = it is based on a state of the project that does not exist
refused-source-pending = the source text of { $doc } is still being mapped
conflict-entry = the entry in { $file } now reads “{ $entry }”
conflict-entries-removed = { $count ->
    [one] the entry was
   *[other] { $count } entries were
    } removed from { $file }
conflict-header = the header of { $file } now has the ontology IRI <{ $iri }>
conflict-header-version = the header of { $file } now has the ontology IRI <{ $iri }> and the version IRI <{ $version }>
conflict-header-none = the header of { $file } now has no ontology IRI
conflict-prefix = the prefix { $prefix } in { $file } now stands for <{ $namespace }>
conflict-prefix-removed = the prefix { $prefix } was removed from { $file }
conflict-text = the text of { $file } has changed
conflict-file-closed = its file is no longer open
conflict-more = { $count } more { $count ->
    [one] change
   *[other] changes
    }
invalid-no-document = no document { $doc }
invalid-no-component = no component { $id }
invalid-key-in-use = { $id } holds a component already
invalid-key-not-issued = { $id } was never issued
invalid-duplicate = an equal component exists as { $id }
invalid-several-ontology-ids = the document has an ontology id already ({ $id })
invalid-ontology-id-stays = { $id } is an ontology id and cannot be moved
invalid-same-document = { $id } is in the target document already
invalid-prefix-name = { $prefix } is not a valid prefix name
invalid-iri = <{ $iri }> is not an absolute IRI
invalid-not-writable = cannot write the change into the text of { $doc }: { $why }
invalid-no-source = { $doc } has no source text
invalid-input-language = input in the { $language } source text of { $doc } is not supported
invalid-text-edits = invalid text edits for { $doc }: { $why }
invalid-missing-declarations = { $format } needs declarations of { $iris } in { $doc }
invalid-declaration-used = { $format } needs the declarations of { $iris } that the change removes, in { $doc }
invalid-unknown-prefix = { $doc } declares no prefix { $prefix }
malformed-operands = { $construct } needs at least { $min } operands, found { $found }
malformed-version = a version IRI needs an ontology IRI
malformed-annotated = { $construct } cannot carry annotations of its own
text-syntax = the text has a syntax error in line { $line }
text-not-located = the component is not found in the text: { $why }
text-no-form = the component cannot be written in this syntax: { $why }
text-no-order = reordering needs Turtle or RDF/XML: { $format } writes in canonical order
text-needs-declaration = the frame of { $entity } needs its declaration
text-ambiguous-prefix = prefix { $prefix } is declared more than once
text-partial = the change touches only part of a nested structure: { $why }
text-check = the written text does not match the model: { $why }
text-reads-differently = RDF cannot hold these axioms as they are: { $components }; the text would read as: { $read }. Change the axioms, or keep them in a format that holds them (Functional Syntax, OWL/XML)
text-reads-nothing = nothing
text-changes-elsewhere = the change would make line { $line } read differently
text-used-elsewhere = { $entity } is used as { $kind ->
    [Class] a class
    [Datatype] a datatype
    [ObjectProperty] an object property
   *[DataProperty] a data property
    } in the frame in line { $line }; change that use first
input-revisions = the source texts are at { $sources }, the model at { $model }
input-edits = invalid text edits: { $why }
input-unreadable = the text does not read: { $why }
input-language = input in the { $language } source text is not supported
list-semicolon = { $first }; { $rest }
undo-map-source = Map Source Text
undo-external-change = External Change
undo-save = Save
task-read-input = Read Input in { $file }
undo-typing = Typing
error-decision-gone = The change waiting for a decision is gone
error-no-web-import = { $address } is no web import
error-file-step-gone = The step on files is gone
error-still-open = { $file } is still open although its file is gone; close its tab first
error-done-not-undoable = { $step } was done, but its project closed meanwhile: it cannot be undone
undo-set-current = Set Working Ontology
error-copy-only-web = Only an ontology from the web can be copied
error-catalog-outside = A catalog outside the project sends the import to the web
undo-copy-to-project = Copy { $name } to Project
task-refresh = Refresh { $address }
task-ask-servers = Ask for Newer Versions of { $count ->
        [one] a Web Import
       *[other] { $count } Web Imports
    }
error-offline-cached = Offline; the cached copy stays
task-copy = Copy { $what ->
    [Items] { $count ->
        [one] 1 Item
       *[other] { $count } Items
    }
   *[Files] { $count ->
        [one] 1 File
       *[other] { $count } Files
    }
    }
undo-close-project = Close { $name }
task-add-loaded = Add Loaded Ontologies to the Model
task-open = Open { $name }
task-reload = Reload { $name }
undo-close = Close
undo-settings-follow = Settings Follow Moved Files
error-settings-change-gone = The change of the settings is gone
error-merge-no-base = { $file } has no version read or written to merge with
task-merge = Merge { $name }
task-check = Check { $file }
error-unreadable = { $file } cannot be read: { $why }
error-merge-other-format = { $file } holds another format or encoding now; take the file or keep mine
task-compare = Compare { $file }
error-merge-stale = { $file } was saved or read again while merging; merge again
error-merge-unread = your text of { $file } has a syntax error in line { $line }, which merging would lose; fix or undo it first
error-merge-malformed = { $file } was not merged: the file holds { $component }, which is malformed ({ $why }); correct it there, or take the file
error-not-merged = Not merged: { $files }
task-save = Save { $file }
task-save-documents = Save { $count } Documents
error-no-hash = { $hash } is no hash of a file
error-no-findings = no findings
error-rule-set-here = “{ $rule }” is set in { $file }, the settings of this computer, which count over those of the project. Reset it there first.
error-no-rule = no rule { $rule }
error-no-problem = no diagnostic { $id }
undo-enable-rule = Enable Rule { $rule }
undo-disable-rule = Disable Rule { $rule }
undo-suppress = Suppress { $rule }
undo-unsuppress = Unsuppress { $rule }
undo-remove-targets = Remove Targets
undo-set-targets = Set Targets { $targets }
error-targets-with = Targets with { $why }
error-no-target = No profile or description logic name: { $why }
undo-change-setting = Change { $key }
undo-change-settings = Change Settings
suppression-place-file = Whole file
suppression-place-prefix = Prefix { $prefix }
suppression-place-default-prefix = Default prefix
suppression-place-import = Import { $ontology }
suppression-place-entity = { $entity }
suppression-place-ontology-iri = Ontology IRI
suppression-place-version-iri = Version IRI
suppression-place-ontology = Ontology
suppression-place-this-axiom = { $axiom }
suppression-place-in-axiom = { $entity } in { $axiom }
suppression-place-axiom = An axiom
suppression-place-other = { $place }
suppression-stale-rule = The rule does not exist
suppression-stale-file = The file does not exist any more
suppression-stale-place = This place does not exist any more
error-several-problems = { $id } names several problems
error-fix-only-jumps = the quick fix only jumps to a place
error-fix-changes-nothing = the quick fix changes nothing
error-no-construct = no construct { $letter }
error-window-closed = The window is closed
source-rdf-xml = RDF/XML is read-only in the source view; edit it in the structured editor, and the text follows
source-preparing = The source text is being prepared
error-editor-closed = The source editor is closed
source-stale = The editor text is older than the core's
source-edits-misfit = The edits do not fit the text
source-none = The document has no source text
source-collision = The text changed where you typed
source-keeps-changing = The text keeps changing
source-read-only = The document is read-only
source-mapping = The source text is being mapped; you can edit it once that is done
source-not-prepared = The source text could not be prepared: { $why }; the document cannot be changed
source-no-text = { $format } files have no source text in Noesis; they are written anew when saved

## The source view

task-index-entities = Index Entities
task-check-problems = Check Ontologies for Problems
task-index-model = Index the Model
task-check-model = Check the Model
task-collect-problems = Collect the Problems
task-check-targets = Check Language Targets
task-check-simple = Check Simple Properties and Declarations
task-check-web = Check Ontology IRIs on the Web
task-locate-problems = Locate Problems in Source Texts
task-find-residual = Find RDF Statements Without an Axiom
task-read = Read { $file }
task-index-axioms = Index Axioms of { $file } to Restore Open Rows
task-expressivity = Determine Expressivity of { $name }
task-expressivity-imports = Determine Expressivity of the Imports of { $name }
task-explain-language = Explain the Language of { $name }
task-map-sources = Map Source Texts
task-find-blocks = Find Blocks for Colors
error-core-shut-down = the core shut down
error-source-not-taken = the writer did not take the source text
error-source-unparsed = the source text does not parse
error-mapping-panicked = the mapping panicked
task-map-source = Map { $file }
error-task-not-ended = the task did not end
error-task-no-result = the task gave no result
error-task-result-taken = the task result was taken
error-no-user-settings = There are no user settings
error-no-user-settings-to-change = There are no user settings to change
error-setting-value = This is no value of { $key }
error-no-setting = Noesis has no setting { $key }
error-setting-layer = { $key } cannot be set on this layer
error-other-project = The project this was for is no longer open
error-choose-local-file = Choose a local ontology file
error-fix-needs-value = the quick fix needs a value
error-no-iri-nor-name = { $value } is neither an IRI nor a name with a known prefix
error-problem-no-place = The problem has no place
error-problem-unnamed-place = This problem has no place that can be named; suppress it in the file
detail-command = Command { $command }: { $why }
refused-stale = { $doc } changed since its file was read again

## Characteristics of properties

characteristic-functional = Functional
characteristic-inverse-functional = Inverse Functional
characteristic-transitive = Transitive
characteristic-symmetric = Symmetric
characteristic-asymmetric = Asymmetric
characteristic-reflexive = Reflexive
characteristic-irreflexive = Irreflexive
undo-delete-prefixes = Delete { $count } Prefixes
undo-change-value-types = { $count ->
    [one] Change Value Type
   *[other] Change { $count } Value Types
    }
undo-delete-rows = { $count ->
    [one] Delete Row
   *[other] Delete { $count } Rows
    }
undo-remove-declaration = Remove Declaration from { $name }
undo-delete-import = Delete Import <{ $iri }>

## Fields with an expression: why it does not read

entry-no-form = This group has no Manchester form to edit
entry-empty = Type an expression
entry-annotations = Annotations are not part of the expression; add them to the axiom
entry-other-frames = Type an expression without frames of other entities
entry-nothing = The text reads as nothing
entry-several = Type one expression; a list makes several axioms
entry-other-group = The text reads as an axiom of another group
entry-no-class-expression = Expected a class expression
entry-no-operator = Use 'SubClassOf' or 'EquivalentTo' between class expressions
entry-not-compound = A general class axiom needs compound class expressions
entry-syntax = Syntax error at { $token }
entry-incomplete = Syntax error: the expression is incomplete
entry-undefined-prefix = Undefined prefix { $prefix }

## Moving axioms out of a read-only document

check-read-only-move = { $name } is read-only; its axioms cannot move (copy them instead)

## What is wrong in a settings file

setting-unreadable = The settings file does not read: { $why }.
setting-no-utf8 = The settings file is no UTF-8 text; its values do not count.
setting-no-toml = The settings file is no valid TOML ({ $why }); its values do not count.
setting-newer = The settings file is of version { $version }, written by a newer Noesis; what this one knows counts, and it does not change the file.
setting-version = `version` must be a whole number from 1.
setting-documents = `documents` must be a table of documents.
setting-document = The entry of the document { $name } must be a table.
setting-level = { $key } cannot be set { $layer ->
    [Default] by default
    [User] in the user settings
    [Project] in the project settings
    [ProjectLocal] in the local project settings
   *[Document] for a single document
    }.
setting-none = Noesis has no setting { $key }.
setting-form = { $key } must be { $form }.
setting-entries = The entries of { $key } must be texts.
setting-entry = { $name } in { $key } must be { $form }.
setting-no-file = An entry of { $key } needs a `file`.
setting-second-file = A second entry of { $key } for { $file } does not count.
setting-relative-cache-folder = { $key } must be an absolute path; until it is, the cache folder of the user counts.
setting-no-name-source = { $entry } in { $key } names no source: `fragment`, `prefixed`, `iri`, or a property with an optional `@` and a language tag, `project`, `interface`, `system` or `*`.
setting-names-no-property = { $property } in { $key } names no annotation property: a full IRI, or a name like `rdfs:label` or `skos:definition`.
setting-no-language = { $tag } in { $key } is no language tag, like `en` or `de-CH`.
setting-no-namespace = { $namespace } in { $key } is no namespace: `ontology`, an absolute IRI, or a prefix like `ex:`.
setting-no-iri = { $iri } in { $key } is no absolute IRI, like `https://orcid.org/0000-0002-1825-0097`.
setting-no-first-id = { $text } in { $key } is no first ID, like `MFG_0000001`.
setting-no-range = { $text } in { $key } is no range, like `2000-2999`.
setting-no-kind = { $name } in { $key } is no kind of entity: `class`, `object_property`, `data_property`, `annotation_property`, `individual` or `datatype`.
setting-language-missing = Give a language tag, like `en` or `de-CH`.
setting-property-missing = Give the IRI of an annotation property.
setting-no-property = { $property } is no IRI of an annotation property.
setting-entry-nameless = An entry of { $key } has no name.
setting-entry-twice = { $name } is in { $key } twice.
setting-entry-empty = { $name } in { $key } has no value.
setting-no-rule = Noesis has no rule { $rule }.
setting-no-group = Noesis has no group of rules { $group }.
settings-without-project = These options belong to a project; no project is open.
settings-of-single-file = These options belong to a project folder; a project opened as a single file has none.
form-bool = true or false
form-int = a whole number from { $min } to { $max }{ $unit ->
    [Millis] {" "}(milliseconds)
   *[None] {""}
    }
form-choice = one of { $names } or { $last }
form-text = a text
form-texts = texts
form-text-list = a list of texts
form-table = a table
form-tables = an array of tables
form-rule = false, true or a severity ({ $names } or { $last })

## What the settings do

option-project-name-title = Project Name
option-project-name = The name the project shows. Without one, the name of its folder shows.
option-project-languages-title = Content Languages
option-project-languages = The languages of the project's content, in their order, as language tags (`en`, `de`). Without any, the languages of the system count.
option-project-exclude-title = Excluded Files
option-project-exclude = Files in the project folder that do not belong to the project. They can still be imported.
option-project-locked-title = Locked Files
option-project-locked = Documents that stay read-only: a file or folder relative to the project folder, or a folder name without `/`, which matches a folder of that name anywhere.
option-rendering-names-title = Sources of Names
option-rendering-names = Where the name of an entity comes from: the first source that gives one counts. Without entries, the default sources count; with them, an annotation property without a label shows its prefix too, e.g. `skos:definition`.
option-rendering-disambiguate-title = Tell Entities with the Same Name Apart
option-rendering-disambiguate = Entities with the same name show the name from the next source that tells them apart.
option-rendering-show-ambiguous-title = Show the Shared Name in Parentheses
option-rendering-show-ambiguous = Where entities were told apart, the name they share follows in parentheses.
option-new-entities-separator-title = Words in the IRI
option-new-entities-separator = How the words of the name of a new entity join in its IRI.
option-new-entities-separator-value-camel = Joined: CuttingTool
option-new-entities-separator-value-underscore = With Underscore: Cutting_Tool
option-new-entities-label-case-title = Label of a New Entity
option-new-entities-label-case = How the label is made from the name.
option-new-entities-label-case-value-title = Capitalized: Cutting Tool
option-new-entities-label-case-value-lower = Lowercase: cutting tool
option-new-entities-label-case-value-as-typed = As Typed
option-new-entities-label-title = Add a Label
option-new-entities-label = The name is also added as `rdfs:label`.
option-new-entities-label-language-title = Language of the Label
option-new-entities-label-language = A language tag such as `en`. Empty: the first content language of the project.
option-new-entities-creator-title = Add the Creator
option-new-entities-creator = New entities get `dcterms:creator` with your IRI.
option-new-entities-creator-iri-title = Your IRI
option-new-entities-creator-iri = An IRI that stands for you, such as your ORCID: `https://orcid.org/…`.
option-new-entities-created-title = Add the Creation Date
option-new-entities-created = New entities get `dcterms:created` with date and time in UTC.
option-new-entities-targets-title = Ontology by Kind
option-new-entities-targets = Where new entities of a kind go. Without an entry: the working ontology.
option-new-entities-iri-display-title = IRI in the Dialog
option-new-entities-iri-display = How the dialog for a new entity shows its IRI.
option-new-entities-iri-display-value-prefixed = With Prefix
option-new-entities-iri-display-value-full = In Full
option-new-entities-namespace-title = Namespace
option-new-entities-namespace = Where the IRIs of new entities begin: `ontology` (the IRI of the target ontology), an IRI, or a prefix with `:`.
option-new-entities-namespaces-title = Namespaces of Single Ontologies
option-new-entities-namespaces = The namespace of new entities for single ontologies, each by ontology IRI, file name, or name without extension; written as the namespace above.
option-new-entities-auto-id-title = Number New Entities
option-new-entities-auto-id = The IRI gets the next number instead of the name: the highest one in use plus one.
option-new-entities-first-id-title = First ID
option-new-entities-first-id = Such as `MFG_0000001`: the text before the number, its digits, and where counting starts.
option-new-entities-first-ids-title = First IDs of Single Ontologies
option-new-entities-first-ids = The first ID for single ontologies, each by ontology IRI, file name, or name without extension.
option-new-entities-id-range-title = My Numbers
option-new-entities-id-range = The numbers you give, such as `2000-2999`, so that people on separate branches never use the same one. Agree on the ranges in your team.
option-new-entities-name-case-title = First Letter by Kind
option-new-entities-name-case = How the name in the IRI begins. Without an entry, classes begin with a capital and all others with a small letter.
option-new-entities-name-case-value-upper = Uppercase
option-new-entities-name-case-value-lower = Lowercase
option-new-entities-name-case-value-as-typed = As Typed
option-new-entities-collision-title = If the Name Is Taken
option-new-entities-collision = What happens when an entity of the same kind has the IRI already.
option-new-entities-collision-value-block = Do Not Create
option-new-entities-collision-value-number = Add a Number: Tool2
option-diagnostics-user-rules-title = Use Personal Rule Settings
option-diagnostics-user-rules = Rules, groups and the allowed empty prefix as each user set them count in this project unless it decides itself; turned off, everyone finds the same problems.
option-diagnostics-rules-title = Rules
option-diagnostics-rules = Which rules check, and how serious their problems are.
option-diagnostics-groups-title = Groups of Rules
option-diagnostics-groups = A group turned off checks nothing.
option-diagnostics-allow-unused-empty-prefix-title = Allow an Unused Empty Prefix
option-diagnostics-allow-unused-empty-prefix = The empty prefix `:` is no problem when nothing uses it, whatever its namespace.
option-diagnostics-exclude-title = Unchecked Folders
option-diagnostics-exclude = Folders whose files are not checked, relative to the project folder; a name without `/` matches a folder of that name anywhere.
option-language-target-title = Language Targets
option-language-target = What an ontology and its imports closure should stay within: OWL 2 profiles (`EL`, `QL`, `RL`, `DL`) or a description logic name (`ALC`, `SROIQ(D)`), per file.
option-write-missing-declarations-title = Missing Declarations
option-write-missing-declarations = What happens when a document lacks declarations its format needs to keep what is written.
option-write-missing-declarations-value-ask = Ask Before Adding
option-write-missing-declarations-value-add = Add Without Asking
option-write-reads-differently-title = Axioms That RDF Reads Differently
option-write-reads-differently = What happens when Turtle or RDF/XML would read changed axioms back as other axioms, e.g. an equivalence of three classes as two of two classes.
option-write-reads-differently-value-reject = Refuse the Change
option-write-reads-differently-value-accept = Take Them as RDF Reads Them
option-write-read-back-title = Read Documents Back Before Writing
option-write-read-back = A document written anew (converted, or saved without its source text) is read back before it is written.
option-write-read-back-warning = Converted and newly written documents are not checked for losses or for text that does not read.
option-load-map-read-only-on-demand-title = Map Read-Only Imports on Demand
option-load-map-read-only-on-demand = Read-only imports are mapped to their text only once a view, a jump or a command needs them; until then their problems have no line and syntax errors are missing. Off, every document is mapped in the background after opening. Takes effect when the project is next opened or reloaded.
option-windows-unsaved-on-close-title = Unsaved Text on Closing
option-windows-unsaved-on-close = Who asks when a project window closes with its editor windows.
option-windows-unsaved-on-close-value-each-window = Every Window Asks
option-windows-unsaved-on-close-value-project-window = The Project Window Asks Once for All
option-appearance-theme-title = Color Theme
option-appearance-theme = The color theme of every window.
option-appearance-theme-value-system = Sync with System
option-appearance-theme-value-dark = Islands Dark
option-appearance-theme-value-light = Islands Light
option-appearance-animations-title = Show Animations
option-appearance-animations = Tabs, sections and progress bars move. Off, everything changes at once. If the system asks for reduced motion, nothing moves either way.
option-appearance-language-title = Language of the Interface
option-appearance-language = The content of ontologies is not translated; of several labels of an entity, one in this language shows before one in another language of the system. Where Noesis does not speak the language of the system, it speaks English.
option-appearance-language-value-system = Sync with System
option-appearance-language-value-en = English
option-appearance-language-value-de = Deutsch
option-editor-undo-depth-title = Undo Steps
option-editor-undo-depth = How many steps undo reaches back; 0 turns undo off. Fewer steps drop the oldest at once.
option-editor-undo-depth-unit = steps
option-editor-preview-on-select-title = Open the Preview Tab on Selection
option-editor-preview-on-select = A selection in a tool window opens the preview tab when none is open. Off, it opens only on request.
option-editor-wide-tables-title = Wide Tables
option-editor-wide-tables = How tables wider than the view show.
option-editor-wide-tables-value-scroll = Scroll Each Table
option-editor-wide-tables-value-wrap = Wrap to View Width
option-editor-wide-tables-value-whole = Scroll Whole View
option-editor-row-order-title = Order of Rows
option-editor-row-order = The order in which the views show rows. A move of a row changes its document, so rows move only in the order of the document.
option-editor-row-order-value-custom = Custom
option-editor-row-order-value-document = As in the Document
option-editor-annotation-order-title = Annotations First
option-editor-annotation-order = The properties whose annotations come first in the custom order, in this order; the others follow by name. A full IRI, or a name like `rdfs:label`.
option-editor-compact-empty-sections-title = Compact Empty Sections
option-editor-compact-empty-sections = Empty sections of the editor take less room: no imports in one line, empty groups without folding. Off, they show like the others.
option-editor-mark-declared-title = Mark Declared Entities
option-editor-mark-declared = The entity trees show entities declared in the working ontology in bold, those declared outside its imports closure in italics.
option-tasks-idle-title = Pause Background Work After Input
option-tasks-idle = How long checks and indexes wait after input before they go on.
option-cache-offline-title = Work Offline
option-cache-offline = No network access: web imports come from the cache only. Going online loads the web imports that are missing.
option-cache-max-age-days-title = Ask Servers Again After
option-cache-max-age-days = How long a cached web import is used without asking its server. With 0, every start of Noesis asks: the project opens from the cache, and what is newer loads afterwards.
option-cache-max-age-days-zero = at every start
option-cache-max-age-days-unit = days
option-cache-timeout-title = Time Limit for Servers
option-cache-timeout = How long a server of the web may take to answer, redirects included, and how long it may pause while it sends the content. The download itself may take longer.
option-cache-folder-title = Cache Folder
option-cache-folder = The folder of the cache of web imports, as an absolute path. Empty, it is the cache folder of the user.
option-files-show-cache-folder-title = Show the Cache Folder in the File Tree
option-files-show-cache-folder = Where the cache folder lies in the project folder, the Project tool window lists it like any other. Its files do not belong to the project either way.
option-save-on-focus-loss-title = Save When the Window Loses the Focus
option-save-on-focus-loss = Changed documents are saved when you switch to another window.
option-save-after-idle-title = Save After a Pause
option-save-after-idle = Changed documents are saved once nothing changed for a while.
option-save-idle-seconds-title = Length of the Pause
option-save-idle-seconds = How long nothing changes before changed documents are saved.
option-save-idle-seconds-unit = seconds
option-popups-hover-open-title = Open Popups After
option-popups-hover-open = How long the pointer rests on a reference before its popup opens.
option-popups-hover-close-title = Close Popups After
option-popups-hover-close = How long a popup stays after the pointer left it.
option-popups-tooltip-title = Show Tooltips After
option-popups-tooltip = How long the pointer rests on a control before its tooltip shows.
option-popups-problem-title-title = Show the Title of a Problem
option-popups-problem-title = The popup of a problem says what is wrong.
option-popups-problem-explanation-title = Show the Explanation of a Problem
option-popups-problem-explanation = The popup of a problem says why it is one. Off, the tooltip of its title still does.
option-popups-problem-fixes-title = Show the Quick Fixes of a Problem
option-popups-problem-fixes = The popup of a problem offers its quick fixes. Off, they show when you ask for them.
option-notifications-info-duration-title = Hide Notifications After
option-notifications-info-duration = How long a notification that asks for nothing stays.
option-editor-external-drop-title = Files Dropped from Outside the Project
option-editor-external-drop = What an ontology or catalog from outside the project does when dropped on the editor.
option-editor-external-drop-value-ask = Ask
option-editor-external-drop-value-copy-into-project = Copy into Project
option-editor-external-drop-value-open-as-project = Open as Project

## The pages of the settings

setting-unit-millis = ms
settings-group-editor = Editor
settings-group-ontologies = Ontologies
settings-group-tools = Tools
settings-page-appearance = Appearance
settings-page-editor-general = General
settings-page-rendering = Rendering
settings-page-new-entities = New Entities
settings-page-formatting = Formatting
settings-page-imports = Imports & Catalogs
settings-page-inspections = Inspections
settings-page-cache = Online & Cache
settings-page-languages = Languages
settings-page-project = Project
settings-section-popups = Popups and Notifications
settings-section-views = Tabs and Views
settings-section-order = Order
settings-section-saving = Saving
settings-section-editing = Editing
settings-section-iris = IRIs
settings-section-numbers = Numbers
settings-section-annotations = Annotations
settings-section-target = Target

## Groups of an entity: headings after Manchester keywords stay as they are

slot-equivalent-to = Equivalent To
slot-subclass-of = SubClass Of
slot-general-class-axioms = General Class Axioms
slot-disjoint-with = Disjoint With
slot-disjoint-union-of = Disjoint Union Of
slot-has-key = Has Key
slot-subproperty-of = SubProperty Of
slot-subproperty-chains = SubProperty Chains
slot-inverse-of = Inverse Of
slot-domains = Domains
slot-ranges = Ranges
slot-types = Types
slot-same-as = Same Individual As
slot-different-from = Different Individuals
slot-object-property-assertions = Object Property Assertions
slot-data-property-assertions = Data Property Assertions
slot-negative-object-property-assertions = Negative Object Property Assertions
slot-negative-data-property-assertions = Negative Data Property Assertions
group-of-kind = { $group } ({ kind-title })
section-declarations = Declarations
section-annotations = Annotations
section-characteristics = Characteristics
section-description = Description
section-usages = Usages
name-from-property-tag = From { $property }@{ $tag }
name-from-property = From { $property }
name-from-fragment = From the IRI Fragment
name-from-default-prefix = From the Short Name with the Default Prefix
name-from-prefix = From the Short Name with Prefix { $prefix }:
name-from-iri = From the IRI
metric-axioms = Axioms
metric-logical-axioms = Logical Axioms
metric-classes = Classes
metric-object-properties = Object Properties
metric-data-properties = Data Properties
metric-annotation-properties = Annotation Properties
metric-individuals = Individuals
metric-datatypes = Datatypes
metric-imports-closure = Imports Closure
unresolved-none = No catalog entry, project file or cached copy
unresolved-catalog-target = Catalog entry in line { $line } points to a missing file: { $file }
unresolved-not-http = Neither a file nor an HTTP(S) IRI
unresolved-offline = Offline and not in the cache
unresolved-http = The server answered { $status }
error-check-panicked = The check stopped unexpectedly: { $why }

## Why a text does not take a change, load or parse

in-line = line { $line }: { $why }
place-block = the block in line { $line }
place-header = the ontology header
place-entry = an entry of a statement
form-rejected = { $component }: { $why }
form-rdf = Horned-OWL cannot write the component as RDF: { $why }
form-no-source = the document has no source text
form-no-source-in = { $format } has no source text
form-no-header = the text has no complete ontology header
form-n-triples-prefix = N-Triples has no prefixes
form-rdf-xml-prefix = prefix changes in RDF/XML are not written yet
form-no-rdf-element = the document has no rdf:RDF element with content
form-character = the character { $character } has no form in XML
form-element-name = <{ $iri }> has no qualified name for an XML element
part-line = line { $line }
part-move-with-input = a move together with input
part-other-group = the two items belong to different groups
part-other-place = the two items stand in different places
part-no-entry = { $item } is not an entry of its own
part-not-in-header = { $item } is not in the ontology header
part-empty-entry = an entry without content
part-text-after-objects = an entry with text after its objects
mismatch-rdf-xml-input = input in the RDF/XML source text is not supported
mismatch-no-rejected-statement = a rejected range is no statement of the text
mismatch-no-statement = no statement in line { $line }
mismatch-not-rdf-xml = not an RDF/XML text
mismatch-missing = not in the text: { $component }
mismatch-unknown = the text has a component the model has not: { $component }
mismatch-still-there = still in the text after removing: { $component }
edits-outside = edit { $range } does not fit the text
edits-out-of-order = edit { $range } overlaps the one before or is out of order
edits-not-composed = the edits do not compose
edit-in-character = edit range bound { $offset } is not on a character boundary
parser-grammar = the { $language } grammar does not fit the tree-sitter library: { $why }
parser-no-tree = the { $language } parser returned no tree
load-unknown-format = cannot tell the ontology format from the content or the file extension
load-parse = { $format }: { $why }
load-panic = the { $format } reader failed unexpectedly: { $why }
xml-no-root = the document has no root element
xml-before-root = content before the root element
xml-after-root = content after the root element
xml-root-cut = the root element is cut
xml-root-not-closed = the root element is not closed
xml-not-closed = the element is not closed
xml-end-tag = end tag without start tag
xml-text-in-rdf = text directly inside rdf:RDF
xml-declaration = misplaced declaration
xml-no-value = attribute without value
xml-no-quotes = attribute value without quotes
xml-value-not-closed = attribute value not closed
xml-less-than = { $sign } in an attribute value
xml-duplicate-attribute = duplicate attribute
xml-language = invalid language tag { $tag }
xml-undeclared-prefix = undeclared prefix { $prefix }
xml-character = the character { $character } is not allowed in XML
xml-ampersand = { $start } without { $end }
xml-character-reference = invalid character reference { $reference }
xml-entity = undefined entity { $reference }
catalog-root = the root element is not an OASIS { $expected } but { $name } in namespace { $namespace }
catalog-no-attribute = { $element } without the attribute { $attribute }
catalog-reference = { $reference } is no valid IRI reference
catalog-stale = the catalog entry is stale
name-at = { $problem } (at { $at })
name-empty = empty name
name-start = a name starts with AL or S
name-parentheses = only (D) may follow in parentheses
name-letter = not a letter of a description logic name
name-twice = a letter appears twice
trash-not-shown = the trash does not show what it took ({ $why })
trash-no-place = { $path } went to the trash, which did not say where
trash-several = { $path } came into the trash more than once meanwhile
trash-missing = { $path } is not in the trash after deleting it
trash-changed = the trash holds something else in its place, or it was changed there
trash-from-elsewhere = it came from { $path }
unfit-change = the change does not come out as TOML: { $why }
unfit-table = { $key } must be a table
unfit-tables = { $key } must be an array of tables
unfit-array = { $key } must be an array
unfit-lost-entry = { $key } lost an entry

## What the app says: the start, its windows and the system

app-step-core = Starting Core…
app-step-interface = Loading Interface…
app-layout-reset = Window Layout Was Reset
app-layout-not-saved = Cannot Save the Window Layout
app-window-closing = The Window Is Closing or Moving a Tab
app-no-tabs = No Tabs to Move
app-no-destination = The Destination Window Is Unavailable
app-draft-differs = The Destination Window Has a Different Unsaved Draft of This File
app-tab-not-taken = The Destination Window Did Not Accept the Tab
app-window-not-started = Its Window Did Not Start
app-no-web-link = not a web link: { $link }
app-cannot-open = Cannot open { $what }: { $why }
app-path-not-absolute = not an absolute path: { $path }
app-no-path = not a path: { $path }
app-path-gone = { $path } does not exist
app-no-log = the app has no log folder
