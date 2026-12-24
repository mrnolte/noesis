// `webdriver.sh` loads the driver of the WebView2 version the registry names, and nothing without one.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { bash } from "./support/shell.mjs";

const script = join(dirname(fileURLToPath(import.meta.url)), "webdriver.sh");

/** Where the runtime may be registered, in the order the script looks. */
const PLACES = ["HKLM\\SOFTWARE\\WOW6432Node", "HKLM\\SOFTWARE", "HKCU\\SOFTWARE"];

/**
 * Runs a copy of the script as on Windows, with a registry that answers `versions` for the three places (`null`: no
 * entry there), with `runs` as its command line; returns the run and the addresses it loaded from.
 */
function run(versions, runs = "bash ci/webdriver.sh") {
  const dir = mkdtempSync(join(tmpdir(), "noesis-webdriver-"));
  try {
    mkdirSync(join(dir, "ci"));
    mkdirSync(join(dir, "bin"));
    copyFileSync(script, join(dir, "ci", "webdriver.sh"));
    const program = (name, text) => writeFileSync(join(dir, "bin", name), `#!/usr/bin/env bash\n${text}\n`, { mode: 0o755 });
    const answers = PLACES.map((place, i) =>
      versions[i] === null
        ? ""
        : `[[ "$2" == '${place}\\Microsoft'* ]] && { printf '\\r\\n    pv    REG_SZ    %s\\r\\n' '${versions[i]}'; exit 0; }`,
    );
    program("uname", "echo MINGW64_NT-10.0");
    program("reg", `${answers.join("\n")}\nexit 1`);
    program("curl", 'echo "${@: -1}" >> loaded; while [ "$1" != -o ]; do shift; done; echo zip > "$2"');
    // The `tar` of Windows, below the system folder `cygpath -S` names.
    program("tar.exe", 'while [ "$1" != -C ]; do shift; done; echo driver > "$2/msedgedriver.exe"; chmod +x "$2/msedgedriver.exe"; [ ! -e broken ]');
    program("cygpath", 'if [ "$1" = -S ]; then echo "$PWD/bin"; else echo "${@: -1}"; fi');
    const result = spawnSync(bash(), ["-c", 'export PATH="$PWD/bin:$PATH"; eval "$0"', runs], { cwd: dir, encoding: "utf8" });
    assert.ifError(result.error);
    const loaded = join(dir, "loaded");
    return { ...result, loaded: existsSync(loaded) ? readFileSync(loaded, "utf8").trim().split("\n") : [] };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const VERSION = "143.0.3650.96";

test("the driver of the first valid version is loaded, wherever it is registered", () => {
  for (const at of PLACES.keys()) {
    for (const invalid of at === 0 ? [null] : ["", "0.0.0.0"]) {
      const versions = PLACES.map((_, i) => (i === at ? VERSION : i < at ? invalid : "1.2.3.4"));
      const { status, stdout, stderr, loaded } = run(versions);
      assert.equal(status, 0, `${JSON.stringify(versions)}: ${stderr}`);
      assert.deepEqual(loaded, [`https://msedgedriver.microsoft.com/${VERSION}/edgedriver_win64.zip`]);
      assert.match(stdout, new RegExp(`/${VERSION.replaceAll(".", "\\.")}/msedgedriver\\.exe`));
    }
  }
});

test("a driver that did not unpack whole is loaded again", () => {
  const { status, stdout, stderr, loaded } = run(
    [VERSION, null, null],
    "touch broken; bash ci/webdriver.sh && exit 9; rm broken; bash ci/webdriver.sh && bash ci/webdriver.sh",
  );
  assert.equal(status, 0, stderr);
  assert.equal(loaded.length, 2);
  assert.match(stdout, /msedgedriver\.exe\n.*msedgedriver\.exe\n$/);
});

test("without a valid version nothing is loaded", () => {
  for (const versions of [
    [null, null, null],
    ["", "", ""],
    ["0.0.0.0", "0.0.0.0", "0.0.0.0"],
    [null, "", "0.0.0.0"],
    ["0.0.0.0", null, "unknown"],
  ]) {
    const { status, stderr, loaded } = run(versions);
    assert.equal(status, 1, JSON.stringify(versions));
    assert.match(stderr, /no WebView2 runtime/);
    assert.deepEqual(loaded, []);
  }
});
