// Shown parts of paths the core sends: absolute ones as the platform writes them, relative ones (keys in the project
// folder) with `/`. Whether a path lies in the project is the core's answer (`ShownPath.relative`), never decided here.

import type { ShownPath } from "./api/bindings";

/** The text of `path`: relative to the project folder if it lies in it, else absolute. */
export function shownText(path: ShownPath): string {
  return path.relative ?? path.path;
}

/** The length of the root of `path`: `C:\`, `/`, `\\server\share\`; 0 for a relative path. */
function rootLength(path: string): number {
  const unc = /^[\\/]{2}[^\\/]+[\\/][^\\/]+[\\/]?/.exec(path);
  if (unc) return unc[0].length;
  if (/^[a-zA-Z]:[\\/]/.test(path)) return 3;
  return /^[\\/]/.test(path) ? 1 : 0;
}

/** Whether `c` separates parts: `/` always, `\` only in an absolute path, since a key in the project folder uses `/`
 *  and a name on Unix may hold a `\`. */
function separates(c: string, absolute: boolean): boolean {
  return c === "/" || (absolute && c === "\\");
}

/** Whether `path` starts at a root (`C:\`, `/`, `\\server\share\`), not in the project folder. */
export function isAbsolute(path: string): boolean {
  return rootLength(path) > 0;
}

/** `path` without separators at its end, but never shorter than its root; and the length of that root. */
function trimmed(path: string): [string, number] {
  const root = rootLength(path);
  let end = path.length;
  while (end > root && separates(path[end - 1], root > 0)) end -= 1;
  return [path.slice(0, end), root];
}

/** Where the last part of `path` starts. */
function lastPart(whole: string, root: number): number {
  for (let i = whole.length - 1; i >= root; i -= 1) if (separates(whole[i], root > 0)) return i + 1;
  return root;
}

/** The last part of `path`, file or folder, with or without a separator at its end; a root is its own name. */
export function fileName(path: string): string {
  const [whole, root] = trimmed(path);
  if (root === whole.length) return whole;
  return whole.slice(lastPart(whole, root));
}

/** The folder `path` lies in: `""` for a name without one, the root itself for a root and what lies directly in it
 *  (`C:\`, `/`, `\\server\share\`). */
export function parentOf(path: string): string {
  const [whole, root] = trimmed(path);
  if (root === whole.length) return whole;
  const start = lastPart(whole, root);
  return start === root ? whole.slice(0, root) : whole.slice(0, start - 1);
}

/** The folders and the file of `path` in order, without its root and empty parts. */
export function partsOf(path: string): string[] {
  const root = rootLength(path);
  const parts: string[] = [];
  let start = root;
  for (let i = root; i <= path.length; i += 1) {
    if (i === path.length || separates(path[i], root > 0)) {
      if (i > start) parts.push(path.slice(start, i));
      start = i + 1;
    }
  }
  return parts;
}

/** The least of each of `paths` that no other one has: the file's name without its extension, with it where only that
 *  differs (`whole`: always), then with as many of its folders as it takes, at last the whole path. One that is there twice is told
 *  by all of its folders. Different paths never get the same. */
export function toldApart(paths: string[], whole = false): string[] {
  const different = [...new Set(paths)];
  const all = different.map((path) => {
    const full = partsOf(path);
    return { full, bare: whole ? full : [...full.slice(0, -1), stemOf(path)] };
  });
  const tail = (parts: string[], n: number) => parts.slice(-n).join("/");
  const names = all.map((own, i) => {
    const twice = paths.indexOf(different[i]) !== paths.lastIndexOf(different[i]);
    for (let n = twice ? own.full.length : 1; n <= own.full.length; n++) {
      for (const form of ["bare", "full"] as const) {
        const text = tail(own[form], n);
        if (all.every((other, j) => j === i || (tail(other.bare, n) !== text && tail(other.full, n) !== text))) return text;
      }
    }
    return different[i];
  });
  return paths.map((path) => names[different.indexOf(path)]);
}

/** Whether `path` names a Markdown file, by its extension. */
export function isMarkdown(path: string): boolean {
  return /\.(md|markdown)$/i.test(path);
}

/** The file name of `path` without its last extension: `bfo-core` for `imports/bfo-core.owl`. A name that only
 *  starts with a dot keeps it. */
export function stemOf(path: string): string {
  const name = fileName(path);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(0, dot) : name;
}
