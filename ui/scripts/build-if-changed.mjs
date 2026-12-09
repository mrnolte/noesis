// Builds the UI (`vite build`) only if its inputs changed since the last build: the run configuration "UI Build"
// calls this before every start of the app. A build rewrites every file in `dist/`, which Tauri embeds into the
// `app` crate, so an unneeded build costs a recompile of `app` on every start.
//
// The inputs are the files the last build read and the configuration (`build-inputs.mjs`). Without a list it builds;
// a failed build leaves the stamp as it was. `--force` builds in any case.

import { execSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { freshness, settle } from "./build-inputs.mjs";

const root = fileURLToPath(new URL("..", import.meta.url));

const was = freshness(root);
if (was.fresh && !process.argv.includes("--force")) {
  console.log("UI unchanged since the last build; dist/ kept.");
} else {
  execSync("vite build", { cwd: root, stdio: "inherit" });
  settle(root, was);
}
