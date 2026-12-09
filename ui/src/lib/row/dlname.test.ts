import { describe, expect, it } from "vitest";
import { dlName } from "./dlname";

describe("dia_10 description logic names in calligraphy", () => {
  it("sets the letters in mathematical script", () => {
    expect(dlName("SROIQ(D)")).toEqual([
      { text: "𝒮ℛ𝒪ℐ𝒬", raised: false },
      { text: "(𝒟)", raised: true },
    ]);
  });

  it("raises transitivity and data", () => {
    expect(dlName("ALE+(D)")).toEqual([
      { text: "𝒜ℒℰ", raised: false },
      { text: "+(𝒟)", raised: true },
    ]);
  });

  it("keeps unknown characters", () => {
    expect(dlName("AL")).toEqual([{ text: "𝒜ℒ", raised: false }]);
    expect(dlName("X")).toEqual([{ text: "X", raised: false }]);
  });
});
