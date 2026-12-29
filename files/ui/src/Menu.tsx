// The right-click menu. Works from the keyboard: arrows, Enter, Esc, first letters.

import { Check, ChevronRight, type LucideIcon } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

export interface Item {
  label: string;
  icon?: LucideIcon;
  image?: string | null;
  keys?: string;
  checked?: boolean;
  danger?: boolean;
  disabled?: boolean;
  line?: boolean;
  sub?: Item[] | (() => Promise<Item[]>);
  run?: () => void;
}
interface Open {
  x: number;
  y: number;
  items: Item[];
}
let show: ((o: Open | null) => void) | null = null;
export const openMenu = (x: number, y: number, items: Item[]): void => show?.({ x, y, items });
export function menuAt(el: Element, items: Item[]): void {
  const r = el.getBoundingClientRect();
  openMenu(r.left, r.bottom + 4, items);
}

export function MenuHost() {
  const [open, setOpen] = useState<Open | null>(null);
  const before = useRef<Element | null>(null);
  show = (o) => {
    if (o && !open) before.current = document.activeElement;
    setOpen(o);
  };
  if (!open) return null;
  const close = () => {
    setOpen(null);
    (before.current as HTMLElement | null)?.focus?.();
  };
  return createPortal(
    <div className="menuback" onPointerDown={(e) => e.target === e.currentTarget && close()} onContextMenu={(e) => (e.preventDefault(), e.target === e.currentTarget && close())}>
      <List key={`${open.x} ${open.y}`} {...open} close={close} back={close} />
    </div>,
    document.body,
  );
}

function List({ x, y, items, close, back, left }: Open & { close: () => void; back: () => void; left?: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x, y });
  const [sub, setSub] = useState<{ i: number; x: number; y: number; left: number; items: Item[] } | null>(null);
  useLayoutEffect(() => {
    const r = ref.current!.getBoundingClientRect();
    const room = window.innerWidth - 8;
    setPos({ x: x + r.width > room ? Math.max(8, (left ?? x) - r.width) : x, y: Math.max(8, Math.min(y, window.innerHeight - r.height - 8)) });
    ref.current!.focus();
  }, [x, y, left, items]);
  const buttons = () => [...ref.current!.querySelectorAll<HTMLButtonElement>(":scope > button:not(:disabled)")];
  const enter = async (i: number, el: HTMLElement) => {
    const it = items[i]!;
    if (!it.sub) return;
    const r = el.getBoundingClientRect();
    const list = typeof it.sub === "function" ? await it.sub() : it.sub;
    if (el.isConnected) setSub({ i, x: r.right - 2, y: r.top - 6, left: r.left + 2, items: list.length ? list : [{ label: "Nothing here", disabled: true }] });
  };
  const key = (e: React.KeyboardEvent) => {
    e.stopPropagation();
    const b = buttons();
    const at = b.indexOf(document.activeElement as HTMLButtonElement);
    const move = (n: number) => b[(n + b.length) % b.length]?.focus();
    if (e.key === "ArrowDown") move(at + 1);
    else if (e.key === "ArrowUp") move(at < 0 ? -1 : at - 1);
    else if (e.key === "Home") move(0);
    else if (e.key === "End") move(-1);
    else if (e.key === "Escape" || e.key === "ArrowLeft") back();
    else if (e.key === "ArrowRight" && at >= 0) b[at]!.dataset.sub && b[at]!.click();
    else if (e.key.length === 1 && e.key !== " ") {
      const k = e.key.toLowerCase();
      const n = [...b.slice(at + 1), ...b.slice(0, at + 1)].find((x) => x.textContent?.toLowerCase().startsWith(k));
      n?.focus();
    } else return;
    e.preventDefault();
  };
  return (
    <>
      <div ref={ref} className="menu" role="menu" tabIndex={-1} style={{ left: pos.x, top: pos.y }} onKeyDown={key}>
        {items.map((it, i) => (
          <button
            key={i}
            role="menuitem"
            data-sub={it.sub ? 1 : undefined}
            className={`${it.danger ? "danger" : ""} ${it.line ? "line" : ""} ${sub?.i === i ? "on" : ""}`}
            disabled={it.disabled}
            onPointerEnter={(e) => {
              e.currentTarget.focus();
              if (it.sub) void enter(i, e.currentTarget);
              else setSub(null);
            }}
            onClick={(e) => {
              if (it.sub) return void enter(i, e.currentTarget);
              close();
              it.run?.();
            }}
          >
            <i>{it.checked ? <Check size={14} /> : it.image ? <img src={it.image} width={16} height={16} alt="" /> : it.icon ? <it.icon size={15} /> : null}</i>
            <span>{it.label}</span>
            {it.keys && <kbd>{it.keys}</kbd>}
            {it.sub && <ChevronRight size={14} />}
          </button>
        ))}
      </div>
      {sub && <List {...sub} close={close} back={() => (setSub(null), ref.current?.querySelectorAll<HTMLButtonElement>(":scope > button")[sub.i]?.focus())} />}
    </>
  );
}

/** Closes menus when the window loses focus. */
export function useMenuBlur(): void {
  useEffect(() => {
    const f = () => show?.(null);
    window.addEventListener("blur", f);
    return () => window.removeEventListener("blur", f);
  }, []);
}
