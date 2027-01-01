// Edit in the source text and see it in the editor: Ctrl+Alt+E to the source text,
// type a statement, back to the editor, where its row shows.

import { afterAll, beforeAll, expect, test } from "vitest";
import { type App, startApp } from "../support/app";
import { annotationRow, openFromProject } from "../support/project";
import { byLabel, byText, choose, dialogClosed, Key, shortcut, switchTo, textOf, type, until, windowsOf } from "../support/ui";

let app: App;
beforeAll(async () => {
  app = await startApp({ project: "acme-mfg" });
});
afterAll(async () => {
  await app?.close();
});

test("flow_source_to_editor", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openFromProject(b, "mfg-de.ttl");
  await annotationRow(b, "versionInfo", "2.3.0");

  await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
  const source = b.$(".cm-content");
  await source.waitForDisplayed({ timeout: 10_000 });
  await source.click();
  await shortcut(b, [Key.Ctrl, Key.End]);
  await shortcut(b, [Key.Enter]);
  await type(b, '<https://w3id.org/acme/mfg-de> rdfs:comment "Added in the source text"@en .');
  await until(b, async () => (await textOf(await source.getElement())).includes('"Added in the source text"@en .'), "statement typed");
  // The text reaches the model a moment after the last key.
  await b.pause(1500);

  await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
  await annotationRow(b, "comment", "Added in the source text");
});

test("cancelling_a_window_transfer_keeps_the_refused_source_text", async () => {
  const b = app.browser;
  await switchTo(b, "main");
  await openFromProject(b, "mfg-de.ttl");
  await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
  const source = b.$(".cm-content");
  await source.waitForDisplayed({ timeout: 10_000 });
  // Keep the real window and all other IPC calls. Simulate a failed source write at the transport.
  await b.execute(() => {
    const page = window as Window & { restoreSourceTransport?: () => void };
    const send = window.fetch;
    page.restoreSourceTransport = () => { window.fetch = send; };
    window.fetch = (input, init) => {
      if (typeof input === "string" && input.endsWith("/input_text") && init?.method === "POST") {
        return Promise.resolve(new Response("Source input unavailable", {
          status: 500,
          headers: { "Content-Type": "text/plain", "Tauri-Response": "error" },
        }));
      }
      return send(input, init);
    };
  });
  try {
    await source.click();
    await shortcut(b, [Key.Ctrl, Key.End]);
    await shortcut(b, [Key.Enter]);
    await type(b, "# local transfer draft");
    await b.$(".cm-not-taken").waitForDisplayed({ timeout: 10_000 });

    await (await byLabel(b, "Tab Actions")).click();
    await choose(b, "tab.moveToNewWindow");
    await (await byText(b, '[role="dialog"] button', "Cancel")).click();
    await dialogClosed(b);
    await until(b, async () =>
      (await textOf(await source.getElement())).includes("# local transfer draft"),
      "refused source still shown after cancellation",
    );
    // One that opened in spite of the answer would take a moment to show.
    await b.pause(1_000);
    expect(await windowsOf(b, "editor"), "editor windows").toEqual([]);
  } finally {
    await b.execute(() => {
      const page = window as Window & { restoreSourceTransport?: () => void };
      page.restoreSourceTransport?.();
      delete page.restoreSourceTransport;
    });
  }
});
