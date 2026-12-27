// Column resizing: the header rows have a splitter at the right of each column; this module maps its way and the stored
// widths to table/annotation geometry. Workspace keeps the widths per window.

/** The key of the property column of annotations in `Workspace.columns`. */
export const PROPERTY_COLUMN = "annotations:property";
/** The key of the value type column of annotations. */
export const TYPE_COLUMN = "annotations:type";
/** How much narrower the property column of a nested annotation is per level: its indent. */
const NEST_STEP = 24;

/** Takes hold of `splitter` in the header cell of a column: `set` gets the new width of the column, at least `min`. */
export function resizeColumn(splitter: HTMLElement, min: number, set: (width: number) => void): (px: number) => void {
  const from = (splitter.parentElement as HTMLElement).offsetWidth;
  return (px) => set(Math.round(Math.max(min, from + px)));
}

/** The CSS variables of the annotation columns for the cells of a view: the property column at each nesting level
 *  (`--prop-col`, `--prop-col-1` …) and the value type column (`--type-w`), from the widths the user set; the value
 *  type column otherwise as its group needs (`computed`). */
export function annotationColumns(widths: Record<string, number>, computed: number | null): Record<string, string> {
  const out: Record<string, string> = {};
  const property = widths[PROPERTY_COLUMN];
  if (typeof property === "number") {
    out["--prop-col"] = `${property}px`;
    for (let d = 1; d <= 3; d++) out[`--prop-col-${d}`] = `${Math.max(40, property - NEST_STEP * d)}px`;
  }
  if (computed !== null) {
    const type = widths[TYPE_COLUMN];
    out["--type-w"] = `${typeof type === "number" ? type : computed}px`;
  }
  return out;
}
