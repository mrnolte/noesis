#!/usr/bin/env bash
# A/B benchmark run: measures the criterion benchmarks of commit <base> and then those of
# the working tree on the same machine, one after the other, and compares them with `bench-compare` (testkit). The
# benchmarks that got more than 10 % slower with their whole confidence interval above 10 % are measured again in the
# other order, the working tree first; fails when one of them is such a regression in both rounds (a machine that
# grows slower or faster during the run shifts the rounds in opposite directions).
#
# Usage: ci/bench-ab.sh [--typing] [<base>] [-- <criterion arguments>]
#   <base>   a commit; without it, or when it has no benchmarks, only the working tree is measured and every
#            benchmark is reported as new. The same commit as HEAD with a clean working tree is not measured twice.
#   --typing runs the ignored typing test in alternating pairs before Criterion.
#   --       further arguments go to every benchmark binary, e.g. a filter: `ci/bench-ab.sh HEAD~3 -- load/`
#
# The old commit is checked out as a git worktree in target/bench-base (removed again) and built into
# target/bench-base-target; the fetched corpus is linked into it. Results land in target/bench-ab, those of the
# second round in target/bench-ab-again (each emptied first); the table goes to stdout and, on GitHub Actions, to
# the job summary.

set -euo pipefail

root="$(git rev-parse --show-toplevel)"
cd "$root"

base=""
typing=false
args=()
while [[ $# -gt 0 ]]; do
    case "$1" in
        --) shift; args=("$@"); break ;;
        --typing) typing=true; shift ;;
        -h | --help) sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) [[ -z "$base" ]] || { echo "bench-ab.sh: unexpected argument '$1'" >&2; exit 2; }; base="$1"; shift ;;
    esac
done

export CRITERION_HOME="$root/target/bench-ab"
rm -rf "$CRITERION_HOME"
mkdir -p "$CRITERION_HOME"

