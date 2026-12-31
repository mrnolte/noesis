# Developer commands. `just check` runs everything CI runs.

set windows-shell := ["pwsh", "-NoLogo", "-NoProfile", "-Command"]

# Git Bash on Windows (the `bash` on PATH there is usually WSL), plain bash elsewhere.
# Found from `git --exec-path` (`<git>/mingw64/libexec/git-core`), whichever `git.exe` (`cmd/` or `mingw64/bin/`) is first.
bash := if os_family() == "windows" { "& (Join-Path (git --exec-path) '../../../bin/bash.exe')" } else { "bash" }

# On Windows a desktop no screen shows, for the windows of the UI tests; nothing elsewhere (`ui-wsl` and CI have a virtual
# display on Linux).
own_desktop := if os_family() == "windows" { "& ./ci/own-desktop.ps1" } else { "" }

default: check

# The binaries of the workspace, built as one (`build`): Cargo unifies features per call, so every other selection
# (`-p app`, `--bin …`) built a further copy of all dependencies into `target/`, and none goes away by itself.
exe := if os_family() == "windows" { ".exe" } else { "" }
bin := "./target/debug/"

# Format, lints, tests, license checks (Rust, UI and website), UI checks, the tests of the CI scripts and the website.
# Before a change is done and in CI; while working, `quick`.
check: fmt clippy test machete deny ui ci-test site-check

# The steps of `check` the changes of the branch need (`ci/quick.mjs`): Rust tests of the changed packages and those
# depending on them, `deny`, UI and CI script tests only when their files changed. `--dry-run` lists the steps.
quick *args:
    node ci/quick.mjs {{args}}

# Check Rust formatting.
fmt:
    cargo fmt --all -- --check

# Lint all crates and targets; warnings are errors. The app embeds `ui/dist`, so the UI is built first.
clippy: ui-build lint

# `clippy` with the UI built already.
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Run all Rust tests.
test: ui-build
    cargo nextest run --workspace

# Check licenses, advisories and sources of dependencies.
deny:
    cargo deny check

# Dependencies a crate declares but does not use. A false report (a dependency only a macro or a build script uses)
# goes with its reason into `[package.metadata.cargo-machete] ignored` of that crate.
machete:
    cargo machete crates app grammars

# Download the corpus group `small` and check every corpus file against its checksum.
fetch:
    {{bash}} corpus/fetch.sh

# Like `fetch`, plus the group `large` (GO, about 400 MB).
fetch-all:
    {{bash}} corpus/fetch.sh --all

# go-base in Functional Syntax, written by Horned-OWL into `corpus/fetched/go-ofn/` (not versioned, beside the GO
# folder so that the closure does not see it): the large OFN file of the measurements. Needs `just fetch-all`.
go-ofn: build
    {{bash}} -c 'mkdir -p corpus/fetched/go-ofn'
    {{bin}}noesis{{exe}} format corpus/fetched/go/go-base.owl --to ofn -o corpus/fetched/go-ofn/go-base.ofn

# Like `go-ofn`, plus go-base in Turtle and Manchester Syntax in the same folder: the files of the memory balance
# per format.
go-formats: go-ofn
    {{bin}}noesis{{exe}} format corpus/fetched/go/go-base.owl --to ttl -o corpus/fetched/go-ofn/go-base.ttl
    {{bin}}noesis{{exe}} format corpus/fetched/go/go-base.owl --to omn -o corpus/fetched/go-ofn/go-base.omn

# Install UI dependencies, check their licenses, type-check and test the UI.
ui:
    pnpm -C ui install
    pnpm -C ui licenses:check
    pnpm -C ui check
    pnpm -C ui test

# Tests of the scripts in `ci/` and `corpus/fetch.sh`, and of the rules the workflows follow: every `ci/*.test.mjs`,
# as in ci.yml.
ci-test:
    node --test "ci/*.test.mjs"

# Build the website and show it at http://127.0.0.1:4321/noesis/ until Ctrl+C. The built pages, not a development server,
# which has no search.
site: site-build
    pnpm -C site preview

