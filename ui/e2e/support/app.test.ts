// A start that fails: the app of the test is not left as the current one, and its window is recorded while its session
// lives. The driver, the session and the binaries are of the test.

import { EventEmitter } from "node:events";
import { existsSync } from "node:fs";
import { createServer, Server } from "node:net";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

const steps = vi.hoisted(() => [] as string[]);
const session = vi.hoisted(() => ({ ready: true, exists: true }));
const servers: Server[] = [];
/** The ports of the driver and of the WebDriver of the system, per start. */
const ports = vi.hoisted(() => [] as string[][]);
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
      const of = (name: string) => args[args.indexOf(name) + 1];
      ports.push([of("--port"), of("--native-port")]);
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
const { startApp, withApp } = module;
const { LOOKS, sceneStart } = await import("./scene");

beforeEach(() => {
  steps.length = 0;
  filled.length = 0;
  ports.length = 0;
  Object.assign(session, { ready: true, exists: true });
});
afterEach(() => {
  for (const server of servers.splice(0)) server.close();
});

it("the_driver_and_the_one_behind_it_get_two_ports", async () => {
  // A system that gives a port that was just let go again at once.
  const listen = Server.prototype.listen;
  const taken = new Set<number>();
  const giving = vi.spyOn(Server.prototype, "listen").mockImplementation(function (this: Server, ...args: unknown[]) {
    if (args[0] !== 0) return Reflect.apply(listen, this, args) as Server;
    let port = 47_100;
    while (taken.has(port)) port++;
    taken.add(port);
    this.once("close", () => taken.delete(port));
    return Reflect.apply(listen, this, [port, ...args.slice(1)]) as Server;
  });
  const app = await startApp({ project: null }).finally(() => giving.mockRestore());
  await app.close();
  const [[port, native]] = ports;
  expect(native).not.toBe(port);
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
  // Also what the web says about the ontologies of the corpus itself: a check of it asks no server.
  expect(filled[0]).toContain("https://w3id.org/acme/mfg");
  expect(filled[0]).toContain("https://w3id.org/acme/mfg-de");
  await app.close();
  expect(currentApp()).toBeNull();
  expect(steps).toEqual(["session closed", "driver ended"]);
  expect(existsSync(app.dir)).toBe(false);
});

it("a_test_that_fails_with_an_app_of_its_own_is_recorded_before_the_app_ends", async () => {
  // Said at once: the time limit of the test may end it while its app is recorded or closed.
  const printed = vi.spyOn(console, "error").mockImplementation((text: unknown) => void steps.push(`printed ${String(text).split("\n")[0]}`));
  const failing = withApp({ project: null }, async () => {
    steps.push("used");
    throw new Error("not as expected");
  });
  await expect(failing).rejects.toThrow("not as expected").finally(() => printed.mockRestore());
  expect(steps).toEqual([
    "used",
    "printed Error: not as expected",
    "recorded a_test_that_fails_with_an_app_of_its_own_is_recorded_before_the_app_ends",
    "session closed",
    "driver ended",
  ]);
  steps.length = 0;
  await withApp({ project: null }, async () => void steps.push("used"));
  expect(steps).toEqual(["used", "session closed", "driver ended"]);
  expect(currentApp()).toBeNull();
});

it("an_app_that_does_not_close_hides_no_failure_of_its_test", async () => {
  const stuck = (body: () => void) =>
    withApp({ project: null }, async (app) => {
      const close = app.close;
      app.close = () => close().then(() => Promise.reject(new Error("the folder is in use")));
      body();
    });
  const failing = stuck(() => {
    throw new Error("not as expected");
  });
  await expect(failing).rejects.toThrow("not as expected");
  await expect(stuck(() => undefined)).rejects.toThrow("the folder is in use");
});

/** `current` as it is now. */
function currentApp() {
  return module.current;
}

it("the_scenes_start_without_the_web", () => {
  expect(LOOKS.map((look) => module.settingsOf({ ...sceneStart(look) })).every((text) => /^\[cache\]\noffline = true$/m.test(text))).toBe(true);
});
