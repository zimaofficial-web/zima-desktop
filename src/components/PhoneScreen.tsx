// A paired phone's screen (`?window=screen`, opened by link/app.rs when the phone starts sharing).
// Pictures are asked for one at a time, so a slow computer skips some instead of falling behind.
import { useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { ipc } from "../lib/ipc";

const wait = (ms: number) => new Promise((r) => window.setTimeout(r, ms));

export function PhoneScreen() {
  const { td } = useI18n();
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const [name, setName] = useState("");
  const [state, setState] = useState<"waiting" | "live" | "ended">("waiting");

  useEffect(() => {
    let on = true;
    const watch = async (id: string) => {
      let seen = 0;
      while (on) {
        let data: ArrayBuffer;
        try {
          data = await ipc.linkScreenFrame(id, seen);
        } catch {
          return;
        }
        if (data.byteLength <= 8) continue;
        seen = Number(new DataView(data).getBigUint64(0, true));
        // A damaged picture is skipped: the next one replaces it.
        const picture = await createImageBitmap(new Blob([new Uint8Array(data, 8)], { type: "image/jpeg" })).catch(() => null);
        const c = canvas.current;
        if (picture && c && on) {
          if (c.width !== picture.width || c.height !== picture.height) {
            c.width = picture.width;
            c.height = picture.height;
          }
          c.getContext("2d")?.drawImage(picture, 0, 0);
          setState("live");
        }
        picture?.close();
      }
    };
    void (async () => {
      while (on) {
        const [phone] = await ipc.linkScreens().catch(() => []);
        if (phone) {
          setName(phone.name);
          setState("waiting");
          await watch(phone.id);
          // Nothing of the phone stays on this screen once it stopped.
          if (canvas.current) canvas.current.width = canvas.current.height = 0;
          if (on) setState("ended");
        }
        // Sharing again from the phone brings the picture back in this window.
        await wait(400);
      }
    })();
    return () => {
      on = false;
    };
  }, []);

  const text =
    state === "live"
      ? null
      : state === "ended"
        ? td("link.screenEnded", "{name} stopped sharing. You can close this window.", { name })
        : td("link.screenWaiting", "Waiting for the phone's screen…");
  return (
    <div className="fixed inset-0 flex items-center justify-center" style={{ background: "#0b0d12" }}>
      <canvas ref={canvas} data-testid="phone-screen" aria-label={name} className="max-h-full max-w-full" />
      {text && (
        <div role="status" className="absolute px-6 text-center text-[14px]" style={{ color: "#f4f6fb" }}>
          {text}
        </div>
      )}
    </div>
  );
}
