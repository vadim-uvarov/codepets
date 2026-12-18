// Red (just active) → blue (stale) tint of a sprite. Pure so it can be tested; main.ts paints it.

const FRESH_SECS = 60;
const RED: [number, number, number] = [235, 64, 52];
const BLUE: [number, number, number] = [52, 110, 235];

/// 0 = active (busy, or idle under a minute), 1 = stale (idle for `staleAfterSecs` or more).
/// A log scale, so the first hours already show while the end of the week still differs.
export function staleness(idleSecs: number | null, staleAfterSecs: number): number {
  if (idleSecs === null || idleSecs <= FRESH_SECS) return 0;
  if (idleSecs >= staleAfterSecs || staleAfterSecs <= FRESH_SECS) return 1;
  return Math.log(idleSecs / FRESH_SECS) / Math.log(staleAfterSecs / FRESH_SECS);
}

export function tintColor(s: number): string {
  const t = Math.min(1, Math.max(0, s));
  const c = RED.map((r, i) => Math.round(r + (BLUE[i] - r) * t));
  return `rgb(${c[0]},${c[1]},${c[2]})`;
}
