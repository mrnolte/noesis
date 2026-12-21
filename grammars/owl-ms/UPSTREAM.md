# tree-sitter-owl-ms (vendored)

Manchester Syntax grammar from the owl-ms-language-server, unchanged apart from the Rust binding, the manifest and
one grammar fix (local change 3).

- Repository: <https://github.com/janekx21/owl-ms-language-server>
- Commit: `b2d393a5c14c3b9cd4f87b5fea679d3335dc1f34` (release v1.4.0, 2026-10-21)
- Path: `crates/tree-sitter-owl-ms`
- License: Apache-2.0 (`LICENSE`), copyright Janek Winkler; listed in `/NOTICE`
- Generated with tree-sitter CLI 0.25.6 (`just grammars` gives no diff), ABI 15, no external scanner

## Taken over unchanged

`LICENSE`, `grammar.js` (but see local change 3), `tree-sitter.json`, `queries/*.scm`, `src/parser.c`,
`src/grammar.json`, `src/node-types.json`, `src/tree_sitter/*.h`, `test/corpus/*.txt`.

## Metadata of `tree-sitter.json`

`tree-sitter.json` is upstream's as it stands and is kept so: `just grammars` reads it. Its `metadata` does not
describe this copy: `"license": "ISC"` and the repository `tree-sitter/tree-sitter-owl-ms` are what upstream left in
the file, not the grammar's license or home. What applies is `LICENSE` (Apache-2.0), the source above and `/NOTICE`;
`Cargo.toml` says the same.

## Local changes

1. Rust binding: `bindings/rust/lib.rs` → `src/lib.rs`, `bindings/rust/build.rs` → `build.rs`. `lib.rs`
   declares the parser with `unsafe extern "C"` (edition 2024), documents every item and drops the doctest and
   unit test that used `tree-sitter-c2rust`. `build.rs` compiles only `parser.c` (no external scanner) and
   reruns on changes of `src/parser.c` and `src/tree_sitter/`.
2. `Cargo.toml`: own manifest with explicit version, edition (2024) and license (upstream inherits them from
   the language server's workspace), `publish = false`, without the dev-dependency `tree-sitter-c2rust`.
3. `grammar.js`, `pn_chars_base()`: the range U+10000–U+EFFFF, commented out upstream, as `/[\u{10000}-\u{EFFFF}]/u`;
   `src/` regenerated. Names with characters above U+FFFF were parse errors, though Horned-OWL reads them. Case 08
   in `tree-sitter-owl-ms-repros/` with `fixes/08-astral-name.patch` and the issue text; test
   `crates/syntax/tests/manchester_fixes.rs::astral_name_loads`.

Not vendored: README, `grammar.md`, `package.json`, `package-lock.json`, `binding.gyp`, bindings for other
languages, `shell.nix`, `Cargo.lock`, dot files.

## Upstream status

Release v1.4.0 contains our four grammar fixes (formerly local patches 01–04: non-ASCII prefix names #216, digits
in language subtags #217, all absolute IRIs in full IRIs #218, `inverse(:p)` #219). Noesis carries one grammar
patch again: local change 3 (case 08, not reported yet).

Open: a lone `\r` does not end a comment in this grammar, while Horned-OWL's Manchester reader ends the line there
(case 07 in `tree-sitter-owl-ms-repros/`, not reported yet). `SyntaxTree::errors` in `crates/syntax/src/tree.rs`
reports the rest of such a comment line as an error; remove that once upstream has fixed it.

## Updating

Copy the files listed above from the new commit, reapply the local changes (3 only if upstream lacks it), run
`just grammars` (regenerates `src/`) and check that `cargo nextest run --workspace -E 'package(syntax)'` is green.
Never depend on the crates.io release of `tree-sitter-owl-ms` in addition: both would export the C symbol
`tree_sitter_owl_ms` and the linker keeps one of them silently.
