// The same underlines, navigation and popup targets in the plain text editor.
import type { Text } from "@codemirror/state";
import type { ProblemMark, TextProblem } from "../api/bindings";
import { join, type Mark } from "../problems/anchors";

/** When only a line is known, mark that line. A file-wide problem takes the first line. */
export function marksOf(doc: Text, problems: TextProblem[]): ProblemMark[] {
  const groups = new Map<string, { from: number; to: number; mark: Mark }>();
  for (const problem of problems) {
    const { from, to } = problem.range ?? doc.line(Math.min(doc.lines, Math.max(1, problem.line ?? 1)));
    if (to > doc.length || from > to) continue;
    const key = `${from}:${to}`;
    groups.set(key, { from, to, mark: join(groups.get(key)?.mark, problem) });
  }
  return [...groups.values()]
    .map(({ from, to, mark }) => ({ from, to, severity: mark.severity, ids: mark.ids }))
    .sort((a, b) => a.from - b.from || a.to - b.to);
}
