// Development screenshot sequence, dynamically loaded by App for --screenshot.

import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { commands, type Theme } from "../api/bindings";
import { changeUiSetting } from "../settings.svelte";
import type { ToolLayout } from "../tools/layout.svelte";
import { click, dragTo, escape, openRow, shoot, sleep, until } from "./screenshot";
import type { Workspace } from "./workspace.svelte";

/** What the sequence drives in the project window. */
interface SequenceContext {
  ws: Workspace;
  layout: ToolLayout;
  /** The current theme (the window follows changes). */
  theme: () => Theme;
}

/** Plays the sequence in the project window, then the app ends. */
export async function projectSequence({ ws, layout, theme }: SequenceContext) {
  if (!(await until(() => ws.project !== null && ws.tabs.length > 0, 60000))) return void commands.exit();
  await openRow("entities", "Classes");
  await openRow("entities", "owl:Thing");
  await openRow("project", "ontologies");
  await shoot("project");
  // The metrics of mfg with its expressivity and profiles, then the Language window they open.
  const mfg = ws.infos().find((d) => d.path.path.replace(/\\/g, "/").endsWith("/mfg.ttl")) ?? ws.infos()[0];
  if (mfg) {
    // Closed first: kept open from an earlier run, the window would cover the metrics.
    layout.hide("language");
    ws.openTab({ type: "ontology", doc: mfg.id });
    await sleep(1500);
    // The view renders what is in sight: scrolled down step by step until the metrics show.
    for (let i = 0; i < 80 && document.querySelector(".lang") === null; i++) {
      for (const element of document.querySelectorAll<HTMLElement>("[data-group] *")) {
        if (element.scrollHeight > element.clientHeight + 20 && getComputedStyle(element).overflowY !== "visible") element.scrollTop += 400;
      }
      await sleep(100);
    }
    await until(() => document.querySelector(".lang .dl") !== null, 30000);
    document.querySelector(".lang")?.scrollIntoView({ block: "center" });
    await shoot("metrics");
    click(".lang .dl");
    await until(() => document.querySelectorAll('[data-tool="language"] .grp').length > 0, 30000);
    await shoot("language");
    // Clicked again with the window open: it stays as it is, its head in place.
    click(".lang .dl");
    await sleep(300);
    await shoot("language-again");
    // The ontologies the window can show, each told apart by name.
    click('[data-tool="language"] .fchip .fmain');
    await sleep(300);
    await shoot("language-ontologies");
    escape();
    document.querySelectorAll<HTMLElement>('[data-tool="language"] [role="tab"]')[2]?.click();
    await sleep(500);
    await shoot("language-profile");
    click(".lang .tag");
    await until(() => document.querySelector('[role="dialog"] .in') !== null, 5000);
    await shoot("target-popup");
    escape();
    layout.hide("language");
    // A violation opened from the Language window: its row shows the problem where it leads.
    layout.show("language");
    await sleep(300);
    const items = [...document.querySelectorAll<HTMLElement>('[data-tool="language"] .it')];
    const item = items.find((e) => e.querySelector(".where") !== null) ?? items[0];
    item?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    await sleep(1500);
    layout.hide("language");
    await sleep(300);
    await shoot("opened-from-language");
    // The Problems window with what the checks found, the language targets' warnings among them.
    ws.showProblems();
    await sleep(1500);
    await shoot("problems");
    layout.hide("problems");
  } else await shoot("metrics");
  click('[aria-label="Main Menu"]');
  await shoot("main-menu");
  escape();
  click('[aria-label="Entities Options"]');
  await shoot("tool-menu");
  escape();
  const rename = ws.dialog.replace({ type: "renameProject" });
  await shoot("rename-project");
  ws.dialog.close(rename);
  dragTo('[aria-label="Project (Alt+2)"]', window.innerWidth - 120, 160);
  await shoot("drag-tool");
  escape();
  // The tab bar: more tabs than fit, the list of the hidden ones, the gap while a tab is dragged
  // over the bar and the tab menu at the edge of the window.
  const classes = ["Asset", "CNCMachine", "CertifiedProcess", "Component", "Condition", "Controller", "HazardousMaterial", "Location", "Machine", "Material"];
  for (const name of classes) ws.openTab({ type: "entity", iri: `https://w3id.org/acme/mfg#${name}` }, name, "Class");
  ws.active = ws.editors.group(ws.editors.focused)?.tabs[2] ?? null;
  await sleep(800);
  await shoot("tab-overflow");
  click('[title="Hidden Tabs"]');
  await shoot("tab-hidden-list");
  document.querySelector(".back")?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  const strip = document.querySelector(".tstrip")?.getBoundingClientRect();
  const second = ws.editors.group(ws.editors.focused)?.tabs[1];
  if (strip && second) dragTo(`[data-tab="${CSS.escape(second)}"]`, strip.left + 330, strip.bottom - 12);
  await shoot("tab-drag-gap");
  escape();
  await sleep(400);
  const active = ws.active;
  const cell = active ? document.querySelector(`[data-tab="${CSS.escape(active)}"]`) : null;
  cell?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: window.innerWidth - 30, clientY: (strip?.bottom ?? 60) - 10 }));
  await shoot("tab-menu");
  document.querySelector(".back")?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  ws.closeTabs(classes.map((name) => `iri:https://w3id.org/acme/mfg#${name}`));
  // A second tab, dragged to the right edge of the editor, then split there.
  const other = ws.infos().find((d) => ws.tab(`doc:${d.id}`) === undefined);
  if (other) {
    ws.openTab({ type: "ontology", doc: other.id });
    await sleep(800);
    const island = document.querySelector("[data-group]")?.getBoundingClientRect();
    if (island) dragTo(`[data-tab="doc:${other.id}"]`, island.right - 60, island.top + island.height / 2);
    await shoot("drag-tab");
    escape();
    ws.dropTabHere(`doc:${other.id}`, { type: "split", group: ws.editors.focused, side: "right" });
    await shoot("split-editor");
    // The tab in an editor window of its own.
    const moved = ws.tab(`doc:${other.id}`);
    if (moved) {
      await ws.transfer(moved, (sent) => commands.openEditorWindow([sent], null));
      await sleep(2000);
      await shoot("editor-window");
    }
  }
  layout.setMode("project", "window");
  await sleep(2000);
  await shoot("tool-window");
  layout.moveTo("project", "lb");
  // The source text with its colors, then no tab at all: the hints.
  await getCurrentWebviewWindow().setFocus();
  ws.toggleMode();
  await shoot("source-text");
  ws.toggleMode();
  const open = ws.tabs.map((t) => t.id);
  ws.closeTabs(open);
  await shoot("empty-editor");
  while (ws.reopenClosed() !== null);
  const before = theme();
  await changeUiSetting({ theme: before === "Light" ? "Dark" : "Light" });
  await shoot("project-other-theme");
  await changeUiSetting({ theme: before });
  await commands.exit();
}
