// Charger-state change detection, kept free of React so scripts/check-charging.mjs can test it.

export type Power = { charging: boolean; batteryPercent: number | null };

/**
 * What to announce when the charger state changes between two readings: "plugged" the moment it
 * starts charging, "unplugged" the moment it stops, or null when nothing changed, it is the first
 * reading (no baseline yet), or the machine has no battery (a desktop) so there is no charger to
 * announce.
 */
export function chargeChange(prev: Power | null, next: Power): "plugged" | "unplugged" | null {
  if (next.batteryPercent === null) return null; // desktop PC: no battery, nothing to pop up
  if (!prev || prev.batteryPercent === null) return null; // first reading with a battery is silent
  if (prev.charging === next.charging) return null;
  return next.charging ? "plugged" : "unplugged";
}
