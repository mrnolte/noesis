// Shared quick-fix execution for popups, shortcuts, the Problems tool and notifications.
// The core plans and applies one undoable step; input and multi-component changes ask for confirmation.

import { commands, type Diagnostic, type Message, type QuickFixPreview } from "../api/bindings";
import { call, previewChanged } from "../api/core";
import { untilGoingOn } from "../async/goingon.svelte";
import { msg } from "../i18n/i18n.svelte";
import { irisInPreview, irisInProblems, withNames } from "../names.svelte";
import type { Ticket } from "../async/requests";
import type { Workspace } from "../shell/workspace.svelte";
import type { FixDialog } from "./dialogs";
import type { DialogRequests, QuickfixRequest } from "../shell/dialogs.svelte";
import { openLocation } from "./navigate";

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

/** Asks for the input of fix `index` of `d` and gives what `plan` makes of it. The question stays open, with what was
 *  typed, until `plan` takes an input; `null` for Cancel. */
function askInput<T>(owner: DialogRequests, d: Diagnostic, index: number, plan: (input: string) => Promise<T>): Promise<T | null> {
  const kind = d.fixes[index].kind;
  if (kind.type !== "Input") return Promise.resolve(null);
  return ask<T>(owner, (answer) => ({
    type: "input",
    title: d.fixes[index].title,
    prompt: kind.prompt,
    kind: kind.input,
    initial: kind.initial,
    resolve: async (input) => answer(input === null ? null : await plan(input)),
  }));
}

function askPreview(owner: DialogRequests, title: Message, preview: QuickFixPreview, changed: boolean): Promise<boolean> {
  return ask<boolean>(owner, (resolve) => ({ type: "preview", title, preview, changed, resolve })).then((yes) => yes === true);
}

/**
 * Runs fix `index` of `d`. Returns whether something was done: `false` after Cancel or an error (which is reported).
 * A fix that only jumps (`Navigate`) opens its place; one at a refusal (`AcceptReadBack`) applies the refused change
 * as RDF reads it back. The core applies exactly the change previewed; once the fix does something else, the same fix
 * as the problem has it now is shown before it applies, once. A question that comes after the user went on does not
 * open.
 */
