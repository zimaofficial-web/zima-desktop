import { getCurrentWindow } from "@tauri-apps/api/window";
import { Clock, Copy as Restore, FilePen, Download, Eject, FileText, Folder, HardDrive, House, Image as Picture, Keyboard, Menu as Burger, Minus, Monitor, Music, Network, Plug, Plus, Server, Settings as Cog, Square, Trash2, Usb, Video, X, type LucideIcon } from "lucide-react";
import { lazy, Suspense, useEffect, useState } from "react";
import { api, BIN, baseOf, on, type Drive, type Place, type Volume } from "./api";
import { connect, keys, LoginBox, settings } from "./dialogs";
import { dropOn } from "./dnd";
import { size } from "./format";
import { Guard } from "./Guard";
import { Mark } from "./icons";
import { Corner } from "./Jobs";
import { MenuHost, menuAt, openMenu, useMenuBlur, type Item } from "./Menu";
import { addressBox, handlers, PaneView, type Command } from "./Pane";
import { closeTab, currentPane, currentTab, fail, focusPane, folderOf, get, go, goBack, goForward, openTab, set, setting, stepTab, toast, toggleSplit, undo, use, type Tab, type Where } from "./store";

const Term = lazy(() => import("./Term"));
const win = getCurrentWindow();

export function App() {
  const tabs = use((s) => s.tabs);
  const tab = use((s) => s.tab);
  const dialogs = use((s) => s.dialogs);
  const login = use((s) => s.login);
  const terminal = use((s) => s.terminal);
  const s = use((x) => x.settings);
  const admin = use((x) => x.admin);
  useMenuBlur();
  useKeys();
  useLook(s.theme ?? "system", s.accent);
  const now = tabs.find((t) => t.id === tab);
  // The last tab closed: so does the window.
  useEffect(() => void (tabs.length === 0 && win.close()), [tabs.length]);
  return (
    <div className="window">
      <Edges />
      {(s.sidebar ?? true) && <Sidebar />}
      <main>
        <TitleBar tabs={tabs} tab={tab} />
        {admin && <div className="strip bad">You are running Zima Files as the administrator. Mistakes here can break the system.</div>}
        <div className={`panes ${now && now.panes.length > 1 ? "two" : ""}`}>{now?.panes.map((p, i) => <Guard key={p.id}><PaneView pane={p} active={i === now.active} split={now.panes.length > 1} /></Guard>)}</div>
        {terminal && <Guard><Suspense fallback={null}><Term /></Suspense></Guard>}
      </main>
      <Corner />
      {dialogs.map((d) => <Guard key={d.id}>{d.body(() => {})}</Guard>)}
      {login && <LoginBox key={login.id} l={login} />}
      <MenuHost />
    </div>
  );
}

// ------------------------------------------------------------------------------------------------------- window

const label = (w: Where, home: string): string => (w.t === "folder" ? (w.path === home ? "Home" : w.path === "/" ? "Computer" : baseOf(w.path)) : w.t === "search" ? `“${w.text}”` : w.t === "recent" ? "Recent" : w.t === "trash" ? BIN : w.t === "storage" ? `Space in ${baseOf(w.path)}` : `Duplicates in ${baseOf(w.path)}`);

