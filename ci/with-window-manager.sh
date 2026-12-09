#!/usr/bin/env bash
# Runs the command given as arguments on the current X display, with the window manager `$WINDOW_MANAGER` running
# beside it if that is set (e.g. `openbox`); without it, the command alone. The window manager ends with the command,
# whose exit code this script returns.
set -euo pipefail

if [ -z "${WINDOW_MANAGER:-}" ]; then
  exec "$@"
fi

"$WINDOW_MANAGER" &
manager=$!
trap 'kill "$manager" 2>/dev/null || true' EXIT
# Until it manages the display: the first windows of the command are then managed as well.
sleep 1
"$@"
