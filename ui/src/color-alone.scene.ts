// What differs in meaning differs in more than its color: compared are the shapes and lines, with every color left out.

import { mount, unmount } from "svelte";
import { expect, test } from "vitest";
import App from "./App.svelte";
import type { Diagnostic } from "./lib/api/bindings";
import { mfgView } from "./lib/fixtures";
import { foreign, msg } from "./lib/i18n/i18n.svelte";
import FixDialogs from "./lib/problems/FixDialogs.svelte";
import "./lib/problems/squiggles.css";
import TagPill from "./lib/row/TagPill.svelte";
import { coreMock, LOOKS, mockApp, mounted, projectInfo, target, until } from "./lib/scene";
import { Workspace } from "./lib/shell/workspace.svelte";
import { ToolLayout } from "./lib/tools/layout.svelte";
import ProblemsTool from "./lib/tools/ProblemsTool.svelte";
import { knownGap } from "./test/known";

const SEVERITIES = ["Error", "Warning", "WeakWarning", "Info"] as const;

/** The pairs of `looks` that are the same. */
function same(looks: readonly (readonly [string, string])[]): string[] {
  return looks.flatMap(([a, one], at) => looks.slice(at + 1).flatMap(([b, other]) => (one === other ? [`${a} = ${b}`] : [])));
}

test("severities_have_signs_of_their_own", async () => {
  const problems = SEVERITIES.map((severity): Diagnostic => ({ id: severity, rule: "prefix.unused", severity, locations: [], message: msg("problem-prefix-unused", { prefix: { type: "Code", value: severity } }), detail: null, related: [], fixes: [], suppressible: true }));
  mockApp(LOOKS[0], (cmd, args) => {
    if (cmd === "problem_summary") return { revision: 4, stand: 1, partial: false, mapping: false, positioned: true, failed: null, groups: [{ key: { type: "Project" }, title: "Project", counts: { error: 1, warning: 1, weak_warning: 1, info: 1 } }] };
    if (cmd === "problem_page") return { revision: 4, stand: 1, total: 4, items: problems };
    return coreMock(cmd, args);
  });
  const ws = new Workspace();
  ws.project = projectInfo();
  await mounted(ProblemsTool, { ws, layout: new ToolLayout() }, async () => {
    const counts = () => [...document.querySelectorAll(".grp .cnts [role=img]")];
    await until(() => counts().length === 4, "the counts");
    await knownGap("the same: expected [ 'WeakWarning = Info' ]", () => {
      expect(same(counts().map((sign, at) => [SEVERITIES[at], sign.innerHTML] as const)), "the same").toEqual([]);
    });
  });
  ws.stop();
});

/** The lines and the shape of an element of the class `name`, which has to look different from one without. */
function shapeOf(name: string): string {
  const [shape, color] = lookOf(name);
  expect(`${shape} ${color}`, `the class ${name} is drawn`).not.toBe(lookOf(name.replace(/\S+$/, "")).join(" "));
  return shape;
}

/** The lines and the shape, then the colors, of an element of the classes `name`. */
function lookOf(name: string): [string, string] {
  const element = document.createElement("span");
  element.className = name;
  element.textContent = "a";
  document.querySelector("#app")!.append(element);
  const style = getComputedStyle(element);
  const read = (keys: readonly (keyof CSSStyleDeclaration)[]) => keys.map((key) => style[key]).join(" ");
  const look: [string, string] = [
    read(["textDecorationLine", "textDecorationStyle", "textDecorationThickness", "width", "height", "right", "borderRadius", "clipPath", "borderStyle"]),
    read(["textDecorationColor", "backgroundColor"]),
  ];
  element.remove();
  return look;
}

test("severities_have_lines_of_their_own_under_the_text", async () => {
  target();
  await knownGap("the same: expected [ 'sq-error = sq-warning' ]", () => {
    expect(same(["sq-error", "sq-warning", "sq-weak"].map((name) => [name, shapeOf(name)] as const)), "the same").toEqual([]);
  });
});

test("severities_have_marks_of_their_own_at_the_scroll_bar", async () => {
  target();
  expect(same(["Error", "Warning"].map((severity) => [severity, shapeOf(`ovs-mark ovs-mark-${severity}`)] as const)), "the same").toEqual([]);
});

test("loaded_unresolved_and_skipped_imports_have_signs_of_their_own", async () => {
  mockApp(LOOKS[0], (cmd, args) => {
    if (cmd !== "view_ontology") return coreMock(cmd, args);
    const view = mfgView();
    const [first] = view.imports;
    const made = (iri: string, type: "Unresolved" | "NotLoaded", key: number) => ({ ...first, row: { ...first.row, id: { ...first.row.id, key } }, iri, resolved: null, source: type === "Unresolved" ? { type, catalog: null } : { type } });
    return { ...view, imports: [first, made("http://e/lost", "Unresolved", 901), made("http://e/skipped", "NotLoaded", 902)] };
  });
  await mounted(App, {}, async () => {
    const signs = () => ["Loaded", "Unresolved", "Not Loaded"].map((name) => document.querySelector<HTMLElement>(`[aria-label^="Import "] .mk [role=img][aria-label="${name}"]`));
    await until(() => signs().every((sign) => sign !== null), "the signs of the imports");
    const looks = signs().map((sign) => {
      const { width, borderStyle, borderRadius } = getComputedStyle(sign!);
      return [sign!.getAttribute("aria-label")!, [sign!.innerHTML, width, borderStyle, borderRadius].join(" ")] as const;
    });
    expect(same(looks), "the same").toEqual([]);
  });
});

test("removed_and_added_rows_of_a_fix_have_signs_and_its_warnings_too", async () => {
  mockApp(LOOKS[0], coreMock);
  const ws = new Workspace();
  ws.project = projectInfo();
  const row = [{ type: "Keyword" as const, text: "Class" }];
  const request = ws.dialog.replace({
    type: "quickfixPreview",
    value: { type: "preview", title: foreign("Fix"), preview: { files: ["/p/a.ttl"], key: "k", label: foreign("Fix"), added: [row], removed: [row], other: [], warnings: [foreign("Taken")], confirm: true }, changed: false, resolve: () => {} },
  });
  await mounted(FixDialogs, { ws, request, onclose: () => {} }, async () => {
    await until(() => document.querySelector(".dlg-c .note.warn") !== null, "the warning");
    const text = document.querySelector(".dlg-c")!.textContent!.replace(/\s+/g, " ");
    expect(text).toMatch(/[-−–] ?Class.*\+ ?Class/);
    expect(document.querySelector('.note.warn [role=img][aria-label="Warning"] svg'), "the sign of the warning").not.toBeNull();
  });
  ws.stop();
});

test("a_value_type_that_cannot_change_has_no_frame_of_a_button", async () => {
  target();
  for (const none of [false, true]) {
    const looks = [false, true].map((disabled) => {
      const app = document.createElement("div");
      document.querySelector("#app")!.append(app);
      const pill = mount(TagPill, { target: app, props: { text: "@en", none, disabled, title: "", label: "", onclick: () => {} } });
      const { borderStyle, borderColor } = getComputedStyle(app.querySelector("button")!);
      void unmount(pill);
      return /, 0\)$/.test(borderColor) ? "no frame" : borderStyle;
    });
    expect(looks).toEqual([none ? "dashed" : "solid", "no frame"]);
  }
});
