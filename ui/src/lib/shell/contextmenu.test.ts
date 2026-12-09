import { describe, expect, it } from "vitest";
import { noBrowserMenu } from "./contextmenu";

describe("context menu", () => {
  it("browser_context_menu_is_suppressed", () => {
    noBrowserMenu();
    const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    document.body.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
  });
});
