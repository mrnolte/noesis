// A Markdown file as its source, rendered and both, with the switch in the tab bar, a table, an image and one that is
// missing.

import { expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import { MARKDOWN, markdownMock } from "../../test/markdown";
import { LOOKS, mockApp, mounted, projectInfo, settled, shoot, until } from "../scene";
import EditorArea from "../shell/EditorArea.svelte";
import { Workspace, type FileView } from "../shell/workspace.svelte";

async function shown(look: (typeof LOOKS)[number], view: FileView, scene: () => Promise<void>) {
  mockApp(look, markdownMock);
  const ws = new Workspace();
  ws.project = projectInfo();
  await ws.openFile(MARKDOWN);
  ws.setFileView(ws.tab(ws.active)!, view);
  await mounted(EditorArea, { ws }, async () => {
    const app = document.getElementById("app")!;
    app.setAttribute("role", "figure");
    app.style.cssText = "display: flex; width: 1040px; height: 620px; background: var(--bg-env)";
    await until(() => document.querySelector(".cm-content") !== null, "the text");
    if (view !== "source") await until(() => document.querySelector(".page .doc") !== null, "the rendered view");
    if (view !== "source") await images();
    await scene();
  });
  ws.stop();
}

/** The images in sight show, or say why not. */
async function images() {
  await until(() => document.querySelector(".page .why") !== null, "the missing image");
  const img = document.querySelector<HTMLImageElement>(".page img")!;
  await img.decode();
  expect(img.naturalWidth).toBe(320);
}

for (const look of LOOKS) {
  for (const view of ["source", "both", "rendered"] as const) {
    test(`scene_markdown_${view}_${look.name}`, async () => {
      await shown(look, view, async () => {
        await settled();
        await shoot(page.getByRole("figure"), `markdown-${view}-${look.name}`);
      });
    });
  }
}

test("a_wide_table_is_scrolled_on_its_own_with_the_keyboard", async () => {
  await shown(LOOKS[0], "rendered", async () => {
    const wide = () => document.querySelector<HTMLElement>(".page .wide")!;
    await settled();
    expect(wide().tabIndex).toBe(-1);
    document.getElementById("app")!.style.width = "170px";
    await until(() => wide().tabIndex === 0, "the table is a stop of its own");
    expect(document.querySelector(".page")!.scrollWidth, "the page itself does not scroll sideways").toBeLessThanOrEqual(document.querySelector(".page")!.clientWidth);
    await userEvent.wheel(wide(), { delta: { y: 60 } });
    await until(() => document.querySelector(".page")!.scrollTop > 0, "the wheel over the table scrolls the page");
  });
});
