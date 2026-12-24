// Finds words for the user that stand in the code of the UI instead of the resources (`locales/`), in the syntax trees
// of the components and the TypeScript files.

import { readdirSync, readFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parse } from "svelte/compiler";

/** The sources of the UI. */
export const SOURCES = resolve(fileURLToPath(import.meta.url), "../../src");

/** Attributes of elements that show or are read out. */
const SHOWN = new Set(["title", "placeholder", "alt", "label", "aria-label", "aria-description", "aria-roledescription", "aria-valuetext", "aria-placeholder"]);

/** Properties that hold words by their name, whatever these read like. */
const TELLING = new Set(["blocked", "caption", "group", "heading", "hint", "label", "many", "noun", "one", "placeholder", "plural", "reason", "text", "tip", "title", "tooltip", "why"]);

/** Properties of an element that show what they are set to, besides those of {@link TELLING}. */
const SHOWN_PROPERTIES = new Set(["alt", "ariaDescription", "ariaLabel", "ariaPlaceholder", "ariaRoleDescription", "ariaValueText", "innerText", "textContent"]);

/** Functions whose texts are no words for the user: selectors, events, patterns, ids of messages, the log. */
const CODE_CALLS = new Set([
  "addEventListener", "closest", "getAttribute", "getPropertyValue", "getContext", "logError", "matches", "matchMedia", "msg", "oneOf",
  "querySelector", "querySelectorAll", "removeEventListener", "removeProperty", "setContext", "setProperty", "t",
]);

/** @typedef {{ file: string, line: number, start: number, end: number, kind: string, text: string }} Finding */
/** @typedef {any} Node */

/** @type {(text: string) => boolean} */
const hasLetters = (text) => /\p{L}/u.test(text);

/** Whether `text` reads as words: several of them, or one that starts with a capital letter, as titles do; one with a
 *  capital letter inside is a name in the code.
 *  @type {(text: string, codes: Set<string>) => boolean} */
