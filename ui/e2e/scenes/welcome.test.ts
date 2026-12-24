// Scene „Willkommensfenster“ of the test plan: the welcome window with a recent project, in
// both themes and languages. Each starts the app anew with its theme and language in the profile.

import { afterAll, beforeAll, describe, test } from "vitest";
import { type App, startApp } from "../support/app";
import { LOOKS, sceneStart, shoot } from "../support/scene";
import { byText, switchTo } from "../support/ui";

for (const look of LOOKS) {
  describe(look.name, () => {
    let app: App;
    beforeAll(async () => {
      app = await startApp({ project: null, recent: "acme-mfg", ...sceneStart(look) });
    });
    afterAll(async () => {
      await app?.close();
    });

    test(`scene_welcome_${look.name}`, async () => {
      const b = app.browser;
      await switchTo(b, "welcome");
      await byText(b, '[role="list"] [role="listitem"] button', "recent");
      await shoot(b, `welcome-${look.name}`);
    });
  });
}
