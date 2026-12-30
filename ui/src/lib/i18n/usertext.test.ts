import { expect, test } from "vitest";
import { messagesOf, source } from "../../../scripts/messages.mjs";
import { uiSources, userText } from "../../../scripts/user-text.mjs";
import { guarded } from "../../../scripts/shown.mjs";

/** The texts that stand in the code all the same: names that are the same in every language, and texts that only read
 *  like words. */
const ALLOWED: { why: string; texts: Record<string, string[]> }[] = [
  {
    why: "names of products, standards and formats",
    texts: {
      "App.svelte": ["Noesis", "Noesis{}"],
      "editor/EditorPage.svelte": ["{} – Noesis"],
      "lib/actions/file.ts": ["Explorer", "Finder"],
      "lib/row/FieldBox.svelte": ["Markdown"],
      "lib/row/targets.ts": ["OWL 2 DL", "OWL 2 EL", "OWL 2 QL", "OWL 2 RL"],
      "lib/shell/RenameProject.svelte": [".noesis/settings.toml"],
      "lib/shell/StatusBar.svelte": ["UTF-8"],
      "lib/shell/TitleBar.svelte": ["Noesis"],
      "splash/Splash.svelte": ["Noesis"],
      "welcome/Welcome.svelte": ["Noesis"],
    },
  },
  {
    why: "names of keys as the browser and the shortcuts write them",
    texts: {
      "lib/actions/action.ts": ["Alt", "Control", "Ctrl", "Meta", "Mod", "Shift"],
      "lib/actions/keymap.ts": ["End", "Enter", "Escape", "Home"],
      "lib/actions/row.ts": ["Enter"],
      "lib/shell/screenshot.ts": ["Escape"],
      "lib/source/editorFixes.ts": ["Alt-Enter", "Alt-Shift-Enter"],
    },
  },
  {
    why: "examples that are the same in every language",
    texts: {
      "lib/settings/NameSourceFields.svelte": ["en"],
    },
  },
  {
    why: "codes the core or the page reads",
    texts: {
      "lib/actions/registry.ts": ["axiom"],
      "lib/actions/row.ts": ["axiom"],
      "lib/row/StatementRow.svelte": ["Annotations", "GeneralClassAxioms", "Imports"],
      "lib/tools/ProblemsTool.svelte": ["g:{}"],
      "lib/tools/ProjectTool.svelte": ["files", "web"],
      "lib/tools/treecontext.ts": ["entity", "file"],
    },
  },
  {
    why: "markup, selectors and styles",
    texts: {
      "lib/icons.ts": [
        '<g fill="#fff" stroke="#fff" stroke-width="28" stroke-linejoin="round">{}</g><g fill="#1e1f22">{}</g></svg>',
        '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="-16 -16 288 288">',
        'url("data:image/svg+xml,{}") 17 3, pointer',
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" fill="currentColor"><rect x="32" y="40" width="192" height="176" rx="12" fill="none" stroke="currentColor" stroke-width="16"/><rect x="{}" y="{}" width="{}" height="{}"/></svg>',
      ],
      "lib/row/OntologyEntry.svelte": ["ro cycle"],
      "lib/scroll/overlay.ts": ["ovs-mark ovs-mark-{}", "ovs-rail ovs-{}{}{}"],
      "lib/settings/ListEditor.svelte": [":is(input, select, button):not(:disabled)"],
      "lib/settings/SettingRow.svelte": ["{}-says {}-about"],
      "lib/shell/EditorArea.svelte": ["translate({}px, {}px)"],
      "lib/shell/tabbable.ts": ["button, [href], input:not([type='hidden']), select, textarea, [tabindex]:not([tabindex='-1'])"],
      "lib/source/SourceEditor.svelte": ['<span class="od"></span>', "ont {} ref cm-tag"],
      "lib/source/theme.ts": ["{}px 0 28px"],
      "lib/view/tables.svelte.ts": ["minmax({}px, {}fr)"],
      "lib/tools/ToolArea.svelte": ['<span class="kb kb-{}" aria-hidden="true">{}</span>'],
    },
  },
  {
    why: "errors for the log",
    texts: {
      "lib/shell/page.ts": ["missing #app element"],
      "lib/tools/LanguageTool.svelte": ["language page"],
      "tool/ToolPage.svelte": ["no tool window {}"],
    },
  },
];

test("no_user_text_outside_resources", () => {
  // What the scenes check with and the sequence of screenshots are no part of the app the user sees.
  const outside = ["lib/accessible.ts", "lib/readable.ts", "lib/scene.ts", "lib/shell/sequence.ts", "lib/theme/contrast-gaps.ts"];
  const found = userText(uiSources()).filter(({ file }) => !outside.includes(file));
  const written = new Set(found.map(({ file, text }) => `${file}: ${text}`));
  const allowed = ALLOWED.flatMap(({ texts }) => Object.entries(texts).flatMap(([file, list]) => list.map((text) => `${file}: ${text}`)));
  expect([...written].sort()).toEqual(allowed.sort());
});

