#!/usr/bin/env bash
# The WebDriver of the system for the UI flows and scenes, below `target/webdriver/`.
# Windows: `msedgedriver` of exactly the installed WebView2 version, from Microsoft (a tool only: never checked in or
# shipped); loaded again after an update of WebView2. Linux: `WebKitWebDriver` comes from apt (`webkitgtk-webdriver`,
# before Ubuntu 24.04 `webkit2gtk-driver`); this script only checks for it. macOS has no WebDriver for WKWebView.
# Prints the path of the driver.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
dir="$root/target/webdriver"

case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*)
  # The version of the WebView2 runtime (per machine, else per user).
  key='{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
  version=""
  for hive in 'HKLM\SOFTWARE\WOW6432Node' 'HKLM\SOFTWARE' 'HKCU\SOFTWARE'; do
    found="$(reg query "$hive\\Microsoft\\EdgeUpdate\\Clients\\$key" //v pv 2>/dev/null |
      awk '/pv/ { print $3 }' | tr -d '\r')" || true
    # An entry without a version, or `0.0.0.0`, is what an uninstalled runtime leaves.
    if [[ "$found" =~ ^[0-9]+(\.[0-9]+){3}$ ]] && [ "$found" != "0.0.0.0" ]; then
      version="$found"
      break
    fi
  done
  if [ -z "$version" ]; then
    echo "webdriver: no WebView2 runtime found" >&2
    exit 1
  fi
  driver="$dir/$version/msedgedriver.exe"
  if [ ! -x "$driver" ]; then
    # Aside until it is whole: what stopped halfway is never taken for the driver.
    aside="$dir/$version/unpacked"
    rm -rf "$aside"
    mkdir -p "$aside"
    zip="$aside/edgedriver.zip"
    curl -fsSL -o "$zip" "https://msedgedriver.microsoft.com/$version/edgedriver_win64.zip"
    # The `tar` of Windows, which reads zip files; Git Bash has its own `tar`, which does not, and not always `unzip`.
    "$(cygpath -S)/tar.exe" -xf "$(cygpath -w "$zip")" -C "$(cygpath -w "$aside")" msedgedriver.exe
    mv "$aside/msedgedriver.exe" "$driver"
    rm -rf "$aside"
  fi
  cygpath -w "$driver"
  ;;
Linux)
  if ! driver="$(command -v WebKitWebDriver)"; then
    echo "webdriver: WebKitWebDriver missing; install webkitgtk-webdriver or webkit2gtk-driver (apt)" >&2
    exit 1
  fi
  echo "$driver"
  ;;
*)
  echo "webdriver: no WebDriver for this system (macOS uses the screenshot sequence)" >&2
  exit 1
  ;;
esac
