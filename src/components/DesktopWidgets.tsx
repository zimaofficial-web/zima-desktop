// Desktop-widgets board (`?window=desk`, Windows and Linux on X11): a transparent, click-through overlay over the
// whole work area holding draggable cards. Each card remembers where it was dropped, its size and whether it
// is shown (localStorage, so it survives restarts). The empty space between
// cards stays click-through: only each card's rectangle is reported as interactive (registerHitElement),
// and the whole window captures the mouse only while a card is being dragged (pushDragCapture).

import { Check, GripVertical, LayoutGrid, Plus, Scaling, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { SIZES } from "../engine/ThemeEngine";
import { useI18n } from "../i18n";
import { useLocalState, useSettings } from "../lib/hooks";
import { ipc, subscribe } from "../lib/ipc";
import { IS_WINDOWS } from "../lib/platform";
import { useDeskGlass } from "../lib/deskGlass";
import { DESK_WIDGETS, DESK_ZOOM, arrange, clampCard, clearAll, defaultLayout, dockInsets, fromOldLayout, nextSize, show, snap, withDefaults, type Board, type DeskLayout, type DeskWidgetId, type Insets } from "../lib/deskLayout";
import { registerHitElement, pushDragCapture } from "../lib/hitRegions";
import type { LayoutItem, Span, WidgetProps } from "../types/zima";
import { BatteryTile, BigClockTile, MonthTile, PhotoTile, PlayerTile, SystemTile } from "../widgets/DeskTiles";
import { ClockWidget } from "../widgets/UtilityWidgets";
import { MediaController } from "../widgets/MediaController";
import { WeatherWidget } from "../widgets/WeatherWidget";
import { MusicDesk, type MusicMode } from "./MusicDesk";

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
const LAYOUT_KEY = "zima.desk.layout.2";
/** Until 1.1.15, with other card sizes. */
const OLD_LAYOUT_KEY = "zima.desk.layout";
const MUSIC_KEY = "zima.desk.music";
/** Until 1.1.15: the sound bars, on or off. */
const OLD_BARS_KEY = "zima.desk.bars";
const spanOf = (id: DeskWidgetId): Span => SPAN[id] ?? "3x1";

function instance(id: DeskWidgetId): LayoutItem {
  return { instanceId: `desk-${id}`, widgetId: id, span: spanOf(id) };
}

/** Windows and desktop icons turned to the sides after a click on the wallpaper: how much of each side they take. */
interface Aside {
  left: number;
  right: number;
  away: boolean;
}

/** One draggable card: the widget in its own glass tile, with a grip + close that appear on hover. */
function DeskCard({ id, layout, setLayout, bar, clear }: { clear: number; id: DeskWidgetId; layout: DeskLayout; setLayout: (fn: (p: DeskLayout) => DeskLayout) => void; bar: Insets }) {
  const { t } = useI18n();
  const ref = useRef<HTMLDivElement | null>(null);
  const barRef = useRef(bar);
  barRef.current = bar;
  const layoutRef = useRef(layout);
  layoutRef.current = layout;
  const pos = layout[id];
  const Widget = COMPONENT[id];

  // Report this card's rectangle as interactive, so clicks off the card fall through to the desktop.
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    return registerHitElement(el);
  }, []);

  // Once the card has a real size, pull it fully onto the board (fixes a default or a saved spot that
  // lands off-screen — e.g. a smaller monitor than last time — or under a bar that stays on screen).
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    // offsetWidth, not the bounding box: the card is still scaled down by its entrance animation. Again whenever the
    // card or the board changes size (a longer song title, another resolution).
    const settle = () => {
      const [w, h] = [el.offsetWidth, el.offsetHeight];
      if (w <= 0 || h <= 0) return;
      setLayout((p) => {
        const next = clampCard(p[id].x, p[id].y, w, h, window.innerWidth, window.innerHeight, 12, barRef.current);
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
  }, [bar.top, bar.right, bar.bottom, bar.left]);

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
      const to = snap(id, ev.clientX - offX, ev.clientY - offY, layoutRef.current);
      const next = clampCard(to.x, to.y, w, h, window.innerWidth, window.innerHeight, 12, barRef.current);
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

  const zoom = DESK_ZOOM[pos.size];
  // Where the wallpaper's copy lies under this card, in the card's own (zoomed) px.
  const glass = { "--gx": `${-(pos.x + clear) / zoom}px`, "--gy": `${-pos.y / zoom}px`, "--gw": `${window.innerWidth / zoom}px`, "--gh": `${window.innerHeight / zoom}px` };

  return (
    <div ref={ref} className="lb-desk-card pointer-events-auto absolute" data-desk={id} style={{ left: pos.x, top: pos.y, translate: `${clear}px 0` }}>
      <div style={{ zoom, ...glass } as React.CSSProperties}>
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

/** Bottom-centre "+", above the bar when that is at the bottom: every card with a tick when it is on the board, the sound
 * bars, and the desktop icons, for a desktop with the cards alone. */
function AddButton({ board, layout, setLayout, music, setMusic, above }: { board: () => Board; layout: DeskLayout; setLayout: (fn: (p: DeskLayout) => DeskLayout) => void; music: MusicMode; setMusic: (mode: MusicMode) => void; above: number }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const [iconsHidden, setIconsHidden] = useState(false);
  useEffect(() => {
    if (open) void ipc.desktopIconsVisible().then((v) => setIconsHidden(!v)).catch(() => undefined);
  }, [open]);
  const ref = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    return registerHitElement(el, open);
  }, [open]);
  // The menu stands outside the button's own rectangle.
  const menu = useRef<HTMLDivElement | null>(null);
  useEffect(() => (menu.current ? registerHitElement(menu.current, true) : undefined), [open]);
  const item = (key: string, label: string, on: boolean, change: () => void) => (
    <button key={key} role="menuitemcheckbox" aria-checked={on} className="lb-desk-add-item" onClick={change}>
      <span className="inline-flex w-5 shrink-0">{on && <Check size={14} strokeWidth={2.6} />}</span>
      {label}
    </button>
  );
  return (
    <div ref={ref} className="lb-desk-add pointer-events-auto absolute left-1/2 -translate-x-1/2" style={{ bottom: 24 + above }}>
      {open && (
        <div ref={menu} className="lb-desk-add-menu" role="menu">
          {DESK_WIDGETS.map((id) =>
            item(id, t(`desk.widget.${id}`), layout[id].shown, () =>
              setLayout((p) => (p[id].shown ? { ...p, [id]: { ...p[id], shown: false } } : show(id, p, board()))),
            ),
          )}
          <button role="menuitem" className="lb-desk-add-item" onClick={() => setLayout((p) => arrange(p, board()))}>
            <span className="inline-flex w-5 shrink-0"><LayoutGrid size={14} strokeWidth={2.4} /></span>
            {t("desk.tidy")}
          </button>
          {item("music", t("desk.music"), music === "full", () => setMusic(music === "full" ? "off" : "full"))}
          {item("bars", t("desk.bars"), music === "bars", () => setMusic(music === "bars" ? "off" : "bars"))}
          {item("clean", t("desk.clean"), iconsHidden, () => {
            setIconsHidden(!iconsHidden);
            void ipc.setDesktopIcons(iconsHidden).catch(() => setIconsHidden(iconsHidden));
          })}
        </div>
      )}
      <button className="lb-desk-add-btn" onClick={() => setOpen((o) => !o)} aria-label={t("desk.add")} title={t("desk.add")} aria-expanded={open}>
        <Plus size={16} strokeWidth={2.6} />
      </button>
    </div>
  );
}