# Build the website into `site/dist`.
site-build:
    pnpm -C site install
    pnpm -C site build

# Check the licenses of the packages of the website, build it and check its links.
site-check:
    pnpm -C site install
    pnpm -C site licenses:check
    pnpm -C site build
    node ci/site-links.mjs site/dist https://mrnolte.github.io/noesis/

# Build the website and check every page of it for accessibility, light and dark, in the browser of the component scenes.
# Not part of `check`: it takes about a minute.
site-accessibility: site-build site-accessibility-built

# `site-accessibility` with the website built already.
site-accessibility-built:
    pnpm -C ui install
    node ui/scripts/site-accessibility.mjs site/dist https://mrnolte.github.io/noesis/

# Write the pages of the website that show what the app has: its settings, its rules and its shortcuts. Tests fail until
# they are current.
site-pages:
    {{bash}} -c 'NOESIS_WRITE_SITE=1 cargo nextest run --workspace --test site_pages -E "test(site_pages_are_current)"'
    {{bash}} -c 'NOESIS_WRITE_SITE=1 pnpm -C ui exec vitest run src/lib/actions/site.test.ts -t the_shortcuts_page_is_current'

# Write the table of every action and the places it is offered at.
places:
    {{bash}} -c 'NOESIS_WRITE_PLACES=1 pnpm -C ui exec vitest run src/lib/actions/places.test.ts -t the_table_of_actions_and_places_is_current'

# Copy the screenshots the website shows from the reference images of the scenes: those of Linux, or a folder with
# others, such as a downloaded artifact of the UI tests. The website builds without them; with `SITE_SCREENS=required`
# it does not.
site-screens *folder:
    node site/scripts/screens.mjs {{folder}}

# The WebDriver of the UI flows and scenes: `tauri-driver` in this version, and the driver of
# the system (`ci/webdriver.sh`: msedgedriver of the installed WebView2 below `target/webdriver/`; Linux checks for
# `WebKitWebDriver`).
tauri_driver := "2.1.0"
webdriver:
    cargo install --locked --version {{tauri_driver}} tauri-driver
    {{bash}} ci/webdriver.sh

# The flows of the app over WebDriver: UI and binaries as `build` builds them, then `ui/e2e/flows`.
# Not part of `check` (driver needed, minutes). Arguments go to Vitest, e.g. `just ui-flows edit-ontology`.
# On Windows no window of the app shows; with `NOESIS_UI_SHOW=1` in the environment they do, to watch the test, and then
# they take the focus. The same for `ui-scenes`.
ui-flows *args: ui-build build webdriver
    {{own_desktop}} pnpm -C ui exec vitest run --project flows {{args}}

# The scenes of the app: pictures of fixed states of the app over WebDriver, compared
# with the references of this system in `ui/e2e/references/<os>/app/` (not versioned; the first run writes them).
# Current and difference images of failed scenes go to `target/ui-scenes/<os>/app/`. Not part of `check`.
# Arguments go to Vitest, e.g. `just ui-scenes welcome`.
ui-scenes *args: ui-build build webdriver
    {{own_desktop}} pnpm -C ui exec vitest run --project scenes {{args}}

# The scenes and flows that run at night only (`ui/e2e/nightly/`, `ui-tests.yml`): scales of 100 % and 150 %, the smallest
# window, work without a pointer, what a screen reader says, files from outside. Not part of `check`, `ui-flows` or
# `ui-scenes`. Arguments go to Vitest, e.g. `just ui-nightly small-window`.
ui-nightly *args: ui-build build webdriver
    {{own_desktop}} pnpm -C ui exec vitest run --project nightly-scenes --project nightly-flows {{args}}

# Take the picture of the README anew, light and dark, from the example project the scene sets up (`corpus/acme-mfg`):
# `target/ui-scenes/windows/app/150/readme-{dark,light}.png`, to look at. Compares with nothing and changes no reference. Needs
# `just fetch` once.
[windows]
readme-picture: ui-build build webdriver
    $env:UI_REFERENCES = 'none'; {{own_desktop}} pnpm -C ui exec vitest run --project nightly-scenes readme

