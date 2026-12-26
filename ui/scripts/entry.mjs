// Whether a script was called or only imported. The scripts of `ci/` and `site/` ask here too.
import { realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";

/** Whether the module `url` (its `import.meta.url`) is the script Node was started with, whatever link led there: Node
 *  resolves the links in the address of a module, but not in what it was called by.
 *  @param {string} url */
export function isEntry(url) {
  const called = process.argv[1];
  if (!called) return false;
  try {
    return realpathSync.native(called) === realpathSync.native(fileURLToPath(url));
  } catch {
    // What stands there is no file, but an argument of `node -e`.
    return false;
  }
}
