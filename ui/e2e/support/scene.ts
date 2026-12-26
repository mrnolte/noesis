// Helpers of the app scenes: the running app under fixed conditions (no transitions,
// animations or caret, no hover), a picture of the current window over WebDriver, compared with the reference of
// this system (`compare.ts`).

import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect } from "vitest";
import { compare, describe, type Verdict } from "./compare";
import { checked, idle, whileChecked } from "./ui";
import type { Language } from "./words";

type Browser = WebdriverIO.Browser;

/** The themes of every scene. */
export const THEMES = ["dark", "light"] as const;
export type SceneTheme = (typeof THEMES)[number];

/** The app's name of `theme` (`user.json` of the profile). */
const themeOf = (theme: SceneTheme): "Dark" | "Light" => (theme === "dark" ? "Dark" : "Light");

/** Arguments of the WebView for the scenes (WebView2 only; Linux sets `GDK_SCALE=1`): scale 1, grey-scale text, and
 *  no throttling or occlusion handling of a window the user may cover while working on the same screen. WebView2
 *  takes the scale of the screen regardless (the pictures of a 200 % screen are 2560×1600), so the references of a
 *  system are those of its screen. */
const SCENE_ARGS = ["--force-device-scale-factor=1", "--disable-lcd-text", "--disable-features=CalculateNativeWinOcclusion"];

/** A theme and a language: every scene is taken in each. `name` ends the name of its pictures. */
export interface Look {
  theme: SceneTheme;
  language: Language;
  name: string;
}
export const LOOKS: readonly Look[] = (["en", "de"] as const).flatMap((language) =>
  THEMES.map((theme) => ({ theme, language, name: language === "en" ? theme : `${theme}-${language}` })),
);

/** How the scenes start the app in `look`: the WebView arguments and a fixed folder per look, so that the paths in
 *  the pictures (the Project tool window, the recent projects of the welcome window) are the same in every run. One
 *  folder for all, emptied and filled again for the next start, left that start waiting for its checks on
 *  Linux. */
export const sceneStart = ({ theme, language, name }: Look) => ({
  theme: themeOf(theme),
  language,
  browserArgs: SCENE_ARGS,
  dir: join(tmpdir(), `noesis-ui-scenes-${name}`),
  // What the web answers, and when, must not matter for a picture: the filled cache answers (`fillWebCache`).
  settings: "[cache]\noffline = true\n",
});

const FIXED = `
  *, *::before, *::after { transition: none !important; animation: none !important; caret-color: transparent !important; }
  .cm-cursor, .cm-cursor-primary { display: none !important; }
`;

/** Fixes the conditions of the current window: no transitions, animations or caret (kept until the window closes). */
export async function fix(browser: Browser) {
  await browser.execute((css: string) => {
    if (document.getElementById("scene-fix")) return;
    const style = document.createElement("style");
    style.id = "scene-fix";
    style.textContent = css;
    document.head.append(style);
  }, FIXED);
}

/** Runs `body` while nothing in the page reacts to the pointer; afterwards it does again, also if `body` fails. */
export async function withoutPointer<T>(browser: Browser, body: () => Promise<T>): Promise<T> {
  await browser.execute(() => document.documentElement.style.setProperty("pointer-events", "none", "important"));
  try {
    return await body();
  } finally {
    await browser.execute(() => document.documentElement.style.removeProperty("pointer-events"));
  }
}

/** What `look` says of the scene `name`; after a mismatch that of a second look, `wait` later: now and then a single
 *  frame was caught mid-paint. A real change differs in both. The first mismatch is always told, so that one that comes
 *  often is not taken for none. */
export async function settledVerdict(name: string, look: () => Promise<Verdict>, wait: () => Promise<unknown>): Promise<Verdict> {
  const first = await look();
  if (first.kind !== "mismatch") return first;
  console.warn(`${name}: a second picture is taken, the first one differs: ${describe(first)}`);
  await wait();
  return look();
}

/** Takes the picture `name` of the current window, once no task runs and the view is checked, and compares it with
 *  the reference; fails on a difference. The WebDriver pointer moves out of the content first (the empty middle of
 *  the title bar), so that no hover popup or hover look stays from the step before; menus and pinned popups stay, as
 *  they open by click. While the picture is taken nothing reacts to the pointer (`pointer-events: none`), so where
 *  the user's mouse is does not matter; fonts and two frames are waited for first. */
export async function shoot(browser: Browser, name: string) {
  // No progress in the status bar, no tree that is still filling.
  await idle(browser);
  const width = await browser.execute(() => window.innerWidth);
  await browser.action("pointer").move({ origin: "viewport", x: Math.round(width / 2), y: 8 }).perform();
  // A hover popup closes a moment after the pointer leaves it.
  await browser.pause(600);
  // Focus rings show only in the window that has the system's focus; the user may work in another window meanwhile.
  await browser.execute(() => {
    const tauri = (window as unknown as { __TAURI_INTERNALS__?: { invoke: (cmd: string, args: object) => Promise<unknown>; metadata: { currentWindow: { label: string } } } })
      .__TAURI_INTERNALS__;
    void tauri?.invoke("plugin:window|set_focus", { label: tauri.metadata.currentWindow.label }).catch(() => undefined);
  });
  await browser
    .waitUntil(() => browser.execute(() => document.hasFocus()), { timeout: 5_000, interval: 100 })
    .catch(() => {
      throw new Error(`${name}: the window does not get the focus (another window in front?); its focus rings would differ`);
    });
  await checked(browser);
  await fix(browser);
  // WebView2 takes the scale of the screen the window is on (a second monitor may have another), so the references
  // are kept per scale: `app/100/`, `app/200/`.
  const scale = Math.round((await browser.execute(() => window.devicePixelRatio)) * 100);
  const taken = async () => {
    // Late paints (trees that fill, a view that lays out its rows).
    await browser.pause(400);
    return browser.takeScreenshot();
  };
  const verdict = await withoutPointer(browser, async () => {
    await browser.execute(async () => {
      await document.fonts.ready;
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    });
    return settledVerdict(
      name,
      async () => compare(name, Buffer.from(await whileChecked(browser, taken), "base64"), `app/${scale}`),
      () => browser.pause(1_000),
    );
  });
  // One line per scene in the run's output: the differing pixels of a match show how much noise there is.
  console.log(`${name}: ${describe(verdict)}`);
  // The scene fails but goes on: what it does after the picture (a mode switched back) is what the next scene starts
  // from, so one differing picture does not fail the scenes after it.
  expect.soft(verdict.kind === "written" || verdict.kind === "match", describe(verdict)).toBe(true);
}
