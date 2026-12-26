// The screenshots the pages show: scenes of the UI tests, in both themes. They are not part of the repository;
// `node scripts/screens.mjs [folder]` copies those the pages name from a folder of reference images.
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { isEntry } from "../../ui/scripts/entry.mjs";

const SITE = fileURLToPath(new URL("..", import.meta.url));
const PAGES = join(SITE, "src/content/docs");
const TARGET = join(SITE, "src/assets/screens");
/** Linux: its window has no path of a home folder in it. */
const SOURCE = join(SITE, "../ui/e2e/references/linux/app/100");

/** The scenes that `<Screenshot scene="…">` names in `text`. */
export function scenesIn(text) {
  return [...text.matchAll(/<Screenshot\b[^>]*?\sscene="([^"]*)"/g)].map(([, scene]) => scene);
}

/** The scenes the pages name, each once. */
export function namedScenes() {
  const pages = readdirSync(PAGES, { recursive: true }).filter((file) => /\.mdx$/.test(file));
  return [...new Set(pages.flatMap((page) => scenesIn(readFileSync(join(PAGES, page), "utf8"))))].sort();
}

/** The images of `scene` in the dark and the light theme from `images` (file name to image), `null` without both; an
 *  error if they are `required`. */
export function screensOf(scene, images, required) {
  const [dark, light] = ["dark", "light"].map((theme) => images[`${scene}-${theme}.png`]);
  if (dark && light) return { dark, light };
  if (required) throw new Error(`no screenshots of the scene ${scene}: run \`just site-screens\``);
  return null;
}

if (isEntry(import.meta.url)) {
  const source = process.argv[2] ? resolve(process.argv[2]) : SOURCE;
  mkdirSync(TARGET, { recursive: true });
  const missing = namedScenes()
    .flatMap((scene) => [`${scene}-dark.png`, `${scene}-light.png`])
    .filter((file) => {
      if (!existsSync(join(source, file))) return true;
      copyFileSync(join(source, file), join(TARGET, file));
      console.log(file);
      return false;
    });
  for (const file of missing) console.error(`${file} is not in ${source}`);
  process.exitCode = missing.length === 0 ? 0 : 1;
}
