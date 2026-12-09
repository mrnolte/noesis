// The arguments of the app's WebView2 for a start. WebView2 takes them from `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`,
// but ignores that variable when its host runs elevated (the Windows runner of CI): there only the machine policy
// counts, and the debugging port `msedgedriver` asks for through the same variable has to go there too. The user data
// folder the driver sets is still taken, so the driver finds the port in it.

import { execFileSync } from "node:child_process";

/** The machine policy WebView2 reads its arguments from, one value per executable name. */
const POLICY_KEY = "HKLM\\SOFTWARE\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments";

/** The environment variable that allows writing the machine policy (the CI runner, a machine of its own). */
export const POLICY_SWITCH = "NOESIS_WEBVIEW2_POLICY";

/** How the arguments reach WebView2: the value of the environment variable, or of the machine policy. */
type Delivery = { env: string } | { policy: string };

/** The way for `args` given the state of the run. `inherited` is the variable's value already in the environment.
 *  Throws for an elevated run that may not write the policy: WebView2 would start without the debugging port, and
 *  the driver would only give up after minutes. */
export function webviewDelivery(
  args: string[],
  run: { elevated: boolean; policyAllowed: boolean; inherited?: string },
): Delivery {
  if (!run.elevated) return { env: [run.inherited, ...args].filter(Boolean).join(" ") };
  if (!run.policyAllowed) {
    throw new Error(
      `the UI tests run elevated, and WebView2 ignores WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS then; ` +
        `start them unelevated, or set ${POLICY_SWITCH}=1 to write the machine policy ${POLICY_KEY} (meant for CI)`,
    );
  }
  return { policy: ["--remote-debugging-port=0", run.inherited, ...args].filter(Boolean).join(" ") };
}

let elevatedRun: boolean | undefined;

/** Whether this process runs elevated: `fltmc` needs administrator rights. */
export function elevated(): boolean {
  if (elevatedRun === undefined) {
    try {
      execFileSync("fltmc", [], { stdio: "ignore" });
      elevatedRun = true;
    } catch {
      elevatedRun = false;
    }
  }
  return elevatedRun;
}

/** Writes `value` as the arguments of WebView2 in the executable `exe` (a file name such as `app.exe`). The value
 *  stays after the run, and every start writes its own: meant for a machine of its own such as the CI runner. */
export function writePolicy(exe: string, value: string) {
  execFileSync("reg", ["add", POLICY_KEY, "/v", exe, "/t", "REG_SZ", "/d", value, "/f"], { stdio: "ignore" });
}
