// Starts the built app for a flow: a temporary folder with a copy of a corpus project and
// a profile (`--profile`), `tauri-driver` in front of the WebDriver of the system, and a WebdriverIO session. The
// repository never changes; the folder goes away with `close`.

import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { type AddressInfo, createServer, type Server, Socket } from "node:net";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { expect } from "vitest";
import { remote } from "webdriverio";
import { outputDir } from "./compare";
import { recordFailure } from "./failure-record";
import { newestLog } from "./startlog";
import { idle, switchTo, until } from "./ui";
import { say, speaks } from "./words";
import { elevated, POLICY_SWITCH, webviewDelivery, writePolicy } from "./webview";

/** The root of the repository. */
export const ROOT = resolve(import.meta.dirname, "../../..");

/** The corpus projects a flow may start with. */
type Corpus = "acme-mfg" | "pizza";

interface StartOptions {
  /** The corpus project to copy and open; `null` starts without a project (welcome window). */
  project: Corpus | null;
  /** The settings of the copied project (`.noesis/settings.toml`, TOML); without them the defaults apply. */
  projectSettings?: string;
  /** Opens this file of the copied project (relative to it) instead of its folder: a project of one file. Needs
   *  `project`. */
  file?: string;
  /** Without `project`: starts with this project below the folder, which is not there, so that opening it fails. */
  missing?: string;
  /** The inner size of the project windows. */
  size?: { width: number; height: number };
  /** More arguments for the WebView (WebView2 only), e.g. for the scenes. */
  browserArgs?: string[];
  /** A corpus project copied like `project` and listed as a recent project of the profile (the welcome window). */
  recent?: Corpus;
  /** The color theme kept in the profile (`user.json`); without it the app follows the system. */
  theme?: "Dark" | "Light";
  /** The user settings of the profile (`settings.toml`, TOML) besides the language; without them the defaults apply. */
  settings?: string;
  /** The language of the user interface (`appearance.language`), English without one: the flows look for English words,
   *  while the system is German (`driverEnv`). */
  language?: "system" | "en" | "de";
  /** A copy of the folder of an app that ended: starts again on what it left, its project and its profile. Needs `dir`,
   *  the folder of that app, as the profile keeps whole paths. */
  again?: string;
  /** A fixed folder in place of a fresh temporary one, emptied first: the scenes, whose pictures show paths. */
  dir?: string;
}

/** A running app. */
export interface App {
  browser: WebdriverIO.Browser;
  /** The temporary folder: `project/` (the copy) and `profile/`. */
  dir: string;
  /** The copied project folder, if any. */
  project: string | null;
  /** The copied recent project (`recent`), if any. */
  recent: string | null;
  close(): Promise<void>;
}

const windows = process.platform === "win32";

/** The binary `name` of `just build`. */
function binary(name: string): string {
  const path = join(ROOT, "target", "debug", windows ? `${name}.exe` : name);
  if (!existsSync(path)) throw new Error(`no ${name} at ${path}; run \`just ui-flows\` (builds UI and binaries)`);
  return path;
}

/** The WebDriver of the system (`ci/webdriver.sh`), loaded on first use. With `NOESIS_DRIVER_LOG` (a file) on Windows,
 *  a script in front of it that has `msedgedriver` write everything it does there: `tauri-driver` starts the driver
 *  without a log of its own. */
function nativeDriver(): string {
  const bash = windows ? gitBash() : "bash";
  const driver = execFileSync(bash, [join(ROOT, "ci", "webdriver.sh")], { encoding: "utf8" }).trim();
  const log = process.env.NOESIS_DRIVER_LOG;
  if (!windows || !log) return driver;
  const script = join(ROOT, "target", "webdriver", "msedgedriver-logged.cmd");
  mkdirSync(dirname(resolve(log)), { recursive: true });
  const text = `@echo off\r\n"${driver}" %* --verbose --append-log --log-path="${resolve(log)}"\r\n`;
  // Written only when it changes: `cmd` reads a script again while it runs it.
  if (!existsSync(script) || readFileSync(script, "utf8") !== text) writeFileSync(script, text);
  return script;
}

