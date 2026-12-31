// The dialogs „New Entity“ and „Move Axioms“.

import { shownAt } from "../fixtures";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { flushSync, mount, tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { MovePreview, NewEntityDto, NewEntityPreview } from "../api/bindings";
import DeleteEntities from "./DeleteEntities.svelte";
import MoveAxioms from "./MoveAxioms.svelte";
import NewEntity from "./NewEntity.svelte";
import { Workspace, type NewEntityContext } from "./workspace.svelte";
import { cleanUp, mountTest, unmountTest, until as untilEvery } from "../../test/helpers";
import { foreign } from "../i18n/i18n.svelte";

const until10 = (check: () => boolean) => untilEvery(check, 10);

let component: ReturnType<typeof mount> | null = null;
let ws: Workspace | null = null;

afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      ws?.stop();
      ws = null;
    },
  }),
);

function workspace(): Workspace {
  mockWindows("main");
  const w = new Workspace();
  ws = w;
  w.project = {
    revision: 4,
    root: "/p",
    documents: [
      { id: 1, path: shownAt("/p/mfg.ttl"), key: "mfg.ttl", name: "", format: "Turtle", keeps_text: true, origin: { type: "Project" } },
      { id: 2, path: shownAt("/p/mfg-de.ttl"), key: "mfg-de.ttl", name: "", format: "Turtle", keeps_text: true, origin: { type: "Project" } },
      { id: 3, path: shownAt("/p/bfo.owl"), key: "bfo.owl", name: "", format: "RDF/XML", keeps_text: true, origin: { type: "External" } },
    ],
    current: 1,
    name: "p",
    has_settings: true,
  };
  w.current = 1;
  w.documents = new Map([
    [1, { id: 1, name: "mfg", path: shownAt("/p/mfg.ttl"), editable: true, dirty: false, gone: false }],
    [2, { id: 2, name: "mfg-de", path: shownAt("/p/mfg-de.ttl"), editable: true, dirty: false, gone: false }],
    [3, { id: 3, name: "bfo", path: shownAt("/p/bfo.owl"), editable: false, dirty: false, gone: false }],
  ]);
  return w;
}

