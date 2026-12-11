// Helpers of the component scenes: a component mounted in Chromium under fixed conditions,
// photographed in the dark and the light theme and compared with the reference image of this system
// (`ui/e2e/references/<os>/components/`, not versioned). Without a reference the first run creates it;
// in CI without one the scene only has to render (the references of CI come from an artifact).

import "./theme/tokens.css";
import "./problems/squiggles.css";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { type Component, mount, tick, unmount } from "svelte";
import { expect } from "vitest";
import { commands, type Locator, page } from "vitest/browser";
import type { EntityNode, ProjectInfo, Theme } from "./api/bindings";
import { machineView, mfgView, shownAt } from "./fixtures";
import { uiSettings } from "./settings.svelte";
import { uiSettingsOf } from "../test/helpers";

declare module "vitest/browser" {
  interface BrowserCommands {
    hasReference: (name: string) => Promise<boolean>;
    inCI: () => Promise<boolean>;
    accepting: () => Promise<boolean>;
    writeReference: (name: string, base64: string) => Promise<void>;
  }
}

export const THEMES = ["dark", "light"] as const;
export type SceneTheme = (typeof THEMES)[number];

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

/** Compares `locator` (or the whole page) with the reference `name`. */
export async function shoot(what: Locator | typeof page, name: string) {
  const accepting = await commands.accepting();
  if (accepting || !(await commands.hasReference(name))) {
    // The first image is the reference (not in CI: there the references come from an artifact or there are none);
    // `just ui-accept` replaces it with the current one.
    if (!accepting && (await commands.inCI())) return;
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

/** Mounts `component` with `props`, runs `scene`, unmounts; the mocks are cleared after. */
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
  }
}

/** `mockIPC` with `handler`, and the user's settings of the page with the theme `theme`; unknown commands answer `null`. */
export function mockApp(theme: SceneTheme, handler: (cmd: string, args: Record<string, unknown>) => unknown, window = "main") {
  mockIPC(
    (cmd, args) => {
      const answer = handler(cmd, (args ?? {}) as Record<string, unknown>);
      return answer === undefined ? null : answer;
    },
    { shouldMockEvents: true },
  );
  mockWindows(window);
  uiSettings.current = uiSettingsOf({ theme: themeOf(theme) });
}

/** The project of the page scenes: acme-mfg with its current ontology `mfg`. */
export function projectInfo(): ProjectInfo {
  return {
    revision: 4,
    root: "/p/acme-mfg",
    documents: [
      { id: 0, path: shownAt("/p/acme-mfg/imports/bfo-2020.owl"), key: "imports/bfo-2020.owl", format: "RDF/XML", origin: { type: "Project" }, name: "bfo-2020" },
      { id: 3, path: shownAt("/p/acme-mfg/ontologies/mfg.ttl"), key: "ontologies/mfg.ttl", format: "Turtle", origin: { type: "Project" }, name: "mfg" },
    ],
    current: 3,
    name: "Acme Manufacturing",
    has_settings: true,
  };
}

function node(name: string, imported = false, children = 0): EntityNode {
  return { iri: `${MFG}${name}`, name, shown: { text: name, source: "From the IRI Fragment", ambiguous: null }, kind: "Class", imported, origin: imported ? "Outside" : "Current", children };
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
