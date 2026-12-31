#!/usr/bin/env bash
# Copies the accepted picture of the README, dark and light, into `.github/readme/` (`just readme-accepted`): from the
# newest artifact `ui-references-windows` whose commit is part of the branch checked out, as another branch may have
# accepted another state of the app. Changes nothing unless both are there.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"
runs="$(gh api -X GET "repos/{owner}/{repo}/actions/artifacts" -f name=ui-references-windows -f per_page=100 \
  --jq '[.artifacts[] | select(.expired | not)] | sort_by(.created_at) | reverse | .[].workflow_run | "\(.id) \(.head_sha)"')"
run=""
while read -r id commit; do
  [ -n "$commit" ] || continue
  if git merge-base --is-ancestor "$commit" HEAD 2>/dev/null; then run="$id"; break; fi
done <<< "$runs"
if [ -z "$run" ]; then
  echo "readme-accepted: no accepting run of this branch kept references (or they expired); run \`just ui-accept\`" >&2
  exit 1
fi
dir="$(mktemp -d)"
trap 'rm -rf "$dir"' EXIT
gh run download "$run" --name ui-references-windows --dir "$dir"
for theme in dark light; do
  if [ ! -f "$dir/app/150/readme-$theme.png" ]; then
    echo "readme-accepted: run $run accepted no readme-$theme; run \`just ui-accept\`" >&2
    exit 1
  fi
done
mkdir -p .github/readme
for theme in dark light; do cp "$dir/app/150/readme-$theme.png" ".github/readme/$theme.png"; done
echo "the picture of run $run is in .github/readme"