test("no_words_of_the_windows_are_unused", () => {
  const words = source("en", "ui.ftl");
  const code = [...uiSources()].filter(([file]) => !file.endsWith("bindings.ts")).map(([, text]) => text);
  const unused = [...messagesOf([source("en", "core.ftl"), words]).keys()].filter(
    (id) => new RegExp(`^${id} =`, "m").test(words) && !words.includes(`{ ${id} }`) && !code.some((text) => text.includes(`"${id}"`)),
  );
  expect(unused).toEqual([]);
});

/** What is found in the component or file `text`. */
const inFile = (text: string, file = "x.svelte") => userText(new Map([[file, text]])).map((found) => found.text);

test("words_in_the_code_are_found_wherever_they_show", () => {
  expect(inFile("<p>Hello {name}, welcome</p>")).toEqual(["Hello {}, welcome"]);
  expect(inFile('<button title="Close">{icon}</button>')).toEqual(["Close"]);
  expect(inFile('<button aria-label="Close {name}">×</button>')).toEqual(["Close {}"]);
  expect(inFile('<button title={open ? "hide" : other}>×</button>')).toEqual(["hide"]);
  expect(inFile("<p>{count === 1 ? 'axiom' : 'axioms'}</p>")).toEqual(["axiom", "axioms"]);
  expect(inFile('<Field label="Name" />')).toEqual(["Name"]);
  expect(inFile("export const say = (n: string) => `Cannot open ${n}`;", "x.ts")).toEqual(["Cannot open {}"]);
  expect(inFile('notify({ kind: "info", text: "copied" });', "x.ts")).toEqual(["copied"]);
  expect(inFile('const TITLES = { a: "Two Words" };', "x.ts")).toEqual(["Two Words"]);
  // Words of the resources, codes and what is compared are none.
  expect(inFile('<p class="Some Class" data-x="Y">{t("button-close")}{a === "Close" ? 1 : 2}</p>')).toEqual([]);
  expect(inFile('type Kind = "Class"; const kind: Kind = "Class"; element.querySelector("nav a");', "x.ts")).toEqual([]);
});

test("words_are_found_in_templates_properties_and_defaults", () => {
  expect(inFile("export const say = (d: Draft) => `Deleted: ${d.y}`;", "x.ts")).toEqual(["Deleted: {}"]);
  // A type elsewhere names the same text as a code: what a function returns as text shows all the same.
  const named = 'type Source = { type: "Catalog" };';
  expect(inFile(`${named} function name(): string { return "Catalog"; }`, "x.ts")).toEqual(["Catalog"]);
  expect(inFile(`${named} const name = (web: boolean): string => (web ? "Catalog" : "");`, "x.ts")).toEqual(["Catalog"]);
  expect(inFile(`${named} function kind(): Source["type"] { return "Catalog"; }`, "x.ts")).toEqual([]);
  expect(inFile('span.title = "Read-Only";', "x.ts")).toEqual(["Read-Only"]);
  expect(inFile('span.textContent = open ? "hide" : name;', "x.ts")).toEqual(["hide"]);
  expect(inFile('<script lang="ts">let { title = "Read-Only" }: { title?: string } = $props();</script>')).toEqual(["Read-Only"]);
  expect(inFile('el.setAttribute("aria-label", "Close the window");', "x.ts")).toEqual(["Close the window"]);
  expect(inFile('el.setAttribute("aria-label", "close");', "x.ts")).toEqual(["close"]);
  // What an attribute holds that does not show is a code.
  expect(inFile('el.setAttribute("class", "Some Class");', "x.ts")).toEqual([]);
});

test("a_message_shown_without_wording_is_guarded", () => {
  expect(guarded("x.svelte", "<p>{text}</p>")).toBe("<p>{__shown(text)}</p>");
  // Beside text in an attribute, not alone in it: there the type of the attribute counts.
  expect(guarded("x.svelte", '<p title="{a} b" class={c}></p>')).toBe('<p title="{__shown(a)} b" class={c}></p>');
  expect(guarded("x.svelte", '<Field label="{a}{b}" />')).toBe('<Field label="{__shown(a)}{__shown(b)}" />');
  expect(guarded("x.ts", "const a = `${x} of ${y}` + z;")).toBe("const a = __shown(`${__shown(x)} of ${__shown(y)}`) + __shown(z);");
  expect(guarded("x.ts", 'const a = list.map(f).join(", ");')).toBe('const a = __list(list.map(f)).join(", ");');
});
