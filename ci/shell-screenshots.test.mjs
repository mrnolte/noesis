// `shell-screenshots.sh` counts only the pictures its own run took (`shell.yml`).
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = join(fileURLToPath(import.meta.url), "..", "shell-screenshots.sh");

/** Git Bash on Windows (the `bash` on PATH there is usually WSL), plain bash elsewhere. */
function bash() {
  if (process.platform !== "win32") return "bash";
  const exec = execFileSync("git", ["--exec-path"], { encoding: "utf8" }).trim();
  return join(exec, "..", "..", "..", "bin", "bash.exe");
}

/** The steps the script expects, from its own list. */
function steps() {
  const list = readFileSync(script, "utf8").match(/^steps=\(([^)]*)\)/m);
  assert.ok(list, "no list of steps");
  return list[1].trim().split(/\s+/);
}

test("a second run into the same folder fails when it misses a step the first one took", () => {
  const dir = mkdtempSync(join(tmpdir(), "noesis-shots-")).replaceAll("\\", "/");
  try {
    const printed = `${dir}/printed.txt`;
    const app = `${dir}/app.sh`;
    const capture = `${dir}/capture.sh`;
    writeFileSync(app, `#!/usr/bin/env bash\ncat '${printed}'\n`, { mode: 0o755 });
    writeFileSync(capture, `#!/usr/bin/env bash\necho picture > "$1"\n`, { mode: 0o755 });
    const run = () =>
      spawnSync(bash(), [script, `${dir}/out`], { encoding: "utf8", env: { ...process.env, APP: app, CAPTURE: capture } });
    const all = steps();
    writeFileSync(printed, all.map((step) => `NOESIS-SCREENSHOT ${step}\n`).join(""));
    const first = run();
    assert.equal(first.status, 0, first.stderr);
    const lost = all[3];
    writeFileSync(printed, all.filter((step) => step !== lost).map((step) => `NOESIS-SCREENSHOT ${step}\n`).join(""));
    const second = run();
    assert.equal(second.status, 1, "the picture of the first run counted for the second");
    assert.match(second.stderr, new RegExp(`missing picture: ${lost}\\b`));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
