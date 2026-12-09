import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import RenameProject from "./RenameProject.svelte";
import { cleanUp, mountTest } from "../../test/helpers";


afterEach(() => cleanUp());

function open() {
  const onrename = vi.fn();
  const onclose = vi.fn();
  mountTest(RenameProject, { target: document.body, props: { name: "acme", folder: "acme", onrename, onclose } });
  flushSync();
  const field = document.querySelector<HTMLInputElement>('[aria-label="Project Name"]');
  if (!field) throw new Error("no field");
  return { field, onrename, onclose };
}

function key(target: Element, k: string) {
  target.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
}

describe("rename project", () => {
  it("rename_popup_enter_renames", () => {
    const { field, onrename, onclose } = open();
    // The current name, selected, with the folder's as the placeholder.
    expect(field.value).toBe("acme");
    expect(document.activeElement).toBe(field);
    expect(field.placeholder).toBe("acme");
    field.value = "Acme Manufacturing";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    key(field, "Enter");
    expect(onrename).toHaveBeenCalledWith("Acme Manufacturing");
    expect(onclose).toHaveBeenCalledOnce();
  });

  it("ime_enter_keeps_the_rename_field_open", () => {
    const { field, onrename, onclose } = open();
    field.value = "Acme Manufacturing";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, isComposing: true }));
    expect(onrename).not.toHaveBeenCalled();
    expect(onclose).not.toHaveBeenCalled();
  });

  it("rename_popup_escape_and_unchanged_cancel", () => {
    const first = open();
    first.field.value = "Other";
    first.field.dispatchEvent(new Event("input", { bubbles: true }));
    key(first.field, "Escape");
    expect(first.onrename).not.toHaveBeenCalled();
    expect(first.onclose).toHaveBeenCalledOnce();
    // Enter on the name it had renames nothing.
    first.field.value = " acme ";
    first.field.dispatchEvent(new Event("input", { bubbles: true }));
    key(first.field, "Enter");
    expect(first.onrename).not.toHaveBeenCalled();
  });
});
