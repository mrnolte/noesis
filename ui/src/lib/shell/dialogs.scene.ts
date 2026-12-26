// Every dialog with real keys: opened from a button, it takes the focus, Tab goes round through all its controls and
// never out of it, Escape closes it, and the focus is back on the button. Not looked at: what its buttons do.

import { createRawSnippet, mount, tick, unmount } from "svelte";
import { expect, test } from "vitest";
import { userEvent } from "vitest/browser";
import App from "../../App.svelte";
import ShortcutsDialog from "../actions/ShortcutsDialog.svelte";
import type { DeleteFilesPreview, DeletePreview, MovePreview, QuickFixPreview } from "../api/bindings";
import { knownGap } from "../../test/known";
import { CATALOG, PAGES, SCHEMA } from "../../test/settings";
import { inaccessible } from "../accessible";
import { foreign } from "../i18n/i18n.svelte";
import { shownAt } from "../fixtures";
import { coreMock, LOOKS, MFG, mockApp, mounted, projectInfo, settled, until } from "../scene";
import type { DialogRequest } from "./dialogs.svelte";
import { FileDrops } from "./filedrops.svelte";
import { Opening } from "./opening.svelte";
import OpenQuestion from "./OpenQuestion.svelte";
import ViewHost from "./ViewHost.svelte";
import { Workspace } from "./workspace.svelte";

interface Window {
  ws: Workspace;
  drops: FileDrops;
}

interface Case {
  name: string;
  /** The component with the dialog. */
  file: string;
  /** What it loads before it can be used, if anything. */
  loaded?: string;
  open: (window: Window) => void;
}

/** A document of a format that Noesis writes anew. */
const ANEW = 9;
const version = { modified: 0, len: 1, hash: "0" };
const asked = (name: string, file: string, request: DialogRequest): Case => ({ name, file, open: ({ ws }) => void ws.dialog.replace(request) });
const saving = (name: string, dialog: Parameters<Workspace["saving"]["show"]>[0]): Case => ({ name, file: "SaveDialogs", open: ({ ws }) => ws.saving.show(dialog) });

const FIX: QuickFixPreview = { files: ["/p/a.ttl"], key: "k", label: foreign("Fix"), added: [], removed: [], other: [foreign("Changed")], warnings: [], confirm: true };

const DIALOGS: readonly Case[] = [
  asked("quickfix preview", "FixDialogs", { type: "quickfixPreview", value: { type: "preview", title: foreign("Fix"), preview: FIX, changed: false, resolve: () => {} } }),
  asked("quickfix input", "FixDialogs", { type: "quickfixInput", value: { type: "input", title: foreign("File"), prompt: foreign("File"), kind: "FilePath", initial: "a.owl", resolve: async () => {} } }),
  asked("delete entities", "DeleteEntities", { type: "deleteEntities", value: { iris: [`${MFG}Machine`], names: ["Machine"] } }),
  asked("delete files", "DeleteFiles", { type: "deleteFiles", value: ["README.md"] }),
  asked("move axioms", "MoveAxioms", { type: "moveAxioms", value: { ids: [{ doc: 0, component: 1 }] as never, to: 3 } }),
  asked("new entity", "NewEntity", { type: "newEntity", value: { type: "any", kind: "Class" } }),
  asked("new ontology", "NewFile", { type: "newFile", value: { kind: "Ontology", folder: "" } }),
  asked("rename project", "RenameProject", { type: "renameProject" }),
  { name: "missing declarations", file: "MissingDeclarations", open: ({ ws }) => void (ws.declarations.question = { iris: [`${MFG}Machine`], token: 1 }) },
  { name: "file from outside", file: "FileDrop", open: ({ drops }) => void (drops.external = { names: ["a.ttl"], addable: true }) },
  { name: "file that exists", file: "FileDrop", open: ({ drops }) => void (drops.conflict = { name: "a.ttl", more: true }) },
  { name: "settings", file: "SettingsDialog", loaded: ".dlg [data-key]", open: ({ ws }) => void (ws.settingsOpen = true) },
  saving("changed on disk", { type: "external", deleted: false, changes: [3, ANEW].map((doc) => ({ doc, disk: version })) as never, saving: [] }),
  saving("rewrite", { type: "rewrite", docs: [3] }),
  saving("save failed", { type: "failed", errors: [{ doc: 3, message: foreign("No") }] as never }),
  saving("merge-loses", { type: "mergeLoses", losses: [{ doc: 3, texts: ["# Checked with the plant in Graz", "# TODO: units of the torque"] }, { doc: ANEW, texts: ["<!-- checked -->"] }] }),
  saving("merged", {
    type: "merged",
    merged: [{ doc: 3, conflicts: 1, both: [{ subject: "Machine", property: "rdfs:label", mine: ['"machinery"@en'], theirs: ['"apparatus"@en'] }] }],
  }),
  saving("unsaved", { type: "unsaved", attempt: 1, docs: [3], lost: [], files: [], subject: "mfg" }),
  saving("text changed on disk", { type: "textConflict", path: "a.txt", disk: version as never }),
  saving("close a text", { type: "closeText", path: "a.txt", proceed: async () => {} }),
  saving("input not taken", { type: "closeUntaken", docs: [3], action: "Close", proceed: () => {}, cancel: () => {} }),
];

