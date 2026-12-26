import { expect, test } from "vitest";
import { knownGap } from "./known";

const fails = (message: string) => () => {
  throw new Error(message);
};

test("a_known_gap_passes_only_while_it_fails_as_expected", async () => {
  await knownGap("no focus", fails("the menu has no focus"));
  await knownGap(/^the menu/, fails("the menu has no focus"));
  await expect(knownGap("no focus", fails("no such element"))).rejects.toThrow("expected to fail with no focus, but: no such element");
  await expect(knownGap("no focus", () => {})).rejects.toThrow("works now");
});
