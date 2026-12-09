// Tests of `.cargo/config.toml`: `node --test ci/checkout.test.mjs`. Needs `cargo`.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const config = join(dirname(fileURLToPath(import.meta.url)), "..", ".cargo", "config.toml");

// What every workspace crate root and build script contains.
const crateMarker = 'const _: &str = env!("NOESIS_CHECKOUT");';
const scriptMarker = 'println!("cargo:rerun-if-env-changed=NOESIS_CHECKOUT");';

// A package that reads the checkout marker the way the workspace crates do, with the given `main` and, if given,
// build script. Its files get an old modification time, as sources that were not touched since.
function checkout(dir, main, build) {
  mkdirSync(join(dir, ".cargo"), { recursive: true });
  mkdirSync(join(dir, "src"), { recursive: true });
  copyFileSync(config, join(dir, ".cargo", "config.toml"));
  const files = { "Cargo.toml": '[package]\nname = "probe"\nversion = "0.1.0"\nedition = "2024"\n\n[workspace]\n' };
  files[join("src", "main.rs")] = `${crateMarker}\n${main}\n`;
  // A script that names what it reads, as tauri-build does, is not rerun for other changed files of the package.
  if (build) {
    files["build.rs"] =
      `fn main() {\n    ${scriptMarker}\n    println!("cargo:rerun-if-changed=build.rs");\n    ${build}\n}\n`;
  }
  const hourAgo = new Date(Date.now() - 3_600_000);
  for (const [name, text] of Object.entries(files)) {
    writeFileSync(join(dir, name), text);
    utimesSync(join(dir, name), hourAgo, hourAgo);
  }
}

const run = (dir, target) =>
  execFileSync("cargo", ["run", "--quiet"], {
    cwd: dir,
    env: { ...process.env, CARGO_TARGET_DIR: target },
    encoding: "utf8",
  }).trim();

// A worktree inside the main checkout, both building into the main checkout's `target/`. Cargo alone tells their
// build output apart only by modification times.
function shared(write) {
  const root = mkdtempSync(join(tmpdir(), "noesis-checkout-"));
  try {
    const main = join(root, "main");
    const worktree = join(main, "worktrees", "other");
    write(main, "main");
    write(worktree, "other");
    const target = join(main, "target");
    return [run(main, target), run(worktree, target), run(main, target), run(worktree, target)];
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

test("a checkout runs its own code after a worktree inside it built into the same target", () => {
  const says = shared((dir, name) => checkout(dir, `fn main() { println!("${name}"); }`));
  assert.deepEqual(says, ["main", "other", "main", "other"]);
});

test("a checkout gets its own build script output after a worktree inside it built into the same target", () => {
  const says = shared((dir) =>
    checkout(
      dir,
      'fn main() { println!("{}", env!("BUILT_IN")); }',
      'println!("cargo:rustc-env=BUILT_IN={}", std::env::var("CARGO_MANIFEST_DIR").unwrap());',
    ),
  );
  assert.deepEqual(says.map((path) => basename(path)), ["main", "other", "main", "other"]);
});
