// The comparison of the app scenes: a border moved by one pixel fails the comparison, even
// with anti-aliasing left out and at the low contrast of the dark theme's islands; identical pictures match.

import { PNG } from "pngjs";
import { describe, expect, test } from "vitest";
import { diff, mode, TOLERANCE } from "./compare";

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
  });
});
