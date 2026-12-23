// A start that fails: the app of the test is not left as the current one, and its window is recorded while its session
// lives. The driver, the session and the binaries are of the test.

import { EventEmitter } from "node:events";
import { existsSync } from "node:fs";
import { createServer, type Server } from "node:net";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

const steps = vi.hoisted(() => [] as string[]);
const session = vi.hoisted(() => ({ ready: true, exists: true }));
const servers: Server[] = [];
/** The arguments of the program that fills the web cache, per start. */
const filled = vi.hoisted(() => [] as string[][]);

// Each with its default export: the module under test reads its named imports from there.
vi.mock("node:child_process", async (original) => {
  const mocked = {
    ...(await original<typeof import("node:child_process")>()),
    execFileSync: (file: string, args: string[]) => {
      if (/fill-web-cache/.test(file)) filled.push(args);
      return file === "where" && args[0] === "git" ? "C:\\git\\cmd\\git.exe" : "driver";
    },
    // The driver listens on its port and has no process to end.
    spawn: (_file: string, args: string[]) => {
      const server = createServer();
      server.listen(Number(args[args.indexOf("--port") + 1]), "127.0.0.1");
      servers.push(server);
      return Object.assign(new EventEmitter(), { kill: () => steps.push("driver ended") });
    },
  };
  return { ...mocked, default: mocked };
});
vi.mock("node:fs", async (original) => {
  const fs = await original<typeof import("node:fs")>();
  const built = /[\\/](target[\\/]debug|corpus[\\/]fetched)[\\/]|bash\.exe$|tauri-driver/;
  const mocked = { ...fs, existsSync: (path: string) => built.test(String(path)) || fs.existsSync(path) };
  return { ...mocked, default: mocked };
});
vi.mock("./webview", () => ({ elevated: () => false, POLICY_SWITCH: "X", webviewDelivery: () => ({ env: "" }), writePolicy: () => undefined }));
vi.mock("webdriverio", () => ({
  remote: async () => {
    if (!session.exists) throw new Error("no session");
    return {
      $: () => ({ waitForDisplayed: async () => undefined }),
      deleteSession: async () => void steps.push("session closed"),
    };
  },
}));
vi.mock("./ui", () => ({
  switchTo: async () => {
    if (!session.ready) throw new Error("no window welcome");
  },
  idle: async () => undefined,
}));
vi.mock("./failure-record", () => ({
  recordFailure: async (_dir: string, name: string) => {
    steps.push(`recorded ${name.replace(/noesis-ui-.*/, "…")}`);
    return [];
  },
}));

const module = await import("./app");
const { startApp } = module;

beforeEach(() => {
  steps.length = 0;
  filled.length = 0;
  Object.assign(session, { ready: true, exists: true });
});
afterEach(() => {
  for (const server of servers.splice(0)) server.close();
});

it("a_window_that_does_not_get_ready_is_recorded_before_its_app_ends", async () => {
  session.ready = false;
  await expect(startApp({ project: null })).rejects.toThrow(/cannot start the app: Error: no window welcome/);
  expect(steps).toEqual(["recorded start-…", "session closed", "driver ended"]);
  // The hook of the next failed test would otherwise ask the app that is gone.
  expect(currentApp()).toBeNull();
});

it("a_start_without_a_session_has_nothing_to_record", async () => {
  session.exists = false;
  await expect(startApp({ project: null })).rejects.toThrow(/no session/);
  expect(steps).toEqual(["driver ended"]);
  expect(currentApp()).toBeNull();
});

it("a_started_app_is_the_current_one_until_it_is_closed", async () => {
  const app = await startApp({ project: null });
  expect(currentApp()).toBe(app);
  // The web cache of its own profile is filled before the start.
  expect(filled).toHaveLength(1);
  expect(filled[0][0].startsWith(app.dir)).toBe(true);
  expect(filled[0]).toContain("http://www.w3.org/ns/prov-o");
  await app.close();
  expect(currentApp()).toBeNull();
  expect(steps).toEqual(["session closed", "driver ended"]);
  expect(existsSync(app.dir)).toBe(false);
});

/** `current` as it is now. */
function currentApp() {
  return module.current;
}
