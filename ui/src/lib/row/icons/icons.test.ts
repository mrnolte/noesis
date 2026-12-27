import { afterEach, describe, expect, it } from "vitest";
import lockSvg from "@phosphor-icons/core/assets/regular/lock-simple.svg?raw";
import plusSvg from "@phosphor-icons/core/assets/regular/plus.svg?raw";
import errorSvg from "@phosphor-icons/core/assets/regular/x-circle.svg?raw";
import warningSvg from "@phosphor-icons/core/assets/regular/warning.svg?raw";
import Failed from "./Failed.svelte";
import Lock from "./Lock.svelte";
import Plus from "./Plus.svelte";
import Warning from "./Warning.svelte";
import { cleanUp, mountTest, unmountTest } from "../../../test/helpers";

describe("static row icons", () => {
  afterEach(() => cleanUp());

  /** The SVG as the browser reads it, so both sides are compared alike. */
  function parsed(svg: string): string {
    const box = document.createElement("div");
    box.innerHTML = svg.trim();
    return box.innerHTML;
  }

  it("static_icons_are_phosphors", async () => {
    for (const [component, svg] of [
      [Lock, lockSvg],
      [Warning, warningSvg],
      [Plus, plusSvg],
      [Failed, errorSvg],
    ] as const) {
      const mounted = mountTest(component, { target: document.body });
      expect(parsed(document.body.innerHTML.replace(/<!---->/g, ""))).toBe(parsed(svg));
      await unmountTest(mounted);
      document.body.innerHTML = "";
    }
  });
});
