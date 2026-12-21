// The one progress bar.

import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import ProgressBar from "./ProgressBar.svelte";
import { cleanUp, mountTest } from "../../test/helpers";


afterEach(() => cleanUp());

function show(props: { value: number | null; label?: string; track?: boolean }) {
  mountTest(ProgressBar, { target: document.body, props });
  flushSync();
  const bar = document.querySelector<HTMLElement>(".pbar");
  const fill = document.querySelector<HTMLElement>(".pbar .fill");
  if (!bar || !fill) throw new Error("no bar");
  return { bar, fill };
}

describe("ProgressBar", () => {
  it("progress_bar_with_a_fraction_fills_that_part", () => {
    const { bar, fill } = show({ value: 0.426, label: "Checking the Project" });
    expect(bar.getAttribute("role")).toBe("progressbar");
    expect(bar.getAttribute("aria-valuenow")).toBe("43");
    expect(bar.title).toBe("Checking the Project… 43 %");
    expect(bar.classList.contains("indet")).toBe(false);
    expect(fill.style.width).toBe("43%");
  });

  it("progress_bar_shows_full_only_when_all_is_done", () => {
    const { bar, fill } = show({ value: 0.996, label: "Opening go" });
    expect(bar.getAttribute("aria-valuenow")).toBe("99");
    expect(bar.title).toBe("Opening go… 99 %");
    expect(fill.style.width).toBe("99%");
  });

  it("progress_bar_without_a_fraction_glides", () => {
    const { bar, fill } = show({ value: null, label: "Opening go" });
    expect(bar.classList.contains("indet")).toBe(true);
    expect(bar.hasAttribute("aria-valuenow")).toBe(false);
    expect(bar.title).toBe("Opening go…");
    expect(fill.style.width).toBe("");
  });

  it("progress_bar_without_a_label_is_decoration", () => {
    const { bar } = show({ value: 1.4, track: false });
    expect(bar.hasAttribute("role")).toBe(false);
    expect(bar.classList.contains("track")).toBe(false);
    expect(document.querySelector<HTMLElement>(".pbar .fill")?.style.width).toBe("100%");
  });
});
