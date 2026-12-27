// What the system does with the app and no driver of a web view reaches: its open dialog, and files dragged into a window.

import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { type App, appProcesses } from "./app";
import { say } from "./words";

/** Answers the open dialog the app shows (Windows only): takes the file `file` or the folder `folder`, or cancels it.
 *  Fails unless the dialog belongs to a window of the app, which takes no input meanwhile, and closes. */
export function answerOpenDialog(app: Pick<App, "dir">, answer: { file: string } | { folder: string } | "cancel") {
  const [pid] = appProcesses(app);
  const args = answer === "cancel" ? [] : "file" in answer ? ["-Path", answer.file] : ["-Path", answer.folder, "-Button", say("open-dialog-select-folder")];
  execFileSync(
    "powershell",
    ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(import.meta.dirname, "open-dialog.ps1"), "-ProcessId", String(pid), ...args],
    // Longer than the script waits for any one step, which then says what is missing.
    { encoding: "utf8", timeout: 60_000 },
  );
}

/** Tells the current window what Tauri tells it when the files `paths` are dragged over the middle of `selector` and
 *  let go there. The drag itself is the system's: it follows the pointer of the user, which no test moves. */
export async function dropFiles(browser: WebdriverIO.Browser, paths: string[], selector: string) {
  const failed = await browser.execute(
    async (paths: string[], selector: string) => {
      const tauri = (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: object) => Promise<void>; metadata: { currentWebview: { label: string } } } })
        .__TAURI_INTERNALS__;
      const box = document.querySelector(selector)?.getBoundingClientRect();
      if (!box) return `no ${selector}`;
      // Physical pixels, as the system counts.
      const position = { x: (box.x + box.width / 2) * window.devicePixelRatio, y: (box.y + box.height / 2) * window.devicePixelRatio };
      const target = { kind: "Webview", label: tauri.metadata.currentWebview.label };
      try {
        for (const [event, payload] of [["enter", { paths, position }], ["over", { position }], ["drop", { paths, position }]] as const) {
          await tauri.invoke("plugin:event|emit_to", { target, event: `tauri://drag-${event}`, payload });
        }
        return null;
      } catch (err) {
        return String(err);
      }
    },
    paths,
    selector,
  );
  if (failed !== null) throw new Error(`the files were not dropped: ${failed}`);
}