/** Git's bash on Windows (the `bash` on the PATH is often WSL's). */
function gitBash(): string {
  // `git` is `<git>/cmd/git.exe` or `<git>/mingw64/bin/git.exe`.
  let dir = execFileSync("where", ["git"], { encoding: "utf8" }).split(/\r?\n/)[0].trim();
  for (let up = 0; up < 4; up++) {
    dir = join(dir, "..");
    const bash = join(dir, "bin", "bash.exe");
    if (existsSync(bash)) return bash;
  }
  throw new Error("no Git bash found next to git");
}

/** `tauri-driver`: on the PATH (CI installs it into a cached folder there), else from `cargo install` (Justfile,
 *  `webdriver`). */
function tauriDriver(): string {
  try {
    const found = execFileSync(windows ? "where" : "which", ["tauri-driver"], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] })
      .split(/\r?\n/)[0]
      .trim();
    if (found) return found;
  } catch {
    // Not on the PATH.
  }
  const home = process.env.CARGO_HOME ?? join(process.env.USERPROFILE ?? process.env.HOME ?? "", ".cargo");
  const path = join(home, "bin", windows ? "tauri-driver.exe" : "tauri-driver");
  if (!existsSync(path)) throw new Error(`no tauri-driver at ${path}; run \`just webdriver\``);
  return path;
}

/** Two free ports. Both are held until both are known: a system may give one that was let go again at once. */
async function freePorts(): Promise<[number, number]> {
  const held = await Promise.all([1, 2].map(() => new Promise<Server>((done, fail) => {
    const server = createServer();
    server.once("error", fail);
    server.listen(0, "127.0.0.1", () => done(server));
  })));
  const [port, other] = held.map((server) => (server.address() as AddressInfo).port);
  await Promise.all(held.map((server) => new Promise((done) => server.close(done))));
  return [port, other];
}

async function waitForPort(port: number, ms: number): Promise<void> {
  const until = Date.now() + ms;
  while (Date.now() < until) {
    const open = await new Promise<boolean>((done) => {
      const socket = new Socket();
      socket.once("connect", () => (socket.destroy(), done(true)));
      socket.once("error", () => (socket.destroy(), done(false)));
      socket.connect(port, "127.0.0.1");
    });
    if (open) return;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error(`tauri-driver did not listen on ${port}`);
}

/** The last `lines` lines of the app's newest log file in the profile below `dir`, for a failure's message. */
export function appLog(dir: string, lines = 60): string {
  try {
    const { path, text } = newestLog(dir);
    return `app log (${path}), last ${lines} lines:\n${text.split("\n").slice(-lines).join("\n")}`;
  } catch (err) {
    return `app log: none (${String(err).split("\n")[0]})`;
  }
}

/** The app started last and not closed yet: a failed test takes a picture of it (`failures.ts`). */
export let current: App | null = null;

/** On Linux the app processes still running (an app that outlived its session would compete with the next). */
function processes(): string {
  if (process.platform !== "linux") return "";
  try {
    const all = execFileSync("ps", ["-eo", "pid,pgid,etime,args"], { encoding: "utf8" });
    const apps = all.split("\n").filter((line) => /target\/debug\/app\b|WebKitWebDriver|tauri-driver/.test(line));
    return `processes:\n${apps.join("\n")}\n`;
  } catch {
    return "";
  }
}

/** The answer of `asked`, or a failure after `ms`: an app that hangs answers nothing, and the driver would wait and ask
 *  again for minutes, longer than the time limit of the test. */
export async function within<T>(ms: number, asked: Promise<T>): Promise<T> {
  let bound: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<never>((_, fail) => {
    bound = setTimeout(() => fail(new Error(`no answer within ${ms / 1000} s`)), ms);
  });
  return Promise.race([asked, late]).finally(() => clearTimeout(bound));
}

/** The process ids of the app started with the folder of `app`, however many windows it has left; never another Noesis. */
export function appProcesses(app: Pick<App, "dir">): number[] {
  // The profile below the folder is on the command line of the app; the WebView's processes go by another name.
  const lines = windows
    ? execFileSync(
        "powershell",
        ["-NoProfile", "-Command", "Get-CimInstance Win32_Process -Filter \"Name='app.exe'\" | ForEach-Object { \"$($_.ProcessId) $($_.CommandLine)\" }"],
        { encoding: "utf8" },
      )
    : execFileSync("ps", ["-ww", "-eo", "pid=,args="], { encoding: "utf8" });
  return lines
    .split(/\r?\n/)
    // msedgedriver puts quotes around the values.
    .map((line) => line.replaceAll('"', ""))
    .filter((line) => line.includes(`--profile=${join(app.dir, "profile")}`) && line.includes(join("target", "debug", "app")))
    .map((line) => Number.parseInt(line, 10));
}

/** Gives the focus to the project window of `app` from its editor window, the current and only other one, as the system
 *  gives it. */
export async function focusProjectWindow(app: Pick<App, "browser" | "dir">) {
  if (process.env.NOESIS_OWN_DESKTOP === "1") {
    const [pid] = appProcesses(app);
    execFileSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(import.meta.dirname, "activate-other.ps1"), String(pid)]);
    return;
  }
  await app.browser.execute(() => {
    const { invoke } = (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: object) => Promise<void> } }).__TAURI_INTERNALS__;
    void invoke("plugin:window|set_focus", { label: "main" });
  });
}

