// `own-desktop.ps1` runs a command on a desktop no screen shows, and leaves none of its programs behind.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { setTimeout as pause } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const script = join(dirname(fileURLToPath(import.meta.url)), "own-desktop.ps1");
const elsewhere = process.platform === "win32" ? null : "Windows only";
const through = (...command) => ["-NoLogo", "-NoProfile", "-File", script, ...command];

/** What `command` prints through the script, with `env` added to the environment. */
function run(command, env = {}) {
  const result = spawnSync("pwsh", through(...command), { encoding: "utf8", env: { ...process.env, NOESIS_UI_SHOW: "", ...env } });
  assert.ifError(result.error);
  return result;
}

/** Prints the name of the desktop a program runs on. */
const DESKTOP = `Add-Type -Name D -Namespace N -MemberDefinition '
  [DllImport("user32")] public static extern IntPtr GetThreadDesktop(uint thread);
  [DllImport("kernel32")] public static extern uint GetCurrentThreadId();
  [DllImport("user32", CharSet = CharSet.Unicode)] public static extern bool GetUserObjectInformationW(IntPtr of, int what, System.Text.StringBuilder name, int size, out int needed);'
  $name = [Text.StringBuilder]::new(256); $needed = 0
  [void][N.D]::GetUserObjectInformationW([N.D]::GetThreadDesktop([N.D]::GetCurrentThreadId()), 2, $name, 512, [ref]$needed)
  "$name $env:NOESIS_OWN_DESKTOP"`;
const encoded = Buffer.from(DESKTOP, "utf16le").toString("base64");
const desktopOf = (env) => run(["pwsh", "-NoProfile", "-EncodedCommand", encoded], env).stdout.trim();

test("the command runs on a desktop of its own, or on the one of the user to watch it", (t) => {
  if (elsewhere) return t.skip(elsewhere);
  assert.match(desktopOf({}), /^noesis-ui-\d+ 1$/);
  assert.doesNotMatch(desktopOf({ NOESIS_UI_SHOW: "1" }), /noesis-ui|1$/);
});

test("arguments, output and exit code go through", (t) => {
  if (elsewhere) return t.skip(elsewhere);
  const print = "console.log(JSON.stringify(process.argv.slice(1))); console.error('said'); process.exit(7)";
  const args = ["two words", 'a "quote"', "end\\", "--flag"];
  const { status, stdout, stderr } = run(["node", "-e", print, "--", ...args]);
  assert.deepEqual(JSON.parse(stdout), args);
  assert.match(stderr, /said/);
  assert.equal(status, 7);
  assert.notEqual(run(["no-such-program"]).status, 0);
});

/** Whether the process `pid` runs. */
function runs(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

/** Starts a command that leaves a program of its own running, and gives the ids of both, once `end` was called and time
 *  went by; `ends`: the command ends by itself. */
async function leftBehind(ends, end) {
  const dir = mkdtempSync(join(tmpdir(), "noesis-own-desktop-"));
  try {
    const file = join(dir, "pids");
    const command = join(dir, "command.cjs");
    writeFileSync(
      command,
      `const { spawn } = require("node:child_process");
      const child = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], { detached: true, stdio: "ignore" });
      child.unref();
      require("node:fs").writeFileSync(process.argv[2], process.pid + " " + child.pid + " ");
      ${ends ? "" : "setInterval(() => {}, 1000);"}`,
    );
    // A program between the test and the script, which stands for `just`.
    const starter = spawn("cmd", ["/d", "/c", "pwsh", ...through("node", command, file)], {
      stdio: "ignore",
      env: { ...process.env, NOESIS_UI_SHOW: "" },
    });
    const ended = new Promise((done) => starter.once("exit", done));
    const until = Date.now() + 30_000;
    while (!existsSync(file) || !readFileSync(file, "utf8").endsWith(" ")) {
      assert.ok(Date.now() < until, "the command did not start");
      await pause(50);
    }
    const pids = readFileSync(file, "utf8").trim().split(" ").map(Number);
    end(starter);
    await ended;
    for (let i = 0; i < 100 && pids.some(runs); i++) await pause(50);
    return pids.filter(runs);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("no program stays when the command ends or when who started the script is killed", async (t) => {
  if (elsewhere) return t.skip(elsewhere);
  assert.deepEqual(await leftBehind(true, () => {}), []);
  assert.deepEqual(await leftBehind(false, (starter) => starter.kill()), []);
});
