// The Controls card: every widget the current Look keeps off the bar (lib/barSet.ts), behind one button. The widgets stay
// mounted while it is closed, so their timers, alerts and data go on as they did on the bar.

import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type MouseEvent, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { clamp } from "../lib/format";
import { useHitRegion } from "../lib/hitRegions";
import type { DockPosition } from "../types/zima";
import { placeBeside } from "./ui";

const WIDTH = 372;

export function ControlsCard(props: {
  anchor: RefObject<HTMLElement | null>;
  open: boolean;
  onClose: () => void;
  position: DockPosition;
  label: string;
  onContextMenu: (e: MouseEvent) => void;
  children: ReactNode;
}) {
  const { anchor, open, onClose, position } = props;
  const ref = useRef<HTMLDivElement | null>(null);
  const [style, setStyle] = useState<CSSProperties>({});
  useHitRegion(ref, open, true);

  useLayoutEffect(() => {
    const el = anchor.current;
    if (!open || !el) return;
    const place = () => {
      const r = el.getBoundingClientRect();
      const left = clamp(r.left + r.width / 2 - WIDTH / 2, 8, Math.max(8, window.innerWidth - WIDTH - 8));
      setStyle(
        position === "left" || position === "right"
          ? { ...placeBeside(r, WIDTH, ref.current?.offsetHeight ?? 0, position), maxHeight: window.innerHeight - 16 }
          : position === "bottom"
            ? { left, bottom: window.innerHeight - r.top + 12, maxHeight: r.top - 20 }
            : { left, top: r.bottom + 12, maxHeight: window.innerHeight - r.bottom - 20 },
      );
    };
    place();
    const ro = new ResizeObserver(place);
    ro.observe(el.closest(".lb-pill") ?? el, { box: "border-box" });
    window.addEventListener("resize", place);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", place);
    };
  }, [open, anchor, position]);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => {
      const target = e.target as Element;
      // A widget's own flyout or menu, opened from the card, belongs to it.
      if (ref.current?.contains(target) || anchor.current?.contains(target) || target.closest?.('.lb-pop, [role="menu"]')) return;
      onClose();
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("pointerdown", onDown, true);
    document.addEventListener("keydown", onKey);
    window.addEventListener("blur", onClose);
    return () => {
      document.removeEventListener("pointerdown", onDown, true);
      document.removeEventListener("keydown", onKey);
      window.removeEventListener("blur", onClose);
    };
  }, [open, onClose, anchor]);

  return createPortal(
    <div
      ref={ref}
      role="group"
      aria-label={props.label}
      data-testid="controls-card"
      className={`lb-menu lb-controls fixed z-40${open ? " lb-pop" : ""}`}
      style={{ ...style, width: WIDTH, display: open ? undefined : "none" }}
      onContextMenu={props.onContextMenu}
    >
      {props.children}
    </div>,
    document.body,
  );
}
