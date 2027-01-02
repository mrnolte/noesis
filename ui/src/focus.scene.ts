// Where the keyboard focus is can be seen: everything Tab and, in the rows of a view, the arrow keys reach looks different
// in the picture with the focus than without it. Of each kind of control one is looked at in the picture, and every single one must have nothing over it; how
// strongly it differs is a matter of the contrast of the tokens.

import { expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import App from "./App.svelte";
import EditorPage from "./editor/EditorPage.svelte";
import { coreMock, LOOKS, MFG, mockApp, mounted, projectInfo, settled, until } from "./lib/scene";
import SettingsDialog from "./lib/settings/SettingsDialog.svelte";
import EditorArea from "./lib/shell/EditorArea.svelte";
import { Workspace } from "./lib/shell/workspace.svelte";
import { MARKDOWN, markdownMock } from "./test/markdown";
import { CATALOG, PAGES, SCHEMA } from "./test/settings";
import Welcome from "./welcome/Welcome.svelte";

const picture = () => page.screenshot({ base64: true, save: false });

async function pixels(base64: string): Promise<ImageData> {
  const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${base64}`)).blob());
  const canvas = new OffscreenCanvas(image.width, image.height);
  const context = canvas.getContext("2d")!;
  context.drawImage(image, 0, 0);
  return context.getImageData(0, 0, image.width, image.height);
}

/** How many pixels of `box` differ between two pictures. */
function differing(a: ImageData, b: ImageData, box: DOMRect): number {
  let count = 0;
  // The ring lies up to three pixels outside.
  const [left, top] = [Math.max(0, Math.floor(box.left) - 3), Math.max(0, Math.floor(box.top) - 3)];
  const [right, bottom] = [Math.min(a.width, Math.ceil(box.right) + 3), Math.min(a.height, Math.ceil(box.bottom) + 3)];
  for (let y = top; y < bottom; y++) {
    for (let x = left; x < right; x++) {
      const at = (y * a.width + x) * 4;
      if (Math.abs(a.data[at] - b.data[at]) + Math.abs(a.data[at + 1] - b.data[at + 1]) + Math.abs(a.data[at + 2] - b.data[at + 2]) > 12) count++;
    }
  }
  return count;
}

/** What kind of control `element` is: its tag, role and classes. */
const kindOf = (element: Element) => [element.tagName.toLowerCase(), element.getAttribute("role"), ...[...element.classList].filter((name) => !name.startsWith("svelte-"))].filter(Boolean).join(".");

/** Whether something else lies over the middle of `element`, or it is out of sight. */
function covered(element: Element): boolean {
  const box = element.getBoundingClientRect();
  const top = document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2);
  return top === null || !(element.contains(top) || top.contains(element) || top.closest("label")?.contains(element));
}

/** On to the next stop: in a row of a view its next part, else as Tab leads. */
async function onward() {
  const before = document.activeElement;
  if (before?.closest(".editor [data-focus]")) await userEvent.keyboard("{ArrowRight}");
  if (document.activeElement === before) await userEvent.keyboard("{Tab}");
}

/** The kinds of controls the keyboard reaches on the page that look the same with and without the focus, and every control that is
 *  covered while it has the focus. */
async function unseen(): Promise<{ same: string[]; covered: string[] }> {
  const seen = new Set<Element>();
  const kinds = new Set<string>();
  const out = { same: [] as string[], covered: [] as string[] };
  for (let steps = 0; steps < 400; steps++) {
    await onward();
    const element = document.activeElement as HTMLElement;
    if (seen.has(element)) break;
    seen.add(element);
    if (element === document.body) continue;
    if (covered(element)) out.covered.push(element.getAttribute("aria-label") ?? kindOf(element));
    if (kinds.has(kindOf(element))) continue;
    kinds.add(kindOf(element));
    await settled();
    const box = element.getBoundingClientRect();
    const focused = await picture();
    element.blur();
    await settled();
    const plain = await picture();
    element.focus();
    if (differing(await pixels(focused), await pixels(plain), box) < 8) out.same.push(kindOf(element));
  }
  expect(kinds.size, "kinds of controls").toBeGreaterThan(3);
  return out;
}

const projectWindow = (look: (typeof LOOKS)[number]) => {
  mockApp(look, coreMock);
  return (run: () => Promise<void>) =>
    mounted(App, {}, async () => {
      await until(() => document.querySelectorAll('.editor [role="treeitem"]').length > 5, "the view");
      await run();
    });
};

const editorWindow = (look: (typeof LOOKS)[number]) => {
  mockApp(
    look,
    (cmd, args) => {
      if (cmd === "claim_tab_drop") return 10_000;
      if (cmd === "answer_tab_drop") return true;
      if (cmd === "editor_startup") return { owner: "main", drop_id: 1, part: null, tabs: [{ target: { type: "Entity", iri: `${MFG}Machine`, name: "Machine", kind: "Class" }, mode: "editor", unsaved: null, view: null }] };
      return coreMock(cmd, args);
    },
    "editor-1",
  );
  return (run: () => Promise<void>) =>
    mounted(EditorPage, {}, async () => {
      await until(() => document.querySelectorAll('[role="tree"] [role="treeitem"]').length > 3, "the rows");
      await run();
    });
};

const settings = (shown: string) => (look: (typeof LOOKS)[number]) => {
  mockApp(look, (cmd, args) => {
    if (cmd === "settings_schema") return SCHEMA;
    if (cmd === "settings_pages") return PAGES;
    if (cmd === "rule_catalog") return CATALOG;
    if (cmd === "suppressions") return [];
    if (cmd === "settings_state") return { project: "/p/acme-mfg", files: [], options: SCHEMA.map(({ key, default: value }) => ({ key, value, origin: "Default", set: [], entries: [], problems: [] })) };
    return coreMock(cmd, args);
  });
  return async (run: () => Promise<void>) => {
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.settingsPage = shown;
    await mounted(SettingsDialog, { ws, onclose: () => {} }, async () => {
      await until(() => document.querySelector("[data-key]") !== null, "the options");
      await run();
    });
    ws.stop();
  };
};

const welcome = (look: (typeof LOOKS)[number]) => {
  mockApp(look, (cmd) => (cmd === "recent_projects" ? [{ path: "/p/acme-mfg", name: "Acme Manufacturing", missing: false }] : undefined), "welcome");
  return (run: () => Promise<void>) =>
    mounted(Welcome, {}, async () => {
      await until(() => document.querySelector(".wrow") !== null, "a project");
      await run();
    });
};

const markdown = (look: (typeof LOOKS)[number]) => {
  mockApp(look, markdownMock);
  return async (run: () => Promise<void>) => {
    const ws = new Workspace();
    ws.project = projectInfo();
    await ws.openFile(MARKDOWN);
    ws.setFileView(ws.tab(ws.active)!, "rendered");
    await mounted(EditorArea, { ws }, async () => {
      document.getElementById("app")!.style.cssText = "display: flex; width: 860px; height: 600px";
      await until(() => document.querySelector(".page .doc") !== null, "the rendered view");
      await run();
    });
    ws.stop();
  };
};

/** The areas, each with what does not show its focus for now and what is covered while it has it: exactly these, so that one
 *  that is repaired must go. */
const AREAS = [
  { name: "project_window", area: projectWindow, unseen: [], covered: [] },
  { name: "editor_window", area: editorWindow, unseen: [], covered: [] },
  { name: "welcome", area: welcome, unseen: [], covered: [] },
  { name: "markdown_file", area: markdown, unseen: [], covered: [] },
  // The pages with the most kinds of controls.
  ...["editor-general", "rendering", "inspections"].map((id) => ({ name: `settings_${id}`, area: settings(id), unseen: [], covered: [] })),
];

for (const look of LOOKS.filter(({ language }) => language === "English")) {
  for (const { name, area, unseen: same, covered } of AREAS) {
    test(`the_focus_can_be_seen_on_everything_tab_reaches: ${name}, ${look.name}`, async () => {
      await area(look)(async () => {
        await settled();
        expect(await unseen()).toEqual({ same, covered });
      });
    }, 180_000);
  }
}

test("the_buttons_of_the_iri_line_are_not_covered", async () => {
  await editorWindow(LOOKS[0])(async () => {
    await settled();
    const buttons = [...document.querySelectorAll<HTMLElement>(".iri button")];
    expect(buttons.length).toBe(2);
    expect(buttons.filter(covered).map((button) => button.getAttribute("aria-label")), "covered").toEqual([]);
  });
});

test("the_iri_of_a_narrow_view_has_room", async () => {
  const [width, height] = [window.innerWidth, window.innerHeight];
  await editorWindow(LOOKS[0])(async () => {
    try {
      // About the width of one of two groups side by side, between open tool windows.
      await page.viewport(360, height);
      await settled();
      const range = document.createRange();
      range.selectNodeContents(document.querySelector(".iri .ref")!);
      expect(range.getClientRects().length, "lines").toBeLessThanOrEqual(2);
      // Nor does the toolbar, with the counts of the problems, lie over it.
      const tools = document.querySelector(".vtools")!.getBoundingClientRect();
      for (const line of [...range.getClientRects(), ...[...document.querySelectorAll(".iri button")].map((button) => button.getBoundingClientRect())]) {
        expect(line.top >= tools.bottom - 1 || line.right <= tools.left + 1, "clear of the toolbar").toBe(true);
      }
    } finally {
      await page.viewport(width, height);
    }
  });
});
