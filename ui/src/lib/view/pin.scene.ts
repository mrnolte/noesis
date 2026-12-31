// The pin of the IRI line stays at its place while the line leaves the list for the bar above it and comes back.

import { afterEach, expect, test } from "vitest";
import { cdp, page } from "vitest/browser";
import { mfgView, machineView } from "../fixtures";
import { coreMock, LOOKS, mockApp, mounted, projectInfo, settled, until } from "../scene";
import { Workspace } from "../shell/workspace.svelte";
import { applyMotion } from "../theme/motion.svelte";
import ViewTab from "./ViewTab.svelte";

/** Draws the page at this scale, as a display of that scale does. */
const scale = (deviceScaleFactor: number) =>
  (cdp() as unknown as { send(method: string, params: object): Promise<void> }).send("Emulation.setDeviceMetricsOverride", { width: 0, height: 0, deviceScaleFactor, mobile: false });

afterEach(async () => {
  applyMotion(true);
  await scale(1);
  await page.viewport(1280, 800);
});

const LONG = `https://example.org/${"a-very-long-path/".repeat(9)}#Machine`;

/** The pin the user sees: that of the bar while it is there, else that of the line in the list. */
function pin() {
  const found = document.querySelector(".float .ftools [aria-pressed]") ?? document.querySelector(".cell .iri .ftools [aria-pressed]");
  if (!found) throw new Error("no pin shows");
  const { left, top } = found.getBoundingClientRect();
  return { left, top };
}
const inBar = () => document.querySelector(".float .ftools [aria-pressed]") !== null;
const frame = () => new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve)));

const WIDTHS = [1100, 420, 300];
for (const kind of ["entity", "ontology"] as const) {
  for (const iri of ["short", "long"] as const) {
    test(`the_pin_stays_in_place_while_an_${kind}_with_a_${iri}_iri_scrolls`, { timeout: 60_000 }, async () => {
      mockApp(LOOKS[0], (cmd, args) => {
        if (cmd === "view_ontology") return iri === "long" ? { ...mfgView(), ontology_iri: LONG } : mfgView();
        if (cmd === "view_entity") return iri === "long" ? { ...machineView(), iri: LONG } : machineView();
        return coreMock(cmd, args);
      });
      const ws = new Workspace();
      ws.project = projectInfo();
      ws.current = 3;
      ws.pinIri = true;
      ws.openTab(kind === "ontology" ? { type: "ontology", doc: 3 } : { type: "entity", iri: machineView().iri });
      // Nothing fades: what shows is where the line is.
      applyMotion(false);
      await mounted(ViewTab, { ws, tab: ws.tab(ws.active)! }, async () => {
        const app = document.getElementById("app")!;
        await until(() => document.querySelector(".cell .iri .ftools [aria-pressed]") !== null, "the IRI line");
        for (const zoom of [1, 1.25]) {
          for (const width of WIDTHS) {
            const place = `${width} px at ${zoom * 100} %`;
            await scale(zoom);
            app.style.cssText = `width: ${width}px; height: 160px`;
            const list = document.querySelector<HTMLElement>('.editor [role="tree"]')!;
            list.scrollTop = 0;
            await settled();
            await frame();
            expect(inBar(), `${place}: at the top the line is in the list`).toBe(false);
            const start = pin();
            const seen = [{ at: 0, bar: false, ...start }];
            const go = async (at: number) => {
              list.scrollTop = at;
              await frame();
              seen.push({ at, bar: inBar(), ...pin() });
            };
            // Slowly over the border and back.
            let at = 0;
            while (!inBar() && at < 80) await go(++at);
            for (const end = at + 3; at < end; ) await go(++at);
            for (const end = at - 8; at > Math.max(0, end); ) await go(--at);
            expect(seen.some((s) => s.bar), `${place}: the line goes into the bar`).toBe(true);
            for (const [i, now] of seen.entries()) {
              expect(Math.abs(now.left - start.left), `${place}: sideways at ${now.at}`).toBeLessThan(0.6);
              if (i === 0) continue;
              // It moves with the text or stands still, never the other way or further.
              const by = now.top - seen[i - 1].top;
              const scrolled = seen[i - 1].at - now.at;
              expect(Math.abs(by - scrolled / 2), `${place}: from ${seen[i - 1].at} to ${now.at} by ${by}`).toBeLessThanOrEqual(Math.abs(scrolled) / 2 + 0.6);
            }
            const tops = seen.filter((s) => s.bar).map((s) => s.top);
            expect(Math.max(...tops) - Math.min(...tops), `${place}: still in the bar`).toBeLessThan(0.1);
            // On one row, whatever its length, and clear of the buttons beside it.
            await go(80);
            const [bar, text] = [".float", ".float .ref"].map((selector) => document.querySelector(selector)!.getBoundingClientRect());
            expect(text.bottom, `${place}: within the bar`).toBeLessThanOrEqual(bar.bottom);
            expect(document.querySelector(".float .ftools")!.getBoundingClientRect().right, place).toBeLessThanOrEqual(document.querySelector(".vtools")!.getBoundingClientRect().left + 0.5);
          }
        }
      });
      ws.stop();
    });
  }
}

