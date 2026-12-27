#!/usr/bin/env bash
# The Linux references of the UI scenes as CI accepted them last (artifact `ui-references-linux` of `ui-tests.yml`),
# into `target/ui-references-linux/`, for a run on Linux beside CI (`just ui-wsl`). The folder holds what this call
# loaded and nothing else: with nothing accepted yet or an expired artifact there is none, and the scenes fail for the
# references they miss instead of being compared with older ones.
#
# Usage: ci/linux-references.sh [components|scenes|flows|nightly|all]   (flows compare nothing, so nothing is loaded)
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
dir="$root/target/ui-references-linux"
rm -rf "$dir"
case "${1:-all}" in flows | nightly) exit 0 ;; esac
run="$(gh api -X GET "repos/{owner}/{repo}/actions/artifacts" -f name=ui-references-linux -f per_page=100 \
  --jq '[.artifacts[] | select(.expired | not)] | sort_by(.created_at) | last | .workflow_run.id // empty')"
if [ -z "$run" ]; then
  echo "linux references: none accepted in CI (or expired), so the scenes will fail; run ui-tests.yml with accept" >&2
  exit 0
fi
gh run download "$run" --name ui-references-linux --dir "$dir"
echo "linux references of run $run: $(find "$dir" -name '*.png' | wc -l) images"
