// "Hide idle sessions after" choices for the Settings window; values are hours, 0 = never.
const PRESETS: [number, string][] = [
  [0, "Never"], [1, "1 hour"], [8, "8 hours"], [24, "1 day"], [72, "3 days"], [168, "1 week"], [336, "2 weeks"], [720, "30 days"],
];

export function hideIdleChoices(current: number): [string, string][] {
  const all = PRESETS.some(([h]) => h === current) ? PRESETS : [...PRESETS, [current, `${current} hours`] as [number, string]];
  return [...all].sort((a, b) => a[0] - b[0]).map(([h, l]) => [String(h), l]);
}
