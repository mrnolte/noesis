# Noesis

Noesis is a native desktop IDE for OWL 2 ontologies: a Rust core with a Tauri 2 and Svelte 5 interface, reading and
writing ontologies through Horned-OWL and parsing their source texts with tree-sitter.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/readme/dark.png">
  <img alt="Noesis with the example project ACME Manufacturing: the class tree and the class Machine" src=".github/readme/light.png">
</picture>

Noesis is in early development and has no release yet.

## Building

You need:

- Rust in the version of `rust-toolchain.toml` (rustup installs it on the first build),
- Node.js 24 and pnpm,
- [just](https://github.com/casey/just),
- for `just check` and `just quick` also [cargo-nextest](https://nexte.st), [cargo-deny](https://github.com/EmbarkStudios/cargo-deny)
  and [cargo-machete](https://github.com/bnjbvr/cargo-machete) 0.9.2, as in CI, e.g.
  `cargo install --locked cargo-nextest cargo-deny cargo-machete@0.9.2`,
- on Linux the WebKitGTK development packages, e.g. on Debian or Ubuntu
  `libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev`.

```sh
just fetch   # download the third-party test corpus (checked against pinned checksums)
just app     # build and start the app; `just app <folder>` opens a project
just check   # format, lints, tests, license checks, UI checks
just quick   # the part of `check` the changes of the branch need
just readme-picture  # take the picture above again (Windows, after just fetch)
```

## Website

`site/` holds the website with the documentation, built with [Astro](https://astro.build) and
[Starlight](https://starlight.astro.build). The pages on settings, keyboard shortcuts and problems are generated from the
app; tests fail while they are out of date.

```sh
just site          # build it and show it at http://127.0.0.1:4321/noesis/
just site-pages    # write the generated pages
just site-screens  # copy the screenshots from the reference images of the UI tests, if you have them
just site-check    # licenses of its packages, build and links; part of `just check`
```

## Layout

- `crates/`: the core (model, syntax, commands, analysis, resolver, API, CLI, …),
- `app/`: the desktop app (Tauri),
- `ui/`: the interface (Svelte),
- `site/`: the website (Astro),
- `grammars/`: the tree-sitter grammars, third-party code with its own licenses,
- `corpus/`: ontologies for tests and measurements,
- `ci/`: scripts of the checks and the CI.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). Third-party code and data and their licenses are listed in
[NOTICE](NOTICE).