function input(element: HTMLInputElement | null, value: string) {
  if (!element) throw new Error("no input");
  element.value = value;
  element.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

/** The refusal of a change whose preview is out of date, as the bridge sends it. */
const previewChanged = { diagnostics: [], code: "PreviewChanged", message: foreign("changed"), rejection: null, field: null, unsaved: null, path: null, declarations: null, disk: null };

describe("New Entity", () => {
  function mountNew(context: NewEntityContext) {
    const asked: NewEntityDto[] = [];
    const made: NewEntityDto[] = [];
    /** What the core goes by now; a test changes it as another window or a settings file would. */
    const now = { revision: 4, namespace: "http://e/mfg#", targets: {} as Partial<Record<string, number>>, created: null as string | null, held: false };
    /** The keys and revisions `new_entity` was called with, accepted or not. */
    const sent: { key: string; expected: number }[] = [];
    const keyOf = (request: NewEntityDto) => `key:${now.namespace}:${request.name}:${request.iri ?? ""}:${request.doc ?? ""}`;
    mockIPC((cmd, args) => {
      if (cmd === "preview_new_entity") {
        const request = (args as { request: NewEntityDto }).request;
        asked.push(request);
        const fragment = request.name.trim().replace(/\s+(\w)/g, (_, c: string) => c.toUpperCase());
        const generated = `${now.namespace}${fragment.charAt(0).toUpperCase()}${fragment.slice(1)}`;
        const preview: NewEntityPreview = {
          revision: now.revision,
          doc: request.doc ?? now.targets[request.kind] ?? 1,
          generated,
          generated_shown: generated.replace("http://e/mfg#", "mfg:"),
          iri: request.iri?.replace("mfg:", "http://e/mfg#") ?? generated,
          axioms: [[{ type: "Keyword", text: "Declaration" }]],
          created: now.created,
          checks: request.name.trim() === "" ? [{ code: "NameMissing", blocker: true, message: foreign("Enter a name") }] : [],
          key: keyOf(request),
        };
        return now.held ? new Promise(() => {}) : preview;
      }
      if (cmd === "new_entity") {
        const { request, expected, key } = args as { request: NewEntityDto; expected: number; key: string };
        sent.push({ key, expected });
        if (key !== keyOf(request) || expected !== now.revision) throw previewChanged;
        made.push(request);
        return { applied: { revision: 5, label: foreign("New Class"), effect: true, created: [], renamed: [] }, iri: request.iri ?? "http://e/mfg#CuttingTool" };
      }
      return null;
    });
    const w = workspace();
    let closed = false;
    component = mountTest(NewEntity, { target: document.body, props: { ws: w, context, onclose: () => (closed = true) } });
    flushSync();
    return { asked, made, sent, now, closed: () => closed, w };
  }

  it("title_follows_the_context", () => {
    mountNew({ type: "below", kind: "Class", parent: "http://e/mfg#Machine", name: "Machine" });
    expect(document.querySelector(".dlg-h .t")?.textContent?.replace(/\s+/g, " ").trim()).toBe("New C Subclass of Machine");
    // Kind and parent are fixed: no choice of the kind.
    expect(document.querySelector('[role="radiogroup"]')).toBeNull();
  });

  it("iri_follows_the_name_until_unticked_then_ticked_again", async () => {
    const { asked } = mountNew({ type: "any", kind: "Class" });
    // Nothing chosen: the kind can still be changed.
    expect(document.querySelectorAll('[role="radio"]').length).toBe(6);
    const iri = () => document.querySelector<HTMLInputElement>('input[aria-label="IRI"]');
    const generate = () => document.querySelector<HTMLInputElement>(".gen input");
    input(document.querySelector('input[aria-label="Name"]'), "cutting tool");
    // Ticked: shown as the settings say, not to be typed in.
    await until10(() => iri()?.value === "mfg:CuttingTool");
    expect(iri()?.readOnly).toBe(true);
    generate()?.click();
    flushSync();
    expect(iri()?.readOnly).toBe(false);
    input(iri(), "mfg:Tool");
    await until10(() => asked.some((r) => r.iri === "mfg:Tool"));
    // The name no longer changes it.
    input(document.querySelector('input[aria-label="Name"]'), "drill");
    expect(iri()?.value).toBe("mfg:Tool");
    generate()?.click();
    flushSync();
    await until10(() => iri()?.value === "mfg:Drill");
  });

  it("a_preview_without_namespace_removes_the_previous_iri_tooltip", async () => {
    const { tipOwner } = await import("../popup/tooltip");
    mockIPC((cmd, args) => {
      if (cmd !== "preview_new_entity") return null;
      const doc = (args as { request: NewEntityDto }).request.doc ?? 1;
      const iri = doc === 1 ? "http://e/mfg#Drill" : null;
      return {
        revision: 4, doc, generated: iri, generated_shown: iri, iri, axioms: [],
        created: null,
        checks: iri ? [] : [{ code: "NoNamespace", blocker: true, message: foreign("No namespace") }], key: `key:${doc}`,
      };
    });
    component = mountTest(NewEntity, {
      target: document.body,
      props: { ws: workspace(), context: { type: "kind", kind: "Class" }, onclose: () => {} },
    });
    flushSync();
    input(document.querySelector('input[aria-label="Name"]'), "drill");
    const field = () => document.querySelector<HTMLInputElement>('input[aria-label="IRI"]')!;
    await until10(() => field().value === "http://e/mfg#Drill");
    expect(tipOwner(field())?.getAttribute("data-tip")).toBe("http://e/mfg#Drill");
    document.querySelector<HTMLButtonElement>('button[aria-label="Target Ontology"]')!.click();
    flushSync();
    document.querySelectorAll<HTMLButtonElement>(".mopt")[1].click();
    await until10(() => document.querySelector(".ne .note.error")?.textContent?.trim() === "No namespace");
    expect(field().value).toBe("");
    expect(tipOwner(field())?.getAttribute("data-tip")).not.toBe("http://e/mfg#Drill");
  });

  it("target_is_the_current_ontology_until_another_is_chosen", async () => {
    const { asked, made } = mountNew({ type: "kind", kind: "Class" });
    const pick = () => document.querySelector<HTMLButtonElement>('button[aria-label="Target Ontology"]');
    expect(pick()?.textContent).toContain("mfg");
    expect(pick()?.textContent).toContain("Working Ontology");
    pick()?.click();
    flushSync();
    // A popup like a combobox with a filter, only editable ontologies.
    expect(document.querySelector('input[aria-label="Filter Ontologies"]')).not.toBeNull();
    const options = [...document.querySelectorAll<HTMLButtonElement>(".mopt")];
    expect(options.map((o) => o.querySelector(".name")?.textContent)).toEqual(["mfg", "mfg-de"]);
    options[1].click();
    flushSync();
    expect(document.querySelector(".mopt")).toBeNull();
    expect(pick()?.textContent).toContain("mfg-de");
    expect(pick()?.textContent).not.toContain("Working Ontology");
    input(document.querySelector('input[aria-label="Name"]'), "drill");
    await until10(() => asked.some((r) => r.doc === 2));
    const create = [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create");
    await until10(() => create?.disabled === false);
    create?.click();
    await until10(() => made.length === 1);
    expect(made[0].doc).toBe(2);
  });

  it("the_target_follows_the_kind_until_one_is_chosen", async () => {
    const { now, asked } = mountNew({ type: "any", kind: "Class" });
    now.targets = { NamedIndividual: 2, DataProperty: 1 };
    const pick = () => document.querySelector<HTMLButtonElement>('button[aria-label="Target Ontology"]')!;
    const kind = (at: number) => {
      document.querySelectorAll<HTMLButtonElement>('[role="radio"]')[at].click();
      flushSync();
    };
    input(document.querySelector('input[aria-label="Name"]'), "press");
    await until10(() => asked.at(-1)?.name === "press");
    expect(pick().textContent).toContain("Working Ontology");
    kind(4);
    await until10(() => pick().textContent!.includes("mfg-de"));
    expect(pick().textContent).not.toContain("Working Ontology");
    // The core says where it goes; nothing is chosen.
    expect(asked.at(-1)).toMatchObject({ kind: "NamedIndividual", doc: null });
    kind(0);
    await until10(() => pick().textContent!.includes("Working Ontology"));
    pick().click();
    flushSync();
    document.querySelectorAll<HTMLButtonElement>(".mopt")[1].click();
    flushSync();
    kind(1);
    await until10(() => asked.at(-1)?.kind === "ObjectProperty");
    expect(asked.at(-1)?.doc).toBe(2);
    expect(pick().textContent).toContain("mfg-de");
    // Also for a kind that has another target of its own.
    kind(2);
    await until10(() => asked.at(-1)?.kind === "DataProperty");
    expect(asked.at(-1)?.doc).toBe(2);
    expect(pick().textContent).toContain("mfg-de");
  });

  it("the_current_ontology_can_be_chosen_over_a_fixed_target", async () => {
    const { now, asked, made } = mountNew({ type: "kind", kind: "Class" });
    now.targets = { Class: 2 };
    const pick = () => document.querySelector<HTMLButtonElement>('button[aria-label="Target Ontology"]')!;
    input(document.querySelector('input[aria-label="Name"]'), "press");
    await until10(() => pick().textContent!.includes("mfg-de"));
    pick().click();
    flushSync();
    document.querySelectorAll<HTMLButtonElement>(".mopt")[0].click();
    await until10(() => asked.at(-1)?.doc === 1);
    expect(pick().textContent).toContain("Working Ontology");
    const create = [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create")!;
    await until10(() => !create.disabled);
    create.click();
    await until10(() => made.length === 1);
    expect(made[0].doc).toBe(1);
  });

  it("the_time_of_the_preview_is_sent_along", async () => {
    const { now, asked, made } = mountNew({ type: "kind", kind: "Class" });
    now.created = "2026-01-02T03:04:05Z";
    input(document.querySelector('input[aria-label="Name"]'), "press");
    const create = [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create")!;
    await until10(() => !create.disabled);
    now.created = "2026-01-02T03:04:06Z";
    create.click();
    await until10(() => made.length === 1);
    expect(made[0].created).toBe("2026-01-02T03:04:05Z");
    // Each preview is about its own moment.
    expect(asked.every((request) => request.created === null)).toBe(true);
  });

  it("focus_returns_after_esc", async () => {
    const before = document.createElement("button");
    document.body.append(before);
    before.focus();
    const { closed } = mountNew({ type: "kind", kind: "Class" });
    expect(document.activeElement).not.toBe(before);
    document.querySelector(".dlg")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(closed()).toBe(true);
    if (component) await unmountTest(component);
    component = null;
    await tick();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(document.activeElement).toBe(before);
  });

  it("axioms_fold", async () => {
    mountNew({ type: "kind", kind: "Class" });
    input(document.querySelector('input[aria-label="Name"]'), "drill");
    await until10(() => document.querySelector(".ax .fold") !== null);
    expect(document.querySelector(".axioms")).toBeNull();
    (document.querySelector(".ax .fold") as HTMLButtonElement).click();
    flushSync();
    expect(document.querySelector(".axioms")).not.toBeNull();
  });

  it("create_makes_it_and_opens_its_tab", async () => {
    const { made, closed, w } = mountNew({ type: "kind", kind: "Class" });
    const create = [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create");
    expect(create?.disabled).toBe(true);
    input(document.querySelector('input[aria-label="Name"]'), "cutting tool");
    await until10(() => create?.disabled === false);
    create?.click();
    await until10(() => closed());
    expect(made[0]).toMatchObject({ kind: "Class", name: "cutting tool", iri: null, parent: null });
    expect(w.tabs.some((t) => t.target.type === "entity" && t.target.iri === "http://e/mfg#CuttingTool")).toBe(true);
  });

  it("an_out_of_date_preview_is_shown_anew_before_the_entity_is_made", async () => {
    const { asked, made, sent, now, closed, w } = mountNew({ type: "kind", kind: "Class" });
    const create = () => [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create");
    const iri = () => document.querySelector<HTMLInputElement>('input[aria-label="IRI"]')?.value;
    const hint = () => document.querySelector(".ne")?.textContent?.includes("Changed since the preview") === true;
    input(document.querySelector('input[aria-label="Name"]'), "drill");
    await until10(() => create()?.disabled === false);
    expect(iri()).toBe("mfg:Drill");
    now.namespace = "http://other/";
    now.revision = 5;
    const reported = vi.spyOn(w, "report");
    create()?.click();
    // The entity it would make now is shown, without a change of the fields.
    await until10(() => iri() === "http://other/Drill" && create()?.disabled === false);
    expect(hint()).toBe(true);
    expect(made).toEqual([]);
    expect(closed()).toBe(false);
    expect(reported).not.toHaveBeenCalled();
    expect(asked.map((r) => r.name)).toEqual(["drill", "drill"]);
    create()?.click();
    await until10(() => closed());
    expect(sent).toEqual([
      { key: "key:http://e/mfg#:drill::", expected: 4 },
      { key: "key:http://other/:drill::", expected: 5 },
    ]);
    expect(made.length).toBe(1);
  });

  it("the_iri_stays_while_an_out_of_date_preview_is_asked_for_again", async () => {
    const { asked, now } = mountNew({ type: "kind", kind: "Class" });
    const create = () => [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create");
    const iri = () => document.querySelector<HTMLInputElement>('input[aria-label="IRI"]')?.value;
    input(document.querySelector('input[aria-label="Name"]'), "drill");
    await until10(() => create()?.disabled === false);
    now.namespace = "http://other/";
    // However long the answer takes, the preview is the one before.
    now.held = true;
    create()?.click();
    await until10(() => create()?.textContent === "Create" && create()?.disabled === true);
    expect(iri()).toBe("mfg:Drill");
    await until10(() => asked.length === 2);
    flushSync();
    expect(iri()).toBe("mfg:Drill");
    // An IRI written by hand starts from the one shown.
    document.querySelector<HTMLInputElement>('.gen input[type="checkbox"]')?.click();
    flushSync();
    expect(iri()).toBe("mfg:Drill");
  });

  it("the_hint_at_a_renewed_preview_goes_with_the_next_input", async () => {
    const { now } = mountNew({ type: "kind", kind: "Class" });
    const create = () => [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create");
    const hint = () => document.querySelector(".ne")?.textContent?.includes("Changed since the preview") === true;
    input(document.querySelector('input[aria-label="Name"]'), "drill");
    await until10(() => create()?.disabled === false);
    now.namespace = "http://other/";
    create()?.click();
    await until10(hint);
    input(document.querySelector('input[aria-label="Name"]'), "saw");
    expect(hint()).toBe(false);
    await until10(() => create()?.disabled === false);
    expect(hint()).toBe(false);
  });

  it("a_planned_entity_never_pairs_an_old_iri_with_the_next_name", async () => {
    const { cachedAnswer } = await import("../popup/answers");
    mountNew({ type: "kind", kind: "Class" });
    const name = document.querySelector<HTMLInputElement>('input[aria-label="Name"]');
    const target = { type: "entity" as const, iri: "http://e/mfg#Drill" };
    input(name, "drill");
    await until10(() => cachedAnswer(target, 4)?.type === "planned");
    input(name, "saw");
    expect(cachedAnswer(target, 4) ?? {}).not.toMatchObject({ type: "planned", entity: { name: "saw" } });
  });

  it("changed_name_waits_for_its_preview_before_create", async () => {
    const { made, closed } = mountNew({ type: "kind", kind: "Class" });
    const create = () => [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create");
    const name = document.querySelector<HTMLInputElement>('input[aria-label="Name"]');
    input(name, "drill");
    await until10(() => create()?.disabled === false);
    // Typed on: the preview of „drill“ still shows, but it is not the new name's.
    input(name, "drill press");
    expect(create()?.disabled).toBe(true);
    create()?.click();
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(made).toEqual([]);
    await until10(() => create()?.disabled === false);
    create()?.click();
    await until10(() => closed());
    expect(made[0]).toMatchObject({ name: "drill press" });
  });
});

describe("Enter before the preview of a new entity", () => {
  const nameField = () => document.querySelector<HTMLInputElement>('input[aria-label="Name"]')!;
  const enter = () => {
    nameField().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    flushSync();
  };
  const type = (text: string) => {
    nameField().value = text;
    nameField().dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  /** The dialog over a core that takes every name but says `check` of it, if anything. */
  function mountOver(check: NewEntityPreview["checks"][number] | null) {
    const seen = { asked: 0, made: [] as string[], closed: false };
    mockIPC((cmd, args) => {
      const { request } = (args ?? {}) as { request: NewEntityDto };
      if (cmd === "preview_new_entity") {
        seen.asked++;
        return { revision: 4, doc: 1, generated: "", generated_shown: "", iri: "http://e/a", axioms: [], created: null, checks: check ? [check] : [], key: "k" };
      }
      if (cmd === "new_entity") {
        seen.made.push(request.name);
        return { applied: { revision: 5, label: foreign("New Class"), effect: true, created: [], renamed: [] }, iri: "http://e/a" };
      }
      return null;
    });
    component = mountTest(NewEntity, { target: document.body, props: { ws: workspace(), context: { type: "kind", kind: "Class" }, onclose: () => (seen.closed = true) } });
    flushSync();
    return seen;
  }
  const settled = () => new Promise((resolve) => setTimeout(resolve, 250));

  it("enter_creates_once_the_preview_is_there", async () => {
    const seen = mountOver(null);
    type("drill");
    enter();
    expect(seen.made).toEqual([]);
    await until10(() => seen.closed);
    expect(seen.made).toEqual(["drill"]);
  });

  it("another_name_drops_the_enter_before", async () => {
    const seen = mountOver(null);
    type("drill");
    enter();
    type("drill press");
    await settled();
    expect(seen.asked).toBeGreaterThan(0);
    expect(seen.made).toEqual([]);
  });

  it.each([true, false])("what_the_preview_objects_to_drops_the_enter_before (blocker: %s)", async (blocker) => {
    const seen = mountOver({ code: "Punning", blocker, message: foreign("This name is taken") });
    type("drill");
    enter();
    await until10(() => document.querySelector(".ne")?.textContent?.includes("This name is taken") === true);
    await settled();
    expect(seen.made).toEqual([]);
  });
});

describe("Move Axioms", () => {
  it("a_move_preview_error_belongs_only_to_its_target", async () => {
    const asked: number[] = [];
    mockIPC((cmd, args) => {
      if (cmd !== "preview_move") return null;
      const to = (args as { to: number }).to;
      asked.push(to);
      if (to === 1) throw new Error("first target unavailable");
      return new Promise<MovePreview>(() => {});
    });
    component = mountTest(MoveAxioms, {
      target: document.body,
      props: { ws: workspace(), ids: [{ doc: 3, key: 7 }], to: 1, onclose: () => {} },
    });
    flushSync();
    await until10(() => document.querySelector(".mv")?.textContent?.includes("first target unavailable") === true);
    document.querySelectorAll<HTMLButtonElement>(".target")[1].click();
    flushSync();
    await until10(() => asked.includes(2));
    expect(document.querySelector(".mv")?.textContent).not.toContain("first target unavailable");
  });

  it("move_takes_only_the_preview_of_the_last_choice", async () => {
    const pending: { to: number; reply: (p: MovePreview) => void }[] = [];
    const applied: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "preview_move") {
        return new Promise<MovePreview>((resolve) => pending.push({ to: (args as { to: number }).to, reply: resolve }));
      }
      if (cmd === "move_axioms") applied.push(args);
      return null;
    });
    component = mountTest(MoveAxioms, { target: document.body, props: { ws: workspace(), ids: [{ doc: 3, key: 7 }], to: 1, onclose: () => {} } });
    flushSync();
    await until10(() => pending.length === 1);
    const targets = () => document.querySelectorAll<HTMLButtonElement>(".target");
    // mfg-de, then mfg again: three questions, the first and the last for the same target.
    targets()[1].click();
    flushSync();
    await until10(() => pending.length === 2);
    targets()[0].click();
    flushSync();
    await until10(() => pending.length === 3);
    const preview = (revision: number, message: string): MovePreview => ({
      revision,
      moved: [{ doc: 3, key: 7 }],
      removed: [],
      unchanged: [],
      axioms: [],
      imports: [],
      checks: [{ code: "ImportCycle", blocker: false, message: foreign(message) }],
    });
    pending[2].reply(preview(6, "latest"));
    await until10(() => document.querySelector(".note")?.textContent?.trim() === "latest");
    // The answer to the first question comes last: it is older and not taken.
    pending[0].reply(preview(4, "oldest"));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(document.querySelector(".note")?.textContent?.trim()).toBe("latest");
    [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Move")?.click();
    await until10(() => applied.length === 1);
    expect(applied[0]).toMatchObject({ to: 1, expected: 6 });
  });

  it("what_blocks_and_what_is_only_warned_of_have_signs_of_their_own", async () => {
    mockIPC((cmd) =>
      cmd === "preview_move"
        ? ({
            revision: 4, moved: [{ doc: 3, key: 7 }], removed: [], unchanged: [], axioms: [], imports: [],
            checks: [{ code: "ImportCycle", blocker: true, message: foreign("blocks") }, { code: "ImportCycle", blocker: false, message: foreign("warns") }],
          } satisfies MovePreview)
        : null,
    );
    component = mountTest(MoveAxioms, { target: document.body, props: { ws: workspace(), ids: [{ doc: 3, key: 7 }], to: 1, onclose: () => {} } });
    await until10(() => document.querySelectorAll(".note").length >= 2);
    const signs = ["blocks", "warns"].map((text) => [...document.querySelectorAll(".note")].find((e) => e.textContent?.includes(text))?.querySelector('[role="img"]'));
    expect(signs.map((sign) => sign?.getAttribute("aria-label"))).toEqual(["Error", "Warning"]);
    const drawn = signs.map((sign) => sign?.querySelector("svg")?.innerHTML);
    expect(drawn.every(Boolean)).toBe(true);
    expect(drawn[0]).not.toBe(drawn[1]);
  });

  /** The writer's refusal: the model changed since the preview. */
  const conflict = () => {
    throw { code: "Rejected", message: foreign("changed since"), diagnostics: [], rejection: { type: "Conflict", expected: 4, current: 5, cause: { type: "HistoryExpired" } } };
  };

  it("moving_axioms_changed_since_the_preview_shows_what_it_means_now", async () => {
    let revision = 4;
    const expected: number[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "preview_move") {
        return { revision, moved: [{ doc: 3, key: 7 }], removed: [], unchanged: [], axioms: [], imports: [], checks: [{ code: "ImportCycle", blocker: false, message: foreign(`at ${revision}`) }] } satisfies MovePreview;
      }
      if (cmd !== "move_axioms") return null;
      expected.push((args as { expected: number }).expected);
      if (expected.length > 1) return { revision: 6, label: foreign("Move Axiom to mfg"), effect: true, created: [], renamed: [] };
      revision = 5;
      return conflict();
    });
    const w = workspace();
    let closed = false;
    component = mountTest(MoveAxioms, { target: document.body, props: { ws: w, ids: [{ doc: 3, key: 7 }], to: 1, onclose: () => (closed = true) } });
    const move = () => [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Move");
    const says = (text: string) => [...document.querySelectorAll(".note")].some((e) => e.textContent?.includes(text));
    await until10(() => says("at 4"));
    move()?.click();
    await until10(() => says("at 5"));
    expect(says("Changed since the preview")).toBe(true);
    expect(w.error).toBe("");
    expect(closed).toBe(false);
    move()?.click();
    await until10(() => closed);
    expect(expected).toEqual([4, 5]);
  });

  it("deleting_entities_changed_since_the_preview_shows_what_it_means_now", async () => {
    let revision = 4;
    const expected: number[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "preview_delete_entities") return { revision, removed: [{ doc: 1, key: 7 }], per_document: [[1, "mfg", revision]], checks: [] };
      if (cmd !== "delete_entities") return null;
      expected.push((args as { expected: number }).expected);
      if (expected.length > 1) return { revision: 6, label: foreign("Delete Class A"), effect: true, created: [], renamed: [] };
      revision = 5;
      return conflict();
    });
    const w = workspace();
    let closed = false;
    component = mountTest(DeleteEntities, { target: document.body, props: { ws: w, iris: ["http://e/A"], names: ["A"], onclose: () => (closed = true) } });
    const remove = () => [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Delete");
    await until10(() => document.body.textContent?.includes("4 Axioms") ?? false);
    remove()?.click();
    await until10(() => document.body.textContent?.includes("5 Axioms") ?? false);
    expect(document.body.textContent).toContain("Changed since the preview");
    remove()?.click();
    await until10(() => closed);
    expect(expected).toEqual([4, 5]);
  });

  it("moving_a_row_with_a_single_target_asks_first", async () => {
    const asked: string[] = [];
    mockIPC((cmd) => {
      asked.push(cmd);
      return cmd === "preview_move" ? { revision: 4, moved: [{ doc: 1, key: 7 }], removed: [], unchanged: [], axioms: [], imports: [], checks: [] } : null;
    });
    const w = workspace();
    const row = [{ doc: 1, key: 7 }];
    // `mfg-de` is the only place it can go to.
    w.requestMove(row);
    expect(w.dialog.current).toMatchObject({ type: "moveAxioms", value: { ids: row } });
    component = mountTest(MoveAxioms, { target: document.body, props: { ws: w, ids: row, onclose: () => {} } });
    await until10(() => document.querySelector(".sum")?.textContent === "1 Axiom Moved");
    expect(document.querySelectorAll(".target .ont").length).toBe(1);
    expect(asked).not.toContain("move_axioms");
  });

  it("move_dialog_targets_imports_and_summary", async () => {
    const moved: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "preview_move") {
        const preview: MovePreview = {
          revision: 4,
          moved: [{ doc: 1, key: 7 }],
          removed: [{ doc: 1, key: 8 }],
          unchanged: [],
          axioms: [],
          imports: [{ from: 1, iri: "http://e/mfg", name: "mfg", cycle: false }],
          checks: [],
        };
        return preview;
      }
      if (cmd === "move_axioms") {
        moved.push(args);
        return { revision: 5, label: foreign("Move 2 Axioms to mfg-de"), effect: true, created: [], renamed: [] };
      }
      return null;
    });
    const w = workspace();
    let closed = false;
    component = mountTest(MoveAxioms, {
      target: document.body,
      props: {
        ws: w,
        ids: [
          { doc: 1, key: 7 },
          { doc: 1, key: 8 },
        ],
        onclose: () => (closed = true),
      },
    });
    flushSync();
    // Only the other editable ontology: not the source, not the read-only one.
    const targets = [...document.querySelectorAll(".target .ont")].map((e) => e.textContent);
    expect(targets).toEqual(["mfg-de"]);
    await until10(() => document.querySelector(".sum")?.textContent === "1 Axiom Moved · 1 Already There, Removed · 1 Import Added");
    // The import is optional.
    const check = document.querySelector<HTMLInputElement>('.check input[type="checkbox"]');
    expect(check?.checked).toBe(true);
    check?.click();
    flushSync();
    expect(document.querySelector(".sum")?.textContent).toBe("1 Axiom Moved · 1 Already There, Removed");
    [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Move")?.click();
    await until10(() => closed);
    expect(moved[0]).toMatchObject({ to: 2, addImports: false });
  });
});

describe("files of the Project tool window", () => {
  it("new_ontology_file_dialog", async () => {
    const made: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "new_file_formats") {
        return [
          { format: "Turtle", name: "Turtle" },
          { format: "RdfXml", name: "RDF/XML" },
          { format: "Manchester", name: "Manchester Syntax" },
        ];
      }
      if (cmd === "preview_new_file") {
        const request = (args as { request: { name: string; format: string } }).request;
        return {
          path: `mods/${request.name}.${request.format === "RdfXml" ? "owl" : "ttl"}`,
          suggested_iri: `http://e/${request.name}`,
          checks: request.name === "" ? [{ code: "NameMissing", blocker: true, message: foreign("Enter a name") }] : [],
          key: "k",
        };
      }
      if (cmd === "new_file") {
        made.push((args as { request: unknown }).request);
        return { path: "mods/tools.owl", doc: 7, label: "New Ontology tools.owl" };
      }
      if (cmd === "undo_state") return { revision: 4, undo: foreign("New Ontology tools.owl"), redo: null, undo_len: 1, redo_len: 0 };
      return null;
    });
    const w = workspace();
    let closed = false;
    const NewFile = (await import("./NewFile.svelte")).default;
    component = mountTest(NewFile, { target: document.body, props: { ws: w, kind: "Ontology", folder: "mods", onclose: () => (closed = true) } });
    flushSync();
    input(document.querySelector('input[aria-label="Name"]'), "tools");
    // The names come from the core.
    await until10(() => document.querySelectorAll(".fmt").length === 3);
    expect([...document.querySelectorAll(".fmt")].map((b) => b.textContent)).toEqual(["Turtle", "RDF/XML", "Manchester Syntax"]);
    [...document.querySelectorAll<HTMLButtonElement>(".fmt")].find((b) => b.textContent === "RDF/XML")?.click();
    flushSync();
    await until10(() => document.querySelector(".path .mono")?.textContent === "mods/tools.owl");
    expect(document.querySelector<HTMLInputElement>('input[aria-label="Ontology IRI"]')?.value).toBe("http://e/tools");
    const create = [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create");
    await until10(() => create?.disabled === false);
    create?.click();
    await until10(() => closed);
    expect(made[0]).toMatchObject({ kind: "Ontology", folder: "mods", name: "tools", format: "RdfXml", ontology_iri: null, set_current: true });
    expect(w.tabs.some((t) => t.target.type === "ontology" && t.target.doc === 7)).toBe(true);
  });

  it("new_ontology_preselects_the_format_the_core_lists_first", async () => {
    const made: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "new_file_formats") return [{ format: "Functional", name: "Functional Syntax" }, { format: "Turtle", name: "Turtle" }];
      if (cmd === "preview_new_file") return { path: "mods/x.ofn", suggested_iri: "http://e/x", checks: [], key: "k" };
      if (cmd === "new_file") made.push((args as { request: unknown }).request);
      return null;
    });
    const NewFile = (await import("./NewFile.svelte")).default;
    component = mountTest(NewFile, { target: document.body, props: { ws: workspace(), kind: "Ontology", folder: "mods", onclose: () => {} } });
    flushSync();
    await until10(() => document.querySelector('.fmt[aria-checked="true"]')?.textContent === "Functional Syntax");
    input(document.querySelector('input[aria-label="Name"]'), "x");
    const create = [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create");
    await until10(() => create?.disabled === false);
    create?.click();
    await until10(() => made.length === 1);
    expect(made[0]).toMatchObject({ format: "Functional" });
  });

  it("an_out_of_date_preview_of_a_new_file_is_shown_anew_before_it_is_made", async () => {
    /** What the core goes by now: the folder of the current ontology's IRI. */
    let base = "http://e/";
    const keyOf = (iri: string | null) => `key:${iri ?? base}`;
    const sent: { iri: string | null; key: string }[] = [];
    let previews = 0;
    mockIPC((cmd, args) => {
      if (cmd === "new_file_formats") return [{ format: "Turtle", name: "Turtle" }];
      const request = (args as { request: { ontology_iri: string | null } }).request;
      if (cmd === "preview_new_file") {
        previews++;
        return { path: "x.ttl", suggested_iri: `${base}x`, checks: [], key: keyOf(request.ontology_iri) };
      }
      if (cmd === "new_file") {
        const { key } = args as { key: string };
        sent.push({ iri: request.ontology_iri, key });
        if (key !== keyOf(request.ontology_iri)) throw previewChanged;
        return { path: "x.ttl", doc: null, label: "New Ontology x.ttl" };
      }
      return null;
    });
    const w = workspace();
    const reported = vi.spyOn(w, "report");
    let closed = false;
    const NewFile = (await import("./NewFile.svelte")).default;
    component = mountTest(NewFile, { target: document.body, props: { ws: w, kind: "Ontology", folder: "", onclose: () => (closed = true) } });
    flushSync();
    const create = () => [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create");
    const iri = () => document.querySelector<HTMLInputElement>('input[aria-label="Ontology IRI"]')?.value;
    const hint = () => document.querySelector(".nf")?.textContent?.includes("Changed since the preview") === true;
    input(document.querySelector('input[aria-label="Name"]'), "x");
    await until10(() => create()?.disabled === false);
    expect(iri()).toBe("http://e/x");
    // Another ontology becomes the current one in another window.
    base = "http://other/";
    const before = previews;
    create()?.click();
    await until10(() => iri() === "http://other/x" && create()?.disabled === false);
    expect(previews).toBe(before + 1);
    expect(hint()).toBe(true);
    expect(closed).toBe(false);
    expect(sent).toEqual([{ iri: null, key: "key:http://e/" }]);
    // An IRI written by hand stays, whatever the current ontology is.
    input(document.querySelector('input[aria-label="Ontology IRI"]'), "http://mine/x");
    expect(hint()).toBe(false);
    await until10(() => create()?.disabled === false);
    base = "http://third/";
    create()?.click();
    await until10(() => closed);
    expect(sent[1]).toEqual({ iri: "http://mine/x", key: "key:http://mine/x" });
    expect(reported).not.toHaveBeenCalled();
  });

  it("new_file_waits_for_the_preview_of_its_name", async () => {
    const made: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "preview_new_file") {
        const request = (args as { request: { name: string } }).request;
        const taken = request.name === "taken.md";
        return {
          path: `mods/${request.name}`,
          suggested_iri: null,
          checks: taken ? [{ code: "Exists", blocker: true, message: foreign("mods/taken.md exists already") }] : [],
          key: request.name,
        };
      }
      if (cmd === "new_file") made.push((args as { request: unknown }).request);
      return null;
    });
    const NewFile = (await import("./NewFile.svelte")).default;
    component = mountTest(NewFile, { target: document.body, props: { ws: workspace(), kind: "Text", folder: "mods", onclose: () => {} } });
    flushSync();
    const create = () => [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create");
    const name = document.querySelector<HTMLInputElement>('input[aria-label="Name"]');
    input(name, "notes.md");
    await until10(() => create()?.disabled === false);
    // A taken name, typed in before its preview: nothing is created with the preview of the name before.
    input(name, "taken.md");
    expect(create()?.disabled).toBe(true);
    create()?.click();
    await until10(() => document.querySelector(".note")?.textContent?.trim() === "mods/taken.md exists already");
    expect(create()?.disabled).toBe(true);
    expect(made).toEqual([]);
  });

  it("enter_makes_the_file_once_the_preview_is_there", async () => {
    const made: string[] = [];
    mockIPC((cmd, args) => {
      const { request } = (args ?? {}) as { request: { name: string } };
      if (cmd === "preview_new_file") {
        const taken = request.name === "taken.md";
        return { path: `mods/${request.name}`, suggested_iri: null, checks: taken ? [{ code: "Exists", blocker: true, message: foreign("It exists") }] : [], key: request.name };
      }
      if (cmd === "new_file") made.push(request.name);
      return null;
    });
    const NewFile = (await import("./NewFile.svelte")).default;
    component = mountTest(NewFile, { target: document.body, props: { ws: workspace(), kind: "Text", folder: "mods", onclose: () => {} } });
    flushSync();
    const name = document.querySelector<HTMLInputElement>('input[aria-label="Name"]')!;
    const enter = () => {
      name.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
      flushSync();
    };
    input(name, "taken.md");
    enter();
    await until10(() => document.querySelector(".note") !== null);
    expect(made).toEqual([]);
    input(name, "notes.md");
    enter();
    await until10(() => made.length > 0);
    expect(made).toEqual(["notes.md"]);
  });

  it.each([
    ["Turtle", 200],
    ["Functional", 200],
    ["Functional", 10],
  ])("enter_waits_for_the_formats_of_a_new_ontology: %s after %i ms", async (first, wait) => {
    const made: { name: string; format: string }[] = [];
    mockIPC(async (cmd, args) => {
      const { request } = (args ?? {}) as { request: { name: string; format: string } };
      if (cmd === "new_file_formats") {
        await new Promise((resolve) => setTimeout(resolve, wait));
        return [{ format: first, name: first }];
      }
      if (cmd === "preview_new_file") return { path: `mods/${request.name}`, suggested_iri: "http://e/o", checks: [], key: `${request.name}:${request.format}` };
      if (cmd === "new_file") made.push(request);
      return null;
    });
    const NewFile = (await import("./NewFile.svelte")).default;
    component = mountTest(NewFile, { target: document.body, props: { ws: workspace(), kind: "Ontology", folder: "mods", onclose: () => {} } });
    flushSync();
    const name = document.querySelector<HTMLInputElement>('input[aria-label="Name"]')!;
    input(name, "tools");
    name.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    flushSync();
    await until10(() => made.length > 0);
    expect(made.map((file) => [file.name, file.format])).toEqual([["tools", first]]);
  });

  it("new_folder_closes_without_error", async () => {
    for (const kind of ["Folder", "Text", "Catalog"] as const) {
      mockIPC((cmd) => {
        if (cmd === "preview_new_file") return { path: "mods/x", suggested_iri: null, checks: [], key: "k" };
        if (cmd === "new_file") return { path: "mods/x", doc: null, label: `New ${kind} x` };
        if (cmd === "undo_state") return { revision: 4, undo: foreign(`New ${kind} x`), redo: null, undo_len: 1, redo_len: 0 };
        if (cmd === "read_file") return { path: "mods/x", text: "", hash: "h" };
        return null;
      });
      const w = workspace();
      const errors: unknown[] = [];
      w.report = (err) => void errors.push(err);
      const request = w.dialog.replace({ type: "newFile", value: { kind, folder: "mods" } });
      const NewFile = (await import("./NewFile.svelte")).default;
      component = mountTest(NewFile, {
        target: document.body,
        props: {
          ws: w,
          get kind() {
            if (w.dialog.current !== request) throw new Error("read after close");
            return request.value.kind;
          },
          get folder() {
            if (w.dialog.current !== request) throw new Error("read after close");
            return request.value.folder;
          },
          onclose: () => {
            w.dialog.close(request);
            const shown = component;
            component = null;
            if (shown) void unmountTest(shown);
          },
        },
      });
      flushSync();
      input(document.querySelector('input[aria-label="Name"]'), "x");
      const create = [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Create");
      await until10(() => create?.disabled === false);
      create?.click();
      await until10(() => w.dialog.current === null && w.undoState !== null);
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect(errors).toEqual([]);
      w.stop();
      clearMocks();
      document.body.innerHTML = "";
    }
  });

  it("delete_files_dialog_names_consequences", async () => {
    const deleted: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "preview_delete_files")
        return {
          revision: 4,
          files: [
            {
              path: "mfg.ttl",
              kind: "Ontology",
              notes: [foreign("1 import in 1 ontology depends on it.")],
              details: [foreign("mfg-de.ttl imports it (http://e/mfg); the import will be resolved anew.")],
            },
            { path: "notes.md", kind: "Other", notes: [foreign("No other file depends on it.")], details: [] },
          ],
          checks: [],
          trash: true,
          undoable: true,
          key: "k1",
        };
      if (cmd === "delete_files") {
        deleted.push((args as { paths: string[] }).paths);
        return "Delete mfg.ttl";
      }
      if (cmd === "undo_state") return { revision: 4, undo: foreign("Delete mfg.ttl"), redo: null, undo_len: 1, redo_len: 0 };
      return null;
    });
    const w = workspace();
    let closed = false;
    const DeleteFiles = (await import("./DeleteFiles.svelte")).default;
    component = mountTest(DeleteFiles, { target: document.body, props: { ws: w, paths: ["mfg.ttl"], onclose: () => (closed = true) } });
    await until10(() => document.querySelector(".notes li") !== null);
    const [ontology, other] = document.querySelectorAll(".df .file");
    expect([...ontology.querySelectorAll(".notes > li")].map((li) => li.textContent)).toEqual(["1 import in 1 ontology depends on it."]);
    // The whole list waits behind its button, and a file without one has no button.
    const details = ontology.querySelector("details");
    expect(details?.open).toBe(false);
    expect(details?.querySelector("summary")?.textContent).toBe("Show details");
    expect([...(details?.querySelectorAll("li") ?? [])].map((li) => li.textContent)).toEqual(["mfg-de.ttl imports it (http://e/mfg); the import will be resolved anew."]);
    expect(other.querySelector("details")).toBeNull();
    // Enter there opens the list; it does not confirm the deletion.
    details?.querySelector("summary")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    await tick();
    expect(deleted).toEqual([]);
    expect(document.querySelector(".df")?.textContent).not.toMatch(/trash/i);
    [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Delete")?.click();
    await until10(() => closed);
    expect(deleted).toEqual([["mfg.ttl"]]);
    expect(w.undoState?.undo).toEqual(foreign("Delete mfg.ttl"));
  });

  it("delete_files_dialog_shows_the_preview_again_when_it_changed", async () => {
    const calls: [string, unknown][] = [];
    let previews = 0;
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      if (cmd === "preview_delete_files") {
        previews++;
        const notes = previews === 1 ? [] : [foreign("Its unsaved changes are lost.")];
        return { revision: 4, files: [{ path: "a.ttl", kind: "Ontology", notes, details: [] }], checks: [], trash: true, undoable: true, key: `k${previews}` };
      }
      if (cmd === "delete_files")
        throw previewChanged;
      return null;
    });
    const w = workspace();
    let closed = false;
    const DeleteFiles = (await import("./DeleteFiles.svelte")).default;
    component = mountTest(DeleteFiles, { target: document.body, props: { ws: w, paths: ["a.ttl"], onclose: () => (closed = true) } });
    await until10(() => document.querySelector(".df .file") !== null);
    [...document.querySelectorAll<HTMLButtonElement>(".dlg-f .btn")].find((b) => b.textContent === "Delete")?.click();
    await until10(() => document.querySelector(".notes li")?.textContent === "Its unsaved changes are lost.");
    expect(document.querySelector(".df")?.textContent).toContain("Changed since the preview");
    expect(closed).toBe(false);
    expect(calls.find(([cmd]) => cmd === "delete_files")?.[1]).toEqual({ paths: ["a.ttl"], key: "k1" });
  });

  it("delete_files_dialog_says_when_undo_cannot_bring_them_back", async () => {
    mockIPC((cmd) =>
      cmd === "preview_delete_files"
        ? { revision: 4, files: [{ path: "a.md", kind: "Other", notes: [], details: [] }], checks: [], trash: false, undoable: false, key: "k" }
        : null,
    );
    const w = workspace();
    const DeleteFiles = (await import("./DeleteFiles.svelte")).default;
    component = mountTest(DeleteFiles, { target: document.body, props: { ws: w, paths: ["a.md"], onclose: () => {} } });
    await until10(() => document.querySelector(".df")?.textContent?.includes("Undo is turned off") ?? false);
    const text = document.querySelector(".df")?.textContent ?? "";
    expect(text).toContain("Undo is turned off");
    expect(text).toContain("deleted for good");
    expect(text).not.toContain("brings it back");
    expect([...document.querySelectorAll(".dlg-f .btn")].map((b) => b.textContent)).toContain("Delete for Good");
  });
});
