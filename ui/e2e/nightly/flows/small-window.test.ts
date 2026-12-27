// The project window at its smallest size: every control that shows is whole and can be hit, in both languages, as the
// German words are longer.

import { expect, test } from "vitest";
import { withApp } from "../../support/app";
import { showTool } from "../../support/project";
import { byLabel, byText, checked, dialogClosed, idle, Key, mainMenu, shortcut, switchTo, type, until } from "../../support/ui";
import { unusable } from "../../support/usable";
import { say } from "../../support/words";

/** The smallest inner size the app gives a project window. */
const SMALLEST = { width: 640, height: 400 };

/** Types `text` into the filter of the tool window `title`. */
async function filter(b: WebdriverIO.Browser, title: string, text: string) {
  await showTool(b, title);
  await b.$(`section[aria-label="${title}"] .pane-h .t`).click();
  await shortcut(b, [Key.Ctrl, "f"]);
  await byLabel(b, say("tool-filter", { name: title }));
  await type(b, text);
  await idle(b);
}

for (const language of ["en", "de"] as const) {
  test(`every_control_of_the_smallest_window_can_be_seen_and_hit_${language}`, async () => {
    await withApp({ project: "acme-mfg", language, size: SMALLEST }, async ({ browser: b }) => {
      await switchTo(b, "main");
      expect(await b.execute(() => ({ width: window.innerWidth, height: window.innerHeight }))).toEqual(SMALLEST);
      /** What is wrong, by what the window shows. */
      const wrong: Record<string, string[]> = {};
      const look = async (what: string) => {
        await idle(b);
        await checked(b);
        // Away from everything that shows more under the pointer.
        await b.action("pointer").move({ origin: "viewport", x: SMALLEST.width / 2, y: 4 }).perform();
        const found = await unusable(b);
        if (found.length > 0) wrong[what] = found;
      };

      await look("the view of an ontology");
      await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
      await b.$(".cm-content").waitForDisplayed({ timeout: 10_000 });
      await look("the source text");
      // The tree of the project has the height to itself.
      const project = say("tool-project");
      await b.$(`section[aria-label="${say("tool-entities")}"] button[aria-label="${say("tool-hide", { name: say("tool-entities") })}"]`).click();
      await filter(b, project, "README.md");
      await (await byText(b, `[role="tree"][aria-label="${project}"] [role="treeitem"]`, "README.md")).doubleClick();
      await until(b, async () => (await b.$$('[role="tab"]').length) === 2, "two tabs");
      await b.$(`section[aria-label="${project}"] button[aria-label="${say("tool-close-filter")}"]`).click();
      await look("a text file");

      await mainMenu(b, say("menu-file"), "file.new", "file.newEntity");
      await b.$('[role="dialog"]').waitForDisplayed({ timeout: 10_000 });
      await look("the dialog for a new entity");
      await shortcut(b, [Key.Escape]);
      await dialogClosed(b);

      await shortcut(b, [Key.Ctrl, Key.Alt, "s"]);
      await b.$('[role="dialog"] [data-page]').waitForDisplayed({ timeout: 10_000 });
      const pages = await b.$$('[role="dialog"] [data-page]').map((page) => page.getAttribute("data-page"));
      expect(pages.length).toBeGreaterThan(5);
      for (const page of pages) {
        await b.$(`[role="dialog"] [data-page="${page}"]`).click();
        await look(`the settings: ${page}`);
      }
      expect(wrong).toEqual({});
    });
  });
}

// Two tool windows above each other share the little height that is left beside the editor: with the line of the filter
// there is none for the tree of the lower one. A known fault: once the tree has room, this expects an empty list.
test("the_filter_of_a_tool_window_takes_the_room_of_what_it_finds", async () => {
  await withApp({ project: "acme-mfg", size: SMALLEST }, async ({ browser: b }) => {
    await switchTo(b, "main");
    await filter(b, "Project", "README.md");
    await b.$('[role="tree"][aria-label="Project"]').waitForExist({ timeout: 10_000 });
    expect(await unusable(b)).toEqual([expect.stringMatching(/^div “Project” has content but is only \d+ px high$/)]);
  });
});
