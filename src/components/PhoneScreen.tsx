// A paired phone's screen (`?window=screen`, opened by link/app.rs when the phone starts sharing).
// Once its owner allows it on the phone, mouse and keyboard work there too (lib/phoneControl.ts).
// Pictures are asked for one at a time, so a slow computer skips some instead of falling behind.
import { useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { ChevronLeft, Circle, MousePointerClick, Square } from "lucide-react";
import { ipc, type PhoneInput } from "../lib/ipc";
import { Press, keyInput, scroll, spotIn, type Spot } from "../lib/phoneControl";

const wait = (ms: number) => new Promise((r) => window.setTimeout(r, ms));

export function PhoneScreen() {
  const { td } = useI18n();
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const [name, setName] = useState("");
  const [state, setState] = useState<"waiting" | "live" | "ended">("waiting");
  const [phone, setPhone] = useState<{ id: string; canControl: boolean } | null>(null);
  const [control, setControl] = useState(false);
  const [note, setNote] = useState("");
  const press = useRef<Press | null>(null);
  const wheel = useRef<{ at: Spot; dx: number; dy: number; timer: number } | null>(null);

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
        if (data.byteLength < 9) continue;
        const head = new DataView(data);
        setControl(head.getUint8(8) === 1);
        if (data.byteLength === 9) continue;
        seen = Number(head.getBigUint64(0, true));
        // A damaged picture is skipped: the next one replaces it.
        const picture = await createImageBitmap(new Blob([new Uint8Array(data, 9)], { type: "image/jpeg" })).catch(() => null);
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
          setPhone({ id: phone.id, canControl: phone.canControl ?? false });
          setState("waiting");
          await watch(phone.id);
          if (!on) return;
          // Nothing of the phone stays on this screen once it stopped.
          if (canvas.current) canvas.current.width = canvas.current.height = 0;
          setPhone(null);
          setControl(false);
          setNote("");
          setState("ended");
        }
        // Sharing again from the phone brings the picture back in this window.
        await wait(400);
      }
    })();
    return () => {
      on = false;
    };
  }, []);

  useEffect(() => {
    if (control) setNote("");
    press.current = null;
  }, [control]);

  // No answer, or « Not now » on the phone: the button comes back.
  useEffect(() => {
    if (!note) return;
    const timer = window.setTimeout(() => setNote(""), 30_000);
    return () => window.clearTimeout(timer);
  }, [note]);

  // One after the other: letters must arrive in the order they were typed.
  const line = useRef<Promise<unknown>>(Promise.resolve());
  const send = (input: PhoneInput | null) => {
    if (!input || !control || !phone) return;
    line.current = line.current.then(() => ipc.linkInput(phone.id, input)).catch(() => undefined);
  };
  const box = () => canvas.current!.getBoundingClientRect();

  // The keyboard goes to the phone while it is controlled; computer shortcuts don't. Paste types the text.
  useEffect(() => {
    if (!control) return;
    const key = (e: KeyboardEvent) => {
      if (e.isComposing) return;
      // Tab, Enter and Space keep working on the buttons below.
      if (e.target instanceof HTMLButtonElement && (e.key === "Enter" || e.key === " ")) return;
      const input = keyInput({ key: e.key, ctrlKey: e.ctrlKey, metaKey: e.metaKey, altKey: e.altKey, altGraph: e.getModifierState("AltGraph") });
      if (!input) return;
      e.preventDefault();
      send(input);
    };
    const paste = (e: ClipboardEvent) => {
      const text = e.clipboardData?.getData("text/plain").slice(0, 5000);
      if (text) send({ do: "text", text });
    };
    window.addEventListener("keydown", key);
    window.addEventListener("paste", paste);
    return () => {
      window.removeEventListener("keydown", key);
      window.removeEventListener("paste", paste);
    };
  });

  const ask = async () => {
    if (!phone) return;
    setNote(td("link.controlAsked", "Say yes on {name} to continue.", { name }));
    try {
      await ipc.linkAskControl(phone.id);
    } catch (e) {
      setNote(String(e));
    }
  };

  const text =
    state === "live"
      ? null
      : state === "ended"
        ? td("link.screenEnded", "{name} stopped sharing. You can close this window.", { name })
        : td("link.screenWaiting", "Waiting for the phone's screen…");
  return (
    <div className="fixed inset-0 flex flex-col" style={{ background: "#0b0d12", color: "#f4f6fb" }}>
      <div className="relative flex min-h-0 flex-1 items-center justify-center">
      <canvas
        ref={canvas}
        data-testid="phone-screen"
        aria-label={name}
        className="max-h-full max-w-full"
        style={{ touchAction: "none", cursor: control ? "pointer" : "default" }}
        onPointerDown={(e) => {
          if (!control || e.button !== 0) return;
          (document.activeElement as HTMLElement | null)?.blur();
          const at = spotIn(box(), e.clientX, e.clientY);
          if (!at) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          press.current = new Press(at, performance.now());
        }}
        onPointerMove={(e) => press.current?.move(box(), e.clientX, e.clientY)}
        onPointerUp={() => {
          const done = press.current;
          press.current = null;
          if (done) send(done.end(performance.now()));
        }}
        onPointerCancel={() => (press.current = null)}
        onWheel={(e) => {
          if (!control) return;
          const at = spotIn(box(), e.clientX, e.clientY);
          if (!at) return;
          const w = (wheel.current ??= { at, dx: 0, dy: 0, timer: 0 });
          w.dx += e.deltaX;
          w.dy += e.deltaY;
          // The turns of a moment make one swipe.
          w.timer ||= window.setTimeout(() => {
            wheel.current = null;
            send(scroll(w.at, w.dx, w.dy, box()));
          }, 90);
        }}
      />
      {text && (
        <div role="status" className="absolute px-6 text-center text-[14px]" style={{ color: "#f4f6fb" }}>
          {text}
        </div>
      )}
      </div>
      {state === "live" && phone?.canControl && (
        <div className="flex min-h-[52px] flex-none items-center justify-center gap-2 px-3 text-[13px]" style={{ background: "#141821" }}>
          {control ? (
            <>
              {([["back", ChevronLeft, td("link.keyBack", "Back")], ["home", Circle, td("link.keyHome", "Home")], ["recents", Square, td("link.keyRecents", "Recent apps")]] as const).map(([key, Icon, label]) => (
                <button key={key} type="button" aria-label={label} title={label} onClick={(e) => {
                  send({ do: "key", key });
                  // Clicked with the mouse: the keyboard goes back to the phone.
                  if (e.detail > 0) e.currentTarget.blur();
                }} className="grid h-10 w-12 place-items-center rounded-xl hover:bg-white/10">
                  <Icon size={18} aria-hidden />
                </button>
              ))}
              <button type="button" onClick={() => send({ do: "release" })} className="ml-1 h-9 rounded-xl px-3 font-semibold hover:bg-white/10" style={{ color: "#ff9d9d" }}>
                {td("link.controlStop", "Stop controlling")}
              </button>
            </>
          ) : note ? (
            <span role="status" className="text-center">{note}</span>
          ) : (
            <button type="button" onClick={() => void ask()} className="flex h-9 items-center gap-2 rounded-xl px-4 font-semibold" style={{ background: "#1f6feb", color: "#fff" }}>
              <MousePointerClick size={16} aria-hidden />
              {td("link.control", "Control this phone")}
            </button>
          )}
        </div>
      )}
    </div>
  );
}
