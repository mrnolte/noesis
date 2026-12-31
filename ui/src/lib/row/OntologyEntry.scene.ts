// The table of the imports: titles beside long IRIs, and how old the copies of web imports are.
import { expect, test } from "vitest";
import { mfgView, row, shownAt } from "../fixtures";
import { coreMock, LOOKS, mockApp, mounted, projectInfo, settled } from "../scene";
import { Workspace } from "../shell/workspace.svelte";
import ViewTab from "../view/ViewTab.svelte";

test("the_title_of_an_import_stays_in_one_piece", async () => {
  mockApp(LOOKS[0], (cmd, args) => cmd === "view_ontology" ? mfgView() : coreMock(cmd, args));
  const ws = new Workspace();
  ws.project = projectInfo();
  ws.current = 3;
  ws.openTab({ type: "ontology", doc: 3 });
  const tab = ws.tab(ws.active)!;
  await mounted(ViewTab, { ws, tab }, async () => {
    await expect.poll(() => document.querySelector(".cellf .ttl")?.textContent).toBe("BFO 2020");
    await settled();
    const title = document.querySelector<HTMLElement>(".cellf .ttl")!;
    const cell = title.closest<HTMLElement>(".cellf")!;
    const range = document.createRange();
    range.selectNodeContents(title);
    // Vary the space left by the IRI independently of the installed font.
    for (let width = 140; width <= 300; width += 4) {
      cell.style.width = width + "px";
      const lines = new Set([...range.getClientRects()].map((rect) => rect.top));
      expect(lines.size, "column width " + width).toBe(1);
    }
  });
  ws.stop();
});

for (const look of LOOKS.filter(({ theme }) => theme === "dark"))
  test(`the_age_of_a_web_import_stays_in_its_column: ${look.name}`, async () => {
    const view = mfgView();
    const web = (name: string, stale: boolean) => ({
      ...view.imports[0],
      row: row(stale ? 2 : 1, [{ type: "Iri", iri: `https://example.org/${name}`, text: `<https://example.org/${name}>` }]),
      iri: `https://example.org/${name}`,
      source: { type: "Web" as const, file: shownAt(`/cache/${name}`), iri: `https://example.org/${name}`, address: `https://example.org/${name}` },
      info: { title: name, path: null, cached: { checked_ms: Date.now() - 3 * 24 * 3600 * 1000, stale }, reason: null, referenced: 2 },
    });
    mockApp(look, (cmd, args) => (cmd === "view_ontology" ? { ...view, imports: [web("asked", false), web("not-reached", true)], indirect_imports: [] } : coreMock(cmd, args)));
    const ws = new Workspace();
    ws.project = projectInfo();
    ws.current = 3;
    ws.openTab({ type: "ontology", doc: 3 });
    const tab = ws.tab(ws.active)!;
    await mounted(ViewTab, { ws, tab }, async () => {
      const app = document.getElementById("app") as HTMLElement;
      for (const width of [560, 860]) {
        app.style.cssText = `width: ${width}px; height: 620px`;
        await expect.poll(() => document.querySelectorAll(".from .cached").length).toBe(2);
        await settled();
        for (const cell of document.querySelectorAll<HTMLElement>(".td.from")) {
          const inside = cell.getBoundingClientRect();
          for (const part of cell.children) {
            const at = part.getBoundingClientRect();
            expect(at.right, `${width}: right`).toBeLessThanOrEqual(inside.right + 0.5);
            expect(at.bottom, `${width}: bottom`).toBeLessThanOrEqual(inside.bottom + 0.5);
          }
        }
      }
    });
    ws.stop();
  });
