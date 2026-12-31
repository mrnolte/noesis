#!/usr/bin/env bash
# Copies what macOS wrote about a crash of the program `name` during this job to `out-dir`, for the artifacts of the
# job. The system writes a report a while after the crash, so the script waits for the first
# one. It never fails: the step before has the result of the job.
#
# A report has the stacks, registers and libraries of the program, with paths and ids of the machine, but neither its
# environment nor its arguments. As the artifact is public, one that has a token of GitHub all the same stays out.
#
# Usage: ci/crash-reports.sh <name> <out-dir>

set -uo pipefail

name=$1
out=$2
reports=${REPORTS:-$HOME/Library/Logs/DiagnosticReports}
shopt -s nullglob

found=()
for _ in $(seq 0 "${WAIT:-60}"); do
  found=("$reports/$name"-*.ips "$reports/$name"_*.crash)
  [ ${#found[@]} -gt 0 ] && break
  sleep 1
done
if [ ${#found[@]} -eq 0 ]; then
  echo "no crash report of $name in $reports"
  exit 0
fi
mkdir -p "$out"
# A token stands alone or after an escape (\n, \u003d, %3D): a function like `right_child_or_parent_kv_of` has none.
token='(^|[^A-Za-z0-9]|\\[a-z]|\\u[0-9A-Fa-f]{4}|%[0-9A-Fa-f]{2})gh[pousr]_[A-Za-z0-9._-]{20}|github_pat_'
for report in "${found[@]}"; do
  if grep -qE "$token" "$report"; then
    echo "left out, as it has a token: $(basename "$report")"
    continue
  fi
  cp "$report" "$out/" && echo "crash report: $(basename "$report")"
done