function TitleBar({ tabs, tab }: { tabs: Tab[]; tab: number }) {
  const home = use((s) => s.home);
  const sidebar = use((s) => s.settings.sidebar) ?? true;
  const [big, setBig] = useState(false);
  const [held, setHeld] = useState<number | null>(null);
  useEffect(() => {
    const look = () => void win.isMaximized().then((m) => {
      setBig(m);
      document.documentElement.classList.toggle("max", m);
    }).catch(() => {});
    look();
    const off = win.onResized(look);
    return () => void off.then((f) => f());
  }, []);
  const title = tabs.find((t) => t.id === tab);
  const text = title ? label(title.panes[title.active]!.at, home) : "";
  useEffect(() => void win.setTitle(text ? `${text} – Zima Files` : "Zima Files").catch(() => {}), [text]);
  const drop = (over: number) => {
    if (held === null || held === over) return;
    set((s) => {
      const t = [...s.tabs];
      const i = t.findIndex((x) => x.id === held);
      const j = t.findIndex((x) => x.id === over);
      t.splice(j, 0, ...t.splice(i, 1));
      return { tabs: t };
    });
  };
  const more = (el: Element) =>
    menuAt(el, [
      { label: "New window", keys: "Ctrl N", run: () => void api.newWindow().catch(fail) },
      { label: "Sidebar", keys: "F9", checked: sidebar, run: () => setting({ sidebar: !sidebar }) },
      { label: "Preview panel", keys: "F11", checked: !!get().settings.preview, run: () => setting({ preview: !get().settings.preview }) },
      { label: "Terminal", keys: "F4", checked: get().terminal, run: () => set({ terminal: !get().terminal }) },
      { label: get().undo ? `Undo: ${get().undo}` : "Nothing to undo", keys: "Ctrl Z", line: true, disabled: !get().undo, run: () => void undo() },
      { label: "Connect to a server…", icon: Server, line: true, run: connect },
      { label: "Keyboard", icon: Keyboard, run: keys },
      { label: "Settings", icon: Cog, run: settings },
    ]);
  return (
    <header className="titlebar" onMouseDown={(e) => e.button === 0 && e.target === e.currentTarget && (e.detail === 2 ? void win.toggleMaximize() : void win.startDragging())}>
      <div className="tabs" role="tablist">
        {tabs.map((t) => (
          <div
            key={t.id}
            role="tab"
            aria-selected={t.id === tab}
            tabIndex={t.id === tab ? 0 : -1}
            className="tab"
            onMouseDown={(e) => {
              if (e.button === 1) return closeTab(t.id);
              if (e.button) return;
              set({ tab: t.id });
              setHeld(t.id);
              window.addEventListener("mouseup", () => setHeld(null), { once: true });
            }}
            onMouseEnter={() => drop(t.id)}
            onContextMenu={(e) => {
              e.preventDefault();
              openMenu(e.clientX, e.clientY, [
                { label: "Close tab", keys: "Ctrl W", run: () => closeTab(t.id) },
                { label: "Close the others", disabled: tabs.length < 2, run: () => set({ tabs: [t], tab: t.id }) },
                { label: "Open in new window", line: true, run: () => void api.newWindow(folderOf(t.panes[t.active]!.at)).then(() => closeTab(t.id)).catch(fail) },
              ]);
            }}
            onKeyDown={(e) => {
              if (e.key === "ArrowRight" || e.key === "ArrowLeft") stepTab(e.key === "ArrowRight" ? 1 : -1);
            }}
            {...(t.panes[t.active]!.at.t === "folder" ? dropOn(folderOf(t.panes[t.active]!.at)) : {})}
          >
            <span>{t.panes.map((p) => label(p.at, home)).join(" | ")}</span>
            <button className="ghost" aria-label="Close tab" tabIndex={-1} onMouseDown={(e) => e.stopPropagation()} onClick={() => closeTab(t.id)}><X size={13} /></button>
          </div>
        ))}
        <button className="ghost" aria-label="New tab" title="New tab" onClick={() => openTab({ t: "folder", path: get().home })}><Plus size={16} /></button>
      </div>
      <span className="grow" onMouseDown={(e) => e.button === 0 && (e.detail === 2 ? void win.toggleMaximize() : void win.startDragging())} />
      <button className="ghost" aria-label="Menu" onClick={(e) => more(e.currentTarget)}><Burger size={17} /></button>
      <div className="controls">
        <button aria-label="Minimise" onClick={() => void win.minimize()}><Minus size={16} /></button>
        <button aria-label={big ? "Restore" : "Maximise"} onClick={() => void win.toggleMaximize()}>{big ? <Restore size={13} /> : <Square size={13} />}</button>
        <button aria-label="Close" className="x" onClick={() => void win.close()}><X size={17} /></button>
      </div>
    </header>
  );
}

const EDGES = { n: "North", s: "South", e: "East", w: "West", ne: "NorthEast", nw: "NorthWest", se: "SouthEast", sw: "SouthWest" } as const;
/** An undecorated window has no border to pull. */
function Edges() {
  return <>{(Object.keys(EDGES) as (keyof typeof EDGES)[]).map((k) => <i key={k} className={`edge ${k}`} onMouseDown={(e) => e.button === 0 && void win.startResizeDragging(EDGES[k])} />)}</>;
}

// ------------------------------------------------------------------------------------------------------ sidebar

const ICONS: Record<string, LucideIcon> = { home: House, desktop: Monitor, documents: FileText, downloads: Download, music: Music, pictures: Picture, videos: Video, templates: FilePen, folder: Folder };