/** Leaves a picture of the window `app` shows and a note as `name` in `target/ui-scenes/<os>/failures/`, while its session
 *  lives; says on the console what it could not get. */
export async function recordApp(app: Pick<App, "browser" | "dir">, name: string) {
  const missing = await recordFailure(outputDir("failures"), name.replace(/[^\w-]+/g, "_"), {
    screenshot: () => within(10_000, app.browser.takeScreenshot()),
    url: () => within(10_000, app.browser.getUrl()),
    tasks: async () => String((await within(10_000, app.browser.$(`button[title="${say("status-running")}"]`).getProperty("innerText"))) ?? ""),
    local: () => `${processes()}${appLog(app.dir)}`,
  }).catch((err: unknown) => [`all (${String(err).split("\n")[0]})`]);
  if (missing.length > 0) console.log(`failure recorded without ${missing.join("; ")}`);
}

/** The ontologies acme-mfg imports from the web, with the corpus files that hold them. */
const FROM_THE_WEB = [
  ["http://www.w3.org/2006/time", "time.ttl"],
  ["http://www.w3.org/ns/prov-o", "prov-o.ttl"],
] as const;

/** The ontologies of acme-mfg, which is made up: the web has nothing at their IRIs. */
const NOT_ON_THE_WEB = ["https://w3id.org/acme/mfg", "https://w3id.org/acme/mfg-de"];

/** Fills the web cache of the profile below `dir` with what the corpus projects import from the web and what it answers
 *  at the IRIs of acme-mfg, so that no start asks the network or depends on what an earlier one loaded. */
function fillWebCache(dir: string) {
  const files = FROM_THE_WEB.flatMap(([address, name]) => {
    const file = join(ROOT, "corpus", "fetched", "web", name);
    if (!existsSync(file)) throw new Error(`no ${file}; run \`just fetch\``);
    return [address, "text/turtle", file];
  });
  const nothing = join(dir, "profile", "nothing.txt");
  writeFileSync(nothing, "nothing here");
  files.push(...NOT_ON_THE_WEB.flatMap((address) => [address, "text/plain", nothing]));
  execFileSync(binary("fill-web-cache"), [join(dir, "profile", "cache"), ...files], { stdio: ["ignore", "ignore", "inherit"] });
}

/** The text of the user settings `options` ask for. */
export function settingsOf(options: Pick<StartOptions, "settings" | "language">): string {
  // Dotted, before every table: settings of a flow may have an `[appearance]` table only without this key.
  return `appearance.language = "${options.language ?? "en"}"\n${options.settings ?? ""}`;
}

