// Checks that nothing shows an object as text: „[object Object]“ for a message that was not worded. TypeScript lets an
// expression between braces, in a template literal or next to `+` have any type. Here it checks a copy of the UI in
// which each of these stands in a call that takes only what reads as text.

import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { children, parsed, SOURCES, sourceFiles } from "./user-text.mjs";
import { isEntry } from "./entry.mjs";

const ui = join(dirname(fileURLToPath(import.meta.url)), "..");
const copy = join(ui, ".shown");

/** @typedef {any} Node */

const DECLARED = `/** What reads as text where it is shown. */
type Shown = string | number | bigint | boolean | null | undefined;
declare function __shown<const T extends Shown>(value: T): T;
declare function __list<T extends readonly Shown[]>(value: T): T;
`;

/** `text` of `file` with every shown expression in a call of its own.
 *  @type {(file: string, text: string) => string} */
export function guarded(file, text) {
  const { ast, offset } = parsed(file, text);
  /** @type {{ at: number, text: string }[]} */
  const edits = [];
  const wrap = (/** @type {Node} */ node, name = "__shown") => {
    edits.push({ at: node.start - offset, text: `${name}(` }, { at: node.end - offset, text: ")" });
  };
  /** @type {(node: Node) => void} */
  const walk = (node) => {
    if (node.type.startsWith("TS") && !node.expression) return;
    if (node.type === "ImportDeclaration" || node.type === "StyleSheet") return;
    if (node.type === "Fragment") for (const child of node.nodes) if (child.type === "ExpressionTag") wrap(child.expression);
    // Several parts make a text; one alone keeps its type, which the attribute checks.
    if ((node.type === "Attribute" || node.type === "StyleDirective") && Array.isArray(node.value) && node.value.length > 1) {
      for (const part of node.value) if (part.type === "ExpressionTag") wrap(part.expression);
    }
    if (node.type === "TemplateLiteral") for (const expression of node.expressions) wrap(expression);
    if (node.type === "BinaryExpression" && node.operator === "+") for (const side of [node.left, node.right]) if (side.type !== "Literal") wrap(side);
    // Of a list, not `RangeSet.join`, which joins something else.
    if (node.type === "CallExpression" && node.callee.type === "MemberExpression" && node.callee.property.name === "join" && !/^\p{Lu}/u.test(node.callee.object.name ?? "")) {
      wrap(node.callee.object, "__list");
    }
    children(node, walk);
  };
  walk(ast);
  // Calls that start at one place open from the outside in, those that end there close in any order.
  const order = edits.map((edit, index) => ({ ...edit, index })).sort((a, b) => a.at - b.at || (a.text === ")" ? 0 : 1) - (b.text === ")" ? 0 : 1) || a.index - b.index);
  let out = "";
  let done = 0;
  for (const edit of order) {
    out += text.slice(done, edit.at) + edit.text;
    done = edit.at;
  }
  return out + text.slice(done);
}

if (isEntry(import.meta.url)) {
  rmSync(copy, { recursive: true, force: true });
  mkdirSync(copy);
  cpSync(SOURCES, join(copy, "src"), { recursive: true, filter: (path) => !/\.test\.ts$/.test(path) });
  for (const path of sourceFiles(SOURCES)) {
    const name = relative(SOURCES, path);
    if (!name.endsWith("bindings.ts")) writeFileSync(join(copy, "src", name), guarded(name, readFileSync(path, "utf8")));
  }
  writeFileSync(join(copy, "src/shown.d.ts"), DECLARED);
  writeFileSync(join(copy, "tsconfig.json"), JSON.stringify({ extends: "../tsconfig.json", compilerOptions: { noUnusedLocals: false }, include: ["src/**/*.ts", "src/**/*.svelte"] }));
  const checked = spawnSync("pnpm", ["exec", "svelte-check", "--tsconfig", ".shown/tsconfig.json", "--threshold", "error", "--output", "human"], { cwd: ui, stdio: "inherit", shell: true });
  if (checked.status === 0) rmSync(copy, { recursive: true, force: true });
  process.exit(checked.status ?? 1);
}
