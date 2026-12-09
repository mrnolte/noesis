// Scene „Willkommensfenster“ of the test plan: the welcome window with a recent project, in
// both themes. Each theme starts the app anew with the theme in its profile.

import { afterAll, beforeAll, describe, test } from "vitest";
import { type App, startApp } from "../support/app";
import { sceneStart, shoot, THEMES, themeOf } from "../support/scene";
import { byText, switchTo } from "../support/ui";

for (const theme of THEMES) {
  describe(theme, () => {
    let app: App;
    beforeAll(async () => {
      app = await startApp({ project: null, recent: "acme-mfg", theme: themeOf(theme), ...sceneStart(theme) });
    });
    afterAll(async () => {
      await app?.close();
    });

    test(`scene_welcome_${theme}`, async () => {
      const b = app.browser;
      await switchTo(b, "welcome");
      await byText(b, '[role="list"] [role="listitem"] button', "recent");
      await shoot(b, `welcome-${theme}`);
    });
  });
}
