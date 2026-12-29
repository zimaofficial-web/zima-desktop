// Desktop-widgets board (`?window=desk`, Windows): a transparent, click-through overlay over the
// whole work area holding draggable cards. Each card remembers where it was dropped, its size and whether it
// is shown (localStorage, so it survives restarts). The empty space between
// cards stays click-through: only each card's rectangle is reported as interactive (registerHitElement),
// and the whole window captures the mouse only while a card is being dragged (pushDragCapture).

import { Check, GripVertical, Plus, Scaling, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { useLocalState } from "../lib/hooks";
import { ipc } from "../lib/ipc";
import { clamp } from "../lib/format";
import { DESK_WIDGETS, DESK_ZOOM, clampCard, nextSize, withDefaults, type DeskLayout, type DeskWidgetId } from "../lib/deskLayout";
import { registerHitElement, pushDragCapture } from "../lib/hitRegions";
import type { LayoutItem, Span, WidgetProps } from "../types/zima";
import { BatteryTile, BigClockTile, MonthTile, PhotoTile, PlayerTile, SystemTile } from "../widgets/DeskTiles";
import { ClockWidget } from "../widgets/UtilityWidgets";
import { MediaController } from "../widgets/MediaController";
import { WeatherWidget } from "../widgets/WeatherWidget";
import { SoundBars } from "./SoundBars";

const SPAN: Partial<Record<DeskWidgetId, Span>> = { clock: "2x1", media: "3x1", weather: "3x1" };
const COMPONENT: Record<DeskWidgetId, React.ComponentType<WidgetProps>> = {
  clock: ClockWidget,
  media: MediaController,
  weather: WeatherWidget,
  bigclock: BigClockTile,
  month: MonthTile,
  photo: PhotoTile,
  photo2: PhotoTile,
  photo3: PhotoTile,
  battery: BatteryTile,
  system: SystemTile,
  player: PlayerTile,
};
const LAYOUT_KEY = "zima.desk.layout";
const BARS_KEY = "zima.desk.bars";
const spanOf = (id: DeskWidgetId): Span => SPAN[id] ?? "3x1";

function instance(id: DeskWidgetId): LayoutItem {
  return { instanceId: `desk-${id}`, widgetId: id, span: spanOf(id) };
}

/** One draggable card: the widget in its own glass tile, with a grip + close that appear on hover. */
function DeskCard({ id, layout, setLayout }: { id: DeskWidgetId; layout: DeskLayout; setLayout: (fn: (p: DeskLayout) => DeskLayout) => void }) {
  const { t } = useI18n();
  const ref = useRef<HTMLDivElement | null>(null);
  const pos = layout[id];
  const Widget = COMPONENT[id];

  // Report this card's rectangle as interactive, so clicks off the card fall through to the desktop.
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    return registerHitElement(el);
  }, []);

  // Once the card has a real size, pull it fully onto the board (fixes a default or a saved spot that
  // lands off-screen — e.g. a smaller monitor than last time, or over the desktop icons).
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    // offsetWidth, not the bounding box: the card is still scaled down by its entrance animation. Again whenever the
    // card or the board changes size (a longer song title, another resolution).
    const settle = () => {
      const [w, h] = [el.offsetWidth, el.offsetHeight];
      if (w <= 0 || h <= 0) return;
      setLayout((p) => {
        const next = clampCard(p[id].x, p[id].y, w, h, window.innerWidth, window.innerHeight);
        if (Math.round(next.x) === Math.round(p[id].x) && Math.round(next.y) === Math.round(p[id].y)) return p;
        return { ...p, [id]: { ...p[id], x: next.x, y: next.y } };
      });
    };
    const ro = new ResizeObserver(settle);
    ro.observe(el);
    window.addEventListener("resize", settle);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", settle);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const onGripDown = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const el = ref.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const offX = e.clientX - rect.left;
    const offY = e.clientY - rect.top;
    const w = rect.width;
    const h = rect.height;
    const move = (ev: PointerEvent) => {
      const next = clampCard(ev.clientX - offX, ev.clientY - offY, w, h, window.innerWidth, window.innerHeight);
      setLayout((p) => ({ ...p, [id]: { ...p[id], x: next.x, y: next.y } }));
    };
    // Capture the whole window during the drag (so the pointer never slips through a click-through gap),
    // and end cleanly on pointerup / cancel / lost focus.
    const release = pushDragCapture(() => stop());
    const stop = () => {
      window.removeEventListener("pointermove", move);
      release();
    };
    window.addEventListener("pointermove", move);
  };

  return (
    <div ref={ref} className="lb-desk-card pointer-events-auto absolute" data-desk={id} style={{ left: pos.x, top: pos.y }}>
      <div style={{ zoom: DESK_ZOOM[pos.size] }}>
        <Widget instance={instance(id)} span={spanOf(id)} desk />
      </div>
      <div className="lb-desk-tools">
        <button
          className="lb-desk-tool"
          onPointerDown={onGripDown}
          aria-label={t("desk.move")}
          title={t("desk.move")}
          style={{ cursor: "grab", touchAction: "none" }}
        >
          <GripVertical size={13} strokeWidth={2.4} />
        </button>
        <button
          className="lb-desk-tool"
          onClick={() => setLayout((p) => ({ ...p, [id]: { ...p[id], size: nextSize(p[id].size) } }))}
          aria-label={t("desk.size")}
          title={t("desk.size")}
        >
          <Scaling size={13} strokeWidth={2.4} />
        </button>
        <button
          className="lb-desk-tool"
          onClick={() => setLayout((p) => ({ ...p, [id]: { ...p[id], shown: false } }))}
          aria-label={t("desk.hide")}
          title={t("desk.hide")}
        >
          <X size={13} strokeWidth={2.6} />
        </button>
      </div>
    </div>
  );
}