/** The room between the IRI in the bar and the toolbar beside it. */
const unused = () => document.querySelector(".vtools")!.getBoundingClientRect().left - document.querySelector(".float .fiw")!.getBoundingClientRect().right;

/** An ontology in a wide view, where the box with its source keeps the pin far from the edge, scrolled until the line
 *  with the IRI is no longer drawn. */
async function scrolledFar(run: (ws: Workspace, app: HTMLElement, list: HTMLElement) => Promise<void>) {
  mockApp(LOOKS[0], (cmd, args) => (cmd === "view_ontology" ? mfgView() : cmd === "view_entity" ? machineView() : coreMock(cmd, args)));
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.current = 3;
  ws.pinIri = true;
  ws.openTab({ type: "ontology", doc: 3 });
  applyMotion(false);
  await mounted(ViewTab, { ws, tab: ws.tab(ws.active)! }, async () => {
    const app = document.getElementById("app")!;
    const inList = () => document.querySelector(".cell .iri .ftools [aria-pressed]") !== null;
    await until(inList, "the IRI line");
    app.style.cssText = "width: 1100px; height: 160px";
    await settled();
    await frame();
    const list = document.querySelector<HTMLElement>('.editor [role="tree"]')!;
    list.scrollTop = list.scrollHeight;
    await until(() => !inList() && inBar(), "the line only in the bar");
    await frame();
    expect(unused(), "as far from the edge as in the list").toBeGreaterThan(100);
    await run(ws, app, list);
  });
  ws.stop();
}

test("the_iri_in_the_bar_has_room_after_the_view_became_narrow_while_its_line_was_out_of_sight", async () => {
  await scrolledFar(async (_ws, app, list) => {
    app.style.width = "420px";
    await settled();
    await frame();
    expect(inBar()).toBe(true);
    expect(unused()).toBeLessThan(20);
    // Drawn again, the line says where its pin is.
    list.scrollTop = 0;
    await until(() => !inBar(), "the line in the list");
    const at = pin();
    list.scrollTop = 80;
    await until(inBar, "the bar");
    await frame();
    expect(Math.abs(pin().left - at.left)).toBeLessThan(0.6);
  });
});

test("the_iri_in_the_bar_does_not_take_the_place_of_the_pin_of_the_target_before", async () => {
  await scrolledFar(async (ws, _app, list) => {
    const tab = ws.tab(ws.active)!;
    tab.target = { type: "entity", iri: machineView().iri };
    tab.key = "another";
    const shows = () => document.querySelector(".editor .iri")?.textContent?.includes(machineView().iri) ?? false;
    // Out of sight at once, as a jump to a row further down does.
    await until(() => {
      if (shows()) list.scrollTop = list.scrollHeight;
      return shows() && inBar();
    }, "the IRI of the class in the bar");
    await settled();
    await frame();
    expect(unused()).toBeLessThan(20);
  });
});
