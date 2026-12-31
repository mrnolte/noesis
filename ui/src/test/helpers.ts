// Helpers of the unit tests (jsdom): mounting with cleanup after each test, and waiting for a state. The scenes
// (`lib/scene.ts`) and the screenshot sequence wait in their own way, with named failures and fixed pauses.
import { Text } from "@codemirror/state";
import { emit } from "@tauri-apps/api/event";
import { clearMocks } from "@tauri-apps/api/mocks";
import { type Component, type ComponentType, mount, type MountOptions, type SvelteComponent, tick, unmount } from "svelte";
import { expect, vi } from "vitest";
import type { ProjectWindow } from "../lib/actions/context";
import { app } from "../lib/actions/platform.svelte";
import { windowKeydown } from "../lib/actions/registry";
import type { CoreEventKind, Message, UiSettingsDto } from "../lib/api/bindings";
import { website } from "../lib/docs";
import { worded } from "../lib/i18n/i18n.svelte";
import { uiSettings } from "../lib/settings.svelte";
import type { Workspace } from "../lib/shell/workspace.svelte";

// As before it is published, whatever this build links to; a test of the links says otherwise.
website.address = null;

type Mounted = Record<string, unknown>;

/** Components mounted by `mountTest` and not yet unmounted. */
const mounted = new Set<Mounted>();
/** What `windowKeys` installed, to remove after the test. */
const listeners: (() => void)[] = [];

/** The keys of the window of `ws`, as a window with views runs them, for a test that mounts a part of it only: until
 *  `cleanUp`. */
export function windowKeys(ws: Workspace, projectWindow: ProjectWindow | null = null): void {
  const listener = (event: KeyboardEvent) => windowKeydown(event, ws, true, projectWindow);
  window.addEventListener("keydown", listener);
  listeners.push(() => window.removeEventListener("keydown", listener));
}

/** The tool windows of a project window around a workspace, with Maximize Editor in state `maximized`: what
 *  `Workspace.shell` is in a project window. */
export function projectShell(maximized = false): NonNullable<Workspace["shell"]> {
  return { maximized: () => maximized, toggleMaximized: vi.fn(), selectInProject: vi.fn(), selectFileInProject: vi.fn(), selectInEntities: vi.fn() };
}

/** A clipboard for the test, until `cleanUp`: it takes text, or with `refused` refuses it. Returns what it took. */
export function stubClipboard(refused?: Error): string[] {
  const copied: string[] = [];
  const before = Object.getOwnPropertyDescriptor(navigator, "clipboard");
  const writeText = async (text: string) => {
    if (refused) throw refused;
    copied.push(text);
  };
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  listeners.push(() => {
    if (before) Object.defineProperty(navigator, "clipboard", before);
    else Reflect.deleteProperty(navigator, "clipboard");
  });
  return copied;
}

/** Presses a key at `element` as a user does: the focus comes in first, then the key. */
export function pressAt(element: Element | null, init: KeyboardEventInit): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  element?.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
  element?.dispatchEvent(event);
  return event;
}

/**
 * `mount`, remembered so that `cleanUp` unmounts the component after the test. The signature is that of `mount`, so
 * the props type follows the component.
 */
export function mountTest<Props extends Record<string, any>, Exports extends Record<string, any>>(
  component: ComponentType<SvelteComponent<Props>> | Component<Props, Exports, any>,
  options: MountOptions<Props>,
): Exports {
  const instance = mount(component, options);
  mounted.add(instance);
  return instance;
}

/** Unmounts a component of `mountTest` within a test. */
export async function unmountTest(component: Mounted): Promise<void> {
  mounted.delete(component);
  await unmount(component);
}

/**
 * After each test (`afterEach(cleanUp)`): unmounts what `mountTest` mounted, runs `afterUnmount` (e.g. stopping a
 * workspace), lets pending callbacks of the components run out, removes the Tauri mocks, forgets the user's settings,
 * that it was a development build and the website, and empties the page.
 */
export async function cleanUp({ afterUnmount }: { afterUnmount?: () => void } = {}): Promise<void> {
  for (const component of [...mounted]) await unmount(component);
  mounted.clear();
  for (const remove of listeners.splice(0)) remove();
  afterUnmount?.();
  await new Promise((resolve) => setTimeout(resolve, 10));
  clearMocks();
  uiSettings.current = null;
  app.info = { ...app.info, developer: false };
  website.address = null;
  document.body.innerHTML = "";
}

/** Waits until `check` holds, at most 200 steps of `stepMs` with a Svelte tick each; fails the test otherwise. */
export async function until(check: () => boolean, stepMs = 5): Promise<void> {
  for (let i = 0; i < 200 && !check(); i++) {
    await new Promise((resolve) => setTimeout(resolve, stepMs));
    await tick();
  }
  expect(check()).toBe(true);
}

/** The number of the last core event `emitCore` sent; the events of a test follow each other without a gap. */
let coreSeq = 0;

/** Sends an event of the core to the windows as the app does: the next of the numbered stream. */
export async function emitCore<K extends CoreEventKind["type"]>(type: K, payload: Extract<CoreEventKind, { type: K }>["payload"]): Promise<void> {
  await emit("core-event", { seq: ++coreSeq, event: { type, payload } });
}

/** A whole value of the settings the windows follow, with `changes`; the rest need not be the defaults. */
export function uiSettingsOf(changes: Partial<UiSettingsDto> = {}): UiSettingsDto {
  return {
    theme: "System",
    language: "English",
    animations: true,
    externalDrop: null,
    autoSave: { onFocusLoss: true, afterIdle: null },
    offline: false,
    hoverOpenMs: 380,
    hoverCloseMs: 220,
    tooltipMs: 550,
    infoMs: 10000,
    previewOnSelect: false,
    wideTables: "Scroll",
    rowOrder: "Custom",
    compactEmptySections: true,
    markDeclared: true,
    problemTitle: true,
    problemExplanation: true,
    problemFixes: true,
    ...changes,
  };
}

/** A text of `length` characters: the text before changes a test makes, where only its length matters. */
export function textOf(length: number): Text {
  return Text.of(["x".repeat(length)]);
}

/** What the status bar of `ws` says, in English; empty without a notice. */
export function noticeText(ws: { notice: { text: Message } | null } | null): string {
  return ws?.notice ? worded(ws.notice.text, "en") : "";
}

/** CodeMirror measures the selection when scrolling. jsdom has no layout. */
export function stubRangeLayout() {
  const empty = { length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] };
  Range.prototype.getClientRects ??= () => empty as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect ??= () => new DOMRect();
}
