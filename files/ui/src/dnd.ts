// Dragging: between panes, onto folders, tabs, the sidebar and the path, and to and from other programs.

import { joinPath, WIN, type Sel } from "./api";
import { sure } from "./dialogs";
import type { Selected, Source } from "./source";
import { howMany } from "./source";
import { drag, fail, run, toast } from "./store";
import { api } from "./api";
import { items } from "./format";

const uri = (p: string): string =>
  "file://" + (p.startsWith("\0") ? p.slice(1).replace(/../g, "%$&") : p.split("/").map(encodeURIComponent).join("/"));

export function startDrag(e: React.DragEvent, source: Source, s: Selected): void {
  drag.sel = source.sel(s);
  drag.from = source.dir;
  // On Windows a page can't offer files to other programs, so Windows does the dragging; our own window takes part in it
  // like any other. (Very large selections stay inside the window.)
  if (WIN && howMany(s, source.total) <= 2000) {
    e.preventDefault();
    const mine = drag.sel;
    const end = () => window.setTimeout(() => drag.sel === mine && ((drag.sel = null), (drag.from = null)), 400);
    void api.dragOut(mine).catch(fail).finally(end);
    return;
  }
  const t = e.dataTransfer;
  t.effectAllowed = "copyMove";
  t.setData("application/x-zima-files", "1");
  if (!s.all && s.ids.size <= 2000) {
    const uris = [...s.ids].map((i) => uri(source.dir ? joinPath(source.dir, i) : i));
    t.setData("text/uri-list", uris.join("\r\n"));
  }
  const n = howMany(s, source.total);
  const tag = document.createElement("div");
  tag.className = "dragtag";
  tag.textContent = n === 1 ? (source.known([...s.ids][0] ?? "")?.name ?? "1 item") : items(n);
  document.body.append(tag);
  t.setDragImage(tag, -12, -8);
  window.setTimeout(() => tag.remove(), 0);
}

const takes = (e: React.DragEvent): boolean => !!drag.sel || e.dataTransfer.types.some((t) => t === "text/uri-list" || t === "Files");

export async function dropInto(dest: string, sel: Sel, cut: boolean | null): Promise<void> {
  await run((ok) => api.transfer(sel, dest, cut, ok), (j) => `${j.kind === "move" ? "Moved" : "Copied"} ${items(j.outcome?.created.length ?? 0)}`, sure);
}

/** What the keys held (or a program that only gives copies) ask for. Ctrl shows up in what the desktop allows. */
function wish(e: React.DragEvent): "copy" | "move" | null {
  const may = e.dataTransfer.effectAllowed;
  return e.ctrlKey || may === "copy" ? "copy" : e.shiftKey || may === "move" ? "move" : null;
}

export function dropOn(dest: string) {
  const over = (e: React.DragEvent) => {
    if (!takes(e)) return;
    e.preventDefault();
    e.stopPropagation();
    e.dataTransfer.dropEffect = wish(e) === "copy" || !drag.sel ? "copy" : "move";
    if (!e.currentTarget.hasAttribute("data-over")) {
      document.querySelectorAll("[data-over]").forEach((x) => x.removeAttribute("data-over"));
      e.currentTarget.setAttribute("data-over", "1");
    }
  };
  return {
    "data-drop": dest,
    // On entering as well: a quick drop may never see a second event over the same spot.
    onDragEnter: over,
    onDragOver: over,
    onDragLeave: (e: React.DragEvent) => e.currentTarget.contains(e.relatedTarget as Node | null) || e.currentTarget.removeAttribute("data-over"),
    onDrop: (e: React.DragEvent) => {
      e.currentTarget.removeAttribute("data-over");
      if (!takes(e)) return;
      e.preventDefault();
      e.stopPropagation();
      const w = wish(e);
      const cut = w === "copy" ? false : w === "move" ? true : null;
      const sel = drag.sel;
      const from = drag.from;
      drag.sel = null;
      // Dropped on the folder it came from: nothing to do, unless a copy was asked for.
      if (sel && from === dest && cut !== false) return;
      // Or on itself: a hand that let go too early.
      if (sel && !sel.all && (sel.paths ?? sel.ids?.map((i) => joinPath(from ?? "/", i)))?.includes(dest)) return;
      if (sel) return void dropInto(dest, sel, cut);
      // From another program: a copy unless Shift says move, so a slip never empties someone else's folder.
      if (WIN) (window as unknown as { chrome: { webview: { postMessageWithAdditionalObjects(m: string, o: unknown): void } } }).chrome.webview.postMessageWithAdditionalObjects("dropped", e.dataTransfer.files);
      void api.dropped().then((paths) => (paths.length ? dropInto(dest, { paths }, e.shiftKey) : toast("Only files can be dropped here")));
    },
  };
}
