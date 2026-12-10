// Watches the PC's own power reading and pops a toast the moment the charger goes in or out.
import { useEffect, useRef } from "react";
import { useTelemetry } from "./hooks";
import { chargeChange, type Power } from "./chargeState";

/**
 * Pops a toast when the charger is plugged in or unplugged. It goes through the on-demand toast
 * window, so it shows whether or not the dock is in view — even behind a fullscreen game. Main dock
 * only (one popup per PC, not one per screen); silent on a desktop with no battery.
 */
export function useChargingWatcher(
  active: boolean,
  onChange: (state: "plugged" | "unplugged", percent: number | null) => void,
): void {
  const telemetry = useTelemetry();
  const last = telemetry[telemetry.length - 1];
  const power: Power | null = last ? { charging: last.charging, batteryPercent: last.batteryPercent } : null;
  const prev = useRef<Power | null>(null);
  useEffect(() => {
    if (!active || !power) return;
    const change = chargeChange(prev.current, power);
    prev.current = power;
    if (change) onChange(change, power.batteryPercent);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- fire on the reading, not on a new onChange
  }, [active, power?.charging, power?.batteryPercent === null]);
}
