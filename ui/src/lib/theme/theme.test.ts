import { afterEach, describe, expect, it, vi } from "vitest";
import { followTheme } from "./theme";

const theme = vi.hoisted(() => ({
  answer: undefined as undefined | ((value: "Dark" | "Light") => void),
  heard: undefined as undefined | ((event: { payload: "Dark" | "Light" }) => void),
  registered: undefined as undefined | ((unlisten: () => void) => void),
  unlisten: vi.fn(),
}));
vi.mock("@tauri-apps/api/webviewWindow", () => ({ getCurrentWebviewWindow: () => ({}) }));
vi.mock("../api/bindings", () => ({
  commands: { theme: () => new Promise<"Dark" | "Light">((resolve) => (theme.answer = resolve)) },
  events: {
    themeChangedEvent: () => ({
      listen: (handler: (event: { payload: "Dark" | "Light" }) => void) => {
        theme.heard = handler;
        return new Promise<() => void>((resolve) => (theme.registered = resolve));
      },
    }),
  },
}));

afterEach(() => {
  delete document.documentElement.dataset.theme;
  vi.clearAllMocks();
});

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("following the theme", () => {
  it("the_first_answer_applies_the_kept_theme", async () => {
    const changed = vi.fn();
    followTheme(changed);
    theme.answer?.("Dark");
    await settle();
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(changed).toHaveBeenCalledExactlyOnceWith("Dark");
  });

  it("an_answer_after_stopping_does_nothing", async () => {
    const changed = vi.fn();
    const stop = followTheme(changed);
    stop();
    theme.answer?.("Dark");
    await settle();
    expect(document.documentElement.dataset.theme).toBeUndefined();
    expect(changed).not.toHaveBeenCalled();
  });

  it("a_change_heard_after_stopping_does_nothing", async () => {
    const changed = vi.fn();
    const stop = followTheme(changed);
    stop();
    // The listener is registered only now, after the stop: it is let go at once, and what it hears meanwhile counts not.
    theme.heard?.({ payload: "Light" });
    theme.registered?.(theme.unlisten);
    await settle();
    expect(theme.unlisten).toHaveBeenCalledOnce();
    expect(document.documentElement.dataset.theme).toBeUndefined();
    expect(changed).not.toHaveBeenCalled();
  });

  it("a_change_heard_before_the_first_answer_wins", async () => {
    const changed = vi.fn();
    followTheme(changed);
    theme.heard?.({ payload: "Light" });
    theme.answer?.("Dark");
    await settle();
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(changed).toHaveBeenCalledExactlyOnceWith("Light");
  });
});
