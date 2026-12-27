// Helpers of the component scenes: a component mounted in Chromium under fixed conditions,
// photographed in the dark and the light theme and compared with the reference image of this system
// (`ui/e2e/references/<os>/components/`, not versioned). Without a reference the first local run creates it; in the CI
// of every push, which loads none, the scene only has to render and its text to be readable; where references are
// required it fails (`e2e/support/mode.ts`).

import "./theme/tokens.css";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { type Component, mount, tick, unmount } from "svelte";
import { expect } from "vitest";
import { commands, type Locator, page, userEvent } from "vitest/browser";
import type { EntityNode, LanguageChoice, ProjectInfo, Theme } from "./api/bindings";
import { machineView, mfgView, shownAt } from "./fixtures";
import { inaccessible } from "./accessible";
import { unreadable } from "./readable";
import { uiSettings } from "./settings.svelte";
import { uiSettingsOf } from "../test/helpers";
import { language, msg } from "./i18n/i18n.svelte";

declare module "vitest/browser" {
  interface BrowserCommands {
    pictureOf: (name: string) => Promise<"write" | "compare" | "fail" | "render">;
    writeReference: (name: string, base64: string) => Promise<void>;
  }
}

export const THEMES = ["dark", "light"] as const;
export type SceneTheme = (typeof THEMES)[number];

/** A theme and a language: a scene with words of the app is taken in each. `name` ends the name of its pictures. */
export interface Look {
  theme: SceneTheme;
  language: LanguageChoice;
  name: string;
}
export const LOOKS: readonly Look[] = THEMES.flatMap((theme): Look[] => [
  { theme, language: "English", name: theme },
  { theme, language: "German", name: `${theme}-de` },
]);

/** Sets theme and language as the app does. */
export function setLook({ theme, language }: Look) {
  setTheme(theme);
  uiSettings.current = uiSettingsOf({ theme: themeOf(theme), language });
}

/** Words a scene makes up, in the language of the page. */
export const made = (en: string, de: string): string => (language() === "de" ? de : en);

/** Fixed conditions: no transitions, animations or caret; the body as the pages have it. */
function fix() {
  if (document.getElementById("scene-fix")) return;
  const style = document.createElement("style");
  style.id = "scene-fix";
  style.textContent = `
    *, *::before, *::after { transition: none !important; animation: none !important; caret-color: transparent !important; }
    html, body { margin: 0; height: 100%; }
  `;
  document.head.append(style);
}

/** Sets the theme as the app does (`applyTheme`). */
export function setTheme(theme: SceneTheme) {
  document.documentElement.dataset.theme = theme;
}

/** The app's name of `theme`, for the mocked settings of a page. */
export const themeOf = (theme: SceneTheme): Theme => (theme === "dark" ? "Dark" : "Light");

/** Checks that the text of the page can be read and the page be used without seeing it, with or without a reference, then compares `what` (or the whole page)
 *  with the reference `name`. */
export async function shoot(what: Locator | typeof page, name: string) {
  expect(await unreadable(name), `text of the scene ${name}`).toEqual([]);
  expect(await inaccessible(name), `rules of accessibility in the scene ${name}`).toEqual([]);
  const picture = await commands.pictureOf(name);
  if (picture === "render") return;
  if (picture === "fail") throw new Error(`no reference for the scene ${name}; run \`just ui-accept\` after looking at it`);
  if (picture === "write") {
    const base64 = await (what === page ? page : (what as Locator)).screenshot({ base64: true, save: false });
    await commands.writeReference(name, base64);
    return;
  }
  // A difference of a pixel is a difference; anti-aliasing counts as the images are rendered on one system.
  const options = { comparatorName: "pixelmatch", comparatorOptions: { allowedMismatchedPixels: 0 } } as const;
  if (what === page) await expect(page).toMatchScreenshot(name, options);
  else await expect.element(what as Locator).toMatchScreenshot(name, options);
}

/** The element `#app` the pages mount in, fresh. */
export function target(): HTMLElement {
  fix();
  document.body.innerHTML = "";
  const app = document.createElement("div");
  app.id = "app";
  document.body.append(app);
  return app;
}

/** Mounts `component` with `props`, runs `scene`, unmounts; the mocks are cleared and the pointer is moved to the corner after. */
export async function mounted<P extends Record<string, any>>(component: Component<P>, props: P, scene: () => Promise<void>) {
  const app = target();
  const instance = mount(component, { target: app, props });
  try {
    await tick();
    await scene();
  } finally {
    await unmount(instance);
    clearMocks();
    uiSettings.current = null;
    document.body.innerHTML = "";
    // The page is shared: a pointer left behind would show what the next scene hides until it is hovered.
    await userEvent.hover(document.documentElement, { position: { x: 0, y: 0 } });
  }
}

