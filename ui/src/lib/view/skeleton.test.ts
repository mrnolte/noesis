import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { machineView, mfgView } from "../fixtures";
import { LINE_HEIGHT } from "../source/theme";
import { estimate, flatten, folding, type Item } from "./flatten";
import { arrangeEntity, arrangeOntology } from "./model";
import { bones, type BoneType } from "./skeleton";
import Skeleton from "./Skeleton.svelte";
import { cleanUp, mountTest, unmountTest } from "../../test/helpers";

let component: ReturnType<typeof mountTest> | null = null;
const restore: (() => void)[] = [];

afterEach(() =>
  cleanUp({
    afterUnmount: () => {
      for (const undo of restore.splice(0).reverse()) undo();
    },
  }),
);

function stub(target: object, name: string, descriptor: PropertyDescriptor) {
  const old = Object.getOwnPropertyDescriptor(target, name);
  Object.defineProperty(target, name, { configurable: true, ...descriptor });
  restore.push(() => {
    if (old) Object.defineProperty(target, name, old);
    else delete (target as Record<string, unknown>)[name];
  });
}

/** What a bar of the skeleton stands for among the items of a view. */
function boneOf(item: Item): BoneType | null {
  if (item.type === "head" || item.type === "section" || item.type === "group") return item.type;
  if (item.type === "entry") return item.entry.type === "ids" ? "ids" : item.entry.type === "row" ? "row" : null;
  return null;
}

describe("skeletons", () => {
  it("skeleton_heights_match_estimate", () => {
    const state = folding();
    state.collapsed.clear();
    const items = [...flatten(arrangeEntity(machineView()), state), ...flatten(arrangeOntology(mfgView()), state)];
    for (const shape of ["entity", "ontology"] as const) {
      for (const bone of bones(shape)) {
        const item = items.find((it) => boneOf(it) === bone.type);
        if (!item) throw new Error(`no item for ${bone.type}`);
        expect(bone.height).toBe(estimate(item));
      }
    }
    expect(bones("text").every((b) => b.height === LINE_HEIGHT)).toBe(true);
    // Drawn with those heights.
    component = mountTest(Skeleton, { target: document.body, props: { shape: "entity" } });
    flushSync();
    const drawn = [...document.querySelectorAll<HTMLElement>("[data-bone]")].map((b) => b.style.height);
    expect(drawn).toEqual(bones("entity").map((b) => `${b.height}px`));
  });

  it("skeleton_only_after_a_delay", async () => {
    // A view that loads in milliseconds shows no skeleton: it fades in after 300 ms.
    component = mountTest(Skeleton, { target: document.body, props: { shape: "entity" } });
    flushSync();
    const late = document.querySelector<HTMLElement>(".skeleton");
    expect(late?.classList.contains("late")).toBe(true);
    expect(late?.style.getPropertyValue("--delay")).toBe("300ms");
    await unmountTest(component);
    // While a project opens it is there at once.
    component = mountTest(Skeleton, { target: document.body, props: { shape: "tree", delay: 0 } });
    flushSync();
    expect(document.querySelector(".skeleton")?.classList.contains("late")).toBe(false);
    expect(document.querySelectorAll("[data-bone=node]").length).toBeGreaterThan(0);
  });

  it("no_shimmer_with_reduced_motion", async () => {
    stub(Element.prototype, "animate", { value: () => ({}) });
    stub(window, "matchMedia", { value: (query: string) => ({ matches: false, media: query }) });
    component = mountTest(Skeleton, { target: document.body, props: { shape: "text" } });
    flushSync();
    expect(document.querySelectorAll(".bone").length).toBeGreaterThan(0);
    expect(document.querySelectorAll(".bone.still").length).toBe(0);
    await unmountTest(component);
    stub(window, "matchMedia", { value: (query: string) => ({ matches: query.includes("reduce"), media: query }) });
    component = mountTest(Skeleton, { target: document.body, props: { shape: "text" } });
    flushSync();
    const all = document.querySelectorAll(".bone");
    expect(all.length).toBeGreaterThan(0);
    expect(document.querySelectorAll(".bone.still").length).toBe(all.length);
  });
});
