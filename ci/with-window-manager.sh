#!/usr/bin/env bash
# Runs the command given as arguments on the current X display, with the window manager `$WINDOW_MANAGER` running
# beside it if that is set (e.g. `openbox`); without it, the command alone. The command starts once the window manager
# manages the display (`$WINDOW_MANAGER_READY` succeeds: by default the root window names a supporting window, as a
# window manager after EWMH sets it; `xprop` itself exits 0 also without one); a window manager that ends before or is
# not ready within `$WINDOW_MANAGER_WAIT` seconds (10) fails the run, as the comparison with it would not hold. The
# window manager ends with the command, whose exit code this script returns.
set -euo pipefail

if [ -z "${WINDOW_MANAGER:-}" ]; then
  exec "$@"
fi

# Quoted as a whole: in an unquoted default the quotes around the pattern would go.
ready=${WINDOW_MANAGER_READY:-"xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id'"}
wait=${WINDOW_MANAGER_WAIT:-10}
"$WINDOW_MANAGER" &
manager=$!
trap 'kill "$manager" 2>/dev/null || true' EXIT
for _ in $(seq $((wait * 10))); do
  if ! kill -0 "$manager" 2>/dev/null; then
    status=0
    wait "$manager" || status=$?
    echo "window manager $WINDOW_MANAGER ended at start (exit $status)" >&2
    exit 1
  fi
  if bash -c "$ready" >/dev/null 2>&1; then
    "$@"
    exit
  fi
  sleep 0.1
done
echo "window manager $WINDOW_MANAGER not ready after $wait s" >&2
exit 1
