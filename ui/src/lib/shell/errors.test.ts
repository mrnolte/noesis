import { describe, expect, it } from "vitest";
import type { UiError } from "../api/bindings";
import { describe as describeError, logError, reportErrors } from "./errors";

describe("errors of the UI", () => {
  it("ui_error_reaches_log", async () => {
    const sent: UiError[] = [];
    reportErrors(window, async (error) => {
      sent.push(error);
    });
    const error = new Error("marker x is undefined");
    window.dispatchEvent(
      new ErrorEvent("error", { message: error.message, error, filename: "EditorPage.svelte", lineno: 12, colno: 5 }),
    );
    expect(sent).toHaveLength(1);
    expect(sent[0].message).toBe("marker x is undefined");
    expect(sent[0].source).toBe("EditorPage.svelte:12:5");
    expect(sent[0].stack).toContain("marker x is undefined");

    const rejected = new Event("unhandledrejection") as PromiseRejectionEvent;
    Object.defineProperty(rejected, "reason", { value: new Error("marker rejected") });
    window.dispatchEvent(rejected);
    expect(sent).toHaveLength(2);
    expect(sent[1].message).toBe("marker rejected");
    expect(sent[1].source).toBe("unhandledrejection");
  });

  it("failing_report_is_dropped", async () => {
    let calls = 0;
    reportErrors(window, () => {
      calls += 1;
      return Promise.reject(new Error("no bridge"));
    });
    const rejected = new Event("unhandledrejection") as PromiseRejectionEvent;
    Object.defineProperty(rejected, "reason", { value: "plain text" });
    window.dispatchEvent(rejected);
    await Promise.resolve();
    expect(calls).toBe(1);
  });

  it("a_cyclic_object_without_prototype_is_described_safely", () => {
    const reason = Object.create(null) as Record<string, unknown>;
    reason.self = reason;
    expect(describeError(reason)).toEqual({ message: "[object Object]", stack: null });
  });

  it("a_report_that_throws_raises_no_further_error", async () => {
    const throwing = (): Promise<void> => {
      throw new Error("bridge gone");
    };
    expect(() => logError("text", "test", throwing)).not.toThrow();
    const cyclic = Object.create(null) as Record<string, unknown>;
    cyclic.self = cyclic;
    expect(() => logError(cyclic, "test", async () => {})).not.toThrow();
    const target = new EventTarget() as unknown as Window;
    reportErrors(target, throwing);
    const rejected = new Event("unhandledrejection") as PromiseRejectionEvent;
    Object.defineProperty(rejected, "reason", { value: cyclic });
    expect(() => target.dispatchEvent(rejected)).not.toThrow();
    expect(() => target.dispatchEvent(new ErrorEvent("error", { message: "x", error: cyclic }))).not.toThrow();
  });
});