/** Bottom-centre "+": every card with a tick when it is on the board, and the sound bars. */
function AddButton({ layout, setLayout, bars, setBars }: { layout: DeskLayout; setLayout: (fn: (p: DeskLayout) => DeskLayout) => void; bars: boolean; setBars: (on: boolean) => void }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    return registerHitElement(el, open);
  }, [open]);
  const item = (key: string, label: string, on: boolean, change: () => void) => (
    <button key={key} role="menuitemcheckbox" aria-checked={on} className="lb-desk-add-item" onClick={change}>
      <span className="inline-flex w-5 shrink-0">{on && <Check size={14} strokeWidth={2.6} />}</span>
      {label}
    </button>
  );
  return (
    <div ref={ref} className="lb-desk-add pointer-events-auto absolute left-1/2 -translate-x-1/2" style={{ bottom: 24 }}>
      {open && (
        <div className="lb-desk-add-menu" role="menu">
          {DESK_WIDGETS.map((id) =>
            item(id, t(`desk.widget.${id}`), layout[id].shown, () =>
              // A card comes back where it was, nudged onto the visible board.
              setLayout((p) => ({ ...p, [id]: { ...p[id], shown: !p[id].shown, x: clamp(p[id].x, 12, window.innerWidth - 120), y: clamp(p[id].y, 12, window.innerHeight - 120) } })),
            ),
          )}
          {item("bars", t("desk.bars"), bars, () => setBars(!bars))}
        </div>
      )}
      <button className="lb-desk-add-btn" onClick={() => setOpen((o) => !o)} aria-label={t("desk.add")} title={t("desk.add")} aria-expanded={open}>
        <Plus size={16} strokeWidth={2.6} />
      </button>
    </div>
  );
}

export function DesktopWidgets() {
  const [raw, setRaw] = useLocalState<Partial<Record<string, { x: number; y: number; shown: boolean }>> | null>(LAYOUT_KEY, null);
  const [bars, setBars] = useLocalState(BARS_KEY, false);
  const layout = withDefaults(raw);
  const setLayout = (fn: (p: DeskLayout) => DeskLayout) => setRaw((p) => fn(withDefaults(p)));

  // The board is created hidden; tell the backend its page has painted so it is shown (no cold-boot flash).
  useEffect(() => {
    ipc.overlayReady().catch(() => undefined);
  }, []);

  return (
    <div className="pointer-events-none fixed inset-0 overflow-hidden">
      {bars && <SoundBars />}
      {DESK_WIDGETS.filter((id) => layout[id].shown).map((id) => (
        <DeskCard key={id} id={id} layout={layout} setLayout={setLayout} />
      ))}
      <AddButton layout={layout} setLayout={setLayout} bars={bars} setBars={setBars} />
    </div>
  );
}
