import { describe, expect, it } from "vitest";
import { hideIdleChoices } from "./idle";

describe("hide idle sessions after", () => {
  it("offers Never and a range from an hour to a month, values in hours", () => {
    const c = hideIdleChoices(168);
    expect(c[0]).toEqual(["0", "Never"]);
    expect(c).toContainEqual(["168", "1 week"]);
    expect(c).toContainEqual(["24", "1 day"]);
    expect(c.map(([v]) => Number(v))).toEqual([...c.map(([v]) => Number(v))].sort((a, b) => a - b));
  });
  it("keeps a custom value from config.json selectable", () => {
    expect(hideIdleChoices(5)).toContainEqual(["5", "5 hours"]);
    expect(hideIdleChoices(1).filter(([v]) => v === "1")).toHaveLength(1);
  });
});
