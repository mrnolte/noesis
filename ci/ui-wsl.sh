#!/usr/bin/env bash
# The UI tests on Linux in WSL, on a virtual display (Xvfb) of their own, as `ui-tests.yml` runs them: nothing shows on
# the desktop of the machine, and nothing done there (a click, another window in front) reaches them. Runs inside WSL
# (`just ui-wsl` starts it). The working tree goes to a copy in WSL (`~/noesis-ui`; building on /mnt/c is slow) with
# its own `target/`; the pictures come back to `target/ui-scenes/linux/` of the working tree. The Linux references are
# the ones the recipe loaded from CI into `ui/e2e/references/linux/`. The first run installs what CI installs.
#
# Usage: ci/ui-wsl.sh <path of the working tree in WSL> [components|scenes|flows|all] [arguments for Vitest]
set -euo pipefail

source_dir="$1"
kind="${2:-all}"
shift 2 || shift $#
copy="$HOME/noesis-ui"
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
  "$source_dir/" "$copy/"
cd "$copy"
rustup install
pnpm -C ui install --frozen-lockfile
pnpm -C ui build
cargo build --workspace --bins
bash corpus/fetch.sh
[ "$kind" = flows ] || pnpm -C ui exec playwright install --with-deps chromium

run() {
  # The display of Xvfb only: WSLg's Wayland would put the windows on the desktop of the machine.
  env -u WAYLAND_DISPLAY GDK_BACKEND=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1 xvfb-run -a -s "-screen 0 1600x1000x24" pnpm -C ui exec vitest run --project "$1" "${@:2}"
}
status=0
case "$kind" in
all)
  for project in components scenes flows; do run "$project" "$@" || status=1; done
  ;;
*) run "$kind" "$@" || status=1 ;;
esac
# The pictures of this run, beside those of the other systems.
mkdir -p "$source_dir/target/ui-scenes/linux"
rsync -a --delete target/ui-scenes/linux/ "$source_dir/target/ui-scenes/linux/" ||
  echo "ui-wsl: the pictures did not come back to $source_dir/target/ui-scenes/linux" >&2
exit "$status"
