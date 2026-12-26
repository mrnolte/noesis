// Runs Astro with the given arguments, without the usage data it would send.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const site = fileURLToPath(new URL("..", import.meta.url));
const astro = fileURLToPath(new URL("./bin/astro.mjs", import.meta.resolve("astro/package.json")));

const run = spawnSync(process.execPath, [astro, ...process.argv.slice(2)], {
  cwd: site,
  stdio: "inherit",
  env: { ...process.env, ASTRO_TELEMETRY_DISABLED: "1" },
});
if (run.error) throw run.error;
process.exitCode = run.status ?? 1;
