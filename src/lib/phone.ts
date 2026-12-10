// The paired phone (Zima Link): which one, its battery, and the things the dock and search bar do with it.
import { useCallback, useEffect, useState } from "react";
import { errorMessage, ipc, on, type LinkDevice } from "./ipc";

const PHONE_KINDS = ["android", "ios"];
/** Files picked in the page travel through memory: keep it reasonable (drop bigger ones on the tile instead). */
export const MAX_PICKED_BYTES = 512 * 1024 * 1024;

/** The phone to use: the most recently seen paired Android or iPhone. */
export function pickPhone(devices: LinkDevice[]): LinkDevice | null {
  const phones = devices.filter((d) => PHONE_KINDS.includes(d.kind));
  phones.sort((a, b) => (b.lastSeen ?? b.joinedAt) - (a.lastSeen ?? a.joinedAt));
  return phones[0] ?? null;
}

export async function currentPhone(): Promise<LinkDevice> {
  const o = await ipc.linkOverview();
  const phone = o.ready ? pickPhone(o.devices) : null;
  if (!phone) throw new Error("no phone is paired: pair one in Settings › Devices");
  return phone;
}

export interface PhoneState {
  phone: LinkDevice | null;
  battery: number | null;
  charging: boolean;
  /** The phone answered the last time it was asked. */
  reachable: boolean | null;
  refresh: () => void;
}

/** The paired phone and its battery, asked every 2 minutes (and on `refresh`). */
export function usePhone(enabled: boolean): PhoneState {
  const [phone, setPhone] = useState<LinkDevice | null>(null);
  const [battery, setBattery] = useState<{ battery: number | null; charging: boolean; reachable: boolean | null }>({ battery: null, charging: false, reachable: null });
  const [tick, setTick] = useState(0);
  const refresh = useCallback(() => setTick((n) => n + 1), []);

  useEffect(() => {
    if (!enabled) return;
    const load = () => void ipc.linkOverview().then((o) => setPhone(o.ready ? pickPhone(o.devices) : null), () => undefined);
    load();
    const off = on("link:event", (e) => (e.type === "devicesChanged" || e.type === "paired" || e.type === "removed") && load());
    return () => void off.then((fn) => fn());
  }, [enabled, tick]);

  const id = phone?.id;
  const canAsk = phone?.features.includes("status") ?? false;
  useEffect(() => {
    if (!enabled || !id || !canAsk) return;
    let alive = true;
    const ask = () =>
      void ipc
        .linkStatus(id)
        .then((s) => alive && setBattery({ battery: typeof s.battery === "number" ? s.battery : null, charging: !!s.charging, reachable: true }))
        .catch(() => alive && setBattery((b) => ({ ...b, reachable: false })));
    ask();
    const timer = window.setInterval(ask, 120_000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [enabled, id, canAsk, tick]);

  return { phone, ...battery, refresh };
}

/** Opens the system file chooser and sends what was picked. Resolves with the number of files sent. */
export function pickAndSend(id: string): Promise<number> {
  return new Promise((resolve, reject) => {
    const input = document.createElement("input");
    input.type = "file";
    input.multiple = true;
    input.onchange = async () => {
      const files = [...(input.files ?? [])];
      try {
        for (const f of files) {
          if (f.size > MAX_PICKED_BYTES) throw new Error(`${f.name}: too big to pick, drop it on the phone tile instead`);
          await ipc.linkSendUpload(id, f.name, new Uint8Array(await f.arrayBuffer()));
        }
        resolve(files.length);
      } catch (e) {
        reject(new Error(errorMessage(e)));
      }
    };
    input.oncancel = () => resolve(0);
    input.click();
  });
}