const readsAsWords = (text, codes) =>
  !codes.has(text) &&
  (/\p{L}[\p{L}\d’'”)]*[,;:.…]? +(?:[^\p{L}\s]{1,2} +)?[„“(]?[\p{L}\d]/u.test(text) || /^\s*(?:\p{Lu}\p{Ll}+(?:-\p{Lu}\p{Ll}+)*|\p{Lu}{4,})[.:…!?]*\s*$/u.test(text) || /\p{L}…/u.test(text));

/** The name `node`, the key of a property or the left side of an assignment, gives what it holds; `""` for a computed one.
 *  @type {(node: Node) => string} */
function nameOf(node) {
  if (node.type === "MemberExpression") return node.computed ? "" : nameOf(node.property);
  return node.type === "Identifier" ? node.name : typeof node.value === "string" ? node.value : "";
}

/** Whether the function `node` says that it returns any text: what it returns is then no code, whatever types name it.
 *  @type {(node: Node) => boolean} */
const returnsText = (node) => {
  const type = node.returnType?.typeAnnotation;
  return (type?.type === "TSUnionType" ? type.types : [type]).some((/** @type {Node} */ one) => one?.type === "TSStringKeyword");
};

/** The program or component in `text`.
 *  @type {(file: string, text: string) => { ast: Node, offset: number }} */
export function parsed(file, text) {
  if (file.endsWith(".svelte")) return { ast: parse(text, { modern: true }), offset: 0 };
  // The parser of the components reads a TypeScript file as the script of one.
  const open = '<script lang="ts">';
  return { ast: parse(`${open}${text.replaceAll("</script", "<_script")}</script>`, { modern: true }), offset: open.length };
}

/** @type {(node: Node, visit: (child: Node, key: string) => void) => void} */
export function children(node, visit) {
  for (const [key, value] of Object.entries(node)) {
    if (key === "loc" || key === "leadingComments" || key === "trailingComments" || key === "metadata") continue;
    if (Array.isArray(value)) for (const child of value) child && typeof child.type === "string" && visit(child, key);
    else if (value && typeof value === "object" && typeof (/** @type {Node} */ (value).type) === "string") visit(value, key);
  }
}

/** The texts the types of `ast` name: a value of such a type is a code.
 *  @type {(ast: Node, out: Set<string>) => void} */
function codesOf(ast, out) {
  if (ast.type === "TSLiteralType" && typeof ast.literal?.value === "string") out.add(ast.literal.value);
  children(ast, (child) => codesOf(child, out));
}

/** The text of a template with `{}` for what it puts in.
 *  @type {(node: Node) => string} */
const templateText = (node) => node.quasis.map((/** @type {Node} */ q) => q.value.cooked ?? q.value.raw).join("{}");

/** The texts among `parts` (of an attribute, of an element) with `{}` for each expression between them.
 *  @type {(parts: Node[]) => string} */
const textOf = (parts) => parts.map((part) => (part.type === "Text" ? part.data : "{}")).join("");

/** What stands in one line of a page: texts and the expressions between them, without another element.
 *  @type {(nodes: Node[]) => Node[][]} */
function runsOf(nodes) {
  /** @type {Node[][]} */
  const runs = [[]];
  for (const node of nodes) {
    if (node.type === "Text" || node.type === "ExpressionTag") runs[runs.length - 1].push(node);
    else runs.push([]);
  }
  return runs.filter((run) => run.length > 0);
}

/** No text is a code. */
const NO_CODES = /** @type {Set<string>} */ (new Set());

/** The words in `ast`, `shown` where the page shows the value whatever it reads like.
 *  @type {(ast: Node, codes: Set<string>, add: (node: Node, kind: string, text: string) => void) => void} */
function wordsIn(ast, codes, add) {
  /** Whether the function being read returns any text. */
  let text = false;
  /** Reads what the function `node` holds. @type {(node: Node, read: () => void) => void} */
  const inFunction = (node, read) => {
    const outer = text;
    text = returnsText(node);
    read();
    text = outer;
  };
  /** Reads `node`, which a function returns. @type {(node: Node, shown: boolean) => void} */
  const returned = (node, shown) => {
    const outer = codes;
    if (text) codes = NO_CODES;
    walk(node, shown);
    codes = outer;
  };
  /** @type {(node: Node, shown: boolean) => void} */
  const walk = (node, shown) => {
    const each = (/** @type {boolean} */ on) => children(node, (child) => walk(child, on));
    switch (node.type) {
      case "Literal":
        if (typeof node.value === "string" && (shown ? hasLetters(node.value) : readsAsWords(node.value, codes))) add(node, "literal", node.value);
        return;
      case "TemplateLiteral": {
        const text = templateText(node);
        if (shown ? hasLetters(text) : readsAsWords(text.replaceAll("{}", " x "), codes) && hasLetters(text) && /\p{L}{2}[.,;:!?)]* | \(?\p{L}{2}/u.test(text)) add(node, "template", text);
        node.expressions.forEach((/** @type {Node} */ e) => walk(e, shown));
        return;
      }
      case "ExpressionTag":
      case "HtmlTag":
        return each(shown);
      case "RegularElement":
      case "Component":
      case "SvelteElement":
      case "SvelteComponent": {
        if (node.name === "style") return;
        for (const attribute of node.attributes) {
          if (attribute.type !== "Attribute") {
            if (attribute.type !== "ClassDirective" && attribute.type !== "StyleDirective") walk(attribute, false);
            continue;
          }
          const component = node.type === "Component" || node.type === "SvelteComponent";
          const parts = attribute.value === true ? [] : Array.isArray(attribute.value) ? attribute.value : [attribute.value];
          const shows = SHOWN.has(attribute.name) || (component && TELLING.has(attribute.name));
          if (!shows && (/^(class|style|id|role|type|for|name|href|src|d|viewBox)$/.test(attribute.name) || /^(data|aria)-/.test(attribute.name))) continue;
          const text = textOf(parts);
          if (parts.some((/** @type {Node} */ p) => p.type === "Text") && (shows ? hasLetters(text) : component && readsAsWords(text, codes))) {
            add(attribute, "attribute", text);
          }
          for (const part of parts) if (part.type !== "Text") walk(part, shows);
        }
        walk(node.fragment, true);
        return;
      }
      case "Attribute":
        return;
      case "Fragment":
        for (const run of runsOf(node.nodes)) if (hasLetters(textOf(run))) add({ start: run[0].start, end: run[run.length - 1].end }, "text", textOf(run).trim());
        return children(node, (child) => {
          if (child.type !== "Text") walk(child, child.type === "ExpressionTag" || child.type === "HtmlTag");
        });
      case "ConditionalExpression":
        walk(node.test, false);
        walk(node.consequent, shown);
        walk(node.alternate, shown);
        return;
      case "BinaryExpression":
        if (node.operator === "+") return each(shown);
        // What is compared is a code.
        for (const side of [node.left, node.right]) if (side.type !== "Literal") walk(side, false);
        return;
      case "LogicalExpression":
        walk(node.left, node.operator !== "&&" && shown);
        walk(node.right, shown);
        return;
      case "SwitchCase":
        for (const statement of node.consequent) walk(statement, false);
        return;
      case "CallExpression":
      case "NewExpression": {
        const callee = node.callee.type === "MemberExpression" ? node.callee.property.name : node.callee.name;
        walk(node.callee, false);
        if (callee === "setAttribute") {
          const [name, value] = node.arguments;
          const shows = name?.type === "Literal" && SHOWN.has(name.value);
          if (value && (shows || (value.type !== "Literal" && value.type !== "TemplateLiteral") || name.type !== "Literal")) walk(value, shows);
          return;
        }
        for (const argument of node.arguments) if (!CODE_CALLS.has(callee) || (argument.type !== "Literal" && argument.type !== "TemplateLiteral")) walk(argument, false);
        return;
      }
      case "MemberExpression":
        walk(node.object, false);
        if (node.computed && node.property.type !== "Literal") walk(node.property, false);
        return;
      case "ObjectExpression": {
        // The name of an action, which stands under the heading of a group.
        const action = node.properties.some((/** @type {Node} */ p) => p.key?.name === "group");
        for (const property of node.properties) {
          const shows = !property.computed && (TELLING.has(property.key?.name) || (action && property.key?.name === "name"));
          walk(property.type === "Property" ? property.value : property, shows);
        }
        return;
      }
      case "ArrowFunctionExpression":
        // Of `title: (ctx) => …` the result shows.
        for (const parameter of node.params) walk(parameter, false);
        inFunction(node, () => (node.body.type === "BlockStatement" ? walk(node.body, false) : returned(node.body, shown)));
        return;
      case "FunctionExpression":
      case "FunctionDeclaration":
        return inFunction(node, () => each(false));
      case "ReturnStatement":
        if (node.argument) returned(node.argument, false);
        return;
      case "AssignmentExpression": {
        const shows = node.left.type === "MemberExpression" && (TELLING.has(nameOf(node.left)) || SHOWN_PROPERTIES.has(nameOf(node.left)));
        walk(node.left, false);
        walk(node.right, shows);
        return;
      }
      case "ObjectPattern":
        // The default of a property or a parameter goes by the name the caller gives it.
        for (const property of node.properties) {
          const value = property.value;
          if (value?.type === "AssignmentPattern") {
            walk(value.left, false);
            walk(value.right, !property.computed && TELLING.has(nameOf(property.key)));
          } else walk(property.type === "Property" ? value : property, false);
        }
        return;
      case "PropertyDefinition":
        if (node.value) walk(node.value, !node.computed && TELLING.has(nameOf(node.key)));
        return;
      case "ImportDeclaration":
      case "ExportAllDeclaration":
      case "StyleSheet":
      case "Comment":
      case "SvelteOptions":
        return;
      default:
        if (node.type.startsWith("TS")) {
          // Of the types only the value inside a cast counts.
          if (node.expression) walk(node.expression, shown);
          return;
        }
        return each(false);
    }
  };
  walk(ast, false);
}

/** The files below `dir` the app is built from. @type {(dir: string) => string[]} */
export function sourceFiles(dir) {
  return readdirSync(dir, { recursive: true, encoding: "utf8" })
    .map((name) => join(dir, name))
    .filter((path) => /\.(svelte|ts)$/.test(path) && !/\.(test|scene|fixture|d)\.|[\\/](test|bench)[\\/]|fixtures\.ts$|messages\.ts$/.test(path));
}

/** The words for the user in `files` (path to text).
 *  @type {(files: Map<string, string>) => Finding[]} */
export function userText(files) {
  const trees = [...files].map(([file, text]) => ({ file, text, ...parsed(file, text) }));
  /** @type {Set<string>} */
  const codes = new Set();
  for (const { ast } of trees) codesOf(ast, codes);
  /** @type {Finding[]} */
  const out = [];
  for (const { file, text, ast, offset } of trees) {
    if (file.endsWith("bindings.ts")) continue;
    wordsIn(ast, codes, (node, kind, words) => {
      const start = node.start - offset;
      out.push({ file, line: text.slice(0, start).split("\n").length, start, end: node.end - offset, kind, text: words });
    });
  }
  return out;
}

/** The sources of the UI by their path below `src/`. */
export function uiSources() {
  return new Map(sourceFiles(SOURCES).map((path) => [relative(SOURCES, path).replaceAll("\\", "/"), readFileSync(path, "utf8")]));
}