# Copy the picture of the README, light and dark, from the references an accepting run of this branch kept
# (`just ui-accept`) into `.github/readme/` (needs `gh`). The nightly UI tests fail while the files there are others.
readme-accepted:
    {{bash}} ci/readme-accepted.sh

# Accept the current images as the references (after looking at the artifacts `ui-scenes-<system>` of the last run):
# the workflow `ui-tests.yml` runs with `accept` on this branch and keeps them as the artifacts
# `ui-references-linux` and `ui-references-windows` (needs `gh`). The references of CI are the ones that count;
# `just ui-wsl` loads those of Linux. A local run on Windows compares with what `ui/e2e/references/windows/` holds
# and writes what is missing there: these are not the ones of CI and may differ from them.
ui-accept:
    {{bash}} ci/ui-accept.sh

# The UI tests on Linux in WSL, on a virtual display of their own: nothing shows on the desktop and nothing done there
# reaches them. `kind`: components, scenes, flows, nightly (the flows of `ui-nightly`, no part of all) or all; further
# arguments go to Vitest. Compares with the Linux references CI accepted last (needs `gh`, not for flows and nightly) and
# fails for a scene without one; the pictures of this run go to `target/ui-scenes/linux/`. Windows only (WSL with Ubuntu;
# the first run installs the packages CI installs).
[windows]
ui-wsl kind="all" *args:
    {{bash}} ci/linux-references.sh {{kind}}
    wsl -u root --cd "{{justfile_directory()}}" -e bash -c 'bash ci/ui-wsl.sh "$PWD" "$0" "$@"' {{kind}} {{args}}

# Build the UI into `ui/dist`, which the app embeds when it compiles.
ui-build:
    pnpm -C ui install
    pnpm -C ui build

# Build all binaries of the workspace in the debug profile, the same selection as `clippy` and `test` use.
build:
    cargo build -q --workspace --bins

# Delete the build output (`target/`). Cargo keeps every variant it ever built (other features, other dependency
# versions); after a while that is a lot of disk.
clean:
    cargo clean

# Regenerate the TypeScript bindings `ui/src/lib/api/bindings.ts` from the Rust types; the test
# `typescript_bindings_are_current` fails until they are current.
bindings: build
    {{bin}}bindings{{exe}}

# Build the UI and start the app, optionally with a project folder or file, e.g. `just app corpus/acme-mfg`.
app *project: ui-build build
    {{bin}}app{{exe}} {{project}}

# Data view benchmark: write the data (two Turtle files, a class with 10 000 rows), build the app in release
# and run the measurement in it; the report goes to `report` (JSON), then the app quits.
# `node ci/data-view-bench-summary.mjs` shows reports as one table.
data-view-bench report="target/data-view-bench/report.json": ui-build
    cargo build -q --workspace --bins
    {{bin}}data-view-bench-data{{exe}} target/data-view-bench
    cargo run --release -p app -- target/data-view-bench/a.ttl --data-view-bench {{report}}

# Benchmarks (criterion); criterion compares with the previous local run. Arguments go to criterion,
# e.g. `just bench load/` as a filter. GO only after `just fetch-all`.
bench_packages := "-p model -p syntax -p commands -p resolver -p api -p analysis"
bench *args:
    cargo bench {{bench_packages}} --bench '*' -- {{args}}

# Builds the benchmarks without running them (CI checks that they compile).
bench-build:
    cargo bench {{bench_packages}} --bench '*' --no-run

# A/B benchmark run as in the nightly run: commit `base` (e.g. `HEAD~1`; empty: none), then the working tree, on
# this machine; fails on a regression of more than 10 % that holds when measured again in the other order. Results
# in `target/bench-ab` and `target/bench-ab-again`.
bench-ab base="" *args:
    {{bash}} ci/bench-ab.sh {{base}} -- {{args}}

