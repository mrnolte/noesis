import { readFileSync } from "node:fs";
import cases from "../../../../locales/cases.json";
import { flushSync } from "svelte";
import { afterEach, expect, test } from "vitest";
import { generated, messagesOf, source, TARGET } from "../../../scripts/messages.mjs";
import { uiSettingsOf } from "../../test/helpers";
import type { Message } from "../api/bindings";
import { uiSettings } from "../settings.svelte";
import { language, languageOf, segments, t, worded } from "./i18n.svelte";

afterEach(() => {
  uiSettings.current = null;
});

test("the types of the messages are current", () => {
  expect(readFileSync(TARGET, "utf8").replaceAll("\r\n", "\n"), "run `pnpm -C ui messages`").toBe(generated());
});

test("both languages have the same messages with the same arguments", () => {
  const both = (language: string) => messagesOf(["core.ftl", "ui.ftl"].map((file) => source(language, file)));
  expect(both("de")).toEqual(both("en"));
  // A message of the core refers to none of the windows: the core words it alone.
  expect([...messagesOf([source("de", "core.ftl")]).keys()]).toEqual([...messagesOf([source("en", "core.ftl")]).keys()]);
});

test("to suppress a problem has a word of its own in both languages", () => {
  // A message with cases goes on in indented lines.
  const words = (language: string) =>
    new Map(["core.ftl", "ui.ftl"].flatMap((file) => [...source(language, file).matchAll(/^([a-z][a-z0-9-]*) =(.*(?:\r?\n[ \t].*)*)/gm)].map(([, id, text]) => [id, text] as const)));
  expect(words("en").size).toBe(messagesOf([source("en", "core.ftl"), source("en", "ui.ftl")]).size);
  const german = words("de");
  const said = (word: RegExp, texts: Map<string, string>) => [...texts].filter(([, text]) => word.test(text)).map(([id]) => id).sort();
  expect(said(/unterdrück/i, german)).toEqual(said(/suppress/i, words("en")));
});

const shared = cases as unknown as { message: Message; en: string; de: string }[];
test.each(shared)("$message.id is worded as the core words it", ({ message, en, de }) => {
  expect(worded(message, "en")).toBe(en);
  expect(worded(message, "de")).toBe(de);
});

test("the system's first language the app speaks counts, else English", () => {
  expect(languageOf("System", ["de-DE", "en"])).toBe("de");
  expect(languageOf("System", ["fr", "en-US", "de"])).toBe("en");
  expect(languageOf("System", ["fr"])).toBe("en");
  expect(languageOf("System", [])).toBe("en");
  expect(languageOf("English", ["de"])).toBe("en");
  expect(languageOf("German", ["en"])).toBe("de");
});

test("a change of the setting words what is shown anew", () => {
  uiSettings.current = uiSettingsOf({ language: "English" });
  let shown = "";
  const stop = $effect.root(() => {
    $effect(() => {
      shown = `${language()}${t("list-and")}`;
    });
  });
  flushSync();
  expect(shown).toBe("en and ");
  uiSettings.current = uiSettingsOf({ language: "German" });
  flushSync();
  expect(shown).toBe("de und ");
  stop();
});

test("references stay references, and nothing in an argument is read as part of the message", () => {
  const odd = "{ $x } \uE0000\uE001";
  const message: Message = {
    id: "list-and",
    args: {},
  };
  expect(segments(message, "en")).toEqual([{ type: "Text", value: " and " }]);
  const unknown: Message = { id: odd, args: { a: { type: "Entity", value: "http://e/a" } } };
  expect(worded(unknown, "de")).toBe(odd);
});