export async function runFix(ws: Workspace, d: Diagnostic, index: number): Promise<boolean> {
  const fix = d.fixes[index];
  if (!fix) return false;
  const session = ws.session;
  const current = () => session.alive && ws.session === session;
  if (!current()) return false;
  try {
    if (fix.kind.type === "Navigate") {
      openLocation(ws, fix.kind.location, d);
      return true;
    }
    if (fix.kind.type === "AcceptReadBack") {
      await call(commands.acceptReadBack(fix.kind.token));
      if (current()) await ws.loadUndo();
      return true;
    }
    let input: string | null = null;
    let { title, key } = fix;
    // The same fix as the problem has it now; `null`, and said, without exactly one.
    const again = async (): Promise<boolean> => {
      const now = (await call(commands.diagnosticsById([d.id]))).filter((x) => x.id === d.id);
      const same = now.length === 1 ? now[0].fixes.filter((f) => f.name === fix.name && f.kind.type === fix.kind.type) : [];
      if (same.length !== 1) {
        if (current()) ws.notify({ kind: "info", text: FIX_GONE });
        return false;
      }
      ({ title, key } = same[0]);
      return current();
    };
    const plan = () => withNames(call(commands.previewQuickFix(d.id, key, input)), irisInPreview);
    // The change, and whether it is another than the one offered; "gone" once the problem has no such fix any more.
    const first = async (): Promise<{ preview: QuickFixPreview; changed: boolean } | "gone"> => {
      try {
        return { preview: await plan(), changed: false };
      } catch (err) {
        if (!current() || !previewChanged(err)) throw err;
        if (!(await again())) return "gone";
        return { preview: await plan(), changed: true };
      }
    };
    let planning: Ticket;
    let planned: Awaited<ReturnType<typeof first>> | null;
    if (fix.kind.type === "Input") {
      planned = await askInput(session.dialogs, d, index, (text) => {
        input = text;
        return first();
      });
      planning = session.dialogs.beginPreview();
    } else {
      [planning, planned] = await session.dialogs.preparePreview(async (ticket) => [ticket, await first()]);
    }
    if (planned === null || planned === "gone" || !current()) return false;
    let { preview } = planned;
    const shownChanged = planned.changed;
    // Input confirms a single-component fix; the planned confirm flag still requires a preview.
    const single = fix.kind.type === "Input" || fix.kind.components <= 1;
    if (shownChanged || !(single && !preview.confirm)) {
      if (!planning.current) return false;
      const accepted = await askPreview(session.dialogs, title, preview, shownChanged);
      if (!accepted || !current()) return false;
    }
    const apply = () => call(commands.applyQuickFix(d.id, key, input, preview.key));
    const free = session.dialogs.current === null;
    // Whether it applied, or the changed fix may be asked about.
    const applied = await session.dialogs.preparePreview(async (ticket): Promise<boolean | null> => {
      try {
        await apply();
        return true;
      } catch (err) {
        // Nothing opens once the user went on or over another question: the error says that nothing changed.
        if (!current() || !previewChanged(err) || !free || !ticket.current) throw err;
        if (!(await again())) return null;
        preview = await plan();
        if (current() && !ticket.current) throw err;
        return current() ? false : null;
      }
    });
    if (applied === null) return false;
    if (!applied) {
      const accepted = await askPreview(session.dialogs, title, preview, true);
      if (!accepted || !current()) return false;
      // Changed once more: the error says so, the user looks again.
      await apply();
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
  const session = ws.session;
  try {
    await call(commands.suppressDiagnostic(d.id, scope));
    if (session.alive) await ws.loadUndo();
    return true;
  } catch (err) {
    if (session.alive) ws.report(err);
    return false;
  }
}

/** Switches the rule of `d` on, with the severity `d` was found with, or off in the project settings; one undoable
 *  step. */
async function switchRule(ws: Workspace, d: Diagnostic, enabled: boolean): Promise<void> {
  const session = ws.session;
  await call(commands.setDiagnosticRule(d.rule, enabled, enabled ? d.severity : null));
  if (session.alive) await ws.loadUndo();
}

/** Switches the rule of `d` off in the project settings: one undoable step, and the notification switches it on
 *  again as it was (another step). */
export async function switchRuleOff(ws: Workspace, d: Diagnostic): Promise<boolean> {
  const session = ws.session;
  try {
    await switchRule(ws, d, false);
    if (!session.alive) return true;
    ws.notify({
      kind: "info",
      text: msg("problems-rule-off", { rule: d.rule }),
      label: msg("button-enable"),
      action: () => {
        if (session.alive) void switchRule(ws, d, true).catch((err) => session.alive && ws.report(err));
      },
    });
    return true;
  } catch (err) {
    if (session.alive) ws.report(err);
    return false;
  }
}

/** How many quick fixes of a problem show at once, in its popup and its menu; the others wait behind „More“. */
export const visibleFixCount = (total: number) => total < 3 ? total : 1;

/** Why Show Quick Fixes does nothing where no problem is marked. */
export const NO_PROBLEMS_HERE = msg("problems-none-here");

/** Why Show Quick Fixes does nothing in the Problems tool window without a selected problem. */
export const NO_PROBLEM_SELECTED = msg("problems-none-selected");

/** What a problem without a fix says: in its menu and popup, and when its first fix is asked for. */
export const NO_QUICK_FIXES = msg("problems-no-fixes");

/** What a problem says that was fixed or went away since it was shown. */
export const PROBLEM_GONE = msg("problems-gone");

/** What a fix says that the problem no longer offers. */
export const FIX_GONE = msg("problems-fix-gone");

/** The ids of the problems the marks `marked` carry (`data-problems`), each once, in order. */
export function problemIds(marked: HTMLElement[]): string[] {
  return [...new Set(marked.flatMap((m) => m.dataset.problems?.split(" ").filter(Boolean) ?? []))];
}

/** The problems `ids` as they are now, with their fixes and the names they show; `null` if the lookup failed, which is reported, or the
 *  project left the window meanwhile. */
export async function problemsNow(ws: Workspace, ids: string[]): Promise<Diagnostic[] | null> {
  const session = ws.session;
  try {
    const found = await withNames(call(commands.diagnosticsById(ids)), irisInProblems);
    return session.alive ? found : null;
  } catch (err) {
    if (session.alive) ws.report(err);
    return null;
  }
}

/** Only an unambiguous fix runs before the user sees the choices. */
export async function applyFirstFixOf(ws: Workspace, diagnostics: Diagnostic[], show: () => void): Promise<void> {
  if (diagnostics.reduce((sum, d) => sum + d.fixes.length, 0) > 1) return show();
  const d = diagnostics.find((x) => x.fixes.length > 0);
  if (d) await runFix(ws, d, 0);
  else ws.notify({ kind: "info", text: NO_QUICK_FIXES });
}

/** Show Quick Fixes on the marks `marked` (of an item or at the caret): their problems with their fixes, pinned by
 *  `pin` at the first mark; nothing without problems. */
export function showFixesAt(marked: HTMLElement[], pin: (element: HTMLElement, ids: string[]) => void): void {
  const ids = problemIds(marked);
  if (ids.length > 0) pin(marked[0], ids);
}

/** The problems `ids` a light bulb stood for, pinned with their fixes at the first of the marks `marked` that carries
 *  one of them; says so if they are gone, and shows nothing where the user has moved on. */
export async function showFixesOf(ws: Workspace, ids: string[], marked: () => HTMLElement[], pin: (element: HTMLElement, ids: string[]) => void): Promise<void> {
  await untilGoingOn(async (ticket) => {
    const found = await problemsNow(ws, ids);
    if (found === null || !ticket.current) return;
    if (found.length === 0) return ws.notify({ kind: "info", text: PROBLEM_GONE });
    pinAt(marked(), ids, pin);
  });
}

/** Pins the problems `ids` at the first of the marks `marked` that carries one of them. */
function pinAt(marked: HTMLElement[], ids: string[], pin: (element: HTMLElement, ids: string[]) => void): void {
  const at = marked.find((mark) => problemIds([mark]).some((id) => ids.includes(id)));
  if (at) pin(at, ids);
}

/** Ask for the current fixes at the marks before deciding whether to show the choices, at the mark there then: they can
 *  be drawn anew meanwhile. Without a fix at `marked`, those at the marks `around` show, if there are any: none of them
 *  runs unseen. */
export async function applyFirstFixAt(
  ws: Workspace,
  marked: () => HTMLElement[],
  pin: (element: HTMLElement, ids: string[]) => void,
  around: () => HTMLElement[] = marked,
): Promise<void> {
  const ids = problemIds(marked());
  if (ids.length === 0) return;
  await untilGoingOn(async (ticket) => {
    const all = problemIds(around());
    const found = await problemsNow(ws, all);
    if (found === null || !ticket.current) return;
    const here = found.filter((d) => ids.includes(d.id));
    if (here.length === 0) return ws.notify({ kind: "info", text: PROBLEM_GONE });
    const show = (shown: string[]) => pinAt(around(), shown, pin);
    const fixable = (d: Diagnostic) => d.fixes.length > 0;
    if (!here.some(fixable) && found.some(fixable)) show(all);
    else await applyFirstFixOf(ws, here, () => show(ids));
  });
}
