// Opening an entity in the app: the step ends with the view of that entity, not with one open before.

import { afterEach, describe, expect, it } from "vitest";
import { openEntity } from "./project";

afterEach(() => {
  document.body.innerHTML = "";
});

/** A tab with the view of `label`, or of an ontology without one. */
function view(label: string | null, hidden = false) {
  const mode = document.createElement("div");
  mode.className = "view";
  mode.hidden = hidden;
  mode.innerHTML = '<div class="editor"><div role="tree"></div></div>';
  mode.querySelector('[role="tree"]')!.setAttribute("aria-label", label ?? "o.ttl");
  document.body.append(mode);
  return mode;
}

/** An app whose Classes tool window shows `rows`; `opened` runs with the row double-clicked, `polled` before each look
 *  of a wait. A wait ends after 20 looks. */
function app(rows: string[], opened: (label: string) => void, polled: (looks: number) => void) {
  const pane = document.createElement("section");
  pane.setAttribute("aria-label", "Classes");
  pane.innerHTML = '<div class="pane-h"><span class="t"></span></div><input aria-label="Filter Classes"><div role="tree" aria-label="Classes"></div>';
  for (const label of rows) {
    const row = document.createElement("div");
    row.setAttribute("role", "treeitem");
    row.textContent = label;
    pane.querySelector('[role="tree"]')!.append(row);
  }
  document.body.append(pane);
  const waitUntil = async (check: () => Promise<boolean>, { timeoutMsg = "timed out" } = {}) => {
    for (let looks = 1; looks <= 20; looks++) {
      if (opening) polled(looks);
      if (await check()) return true;
    }
    throw new Error(timeoutMsg);
  };
  let opening = false;
  const wrap = (find: () => Element | null) => {
    const exists = async () => find() !== null;
    const shown = async () => find() !== null && find()!.closest("[hidden]") === null;
    return {
      isExisting: exists,
      isDisplayed: shown,
      waitForExist: () => waitUntil(exists),
      waitForDisplayed: () => waitUntil(shown),
      click: async () => {},
      getProperty: async () => find()?.textContent ?? "",
      doubleClick: async () => {
        opening = true;
        opened(find()?.textContent ?? "");
      },
    };
  };
  const keys = { key: () => keys, down: () => keys, up: () => keys, pause: () => keys, perform: async () => {} };
  return {
    $: (selector: string) => wrap(() => document.querySelector(selector)),
    $$: (selector: string) => ({ getElements: async () => [...document.querySelectorAll(selector)].map((e) => wrap(() => e)) }),
    waitUntil,
    action: () => keys,
    keys: async () => {},
    pause: async () => {},
  } as unknown as WebdriverIO.Browser;
}

const isShown = (label: string) =>
  [...document.querySelectorAll('.editor [role="tree"]')].some((e) => e.getAttribute("aria-label") === label && !e.closest("[hidden]"));

describe("opening an entity", () => {
  it("open_entity_waits_while_an_ontology_still_shows", async () => {
    const before = view(null);
    const browser = app(["Machine"], () => {}, (looks) => {
      if (looks !== 3) return;
      before.hidden = true;
      view("Machine");
    });
    await openEntity(browser, "Classes", "Machine");
    expect(isShown("Machine")).toBe(true);
  });

  it("open_entity_tells_names_with_the_same_first_word_apart", async () => {
    const before = view("Machine Tool");
    const browser = app(["Machine Part"], () => {}, (looks) => {
      if (looks !== 3) return;
      before.hidden = true;
      view("Machine Part");
    });
    await openEntity(browser, "Classes", "Machine Part");
    expect(isShown("Machine Part")).toBe(true);
  });

  it("open_entity_waits_until_its_hidden_view_shows", async () => {
    const before = view("Tool");
    const hidden = view("Machine", true);
    const browser = app(["Machine"], () => {}, (looks) => {
      if (looks !== 3) return;
      before.hidden = true;
      hidden.hidden = false;
    });
    await openEntity(browser, "Classes", "Machine");
    expect(isShown("Machine")).toBe(true);
  });

  it("open_entity_fails_if_its_view_never_shows", async () => {
    view("Machine Tool");
    const browser = app(["Machine"], () => {}, () => {});
    await expect(openEntity(browser, "Classes", "Machine")).rejects.toThrow("the view of Machine shows");
  });
});
