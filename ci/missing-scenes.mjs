// The scenes of the app a run did not compare: `node ci/missing-scenes.mjs <references> <pictures>`, the folders of the
// accepted references and of the pictures the run took, both per scale (`100/welcome-dark.png`). A run that stopped
// early (a time limit, a start that failed) leaves references nobody compared; each is named, and any fails. So does a
// folder without references: there was nothing to compare with.
import { existsSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

/** The PNG files below `dir`, `/`-separated, without difference images; none if there is no such folder. */
function pictures(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { recursive: true })
    .map((file) => file.replaceAll("\\", "/"))
    .filter((file) => file.endsWith(".png") && !file.endsWith(".diff.png"))
    .sort();
}

/** The scenes in `references` without a picture in `taken`. */
export function notCompared(references, taken) {
  const done = new Set(pictures(taken));
  return pictures(references).filter((file) => !done.has(file));
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [references, taken] = process.argv.slice(2);
  if (!references || !taken) {
    console.error("usage: node ci/missing-scenes.mjs <references> <pictures>");
    process.exit(2);
  }
  const missing = notCompared(references, taken);
  for (const file of missing) console.log(`not compared: ${file.replace(/\.png$/, "")}`);
  const all = pictures(references).length;
  const error = process.env.GITHUB_ACTIONS ? "::error::" : "";
  if (all === 0) {
    console.log(`${error}no accepted scenes in ${references}: nothing was compared`);
    process.exitCode = 1;
  } else if (missing.length === 0) {
    console.log(`all ${all} accepted scenes have a picture of this run`);
  } else {
    console.log(`${error}${missing.length} of ${all} accepted scenes were not compared: not reached, or removed or renamed since (then accept again)`);
    process.exitCode = 1;
  }
}
