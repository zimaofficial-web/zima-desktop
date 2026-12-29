// The list and the grid. Only what is on screen exists in the page. Past the browser's height limit (a few hundred
// thousand rows) the scrollbar is scaled, while the wheel and the keys still move row by row.

import { ArrowDown, ArrowUp, FolderSearch, Lock } from "lucide-react";
import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { parentOf, readable, type Row, type SortBy } from "./api";
import { dropOn, startDrag } from "./dnd";
import { size as sizeText, typeName, when } from "./format";
import { FileIcon } from "./icons";
import { howMany, picked, type Selected, type Source } from "./source";
import { drag, use } from "./store";

const TALLEST = 8_000_000;
export const ROW = 34;
const HEAD = 30;

export interface ViewProps {
  source: Source;
  mode: "list" | "grid";
  cell: number;
  selected: Selected;
  select: (s: Selected) => void;
  open: (r: Row) => void;
  menu: (x: number, y: number, r: Row | null) => void;
  sort?: { by: SortBy; descending: boolean; set: (by: SortBy) => void };
  /** Show each item's folder (search, recent). */
  places?: boolean;
  renaming?: string | null;
  rename?: (id: string, name: string | null) => void;
  reveal?: string | null;
  empty?: ReactNode;
  plain?: boolean;
  onKey?: (e: React.KeyboardEvent) => boolean;
}

