// How the scenes treat their reference images; the same rule for the scenes of the app (`compare.ts`) and of the
// components (`vite.config.ts`).

/** `accept` (`UI_ACCEPT`): the current pictures replace the references. `required` (`UI_REFERENCES=required`): every
 *  scene is compared with a reference that was loaded, and one without fails. `ci`: nothing is written, as nobody would
 *  look at it. `none` (`UI_REFERENCES=none`): pictures are taken, and nothing is compared or written. `local`: the first run
 *  writes what is missing. */
export type Mode = "accept" | "required" | "ci" | "none" | "local";

export function mode(env: Record<string, string | undefined>): Mode {
  if (env.UI_ACCEPT) return "accept";
  if (env.UI_REFERENCES === "required") return "required";
  if (env.UI_REFERENCES === "none") return "none";
  return env.CI ? "ci" : "local";
}

/** What becomes of a picture: `write` makes it the reference, `compare` holds it against the reference there is, `fail`
 *  misses one, `render` is content that the scene rendered. The components render without references in the CI of
 *  every push, which loads none; the scenes of the app never run without. */
export function treatment(how: Mode, hasReference: boolean, kind: "app" | "components"): "write" | "compare" | "fail" | "render" {
  if (how === "accept") return "write";
  if (how === "none") return "render";
  if (hasReference) return "compare";
  if (how === "local") return "write";
  return how === "ci" && kind === "components" ? "render" : "fail";
}
