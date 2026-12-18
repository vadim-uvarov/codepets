import { describe, expect, it } from "vitest";
import { staleness, tintColor } from "./staleness";

const WEEK = 7 * 24 * 3600;

describe("staleness", () => {
  it("is 0 while busy or idle for under a minute, and 1 at the stale threshold or later", () => {
    expect(staleness(null, WEEK)).toBe(0);
    expect(staleness(30, WEEK)).toBe(0);
    expect(staleness(WEEK, WEEK)).toBe(1);
    expect(staleness(10 * WEEK, WEEK)).toBe(1);
  });
  it("moves on a log scale, so the first hours already show", () => {
    const hour = staleness(3600, WEEK), day = staleness(24 * 3600, WEEK);
    expect(hour).toBeGreaterThan(0.3);
    expect(hour).toBeLessThan(day);
    expect(day).toBeLessThan(1);
  });
});

describe("tintColor", () => {
  const rgb = (c: string) => c.match(/\d+/g)!.map(Number);
  it("goes from red to blue", () => {
    const [r0, , b0] = rgb(tintColor(0)); const [r1, , b1] = rgb(tintColor(1));
    expect(r0).toBeGreaterThan(b0);
    expect(b1).toBeGreaterThan(r1);
  });
  it("blends in between and clamps out-of-range input", () => {
    const [r, , b] = rgb(tintColor(0.5));
    expect(r).toBeLessThan(rgb(tintColor(0))[0]);
    expect(b).toBeGreaterThan(rgb(tintColor(0))[2]);
    expect(tintColor(-1)).toBe(tintColor(0));
    expect(tintColor(2)).toBe(tintColor(1));
  });
});
