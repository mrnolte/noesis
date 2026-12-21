# tree-sitter-owl-fn (vendored)

Functional-Style Syntax grammar from the owl-ms-language-server, unchanged apart from the Rust binding, the manifest
and two grammar fixes (local changes 3 and 4).

- Repository: <https://github.com/janekx21/owl-ms-language-server>
- Commit: `b2d393a5c14c3b9cd4f87b5fea679d3335dc1f34` (release v1.4.0, 2026-10-21)
- Path: `crates/tree-sitter-owl-fn` (marked experimental upstream; `folds.scm`, `indents.scm` and the test corpus
  are empty)
- License: Apache-2.0 (`LICENSE`), copyright Janek Winkler; listed in `/NOTICE`
- Generated with tree-sitter CLI 0.25.6 (`just grammars` gives no diff), ABI 15, no external scanner

## Taken over unchanged

`LICENSE`, `grammar.js` (but see local changes 3 and 4), `tree-sitter.json`, `queries/*.scm`, `src/tree_sitter/*.h`,
`test/corpus/statements.txt`. `src/parser.c`, `src/grammar.json` and `src/node-types.json` are regenerated.

## Metadata of `tree-sitter.json`

`tree-sitter.json` is upstream's as it stands and is kept so: `just grammars` reads it. Its `metadata` does not
describe this copy: `"license": "ISC"`, the repository `tree-sitter/tree-sitter-owl-ms` (the Manchester grammar's
name) and the description are what upstream left in the file, not this grammar's license or home. What applies is
`LICENSE` (Apache-2.0), the source above and `/NOTICE`; `Cargo.toml` says the same.

## Local changes

1. Rust binding: `bindings/rust/lib.rs` → `src/lib.rs`, `bindings/rust/build.rs` → `build.rs`. `lib.rs`
   declares the parser with `unsafe extern "C"` (edition 2024), documents every item and drops the doctest and
   unit test that used `tree-sitter-c2rust`. `build.rs` compiles only `parser.c` (no external scanner) and
   reruns on changes of `src/parser.c` and `src/tree_sitter/`.
2. `Cargo.toml`: own manifest with explicit version, edition (2024) and license (upstream inherits them from
   the language server's workspace), `publish = false`, without the dev-dependency `tree-sitter-c2rust`.
3. `grammar.js`: `prefixName`, `abbreviatedIRI` and `nodeID` are built from the SPARQL productions
   (`pn_chars_base()` … `pname_ns()`, as in `grammars/owl-ms`), so that names with non-ASCII letters (also above
   U+FFFF) and local names starting with a digit parse, as Horned-OWL reads them; `src/` regenerated. Case 11 in
   `tree-sitter-owl-ms-repros/` with `fixes/11-ofn-unicode-names.patch` and the issue text; tests in
   `crates/syntax/tests/functional_fixes.rs`.
4. `grammar.js`: SWRL rules (`DLSafeRule` with `Body`, `Head`, the seven atoms and `Variable`), as the OWL API and
   Horned-OWL write and read them; `src/` regenerated. Without them a document with rules was a parse error from
   its first rule on (RO). Case 12 in `tree-sitter-owl-ms-repros/` (issue text there); test
   `crates/syntax/tests/functional_fixes.rs::swrl_rule`. `queries/highlights.scm` does not color the rule keywords.

Noesis' folding query is `crates/syntax/queries/owl-fn/folds.scm`. Not vendored: README, `package.json`,
`package-lock.json`, `Cargo.lock`, `owl-fn.so`, the node binding, dot files.

## Upstream status

Cases 11 and 12 are not reported yet.

The grammar's error recovery can stretch the error of a broken axiom over the valid axioms after it;
`SyntaxTree::errors` in `crates/syntax/src/tree.rs` parses each block such an error touches again on its own.

## Updating

Copy the files listed above from the new commit, reapply the local changes (3 and 4 only if upstream lacks them), run
`just grammars` (regenerates `src/`) and check that `cargo nextest run --workspace -E 'package(syntax)'` is green.
Never depend on a crates.io release of `tree-sitter-owl-fn` in addition: both would export the C symbol
`tree_sitter_owl_fn` and the linker keeps one of them silently.
