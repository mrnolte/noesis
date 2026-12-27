// An editor window: the view of a class in a window of its own, with its title
// bar and the tab, in both themes and languages. And the view of a property with characteristics of every kind.

import { expect, test } from "vitest";
import { page } from "vitest/browser";
import EditorPage from "./EditorPage.svelte";
import type { EntityView } from "../lib/api/bindings";
import { machineView, row, withIds } from "../lib/fixtures";
import { msg, t } from "../lib/i18n/i18n.svelte";
import { coreMock, LOOKS, MFG, mockApp, mounted, settled, shoot, until } from "../lib/scene";

for (const look of LOOKS) {
  test(`scene_editor_window_${look.name}`, async () => {
    mockApp(
      look,
      (cmd, args) => {
        if (cmd === "claim_tab_drop") return 10_000;
        if (cmd === "answer_tab_drop") return true;
        if (cmd === "editor_startup") return {
          owner: "main", drop_id: 1, part: null,
          tabs: [{ target: { type: "Entity", iri: `${MFG}Machine`, name: "Machine", kind: "Class" }, mode: "editor", unsaved: null, view: null }],
        };
        return coreMock(cmd, args);
      },
      "editor-1",
    );
    await mounted(EditorPage, {}, async () => {
      await until(() => document.querySelectorAll('[role="tree"] [role="treeitem"]').length > 3, "the rows of the view");
      await settled();
      await shoot(page, `editor-window-${look.name}`);
    });
  });
}

/** A property with a characteristic that holds and one that does not, each free to change and not; the last holds by an
 *  axiom of an ontology that cannot be changed. */
function property(): EntityView {
  const view = machineView();
  const group = (id: string, title: ReturnType<typeof msg>, on: boolean, free: boolean, editable = true) =>
    ({ id: `object.${id}`, title, add: free ? ("Characteristic" as const) : null, rows: on ? [row(300 + id.length, [], editable, editable ? 3 : 0)] : [] });
  return withIds({
    ...view,
    iri: `${MFG}hasPart`,
    name: "hasPart",
    shown: { ...view.shown, text: "hasPart" },
    kinds: ["ObjectProperty"],
    sections: [
      {
        id: "characteristics",
        title: msg("section-characteristics"),
        groups: [
          group("functional", msg("characteristic-functional"), true, true),
          group("symmetric", msg("characteristic-symmetric"), false, true),
          group("reflexive", msg("characteristic-reflexive"), false, false),
          group("irreflexive", msg("characteristic-irreflexive"), true, false),
          group("transitive", msg("characteristic-transitive"), true, true, false),
        ],
      },
    ],
  });
}

/** The editor window with that property. */
async function withProperty(look: (typeof LOOKS)[number], run: () => Promise<void>) {
  mockApp(
    look,
    (cmd, args) => {
      if (cmd === "claim_tab_drop") return 10_000;
      if (cmd === "answer_tab_drop") return true;
      if (cmd === "editor_startup") return {
        owner: "main", drop_id: 1, part: null,
        tabs: [{ target: { type: "Entity", iri: `${MFG}hasPart`, name: "hasPart", kind: "ObjectProperty" }, mode: "editor", unsaved: null, view: null }],
      };
      if (cmd === "view_entity") return property();
      return coreMock(cmd, args);
    },
    "editor-1",
  );
  await mounted(EditorPage, {}, async () => {
    await until(() => document.querySelectorAll(".cc").length === 5, "the characteristics");
    await run();
  });
}

for (const look of LOOKS) {
  test(`scene_property_characteristics_${look.name}`, async () => {
    await withProperty(look, async () => {
      document.querySelector<HTMLElement>(".cc.on:not(:disabled)")?.focus();
      await settled();
      await shoot(page.getByRole("group").filter({ hasText: document.querySelector(".cc")?.textContent?.trim() ?? "" }), `property-characteristics-${look.name}`);
    });
  });
}

test("a_characteristic_that_cannot_be_switched_off_shows_a_lock_and_why", async () => {
  await withProperty(LOOKS[0], async () => {
    const open = [...document.querySelectorAll<HTMLElement>(".cc.on:disabled")].filter((chip) => !chip.querySelector(".lk"));
    expect(open.map((chip) => `${chip.textContent?.trim()}: ${chip.title}`), "without a lock").toEqual([]);
    const why = Object.fromEntries([...document.querySelectorAll<HTMLElement>(".cc:disabled")].map((chip) => [chip.textContent?.trim(), chip.title]));
    expect(why).toEqual({ Reflexive: t("characteristic-read-only"), Irreflexive: t("characteristic-read-only"), Transitive: t("characteristic-inherited") });
  });
});