/** Those that show outside `ViewHost`: the project window's own. */
const OUTSIDE = ["App", "OpenQuestion", "ShortcutsDialog"];

const deletePreview: DeletePreview = { revision: 4, removed: [], per_document: [], checks: [] };
const filesPreview: DeleteFilesPreview = { revision: 4, files: [], checks: [], trash: true, undoable: true, key: "k" } as never;
const movePreview: MovePreview = { revision: 4, moved: [], removed: [], unchanged: [], axioms: [], imports: [], checks: [] } as never;

function answers(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case "preview_delete_entities":
      return deletePreview;
    case "preview_delete_files":
      return filesPreview;
    case "preview_move":
      return movePreview;
    case "new_file_formats":
      return [{ format: "Turtle", name: "Turtle", extension: "ttl" }];
    case "settings_schema":
      return SCHEMA;
    case "settings_pages":
      return PAGES;
    case "rule_catalog":
      return CATALOG;
    case "suppressions":
      return [];
    case "settings_state":
      return { project: "/p/acme-mfg", files: [], options: SCHEMA.map(({ key, default: value }) => ({ key, value, origin: "Default", set: [], entries: [], problems: [] })) };
    default:
      return coreMock(cmd, args);
  }
}

const dialog = () => document.querySelector<HTMLElement>(".dlg");
const focused = () => document.activeElement as HTMLElement;
const say = (element: Element) => element.getAttribute("aria-label") ?? (element.textContent?.trim() || element.outerHTML.slice(0, 80));

/** What a Tab round has to reach in `box`: every control that works, of a group of radio buttons the chosen one. */
const controls = (box: HTMLElement) =>
  [...box.querySelectorAll<HTMLElement>("button, input, select, textarea, [tabindex='0'], a[href]")].filter(
    (element) => element.tabIndex >= 0 && !element.matches(":disabled, [aria-disabled='true']") && !element.closest("[inert]") && element.checkVisibility() && !(element instanceof HTMLInputElement && element.type === "radio" && !element.checked),
  );

/** Goes round `box` with `key` from where the focus is: what it reached, until it is where it began. */
async function round(box: HTMLElement, key: string): Promise<Set<HTMLElement>> {
  const start = focused();
  const reached = new Set<HTMLElement>();
  for (let steps = 0; steps <= controls(box).length + 1; steps++) {
    await userEvent.keyboard(key);
    expect(box.contains(focused()), `${key} stays in the dialog, but went to ${say(focused())}`).toBe(true);
    reached.add(focused());
    if (focused() === start) return reached;
  }
  throw new Error(`${key} does not come round to ${say(start)}`);
}

type Check = (opener: () => HTMLElement, open: () => void | Promise<void>, name: string) => Promise<void>;

/** `opener` focused and `open` done with it: the dialog, which has the focus. */
async function shownFrom(opener: () => HTMLElement, open: () => void | Promise<void>): Promise<HTMLElement> {
  opener().focus();
  await open();
  await until(() => dialog() !== null, "the dialog");
  await settled();
  const box = dialog()!;
  expect(box.contains(focused()), "the dialog takes the focus").toBe(true);
  return box;
}

async function closed() {
  await userEvent.keyboard("{Escape}");
  await until(() => dialog() === null, "the dialog closed with Escape");
}

const worksWithoutMouse: Check = async (opener, open) => {
  const box = await shownFrom(opener, open);
  // From a control: the dialog itself has the focus if nothing in it is ready yet.
  if (focused() === box) await userEvent.keyboard("{Tab}");
  for (const key of ["{Tab}", "{Shift>}{Tab}{/Shift}"]) {
    const reached = await round(box, key);
    expect(controls(box).filter((control) => !reached.has(control)).map(say), `not reached with ${key}`).toEqual([]);
  }
  await closed();
};

