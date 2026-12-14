// What the page knows of the app: its version, the system (Ctrl or ⌘, Explorer or Finder) and whether it is a
// development build. Asked once when the page starts; until the answer, the system the browser reports and no
// development build.

import { commands, type AppInfo } from "../api/bindings";
import type { Platform } from "./action";

/** The system the browser reports. */
function guessed(): Platform {
  const agent = typeof navigator === "undefined" ? "" : navigator.userAgent;
  if (/Mac/.test(agent)) return "macos";
  if (/Windows/.test(agent)) return "windows";
  return "linux";
}

/** The app this page belongs to. */
export const app: { info: AppInfo } = $state({ info: { version: "", platform: guessed(), developer: false } });

/** Asks the app what it is; until it answers, and if it fails (the caller logs why), the guess stays. */
export async function loadAppInfo(): Promise<void> {
  app.info = await commands.appInfo();
}
