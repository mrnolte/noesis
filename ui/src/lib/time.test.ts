import { afterEach, describe, expect, it } from "vitest";
import { uiSettingsOf } from "../test/helpers";
import { uiSettings } from "./settings.svelte";
import { ago } from "./time";

const SECOND = 1_000;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

afterEach(() => {
  uiSettings.current = null;
});

describe("ago", () => {
  const now = Date.UTC(2026, 9, 27, 12);

  it("counts_whole_minutes_hours_and_days_that_have_passed", () => {
    expect(ago(now - 59 * SECOND, now)).toBe("Just Now");
    expect(ago(now - MINUTE, now)).toBe("1 Minute Ago");
    expect(ago(now - 5 * MINUTE, now)).toBe("5 Minutes Ago");
    expect(ago(now - 59 * MINUTE - 59 * SECOND, now)).toBe("59 Minutes Ago");
    expect(ago(now - HOUR, now)).toBe("1 Hour Ago");
    expect(ago(now - 23 * HOUR - 59 * MINUTE, now)).toBe("23 Hours Ago");
    expect(ago(now - DAY, now)).toBe("Yesterday");
    expect(ago(now - 47 * HOUR, now)).toBe("Yesterday");
    expect(ago(now - 3 * DAY, now)).toBe("3 Days Ago");
    expect(ago(now - 6 * DAY, now)).toBe("6 Days Ago");
  });

  it("from_a_week_on_shows_the_date", () => {
    expect(ago(now - 7 * DAY, now)).toBe("Oct 20, 2026");
    expect(ago(Date.UTC(2026, 0, 5, 12), now)).toBe("Jan 5, 2026");
  });

  it("speaks_german_in_the_middle_of_a_sentence", () => {
    uiSettings.current = uiSettingsOf({ language: "German" });
    expect(ago(now, now)).toBe("gerade eben");
    expect(ago(now - MINUTE, now)).toBe("vor 1 Minute");
    expect(ago(now - 3 * DAY, now)).toBe("vor 3 Tagen");
    expect(ago(now - DAY, now)).toBe("gestern");
    expect(ago(now - 7 * DAY, now)).toBe("am 20.10.2026");
  });

  it("a_time_ahead_is_just_now", () => {
    expect(ago(now + 5 * MINUTE, now)).toBe("Just Now");
  });
});
