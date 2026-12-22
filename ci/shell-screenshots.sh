#!/usr/bin/env bash
# The screenshot sequence of the app: starts the release build
# with `--screenshot corpus/acme-mfg` and takes a picture of the screen whenever the app prints
# `NOESIS-SCREENSHOT <step>`: `screencapture` under macOS (the workflow `shell.yml`), `import` under X (Linux, run
# inside xvfb-run; by hand only, since the scenes of the app over WebDriver replaced the sequence there and on
# Windows). Fails if a step is missing: the app did not start (no start window within 10 s) or a step hung.
#
# Usage: ci/shell-screenshots.sh [out-dir]

set -euo pipefail

out=${1:-target/shell}
app=${APP:-target/release/app}
steps=(welcome project metrics language language-again language-ontologies language-profile target-popup opened-from-language problems main-menu tool-menu rename-project drag-tool tab-overflow tab-hidden-list tab-drag-gap tab-menu drag-tab split-editor editor-window tool-window source-text empty-editor project-other-theme)
mkdir -p "$out"
# Only pictures of this run count: one an earlier run left would hide a step that is missing now.
for step in "${steps[@]}"; do
  rm -f "$out/$step.png"
done

# `CAPTURE`, if set, is a command that writes a picture to the file it is given, in place of the system's.
capture() {
  if [ -n "${CAPTURE:-}" ]; then
    "$CAPTURE" "$1"
    return
  fi
  case "$(uname)" in
    Linux) import -window root "$1" ;;
    Darwin) screencapture -x "$1" ;;
    *) echo "no screen capture on $(uname)" >&2 ;;
  esac
}

"$app" --screenshot corpus/acme-mfg | while IFS= read -r line; do
  case "$line" in
    "NOESIS-SCREENSHOT "*)
      step=${line#NOESIS-SCREENSHOT }
      capture "$out/$step.png"
      echo "picture: $step"
      ;;
  esac
done

missing=0
for step in "${steps[@]}"; do
  if [ ! -s "$out/$step.png" ]; then
    echo "missing picture: $step" >&2
    missing=1
  fi
done
exit "$missing"
