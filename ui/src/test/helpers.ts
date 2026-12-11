// Helpers of the unit tests (jsdom): mounting with cleanup after each test, and waiting for a state. The scenes
// (`lib/scene.ts`) and the screenshot sequence wait in their own way, with named failures and fixed pauses.
import { emit } from "@tauri-apps/api/event";
import { clearMocks } from "@tauri-apps/api/mocks";
import { type Component, type ComponentType, mount, type MountOptions, type SvelteComponent, tick, unmount } from "svelte";
import { expect } from "vitest";
import type { CoreEventKind, UiSettingsDto } from "../lib/api/bindings";
import { uiSettings } from "../lib/settings.svelte";

type Mounted = Record<string, unknown>;

/** Components mounted by `mountTest` and not yet unmounted. */
const mounted = new Set<Mounted>();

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
 * workspace), lets pending callbacks of the components run out, removes the Tauri mocks, forgets the user's settings
 * and empties the page.
 */
export async function cleanUp({ afterUnmount }: { afterUnmount?: () => void } = {}): Promise<void> {
  for (const component of [...mounted]) await unmount(component);
  mounted.clear();
  afterUnmount?.();
  await new Promise((resolve) => setTimeout(resolve, 10));
  clearMocks();
  uiSettings.current = null;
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
    externalDrop: null,
    autoSave: { onFocusLoss: true, afterIdle: null },
    offline: false,
    hoverOpenMs: 380,
    hoverCloseMs: 220,
    tooltipMs: 550,
    infoMs: 10000,
    previewOnSelect: false,
    wideTables: "Scroll",
    compactEmptySections: true,
    markDeclared: true,
    ...changes,
  };
}
