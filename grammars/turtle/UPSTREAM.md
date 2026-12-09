# tree-sitter-turtle (vendored)

Turtle (and TriG) grammar, a fork of [GordianDziwis/tree-sitter-turtle](https://github.com/GordianDziwis/tree-sitter-turtle)
kept in the owl-ms-language-server; the fork changes only the bindings.

- Repository: <https://github.com/janekx21/owl-ms-language-server>
- Commit: `b2d393a5c14c3b9cd4f87b5fea679d3335dc1f34` (release v1.4.0 of the language server, 2026-10-21; crate
  version 0.0.1)
- Path: `crates/tree-sitter-turtle`
- License: MIT (`LICENSE`), copyright 2021 Gordian Dziwis; listed in `/NOTICE`
- Generated with tree-sitter CLI 0.25.6 (`just grammars` gives no diff), ABI 15, no external scanner

## Taken over unchanged

`LICENSE`, `grammar.js` and `queries/highlights.scm` (but see local change 3), `tree-sitter.json`, `src/parser.c`,
`src/grammar.json`, `src/node-types.json`, `src/tree_sitter/*.h`.

## Local changes

1. Rust binding: `bindings/rust/lib.rs` → `src/lib.rs`, `bindings/rust/build.rs` → `build.rs`. `lib.rs`
   declares the parser with `unsafe extern "C"` (edition 2024), documents every item and drops the doctest and
   unit test that used `tree-sitter-c2rust`. `build.rs` compiles only `parser.c` (no external scanner) and
   reruns on changes of `src/parser.c` and `src/tree_sitter/`.
2. `Cargo.toml`: own manifest with explicit edition (2024; upstream inherits it from the language server's
   workspace), `publish = false`, without the dev-dependency `tree-sitter-c2rust`.
3. `grammar.js`: `namespace` is one token `PN_PREFIX? ':'` as Turtle's `PNAME_NS`; `word` and `pn_prefix` are gone,
   `pn_local` has `prec(1, …)`; `queries/highlights.scm` marks `(namespace)` as a whole; `src/` regenerated. A
   prefix spelled like a keyword (`base:`, `a:`, `true:`, `GRAPH:`) was a parse error, as keyword extraction took
   it for the keyword. Case 09 in `tree-sitter-owl-ms-repros/` with `fixes/09-turtle-keyword-prefix.patch` and the
   issue text; tests in `crates/syntax/tests/turtle_fixes.rs`.
4. `grammar.js`: `directive` has a fifth choice `_glued_keyword: seq($.lang_tag, token(/[^\s\S]/))`; `src/`
   regenerated. tree-sitter lexes only the tokens valid at a statement start, so `@prefixrdf: <…> .` was `@prefix`
   and the namespace `rdf:`; in Turtle `@prefixrdf` is one `LANGTAG` (longest match) and the directive a syntax
   error, as oxttl and Horned-OWL have it. With `lang_tag` valid there, the longest match applies; the second token
   matches no character, so the rule never completes and the text is an error node. Case 10 in
   `tree-sitter-owl-ms-repros/` with `fixes/10-turtle-glued-directive-keyword.patch` and the issue text; tests in
   `crates/syntax/tests/turtle_fixes.rs`. A glued `@prefix` breaks only its line; for `@baseex <…> .` the parser
   recovers by taking the IRI as a subject, and the error reaches into the next statement.
5. `grammar.js`: the content, escapes (`echar`) and closing delimiter of the four string literals are
   `token.immediate`; `src/` regenerated. The literals were sequences of tokens with the extras (white space,
   comments) allowed between them, so a line break in `"…"` or `'…'` was skipped as white space and the literal
   parsed without error; in Turtle it is a syntax error, as oxttl and Horned-OWL have it. Tests in
   `crates/syntax/tests/turtle_fixes.rs`. For `"x⏎" .` the parser recovers by taking the second quote as the start
   of a literal, and the error reaches into the next statement.

Upstream has no folding query; Noesis keeps its own in `crates/syntax/queries/turtle/folds.scm`.

Not vendored: README, `Makefile`, `Package.swift`, `package.json`, `package-lock.json`, `binding.gyp`,
`pyproject.toml`, `setup.py`, bindings for other languages, `test/`, the prebuilt `turtle.so`, dot files.

## Upstream status

Both grammar bugs found by the Noesis fuzz test (cases 05 and 06 in `tree-sitter-owl-ms-repros/`) are fixed
in release v1.4.0: a lone `\r` ends a comment
([#220](https://github.com/janekx21/owl-ms-language-server/issues/220)), and white space before the colon of a
prefix name is no longer part of it ([#221](https://github.com/janekx21/owl-ms-language-server/issues/221)). The
workaround for the comment bug in `SyntaxTree::errors` is gone for Turtle.

Open: prefixes spelled like keywords, local change 3 (case 09, not reported yet; also in
GordianDziwis/tree-sitter-turtle); directive keyword glued to a name, local change 4 (case 10, not reported yet);
line break in a short string literal, local change 5 (no case yet, not reported yet).

## Updating

Copy the files listed above from the new commit, reapply the local changes (3 to 5 only if upstream lacks them), run
`just grammars` and check that `cargo nextest run --workspace -E 'package(syntax)'` is green. Never depend on
another copy of this grammar in addition: both would export the C symbol `tree_sitter_turtle` and the linker keeps
one of them silently.
