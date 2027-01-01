// Undo and Redo of every kind of change of a view: the files hold the same bytes as before, and as after the change.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "vitest";
import { withApp } from "../support/app";
import { annotation, openEntity, openFromProject, treeRow } from "../support/project";
import { byLabel, checked, choose, contextMenu, dialogButton, dialogClosed, idle, Key, mainMenu, shortcut, switchTo, type, until } from "../support/ui";

type Browser = WebdriverIO.Browser;
const FILES = ["mfg.ttl", "mfg-de.ttl"];

/** The selector of the row that shows `label`. */
const named = (label: string) => `[role="group"][aria-label=${JSON.stringify(label)}]`;

/** The row `selector` of the open view in the middle of it, wherever the list has it: it renders what is in sight. */
async function rowInSight(b: Browser, selector: string): Promise<WebdriverIO.Element> {
  // Away from the view: a popup of what the pointer rests on would cover rows.
  await b.action("pointer").move({ origin: "viewport", x: 500, y: 2 }).perform();
  const inSight = (top: number | null) =>
    b.execute(
      (selector: string, top: number | null) => {
        const view = [...document.querySelectorAll<HTMLElement>(".editor .viewport")].find((one) => one.getClientRects().length > 0)!;
        if (top !== null) view.scrollTop = top;
        const row = view.querySelector<HTMLElement>(selector);
        document.querySelector("[data-row-in-sight]")?.removeAttribute("data-row-in-sight");
        row?.setAttribute("data-row-in-sight", "");
        row?.scrollIntoView({ block: "center" });
        return { found: row !== null, height: view.scrollHeight };
      },
      selector,
      top,
    );
  let { found, height } = await inSight(null);
  for (let top = 0; !found && top < height; top += 200) {
    ({ found, height } = await inSight(top));
    if (!found) await b.pause(100);
  }
  if (!found) throw new Error(`no row ${selector}`);
  // The view may still move after a change; what a click would hit is the row.
  const hit = async () => {
    await inSight(null);
    await b.pause(250);
    return b.execute(() => {
      const row = document.querySelector("[data-row-in-sight]");
      const box = row?.getBoundingClientRect();
      return box !== undefined && row!.contains(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2));
    });
  };
  await until(b, hit, `the row ${selector} is not covered`, 10_000);
  return b.$("[data-row-in-sight]").getElement();
}

async function rowMenu(b: Browser, selector: string, action: string) {
  await contextMenu(b, await rowInSight(b, selector));
  await choose(b, action);
}

/** Puts `text` in the open field, all of it, and takes it. */
async function fill(b: Browser, text: string) {
  await until(b, () => b.execute(() => document.activeElement?.getAttribute("contenteditable") === "plaintext-only"), "a field");
  await b.execute((text: string) => {
    document.execCommand("selectAll");
    document.execCommand("insertText", false, text);
  }, text);
  await shortcut(b, [Key.Enter]);
}

/** Presses the button `label` of the open view. */
async function press(b: Browser, label: string) {
  const found = await b.execute((label: string) => {
    const button = [...document.querySelectorAll<HTMLElement>(".editor button")].find((one) => one.getClientRects().length > 0 && (one.getAttribute("aria-label") ?? one.textContent?.trim()) === label);
    button?.click();
    return button !== undefined;
  }, label);
  if (!found) throw new Error(`no button ${label}`);
}

test("undo_and_redo_of_every_change_give_the_same_files", { timeout: 300_000 }, async () => {
  // Rows move only in the order of the document.
  const settings = '[save]\non_focus_loss = false\nafter_idle = false\n[editor]\nrow_order = "document"\n';
  await withApp({ project: "acme-mfg", settings }, async (app) => {
    const b = app.browser;
    const files = () => FILES.map((name) => readFileSync(join(app.project ?? "", "ontologies", name), "utf8"));
    /** Saves until the files hold what `holds` says. */
    const saved = async (holds: (now: string[]) => boolean, what: string) => {
      const deadline = Date.now() + 15_000;
      while (!holds(files())) {
        if (Date.now() > deadline) throw new Error(`${what}\n${files().join("\n")}`);
        await b.pause(300);
        await mainMenu(b, "File", "file.saveAll");
        await b.pause(300);
      }
      await idle(b);
    };
    const same = (wanted: string[]) => (now: string[]) => now.every((text, at) => text === wanted[at]);
    const change = async (name: string, does: () => Promise<void>) => {
      const before = files();
      await does();
      await saved((now) => !same(before)(now), `${name} changes no file`);
      const after = files();
      for (const [action, wanted] of [["edit.undo", before], ["edit.redo", after], ["edit.undo", before]] as const) {
        await mainMenu(b, "Edit", action);
        await saved(same(wanted), `${action} of ${name} leaves other files`);
      }
    };
    await switchTo(b, "main");

    await openEntity(b, "Classes", "Machine", "machine");
    await checked(b);
    await change("deleting an annotation", () => rowMenu(b, annotation("label", "machine"), "row.delete"));
    await change("editing a value", async () => {
      await rowMenu(b, annotation("label", "machine"), "row.edit");
      await fill(b, 'mächine 𝔐 "q" \\ x');
    });
    await change("editing an expression", async () => {
      await rowMenu(b, named("operating temperature some xsd:decimal"), "row.edit");
      await fill(b, "operatingTemperature some xsd:integer");
    });
    await change("annotating an axiom", async () => {
      await rowMenu(b, named("asset"), "row.annotate");
      await fill(b, "rdfs:comment");
      await b.pause(300);
      await fill(b, "why");
    });
    await change("deleting a general class axiom", () => rowMenu(b, named("machine and (has component some spindle) SubClassOf CNC machine"), "row.delete"));
    await change("deleting a key", () => rowMenu(b, named("serial number"), "row.delete"));
    await change("moving an axiom", async () => {
      await rowMenu(b, named("asset"), "axioms.move");
      await until(b, () => b.execute(() => document.querySelector('[role="dialog"]') !== null), "the dialog");
      await b.execute(() => [...document.querySelectorAll<HTMLElement>('[role="dialog"] button')].find((one) => one.textContent?.trim().startsWith("mfg-de"))?.click());
      await (await dialogButton(b, "Move")).click();
      await dialogClosed(b);
    });

    await openEntity(b, "Object Properties", "hasComponent", "has component");
    await checked(b);
    await change("switching a characteristic on", () => press(b, "Transitive"));
    await change("switching a characteristic off", () => press(b, "Asymmetric"));

    await openFromProject(b, "mfg-de.ttl");
    await checked(b);
    await change("editing an annotation of the ontology", async () => {
      await rowMenu(b, annotation("versionInfo", "2.3.0"), "row.edit");
      await fill(b, "2.4.0");
    });
    await change("deleting an import", () => rowMenu(b, named("Import https://w3id.org/acme/mfg"), "row.delete"));
    await change("deleting a prefix", () => rowMenu(b, named("Prefix rdf:"), "row.delete"));
    await change("moving a prefix", () => rowMenu(b, named("Prefix owl:"), "row.moveDown"));

    await change("a new entity", async () => {
      await mainMenu(b, "File", "file.new", "file.newEntity");
      await (await byLabel(b, "Name")).click();
      await type(b, "testThing");
      await (await dialogButton(b, "Create")).click();
      await dialogClosed(b);
    });
    await change("deleting an entity", async () => {
      await contextMenu(b, await treeRow(b, "Classes", "Sensor", "sensor"));
      await choose(b, "tree.delete");
      await (await dialogButton(b, "Delete")).click();
      await dialogClosed(b);
    });
  });
});