# Crates and ignored tests of the nightly run; release build, GO needs `just fetch-all`.
nightly_packages := "-p model -p syntax -p commands -p api -p analysis"
# Measurements that hold their limits; a failure fails the nightly run. Each filter names one whole test
# (`/(^|::)name$/`), so a later test whose name contains it does not join. `ci/ignored-tests.test.mjs` knows every
# ignored test that is in no filter, with the reason.
nightly_tests := "test(/(^|::)large_corpus_loads$/) | test(/(^|::)large_document_edit_with_held_snapshot$/) | test(/(^|::)diff_two_go_versions_within_1s$/) | test(/(^|::)mapping_keeps_ids_of_unchanged_axioms$/) | test(/(^|::)replace_changes_only_affected_block_all$/) | test(/(^|::)fuzz_text_input_long$/) | test(/(^|::)dirty_check_on_large_document$/) | test(/(^|::)rdf_xml_triples_match_reference_parser_large$/) | test(/(^|::)rdf_xml_triples_load_matches_text_load_large$/) | test(/(^|::)data_view_has_10000_rows$/) | test(/(^|::)rdf_xml_command_on_go_within_limit$/) | test(/(^|::)turtle_distant_edits_within_limit$/) | test(/(^|::)entities_on_go_closure_within_limit$/) | test(/(^|::)go_closure_filter_finds_membrane$/) | test(/(^|::)large_local_rules_within_200ms$/) | test(/(^|::)go_base_summary_and_page_within_limits$/) | test(/(^|::)go_closure_loads_within_limits$/) | test(/(^|::)go_closure_first_build$/) | test(/(^|::)go_check_shows_open_tabs_early$/) | test(/(^|::)close_go_closure_while_mapping$/) | test(/(^|::)reload_go_base_after_one_class$/) | test(/(^|::)go_base_columns_within_limit$/) | test(/(^|::)gca_text_order_on_chebi_within_limits$/)"
# The GO closure through the core until usable with the source texts mapped afterwards, alone: its time is only
# reported (15 s are missed on a busy machine); the nightly run fails if its memory peak exceeds 2.25 GiB. Nothing
# else runs here, as the peak is that of the largest test.
nightly_closure := "test(/(^|::)go_closure_usable_within_limit$/)"
# GO with source texts, alone: its limit holds for a test that has all cores; a failure fails the nightly run.
nightly_source := "test(/(^|::)go_closure_with_source_within_limits$/)"

# Builds the tests of the nightly run, with the same package selection as the runs below.
nightly-build:
    cargo nextest run --release {{nightly_packages}} --no-run

# The measurements of the nightly run that hold their limits.
nightly-tests:
    cargo nextest run --release --profile nightly {{nightly_packages}} --run-ignored only --no-fail-fast --no-capture -E '{{nightly_tests}}'

# The GO closure through the core; fails if it misses 15 s.
nightly-closure:
    cargo nextest run --release --profile nightly {{nightly_packages}} --run-ignored only --no-fail-fast --no-capture -E '{{nightly_closure}}'

# GO with source texts, alone.
nightly-source:
    cargo nextest run --release --profile nightly {{nightly_packages}} --run-ignored only --no-fail-fast --no-capture -E '{{nightly_source}}'

# What the nightly run does, without the memory peaks (Linux, `.github/workflows/nightly.yml`): the measurements,
# the GO closure through the core (its time reported only, `ci/go-closure.sh`), the A/B benchmarks against commit `base` (empty: no comparison),
# then GO with source texts, so that its miss does not skip the benchmarks.
nightly base="": nightly-tests
    {{bash}} ci/go-closure.sh '{{just_executable()}}' nightly-closure
    {{bash}} ci/bench-ab.sh --typing {{base}}
    {{just_executable()}} nightly-source

# Regenerate the vendored grammars' `src/` from `grammar.js` with the pinned tree-sitter CLI (needs Node.js).
# Not part of `check`: the generated parsers are committed. See `grammars/*/UPSTREAM.md`.
grammars:
    cd grammars/owl-fn && npx --yes tree-sitter-cli@0.25.6 generate
    cd grammars/owl-ms && npx --yes tree-sitter-cli@0.25.6 generate
    cd grammars/turtle && npx --yes tree-sitter-cli@0.25.6 generate
