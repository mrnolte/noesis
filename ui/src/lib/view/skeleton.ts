// Loading shapes: representative entity/ontology rows, editor lines or tree nodes. Heights reuse the view
// estimates and editor line metrics; the number of bars is illustrative, not a prediction of the loaded content.

import { LINE_HEIGHT, TOP_PADDING } from "../source/theme";
import { HEIGHTS } from "./flatten";

/** What a bar of the skeleton stands for, which gives its height and indent. */
export type BoneType = "head" | "section" | "group" | "row" | "ids" | "line" | "node";

/** One bar of a skeleton: its kind, height in px and the width of its grey part in %. */
interface Bone {
  type: BoneType;
  height: number;
  width: number;
}

export type Shape = "entity" | "ontology" | "text" | "tree";

/** The height of a row of the tool windows' trees (`--tree-row`). */
export const TREE_ROW = 24;

const HEIGHT: Record<BoneType, number> = {
  head: HEIGHTS.head,
  section: HEIGHTS.section,
  group: HEIGHTS.group,
  row: HEIGHTS.row,
  ids: HEIGHTS.ids,
  line: LINE_HEIGHT,
  node: TREE_ROW,
};

// The widths repeat, so the shape looks the same on every load.
const WIDTHS = [46, 62, 38, 54, 30, 58, 42];

const ENTITY: BoneType[] = ["head", "section", "row", "row", "section", "group", "row", "row", "group", "row"];
const ONTOLOGY: BoneType[] = ["section", "ids", "group", "row", "row", "section", "group", "row", "row", "section", "row", "row", "row"];
const TEXT_LINES = 14;
const TREE_ROWS = 8;

/** The bars of the skeleton of `shape`. */
export function bones(shape: Shape): Bone[] {
  const types =
    shape === "entity"
      ? ENTITY
      : shape === "ontology"
        ? ONTOLOGY
        : shape === "tree"
          ? Array<BoneType>(TREE_ROWS).fill("node")
          : Array<BoneType>(TEXT_LINES).fill("line");
  return types.map((type, i) => ({
    type,
    height: HEIGHT[type],
    width: type === "section" ? 18 : type === "group" ? 12 : WIDTHS[i % WIDTHS.length],
  }));
}

/** The room above the first bar: a text's lines start where the editor's do. */
export function top(shape: Shape): number {
  return shape === "text" ? TOP_PADDING : 0;
}
