// The page of the website with the shortcuts, written from the registry. With `NOESIS_WRITE_SITE` set
// (`just site-pages`) the test writes it, else it compares it with the file.

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { cleanUp, mountTest } from "../../test/helpers";
import { app } from "./platform.svelte";
import { ALL_ACTIONS, shortcutList, type ShortcutRow } from "./registry";
import ShortcutsDialog from "./ShortcutsDialog.svelte";

const FILE = resolve("../site/src/content/docs/reference/shortcuts.md");

const escaped = (text: string) => text.replace(/[\\`*_[\]<>&|~#$]/g, "\\$&");
const keysOf = (row: ShortcutRow) => row.keys.map((key) => `<kbd>${escaped(key)}</kbd>`).join(" or ");

/** The lists of Windows, whose keys Linux has too, and of macOS, row by row. */
function lists() {
  const [windows, linux, mac] = (["windows", "linux", "macos"] as const).map((platform) => shortcutList(ALL_ACTIONS, platform));
  expect(linux, "Windows and Linux have one column").toEqual(windows);
  const names = (list: typeof windows) => list.map(({ group, rows }) => [group, rows.map((row) => row.name)]);
  expect(names(mac), "an action has one row").toEqual(names(windows));
  return { windows, mac };
}

function page(): string {
  const { windows, mac } = lists();
  const groups = windows.map(({ group, rows }, i) => {
    const lines = rows.map((row, j) => `| ${escaped(row.name)} | ${keysOf(row)} | ${keysOf(mac[i].rows[j])} |`);
    return `## ${escaped(group)}\n\n| Action | Windows and Linux | macOS |\n| --- | --- | --- |\n${lines.join("\n")}\n`;
  });
  return `---
title: Keyboard Shortcuts
description: Every keyboard shortcut of Noesis on Windows, Linux and macOS.
---

<!-- Generated from the app by \`just site-pages\`; do not edit. -->

In Noesis, **Help › Keyboard Shortcuts** shows the ones of your system.

${groups.join("\n")}`;
}

beforeEach(() => {
  app.info = { ...app.info, developer: false };
});
afterEach(() => cleanUp());

test("the_shortcuts_page_is_current", () => {
  if (process.env.NOESIS_WRITE_SITE) {
    mkdirSync(dirname(FILE), { recursive: true });
    writeFileSync(FILE, page());
  }
  expect(readFileSync(FILE, "utf8").replaceAll("\r\n", "\n"), "run `just site-pages`").toBe(page());
});

test("the_shortcuts_page_lists_what_the_dialog_lists", () => {
  app.info = { ...app.info, platform: "windows" };
  mountTest(ShortcutsDialog, { target: document.body, props: { onclose: () => {} } });
  const dialog = [...document.querySelectorAll("[role=listitem]")].map((row) => [
    row.querySelector(".name")!.textContent,
    ...[...row.querySelectorAll("kbd")].map((key) => key.textContent),
  ]);
  const unescaped = (text: string) => text.replace(/\\(.)/g, "$1");
  const written = [...page().matchAll(/^\| (.+?) \| (<kbd>.+?) \| <kbd>/gm)].map(([, name, keys]) => [
    unescaped(name),
    ...[...keys.matchAll(/<kbd>(.+?)<\/kbd>/g)].map(([, key]) => unescaped(key)),
  ]);
  expect(written.length).toBeGreaterThan(20);
  expect(written).toEqual(dialog);
});
