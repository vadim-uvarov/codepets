import { describe, expect, it, vi } from "vitest";
import { spriteMenuItems } from "./menu";

describe("sprite context menu", () => {
  it("offers Dismiss and Settings, in that order, and runs the matching action", () => {
    const dismiss = vi.fn(); const settings = vi.fn();
    const items = spriteMenuItems({ dismiss, settings });
    expect(items.map((i) => i.text)).toEqual(["Dismiss", "Settings…"]);
    items[0].action(); expect(dismiss).toHaveBeenCalledOnce(); expect(settings).not.toHaveBeenCalled();
    items[1].action(); expect(settings).toHaveBeenCalledOnce();
  });
  it("gives every item a distinct id", () => {
    const ids = spriteMenuItems({ dismiss: vi.fn(), settings: vi.fn() }).map((i) => i.id);
    expect(new Set(ids).size).toBe(ids.length);
  });
});
