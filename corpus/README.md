# Test corpus

Ontologies for parser, round-trip, diff and performance tests.

Rule: third-party files are never committed. `fetch.sh` downloads them from a pinned version, checks their SHA-256
and puts them under `fetched/` (ignored by Git). Committed are only our own files and one-off format conversions,
whose commands are listed below.

## Usage

```sh
just fetch        # group `small`: everything except GO (about 2 MB); used by CI
just fetch-all    # plus group `large`: two GO base releases and the import modules (about 400 MB); nightly runs
bash corpus/fetch.sh --verify [--all]   # check only, no network
```

`fetch.sh` is idempotent and also checks the committed files, so a file changed by an editor or by Git line-ending
conversion is caught. `.gitattributes` marks `corpus/**` as `-text`; Git never touches line endings or BOMs here.

`manifest.tsv` lists every corpus file (tab-separated):

| Column | Values |
| --- | --- |
| `path` | relative to `corpus/` |
| `format` | `rdfxml`, `turtle`, `manchester`, `functional`, `owlxml`, `catalog`, `text` |
| `expect` | `ok` or `parse-error` (deliberately broken files) |
| `source` | URL (downloaded), `local` (committed) or `copy:<path>` (copy of another corpus file) |
| `sha256` | checksum of the exact bytes |
| `license` | SPDX identifier |
| `group` | `small` or `large` |

After changing a committed corpus file, put its new checksum into `manifest.tsv`; `fetch.sh --verify` prints it.

## Files

