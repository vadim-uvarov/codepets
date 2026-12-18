// Right-click menu of a sprite. Pure item list here; main.ts turns it into a native menu.
export interface SpriteMenuActions { dismiss: () => void; settings: () => void }
export interface SpriteMenuItem { id: string; text: string; action: () => void }

export function spriteMenuItems(a: SpriteMenuActions): SpriteMenuItem[] {
  return [
    { id: "dismiss", text: "Dismiss", action: a.dismiss },
    { id: "settings", text: "Settings…", action: a.settings },
  ];
}
