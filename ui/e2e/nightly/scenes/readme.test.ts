// The picture of the README, in both themes: acme-mfg set up as a team would, with the hierarchy of its classes and the
// view of one class. Drawn at 150 %, so that it stays sharp in the width GitHub shows; Windows only, as the scale is
// (`support/scale.ts`). `just readme-picture` takes it; the files the README shows are the accepted ones
// (`just readme-accepted`).

import { homedir } from "node:os";
import { join } from "node:path";
import { expect, test } from "vitest";
import { ROOT, withApp } from "../../support/app";
import { notTakenOver } from "../../support/compare";
import { leaveFocusMode, openEntity } from "../../support/project";
import { drawAtScale } from "../../support/scale";
import { LOOKS, sceneStart, shoot } from "../../support/scene";
import { byLabel, Key, shortcut, switchTo } from "../../support/ui";
import { say } from "../../support/words";

const SIZE = { width: 1280, height: 800 };
const SCALE = 150;

/** English names whatever the system speaks, and no problems of ontologies of others. */
const PROJECT = `
[project]
name = "ACME Manufacturing"
languages = ["en"]
[rendering]
names = ["rdfs:label@project", "fragment"]
[diagnostics]
exclude = ["imports"]
`;

for (const look of LOOKS.filter(({ language }) => language === "en")) {
  test.skipIf(process.platform !== "win32")(`scene_readme_${look.name}`, async () => {
    // Without the setting `offline`, which the status bar would show.
    await withApp({ project: "acme-mfg", projectSettings: PROJECT, ...sceneStart(look), settings: "", size: SIZE }, async ({ browser: b }) => {
      await switchTo(b, "main");
      await drawAtScale(b, SCALE, SIZE);
      const classes = say("kind-plural-title", { kind: "Class" });
      await openEntity(b, classes, "Machine", "machine");
      await leaveFocusMode(b);
      // Room for the classes and the view; the Project tool window also shows the path of the folder.
      for (const name of [say("tool-project"), say("menu-problems")]) {
        await b.$(`section[aria-label="${name}"]`).moveTo();
        await (await byLabel(b, say("tool-hide", { name }))).click();
      }
      // The whole hierarchy instead of what the filter found, down to the class.
      await b.$(`section[aria-label="${classes}"] .pane-h .t`).click();
      await shortcut(b, [Key.Escape]);
      await (await byLabel(b, say("tree-locate-entity"))).click();
      // The picture is public.
      expect((await b.execute(() => document.body.innerText)).toLowerCase()).not.toContain(homedir().toLowerCase());
      await shoot(b, `readme-${look.name}`);
      expect(notTakenOver(`readme-${look.name}`, `app/${SCALE}`, join(ROOT, ".github", "readme", `${look.name}.png`))).toBeNull();
    });
  });
}