/** `mockIPC` with `handler`, and the user's settings of the page with `look`; unknown commands answer `null`. */
export function mockApp(look: Look, handler: (cmd: string, args: Record<string, unknown>) => unknown, window = "main") {
  mockIPC(
    (cmd, args) => {
      const answer = handler(cmd, (args ?? {}) as Record<string, unknown>);
      return answer === undefined ? null : answer;
    },
    { shouldMockEvents: true },
  );
  mockWindows(window);
  setLook(look);
}

/** The project of the page scenes: acme-mfg with its current ontology `mfg`. */
export function projectInfo(): ProjectInfo {
  return {
    revision: 4,
    root: "/p/acme-mfg",
    documents: [
      { id: 0, path: shownAt("/p/acme-mfg/imports/bfo-2020.owl"), key: "imports/bfo-2020.owl", format: "RDF/XML", keeps_text: true, origin: { type: "Project" }, name: "bfo-2020" },
      { id: 3, path: shownAt("/p/acme-mfg/ontologies/mfg.ttl"), key: "ontologies/mfg.ttl", format: "Turtle", keeps_text: true, origin: { type: "Project" }, name: "mfg" },
    ],
    current: 3,
    name: "Acme Manufacturing",
    has_settings: true,
  };
}

function node(name: string, imported = false, children = 0): EntityNode {
  return { iri: `${MFG}${name}`, name, shown: { text: name, source: msg("name-from-fragment"), ambiguous: null }, kind: "Class", imported, origin: imported ? "Outside" : "Current", children };
}

export const MFG = "https://w3id.org/acme/mfg#";

/** Answers of the core the page scenes share: the project, its entities and files, the views of `fixtures.ts`. */
export function coreMock(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case "startup":
      return { path: "/p/acme-mfg", data_view_bench: false };
    case "open_project":
    case "project_info":
      return projectInfo();
    case "undo_state":
      return { revision: 4, undo: null, redo: null, undo_len: 0, redo_len: 0 };
    case "entity_kinds":
      return {
        revision: 4,
        kinds: [
          { kind: "Class", count: 24 },
          { kind: "ObjectProperty", count: 6 },
          { kind: "DataProperty", count: 3 },
          { kind: "AnnotationProperty", count: 0 },
          { kind: "NamedIndividual", count: 4 },
          { kind: "Datatype", count: 0 },
        ],
      };
    case "entity_children":
      if (args.parent === null) return { revision: 4, total: 1, offset: 0, nodes: [{ ...node("owl:Thing", false, 3), iri: "http://www.w3.org/2002/07/owl#Thing" }] };
      if (args.parent === "http://www.w3.org/2002/07/owl#Thing") {
        return { revision: 4, total: 3, offset: 0, nodes: [node("Asset", false, 2), node("Machine", false, 2), node("Process", true)] };
      }
      return { revision: 4, total: 2, offset: 0, nodes: [node("CNCMachine"), node("MonitoredMachine", true)] };
    case "project_files":
      if (args.folder === "imports") {
        return {
          revision: 4,
          folder: "imports",
          entries: [
            { name: "bfo-2020.owl", path: "imports/bfo-2020.owl", kind: "Ontology", doc: 0, editable: false, current: false, has_children: false, new_file_folder: "imports" },
            { name: "catalog-v001.xml", path: "imports/catalog-v001.xml", kind: "Catalog", doc: null, editable: false, current: false, has_children: false, new_file_folder: "imports" },
          ],
        };
      }
      return {
        revision: 4,
        folder: "",
        entries: [
          { name: "imports", path: "imports", kind: "Folder", doc: null, editable: false, current: false, has_children: true, new_file_folder: "imports" },
          { name: "ontologies", path: "ontologies", kind: "Folder", doc: null, editable: false, current: false, has_children: true, new_file_folder: "ontologies" },
          { name: "catalog-v001.xml", path: "catalog-v001.xml", kind: "Catalog", doc: null, editable: false, current: false, has_children: false, new_file_folder: "" },
          { name: "README.md", path: "README.md", kind: "Other", doc: null, editable: false, current: false, has_children: false, new_file_folder: "" },
        ],
      };
    case "view_entity":
      return machineView();
    case "view_ontology":
      return mfgView();
    default:
      return undefined;
  }
}

/** Waits until `check` holds (polled), up to `ms`. */
export async function until(check: () => boolean, what: string, ms = 10_000) {
  const end = Date.now() + ms;
  while (!check()) {
    if (Date.now() > end) throw new Error(`timed out: ${what}`);
    await new Promise((r) => setTimeout(r, 20));
    await tick();
  }
}

/** Waits for the fonts and two frames, so that what is drawn is what the reference holds. */
export async function settled() {
  await document.fonts.ready;
  await tick();
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
}