/** Starts the app as `options` say. */
export async function startApp(options: StartOptions): Promise<App> {
  let dir: string;
  if (options.dir) {
    dir = options.dir;
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    mkdirSync(dir, { recursive: true });
  } else {
    dir = mkdtempSync(join(tmpdir(), "noesis-ui-"));
  }
  const project = options.project ? join(dir, "project") : null;
  if (options.again) cpSync(options.again, dir, { recursive: true });
  else if (options.project && project) {
    // Without the UI state a local run of the app left in the corpus (`.noesis/workspace.json`, ignored by git):
    // every flow starts from the default layout.
    cpSync(join(ROOT, "corpus", options.project), project, {
      recursive: true,
      filter: (source) => !/[\\/]\.noesis[\\/]workspace\.json$/.test(source),
    });
    if (options.projectSettings) writeFileSync(join(project, ".noesis", "settings.toml"), options.projectSettings);
  }
  if (options.recent) {
    cpSync(join(ROOT, "corpus", options.recent), join(dir, "recent"), {
      recursive: true,
      filter: (source) => !/[\\/]\.noesis[\\/]workspace\.json$/.test(source),
    });
  }
  if (options.recent || options.theme) {
    // `user.json` of the app's data folder (`app/src/state.rs`): the project opened before, the theme.
    const user: Record<string, unknown> = {};
    if (options.recent) user.projects = [{ path: join(dir, "recent"), folder: true, opened_ms: Date.now() }];
    if (options.theme) user.theme = options.theme;
    mkdirSync(join(dir, "profile", "data"), { recursive: true });
    writeFileSync(join(dir, "profile", "data", "user.json"), JSON.stringify(user));
  }
  mkdirSync(join(dir, "profile"), { recursive: true });
  if (!options.again) writeFileSync(join(dir, "profile", "settings.toml"), settingsOf(options));
  // The system speaks German (`driverEnv`).
  speaks(options.language === undefined || options.language === "en" ? "en" : "de");
  try {
    if (!options.again) fillWebCache(dir);
  } catch (err) {
    rmSync(dir, { recursive: true, force: true });
    throw err;
  }
  const size = options.size ?? { width: 1280, height: 800 };
  // Values after `=`: msedgedriver puts `--` before every argument without one.
  const args = [`--profile=${join(dir, "profile")}`, `--window-size=${size.width}x${size.height}`];
  if (options.file && !project) throw new Error("`file` needs `project`");
  if (options.missing) args.push(`--project=${join(dir, options.missing)}`);
  if (project) args.push(`--project=${options.file ? join(project, options.file) : project}`);

  const [port, nativePort] = await freePorts();
  const driver: ChildProcess = spawn(
    tauriDriver(),
    ["--port", String(port), "--native-port", String(nativePort), "--native-driver", nativeDriver()],
    // A process group of its own (not on Windows): closing ends the driver, WebKitWebDriver and the app together;
    // killing `tauri-driver` alone left the app running on Linux, beside the next one.
    { stdio: ["ignore", "ignore", "pipe"], env: driverEnv(options), detached: !windows },
  );
  let stderr = "";
  driver.stderr?.on("data", (chunk) => (stderr += String(chunk)));
  const close = async (browser?: WebdriverIO.Browser) => {
    try {
      if (browser) await within(20_000, browser.deleteSession());
    } catch {
      // The app may be gone already.
    }
    if (current?.browser === browser) current = null;
    if (!windows && driver.pid !== undefined) {
      try {
        process.kill(-driver.pid, "SIGKILL");
      } catch {
        // Gone already.
      }
    } else if (windows && driver.pid !== undefined) {
      // The whole tree: the driver, `msedgedriver` (and a script in front of it) and the app.
      try {
        execFileSync("taskkill", ["/PID", String(driver.pid), "/T", "/F"], { stdio: "ignore" });
      } catch {
        // Gone already.
      }
    } else {
      driver.kill();
    }
    await new Promise((r) => setTimeout(r, 300));
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  };
  let browser: WebdriverIO.Browser | undefined;
  try {
    await waitForPort(port, 15_000);
    // The session starts within a bound of its own: with its retries a hanging start would outlast the hook's time
    // limit, and the failure would come without the driver's output and the app's log.
    let bound: ReturnType<typeof setTimeout> | undefined;
    const session = await Promise.race([
      remote({
        hostname: "127.0.0.1",
        port,
        logLevel: "silent",
        // `$` takes the first match, as `querySelector` does; the helpers narrow selectors where it matters.
        strictSelectors: false,
        connectionRetryTimeout: 120_000,
        capabilities: { "tauri:options": { application: binary("app"), args } } as WebdriverIO.Capabilities,
      }),
      new Promise<never>((_, fail) => {
        bound = setTimeout(() => fail(new Error("no WebDriver session within 150 s")), 150_000);
      }),
    ]).finally(() => clearTimeout(bound));
    browser = session;
    const app: App = {
      browser: session,
      dir,
      project,
      recent: options.recent ? join(dir, "recent") : null,
      close: () => close(session),
    };
    current = app;
    await ready(session, project !== null);
    return app;
  } catch (err) {
    // What the window that did not get ready shows, before it and its folder go: the hook of a failed test comes too
    // late, and after a failed `beforeAll` not at all.
    if (browser) await recordApp({ browser, dir }, `start-${basename(dir)}`);
    // The app's log goes with the folder: its last lines first (what the checks were waiting for).
    const log = appLog(dir);
    await close(browser);
    throw new Error(`cannot start the app: ${String(err)}\n${stderr}\n${log}`);
  }
}

