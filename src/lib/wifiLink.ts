// Wi-Fi tile logic kept free of React, so scripts/check-wifi.mjs can test it.
import type { Translate } from "../i18n";

export type Link = { kind: "wifi"; ssid: string | null; signal: number | null } | { kind: "ethernet"; name: string | null } | { kind: "offline" };

/** Signal (0..100) to a bar count: 3 full, 0 for a bare dot. */
export function wifiBars(signal: number | null): 0 | 1 | 2 | 3 {
  if (signal === null) return 3;
  return signal >= 70 ? 3 : signal >= 45 ? 2 : signal >= 20 ? 1 : 0;
}

/** What changed between two readings, as a toast title, or null (same link, or the first reading). */
export function linkChange(prev: Link | null, next: Link, t: Translate): string | null {
  if (!prev) return null;
  if (next.kind === "offline") return prev.kind === "offline" ? null : t("wifi.lost");
  if (next.kind === "ethernet") return prev.kind === "ethernet" ? null : t("wifi.ethernet");
  if (prev.kind === "wifi" && prev.ssid === next.ssid) return null;
  // The name arrives a moment after the link: wait for it rather than toast twice.
  if (next.ssid === null) return null;
  return t("wifi.joined", { name: next.ssid });
}

