// The comparison of the app scenes: a border moved by one pixel fails the comparison, even
// with anti-aliasing left out and at the low contrast of the dark theme's islands; identical pictures match.

import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { PNG } from "pngjs";
import { afterEach, describe, expect, test } from "vitest";
import { compare, diff, notTakenOver, OS, outputDir, TOLERANCE } from "./compare";
import { type Mode, mode, treatment } from "./mode";

const WIDTH = 1280;
const HEIGHT = 800;

/** A picture of `background` with a vertical line of `line` at `x`. */
function withBorder(x: number, background: number[], line: number[]): PNG {
  const png = new PNG({ width: WIDTH, height: HEIGHT });
  for (let y = 0; y < HEIGHT; y++) {
    for (let col = 0; col < WIDTH; col++) {
      const i = (y * WIDTH + col) * 4;
      const [r, g, b] = col === x ? line : background;
      png.data[i] = r;
      png.data[i + 1] = g;
      png.data[i + 2] = b;
      png.data[i + 3] = 255;
    }
  }
  return png;
}

// The island and the environment of the dark theme, the lowest contrast of a border in the app.
const ISLAND = [0x19, 0x1a, 0x1c];
const ENVIRONMENT = [0x26, 0x28, 0x2c];

describe("compare", () => {
  test("ui_scene_detects_shifted_border", () => {
    const result = diff(withBorder(400, ISLAND, ENVIRONMENT), withBorder(401, ISLAND, ENVIRONMENT));
    // The old and the new column: twice the height.
    expect(result.mismatched).toBe(2 * HEIGHT);
    expect(result.mismatched).toBeGreaterThan(TOLERANCE);
  });

  test("ui_scene_identical_pictures_match", () => {
    expect(diff(withBorder(400, ISLAND, ENVIRONMENT), withBorder(400, ISLAND, ENVIRONMENT)).mismatched).toBe(0);
  });

  test("ui_scene_other_size_is_a_mismatch", () => {
    const small = new PNG({ width: 10, height: 10 });
    expect(diff(withBorder(400, ISLAND, ENVIRONMENT), small).mismatched).toBe(WIDTH * HEIGHT);
  });

  test("ui_scene_mode_follows_environment", () => {
    expect(mode({})).toBe("local");
    expect(mode({ CI: "true" })).toBe("ci");
    expect(mode({ CI: "true", UI_ACCEPT: "1" })).toBe("accept");
    expect(mode({ UI_REFERENCES: "required" })).toBe("required");
    expect(mode({ CI: "true", UI_REFERENCES: "required" })).toBe("required");
    expect(mode({ UI_REFERENCES: "required", UI_ACCEPT: "1" })).toBe("accept");
    expect(mode({ UI_REFERENCES: "none" })).toBe("none");
  });

  test("a_missing_reference_fails_where_references_are_required", () => {
    const without = (how: Mode) => [treatment(how, false, "app"), treatment(how, false, "components")];
    expect(without("accept")).toEqual(["write", "write"]);
    expect(without("required")).toEqual(["fail", "fail"]);
    expect(without("ci")).toEqual(["fail", "render"]);
    expect(without("local")).toEqual(["write", "write"]);
    for (const kind of ["app", "components"] as const) {
      expect(treatment("accept", true, kind)).toBe("write");
      for (const how of ["required", "ci", "local"] as const) expect(treatment(how, true, kind)).toBe("compare");
    }
  });
});

describe("the pictures of a scene", () => {
  let root = "";
  afterEach(() => {
    if (root) rmSync(root, { recursive: true, force: true });
  });

  /** A picture with one line at `x`. */
  const picture = (x: number) => PNG.sync.write(withBorder(x, ISLAND, ENVIRONMENT));
  /** A repository of its own with the picture `at` 400 as the reference of `scene`. */
  function repository() {
    root = mkdtempSync(join(tmpdir(), "noesis-compare-"));
    const reference = join(root, "ui", "e2e", "references", OS, "app", "scene.png");
    mkdirSync(dirname(reference), { recursive: true });
    writeFileSync(reference, picture(400));
    return reference;
  }
  const shot = (x: number, name = "scene", how: Mode = "required") => compare(name, picture(x), "app", how, root);
  const file = (name: string) => join(outputDir("app", root), name);

  test("a_picture_that_is_only_taken_is_compared_with_nothing_and_writes_no_reference", () => {
    const reference = repository();
    for (const name of ["scene", "other"]) expect(shot(500, name, "none").kind).toBe("taken");
    expect(readFileSync(file("scene.png"))).toEqual(picture(500));
    expect(readFileSync(reference)).toEqual(picture(400));
    expect(readdirSync(dirname(reference))).toEqual(["scene.png"]);
  });

  test("a_copy_in_the_repository_must_be_the_accepted_picture", () => {
    repository();
    const copy = join(root, "copy.png");
    const wrong = (how: Mode = "required", name = "scene") => notTakenOver(name, "app", copy, how, root);
    // Not taken over yet.
    expect(wrong()).toBeNull();
    writeFileSync(copy, picture(400));
    expect(wrong()).toBeNull();
    writeFileSync(copy, picture(401));
    expect(wrong()).toContain("just readme-accepted");
    // Nothing accepted to hold it against: a run that accepts, one without the references of CI, a new scene.
    expect([wrong("accept"), wrong("local"), wrong("none"), wrong("required", "other")]).toEqual([null, null, null, null]);
  });

  test("a_match_after_a_difference_leaves_no_difference_image", () => {
    const reference = repository();
    expect(shot(401).kind).toBe("mismatch");
    expect(existsSync(file("scene.diff.png"))).toBe(true);
    expect(shot(400).kind).toBe("match");
    expect(readdirSync(outputDir("app", root))).toEqual(["scene.png"]);
    expect(readFileSync(reference)).toEqual(picture(400));
  });

  test("the_difference_image_is_of_the_last_picture", () => {
    repository();
    shot(401);
    const first = readFileSync(file("scene.diff.png"));
    expect(shot(500).kind).toBe("mismatch");
    const image = PNG.sync.write(diff(withBorder(400, ISLAND, ENVIRONMENT), withBorder(500, ISLAND, ENVIRONMENT)).image);
    expect(readFileSync(file("scene.png"))).toEqual(picture(500));
    expect(readFileSync(file("scene.diff.png"))).toEqual(image);
    expect(image.equals(first)).toBe(false);
  });

  test("a_scene_without_a_required_reference_fails_and_writes_none", () => {
    repository();
    const verdict = shot(400, "other");
    expect(verdict.kind).toBe("missing");
    expect(existsSync(join(root, "ui", "e2e", "references", OS, "app", "other.png"))).toBe(false);
    expect(existsSync(file("other.png"))).toBe(true);
    // Without that demand the first local run writes it.
    expect(shot(400, "other", "local").kind).toBe("written");
  });
});