/** Runs the body `use` of a test with an app of its own, and closes the app. If it fails, the app is recorded before: the
 *  hook of a failed test (`failures.ts`) comes after the test and would find it closed. */
export async function withApp(options: StartOptions, use: (app: App) => Promise<void>): Promise<void> {
  const app = await startApp(options);
  try {
    await use(app);
  } catch (err) {
    // Said at once: the time limit of the test may end it while its app is recorded or closed.
    console.error(err instanceof Error ? (err.stack ?? String(err)) : err);
    await recordApp(app, expect.getState().currentTestName ?? "test");
    // The failure of the test counts, not one of closing.
    await app.close().catch((closing) => console.warn(`cannot close the app: ${String(closing)}`));
    throw err;
  }
  await app.close();
}

/** Waits until the first window is up: the project window with its tool windows and no task running any more (the
 *  first checks), else the welcome window. */
async function ready(browser: WebdriverIO.Browser, withProject: boolean) {
  await switchTo(browser, withProject ? "main" : "welcome", { ms: 60_000 });
  const marker = withProject ? '[role="tree"]' : `[role="dialog"][aria-label="${say("welcome")}"]`;
  await until(browser, () => browser.$(marker).isDisplayed(), `the first window shows ${marker}`, 60_000);
  if (withProject) await idle(browser);
}

/** The environment of the driver, which the app inherits (on Windows elevated, the WebView's arguments go into the
 *  machine policy instead, `webview.ts`): fixed scale, no throttling of hidden windows, and German as the language of
 *  the system (`navigator.languages`) on every machine, also on an English CI runner. So what flows and scenes say of
 *  names holds everywhere: acme-mfg shows its English labels („machine“) in English and its German ones („Maschine“)
 *  in German, and the language of the interface counts before another one of the system. */
function driverEnv(options: StartOptions): NodeJS.ProcessEnv {
  const env = { ...process.env };
  if (windows) {
    const args = ["--lang=de-DE", "--disable-background-timer-throttling", "--disable-renderer-backgrounding", ...(options.browserArgs ?? [])];
    const delivery = webviewDelivery(args, {
      elevated: elevated(),
      policyAllowed: env[POLICY_SWITCH] === "1",
      inherited: env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS,
    });
    if ("env" in delivery) env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = delivery.env;
    else writePolicy(basename(binary("app")), delivery.policy);
  } else {
    env.GDK_SCALE = "1";
    // WebKitGTK takes `navigator.languages` from these.
    env.LANGUAGE = "de_DE:de";
    env.LANG = "de_DE.UTF-8";
    delete env.LC_ALL;
  }
  return env;
}
