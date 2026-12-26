// An import title that fits on its own line stays together beside a long IRI.
import { expect, test } from "vitest";
import { mfgView } from "../fixtures";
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
