---
title: "Problems"
description: "Every problem Noesis finds in ontologies, by group."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Noesis checks your ontologies while you work and lists what it finds in the Problems tool window. Each kind of problem has a rule, and most rules can be turned off or get another severity.

## Syntax

| Problem | Severity | What it finds |
| --- | --- | --- |
| [Syntax error](./syntax-parse-error/) | Error | A block of a source text that does not parse, or a file that does not load. |
| [Duplicate statement](./syntax-duplicate-statement/) | Warning | A Turtle statement or RDF/XML node element with the same text and bindings as an earlier one. Both read as the same triples, except that a blank node without a label is a fresh one in each: the second may make another anonymous individual. |

## Imports

| Problem | Severity | What it finds |
| --- | --- | --- |
| [Unresolved import](./import-unresolved/) | Error | An import that neither a catalog, a project file nor the web resolves. |
| [Unused import](./import-unused/) | Warning | An import none of whose entities the ontology uses. |

## Prefixes

| Problem | Severity | What it finds |
| --- | --- | --- |
| [Unused prefix](./prefix-unused/) | Warning | A prefix no IRI of the document starts with. |
| [Duplicate namespace](./prefix-duplicate-namespace/) | Warning | Two prefixes of a document with the same namespace. |
| [Prefix of an unresolved import](./prefix-from-unresolved-import/) | Weak warning | A prefix for the namespace of an import that does not resolve. |

## Literals

| Problem | Severity | What it finds |
| --- | --- | --- |
| [Text without language](./literal-no-language/) | Weak warning | A literal of a text property (label, comment, definition) without language tag. |
| [Label missing in a language](./label-missing-language/) | Info | An entity with labels, but none in one of the project's content languages. |

## Entities

| Problem | Severity | What it finds |
| --- | --- | --- |
| [Undeclared entity](./owl-undeclared-entity/) | Warning | An entity used, but declared nowhere in the import closure. |
| [Deprecated entity in use](./owl-deprecated-usage/) | Warning | An entity marked owl:deprecated used in an axiom. |
| [Punning](./owl-punning/) | Weak warning | One IRI declared as entities of several kinds. |

## Metadata

| Problem | Severity | What it finds |
| --- | --- | --- |
| [Version mismatch](./meta-version-mismatch/) | Warning | owl:versionInfo does not match the version in the version IRI. |
| [No license](./meta-no-license/) | Weak warning | The ontology declares no license. |
| [Missing label](./annotation-missing-label/) | Info | A class or property without label. |
| [Missing comment](./annotation-missing-comment/) | Info | A class or property without comment or definition. |

## Catalogs

| Problem | Severity | What it finds |
| --- | --- | --- |
| [Missing catalog target](./catalog-target-missing/) | Error | A catalog entry whose file does not exist. |
| [Missing rewrite folder](./catalog-rewrite-target-missing/) | Warning | A rewrite rule whose folder does not exist. |
| [No local copy](./catalog-no-local-copy/) | Weak warning | An import resolved only from the web. |
| [Shadowed catalog entry](./catalog-shadowed/) | Weak warning | A catalog entry an earlier one makes unused. |

## Project

| Problem | Severity | What it finds |
| --- | --- | --- |
| [Duplicate ontology IRI](./project-duplicate-ontology-iri/) | Error | Several project files with the same ontology IRI. |
| [Duplicate version IRI](./project-duplicate-version-iri/) | Warning | Several project files with the same version IRI. |
| [Duplicate catalog entry](./project-catalog-duplicate/) | Error | Two entries of one catalog map the same IRI to different files. |
| [Repeated catalog entry](./project-catalog-repeated/) | Warning | Two entries of one catalog map the same IRI to the same file; the later one has no effect. |
| [Conflicting catalogs](./project-catalog-conflict/) | Error | Two catalogs map the same IRI to different files. |
| [Catalog target with other IRI](./project-catalog-iri-mismatch/) | Error | A catalog maps an IRI to a file that declares another ontology IRI. |
| [Import cycle](./project-import-cycle/) | Warning | Ontologies that import each other, or one that imports itself. |
| [No ontology IRI](./project-missing-ontology-iri/) | Warning | A project file without owl:Ontology or without ontology IRI. |
| [Unreadable file](./project-unreadable/) | Error | A project file that cannot be read. |
| [Invalid setting](./settings-invalid/) | Warning | A settings file that does not read, or a value that does not fit its option; the value does not count, and the one of the layer before or the default does. |
| [Unknown setting](./settings-unknown/) | Weak warning | A key in a settings file that no option has, often a typo, or a settings file written by a newer Noesis. |
| [Duplicate annotation](./project-duplicate-annotation/) | Weak warning | The same annotation in several ontologies of the closure. |
| [Several values of a functional annotation](./project-functional-annotation/) | Warning | An entity with several labels in one language. |

