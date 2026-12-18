import { describe, expect, it, vi } from "vitest";
import { spriteMenuItems } from "./menu";

describe("sprite context menu", () => {
  it("offers Show details, Dismiss and Settings, in that order, and runs the matching action", () => {
    const details = vi.fn(); const dismiss = vi.fn(); const settings = vi.fn();
    const items = spriteMenuItems({ details, dismiss, settings });
    expect(items.map((i) => i.text)).toEqual(["Show details", "Dismiss", "Settings…"]);
    items[0].action(); expect(details).toHaveBeenCalledOnce(); expect(dismiss).not.toHaveBeenCalled();
    items[1].action(); expect(dismiss).toHaveBeenCalledOnce(); expect(settings).not.toHaveBeenCalled();
    items[2].action(); expect(settings).toHaveBeenCalledOnce();
  });
  it("gives every item a distinct id", () => {
    const ids = spriteMenuItems({ details: vi.fn(), dismiss: vi.fn(), settings: vi.fn() }).map((i) => i.id);
    expect(new Set(ids).size).toBe(ids.length);
  });
});
