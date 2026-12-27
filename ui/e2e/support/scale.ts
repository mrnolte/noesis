// The scale of a screen, set for one window through the driver: WebView2 takes the one of the screen it is on and no
// argument changes that, and the scale of the machine is not ours to change. WebView2 only: the driver of WebKitGTK has
// nothing like it.

type Browser = WebdriverIO.Browser;

/** Draws the current window as on a screen with the scale `percent`, `size` in CSS px, until it closes. */
export async function drawAtScale(browser: Browser, percent: number, size: { width: number; height: number }) {
  const { hostname, port } = browser.options as { hostname: string; port: number };
  const answer = await fetch(`http://${hostname}:${port}/session/${browser.sessionId}/ms/cdp/execute`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ cmd: "Emulation.setDeviceMetricsOverride", params: { ...size, deviceScaleFactor: percent / 100, mobile: false } }),
  });
  if (!answer.ok) throw new Error(`the driver sets no scale: ${await answer.text()}`);
  await browser.waitUntil(
    async () => {
      const [scale, width, height] = await browser.execute(() => [window.devicePixelRatio, window.innerWidth, window.innerHeight]);
      return Math.round(scale * 100) === percent && width === size.width && height === size.height;
    },
    { timeout: 10_000, interval: 50, timeoutMsg: `the window is not drawn at ${percent} %` },
  );
}
