# acme-mfg

Ontology project of the fictitious ACME plant, the running example of Noesis. Open the folder in Noesis or Protégé;
imports resolve through `catalog-v001.xml`.

| Path | Content |
| --- | --- |
| `ontologies/mfg.ttl` | ACME Manufacturing Ontology (`https://w3id.org/acme/mfg`, version 2.3.0) |
| `ontologies/mfg-de.ttl` | German labels, imports `mfg` |
| `imports/` | local copies of imported ontologies and a second catalog |
| `docs/` | glossary and safety rules referenced from the ontology |
| `queries/` | SPARQL queries |

The project contains deliberate problems (an unresolved import, an undeclared class, a broken catalog mapping
and more); `expected-problems.tsv` lists them.
