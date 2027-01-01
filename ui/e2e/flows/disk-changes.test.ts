// Changes on disk and project switches while the app runs: a question about a file changed on disk goes when the file
// is as it was and asks again for a newer version only; merging keeps what the other program wrote and asks before it
// loses own text; a quick fix whose preview no longer holds when it is applied
// changes nothing; undo after a project switch takes back the step of the open project only; the file of a project of
// one file is back in the project when it is made again; a tool window start of the project before that fails late
// leaves the tool window of the next project as it is. Each test starts its own app, as they need their own settings
// or a second project; saving on focus loss is off in all of them, so that only the saves a test makes write files.

import { existsSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { withApp } from "../support/app";
import { annotation, annotationRow, openEntity, openFromProject, showTool, toolButton, treeRow } from "../support/project";
import { actionItem, byLabel, byText, choose, chooseBelow, chooseIn, contextMenu, dialogButton, fileHolds, Key, mainMenu, shortcut, switchTo, textOf, type, until, windowsOf } from "../support/ui";

type Browser = WebdriverIO.Browser;

const SETTINGS = "[save]\non_focus_loss = false\n";
const CHANGED = '[role="dialog"][aria-label$="Changed on Disk"]';

/** Replaces `file` by `text` as another program that writes atomically does: the watcher never sees half a file. */
function writeOver(file: string, text: string) {
  writeFileSync(`${file}.writing`, text);
  renameSync(`${file}.writing`, file);
}

/** Answers „This Window“ and waits until the Project tool window of the next project has taken the place of this one's:
 *  the panes of the project before stay until the core closed it. */
async function intoThisWindow(b: Browser) {
  await b.execute(() => document.querySelector('section[aria-label="Project"]')?.setAttribute("data-before", ""));
  await (await byText(b, '[role="dialog"] button', "This Window")).click();
  await switchTo(b, "main");
  const next = 'section[aria-label="Project"]:not([data-before]) [role="tree"]';
  await until(b, () => b.execute((sel) => document.querySelector(sel) !== null, next), "the tool windows of the next project");
}

test("a_question_about_a_file_changed_on_disk_goes_with_the_change_and_asks_again_only_for_a_newer_version", async () => {
  await withApp({ project: "acme-mfg", settings: SETTINGS }, async (app) => {
    const b = app.browser;
    const file = join(app.project as string, "ontologies", "mfg-de.ttl");
    const base = readFileSync(file, "utf8");
    await switchTo(b, "main");
    await openFromProject(b, "mfg-de.ttl");
    // Unsaved input in the document.
    const value = await b.$(`${annotation("versionInfo", "2.3.0")} [aria-label="Edit Annotation Value"]`);
    await value.click();
    await shortcut(b, [Key.Ctrl, "a"]);
    await type(b, "2.3.1");
    await shortcut(b, [Key.Enter]);
    await annotationRow(b, "versionInfo", "2.3.1");

    const shown = () => b.$(CHANGED).isExisting();
    const keepMine = async () => {
      await (await byText(b, `${CHANGED} button`, "Keep Mine (Overwrite File on Save)")).click();
      await until(b, async () => !(await shown()), "kept mine");
    };
    // Changed on disk: asked. Back as it was: nothing to ask any more.
    writeOver(file, `${base}\n# changed by another program\n`);
    await until(b, shown, "asked about the change on disk");
    writeOver(file, base);
    await until(b, async () => !(await shown()), "the question went with the change");

    // Changed again: asked. Keeping mine takes the version seen: not asked about it again, only about a newer one.
    writeOver(file, `${base}\n# changed once more\n`);
    await until(b, shown, "asked about the second change");
    await keepMine();
    await b.pause(3_000);
    expect(await shown(), "asked again about the version kept").toBe(false);
    writeOver(file, `${base}\n# and a third time\n`);
    await until(b, shown, "asked about the newer version");
    await keepMine();

    // Saving writes mine over theirs, and that write is no change of another program.
    await shortcut(b, [Key.Ctrl, "s"]);
    await fileHolds(b, file, (text) => text.includes('"2.3.1"') && !text.includes("and a third time"), "mine saved over theirs");
    await b.pause(3_000);
    expect(await shown(), "asked about the own save").toBe(false);
  });
});

test("merging_keeps_the_comments_of_the_file_and_asks_before_it_loses_an_own_one", async () => {
  await withApp({ project: "acme-mfg", settings: SETTINGS }, async (app) => {
    const b = app.browser;
    const file = join(app.project as string, "ontologies", "mfg-de.ttl");
    const base = readFileSync(file, "utf8");
    await switchTo(b, "main");
    await openFromProject(b, "mfg-de.ttl");
    await annotationRow(b, "versionInfo", "2.3.0");
    const source = b.$(".cm-content");
    const openSource = async () => {
      await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
      await source.waitForDisplayed({ timeout: 10_000 });
      await source.click();
      await shortcut(b, [Key.Ctrl, Key.End]);
    };
    const merge = async () => (await byText(b, `${CHANGED} button`, "Merge")).click();
    const shown = () => b.$(CHANGED).isExisting();
    // An axiom and a comment, typed into the source text.
    await openSource();
    await shortcut(b, [Key.Enter]);
    await type(b, "<https://w3id.org/acme/mfg-de> rdfs:comment \"mine\"@en .");
    await shortcut(b, [Key.Enter]);
    await type(b, "# my note");
    await until(b, async () => (await textOf(await source.getElement())).includes("# my note"), "comment typed");

    const theirs = base.replace('"2.3.0"', '"2.3.5"') + "\n# checked by another program\n";
    expect(theirs).not.toBe(`${base}\n# checked by another program\n`);
    writeOver(file, theirs);
    await until(b, shown, "asked about the change on disk");
    await merge();
    const losing = '[role="dialog"][aria-label="Merge mfg-de.ttl and Lose Text?"]';
    await until(b, () => b.$(losing).isExisting(), "asked before the own comment goes");
    expect(await textOf(await b.$(losing).getElement())).toContain("# my note");
    await (await dialogButton(b, "Cancel")).click();
    await until(b, async () => !(await b.$(losing).isExisting()), "nothing merged");
    expect(await textOf(await source.getElement())).toContain("# my note");

    // Saving asks again; agreed to, both changes and the comment of the other program are there.
    await shortcut(b, [Key.Ctrl, "s"]);
    await until(b, shown, "asked again");
    await merge();
    await (await dialogButton(b, "Merge Anyway")).click();
    // The editor shows only the lines in sight: the comments are at the end.
    const endHolds = (text: string, what: string) =>
      until(b, async () => {
        await source.click();
        await shortcut(b, [Key.Ctrl, Key.End]);
        return (await textOf(await source.getElement())).includes(text);
      }, what);
    await until(b, async () => !(await b.$('[role="dialog"]').isExisting()), "no question left");
    await endHolds("# checked by another program", "merged");
    // One step takes the merge back, own comment and all: the file is another program's again, which is asked about and
    // not written over. Redone, saving asks nothing.
    await shortcut(b, [Key.Ctrl, "z"]);
    await until(b, shown, "asked again, as the merge is undone");
    await shortcut(b, [Key.Escape]);
    await until(b, async () => !(await shown()), "put off");
    await endHolds("# my note", "merge undone");
    await shortcut(b, [Key.Ctrl, "s"]);
    await until(b, shown, "asked by the save");
    expect(readFileSync(file, "utf8")).toBe(theirs);
    await shortcut(b, [Key.Escape]);
    await until(b, async () => !(await shown()), "put off");
    await source.click();
    await shortcut(b, [Key.Ctrl, "y"]);
    await endHolds("# checked by another program", "merge redone");
    await shortcut(b, [Key.Ctrl, "s"]);
    await fileHolds(b, file, (text) => text.includes('"mine"@en'), "saved");
    const saved = readFileSync(file, "utf8");
    // Every line of the other program, in its order, with the own one between them.
    const kept = saved.split("\n").filter((line) => !line.includes('"mine"@en'));
    expect(kept.join("\n")).toBe(theirs);
    expect(await b.$('[role="dialog"]').isExisting(), "asked while saving").toBe(false);
  });
});

test("a_merge_names_the_label_both_replaced", async () => {
  await withApp({ project: "acme-mfg", settings: SETTINGS }, async (app) => {
    const b = app.browser;
    const file = join(app.project as string, "ontologies", "mfg.ttl");
    const base = readFileSync(file, "utf8");
    await switchTo(b, "main");
    await openEntity(b, "Classes", "Machine", "machine");
    await (await b.$(`${annotation("altLabel", "equipment")} [aria-label="Edit Annotation Value"]`)).click();
    await shortcut(b, [Key.Ctrl, "a"]);
    await type(b, "own gear");
    await shortcut(b, [Key.Enter]);
    await annotationRow(b, "altLabel", "own gear");
    const theirs = base.replace('"equipment"@en', '"their gear"@en');
    expect(theirs).not.toBe(base);
    writeOver(file, theirs);
    const shown = () => b.$(CHANGED).isExisting();
    await until(b, shown, "asked about the change on disk");
    await (await byText(b, `${CHANGED} button`, "Merge")).click();

    const merged = '[role="dialog"][aria-label="mfg.ttl Merged"]';
    await until(b, () => b.$(merged).isExisting(), "said what both replaced");
    expect(await textOf(await b.$(merged).getElement())).toMatch(/(?:^|\s)skos:altLabel\s+"own gear"@en \(yours\), "their gear"@en \(file\)/);
    await (await dialogButton(b, "OK")).click();
    await annotationRow(b, "altLabel", "own gear");
    await annotationRow(b, "altLabel", "their gear");
  });
});

test("a_field_keeps_its_text_when_its_row_and_a_name_change_on_disk", async () => {
  await withApp({ project: "acme-mfg", settings: SETTINGS }, async (app) => {
    const b = app.browser;
    const file = join(app.project as string, "ontologies", "mfg.ttl");
    const base = readFileSync(file, "utf8");
    await switchTo(b, "main");
    await openEntity(b, "Classes", "Machine", "machine");
    await (await b.$(`${annotation("altLabel", "equipment")} [aria-label="Edit Annotation Value"]`)).click();
    await shortcut(b, [Key.Ctrl, "a"]);
    await type(b, "typed here");
    const field = b.$('[aria-label="Annotation Value"][contenteditable]');
    const holds = async () => (await field.isExisting()) && (await textOf(await field.getElement())) === "typed here";
    expect(await holds()).toBe(true);

    // The row goes, and names change with it: the core makes the list of names anew.
    writeOver(file, base.replace('"equipment"@en', '"gear"@en').replace('"machine"@en', '"machinery"@en'));
    await until(b, async () => (await textOf(await b.$(".edhint").getElement())).includes("Changed on Disk"), "the field says so");
    await b.pause(3_000);
    expect(await holds(), "the text being typed").toBe(true);

    // Escape takes the file, and the keys go on in the view.
    await shortcut(b, [Key.Escape]);
    await annotationRow(b, "altLabel", "gear");
    await annotationRow(b, "label", "machinery");
    await until(b, () => b.execute(() => document.activeElement?.hasAttribute("data-focus") ?? false), "a row has the focus");
  });
});

test("a_text_refused_after_its_field_was_left_is_told_and_one_scrolled_away_stays", async () => {
  await withApp({ project: "acme-mfg", settings: SETTINGS }, async (app) => {
    const b = app.browser;
    const file = join(app.project as string, "ontologies", "mfg-de.ttl");
    const base = readFileSync(file, "utf8");
    await switchTo(b, "main");
    await openFromProject(b, "mfg-de.ttl");
    const version = `${annotation("versionInfo")} [aria-label="Edit Annotation Value"]`;
    const title = annotation("title");
    await b.$(title).waitForDisplayed({ timeout: 10_000, timeoutMsg: "the row before it does not show" });
    await (await b.$(version)).click();
    await shortcut(b, [Key.Ctrl, "a"]);
    await type(b, "typed far away");
    const field = b.$('[aria-label="Annotation Value"][contenteditable]');
    const holds = async () => (await field.isExisting()) && (await textOf(await field.getElement())) === "typed far away";
    const scroll = (top: number) =>
      b.execute((top) => {
        const list = document.querySelector("[contenteditable]")!.closest(".viewport")!;
        list.scrollTop = top < 0 ? list.scrollHeight : top;
        return list.scrollTop;
      }, top);
    // Down to the end of the view, and typed on there: the field is where it was, with the focus.
    expect(await scroll(-1)).toBeGreaterThan(300);
    await b.pause(500);
    expect(await b.$(title).isExisting(), "the row before it is not in the page").toBe(false);
    expect(await holds(), "scrolled away").toBe(true);
    expect(await b.execute(() => document.activeElement?.hasAttribute("contenteditable"))).toBe(true);
    await scroll(0);
    expect(await holds(), "scrolled back").toBe(true);

    // The row goes on disk; a click into another field leaves the first, whose text the core refuses.
    const theirs = base.replace(/owl:versionInfo "[^"]*"/, 'owl:versionInfo "9.9.9"');
    expect(theirs).not.toBe(base);
    writeOver(file, theirs);
    await until(b, async () => (await textOf(await b.$(".edhint").getElement())).includes("Changed on Disk"), "the field says so");
    await (await b.$('[aria-label="Edit Version IRI"]')).click();
    await annotationRow(b, "versionInfo", "9.9.9");
    await until(b, () => b.execute(() => document.body.innerText.includes("typed far away")), "the refused text is told");
    expect(await b.execute(() => document.querySelector(".edhint")?.textContent?.includes("Changed on Disk") ?? false), "the next field inherits the hint").toBe(false);
  });
});

test("a_prefix_being_edited_keeps_its_text_when_it_goes_on_disk", async () => {
  await withApp({ project: "acme-mfg", settings: SETTINGS }, async (app) => {
    const b = app.browser;
    const file = join(app.project as string, "ontologies", "mfg-de.ttl");
    const base = readFileSync(file, "utf8");
    await switchTo(b, "main");
    await openFromProject(b, "mfg-de.ttl");
    await annotationRow(b, "versionInfo", "2.3.0");
    const edit = '[data-table="prefixes"][aria-label="Prefix bfo:"] [aria-label="Edit Prefix Name"]';
    await until(b, () => b.execute((of) => {
      document.querySelector(".editor .viewport")!.scrollTop += 150;
      return document.querySelector(of) !== null;
    }, edit), "the prefix is in sight", 10_000);
    await b.$(edit).click();
    await shortcut(b, [Key.Ctrl, "a"]);
    await type(b, "typed");
    const field = b.$('[aria-label="Prefix Name"][contenteditable]');
    expect(await textOf(await field.getElement())).toBe("typed");

    writeOver(file, base.replaceAll("bfo:", "obo:"));
    await until(b, async () => (await field.isExisting()) && (await textOf(await b.$(".edhint").getElement())).includes("Changed on Disk"), "the field says so", 15_000);
    await b.pause(2_000);
    expect(await textOf(await field.getElement()), "the text being typed").toBe("typed");

    await shortcut(b, [Key.Escape]);
    await b.$('[data-table="prefixes"][aria-label="Prefix obo:"]').waitForExist({ timeout: 10_000 });
    expect(await b.$(edit).isExisting()).toBe(false);
  });
});

test("the_views_beside_the_source_of_a_deleted_ontology_follow_the_change", async () => {
  await withApp({ project: "acme-mfg", settings: SETTINGS }, async (app) => {
    const b = app.browser;
    const file = join(app.project as string, "ontologies", "mfg-de.ttl");
    await switchTo(b, "main");
    // The source text first, so that the entity hears of the change after it.
    await openFromProject(b, "mfg-de.ttl");
    await annotationRow(b, "versionInfo", "2.3.0");
    await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
    await b.$(".cm-content").waitForDisplayed({ timeout: 10_000 });
    await openEntity(b, "Classes", "Machine", "machine");
    await annotationRow(b, "label", "Maschine");

    // Moved out of the project with the app: the tab of the source closes with its document.
    await contextMenu(b, await treeRow(b, "Project", "mfg-de.ttl"));
    await choose(b, "tree.delete");
    await (await dialogButton(b, "Delete")).click();
    await until(b, async () => !existsSync(file), "the file is gone");
    await until(b, async () => !(await b.$(annotation("label", "Maschine")).isExisting()), "its axioms went");
    await annotationRow(b, "label", "machine");
  });
});

test("a_quick_fix_gone_before_it_is_applied_changes_nothing", async () => {
  await withApp({ project: "acme-mfg", settings: SETTINGS }, async (app) => {
    const b = app.browser;
    const file = join(app.project as string, "ontologies", "mfg.ttl");
    const problem = "controls has no inverse";
    await switchTo(b, "main");
    await openFromProject(b, "mfg.ttl");
    await contextMenu(b, await treeRow(b, "Problems", "controls", problem));
    await chooseIn(b, "problem.fixes", "Create Inverse");
    const dialog = b.$('[role="dialog"]');
    await dialog.waitForDisplayed({ timeout: 10_000, timeoutMsg: "no preview dialog" });

    // Meanwhile another program gives the property an inverse: once the app has read it, the fix shown no longer fits.
    const theirs = `${readFileSync(file, "utf8")}\n:controls owl:inverseOf :componentOf .\n`;
    writeOver(file, theirs);
    const rows = '[role="tree"][aria-label="Problems"] [role="treeitem"]';
    await until(b, async () => !(await b.$$(rows).map((row) => textOf(row))).some((text) => text.includes(problem)), "the problem is gone");
    await (await dialogButton(b, "Apply")).click();
    await byText(b, ".balloon", "Quick Fix No Longer Offered");

    // Nothing was changed: no step to undo, and saving leaves the file as the other program wrote it.
    await mainMenu(b, "Edit");
    expect(await (await actionItem(b, "edit.undo")).getAttribute("aria-disabled"), "a step to undo").toBe("true");
    await shortcut(b, [Key.Escape]);
    await shortcut(b, [Key.Ctrl, "s"]);
    await b.pause(2_000);
    expect(readFileSync(file, "utf8")).toBe(theirs);
  });
});

test("undo_after_a_project_switch_takes_back_only_the_open_projects_step", async () => {
  await withApp({ project: "acme-mfg", recent: "acme-mfg", settings: SETTINGS }, async (app) => {
    const b = app.browser;
    const inFirst = join(app.project as string, "made-in-project.ttl");
    const inSecond = join(app.recent as string, "made-in-project.ttl");
    // A file only the second project has, to know when its tree shows.
    writeFileSync(join(app.recent as string, "second-project.md"), "# Second\n");
    const makeFile = async () => {
      await (await toolButton(b, "Project", "New…")).click();
      await choose(b, "file.newOntology");
      await (await byLabel(b, "Name")).click();
      await type(b, "made-in-project");
      await (await dialogButton(b, "Create")).click();
    };
    await switchTo(b, "main");
    await makeFile();
    await until(b, () => existsSync(inFirst), "file made in the first project");

    await mainMenu(b, "File", "file.recent");
    await chooseIn(b, "file.recent", "recent");
    await intoThisWindow(b);
    await treeRow(b, "Project", "second-project", "second-project.md");
    await makeFile();
    await until(b, () => existsSync(inSecond), "file made in the second project");

    // Undo from the tree takes back the step of this project; the same once more cannot reach the step of the first one.
    await (await treeRow(b, "Project", "second-project", "second-project.md")).click();
    await shortcut(b, [Key.Ctrl, "z"]);
    await until(b, () => !existsSync(inSecond), "the second project's step undone");
    await (await treeRow(b, "Project", "second-project", "second-project.md")).click();
    await shortcut(b, [Key.Ctrl, "z"]);
    await b.pause(3_000);
    await mainMenu(b, "Edit");
    expect(await (await actionItem(b, "edit.undo")).getAttribute("aria-disabled"), "a step to undo").toBe("true");
    await shortcut(b, [Key.Escape]);
    expect(existsSync(inFirst), "the first project's file").toBe(true);
    expect(existsSync(inSecond), "the second project's file").toBe(false);
  });
});

test("the_file_of_a_project_of_one_file_is_back_in_the_project_when_it_is_made_again", async () => {
  await withApp({ project: "acme-mfg", file: "ontologies/mfg-de.ttl", settings: SETTINGS }, async (app) => {
    const b = app.browser;
    const file = join(app.project as string, "ontologies", "mfg-de.ttl");
    const text = readFileSync(file, "utf8");
    await switchTo(b, "main");
    await openFromProject(b, "mfg-de.ttl");
    await byLabel(b, "owl:versionInfo 2.3.0", "group");
    // The rows of the Project tree, also while another pane covers it.
    const alone = async () =>
      b.execute(() => {
        const rows = [...document.querySelectorAll('[role="tree"][aria-label="Project"] [role="treeitem"]')];
        return rows.length === 1 && (rows[0].textContent ?? "").includes("mfg-de.ttl");
      });
    await until(b, alone, "a project of one file");
    // Another program deletes the file: its tab stays, marked, and shows the new content once it is made again.
    const marked = () => b.$('[role="tab"] [aria-label="Deleted on Disk, Not Saved"]').isExisting();
    rmSync(file);
    await until(b, marked, "the tab is marked");
    await byLabel(b, "owl:versionInfo 2.3.0", "group");
    writeOver(file, text.replace('"2.3.0"', '"2.3.5"'));
    await byLabel(b, "owl:versionInfo 2.3.5", "group");
    await until(b, async () => !(await marked()), "the tab is as any other");
    // Deleted while no tab shows it, the document goes. Made again, with other content, the project has it again,
    // still without the files beside it, and opening it shows the new content.
    await shortcut(b, [Key.Ctrl, Key.F4]);
    await until(b, async () => !(await b.$('[role="group"][aria-label="owl:versionInfo 2.3.5"]').isExisting()), "the tab closed");
    rmSync(file);
    await until(b, async () => !(await alone()), "the file went");
    // The message about the change before says nothing about the next one.
    await until(b, async () => !(await b.$(".balloon").isExisting()), "the message went");
    writeOver(file, text.replace('"2.3.0"', '"2.4.0"'));
    await byText(b, ".balloon", "External Changes Applied: mfg-de.ttl");
    await until(b, alone, "the file back alone");
    await openFromProject(b, "mfg-de.ttl");
    await byLabel(b, "owl:versionInfo 2.4.0", "group");
  });
});

test("a_tool_window_that_fails_late_after_a_project_switch_leaves_the_next_projects_window", async () => {
  await withApp({ project: "acme-mfg", recent: "acme-mfg", settings: SETTINGS }, async (app) => {
    const b = app.browser;
    writeFileSync(join(app.recent as string, "second-project.md"), "# Second\n");
    await switchTo(b, "main");
    await showTool(b, "Classes");
    // The first start of the window waits until the test lets it go, then fails: a tool the page does not know.
    // `data-first-start` on the body tells when its answer came.
    await b.execute(() => {
      const send = window.fetch;
      const held = new Promise<void>((resolve) => {
        (window as unknown as { releaseStart: () => void }).releaseStart = resolve;
      });
      window.fetch = async (input, init) => {
        if (typeof input === "string" && input.endsWith("/open_tool_window") && typeof init?.body === "string") {
          window.fetch = send;
          const request = JSON.parse(init.body);
          request.id = "unknown";
          await held;
          try {
            return await send(input, { ...init, body: JSON.stringify(request) });
          } finally {
            setTimeout(() => (document.body.dataset.firstStart = "answered"), 0);
          }
        }
        return send(input, init);
      };
    });
    await (await toolButton(b, "Classes", "Classes Options")).click();
    await chooseBelow(b, "tool.viewMode", "Window");

    // Meanwhile the window shows the next project. It was never open, so it has the layout of a new window and nothing
    // of the project before: no Classes, until they are shown and get a window of their own.
    await mainMenu(b, "File", "file.recent");
    await chooseIn(b, "file.recent", "recent");
    await intoThisWindow(b);
    await treeRow(b, "Project", "second-project", "second-project.md");
    expect(await b.$('section[aria-label="Classes"]').isDisplayed().catch(() => false), "Classes of the project before").toBe(false);
    expect(await windowsOf(b, "tool"), "tool windows of the project before").toHaveLength(0);
    await showTool(b, "Classes");
    await (await toolButton(b, "Classes", "Classes Options")).click();
    await chooseBelow(b, "tool.viewMode", "Window");
    await until(b, async () => (await windowsOf(b, "tool")).length === 1, "the next project's Classes in a window");
    await switchTo(b, "main");

    // The late failure of the first start changes nothing for it.
    const released = await b.execute(() => {
      const release = (window as unknown as { releaseStart?: () => void }).releaseStart;
      release?.();
      return release !== undefined;
    });
    expect(released, "the first start still waits in this page").toBe(true);
    await until(b, async () => (await b.execute(() => document.body.dataset.firstStart)) === "answered", "the first start answered");
    // The page takes in the answer and the notice it would give.
    await b.pause(2_000);
    expect(await windowsOf(b, "tool"), "the next project's tool window").toHaveLength(1);
    const notices = await b.$$(".balloon").map((n) => textOf(n));
    expect(notices.some((text) => text.includes("Stays in the Project Window")), `a notice about the first start: ${notices}`).toBe(false);
  });
});