const givesFocusBack: Check = async (opener, open) => {
  await shownFrom(opener, open);
  await closed();
  await settled();
  expect(focused(), "the focus is back").toBe(opener());
};

const keepsTheRules: Check = async (opener, open, name) => {
  await shownFrom(opener, open);
  const broken = await inaccessible(`dialog-${name.replaceAll(" ", "-")}`);
  await closed();
  expect(broken).toEqual([]);
};

const CHECKS: readonly [string, Check][] = [
  ["every_dialog_works_without_a_mouse", worksWithoutMouse],
  ["every_dialog_gives_the_focus_back", givesFocusBack],
  ["every_dialog_keeps_the_accessibility_rules", keepsTheRules],
];

const opener = () => document.querySelector<HTMLElement>("#opener")!;
const page = createRawSnippet(() => ({ render: () => `<main><button id="opener">Open</button><button>Next</button></main>` }));

async function inWindow(run: (window: Window) => Promise<void>) {
  mockApp(LOOKS[0], answers);
  const ws = new Workspace();
  const project = projectInfo();
  ws.project = { ...project, documents: [...project.documents, { ...project.documents[1], id: ANEW, key: "ontologies/old.owx", path: shownAt("/p/acme-mfg/ontologies/old.owx"), format: "OWL/XML", keeps_text: false }] };
  ws.current = 3;
  const drops = new FileDrops(ws, () => {});
  try {
    await mounted(ViewHost, { ws, drops, children: page }, () => run({ ws, drops }));
  } finally {
    ws.stop();
  }
}

for (const [title, check] of CHECKS) {
  for (const { name, loaded = ".dlg", open } of DIALOGS) {
    test(`${title}: ${name}`, async () => {
      await inWindow((window) => check(opener, async () => {
        open(window);
        await until(() => document.querySelector(loaded) !== null, name);
      }, name));
    });
  }

  test(`${title}: open question`, async () => {
    await inWindow(async ({ ws }) => {
      const opening = new Opening(ws);
      const question = mount(OpenQuestion, { target: document.querySelector("#app")!, props: { opening } });
      await check(opener, () => void (opening.question = { path: "/p/b", name: "b" }), "open question");
      await unmount(question);
    });
  });

  test(`${title}: shortcuts`, async () => {
    await inWindow(async () => {
      let shown: Record<string, unknown> | null = null;
      await check(opener, () => {
        shown = mount(ShortcutsDialog, { target: document.querySelector("#app")!, props: { onclose: () => void unmount(shown!) } });
      }, "shortcuts");
    });
  });

  // Through the menu, all with the keyboard: the focus goes back to the button of the menu.
  test(`${title}: about`, async () => {
    mockApp(LOOKS[0], answers);
    await mounted(App, {}, async () => {
      const menu = () => document.querySelector<HTMLElement>('[aria-label="Main Menu"]')!;
      await until(() => menu() !== null, "the main menu");
      await settled();
      await check(menu, async () => {
        await userEvent.keyboard("{Enter}");
        await tick();
        await userEvent.keyboard("{ArrowUp}{ArrowRight}");
        await tick();
        await settled();
        const about = document.querySelector<HTMLElement>('[data-action="help.about"]')!;
        for (let steps = 0; focused() !== about && steps < 10; steps++) await userEvent.keyboard("{ArrowDown}");
        expect(focused()).toBe(about);
        await userEvent.keyboard("{Enter}");
      }, "about");
    });
  });
}

test("the_focus_stays_in_the_window_when_what_opened_a_dialog_is_gone", async () => {
  await inWindow(async (window) => {
    const { open } = DIALOGS.find(({ name }) => name === "delete entities")!;
    await shownFrom(opener, () => open(window));
    opener().remove();
    await closed();
    await settled();
    await knownGap("the element with the focus: expected 'BODY'", () => expect(focused().tagName, "the element with the focus").not.toBe("BODY"));
  });
});

test("every_dialog_is_in_the_table", () => {
  const sources = import.meta.glob<string>(["../**/*.svelte", "../../*.svelte"], { query: "?raw", import: "default", eager: true });
  const drawn = Object.entries(sources)
    .flatMap(([path, text]) => (text.match(/<Dialog\b/g) ?? []).map(() => path.split("/").at(-1)!.replace(".svelte", "")))
    .sort();
  expect(drawn).toEqual([...DIALOGS.map((one) => one.file), ...OUTSIDE].sort());
});