export function FileView(p: ViewProps) {
  const { source, mode, selected, select } = p;
  const box = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, w: 600, h: 400 });
  const topRef = useRef(0);
  const cut = use((s) => s.cut);

  const cols = mode === "grid" ? Math.max(1, Math.floor((view.w - 16) / (p.cell + 28))) : 1;
  const rowH = mode === "grid" ? p.cell + 58 : ROW;
  const lines = Math.ceil(source.total / cols);
  const pad = mode === "grid" ? 8 : 0;
  const full = lines * rowH + pad * 2 + 24;
  const tall = Math.min(full, TALLEST);
  // Virtual pixels per real pixel of the scrollbar.
  const scale = full > tall ? (full - view.h) / (tall - view.h) : 1;
  const max = Math.max(0, full - view.h);

  const first = Math.max(0, Math.floor((view.top - pad) / rowH) - 2);
  const last = Math.min(lines, Math.ceil((view.top + view.h) / rowH) + 2);
  const from = first * cols;
  const to = Math.min(source.total, last * cols);
  useEffect(() => source.want(from, Math.max(to, from + 40)), [source, from, to]);

  const scrollTo = useCallback(
    (top: number) => {
      const t = Math.max(0, Math.min(max, top));
      topRef.current = t;
      if (box.current) box.current.scrollTop = t / scale;
      setView((v) => (v.top === t ? v : { ...v, top: t }));
    },
    [max, scale],
  );
  const show = useCallback(
    (i: number, middle = false) => {
      const y = Math.floor(i / cols) * rowH + pad;
      const t = topRef.current;
      const h = view.h;
      if (middle && (y < t || y + rowH > t + h)) scrollTo(y - h / 2 + rowH / 2);
      else if (y < t) scrollTo(y - pad);
      else if (y + rowH > t + h) scrollTo(y + rowH - h + 8);
    },
    [cols, rowH, pad, view.h, scrollTo],
  );

  useLayoutEffect(() => {
    const el = box.current!;
    const o = new ResizeObserver(() => setView((v) => ({ ...v, w: el.clientWidth, h: el.clientHeight })));
    o.observe(el);
    setView((v) => ({ ...v, w: el.clientWidth, h: el.clientHeight }));
    return () => o.disconnect();
  }, []);
  useLayoutEffect(() => {
    topRef.current = 0;
    if (box.current) box.current.scrollTop = 0;
    setView((v) => ({ ...v, top: 0 }));
    // The list that had the keyboard is gone: this one takes over, so the arrows go on working.
    const a = document.activeElement;
    if ((!a || a === document.body)) box.current?.focus({ preventScroll: true });
  }, [source.key, mode, cols === 1]);
  // Fewer files than before: stay inside.
  useEffect(() => {
    if (topRef.current > max && !source.loading) scrollTo(max);
  }, [max, source.loading, scrollTo]);

  // A scaled scrollbar would jump several rows a notch.
  useEffect(() => {
    const el = box.current!;
    if (scale === 1) return;
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey) return;
      e.preventDefault();
      scrollTo(topRef.current + e.deltaY * (e.deltaMode === 1 ? ROW : 1));
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, [scale, scrollTo]);

  const reveal = p.reveal;
  const revealed = useRef<string | null>(null);
  useEffect(() => {
    if (!reveal || source.loading || revealed.current === `${source.key}\n${reveal}`) return;
    void source.position(reveal).then((i) => {
      if (i === null || i < 0) return;
      revealed.current = `${source.key}\n${reveal}`;
      select({ all: false, ids: new Set([reveal]), focus: i, anchor: i });
      show(i, true);
      // Someone already typing (a new name, an address) keeps the keyboard.
      if (!document.activeElement?.matches("input, textarea")) box.current?.focus({ preventScroll: true });
    });
  }, [reveal, source, select, show]);
  useEffect(() => void (reveal || (revealed.current = null)), [reveal]);

  // ------------------------------------------------------------------------------------------------ selecting
  const range = async (a: number, b: number, add: boolean) => {
    const ids = await source.ids(Math.min(a, b), Math.max(a, b));
    const set = new Set(add && !selected.all ? selected.ids : []);
    ids.forEach((i) => set.add(i));
    select({ all: false, ids: set, focus: b, anchor: a });
  };
  const moveTo = async (i: number, e: { shiftKey: boolean; ctrlKey: boolean }) => {
    if (!source.total) return;
    const k = Math.max(0, Math.min(source.total - 1, i));
    show(k);
    if (e.shiftKey) return range(selected.anchor < 0 ? k : selected.anchor, k, false);
    if (e.ctrlKey) return select({ ...selected, focus: k });
    // At once when the row is on screen: a fast typist's Enter must mean this row, not the last one.
    const id = source.row(k)?.id ?? (await source.ids(k, k))[0];
    if (id !== undefined) select({ all: false, ids: new Set([id]), focus: k, anchor: k });
  };
  const toggle = (r: Row) => {
    const ids = new Set(selected.ids);
    if (!ids.delete(r.id)) ids.add(r.id);
    select({ all: selected.all, ids, focus: r.i, anchor: r.i });
  };
  const at = (r: Row, i: number): Row => (r.i === i ? r : { ...r, i });

  const typed = useRef({ text: "", t: 0 });
  const key = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).tagName === "INPUT") return;
    if (p.onKey?.(e)) return e.preventDefault();
    const page = Math.max(1, Math.floor(view.h / rowH) - 1) * cols;
    const f = selected.focus;
    const steps: Record<string, number> = { ArrowDown: f < 0 ? 0 : f + cols, ArrowUp: f < 0 ? 0 : f - cols, Home: 0, End: source.total - 1, PageDown: f + page, PageUp: f - page };
    if (cols > 1 || mode === "grid") Object.assign(steps, { ArrowRight: f + 1, ArrowLeft: f - 1 });
    if (e.key in steps && !e.altKey) {
      e.preventDefault();
      const n = steps[e.key]!;
      // Down from the last full line of a grid lands on the last item; past the first line stays put.
      if (n < 0 && e.key === "ArrowUp") return;
      void moveTo(n, e);
    } else if (e.key === " " && e.ctrlKey) {
      e.preventDefault();
      const r = source.row(f);
      if (r) toggle(at(r, f));
    } else if (e.key === "Escape") {
      if (howMany(selected, source.total)) select({ all: false, ids: new Set(), focus: f, anchor: f });
    } else if ((e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) && box.current) {
      e.preventDefault();
      const el = box.current.querySelector("[data-focus]") ?? box.current;
      const b = el.getBoundingClientRect();
      p.menu(b.left + 40, b.top + 20, source.row(f) ?? null);
    } else if (e.key.length === 1 && e.key !== " " && !e.ctrlKey && !e.altKey && !e.metaKey) {
      e.preventDefault();
      const now = Date.now();
      const t = typed.current;
      t.text = now - t.t > 900 ? e.key : t.text + e.key;
      t.t = now;
      // The same letter again walks through the names that start with it.
      const same = [...t.text].every((c) => c === t.text[0]);
      void source.seek(same ? t.text[0]! : t.text, t.text.length === 1 || same ? f + 1 : Math.max(0, f)).then((i) => (i === null ? undefined : moveTo(i, { shiftKey: false, ctrlKey: false })));
    }
  };

  // A box drawn over the empty space selects what it touches.
  const [band, setBand] = useState<{ x: number; y: number; w: number; h: number } | null>(null);
  const bandDown = (e: React.PointerEvent) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("[data-row], .viewhead, input")) return;
    const el = box.current!;
    const r = el.getBoundingClientRect();
    if (e.clientX > r.left + el.clientWidth) return;
    const keep = e.ctrlKey || e.shiftKey ? selected.ids : new Set<string>();
    if (!keep.size) select({ all: false, ids: new Set(), focus: -1, anchor: -1 });
    const x0 = e.clientX - r.left;
    const y0 = e.clientY - r.top + topRef.current;
    let last = "";
    let ex = e.clientX;
    let ey = e.clientY;
    const step = () => {
      const x1 = ex - r.left;
      const y1 = ey - r.top + topRef.current;
      const b = { x: Math.min(x0, x1), y: Math.min(y0, y1), w: Math.abs(x1 - x0), h: Math.abs(y1 - y0) };
      if (b.w + b.h < 6) return;
      setBand({ ...b, y: b.y });
      const l0 = Math.max(0, Math.floor((b.y - pad) / rowH));
      const l1 = Math.min(lines - 1, Math.floor((b.y + b.h - pad) / rowH));
      const cw = (el.clientWidth - 16) / cols;
      const c0 = mode === "grid" ? Math.max(0, Math.floor((b.x - 8) / cw)) : 0;
      const c1 = mode === "grid" ? Math.min(cols - 1, Math.floor((b.x + b.w - 8) / cw)) : 0;
      const sig = `${l0} ${l1} ${c0} ${c1}`;
      if (sig === last) return;
      last = sig;
      if (l1 < l0) return select({ all: false, ids: new Set(keep), focus: -1, anchor: -1 });
      void source.ids(l0 * cols, Math.min(source.total - 1, l1 * cols + cols - 1)).then((ids) => {
        if (last !== sig) return;
        const set = new Set(keep);
        ids.forEach((id, k) => k % cols >= c0 && k % cols <= c1 && set.add(id));
        select({ all: false, ids: set, focus: l1 * cols + c0, anchor: l0 * cols + c0 });
      });
    };
    const move = (m: PointerEvent) => ((ex = m.clientX), (ey = m.clientY), step());
    // Holding the pointer near an edge keeps scrolling.
    const timer = window.setInterval(() => {
      const d = ey < r.top + 24 ? ey - r.top - 24 : ey > r.bottom - 24 ? ey - r.bottom + 24 : 0;
      if (d) (scrollTo(topRef.current + d * 0.6), step());
    }, 16);
    const up = () => {
      window.clearInterval(timer);
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      last = last || "-";
      setBand(null);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const down = (e: React.MouseEvent, r: Row) => {
    if (e.button === 1) return;
    // Rows can be dragged, so a press on one doesn't move the keyboard here by itself.
    box.current?.focus({ preventScroll: true });
    if (e.shiftKey) void range(selected.anchor < 0 ? r.i : selected.anchor, r.i, e.ctrlKey);
    else if (e.ctrlKey) toggle(r);
    else if (!picked(selected, r.id)) select({ all: false, ids: new Set([r.id]), focus: r.i, anchor: r.i });
  };
  const click = (e: React.MouseEvent, r: Row) => {
    // A click on one of several selected items means that one; a drag means all of them.
    if (!e.shiftKey && !e.ctrlKey && e.detail < 2 && howMany(selected, source.total) > 1) select({ all: false, ids: new Set([r.id]), focus: r.i, anchor: r.i });
  };

  const out: ReactNode[] = [];
  const shift = view.top - view.top / scale;
  const cw = (view.w - 16) / cols;
  for (let i = from; i < to; i++) {
    const raw = source.row(i);
    const r = raw && at(raw, i);
    const line = Math.floor(i / cols);
    const style = { transform: `translate(${mode === "grid" ? 8 + (i % cols) * cw : 0}px, ${line * rowH + pad - shift}px)`, width: mode === "grid" ? cw : undefined, height: rowH };
    if (!r) {
      out.push(<div key={`e${i}`} className={`blank ${mode}`} style={style} />);
      continue;
    }
    const path = source.path(r.id);
    out.push(
      <div
        key={r.id}
        id={`r${i}`}
        data-row
        data-focus={selected.focus === i ? 1 : undefined}
        data-target={r.folder ? path : undefined}
        role="option"
        aria-selected={picked(selected, r.id)}
        aria-posinset={i + 1}
        aria-setsize={source.total}
        className={`item ${mode} ${picked(selected, r.id) ? "sel" : ""} ${r.hidden ? "dim" : ""} ${cut.has(path) ? "cut" : ""}`}
        style={style}
        draggable={p.renaming !== r.id}
        onMouseDown={(e) => down(e, r)}
        onClick={(e) => click(e, r)}
        onDoubleClick={() => p.open(r)}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          if (!picked(selected, r.id)) select({ all: false, ids: new Set([r.id]), focus: i, anchor: i });
          p.menu(e.clientX, e.clientY, r);
        }}
        onDragStart={(e) => startDrag(e, source, picked(selected, r.id) ? selected : { all: false, ids: new Set([r.id]), focus: i, anchor: i })}
        onDragEnd={() => ((drag.sel = null), (drag.from = null))}
        {...(r.folder ? dropOn(path) : {})}
      >
        <Cells r={r} path={path} mode={mode} cell={p.cell} places={!!p.places} plain={!!p.plain} renaming={p.renaming === r.id} rename={(id, name) => (box.current?.focus({ preventScroll: true }), p.rename?.(id, name))} />
      </div>,
    );
  }

  const head = (by: SortBy, label: string, cls: string) => (
    <button className={cls} disabled={!p.sort} aria-sort={p.sort?.by === by ? (p.sort.descending ? "descending" : "ascending") : undefined} onClick={() => p.sort?.set(by)} tabIndex={-1}>
      {label}
      {p.sort?.by === by && (p.sort.descending ? <ArrowDown size={12} /> : <ArrowUp size={12} />)}
    </button>
  );
  return (
    <div className={`fileview ${mode} ${p.places ? "places" : ""}`}>
      {mode === "list" && (
        <div className="viewhead" style={{ height: HEAD }}>
          {head("name", "Name", "c-name")}
          {p.places && <button className="c-place" disabled tabIndex={-1}>Folder</button>}
          {head("size", "Size", "c-size")}
          {head("type", "Type", "c-type")}
          {head("modified", "Changed", "c-when")}
        </div>
      )}
      <div
        ref={box}
        className="scroll"
        tabIndex={0}
        role="listbox"
        aria-multiselectable
        aria-label="Files"
        aria-activedescendant={selected.focus >= from && selected.focus < to ? `r${selected.focus}` : undefined}
        onScroll={(e) => {
          const t = e.currentTarget.scrollTop * scale;
          if (Math.abs(t - topRef.current) < scale + 0.5) return;
          topRef.current = t;
          setView((v) => ({ ...v, top: t }));
        }}
        onKeyDown={key}
        onPointerDown={bandDown}
        onContextMenu={(e) => {
          e.preventDefault();
          if ((e.target as HTMLElement).closest("[data-row]")) return;
          select({ all: false, ids: new Set(), focus: -1, anchor: -1 });
          p.menu(e.clientX, e.clientY, null);
        }}
        {...(source.dir ? dropOn(source.dir) : {})}
      >
        <div className="tall" style={{ height: source.total ? tall : undefined }}>
          {out}
          {band && <div className="band" style={{ left: band.x, top: band.y - shift, width: band.w, height: band.h }} />}
        </div>
      </div>
      {!source.total && !source.loading && !source.error && <div className="hollow">{p.empty}</div>}
      {source.error && (
        <div className="hollow">
          {source.error.kind === "permissionDenied" ? <Lock size={34} /> : <FolderSearch size={34} />}
          <b>{source.error.message}</b>
        </div>
      )}
    </div>
  );
}

