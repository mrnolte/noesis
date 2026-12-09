#!/usr/bin/env bash
# The Linux references of the UI scenes as CI accepted them last (artifact `ui-references-linux` of `ui-tests.yml`),
# into `ui/e2e/references/linux/`, for a run on Linux beside CI (`just ui-wsl`). Nothing accepted yet or expired:
# the folder stays as it is and the scenes say which references are missing.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
dir="$root/ui/e2e/references/linux"
run="$(gh api -X GET "repos/{owner}/{repo}/actions/artifacts" -f name=ui-references-linux -f per_page=100 \
  --jq '[.artifacts[] | select(.expired | not)] | sort_by(.created_at) | last | .workflow_run.id // empty')"
if [ -z "$run" ]; then
  echo "linux references: none accepted in CI (or expired); run ui-tests.yml with accept" >&2
  exit 0
fi
# Loaded beside them first: a failed download leaves the references as they were.
next="$root/target/ui-references-linux"
rm -rf "$next"
gh run download "$run" --name ui-references-linux --dir "$next"
rm -rf "$dir"
mkdir -p "$(dirname "$dir")"
mv "$next" "$dir"
echo "linux references of run $run: $(find "$dir" -name '*.png' | wc -l) images"
