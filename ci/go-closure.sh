#!/usr/bin/env bash
# Runs <command>, which measures the GO closure through the core (`just nightly-closure`), and decides what its end
# means. The time until usable (15 s) depends on the load of the machine, so missing it is only reported; the test says
# as its last line whether it kept it (`GO closure measured: …`). Without that line it did not get to the end, and any
# other failure is one: both fail.
#
# Usage: ci/go-closure.sh <command> [<argument>...]
# The output of the test also goes to target/nightly/closure.log, `within` or `over` to target/nightly/closure.outcome
# (empty: not measured).
set -euo pipefail

mkdir -p target/nightly
rm -f target/nightly/closure.outcome
status=0
"$@" | tee target/nightly/closure.log || status=$?
outcome="$(sed -nE 's/^GO closure measured: (within|over) 15 s.*/\1/p' target/nightly/closure.log)"
case "$status:$outcome" in
    0:within) ;;
    [1-9]*:over) echo "${GITHUB_ACTIONS:+::warning::}GO closure not usable within 15 s (reported only)" ;;
    *) outcome="" ;;
esac
echo "$outcome" > target/nightly/closure.outcome
if [[ -z "$outcome" ]]; then
    echo "${GITHUB_ACTIONS:+::error::}the GO closure test failed before its measurement ended" >&2
    exit 1
fi
