// Image comparison of the app scenes: the current picture against the reference of
// this system in `ui/e2e/references/<os>/app/` (not versioned), counted in differing pixels with anti-aliasing left
// out; the current picture and the difference go to `target/ui-scenes/<os>/app/`. Without a reference the first
// local run writes one (the user looks at it); `UI_ACCEPT=1` replaces the references; in CI and where the references of
// CI are required (`mode.ts`) a missing one is a failure that asks for an accepting run (`just ui-accept`: `ui-tests.yml`
// with `accept`).

import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import pixelmatch from "pixelmatch";
import { PNG } from "pngjs";
import { type Mode, mode, treatment } from "./mode";

/** The root of the repository. */
const ROOT = resolve(import.meta.dirname, "../../..");

/** The folder name of this system: `windows`, `linux`, `macos`. */
export const OS = ({ win32: "windows", linux: "linux", darwin: "macos" } as Record<string, string>)[process.platform] ?? process.platform;

/** Differing pixels a scene may have and still match: the noise of the renderer between runs of one scene (0 for
 *  every scene over four runs on Windows), far below a border moved by one pixel (1 600 pixels for a
 *  vertical one at 800 px, 3 200 at the 200 % scale of that screen; `compare.test.ts`). */
export const TOLERANCE = 40;

/** The reference images of this system, `kind` is `app` (the scenes of the app) or `components`. */
const referenceDir = (kind: string, root: string) => join(root, "ui", "e2e", "references", OS, kind);
/** Where the current picture and the difference image of a scene go. */
export const outputDir = (kind = "app", root = ROOT) => join(root, "target", "ui-scenes", OS, kind);

export type Verdict =
  /** The reference was written (first run, or accepted). */
  | { kind: "written"; reference: string }
  /** The picture matches the reference within the tolerance. */
  | { kind: "match"; mismatched: number }
  /** The picture differs; the current picture and the difference image are on disk. */
  | { kind: "mismatch"; mismatched: number; current: string; diff: string; reference: string }
  /** Only taken (`UI_REFERENCES=none`). */
  | { kind: "taken"; current: string }
  /** No reference and none may be written. */
  | { kind: "missing"; reference: string; current: string };

/** Compares the PNG `current` with the reference `name` of `kind`, below the repository `root`. The pictures on disk are
 *  those of this comparison: a difference image an earlier one left goes. */
export function compare(name: string, current: Buffer, kind = "app", how: Mode = mode(process.env), root = ROOT): Verdict {
  const reference = join(referenceDir(kind, root), `${name}.png`);
  const out = outputDir(kind, root);
  mkdirSync(out, { recursive: true });
  const currentPath = join(out, `${name}.png`);
  const diffPath = join(out, `${name}.diff.png`);
  rmSync(diffPath, { force: true });
  writeFileSync(currentPath, current);
  const what = treatment(how, existsSync(reference), "app");
  if (what === "write") {
    mkdirSync(referenceDir(kind, root), { recursive: true });
    writeFileSync(reference, current);
    return { kind: "written", reference };
  }
  if (what === "render") return { kind: "taken", current: currentPath };
  if (what !== "compare") return { kind: "missing", reference, current: currentPath };
  const result = diff(PNG.sync.read(readFileSync(reference)), PNG.sync.read(current));
  if (result.mismatched <= TOLERANCE) return { kind: "match", mismatched: result.mismatched };
  writeFileSync(diffPath, PNG.sync.write(result.image));
  return { kind: "mismatch", mismatched: result.mismatched, current: currentPath, diff: diffPath, reference };
}

/** What is wrong with `file`, the copy of the reference `name` kept in the repository, where the references of CI were
 *  loaded: it shows another state than the accepted one. `null` if nothing is, also without a copy, which waits for its
 *  picture to be accepted. */
export function notTakenOver(name: string, kind: string, file: string, how: Mode = mode(process.env), root = ROOT): string | null {
  const reference = join(referenceDir(kind, root), `${name}.png`);
  if (how !== "required" || !existsSync(reference) || !existsSync(file)) return null;
  const { mismatched } = diff(PNG.sync.read(readFileSync(reference)), PNG.sync.read(readFileSync(file)));
  return mismatched <= TOLERANCE ? null : `${file} is not the accepted ${name} (${mismatched} differing pixels); run \`just readme-accepted\``;
}

/** The differing pixels of two images and the difference image (the reference greyed, differences in red).
 *  Different sizes count as every pixel of the larger size. */
export function diff(reference: PNG, current: PNG): { mismatched: number; image: PNG } {
  const width = Math.max(reference.width, current.width);
  const height = Math.max(reference.height, current.height);
  const image = new PNG({ width, height });
  if (reference.width !== current.width || reference.height !== current.height) {
    // Pads both to the larger size, so the difference image still shows where they differ.
    const a = pad(reference, width, height);
    const b = pad(current, width, height);
    pixelmatch(a.data, b.data, image.data, width, height, { threshold: 0 });
    return { mismatched: width * height, image };
  }
  // `threshold: 0`: both pictures come from one renderer, so every color difference counts (the island and the
  // environment of the dark theme differ less than pixelmatch's default threshold); anti-aliasing is left out.
  const mismatched = pixelmatch(reference.data, current.data, image.data, width, height, { threshold: 0, includeAA: false });
  return { mismatched, image };
}

function pad(png: PNG, width: number, height: number): PNG {
  const out = new PNG({ width, height });
  PNG.bitblt(png, out, 0, 0, png.width, png.height, 0, 0);
  return out;
}

/** A short text of `verdict` for the test's failure. */
export function describe(verdict: Verdict): string {
  switch (verdict.kind) {
    case "written":
      return `reference written: ${verdict.reference}`;
    case "taken":
      return `taken: ${verdict.current}`;
    case "match":
      return `matches (${verdict.mismatched} differing pixels)`;
    case "mismatch":
      return `${verdict.mismatched} differing pixels (tolerance ${TOLERANCE}); current ${verdict.current}, difference ${verdict.diff}, reference ${verdict.reference}`;
    case "missing":
      return `no reference ${verdict.reference}; run \`just ui-accept\` (\`ui-tests.yml\` with \`accept\`) after looking at ${verdict.current}`;
  }
}