function Sidebar() {
  const places = use((s) => s.places);
  const pane = use((s) => currentPane(s));
  const at = pane?.at;
  const here = at?.t === "folder" ? at.path : null;
  const line = (p: { key: string; name: string; icon: LucideIcon; to: Where; on: boolean; path?: string; menu?: Item[]; end?: React.ReactNode; under?: React.ReactNode }) => (
    <div key={p.key} className={`place ${p.on ? "on" : ""}`}>
      <button
        aria-current={p.on ? "page" : undefined}
        title={p.path}
        onClick={(e) => (e.ctrlKey ? openTab(p.to, false) : go(p.to))}
        onAuxClick={(e) => e.button === 1 && openTab(p.to, false)}
        onContextMenu={(e) => {
          e.preventDefault();
          openMenu(e.clientX, e.clientY, [{ label: "Open in new tab", run: () => openTab(p.to) }, ...(p.path ? [{ label: "What takes the space", icon: HardDrive, run: () => go({ t: "storage", path: p.path! }) }] : []), ...(p.menu ?? [])]);
        }}
        {...(p.path ? dropOn(p.path) : {})}
      >
        <p.icon size={16} />
        <span>{p.name}{p.under}</span>
      </button>
      {p.end}
    </div>
  );
  const folder = (p: Place, menu?: Item[]) => line({ key: p.path, name: p.name, icon: ICONS[p.icon] ?? Folder, to: { t: "folder", path: p.path }, on: here === p.path, path: p.path, menu });
  const eject = ({ id, path, network }: Volume, name: string) => (
    <button className="ghost" aria-label={network ? `Disconnect ${name}` : `Remove ${name} safely`} title={network ? "Disconnect" : "Remove safely"} onClick={() => void api.unmount(id, path).then(() => toast(network ? `${name} is disconnected` : `${name} can be unplugged now`)).catch(fail)}><Eject size={14} /></button>
  );
  const drive = (d: Drive) => {
    const v = places?.volumes.find((x) => x.path === d.path);
    const used = d.total && d.free !== null ? 1 - d.free / d.total : null;
    return line({
      key: `d${d.path}`,
      name: d.path === "/" ? "Computer" : d.name,
      icon: d.network ? Network : d.removable ? Usb : HardDrive,
      to: { t: "folder", path: d.path },
      on: here === d.path,
      path: d.path,
      under: used !== null && <small><i style={{ width: `${used * 100}%` }} className={used > 0.92 ? "full" : ""} /><em>{size(d.free!)} free</em></small>,
      end: v?.canUnmount || v?.canEject ? eject(v, d.name) : null,
    });
  };
  const mount = async (v: Volume) => {
    try {
      go({ t: "folder", path: await api.mount(v.id) });
    } catch (e) {
      fail(e);
    }
  };
  // Drives already listed aren't repeated as volumes.
  const rest = places?.volumes.filter((v) => !places.drives.some((d) => d.path === v.path)) ?? [];
  return (
    <nav className="sidebar" aria-label="Places">
      <header onMouseDown={(e) => e.button === 0 && void win.startDragging()}><Mark size={26} /><b>Files</b></header>
      <div className="list">
        {places?.home.slice(0, 1).map((p) => folder(p))}
        {line({ key: "recent", name: "Recent", icon: Clock, to: { t: "recent" }, on: at?.t === "recent" })}
        {places?.home.slice(1).map((p) => folder(p))}
        {line({ key: "trash", name: BIN, icon: Trash2, to: { t: "trash" }, on: at?.t === "trash" })}
        {!!places?.bookmarks.length && <h3>Kept</h3>}
        {places?.bookmarks.map((p) => folder(p, [{ label: "Take out of the sidebar", line: true, run: () => void api.bookmark(p.path, false).catch(fail) }]))}
        <h3>Drives</h3>
        {places?.drives.map(drive)}
        {rest.map((v) =>
          v.path
            ? line({ key: v.id, name: v.name, icon: v.network ? Network : HardDrive, to: { t: "folder", path: v.path }, on: here === v.path, path: v.path, end: v.canUnmount || v.canEject ? eject(v, v.name) : null })
            : (
              <div key={v.id} className="place off">
                <button onClick={() => void mount(v)} title="Connect this drive"><Plug size={16} /><span>{v.name}</span></button>
              </div>
            ),
        )}
        <div className="place"><button onClick={connect}><Server size={16} /><span>Connect to a server…</span></button></div>
      </div>
    </nav>
  );
}

// ---------------------------------------------------------------------------------------------- look and keyboard

