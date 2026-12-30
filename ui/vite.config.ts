import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { playwright } from "@vitest/browser-playwright";
import { defineConfig } from "vitest/config";
import { mode as referenceMode, treatment } from "./e2e/support/mode.ts";
import { buildInputs } from "./scripts/build-inputs.mjs";

/** The folder of the reference images per system: `windows`, `linux`, `macos`. */
const os = ({ win32: "windows", linux: "linux", darwin: "macos" } as Record<string, string>)[process.platform] ?? process.platform;
const references = (root: string) => resolve(root, "e2e/references", os, "components");
/** Where the current and the difference image of a failed scene go. */
const diffs = (root: string) => resolve(root, "../target/ui-scenes", os, "components");

// Vitest lets this variable win over `fileParallelism: false`: a run with a limit drove that many apps at once, which take
// the focus and the cores from each other until they miss their time limits. As the option of the whole run it holds for
// the unit tests alone.
const workers = process.env.VITEST_MAX_WORKERS;
delete process.env.VITEST_MAX_WORKERS;

export default defineConfig(({ mode }) => ({
  // `buildInputs`: the files the build read, for `scripts/build-if-changed.mjs`.
  plugins: [svelte(), buildInputs()],
  // The logo comes from the app icons (`Logo.svelte`), the words from `locales/`.
  // Vitest writes the images of a failed scene only to a folder allowed here; the scenes of the settings show the
  // options as the core exports them.
  server: { fs: { allow: [".", "../app/icons", "../locales", ...(mode === "test" ? [diffs(import.meta.dirname), "../crates/api/tests/snapshots"] : [])] } },
  // Five pages: project windows, the welcome window, the start window, tool
  // windows and editor windows in windows of their own; relative to the root.
  build: {
    rollupOptions: {
      input: { main: "index.html", welcome: "welcome.html", splash: "splash.html", tool: "tool.html", editor: "editor.html" },
    },
  },
  // Components mount in jsdom in the tests (Vitest runs in mode `test`), so Svelte's browser build is needed there.
  resolve: mode === "test" ? { conditions: ["browser"] } : undefined,
  // Projects: `unit` mounts components in jsdom; `components` renders scenes of components
  // in Chromium and compares them with reference images; `flows` drives the built app over WebDriver
  // (`just ui-flows`), in Node, one file at a time, with long time limits.
  test: {
    maxWorkers: workers ? Number(workers) : undefined,
    projects: [
      // The unit tests, and the self-test of the image comparison of the app scenes (`e2e/support/compare.test.ts`).
      {
        extends: true,
        // A test that reads all sources takes seconds on a machine that builds beside it.
        test: { name: "unit", include: ["src/**/*.test.ts", "e2e/support/**/*.test.ts"], environment: "jsdom", testTimeout: 30_000 },
      },
      {
        extends: true,
        test: {
          name: "components",
          include: ["src/**/*.scene.ts"],
          // Vitest leaves CSS out unless told; the scenes are about how it looks.
          css: true,
          // One file at a time: several pages loading at once in the browser failed to import their modules.
          fileParallelism: false,
          browser: {
            enabled: true,
            headless: true,
            // Scale 1 and grey-scale text, as the app scenes, so pictures do not depend on the display.
            provider: playwright({ launchOptions: { args: ["--force-device-scale-factor=1", "--disable-lcd-text"] } }),
            instances: [{ browser: "chromium" }],
            viewport: { width: 1280, height: 800 },
            screenshotFailures: false,
            expect: {
              toMatchScreenshot: {
                resolveScreenshotPath: ({ root, arg, ext }) => resolve(references(root), `${arg}${ext}`),
                resolveDiffPath: ({ root, arg, ext }) => resolve(diffs(root), `${arg}${ext}`),
              },
            },
            commands: {
              // What becomes of the picture of the scene `name` (`scene.ts`). The images an earlier comparison of it left
              // go: Vitest writes some only for a difference and removes none.
              pictureOf: ({ project }, name: string) => {
                for (const part of ["reference", "actual", "diff"]) {
                  rmSync(resolve(diffs(project.config.root), `${name}-${part}.png`), { force: true });
                }
                const hasReference = existsSync(resolve(references(project.config.root), `${name}.png`));
                return treatment(referenceMode(process.env), hasReference, "components");
              },
              // The first image of a scene becomes its reference (the user looks at it).
              writeReference: ({ project }, name: string, base64: string) => {
                const dir = references(project.config.root);
                mkdirSync(dir, { recursive: true });
                writeFileSync(resolve(dir, `${name}.png`), Buffer.from(base64, "base64"));
              },
            },
          },
        },
      },
      {
        test: {
          name: "flows",
          // A picture of the app's window for every failed test (`target/ui-scenes/<os>/failures/`).
          setupFiles: ["e2e/support/failures.ts"],
          include: ["e2e/flows/**/*.test.ts"],
          environment: "node",
          fileParallelism: false,
          testTimeout: 180_000,
          // Start and first checks: on the CI runner the checks of acme-mfg take minutes (`idle`).
          hookTimeout: 420_000,
        },
      },
      // The scenes of the app (`just ui-scenes`): pictures of the app over WebDriver against the
      // references in `e2e/references/<os>/app/`.
      {
        test: {
          name: "scenes",
          // A picture of the app's window for every failed test (`target/ui-scenes/<os>/failures/`).
          setupFiles: ["e2e/support/failures.ts"],
          include: ["e2e/scenes/**/*.test.ts"],
          environment: "node",
          fileParallelism: false,
          testTimeout: 180_000,
          // Start and first checks: on the CI runner the checks of acme-mfg take minutes (`idle`).
          hookTimeout: 420_000,
        },
      },
      // What runs at night and by its recipe only (`just ui-nightly`): seldom broken, and minutes long. The scenes apart
      // from the flows: only scenes become references.
      ...(["scenes", "flows"] as const).map((kind) => ({
        test: {
          name: `nightly-${kind}`,
          setupFiles: ["e2e/support/failures.ts"],
          include: [`e2e/nightly/${kind}/**/*.test.ts`],
          environment: "node" as const,
          fileParallelism: false,
          testTimeout: kind === "scenes" ? 240_000 : 300_000,
          hookTimeout: 420_000,
        },
      })),
    ],
  },
}));
