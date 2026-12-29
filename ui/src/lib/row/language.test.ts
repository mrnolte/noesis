import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { LanguageDto } from "../api/bindings";
import { mfgView } from "../fixtures";
import { Workspace } from "../shell/workspace.svelte";
import ViewTab from "../view/ViewTab.svelte";
import { cleanUp, emitCore, mountTest, until } from "../../test/helpers";
import { foreign } from "../i18n/i18n.svelte";

let ws: Workspace | null = null;

afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
    },
  }),
);

const PENDING: LanguageDto = { document: null, closure: null, incomplete: true, pending: true, target_unavailable: null, document_targets: [], closure_targets: [] };
const READY: LanguageDto = {
  document: { expressivity: "ALE+(D)", profiles: ["DL", "EL"] },
  closure: { expressivity: "SROIQ(D)", profiles: [] },
  incomplete: true,
  pending: false,
  target_unavailable: null,
  document_targets: [],
  closure_targets: [],
};

/** The ontology tab of mfg, whose language the core answers with `language()`. */
async function mountMfg(language: () => LanguageDto): Promise<{ asked: number; set: unknown[] }> {
  const calls = { asked: 0, set: [] as unknown[] };
  const view = mfgView();
  mockIPC(
    (cmd, args) => {
      switch (cmd) {
        case "set_language_targets":
          calls.set.push(args);
          return { type: "Set", applied: { revision: view.revision, label: foreign("Set Targets"), effect: true, changed_docs: [], created: [], renamed: [] } };
        case "read_language_target": {
          const text = (args as { text: string }).text;
          if (text === "ALC") return "ALC";
          throw { code: "Invalid", message: foreign("No profile or description logic name: not a letter (at 2)") };
        }
        case "view_ontology":
          return view;
        case "ontology_language":
          calls.asked++;
          return language();
        case "undo_state":
          return { revision: view.revision, undo: null, redo: null, undo_len: 0, redo_len: 0 };
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  mockWindows("main");
  const w = new Workspace();
  ws = w;
  w.listen();
  w.project = { revision: 4, root: "/p", documents: [], current: 3, name: "p", has_settings: true };
  w.current = 3;
  w.openTab({ type: "ontology", doc: 3 });
  const tab = w.tab(w.active);
  if (!tab) throw new Error("no tab");
  mountTest(ViewTab, { target: document.body, props: { ws: w, tab } });
  await until(() => document.querySelector(".lang") !== null);
  return calls;
}

describe("dia_10 expressivity and profiles in the metrics", () => {
  it("shimmers until the core computed them, then shows them after LanguageChanged", async () => {
    let answer = PENDING;
    const calls = await mountMfg(() => answer);
    await until(() => calls.asked > 0);
    expect(document.querySelectorAll('.lang .bone[aria-busy="true"]').length).toBe(4);

    answer = READY;
    await emitCore("LanguageChanged", { doc: 3 });
    await until(() => document.querySelector(".lang .dl") !== null);
    const names = [...document.querySelectorAll(".lang .dl")].map((e) => e.textContent);
    expect(names).toEqual(["𝒜ℒℰ+(𝒟)", "𝒮ℛ𝒪ℐ𝒬(𝒟)"]);
    expect([...document.querySelectorAll(".lang .chip")].map((e) => e.textContent)).toEqual(["DL", "EL"]);
    expect(document.querySelector(".lang .none")?.textContent).toBe("None");
    // A line for the name, one for the profiles, one for the targets.
    expect([...document.querySelectorAll('.lang [role="rowheader"]')].map((e) => e.textContent)).toEqual(["DL Expressivity", "OWL 2 Profiles", "Targets"]);
    // The name in the font of the Language window: its own element, not the button's font.
    expect(document.querySelector(".lang .dl .dln")).not.toBeNull();
    expect(document.querySelector('.lang [aria-label="Incomplete"]')).not.toBeNull();
    expect(document.querySelector(".lang .bone")).toBeNull();
  });

  it("a_bar_shows_while_the_figures_are_computed_again", async () => {
    let answer = { ...READY, pending: true };
    await mountMfg(() => answer);
    await until(() => document.querySelector(".lang .dl") !== null);
    // The figures from before stay, a bar says that new ones come.
    expect(document.querySelector('.lang [role="progressbar"]')?.getAttribute("aria-label")).toBe("Computing");
    answer = READY;
    await emitCore("LanguageChanged", { doc: 3 });
    await until(() => document.querySelector('.lang [role="progressbar"]') === null);
  });

  it("ignores LanguageChanged of other documents", async () => {
    const calls = await mountMfg(() => READY);
    await until(() => document.querySelector(".lang .dl") !== null);
    const before = calls.asked;
    await emitCore("LanguageChanged", { doc: 99 });
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(calls.asked).toBe(before);
  });
});

describe("the metrics explain themselves and set targets", () => {
  it("a_target_outside_the_project_is_disabled_and_says_why", async () => {
    const calls = await mountMfg(() => ({ ...READY, target_unavailable: foreign("Outside this project") }));
    await until(() => document.querySelector(".lang .dl") !== null);
    const buttons = [...document.querySelectorAll<HTMLButtonElement>(".lang .tag")];
    expect(buttons).toHaveLength(2);
    for (const button of buttons) {
      expect(button.disabled).toBe(true);
      expect(button.title).toBe("Outside this project");
      button.click();
    }
    await tick();
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    expect(calls.set).toEqual([]);
  });

  it("open_target_popup_cannot_drop_a_profile_added_elsewhere", async () => {
    let profiles = ["EL"];
    const calls = await mountMfg(() => ({
      ...READY,
      document_targets: profiles.map((text) => ({ text, exceeded: false })),
    }));
    const pill = () => document.querySelector<HTMLButtonElement>(".lang .tag");
    await until(() => pill()?.textContent === "EL");
    pill()?.click();
    await until(() => document.querySelector(".tpop .mi") !== null);
    document.querySelectorAll<HTMLButtonElement>(".tpop .mi")[2].click();
    await tick();
    profiles = ["EL", "RL"];
    await emitCore("LanguageChanged", { doc: 3 });
    await until(() => pill()?.textContent === "EL, RL");
    // The choice joined the change and asks for confirmation.
    expect(document.querySelector(".tpop .changed")?.textContent).toContain("EL, RL");
    document.querySelector<HTMLButtonElement>(".tpop .btn.pri")?.click();
    await until(() => calls.set.length === 1);
    expect(calls.set).toEqual([{ doc: 3, side: "Ontology", expected: ["EL", "RL"], targets: ["EL", "QL", "RL"] }]);
  });

  it("a_click_explains_in_the_language_window", async () => {
    await mountMfg(() => READY);
    await until(() => document.querySelector(".lang .chip") !== null);
    const shown: string[] = [];
    if (!ws) throw new Error("no workspace");
    ws.openTool = (id) => shown.push(id);
    const el = [...document.querySelectorAll<HTMLButtonElement>(".lang .chip")].find((c) => c.textContent === "EL");
    el?.click();
    expect(shown).toEqual(["language"]);
    expect(ws.languageUi).toMatchObject({ doc: 3, side: "Ontology", tab: "EL", focus: null });
    document.querySelectorAll<HTMLButtonElement>(".lang .dl")[1]?.click();
    expect(ws.languageUi).toMatchObject({ doc: 3, side: "Closure", tab: "name", focus: null });
  });

  it("target_popup_sets_profiles_and_a_name_at_once", async () => {
    const calls = await mountMfg(() => READY);
    await until(() => document.querySelector(".lang .tag") !== null);
    // None set: the pill of none, dashed and grey, as the value type of an annotation.
    expect(document.querySelector(".lang .tag")?.classList.contains("none")).toBe(true);
    document.querySelector<HTMLButtonElement>(".lang .tag")?.click();
    await until(() => document.querySelector('[role="dialog"] .in') !== null);
    const profiles = () => [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] [role="checkbox"]')];
    expect(profiles().map((p) => p.textContent?.replace("✓", ""))).toEqual(["OWL 2 DL", "OWL 2 EL", "OWL 2 QL", "OWL 2 RL"]);
    profiles()[1].click();
    profiles()[3].click();
    await tick();
    expect(profiles().map((p) => p.getAttribute("aria-checked"))).toEqual(["false", "true", "false", "true"]);
    const input = document.querySelector<HTMLInputElement>('[role="dialog"] .in');
    if (!input) throw new Error("no field");
    input.value = "ALX";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await until(() => document.querySelector('[role="dialog"] .read.bad') !== null);
    expect(document.querySelector('[role="dialog"] .read')?.textContent).toContain("not a letter");
    expect(document.querySelector<HTMLButtonElement>('[role="dialog"] .btn.pri')?.disabled).toBe(true);
    input.value = "ALC";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await until(() => document.querySelector<HTMLButtonElement>('[role="dialog"] .btn.pri')?.disabled === false);
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await until(() => calls.set.length === 1);
    expect(calls.set[0]).toMatchObject({ doc: 3, side: "Ontology", expected: [], targets: ["EL", "RL", "ALC"] });
    await until(() => document.querySelector('[role="dialog"]') === null);
  });

  it("unchanged_targets_ask_nothing", async () => {
    const calls = await mountMfg(() => ({ ...READY, document_targets: [{ text: "EL", exceeded: false }] }));
    await until(() => document.querySelector(".lang .tag:not(.none)") !== null);
    document.querySelector<HTMLButtonElement>(".lang .tag")?.click();
    await until(() => document.querySelector('[role="dialog"] .btn.pri') !== null);
    document.querySelector<HTMLButtonElement>('[role="dialog"] .btn.pri')?.click();
    await until(() => document.querySelector('[role="dialog"]') === null);
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(calls.set).toEqual([]);
  });

  it("target_beside_the_value_warns_when_exceeded", async () => {
    await mountMfg(() => ({ ...READY, closure_targets: [{ text: "ALC", exceeded: true }] }));
    await until(() => document.querySelectorAll(".lang .tag").length === 2);
    const [own, closure] = [...document.querySelectorAll(".lang .tag")];
    expect(own.textContent).toBe("none");
    expect(closure.textContent).toBe("ALC");
    // The pill keeps its color; the value and a sign beside the pill say it.
    expect(closure.classList.contains("none")).toBe(false);
    expect(closure.className).not.toContain("exceeded");
    expect(document.querySelector('.lang [aria-label="Beyond ALC"]')).not.toBeNull();
    expect(document.querySelectorAll(".lang .dl")[1]?.classList.contains("exceeded")).toBe(true);
  });
});
