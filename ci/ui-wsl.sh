#!/usr/bin/env bash
# The UI tests on Linux in WSL, on a virtual display (Xvfb) of their own, as `ui-tests.yml` runs them: nothing shows on
# the desktop of the machine, and nothing done there (a click, another window in front) reaches them. Runs inside WSL
# (`just ui-wsl` starts it). The working tree goes to a copy in WSL (`~/noesis-ui`; building on /mnt/c is slow) with
# its own `target/`; the pictures of this run, and only those, come back to `target/ui-scenes/linux/` of the working
# tree, also when it stops early. The Linux references are the ones the recipe loaded from CI into
# `target/ui-references-linux/` (`ci/linux-references.sh`), and no others: a scene without one fails. The first run
# installs what CI installs.
#
# Usage: ci/ui-wsl.sh <path of the working tree in WSL> [components|scenes|flows|nightly|all] [arguments for Vitest]
# `nightly`: the flows of `ui/e2e/nightly/`, which `all` leaves out; its scenes are for Windows only.
set -euo pipefail

source_dir="$1"
kind="${2:-all}"
shift 2 || shift $#
copy="$HOME/noesis-ui"
pictures="target/ui-scenes/linux"
# The copy is one for all working trees: a second run would build and test its sources under the first one.
exec 9>"$HOME/.noesis-ui.lock"
if ! flock --nonblock 9; then
  echo "ui-wsl: another run is under way in $copy, maybe of another working tree; start again when it is over" >&2
  exit 1
fi
# What an earlier run left is of other scenes or another state.
rm -rf "$source_dir/$pictures" "$copy/$pictures"
give_back() {
  [ -d "$copy/$pictures" ] || return 0
  mkdir -p "$source_dir/$pictures"
  cp -R "$copy/$pictures/." "$source_dir/$pictures/" ||
    echo "ui-wsl: the pictures did not come back to $source_dir/$pictures" >&2
}
trap give_back EXIT
# Node and pnpm as `ui/package.json` pins them.
node_version="$(sed -n '/"runtime"/,/}/s/.*"version": *"\([^"]*\)".*/\1/p' "$source_dir/ui/package.json")"
pnpm_version="$(sed -n 's/.*"packageManager": *"pnpm@\([^"]*\)".*/\1/p' "$source_dir/ui/package.json")"
tauri_driver="2.1.0"

# Only Linux programs: WSL puts the Windows PATH behind (a `pnpm` or `node` of Windows does not run here).
PATH="$(printf '%s' "$PATH" | tr ':' '\n' | { grep -v '^/mnt/' || true; } | paste -sd:)"
export PATH="$HOME/.local/node/bin:$HOME/.cargo/bin:$PATH"

setup() {
  if ! command -v xvfb-run >/dev/null || ! command -v WebKitWebDriver >/dev/null; then
    apt-get update
    apt-get install -y libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev xvfb \
      build-essential pkg-config curl unzip locales rsync
    apt-get install -y webkitgtk-webdriver || apt-get install -y webkit2gtk-driver
    # The tests start the app in German (`ui/e2e/support/app.ts`).
    locale-gen de_DE.UTF-8
  fi
  # The italic and oblique faces the CI runner has: without them WebKit slants the upright face, and text behind
  # italics moves.
  dpkg -s fonts-dejavu-extra >/dev/null 2>&1 || apt-get install -y fonts-dejavu-extra
  if [ "$(node --version 2>/dev/null)" != "v$node_version" ]; then
    mkdir -p "$HOME/.local"
    curl -fsSL "https://nodejs.org/dist/v$node_version/node-v$node_version-linux-x64.tar.xz" | tar -xJ -C "$HOME/.local"
    rm -rf "$HOME/.local/node"
    mv "$HOME/.local/node-v$node_version-linux-x64" "$HOME/.local/node"
  fi
  # pnpm itself, not through Corepack: Corepack takes the newest pnpm, which refuses the pinned version.
  if command -v corepack >/dev/null; then corepack disable pnpm 2>/dev/null || true; fi
  [ "$(pnpm --version 2>/dev/null)" = "$pnpm_version" ] || npm install -g "pnpm@$pnpm_version"
  if ! command -v cargo >/dev/null; then
    curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal
  fi
  if [ "$(tauri-driver --version 2>/dev/null | awk '{ print $2 }')" != "$tauri_driver" ]; then
    cargo install --locked --version "$tauri_driver" tauri-driver
  fi
}

setup
mkdir -p "$copy"
# The working tree as it is, without what each side builds or fetches for itself.
rsync -a --delete \
  --exclude /target/ --exclude /.git/ --exclude /.claude/ --exclude node_modules/ --exclude /ui/dist/ --exclude /corpus/fetched/ \
  --exclude /ui/e2e/references/linux/ \
  "$source_dir/" "$copy/"
references="ui/e2e/references/linux"
rm -rf "${copy:?}/$references"
if [ -d "$source_dir/target/ui-references-linux" ]; then
  mkdir -p "$copy/$references"
  cp -R "$source_dir/target/ui-references-linux/." "$copy/$references/"
elif [ "$kind" != flows ] && [ "$kind" != nightly ]; then
  echo "ui-wsl: no references of CI were loaded; every scene will fail for the one it misses" >&2
fi
cd "$copy"
rustup install
pnpm -C ui install --frozen-lockfile
pnpm -C ui build
cargo build --workspace --bins
bash corpus/fetch.sh
[ "$kind" = flows ] || [ "$kind" = nightly ] || pnpm -C ui exec playwright install --with-deps chromium

run() {
  # The display of Xvfb only: WSLg's Wayland would put the windows on the desktop of the machine. Without the lock: a
  # program the tests leave behind would hold it.
  env -u WAYLAND_DISPLAY GDK_BACKEND=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1 UI_REFERENCES=required \
    xvfb-run -a -s "-screen 0 1600x1000x24" pnpm -C ui exec vitest run --project "$1" "${@:2}" 9>&-
}
status=0
case "$kind" in
all)
  for project in components scenes flows; do run "$project" "$@" || status=1; done
  ;;
nightly) run nightly-flows "$@" || status=1 ;;
*) run "$kind" "$@" || status=1 ;;
esac
# A whole run of the scenes compares every reference; with arguments for Vitest it is a selection.
case "$kind" in
all | scenes)
  if [ $# -gt 0 ]; then
    echo "ui-wsl: arguments for Vitest select scenes; whether every accepted one was compared is not checked"
  else
    node ci/missing-scenes.mjs "$references/app" "$pictures/app" || status=1
  fi
  ;;
esac
exit "$status"