/** How often a file that landed under a card meanwhile is looked for. */
const ROOM_EVERY_MS = 20_000;

/** The desktop icons make room: those under a card move to the left edge, and go back once no card is in their way. */
function useRoomForCards(board: React.RefObject<HTMLDivElement | null>, layout: DeskLayout, bar: Insets, away: boolean) {
  const cards = DESK_WIDGETS.filter((id) => layout[id].shown);
  const key = JSON.stringify([cards.map((id) => [id, layout[id]]), bar]);
  useEffect(() => {
    const root = board.current;
    // Turned to the side, the icons are in nobody's way, and the cards aren't where they belong.
    if (!root || away || !IS_WINDOWS) return;
    const tell = () => {
      const px = (v: number) => Math.round(v * window.devicePixelRatio);
      const [w, h] = [window.innerWidth, window.innerHeight];
      const rects = [...root.querySelectorAll<HTMLElement>("[data-desk]")].map((el) => {
        const r = el.getBoundingClientRect();
        return [r.left, r.top, r.right, r.bottom].map(px);
      });
      const strips = [
        [0, 0, w, bar.top],
        [w - bar.right, 0, w, h],
        [0, h - bar.bottom, w, h],
        [0, 0, bar.left, h],
      ].filter(([l, t, r, b]) => r > l && b > t);
      void ipc.deskMakeRoom(rects, strips.map((s) => s.map(px))).catch(() => undefined);
    };
    // A moment after the last change: not at every step of a drag, and once a new card has its size.
    let timer = 0;
    const soon = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(tell, 600);
    };
    const ro = new ResizeObserver(soon);
    root.querySelectorAll("[data-desk]").forEach((el) => ro.observe(el));
    window.addEventListener("resize", soon);
    const again = window.setInterval(tell, ROOM_EVERY_MS);
    // And once more when Zima has just hidden the Windows taskbar: Explorer lays its icons out again after that.
    const settled = window.setTimeout(tell, 5000);
    soon();
    return () => {
      window.clearTimeout(timer);
      window.clearTimeout(settled);
      window.clearInterval(again);
      window.removeEventListener("resize", soon);
      ro.disconnect();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, away]);
}

