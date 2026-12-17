// @vitest-environment node
// The stylesheets the built pages link: a style only one page imports is missing in the others, and the scenes of
// components cannot show that.

import { build } from "vite";
import { beforeAll, expect, it } from "vitest";

const styles = new Map<string, string>();

beforeAll(async () => {
  const result = await build({ logLevel: "error", build: { write: false } });
  if (Array.isArray(result) || !("output" in result)) throw new Error("Expected one web build");
  for (const page of ["index.html", "editor.html", "tool.html"]) {
    const html = result.output.find((file) => file.fileName === page);
    if (html?.type !== "asset") throw new Error(`Missing ${page}`);
    const css = result.output
      .filter((file) => file.fileName.endsWith(".css") && String(html.source).includes(file.fileName))
      .map((file) => (file.type === "asset" ? String(file.source) : ""))
      .join("\n");
    styles.set(page, css);
  }
}, 60_000);

function expectMarks(page: string) {
  expect(styles.get(page)).toContain(".sq-depr");
  expect(styles.get(page)).toContain(".sq-error .fbw");
}

it("the_project_window_loads_diagnostic_styles", () => expectMarks("index.html"));

it("the_editor_window_loads_diagnostic_styles", () => expectMarks("editor.html"));

it("a_tool_window_loads_diagnostic_styles", () => expectMarks("tool.html"));