function useLook(theme: "midnight" | "paper" | "system", accent?: string) {
  useEffect(() => {
    const m = window.matchMedia("(prefers-color-scheme: light)");
    const f = () => void (document.documentElement.dataset.theme = theme === "system" ? (m.matches ? "paper" : "midnight") : theme);
    f();
    m.addEventListener("change", f);
    return () => m.removeEventListener("change", f);
  }, [theme]);
  useEffect(() => void (accent && /^#[0-9a-f]{6}$/i.test(accent) ? document.documentElement.style.setProperty("--accent", accent) : document.documentElement.style.removeProperty("--accent")), [accent]);
}

function useKeys() {
  useEffect(() => {
    const send = (c: Command) => {
      const p = currentPane();
      if (p) handlers.get(p.id)?.(c);
    };
    const f = (e: KeyboardEvent) => {
      const s = get();
      if (s.dialogs.length || s.login) return;
      const el = e.target as HTMLElement;
      const typing = el.tagName === "INPUT" || el.tagName === "TEXTAREA";
      const k = e.key.length === 1 ? e.key.toLowerCase() : e.key;
      const p = currentPane();
      let done = true;
      if (e.ctrlKey && !e.altKey) {
        if (k === "t") openTab({ t: "folder", path: s.home });
        else if (k === "w") closeTab(s.tab);
        else if (k === "n") e.shiftKey ? send("folder") : void api.newWindow(p ? folderOf(p.at) : undefined).catch(fail);
        else if (k === "Tab") stepTab(e.shiftKey ? -1 : 1);
        else if (k === "PageDown") stepTab(1);
        else if (k === "PageUp") stepTab(-1);
        else if (k === "l") p && addressBox.get(p.id)?.();
        else if (k === "f") send("search");
        else if (k === "h") setting({ hidden: !s.settings.hidden });
        else if (k === "1" || k === "2") setting({ mode: k === "1" ? "list" : "grid" });
        else if (k === "r") send("refresh");
        else if (k === ",") settings();
        else if (typing) return;
        else if (k === "c" || k === "x") send(k === "c" ? "copy" : "cut");
        else if (k === "v") send("paste");
        else if (k === "z") void undo();
        else if (k === "a") send("all");
        else done = false;
      } else if (e.altKey && p) {
        if (k === "ArrowLeft") goBack(p.id);
        else if (k === "ArrowRight") goForward(p.id);
        else if (k === "ArrowUp") send("up");
        else if (k === "Home") go({ t: "folder", path: s.home });
        else done = false;
      } else if (k === "F3") toggleSplit();
      else if (k === "F4") set({ terminal: !s.terminal });
      else if (k === "F5") send("refresh");
      else if (k === "F6") {
        const t = currentTab();
        if (t && t.panes.length > 1) {
          focusPane(t.panes[1 - t.active]!.id);
          document.querySelectorAll<HTMLElement>(".pane")[1 - t.active]?.querySelector<HTMLElement>(".scroll")?.focus();
        }
      } else if (k === "F9") setting({ sidebar: !(s.settings.sidebar ?? true) });
      else if (k === "F11") setting({ preview: !s.settings.preview });
      else if (k === "F1") keys();
      else done = false;
      if (done) e.preventDefault();
    };
    // The side buttons of a mouse.
    const m = (e: MouseEvent) => {
      const p = currentPane();
      if (p && (e.button === 3 || e.button === 4)) {
        e.preventDefault();
        e.button === 3 ? goBack(p.id) : goForward(p.id);
      }
    };
    window.addEventListener("keydown", f);
    window.addEventListener("mouseup", m);
    // The browser engine's own menu and file dropping have no place here.
    const stop = (e: Event) => e.preventDefault();
    window.addEventListener("contextmenu", stop);
    const no = (e: DragEvent) => {
      e.preventDefault();
      if (e.dataTransfer) e.dataTransfer.dropEffect = "none";
    };
    const end = () => document.querySelectorAll("[data-over]").forEach((x) => x.removeAttribute("data-over"));
    window.addEventListener("dragover", no);
    window.addEventListener("dragend", end, true);
    window.addEventListener("drop", stop);
    const off = on<string>("open-folder", (path) => openTab({ t: "folder", path }));
    return () => {
      window.removeEventListener("keydown", f);
      window.removeEventListener("mouseup", m);
      window.removeEventListener("contextmenu", stop);
      window.removeEventListener("dragover", no);
      window.removeEventListener("dragend", end, true);
      window.removeEventListener("drop", stop);
      off();
    };
  }, []);
}