## Commands

| Problem | Severity | What it finds |
| --- | --- | --- |
| [Invalid change](./command-invalid/) | Error | A change that was rejected because it is not valid. |
| [Read-only document](./command-read-only/) | Error | A change of a document that is read-only. |
| [Conflicting change](./command-conflict/) | Error | A change planned on an older revision that conflicts with the current one. |

## Modeling (OOPS!)

| Problem | Severity | What it finds |
| --- | --- | --- |
| [Synonyms as classes](./modeling-synonym-classes/) | Info | Named classes of one namespace declared equivalent: probably synonyms of one concept. |
| [Relationship “is”](./modeling-is-relationship/) | Warning | An object property named “is” instead of subclass, type or sameAs. |
| [Unconnected element](./modeling-unconnected/) | Info | A class or property that no axiom relates to anything. |
| [Wrong inverse](./modeling-wrong-inverse/) | Warning | Inverse properties whose domain and range do not match. |
| [Cycle in the class hierarchy](./modeling-class-cycle/) | Warning | Classes that are subclasses of each other. |
| [Merged concepts](./modeling-merged-concepts/) | Info | A class whose name joins concepts with “And” or “Or”. |
| [Missing disjointness](./modeling-missing-disjointness/) | Weak warning | An ontology with classes, but no disjointness axiom. |
| [Missing domain or range](./modeling-missing-domain-range/) | Weak warning | An object or data property without domain or range. |
| [Equivalent properties not declared](./modeling-equivalent-properties-missing/) | Weak warning | Properties with the same name or label in different namespaces, not declared equivalent. |
| [Missing inverse](./modeling-missing-inverse/) | Info | An object property without inverse that is not symmetric. |
| [Several domains or ranges](./modeling-multiple-domains/) | Warning | A property with more than one domain or range axiom: they mean the intersection. |
| [Misused annotation](./modeling-misused-annotation/) | Info | A label longer than the comment, equal to it, or empty, or an only label that reads like a description. |
| [Miscellaneous class](./modeling-miscellaneous-class/) | Info | A class for everything its siblings do not cover (“Other…”, “Misc…”). |
| [Mixed naming conventions](./modeling-naming-convention/) | Info | Entities of one ontology named after different conventions. |
| [Recursive definition](./modeling-recursive-definition/) | Weak warning | A class used in its own definition. |
| [Inverse to itself](./modeling-self-inverse/) | Weak warning | A property defined as inverse of itself: it is symmetric. |
| [Inverse of a symmetric property](./modeling-inverse-of-symmetric/) | Weak warning | A symmetric property with an inverse. |
| [Wrong equivalent properties](./modeling-wrong-equivalent-properties/) | Warning | Equivalent properties with different domains or ranges. |
| [Wrong symmetric property](./modeling-wrong-symmetric/) | Warning | A symmetric property whose domain and range differ. |
| [Wrong transitive property](./modeling-wrong-transitive/) | Warning | A transitive property whose domain and range differ. |
| [Equivalent classes not declared](./modeling-equivalent-classes-missing/) | Weak warning | Classes with the same label in different namespaces, not declared equivalent. |
| [Same label](./modeling-same-label/) | Info | Several classes with the same label in one language, not declared equivalent. |
| [Chain of one property](./modeling-single-property-chain/) | Info | A property chain with just one property. |
| [File extension in the ontology IRI](./modeling-iri-file-extension/) | Info | An ontology IRI that ends with a file extension like .owl. |
| [Ontology not on the web](./modeling-not-on-web/) | Warning | The ontology IRI returns neither the ontology nor its documentation. |
| [Namespace hijacking](./modeling-namespace-hijacking/) | Warning | A term in the namespace of another ontology that this ontology does not define. |

## Language

| Problem | Severity | What it finds |
| --- | --- | --- |
| [Beyond the target](./project-profile-exceeded/) | Warning | An axiom that uses more than the target of its ontology or imports closure allows (a profile or a description logic name). |
| [Outside OWL 2 DL](./owl-profile-violation/) | Warning | An axiom, or a use of an IRI, that OWL 2 DL does not allow. |
| [Unusable target](./project-target-unusable/) | Weak warning | The project settings set a target for a file the project does not have (renamed or deleted outside Noesis), or one that is no profile or description logic name. |
| [Language check failed](./project-language-check-failed/) | Error | A check of OWL 2 DL or of a profile target could not be computed because of an internal error; its findings may be missing until the next change. |
