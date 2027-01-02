// A Markdown file of the sample project for the scenes: its text, the blocks the core reads from it, its image.

import type { TextBlock, TextRun } from "../lib/api/bindings";
import { foreign } from "../lib/i18n/i18n.svelte";
import { coreMock, made } from "../lib/scene";

const text = (text: string, bold = false, italic = false): TextRun => ({ type: "Text", text, bold, italic });
const link = (text: string, href: string): TextRun => ({ type: "Link", text, href });
const image = (alt: string, src: string): TextRun => ({ type: "Image", alt, src, href: null });
const p = (...runs: TextRun[]): TextBlock => ({ type: "Paragraph", gap: 1, runs });
const heading = (level: number, title: string): TextBlock => ({ type: "Heading", gap: 1, level, anchor: title.toLowerCase().replaceAll(" ", "-"), runs: [text(title)] });

const DRAWING = `<svg xmlns="http://www.w3.org/2000/svg" width="320" height="90" font-family="sans-serif" font-size="14">
<rect width="320" height="90" fill="lavender"/><g fill="steelblue"><rect x="20" y="25" width="70" height="40"/><rect x="125" y="25" width="70" height="40"/><rect x="230" y="25" width="70" height="40"/><path d="M95 43h20v-5l8 7-8 7v-5H95zM200 43h20v-5l8 7-8 7v-5h-20z"/></g>
<g fill="black" text-anchor="middle"><text x="55" y="50">M1</text><text x="160" y="50">M2</text><text x="265" y="50">M3</text></g></svg>`;

const CODE = "ex:Mill a owl:Class .";

/** Each part as written and as read. */
function parts(): [string, TextBlock][] {
  const title = made("Line 2", "Linie 2");
  const machines = made("Machines", "Maschinen");
  const plan = made("Plan", "Plan");
  return [
    [`# ${title}`, heading(1, title)],
    [
      made("The line **mills** and *drills* housings. See the [safety rules](safety-rules.md) before you start.", "Die Linie **fräst** und *bohrt* Gehäuse. Vor dem Start bitte die [Sicherheitsregeln](safety-rules.md) lesen."),
      p(text(made("The line ", "Die Linie ")), text(made("mills", "fräst"), true), text(made(" and ", " und ")), text(made("drills", "bohrt"), false, true), text(made(" housings. See the ", " Gehäuse. Vor dem Start bitte die ")), link(made("safety rules", "Sicherheitsregeln"), "safety-rules.md"), text(made(" before you start.", " lesen."))),
    ],
    [`## ${machines}`, heading(2, machines)],
    [
      made("| Machine | Task | Hours |\n| --- | --- | ---: |\n| M1 | Milling | 1,250 |\n| M2 | Drilling | 980 |", "| Maschine | Aufgabe | Stunden |\n| --- | --- | ---: |\n| M1 | Fräsen | 1.250 |\n| M2 | Bohren | 980 |"),
      {
        type: "Table",
        gap: 1,
        align: ["None", "None", "Right"],
        head: [[text(made("Machine", "Maschine"))], [text(made("Task", "Aufgabe"))], [text(made("Hours", "Stunden"))]],
        rows: [[[text("M1")], [text(made("Milling", "Fräsen"))], [text(made("1,250", "1.250"))]], [[text("M2")], [text(made("Drilling", "Bohren"))], [text("980")]]],
      },
    ],
    [
      made("- Oil the spindle every week.\n- Write down each fault.", "- Die Spindel jede Woche ölen.\n- Jede Störung aufschreiben."),
      { type: "List", start: null, items: [[p(text(made("Oil the spindle every week.", "Die Spindel jede Woche ölen.")))], [p(text(made("Write down each fault.", "Jede Störung aufschreiben.")))]] },
    ],
    [`\`\`\`ttl\n${CODE}\n\`\`\``, { type: "Code", gap: 1, lang: "ttl", text: CODE, highlights: [{ from: 0, to: 7, capture: "type" }, { from: 8, to: 9, capture: "keyword" }, { from: 10, to: 19, capture: "type" }] }],
    [`## ${plan}`, heading(2, plan)],
    [`![${made("Plan of the line", "Plan der Linie")}](plan.svg)`, p(image(made("Plan of the line", "Plan der Linie"), "plan.svg"))],
    [`![${made("Old plan", "Alter Plan")}](old-plan.png)`, p(image(made("Old plan", "Alter Plan"), "old-plan.png"))],
  ];
}

/** The path of the sample file. */
export const MARKDOWN = "docs/line-2.md";

/** The mock of the core with the sample file. */
export function markdownMock(cmd: string, args: Record<string, unknown>): unknown {
  if (cmd === "read_file") return { path: args.path, text: `${parts().map(([written]) => written).join("\n\n")}\n`, hash: "saved" };
  if (cmd === "markdown_file") return parts().map(([, block]) => block);
  if (cmd === "markdown_image") {
    if (args.src === "plan.svg") return `data:image/svg+xml;base64,${btoa(DRAWING)}`;
    throw { code: "NotFound", message: foreign(made("docs/old-plan.png does not exist", "docs/old-plan.png gibt es nicht")), rejection: null, field: null, unsaved: null };
  }
  return coreMock(cmd, args);
}
