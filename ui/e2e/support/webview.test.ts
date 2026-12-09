// How the arguments of a start reach WebView2: through the environment, and for an elevated test run, which WebView2
// takes no overrides from, through the machine policy, with the debugging port the driver asks for.

import { describe, expect, test } from "vitest";
import { webviewDelivery } from "./webview";

const ARGS = ["--lang=de-DE", "--force-device-scale-factor=1"];

describe("webview arguments", () => {
  test("ui_webview_args_go_through_the_environment_when_not_elevated", () => {
    expect(webviewDelivery(ARGS, { elevated: false, policyAllowed: false, inherited: "--remote-debugging-port=0" })).toEqual({
      env: "--remote-debugging-port=0 --lang=de-DE --force-device-scale-factor=1",
    });
  });

  test("ui_webview_args_go_through_the_machine_policy_when_elevated", () => {
    expect(webviewDelivery(ARGS, { elevated: true, policyAllowed: true, inherited: "--enable-logging" })).toEqual({
      policy: "--remote-debugging-port=0 --enable-logging --lang=de-DE --force-device-scale-factor=1",
    });
  });

  test("ui_webview_elevated_run_without_policy_fails_at_once", () => {
    expect(() => webviewDelivery(ARGS, { elevated: true, policyAllowed: false })).toThrow(/elevated/);
  });
});
