// `corpus/fetch.sh`, run on a copy with a manifest of its own: no download, only the checksum check of a committed
// file.
import assert from "node:assert/strict";
import { spawnSync, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = join(fileURLToPath(import.meta.url), "..", "..");

/** Git Bash on Windows (the `bash` on PATH there is usually WSL), plain bash elsewhere. */
function bash() {
  if (process.platform !== "win32") return "bash";
  const exec = execFileSync("git", ["--exec-path"], { encoding: "utf8" }).trim();
  return join(exec, "..", "..", "..", "bin", "bash.exe");
}

/** Runs `fetch.sh --verify` in a folder with `manifest` and one committed file `a.txt`. */
function verify(manifest) {
  const dir = mkdtempSync(join(tmpdir(), "noesis-fetch-"));
  try {
    copyFileSync(join(root, "corpus", "fetch.sh"), join(dir, "fetch.sh"));
    writeFileSync(join(dir, "a.txt"), "a\n");
    writeFileSync(join(dir, "manifest.tsv"), manifest);
    return spawnSync(bash(), [join(dir, "fetch.sh"), "--verify"], { encoding: "utf8" });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const sum = createHash("sha256").update("a\n").digest("hex");
const header = "path\tformat\texpect\tsource\tsha256\tlicense\tgroup\n";
const row = `a.txt\ttext\tok\tlocal\t${sum}\tGPL-3.0-or-later\tsmall`;

test("fetch checks a last manifest row that ends with a line break", () => {
  const run = verify(`${header}${row}\n`);
  assert.equal(run.status, 0, run.stderr);
  assert.match(run.stdout, /1 unchanged/);
});

test("fetch checks a last manifest row without a line break", () => {
  const run = verify(`${header}${row}`);
  assert.equal(run.status, 0, run.stderr);
  assert.match(run.stdout, /1 unchanged/);
});

test("fetch fails on a last manifest row without a line break whose file changed", () => {
  const run = verify(`${header}${row.replace(sum, "0".repeat(64))}`);
  assert.notEqual(run.status, 0);
  assert.match(run.stderr, /checksum mismatch/);
});

test("every local manifest row has the checksum of its committed file", () => {
  // `fetch.sh --verify` on the real manifest would also ask for the third-party files, which a checkout need not have.
  const manifest = readFileSync(join(root, "corpus", "manifest.tsv"), "utf8");
  const local = manifest.split(/\r?\n/).filter((line) => line.split("\t")[3] === "local");
  const dir = mkdtempSync(join(tmpdir(), "noesis-local-"));
  try {
    copyFileSync(join(root, "corpus", "fetch.sh"), join(dir, "fetch.sh"));
    for (const line of local) {
      const path = line.split("\t")[0];
      mkdirSync(dirname(join(dir, path)), { recursive: true });
      copyFileSync(join(root, "corpus", path), join(dir, path));
    }
    writeFileSync(join(dir, "manifest.tsv"), `${header}${local.join("\n")}\n`);
    const run = spawnSync(bash(), [join(dir, "fetch.sh"), "--verify"], { encoding: "utf8" });
    assert.equal(run.status, 0, `update the checksum in corpus/manifest.tsv:\n${run.stderr}`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

