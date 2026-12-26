// What appears without the focus going there is told to screen readers: it stands in a live region, or the field with
// the focus names it as its description.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { type Component, flushSync } from "svelte";
import { afterEach, expect, test } from "vitest";
import type { TaskStatusDto } from "./lib/api/bindings";
import { foreign } from "./lib/i18n/i18n.svelte";
import FieldBox from "./lib/row/FieldBox.svelte";
import NewEntity from "./lib/shell/NewEntity.svelte";
import NewFile from "./lib/shell/NewFile.svelte";
import StatusBar from "./lib/shell/StatusBar.svelte";
import { Workspace } from "./lib/shell/workspace.svelte";
import Skeleton from "./lib/view/Skeleton.svelte";
import { cleanUp, mountTest, until } from "./test/helpers";
import { knownGap } from "./test/known";

const stops: (() => void)[] = [];
afterEach(() => cleanUp({ afterUnmount: () => stops.splice(0).forEach((stop) => stop()) }));

const REGION = '[role="alert"], [role="status"], [aria-live="polite"], [aria-live="assertive"]';

/** The innermost element that shows `text`. */
const showing = (text: string) => [...document.querySelectorAll<HTMLElement>("body *")].filter((element) => element.textContent?.includes(text)).at(-1);

/** Whether what `element` says is told when it appears. */
function told(element: Element): boolean {
  if (element.closest(REGION)) return true;
  const field = document.activeElement;
  return (field?.getAttribute("aria-describedby") ?? "").split(/\s+/).some((id) => id !== "" && document.getElementById(id)?.contains(element));
}

test("a_live_region_and_the_description_of_the_field_tell", () => {
  document.body.innerHTML = `<p role="status"><b>Saved</b></p><input aria-describedby="why"><p id="why">Taken</p><p>Silent</p>`;
  document.querySelector("input")!.focus();
  expect(["Saved", "Taken", "Silent"].map((text) => told(showing(text)!))).toEqual([true, true, false]);
  document.body.innerHTML = "";
});

const REFUSED = "This name is taken";
const check = { code: "NameTaken", blocker: true, message: foreign(REFUSED) };

function workspace(): Workspace {
  const ws = new Workspace();
  stops.push(() => ws.stop());
  return ws;
}

const DIALOGS: [string, Component<any>, (ws: Workspace) => object][] = [
  ["new entity", NewEntity, () => ({ context: { type: "any", kind: "Class" } })],
  ["new file", NewFile, () => ({ kind: "Ontology", folder: "" })],
];

test.each(DIALOGS)("what_a_dialog_refuses_is_told_while_typing: %s", async (_, dialog, props) => {
  mockWindows("main");
  mockIPC((cmd) => {
    if (cmd === "preview_new_entity") return { revision: 4, doc: 3, generated: "", generated_shown: "", iri: "", axioms: [], created: null, checks: [check], key: "k" };
    if (cmd === "preview_new_file") return { revision: 4, path: "a.ttl", suggested_iri: null, checks: [check], key: "k" };
    if (cmd === "new_file_formats") return [{ format: "Turtle", name: "Turtle", extension: "ttl" }];
    return null;
  });
  const ws = workspace();
  mountTest(dialog, { target: document.body, props: { ws, onclose: () => {}, ...props(ws) } });
  const name = document.querySelector<HTMLInputElement>('input[aria-label="Name"]')!;
  name.focus();
  name.value = "Machine";
  name.dispatchEvent(new Event("input", { bubbles: true }));
  await until(() => showing(REFUSED) !== undefined, 10);
  await knownGap("told: the refusal", () => expect(told(showing(REFUSED)!), "told: the refusal").toBe(true));
});

test("an_error_and_the_keys_of_a_field_are_told", async () => {
  mountTest(FieldBox, {
    target: document.body,
    props: { editing: true, text: "old", editable: true, label: "Value", onopen: () => ({ doc: null, commit: async () => ({ message: foreign(REFUSED), part: "Text", range: null }) }) },
  });
  await until(() => document.querySelector("[contenteditable]") !== null);
  const field = document.querySelector<HTMLElement>("[contenteditable]")!;
  const hint = document.querySelector(".edhint")!;
  expect(hint.textContent?.trim()).not.toBe("");
  await knownGap("told: the keys", () => expect(told(hint), "told: the keys").toBe(true));
  field.textContent = "new";
  field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  await until(() => showing(REFUSED) !== undefined);
  expect(field.getAttribute("aria-invalid")).toBe("true");
  await knownGap("told: the error", () => expect(told(showing(REFUSED)!), "told: the error").toBe(true));
});

test("a_task_that_begins_is_told", async () => {
  mockWindows("main");
  mockIPC(() => null, { shouldMockEvents: true });
  const ws = workspace();
  mountTest(StatusBar, { target: document.body, props: { ws, format: null } });
  const task: TaskStatusDto = { id: 1, parent: null, title: foreign("Load go.owl"), kind: "Load", priority: "High", cancellable: true, state: "Running", progress: null, step: null, eta_ms: null, docs: [] };
  ws.tasks = [task];
  flushSync();
  expect(showing("Load go.owl")).toBeDefined();
  await knownGap("told: the task", () => expect(told(showing("Load go.owl")!), "told: the task").toBe(true));
});

test("that_a_view_loads_is_told", async () => {
  mountTest(Skeleton, { target: document.body, props: { shape: "entity", delay: 0 } });
  const loading = document.querySelector('[aria-label="Loading"]')!;
  expect(loading).not.toBeNull();
  await knownGap("told: loading", () => expect(told(loading), "told: loading").toBe(true));
});