# `-p <crate>` for every crate of the tree in the current folder that has benchmarks.
bench_packages() {
    local dir
    for dir in crates/*/benches; do
        [[ -d "$dir" ]] && printf -- '-p\n%s\n' "$(basename "$(dirname "$dir")")"
    done
}

# Links folder $2 to the existing folder $1 (a junction on Windows, where Git Bash would copy instead).
link_dir() {
    case "$(uname -s)" in
        MINGW* | MSYS* | CYGWIN*) cmd //c mklink //J "$(cygpath -w "$2")" "$(cygpath -w "$1")" > /dev/null ;;
        *) ln -s "$1" "$2" ;;
    esac
}

# Removes the link $1 itself, never what it points to.
unlink_dir() {
    [[ -e "$1" || -L "$1" ]] || return 0
    case "$(uname -s)" in
        MINGW* | MSYS* | CYGWIN*) cmd //c rmdir "$(cygpath -w "$1")" ;;
        *) rm "$1" ;;
    esac
}

worktree="$root/target/bench-base"
cleanup() {
    unlink_dir "$worktree/corpus/fetched"
    if [[ -d "$worktree" ]]; then
        git worktree remove --force "$worktree" || true
    fi
    git worktree prune
}

compare=false
sha=""
if [[ -n "$base" ]]; then
    if ! sha="$(git rev-parse --verify --quiet "$base^{commit}")"; then
        echo "bench-ab.sh: commit '$base' not found; measuring only the working tree" >&2
    elif [[ "$sha" == "$(git rev-parse HEAD)" ]] && git diff --quiet HEAD; then
        echo "bench-ab.sh: '$base' is the working tree; measuring it once"
        sha=""
    else
        baseline_paths=$(git ls-tree -r --name-only "$sha" -- crates)
        if grep -q '/benches/[^/]*\.rs$' <<< "$baseline_paths"; then
            compare=true
        else
            echo "bench-ab.sh: $sha has no Criterion benchmarks; measuring only the current benchmarks"
        fi
    fi
fi

prepare_baseline() {
    local ref="$1"
    local -a fetch_args=()
    cleanup
    trap cleanup EXIT
    git worktree add --detach "$worktree" "$ref"
    mkdir -p "$worktree/corpus"
    if [[ -d "$root/corpus/fetched" ]]; then
        link_dir "$root/corpus/fetched" "$worktree/corpus/fetched"
        # Copies of fetched files (e.g. the BFO imports of acme-mfg); GO only if it is fetched here.
        [[ -f "$root/corpus/fetched/go/go-base.owl" ]] && fetch_args=(--all)
        (cd "$worktree" && bash corpus/fetch.sh "${fetch_args[@]}")
    fi
}

typing_sha=""
if [[ "$typing" == true ]]; then
    accepted=$(grep -m 1 -E '^[0-9a-f]{40}$' ci/typing-base || true)
    green=$(git rev-parse --verify --quiet "${NOESIS_TYPING_GREEN-$base}^{commit}" || true)
    if [[ -n "$accepted" ]] && git cat-file -e "$accepted^{commit}"; then
        candidates=("$accepted")
        if [[ -n "$green" && "$green" != "$accepted" ]] && git merge-base --is-ancestor "$accepted" "$green"; then
            candidates=("$green" "$accepted")
        fi
        for candidate in "${candidates[@]}"; do
            if git show "$candidate:corpus/manifest.tsv" | cmp -s corpus/manifest.tsv - \
                && git grep -q '^fn block_reparse_within_limit(' "$candidate" -- crates/commands/tests/block_rewrite.rs; then
                typing_sha="$candidate"
                break
            fi
            echo "bench-ab.sh: $candidate has no comparable typing test or corpus"
        done
    else
        echo "bench-ab.sh: accepted typing baseline not found; measuring only the current typing test" >&2
    fi
    if [[ "$typing_sha" == "$(git rev-parse HEAD)" ]] && git diff --quiet HEAD; then typing_sha=""; fi
fi

typing_status=0
checked_out=""
if [[ "$typing" == true ]]; then
    if [[ -n "$typing_sha" ]]; then
        prepare_baseline "$typing_sha"
        checked_out="$typing_sha"
        node ci/typing-ab.mjs "$worktree" "$typing_sha" || typing_status=$?
    else
        node ci/typing-ab.mjs || typing_status=$?
    fi
fi

# The benchmarks of the baseline commit, checked out in the worktree, with the criterion arguments given.
bench_baseline() {
    (
        cd "$worktree"
        mapfile -t packages < <(bench_packages)
        if [[ "$sha" != "$typing_sha" ]]; then export CARGO_TARGET_DIR="$root/target/bench-base-target"; fi
        cargo bench "${packages[@]}" --bench '*' -- "$@"
    )
}

if [[ "$compare" == true ]]; then
    echo "== Baseline: $sha"
    if [[ "$checked_out" != "$sha" ]]; then
        prepare_baseline "$sha"
        checked_out="$sha"
    fi
    bench_baseline --save-baseline base "${args[@]}"
    # Only the current commit's results may be in `new/` (see testkit::compare).
    find "$CRITERION_HOME" -type d -name new -prune -exec rm -rf {} +
fi

echo "== Current: $(git rev-parse HEAD)$(git diff --quiet HEAD || echo ' with changes')"
mapfile -t packages < <(bench_packages)
if [[ "$compare" == true ]]; then
    cargo bench "${packages[@]}" --bench '*' -- --baseline-lenient base "${args[@]}"
else
    # Criterion saves a plain run as baseline `base`; another name keeps every benchmark "new" in the table.
    cargo bench "${packages[@]}" --bench '*' -- --save-baseline current "${args[@]}"
fi

status=0
table="$(cargo run -q -p testkit --bin bench-compare -- "$CRITERION_HOME" --baseline base)" || status=$?
if [[ "$compare" == true && "$status" == 1 ]]; then
    filter="$(cargo run -q -p testkit --bin bench-compare -- "$CRITERION_HOME" --baseline base --regressed-filter)" \
        || filter=""
    # The second round runs with this filter alone, not with the criterion arguments given.
    if [[ -n "$filter" ]]; then
        echo "== Again in the other order: $filter"
        again="$root/target/bench-ab-again"
        rm -rf "$again"
        mkdir -p "$again"
        (
            export CRITERION_HOME="$again"
            cargo bench "${packages[@]}" --bench '*' -- --save-baseline again "$filter"
            find "$again" -type d -name new -prune -exec rm -rf {} +
            bench_baseline --baseline-lenient again "$filter"
        )
        status=0
        table="$(cargo run -q -p testkit --bin bench-compare -- "$CRITERION_HOME" --baseline base \
            --confirm "$again")" || status=$?
    fi
fi
if [[ -n "$checked_out" ]]; then
    cleanup
    trap - EXIT
fi
echo "$table"
if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
    {
        echo "## Benchmarks"
        echo
        if [[ "$compare" == true ]]; then echo "Compared with \`$sha\`."; else echo "No comparison."; fi
        echo
        echo "$table"
    } >> "$GITHUB_STEP_SUMMARY"
fi
if [[ "$status" == 0 ]]; then status="$typing_status"; fi
exit "$status"