export function DesktopWidgets() {
  const settings = useSettings();
  const board = useRef<HTMLDivElement | null>(null);
  const [raw, setRaw] = useLocalState<Partial<Record<string, { x: number; y: number; shown: boolean }>> | null>(LAYOUT_KEY, null);
  const [oldBars] = useLocalState(OLD_BARS_KEY, false);
  const [music, setMusic] = useLocalState<MusicMode>(MUSIC_KEY, oldBars ? "bars" : "off");
  const [old] = useLocalState<typeof raw>(OLD_LAYOUT_KEY, null);
  const glass = useDeskGlass();
  const barHeight = SIZES[settings?.size ?? "medium"].height;
  const bar = dockInsets(settings, barHeight, true);
  const size = (): Board => ({ w: window.innerWidth, h: window.innerHeight, bar });
  // Until a card is touched, the arrangement follows the screen and the bar.
  const read = (saved: typeof raw) => (saved ? withDefaults(saved) : old ? fromOldLayout(old, size()) : defaultLayout(size()));
  const layout = read(raw);
  const setLayout = (fn: (p: DeskLayout) => DeskLayout) => setRaw((p) => {
    const was = read(p);
    const next = fn(was);
    return next === was ? p : next;
  });
  const [aside, setAside] = useState<Aside>({ left: 0, right: 0, away: false });
  useEffect(
    () => subscribe("desk:aside", (a) => setAside({ left: a.left / window.devicePixelRatio, right: a.right / window.devicePixelRatio, away: a.away })),
    [],
  );
  useRoomForCards(board, layout, bar, aside.away);

  // The board is created hidden; tell the backend its page has painted so it is shown (no cold-boot flash).
  useEffect(() => {
    ipc.overlayReady().catch(() => undefined);
  }, []);

  const moves = clearAll(layout, window.innerWidth, aside);
  const vars = glass && { "--desk-glass": glass.image, "--desk-veil": glass.veil, "--desk-ink": glass.ink, ...(glass.accent && { "--desk-accent": glass.accent, "--desk-vivid": glass.vivid }) };

  return (
    <div ref={board} className="lb-desk-board pointer-events-none fixed inset-0 overflow-hidden" style={vars as React.CSSProperties}>
      {music !== "off" && <MusicDesk mode={music} layout={layout} picture={glass?.stamp} lift={dockInsets(settings, barHeight, false).bottom} onUnavailable={() => setMusic("off")} />}
      {DESK_WIDGETS.filter((id) => layout[id].shown).map((id) => (
        <DeskCard key={id} id={id} layout={layout} setLayout={setLayout} bar={bar} clear={moves[id] ?? 0} />
      ))}
      <AddButton board={size} layout={layout} setLayout={setLayout} music={music} setMusic={setMusic} above={dockInsets(settings, barHeight, false).bottom} />
    </div>
  );
}
