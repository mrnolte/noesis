// Scenes of the project window as screens of 100 % and 150 % draw it, whatever the scale of this one: hairlines, letters
// and rounded sizes differ. Windows only (`support/scale.ts`); on Linux every scene is one of 100 %.

import { expect, test } from "vitest";
import { withApp } from "../../support/app";
import { leaveFocusMode, openEntity, openFromProject } from "../../support/project";
import { drawAtScale } from "../../support/scale";
import { LOOKS, sceneStart, shoot } from "../../support/scene";
import { byText, idle, Key, shortcut, switchTo } from "../../support/ui";
import { say } from "../../support/words";

const SIZE = { width: 1280, height: 800 };

// Each theme and each language once.
for (const look of LOOKS.filter(({ name }) => name === "dark" || name === "light-de")) {
  for (const scale of [100, 150]) {
    test.skipIf(process.platform !== "win32")(`scenes_at_the_scale_${scale}_${look.name}`, async () => {
      await withApp({ project: "acme-mfg", ...sceneStart(look), size: SIZE }, async ({ browser: b }) => {
        await switchTo(b, "main");
        await drawAtScale(b, scale, SIZE);

        await openEntity(b, say("kind-plural-title", { kind: "Class" }), "Machine", look.language === "en" ? "machine" : "Maschine");
        await leaveFocusMode(b);
        await shoot(b, `scaled-entity-view-${look.name}`);

        await openFromProject(b, "mfg.ttl");
        await (await byText(b, '[role="tab"]', "mfg")).click();
        await idle(b);
        await shortcut(b, [Key.Ctrl, Key.Alt, "e"]);
        await b.$(".cm-content").waitForDisplayed({ timeout: 10_000 });
        await shoot(b, `scaled-source-text-${look.name}`);

        await shortcut(b, [Key.Ctrl, Key.Alt, "s"]);
        const page = b.$('[role="dialog"] [data-page="formatting"]');
        await page.waitForDisplayed({ timeout: 10_000 });
        await page.click();
        await b.$('[role="dialog"] [data-key="write.read_back"]').waitForDisplayed({ timeout: 5_000 });
        await shoot(b, `scaled-settings-${look.name}`);
        // The pictures were of this scale to the end.
        expect(Math.round((await b.execute(() => window.devicePixelRatio)) * 100)).toBe(scale);
      });
    });
  }
}