const Cells = memo(function Cells({ r, path, mode, cell, places, plain, renaming, rename }: { r: Row; path: string; mode: "list" | "grid"; cell: number; places: boolean; plain: boolean; renaming: boolean; rename?: (id: string, name: string | null) => void }) {
  const icon = <FileIcon path={path} family={r.family} ext={r.ext} size={mode === "grid" ? cell : 22} modified={r.modified} link={r.link} broken={r.broken} plain={plain} />;
  const name = renaming ? <NameBox r={r} done={(n) => rename?.(r.id, n)} /> : null;
  if (mode === "grid")
    return (
      <>
        {icon}
        {name ?? (
          <span className="g-name" title={r.name}>
            {r.name}
          </span>
        )}
      </>
    );
  return (
    <>
      <span className="c-name">
        {icon}
        {name ?? <span title={r.name}>{r.name}</span>}
      </span>
      {places && (
        <span className="c-place" title={readable(parentOf(path))}>
          {readable(parentOf(path))}
        </span>
      )}
      <span className="c-size">{r.folder || !r.known ? "" : sizeText(r.size)}</span>
      <span className="c-type">{r.broken ? "Broken link" : typeName(r)}</span>
      <span className="c-when">{r.known ? when(r.modified) : ""}</span>
    </>
  );
});

function NameBox({ r, done }: { r: Row; done: (name: string | null) => void }) {
  const [text, setText] = useState(r.name);
  const over = useRef(false);
  const end = (v: string | null) => {
    if (over.current) return;
    over.current = true;
    done(v !== null && v !== r.name && v.trim() ? v : null);
  };
  return (
    <input
      className="namebox"
      autoFocus
      spellCheck={false}
      value={text}
      aria-label="New name"
      onFocus={(e) => {
        const dot = r.folder || !r.ext ? -1 : r.name.length - r.ext.length - 1;
        e.currentTarget.setSelectionRange(0, dot > 0 ? dot : r.name.length);
      }}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => end(text)}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") end(text);
        if (e.key === "Escape") end(null);
      }}
      onMouseDown={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
    />
  );
}
