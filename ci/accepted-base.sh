#!/usr/bin/env bash
# The commit accepted as a baseline in <file> (`ci/bench-base`, `ci/typing-base`): the one line that is neither empty nor
# a comment. Prints nothing if none is entered. An entry that is no commit of this repository fails: a comparison with
# it would silently be none.
#
# Usage: ci/accepted-base.sh <file>
set -euo pipefail

fail() {
    echo "${GITHUB_ACTIONS:+::error::}$1" >&2
    exit 1
}

[[ -r "$1" ]] || fail "$1 is missing"
entry="$(tr -d '\r' < "$1" | grep -vE '^[[:space:]]*(#|$)' || true)"
[[ -n "$entry" ]] || exit 0
[[ "$entry" =~ ^[0-9a-f]{40}$ ]] || fail "$1 must hold one full commit id beside its comments, not: $entry"
git cat-file -e "$entry^{commit}" 2> /dev/null \
    || fail "$1 names the commit $entry, which this repository does not have; enter one it has, or none"
echo "$entry"
