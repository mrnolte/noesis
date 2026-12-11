// Shared quick-fix execution for popups, shortcuts, the Problems tool and notifications.
// The core plans and applies one undoable step; input and multi-component changes ask for confirmation.

import { commands, type Diagnostic, type QuickFixPreview, type RichText } from "../api/bindings";
import { call, CoreError } from "../api/core";
import type { MenuEntry } from "../shell/menu";
import type { Workspace } from "../shell/workspace.svelte";
import type { FixDialog } from "./dialogs";
import type { DialogRequests, QuickfixRequest } from "../shell/dialogs.svelte";
import { openLocation } from "./navigate";

/** The text of a message without markup, for titles. */
export function plain(text: RichText): string {
  return text.map((s) => s.value).join("");
}

/** The title of fix `index` of `d`, in Title Case as the core words it. */
function fixTitle(d: Diagnostic, index: number): string {
  const fix = d.fixes[index];
  return fix ? plain(fix.title) : "";
}

/** Each question has one answer and closes by identity. */
function ask<T>(owner: DialogRequests, make: (answer: (value: T | null) => void) => FixDialog): Promise<T | null> {
  return new Promise((resolve) => {
    let answered = false;
    const value = make((answer) => {
      if (answered) return;
      answered = true;
      owner.close(request);
      resolve(answer);
    });
    const request: QuickfixRequest = value.type === "input"
      ? { type: "quickfixInput", value }
      : { type: "quickfixPreview", value };
    owner.replace(request);
  });
}

function askInput(owner: DialogRequests, d: Diagnostic, index: number): Promise<string | null> {
  const kind = d.fixes[index].kind;
  if (kind.type !== "Input") return Promise.resolve(null);
  return ask<string>(owner, (resolve) => ({ type: "input", title: fixTitle(d, index), prompt: kind.prompt, kind: kind.input, initial: kind.initial, resolve }));
}

function askPreview(owner: DialogRequests, title: string, preview: QuickFixPreview, refetch: () => Promise<QuickFixPreview>): Promise<QuickFixPreview | null> {
  return ask<QuickFixPreview>(owner, (resolve) => ({ type: "preview", title, preview, refetch, resolve }));
}

/** Whether the error says the planned revision is out of date: the preview is fetched again. */
function stale(err: unknown): boolean {
  return err instanceof CoreError && (err.error.code === "Conflict" || err.error.code === "Rejected");
}

/**
 * Runs fix `index` of `d`. Returns whether something was done: `false` after Cancel or an error (which is reported).
 * A fix that only jumps (`Navigate`) opens its place; one at a refusal (`AcceptReadBack`) applies the refused change
 * as RDF reads it back.
 */
export async function runFix(ws: Workspace, d: Diagnostic, index: number): Promise<boolean> {
  const fix = d.fixes[index];
  if (!fix) return false;
  const session = ws.session;
  const current = () => session.alive && ws.session === session;
  if (!current()) return false;
  try {
    if (fix.kind.type === "Navigate") {
      openLocation(ws, fix.kind.location, [d.id]);
      return true;
    }
    if (fix.kind.type === "AcceptReadBack") {
      await call(commands.acceptReadBack(fix.kind.token));
      if (current()) await ws.loadUndo();
      return true;
    }
    let input: string | null = null;
    if (fix.kind.type === "Input") {
      input = await askInput(session.dialogs, d, index);
      if (input === null || !current()) return false;
    }
    const plan = () => call(commands.previewQuickFix(d.id, index, input));
    const planning = session.dialogs.beginPreview();
    let preview = await plan();
    if (!current()) return false;
    // Input confirms a single-component fix; the planned confirm flag still requires a preview.
    const single = fix.kind.type === "Input" || fix.kind.components <= 1;
    let confirmed = false;
    if (!(single && !preview.confirm)) {
      if (!planning.current) return false;
      const accepted = await askPreview(session.dialogs, fixTitle(d, index), preview, plan);
      if (accepted === null || !current()) return false;
      preview = accepted;
      confirmed = true;
    }
    const retryQuestion = session.dialogs.current === null ? session.dialogs.beginPreview() : null;
    try {
      await call(commands.applyQuickFix(d.id, index, input, preview.revision));
    } catch (err) {
      // The model moved on between preview and apply: plan again on the newest revision and apply that.
      if (!current()) return false;
      if (!stale(err)) throw err;
      preview = await plan();
      if (!current()) return false;
      if (confirmed || preview.confirm) {
        if (!retryQuestion?.current) return false;
        const accepted = await askPreview(session.dialogs, fixTitle(d, index), preview, plan);
        if (accepted === null || !current()) return false;
        preview = accepted;
      }
      await call(commands.applyQuickFix(d.id, index, input, preview.revision));
    }
    if (current()) await ws.loadUndo();
    return true;
  } catch (err) {
    if (current()) ws.report(err);
    return false;
  }
}

/** Hides `d` at its place or in its file; one undoable step. */
export async function suppress(ws: Workspace, d: Diagnostic, scope: "Here" | "File"): Promise<boolean> {
  try {
    await call(commands.suppressDiagnostic(d.id, scope));
    await ws.loadUndo();
    return true;
  } catch (err) {
    ws.report(err);
    return false;
  }
}

/** Switches the rule of `d` on or off in the project settings; one undoable step. */
async function switchRule(ws: Workspace, d: Diagnostic, enabled: boolean): Promise<void> {
  await call(commands.setDiagnosticRule(d.rule, enabled, null));
  await ws.loadUndo();
}

/** Switches the rule of `d` off in the project settings: one undoable step, and the notification switches it on
 *  again (another step). */
export async function disableRule(ws: Workspace, d: Diagnostic): Promise<boolean> {
  try {
    await switchRule(ws, d, false);
    ws.notify({
      kind: "info",
      text: `Rule ${d.rule} Disabled`,
      label: "Enable",
      action: () => void switchRule(ws, d, true).catch((err) => ws.report(err)),
    });
    return true;
  } catch (err) {
    ws.report(err);
    return false;
  }
}

/** The context menu of problems: the fixes, „Suppress Here“, „Suppress in File“, „Disable Rule“ (only with project
 *  settings to keep them: not for a single file) and „Copy Message“; with several problems a heading for each.
 *  Problems window and source text use the same. */
export function problemMenu(ws: Workspace, diagnostics: Diagnostic[]): MenuEntry[] {
  const out: MenuEntry[] = [];
  const settings = ws.project?.has_settings ?? false;
  for (const d of diagnostics) {
    if (out.length > 0) out.push({ kind: "separator" });
    if (diagnostics.length > 1) out.push({ kind: "heading", label: plain(d.message) });
    const fixes: MenuEntry[] = d.fixes.map((fix, i) => ({ kind: "item", label: plain(fix.title), run: () => void runFix(ws, d, i) }));
    const kept: MenuEntry[] = settings
      ? [
          { kind: "item", label: "Suppress Here", disabled: !d.suppressible, run: () => void suppress(ws, d, "Here") },
          { kind: "item", label: "Suppress in File", run: () => void suppress(ws, d, "File") },
          { kind: "item", label: `Disable Rule ${d.rule}`, run: () => void disableRule(ws, d) },
          { kind: "separator" },
        ]
      : [];
    out.push(
      ...fixes,
      ...(fixes.length > 0 ? [{ kind: "separator" } as MenuEntry] : []),
      ...kept,
      { kind: "item", label: "Copy Message", run: () => void navigator.clipboard?.writeText(plain(d.message)).catch(() => {}) },
    );
  }
  return out;
}
