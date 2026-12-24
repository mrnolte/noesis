#!/usr/bin/env bash
# Starts the run of `ui-tests.yml` that accepts the current images, for the branch checked out (`just ui-accept`). Without
# one there is nothing to accept for: `gh` would take the default branch, and every later run would compare with its
# images.
set -euo pipefail

if ! branch="$(git symbolic-ref --quiet --short HEAD)"; then
  echo "ui-accept: no branch is checked out" >&2
  exit 1
fi
gh workflow run ui-tests.yml --ref "$branch" -f accept=true
