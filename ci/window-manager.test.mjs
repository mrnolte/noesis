// `with-window-manager.sh` runs a command with an optional window manager beside it (`ui-tests.yml`).
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = join(fileURLToPath(import.meta.url), "..", "with-window-manager.sh");

/** Git Bash on Windows (the `bash` on PATH there is usually WSL), plain bash elsewhere. */
function bash() {
  if (process.platform !== "win32") return "bash";
  const exec = execFileSync("git", ["--exec-path"], { encoding: "utf8" }).trim();
  return join(exec, "..", "..", "..", "bin", "bash.exe");
}

const run = (env, ...command) => spawnSync(bash(), [script, ...command], { encoding: "utf8", env: { ...process.env, ...env } });

test("without a window manager the command runs alone with its exit code", () => {
  assert.equal(run({ WINDOW_MANAGER: "" }, "true").status, 0);
  assert.equal(run({ WINDOW_MANAGER: "" }, "false").status, 1);
});

test("the window manager runs while the command does and ends with it", () => {
  const dir = mkdtempSync(join(tmpdir(), "noesis-wm-"));
  try {
    const started = join(dir, "started").replaceAll("\\", "/");
    const manager = join(dir, "manager.sh").replaceAll("\\", "/");
    writeFileSync(manager, `#!/usr/bin/env bash\necho $$ > '${started}'\nexec sleep 30\n`, { mode: 0o755 });
    const result = run({ WINDOW_MANAGER: manager }, "bash", "-c", `test -s '${started}' && exit 3`);
    assert.equal(result.status, 3, result.stderr);
    assert.ok(existsSync(started));
    const pid = execFileSync(bash(), ["-c", `cat '${started}'`], { encoding: "utf8" }).trim();
    assert.notEqual(spawnSync(bash(), ["-c", `kill -0 ${pid}`]).status, 0, "the window manager still runs");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