| Path | Origin | Purpose | License |
| --- | --- | --- | --- |
| `fetched/pizza/pizza.owl` | [owlcs/pizza-ontology](https://github.com/owlcs/pizza-ontology) commit `dc48fca914` (Pizza 2.0.0, the last version that states its license) | small standard example, RDF/XML | CC BY 3.0 |
| `pizza/pizza.ttl`, `pizza/pizza.omn` | converted from `fetched/pizza/pizza.owl` (see below) | same ontology in Turtle and Manchester, Protégé style | CC BY 3.0 |
| `fetched/bfo/bfo-core.owl`, `bfo-core.ttl` | [BFO-ontology/BFO-2020](https://github.com/BFO-ontology/BFO-2020) tag `release-2024-01-29`, `src/owl/` | import target, read-only rules | CC BY 4.0 |
| `fetched/bfo/bfo-temporalized-relations.owl` | same tag, `src/owl/profiles/temporal extensions/temporalized relations/owl/`; target of the PURL `http://purl.obolibrary.org/obo/bfo/2020/bfo.owl` | import target of `acme-mfg` | CC BY 4.0 |
| `bfo/bfo-core.owx` | converted from `fetched/bfo/bfo-core.owl` (no OWL/XML upstream) | OWL/XML | CC BY 4.0 |
| `fetched/ro/ro.owl` | RO release `v2026-09-04`, `http://purl.obolibrary.org/obo/ro/releases/2026-09-04/ro.owl` | annotations, prefixes | CC0 1.0 |
| `fetched/go/go-base.owl` (large) | GO release `2026-08-05`, `http://purl.obolibrary.org/obo/go/releases/2026-08-05/go-base.owl` | size and performance | CC BY 4.0 |
| `fetched/go/go-base-2026-06-19.owl` (large) | previous GO release `2026-06-19`, `http://purl.obolibrary.org/obo/go/releases/2026-06-19/go-base.owl` | older version for the structural diff | CC BY 4.0 |
| `fetched/go/*_import.owl` (large) | [geneontology/go-ontology](https://github.com/geneontology/go-ontology) commit `87a0dc71dc` (last commit on 2026-08-05), `src/ontology/imports/` | import closure for the performance tests | CC BY 4.0 |
| `fetched/web/time.ttl`, `fetched/web/prov-o.ttl` | OWL-Time from [w3c/sdw-time](https://github.com/w3c/sdw-time) commit `213bbe9` (2025-09-01), `rdf/time.ttl`; PROV-O from `https://www.w3.org/ns/prov-o-20130430` | web imports of `acme-mfg`: the tests put them into a web cache under their IRIs (`noesis check`) | W3C-20150513 |
| `go/closure.ttl`, `go/catalog-v001.xml` | own | root ontology that imports GO base and all modules; the catalog maps them to `fetched/go/` | GPL-3.0-or-later |
| `acme-mfg/` | own | every flow of the application, with deliberate problems (`acme-mfg/expected-problems.tsv`) | GPL-3.0-or-later |
| `acme-mfg/imports/bfo-2020.owl`, `bfo-core.owl` | copies of the fetched BFO files, made by `fetch.sh` | local imports resolved via catalog | CC BY 4.0 |
| `edge-cases/{ttl,omn,ofn,owx,rdf}/` | own | comments, blank-node lists, reified axiom annotations, Unicode, CRLF, BOM, broken blocks | GPL-3.0-or-later |
| `settings/project/.noesis/`, `settings/user/` | own | settings files written by hand: every key in every TOML form, CRLF, invalid values | GPL-3.0-or-later |
| `diff/mfg-v2.ttl` | own, changed copy of `acme-mfg/ontologies/mfg.ttl` (changes listed in its header) | structural diff | GPL-3.0-or-later |

GO releases no longer carry `owl:imports` (`go-base` and `go-plus` were merged), hence the own root ontology. The
`2026-08-05` release declares the version IRI `…/releases/2026-07-26/go-base.owl`; that is upstream's doing.
Loaded through `go/catalog-v001.xml`, the OWL API counts 1,044,851 axioms in the closure (296,918 logical,
85,170 classes).

### Attribution

- Pizza ontology: Alan Rector, Chris Wroe, Matthew Horridge, Nick Drummond and Robert Stevens, University of
  Manchester, CC BY 3.0. `pizza/` contains format conversions of the original with the same logical axioms;
  `pizza.omn` has a few more declarations (see "Conversions").
- Basic Formal Ontology 2020, BFO-2020 project, CC BY 4.0. `bfo/bfo-core.owx` is a format conversion of the
  original; the content is unchanged.
- Gene Ontology, GO Consortium, CC BY 4.0. Relation Ontology, OBO Relations, CC0 1.0. Both only fetched.

## Conversions

Run once with [ROBOT](https://github.com/ontodev/robot) 1.9.11 (OWL API 4.5.29, BSD-3-Clause; not a project
dependency) on Java 25, from `corpus/` after `just fetch`:

```sh
robot convert --input fetched/pizza/pizza.owl --format ttl --output pizza/pizza.ttl
robot convert --input fetched/pizza/pizza.owl --format omn --output pizza/pizza.omn
robot convert --input fetched/bfo/bfo-core.owl --format owx --output bfo/bfo-core.owx
```

On Windows the OWL API writes CRLF; the committed files have LF (`tr -d '\r'`, lossless because the sources contain
no CR). Loaded back, the conversions have the same logical axioms as the originals (Pizza 322, BFO core 192);
`pizza.omn` has 7 more declarations (808 instead of 801 axioms), which the Manchester parser adds.

## Edge cases

Each file states its purpose in its first comment. Files named `broken*` have `expect = parse-error`; the others
load with the OWL API. Byte-level details that editors tend to destroy:

| File | Detail |
| --- | --- |
| `ttl/crlf.ttl`, `omn/crlf.omn` | CRLF everywhere, also inside a multi-line literal |
| `ttl/bom.ttl` | UTF-8 BOM, LF |
| `ofn/bom-crlf.ofn`, `rdf/bom-crlf.rdf` | UTF-8 BOM and CRLF |
| `ttl/comments.ttl` | no newline at the end of the file |
| `ttl/unicode.ttl` | raw U+00A0 (no-break space) and U+2028 (line separator) inside a literal, combining accent, emoji with zero-width joiner |

## acme-mfg

Built after an early design of the application's data and its Turtle source view. Where that design was wrong or
incomplete, the corpus follows the real ontologies:

- BFO 2020 has no `BFO_0000051` ("has part", an RO term). `mfg.ttl` uses BFO 2020's `BFO_0000178`
  ("has continuant part") instead.
- Entities the design refers to but does not define are declared, so that `ToolWear` stays the only undeclared
  entity: `Condition`, `ToolCondition`, `Location`, `Permit`, `PhysicalQuantity`, `PLC` (replacement of the deprecated
  `LegacyController` via `dcterms:isReplacedBy`) and `qa:QualityStandard`.
- `:commissionedAt` (range `time:Instant`) uses OWL-Time and `schema:manufacturer`/`sdo:manufacturer` use the two
  schema.org prefixes, so that only the intended import and prefix problems occur.
- Annotation properties are declared and axiom annotations from the design's data model are reified, as the
  OWL API writes them.

`expected-problems.tsv` lists the deliberate problems (by rule ID) with file, line and the smallest
token; `catalog.no-local-copy` has no line because the catalog lacks the entry. It assumes that
OWL-Time and PROV-O load from the web or the cache; offline, both imports are additionally unresolved.
