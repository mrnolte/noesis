// What the tests of the shell scripts share: the right `bash`, and the script of a workflow step.
import { execFileSync } from "node:child_process";
import { join } from "node:path";

/** Git Bash on Windows (the `bash` on PATH there is usually WSL), plain bash elsewhere. */
export function bash() {
  if (process.platform !== "win32") return "bash";
  const exec = execFileSync("git", ["--exec-path"], { encoding: "utf8" }).trim();
  return join(exec, "..", "..", "..", "bin", "bash.exe");
}

/** The `run` script of the step `name` of a workflow, on one line or as a block. */
export function stepScript(workflow, name) {
  const lines = workflow.split(/\r?\n/);
  const start = lines.indexOf(`      - name: ${name}`);
  if (start < 0) throw new Error(`no step "${name}"`);
  const next = lines.findIndex((line, i) => i > start && /^ {0,6}\S/.test(line) && !/^\s*#/.test(line));
  const step = lines.slice(start + 1, next < 0 ? undefined : next);
  const run = step.findIndex((line) => /^ {8}run:/.test(line));
  if (run < 0) throw new Error(`the step "${name}" runs no script`);
  const text = step[run].replace(/^ {8}run:\s*/, "");
  if (text !== "|") return text;
  const block = step.slice(run + 1);
  const end = block.findIndex((line) => line.trim() !== "" && !line.startsWith("          "));
  return block
    .slice(0, end < 0 ? undefined : end)
    .map((line) => line.slice(10))
    .join("\n");
}
