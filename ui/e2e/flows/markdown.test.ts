// A Markdown file switched between its views, edited, saved, moved to another window and opened again after a restart:
// its text and the view stay.

import { cpSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "vitest";
import { type App, appProcesses, startApp } from "../support/app";
import { leaveFocusMode, openFromProject } from "../support/project";
import { byLabel, choose, clickLast, fileHolds, Key, shortcut, switchTo, switchToShowing, textOf, type, until, windowsOf } from "../support/ui";

/** Whether the page shows `text` rendered and, with `source`, its text beside it. */
const shows = (b: WebdriverIO.Browser, text: string, source: boolean) =>
  b.execute(
    (text: string, source: boolean) => {
      const editor = document.querySelector<HTMLElement>(".cm-editor");
      return (document.querySelector(".page .doc")?.textContent?.includes(text) ?? false) && (editor?.checkVisibility() ?? false) === source;
    },
    text,
    source,
  );

const view = async (b: WebdriverIO.Browser, label: string) => (await byLabel(b, label)).click();

async function append(b: WebdriverIO.Browser, text: string) {
  const editor = b.$(".cm-content");
  await editor.waitForDisplayed({ timeout: 10_000 });
  await editor.click();
  await shortcut(b, [Key.Ctrl, Key.End]);
  await type(b, text);
  await until(b, async () => (await textOf(await editor.getElement())).includes(text), `typed ${text}`);
}

test("a_markdown_file_keeps_its_text_and_view_when_saved_moved_and_restarted", { timeout: 180_000 }, async () => {
  const kept = mkdtempSync(join(tmpdir(), "noesis-ui-kept-"));
  const dir = join(kept, "run");
  const left = join(kept, "left");
  let app: App | undefined;
  try {
    app = await startApp({ project: "acme-mfg", dir, settings: "[save]\non_focus_loss = false\n" });
    let b = app.browser;
    const file = join(app.project ?? "", "docs", "glossary.md");
    await switchTo(b, "main");
    await openFromProject(b, "glossary.md");
    await leaveFocusMode(b);

    // Unsaved text shows rendered, and the switch there and back keeps its undo steps.
    const before = readFileSync(file, "utf8");
    await append(b, " First draft.");
    await view(b, "Rendered");
    await until(b, () => shows(b, "First draft.", false), "the draft rendered");
    await view(b, "Source Text");
    await shortcut(b, [Key.Ctrl, "z"]);
    await until(b, async () => !(await textOf(await b.$(".cm-content").getElement())).includes("First draft."), "the draft undone");
    expect(readFileSync(file, "utf8")).toBe(before);

    // Saved from the rendered view.
    await append(b, " Saved text.");
    await view(b, "Rendered");
    await until(b, () => shows(b, "Saved text.", false), "the text rendered");
    await shortcut(b, [Key.Ctrl, "s"]);
    await fileHolds(b, file, (text) => text.includes(" Saved text."), "the saved text");

    // Moved with unsaved text.
    await view(b, "Source Text and Rendered");
    await append(b, " Moved along.");
    await (await byLabel(b, "Tab Actions")).click();
    await choose(b, "tab.moveToNewWindow");
    await switchToShowing(b, "editor", ".page .doc");
    await until(b, () => shows(b, "Moved along.", true), "the text and its view in the other window");
    expect(readFileSync(file, "utf8")).not.toContain("Moved along.");
    await b.$(".cm-content").click();
    await shortcut(b, [Key.Ctrl, "s"]);
    await fileHolds(b, file, (text) => text.includes(" Moved along."), "the moved text");

    // The window tells the app once a second what it shows.
    await b.pause(2_500);
    await switchTo(b, "main");
    const ended = app;
    await clickLast(b, await (await byLabel(b, "Close Window")).getElement());
    await expect.poll(() => appProcesses(ended), { timeout: 20_000, interval: 500 }).toEqual([]);
    cpSync(dir, left, { recursive: true });
    await app.close();
    app = undefined;

    app = await startApp({ project: "acme-mfg", dir, again: left });
    b = app.browser;
    await switchTo(b, "main");
    await until(b, async () => (await windowsOf(b, "editor")).length === 1, "the window of the tab", 15_000);
    await switchToShowing(b, "editor", ".page .doc");
    await until(b, () => shows(b, "Moved along.", true), "the text and its view after the restart");
  } finally {
    await app?.close();
    rmSync(kept, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
});
