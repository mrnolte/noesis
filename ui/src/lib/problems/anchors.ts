// Match core-provided anchors to displayed tokens and annotation cells.

// Whatever gives an element these classes has their styles, in every window.
import "./squiggles.css";
import type { NestedAnnotation, Row, Severity, TokenDto, ViewProblem } from "../api/bindings";

/** The rule of a deprecated entity's use: its mark is struck through too. */
const DEPRECATED = "owl.deprecated-usage";

/** The class of a mark: information has none. */
type MarkClass = "sq-error" | "sq-warning" | "sq-weak" | null;

/** What marks one element: the class of the worst severity and the diagnostics there. */
export interface Mark {
  severity: Severity;
  cls: MarkClass;
  ids: string[];
  /** Struck through as well. */
  deprecated: boolean;
}

/** An empty path denotes the axiom itself. */
export function typeKey(path: number[] = []): string {
  return path.join(".");
}

/** The marks of one row. */
interface RowMarks {
  /** By index into `row.tokens`. */
  tokens: Map<number, Mark>;
  /** The whole row: a problem without a token of its own. */
  whole: Mark | null;
  /** By IRI: the annotation properties of the row and its nested annotations. */
  iris: Map<string, Mark>;
  /** By lexical form: the annotation values of the row and its nested annotations. */
  literals: Map<string, Mark>;
  /** By annotation path, since two annotations can have the same words. */
  types: Map<string, Mark>;
}

const RANK: Record<Severity, number> = { Error: 0, Warning: 1, WeakWarning: 2, Info: 3 };

export function classOf(severity: Severity): MarkClass {
  switch (severity) {
    case "Error":
      return "sq-error";
    case "Warning":
      return "sq-warning";
    case "WeakWarning":
      return "sq-weak";
    default:
      return null;
  }
}

/** `mark` with `problem` added: the worst severity wins, every id stays. */
export function join(mark: Mark | undefined | null, problem: { id: string; severity: Severity; rule: string }): Mark {
  const deprecated = problem.rule === DEPRECATED;
  if (!mark) return { severity: problem.severity, cls: classOf(problem.severity), ids: [problem.id], deprecated };
  const worse = RANK[problem.severity] < RANK[mark.severity];
  const severity = worse ? problem.severity : mark.severity;
  return {
    severity,
    cls: classOf(severity),
    ids: mark.ids.includes(problem.id) ? mark.ids : [...mark.ids, problem.id],
    deprecated: mark.deprecated || deprecated,
  };
}

/** The class string of a mark for an element: `sq-warning sq-depr`; empty for information and no mark. */
export function classes(mark: Mark | null | undefined): string {
  if (!mark || mark.cls === null) return "";
  return [mark.cls, mark.deprecated ? "sq-depr" : null].filter(Boolean).join(" ");
}

/** The ids of `mark` as the attribute `data-problems` holds them (the popup reads it); `undefined` without. */
export function ids(mark: Mark | null | undefined): string | undefined {
  return mark && mark.ids.length > 0 ? mark.ids.join(" ") : undefined;
}

function nestedCells(list: NestedAnnotation[]): NestedAnnotation[] {
  return list.flatMap((a) => [a, ...nestedCells(a.annotations)]);
}

/** The IRIs and lexical forms a row shows besides its tokens: the annotation and its nested annotations. */
function shown(row: Row) {
  const iris = new Set<string>();
  const literals = new Set<string>();
  const cells = [row.annotation, ...nestedCells(row.annotations).map((a) => a.cell)];
  for (const cell of cells) {
    if (!cell) continue;
    if (cell.property.type === "Entity" || cell.property.type === "Iri") iris.add(cell.property.iri);
    literals.add(cell.value.text);
  }
  return { iris, literals };
}

/**
 * The marks of `row` for the problems of its view: the tokens of an IRI the problem names, the literal of that
 * lexical form (also in nested annotations), else the whole row.
 */
export function marksForRow(row: Row, problems: ViewProblem[]): RowMarks {
  const out: RowMarks = { tokens: new Map(), whole: null, iris: new Map(), literals: new Map(), types: new Map() };
  const own = shown(row);
  for (const problem of problems) {
    const anchor = problem.anchor;
    if (anchor.type !== "Row") continue;
    if (anchor.axiom.doc !== row.id.doc || anchor.axiom.key !== row.id.key) continue;
    if (problem.value_type_path) {
      const key = typeKey(problem.value_type_path);
      out.types.set(key, join(out.types.get(key), problem));
      continue;
    }
    let placed = false;
    if (anchor.iri !== null) {
      row.tokens.forEach((token: TokenDto, i) => {
        if ((token.type === "Entity" || token.type === "Iri") && token.iri === anchor.iri) {
          out.tokens.set(i, join(out.tokens.get(i), problem));
          placed = true;
        }
      });
      if (own.iris.has(anchor.iri)) {
        out.iris.set(anchor.iri, join(out.iris.get(anchor.iri), problem));
        placed = true;
      }
    }
    if (anchor.literal !== null) {
      row.tokens.forEach((token: TokenDto, i) => {
        if (token.type === "Literal" && token.value === anchor.literal) {
          out.tokens.set(i, join(out.tokens.get(i), problem));
          placed = true;
        }
      });
      if (own.literals.has(anchor.literal)) {
        out.literals.set(anchor.literal, join(out.literals.get(anchor.literal), problem));
        placed = true;
      }
    }
    if (!placed) out.whole = join(out.whole, problem);
  }
  return out;
}

/** The ids of all problems of a row, for the popup of the whole row (Alt+Enter). */
export function allIds(marks: RowMarks): string[] {
  const found = new Set<string>();
  const add = (m: Mark | null | undefined) => m?.ids.forEach((id) => found.add(id));
  add(marks.whole);
  marks.tokens.forEach(add);
  marks.iris.forEach(add);
  marks.literals.forEach(add);
  marks.types.forEach(add);
  return [...found];
}
