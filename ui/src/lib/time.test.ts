import { describe, expect, it } from "vitest";
import { ago } from "./time";

const SECOND = 1_000;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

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
    expect(ago(now - 7 * DAY, now)).toBe(new Date(now - 7 * DAY).toLocaleDateString());
    expect(ago(Date.UTC(2026, 0, 5), now)).toBe(new Date(Date.UTC(2026, 0, 5)).toLocaleDateString());
  });

  it("a_time_ahead_is_just_now", () => {
    expect(ago(now + 5 * MINUTE, now)).toBe("Just Now");
  });
});
