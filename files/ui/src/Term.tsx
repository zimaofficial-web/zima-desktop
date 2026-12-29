// The built-in terminal, in the folder on screen.

import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { X } from "lucide-react";
import { useEffect, useRef } from "react";
import { api, Channel, WIN, on, readable } from "./api";
import { fail, folderOf, currentPane, get, set } from "./store";

export default function Term() {
  const box = useRef<HTMLDivElement>(null);
  const dir = useRef(currentPane() ? folderOf(currentPane()!.at) : get().home);
  useEffect(() => {
    const css = getComputedStyle(document.documentElement);
    const v = (k: string) => css.getPropertyValue(k).trim();
    const t = new Terminal({ fontFamily: '"Cascadia Mono", Consolas, ui-monospace, "JetBrains Mono", "DejaVu Sans Mono", monospace', fontSize: 13, cursorBlink: true, scrollback: 5000, theme: { background: v("--term"), foreground: v("--term-text"), cursor: v("--accent"), selectionBackground: "#3d9bff55" } });
    const fit = new FitAddon();
    t.loadAddon(fit);
    t.open(box.current!);
    fit.fit();
    let id = 0;
    let over = false;
    const out = new Channel<ArrayBuffer>();
    out.onmessage = (b) => t.write(new Uint8Array(b));
    api
      .termOpen(dir.current, t.cols, t.rows, out)
      .then((n) => (over ? void api.termClose(n) : ((id = n), t.focus(), void send())))
      .catch((e) => (fail(e), set({ terminal: false })));
    // One message at a time: sent side by side, quickly typed letters could overtake each other.
    let typed = "";
    let sending = false;
    const send = async () => {
      if (sending || !id) return;
      sending = true;
      while (typed && !over) {
        const now = typed;
        typed = "";
        await api.termWrite(id, now).catch(() => {});
      }
      sending = false;
    };
    t.onData((d) => ((typed += d), void send()));
    t.onResize((s) => id && void api.termResize(id, s.cols, s.rows).catch(() => {}));
    t.attachCustomKeyEventHandler((e) => {
      if (e.type !== "keydown") return true;
      // The window's own shortcut closes it.
      if (e.key === "F4") return false;
      // As in every Windows terminal: Ctrl C copies when something is selected, Ctrl V pastes.
      if (WIN && e.ctrlKey && !e.altKey && e.key.toLowerCase() === "v") return false;
      if (WIN && e.ctrlKey && !e.altKey && e.key === "c" && t.hasSelection()) return void navigator.clipboard.writeText(t.getSelection()), t.clearSelection(), false;
      if (e.ctrlKey && e.shiftKey && e.key === "C") return void navigator.clipboard.writeText(t.getSelection()), false;
      if (e.ctrlKey && e.shiftKey && e.key === "V") return void navigator.clipboard.readText().then((x) => t.paste(x)).catch(() => {}), false;
      return true;
    });
    const off = on<number>("term-end", (n) => n === id && set({ terminal: false }));
    const o = new ResizeObserver(() => fit.fit());
    o.observe(box.current!);
    return () => {
      over = true;
      o.disconnect();
      off();
      if (id) void api.termClose(id);
      t.dispose();
    };
  }, []);
  return (
    <section className="term" aria-label="Terminal" onKeyDown={(e) => e.key !== "F4" && e.stopPropagation()}>
      <header>
        <b>Terminal</b>
        <span>{readable(dir.current)}</span>
        <button className="ghost" aria-label="Close the terminal" onClick={() => set({ terminal: false })}><X size={15} /></button>
      </header>
      <div ref={box} />
    </section>
  );
}
