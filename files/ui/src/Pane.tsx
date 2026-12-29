// One pane: the address, the search box and what is shown below them.

import { ArrowLeft, ArrowRight, ArrowUp, ChevronRight, Columns2, FolderOpen, LayoutGrid, List as ListIcon, MoreHorizontal, RotateCcw, Search, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { copy, create, finishRename, itemMenu, only, open, openItem, paste, placeMenu, remove, rename, selectAll, type Ctx } from "./actions";
import { api, BIN, WIN, on, readable, say, type Folder, type Look, type Row, type SortBy, type TrashItem } from "./api";
import { confirm, note as dialog, properties, settings } from "./dialogs";
import { dropOn } from "./dnd";
import { FileView } from "./FileView";
import { dates, items, number, size, when } from "./format";
import { menuAt, openMenu, type Item } from "./Menu";
import { Content } from "./Preview";
import { howMany, listSource, NONE, useFolder, type Selected, type Source } from "./source";
import { DuplicatesPage, StoragePage } from "./Storage";
import { fail, focusPane, folderOf, get, go, goBack, goForward, goUp, openTab, run, setting, toast, toggleSplit, track, use, type Pane as P } from "./store";

/** Commands the window's shortcuts send to the pane in use. */
export type Command = "copy" | "cut" | "paste" | "trash" | "delete" | "rename" | "folder" | "all" | "refresh" | "properties" | "search" | "open" | "look" | "up";
export const handlers = new Map<number, (c: Command) => void>();

export function PaneView({ pane, active, split }: { pane: P; active: boolean; split: boolean }) {
  const at = pane.at;
  return (
    <section className={`pane ${active && split ? "active" : ""}`} onPointerDownCapture={() => focusPane(pane.id)} onFocusCapture={() => focusPane(pane.id)} aria-label={readable(folderOf(at))}>
      {at.t === "folder" ? (
        <FolderPane key={at.path} pane={pane} path={at.path} select={at.select} />
      ) : at.t === "search" ? (
        <SearchPane pane={pane} at={at} />
      ) : at.t === "recent" ? (
        <RecentPane pane={pane} />
      ) : at.t === "trash" ? (
        <TrashPane pane={pane} />
      ) : (
        <>
          <Bar pane={pane} title={at.t === "storage" ? "What takes the space" : "Duplicates"} />
          {at.t === "storage" ? <StoragePage path={at.path} pane={pane.id} /> : <DuplicatesPage path={at.path} pane={pane.id} />}
        </>
      )}
    </section>
  );
}

// -------------------------------------------------------------------------------------------------- top of a pane

function Bar({ pane, info, title, text, inside, more }: { pane: P; info?: Folder | null; title?: string; text?: string; inside?: string | null; more?: (el: Element) => void }) {
  const [typing, setTyping] = useState(false);
  const [q, setQ] = useState(text ?? "");
  const search = useRef<HTMLInputElement>(null);
  const s = use((x) => x.settings);
  const home = use((x) => x.home);
  const places = use((x) => x.places);
  const back = folderOf(pane.at);
  const timer = useRef(0);
  useEffect(() => setQ(text ?? ""), [pane.at.t === "search"]);
  const type = (v: string) => {
    setQ(v);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      const now = get().tabs.flatMap((t) => t.panes).find((p) => p.id === pane.id);
      if (!now) return;
      if (v.trim()) go({ t: "search", text: v, inside: now.at.t === "search" ? now.at.inside : null, back: folderOf(now.at) }, pane.id);
      else if (now.at.t === "search") go({ t: "folder", path: now.at.back }, pane.id);
    }, 160);
  };
  useEffect(() => () => window.clearTimeout(timer.current), []);
  useEffect(() => {
    if (pane.at.t === "search") search.current?.focus();
  }, [pane.at.t]);
  useEffect(() => {
    addressBox.set(pane.id, () => setTyping(true));
    return () => void addressBox.delete(pane.id);
  }, [pane.id]);
  searchBox.set(pane.id, () => search.current?.select());
  // Inside the home folder the trail starts there: what lies above it rarely matters.
  const all = info?.crumbs ?? [];
  // The same goes for a drive or a server.
  const tops = new Map<string, string>([[home, "Home"], ["/", "Computer"]]);
  for (const v of [...(places?.drives ?? []), ...(places?.volumes ?? [])]) if (v.path && !tops.has(v.path)) tops.set(v.path, v.name);
  const crumbs = all.slice(Math.max(0, all.findLastIndex((c) => tops.has(c.path))));
  const up = info?.parent;
  return (
    <div className="bar">
      <button className="ghost" aria-label="Back" title="Back" disabled={!pane.back.length} onClick={() => goBack(pane.id)}><ArrowLeft size={17} /></button>
      <button className="ghost" aria-label="Forward" title="Forward" disabled={!pane.forward.length} onClick={() => goForward(pane.id)}><ArrowRight size={17} /></button>
      {pane.at.t === "folder" && <button className="ghost" aria-label="Up" title="Up" disabled={!up} onClick={() => info && goUp(info.path, pane.id)}><ArrowUp size={17} /></button>}
      {typing ? (
        <Address from={info ? readable(info.path) : readable(back)} pane={pane.id} end={() => setTyping(false)} />
      ) : (
        <nav className="crumbs" aria-label="Where you are" onClick={(e) => e.target === e.currentTarget && setTyping(true)} title={info?.display}>
          {title && <b>{title}</b>}
          {crumbs.map((c, i) => (
            <span key={c.path}>
              {i > 0 && <ChevronRight size={13} />}
              <button aria-current={i === crumbs.length - 1 ? "page" : undefined} onClick={() => go({ t: "folder", path: c.path }, pane.id)} onAuxClick={(e) => e.button === 1 && openTab({ t: "folder", path: c.path }, false)} {...dropOn(c.path)}>
                {tops.get(c.path) ?? c.name}
              </button>
            </span>
          ))}
        </nav>
      )}
      {(pane.at.t === "folder" || pane.at.t === "search") && (
        <label className={`search ${q ? "full" : ""}`}>
          <Search size={15} />
          <input
            ref={search}
            value={q}
            spellCheck={false}
            placeholder="Search"
            aria-label="Search"
            onChange={(e) => type(e.target.value)}
            onKeyDown={(e) => {
              e.stopPropagation();
              if (e.key === "Escape") q ? type("") : e.currentTarget.blur();
              if (e.key === "ArrowDown" || e.key === "Enter") {
                e.preventDefault();
                e.currentTarget.closest(".pane")?.querySelector<HTMLElement>(".scroll")?.focus();
              }
            }}
          />
          {q && <button className="ghost" aria-label="Clear" onClick={() => type("")}><X size={14} /></button>}
        </label>
      )}
      {pane.at.t === "search" && (
        <button className="chip" aria-pressed={!!inside} title="Only in the folder you came from" onClick={() => pane.at.t === "search" && go({ ...pane.at, inside: inside ? null : pane.at.back }, pane.id)}>
          {inside ? "This folder" : "Everywhere"}
        </button>
      )}
      <button className="ghost" aria-label={s.mode === "grid" ? "Show as a list" : "Show as a grid"} title={s.mode === "grid" ? "List" : "Grid"} onClick={() => setting({ mode: s.mode === "grid" ? "list" : "grid" })}>
        {s.mode === "grid" ? <ListIcon size={17} /> : <LayoutGrid size={17} />}
      </button>
      <button className="ghost" aria-label="Split view" title="Split view" onClick={toggleSplit}><Columns2 size={17} /></button>
      <button className="ghost" aria-label="More" title="More" onClick={(e) => (more ? more(e.currentTarget) : menuAt(e.currentTarget, [{ label: "Settings", run: settings }]))}><MoreHorizontal size={17} /></button>
    </div>
  );
}
/** Every page has the address bar, also those without a file list. */
export const addressBox = new Map<number, () => void>();
const searchBox = new Map<number, () => void>();

function Address({ from, pane, end }: { from: string; pane: number; end: () => void }) {
  const [text, setText] = useState(from);
  const [list, setList] = useState<string[]>([]);
  const [k, setK] = useState(-1);
  useEffect(() => {
    let over = false;
    if (text !== from) void api.suggest(text).then((l) => over || (setList(l.map(readable)), setK(-1))).catch(() => {});
    return () => void (over = true);
  }, [text, from]);
  const enter = async (t: string) => {
    try {
      const r = await api.locate(t, from);
      if (r.uri) {
        toast("Connecting…");
        go({ t: "folder", path: await api.connect(r.uri) }, pane);
      } else if (r.folder) go({ t: "folder", path: r.folder, select: r.select }, pane);
      end();
    } catch (e) {
      fail(e);
    }
  };
  return (
    <div className="address">
      <input
        autoFocus
        spellCheck={false}
        aria-label="Address"
        value={text}
        onFocus={(e) => e.currentTarget.select()}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => window.setTimeout(end, 120)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") end();
          else if (e.key === "Enter") void enter(list[k] ?? text);
          else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            setK((x) => Math.max(-1, Math.min(list.length - 1, x + (e.key === "ArrowDown" ? 1 : -1))));
          } else if (e.key === "Tab" && list.length) {
            e.preventDefault();
            setText(`${list[Math.max(0, k)]!.replace(/[/\\]$/, "")}${WIN ? "\\" : "/"}`);
          }
        }}
      />
      {list.length > 0 && (
        <div className="menu suggest">
          {list.slice(0, 10).map((s, i) => <button key={s} className={i === k ? "on" : ""} onMouseDown={(e) => (e.preventDefault(), void enter(s))}>{s}</button>)}
        </div>
      )}
    </div>
  );
}

// ------------------------------------------------------------------------------------- a list with everything around

const CELLS = [64, 92, 128, 180];

function Browser(p: {
  pane: P;
  source: Source;
  bar: (more: (el: Element) => void) => ReactNode;
  sort?: { by: SortBy; descending: boolean; set: (by: SortBy) => void };
  places?: boolean;
  select?: string;
  empty: ReactNode;
  note?: ReactNode;
  head?: ReactNode;
}) {
  const { pane, source } = p;
  const s = use((x) => x.settings);
  const [selected, setSelected] = useState<Selected>(NONE);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [reveal, setReveal] = useState<string | null>(p.select ?? null);
  const [looking, setLooking] = useState(false);
  useEffect(() => (setSelected(NONE), setRenaming(null), setLooking(false)), [source.key]);
  useEffect(() => void (p.select && setReveal(p.select)), [p.select, pane.at]);
  const cell = CELLS[s.gridSize ?? 1] ?? 92;

  const ctx: Ctx = {
    pane: pane.id,
    source,
    selected,
    dir: source.dir,
    startRename: setRenaming,
    reveal: (id) => (setReveal(null), window.setTimeout(() => setReveal(id), 30)),
    look: () => setLooking(true),
  };
  const r = only(ctx);
  const n = howMany(selected, source.total);
  const command = (c: Command) => {
    if (c === "copy" || c === "cut") void copy(ctx, c === "cut");
    else if (c === "paste") void paste(ctx);
    else if (c === "trash" || c === "delete") void remove(ctx, c === "delete");
    else if (c === "rename") rename(ctx);
    else if (c === "folder") void create(ctx, "folder");
    else if (c === "all") setSelected(selectAll(ctx));
    else if (c === "refresh") source.refresh();
    else if (c === "properties") (r ? properties(source.path(r.id)) : source.dir && properties(source.dir));
    else if (c === "search") searchBox.get(pane.id)?.();
    else if (c === "open") open(ctx);
    else if (c === "look") r && setLooking((v) => !v);
    else if (c === "up" && source.dir) goUp(source.dir, pane.id);
  };
  const latest = useRef(command);
  latest.current = command;
  useEffect(() => {
    handlers.set(pane.id, (c) => latest.current(c));
    return () => void handlers.delete(pane.id);
  }, [pane.id]);

  const viewMenu = (el: Element) =>
    menuAt(el, [
      ...placeMenu(ctx),
      ...(s.mode === "grid" ? [{ label: "Icon size", line: true, sub: ["Small", "Medium", "Large", "Very large"].map((label, i): Item => ({ label, checked: (s.gridSize ?? 1) === i, run: () => setting({ gridSize: i }) })) }] : []),
      ...(p.sort ? [{ label: "Sort by", sub: ([["name", "Name"], ["size", "Size"], ["type", "Type"], ["modified", "Changed"]] as [SortBy, string][]).map(([by, label]): Item => ({ label, checked: p.sort!.by === by, run: () => p.sort!.set(by) })) }] : []),
      { label: "Settings", line: true, run: settings },
    ]);

  // What is selected adds up on screen only for rows that are known; the rest would need reading.
  const total = !selected.all && n <= 5000 ? [...selected.ids].reduce((a, i) => a + (source.known(i)?.folder ? 0 : (source.known(i)?.size ?? 0)), 0) : 0;
  return (
    <>
      {p.bar(viewMenu)}
      {p.head}
      <div className="middle">
        <FileView
          source={source}
          mode={s.mode ?? "list"}
          cell={cell}
          selected={selected}
          select={setSelected}
          open={(x) => openItem(ctx, x)}
          menu={(x, y, row) => openMenu(x, y, row ? itemMenu({ ...ctx, selected: n && (selected.all || selected.ids.has(row.id)) ? selected : { all: false, ids: new Set([row.id]), focus: row.i, anchor: row.i } }, row) : placeMenu(ctx))}
          sort={p.sort}
          places={p.places}
          renaming={renaming}
          rename={(id, name) => (setRenaming(null), void finishRename(ctx, id, name))}
          reveal={reveal}
          empty={p.empty}
          onKey={(e) => {
            const map: Record<string, Command> = { Enter: e.altKey ? "properties" : "open", " ": "look", Backspace: "up", F2: "rename", Delete: e.shiftKey ? "delete" : "trash" };
            const c = map[e.key];
            if (!c || e.ctrlKey) return false;
            command(c);
            return true;
          }}
        />
        {s.preview && <aside className="side">{r ? <Content path={source.path(r.id)} row={r} /> : <p className="note">{n ? `${items(n)} selected` : "Select a file to look inside"}</p>}</aside>}
      </div>
      <footer className="status">
        <span>
          {n ? `${number(n)} of ${items(source.total)} selected${total ? `, ${size(total)}` : ""}` : source.loading && !source.total ? "Reading…" : items(source.total)}
          {!n && source.hidden > 0 && !s.hidden && ` (${number(source.hidden)} hidden)`}
        </span>
        <span className="grow" />
        {p.note}
        {source.dir && !source.writable && !source.loading && !source.error && <span>You can look here, but not change anything</span>}
      </footer>
      {looking && r && (
        <div className="shade look" onPointerDown={(e) => e.target === e.currentTarget && setLooking(false)}>
          <div className="lookbox" role="dialog" aria-label={r.name}>
            <button className="ghost" aria-label="Close" onClick={() => setLooking(false)}><X size={18} /></button>
            <Content path={source.path(r.id)} row={r} large />
          </div>
        </div>
      )}
    </>
  );
}

function FolderPane({ pane, path, select }: { pane: P; path: string; select?: string }) {
  const s = use((x) => x.settings);
  const [filter, setFilter] = useState("");
  const look: Look = { sort: s.sort ?? "name", descending: s.descending ?? false, hidden: s.hidden ?? false, filter };
  const { source, info } = useFolder(path, look);
  const set = (by: SortBy) => setting(by === look.sort ? { descending: !look.descending } : { sort: by, descending: by === "size" || by === "modified" });
  return (
    <Browser
      pane={pane}
      source={source}
      select={select}
      sort={{ by: look.sort, descending: look.descending, set }}
      bar={(more) => <Bar pane={pane} info={info} more={more} />}
      note={
        <label className="filter">
          <input placeholder="Filter this folder" aria-label="Filter this folder" spellCheck={false} value={filter} onChange={(e) => setFilter(e.target.value)} onKeyDown={(e) => (e.stopPropagation(), e.key === "Escape" && setFilter(""))} />
        </label>
      }
      empty={
        filter ? <b>Nothing here matches “{filter}”</b> : (
          <>
            <FolderOpen size={36} />
            <b>This folder is empty</b>
            {source.hidden > 0 && <button onClick={() => setting({ hidden: true })}>Show {items(source.hidden)} that {source.hidden === 1 ? "is" : "are"} hidden</button>}
          </>
        )
      }
    />
  );
}

function SearchPane({ pane, at }: { pane: P; at: { text: string; inside: string | null; back: string } }) {
  const hidden = use((s) => s.settings.hidden) ?? false;
  const [rows, setRows] = useState<Row[]>([]);
  const [st, setSt] = useState<{ busy: boolean; total: number; ms: number | null; explain: string[]; bad: string }>({ busy: true, total: 0, ms: null, explain: [], bad: "" });
  const [turn, setTurn] = useState(0);
  // The index answers at once with what it knew; bringing it up to date takes a moment, then the answer is refreshed.
  useEffect(() => {
    let over = false;
    if (get().settings.index ?? true) void api.indexRefresh().then(() => over || setTurn((x) => x + 1)).catch(() => {});
    return () => void (over = true);
  }, []);
  useEffect(() => {
    let over = false;
    let job = 0;
    let off = () => {};
    setSt((x) => ({ ...x, busy: true, bad: "" }));
    void (async () => {
      try {
        const r = await api.search(at.text, hidden, at.inside, 5000);
        if (over) return;
        const explain = [...r.explain, ...dates(r.after, r.before)];
        if (r.found) {
          setRows(r.found.rows);
          return setSt({ busy: false, total: r.found.total, ms: r.found.ms, explain, bad: "" });
        }
        // No index (switched off, or not ready yet): read the drive now.
        const got = new Map<string, Row>();
        const early: { job: number; rows: Row[] }[] = [];
        const take = (h: { job: number; rows: Row[] }) => {
          if (!job) return void early.push(h);
          if (h.job !== job) return;
          h.rows.forEach((x) => got.set(x.id, x));
          setRows([...got.values()]);
          setSt((x) => ({ ...x, total: got.size, explain }));
        };
        setRows([]);
        off = on("hits", take);
        job = await api.searchLive(at.inside ?? get().home, at.text, hidden);
        early.forEach(take);
        if (over) return void api.jobCancel(job).catch(() => {});
        const j = await track(job);
        job = 0;
        if (!over) setSt({ busy: false, total: got.size, ms: j.elapsedMs, explain, bad: j.state === "failed" ? (j.error?.message ?? "") : "" });
      } catch (e) {
        if (!over) setSt({ busy: false, total: 0, ms: null, explain: [], bad: say(e) });
      }
    })();
    return () => {
      over = true;
      off();
      if (job) void api.jobCancel(job).catch(() => {});
    };
  }, [at.text, at.inside, hidden, turn]);
  const source = useMemo(
    () => listSource(`search ${at.text} ${at.inside ?? ""}`, rows, { loading: st.busy, error: st.bad ? { kind: "invalid", message: st.bad } : null, refresh: () => void api.indexRefresh().then(() => setTurn((x) => x + 1)).catch(fail) }),
    [rows, st, at.text, at.inside],
  );
  return (
    <Browser
      pane={pane}
      source={source}
      places
      bar={(more) => <Bar pane={pane} title="Search" text={at.text} inside={at.inside} more={more} />}
      head={st.explain.length > 0 && <div className="explain">{st.explain.map((x) => <span key={x}>{x}</span>)}</div>}
      note={<span>{st.busy ? "Looking…" : st.total > rows.length ? `The first ${number(rows.length)} of ${number(st.total)}` : st.ms !== null ? `${st.ms} ms` : ""}</span>}
      empty={<><Search size={36} /><b>Nothing found</b><p>Try fewer words, or a sentence such as “photos from last week” or “pdf larger than 5 MB”.</p></>}
    />
  );
}

function RecentPane({ pane }: { pane: P }) {
  const [rows, setRows] = useState<Row[] | null>(null);
  const load = useCallback(() => void api.recent().then(setRows).catch(fail), []);
  useEffect(load, [load]);
  const source = useMemo(() => listSource("recent", rows ?? [], { loading: !rows, refresh: load }), [rows, load]);
  return <Browser pane={pane} source={source} places bar={(more) => <Bar pane={pane} title="Recent" more={more} />} empty={<b>Files you open will be listed here</b>} />;
}

// --------------------------------------------------------------------------------------------------------- trash

function TrashPane({ pane }: { pane: P }) {
  const [list, setList] = useState<TrashItem[] | null>(null);
  const [selected, setSelected] = useState<Selected>(NONE);
  const mode = use((s) => s.settings.mode) ?? "list";
  const load = useCallback(() => void api.trashList().then(setList).catch((e) => (setList([]), fail(e))), []);
  useEffect(() => {
    load();
    const f = () => document.visibilityState === "visible" && load();
    window.addEventListener("focus", f);
    return () => window.removeEventListener("focus", f);
  }, [load]);
  const source = useMemo(() => {
    const rows = (list ?? []).map((t, i): Row => {
      const dot = t.name.lastIndexOf(".");
      return { i, id: t.path, name: t.name, folder: t.folder, kind: t.folder ? "folder" : "file", family: t.family, ext: !t.folder && dot > 0 ? t.name.slice(dot + 1).toLowerCase() : "", link: false, broken: false, hidden: false, size: t.size, modified: Math.floor(new Date(t.deleted).getTime() / 1000) || 0, mode: "", executable: false, owner: "", known: true };
    });
    return listSource("trash", rows, { loading: !list, refresh: load });
  }, [list, load]);
  const n = howMany(selected, source.total);
  const restore = async () => {
    await run(() => api.trashRestore(source.sel(selected)), (j) => `Put back ${items(j.outcome?.created.length ?? n)}`);
    setSelected(NONE);
    load();
  };
  const erase = async (all: boolean) => {
    const what = all ? items(source.total) : items(n);
    if (!(await confirm({ title: all ? `Empty the ${BIN}?` : `Delete ${what} for good?`, danger: true, yes: all ? `Empty the ${BIN}` : "Delete for good", text: `${what} will be gone for good and can't be brought back.` }))) return;
    await run(() => api.trashErase(all ? { paths: [] } : source.sel(selected), all));
    setSelected(NONE);
    load();
  };
  const about = (id: string) => list?.find((t) => t.path === id);
  const latest = useRef<(c: Command) => void>(() => {});
  latest.current = (c) => {
    if (c === "all") setSelected({ all: true, ids: new Set(), focus: 0, anchor: 0 });
    else if ((c === "trash" || c === "delete") && n) void erase(false);
    else if (c === "refresh") load();
  };
  useEffect(() => {
    handlers.set(pane.id, (c) => latest.current(c));
    return () => void handlers.delete(pane.id);
  }, [pane.id]);
  return (
    <>
      <Bar pane={pane} title={BIN} />
      <div className="strip">
        <span>{list && !list.length ? `The ${BIN} is empty` : "Things here can still be put back where they were"}</span>
        <span className="grow" />
        <button disabled={!n} onClick={() => void restore()}><RotateCcw size={15} /> Put back</button>
        <button className="danger" disabled={!source.total} onClick={() => void erase(!n)}><Trash2 size={15} /> {n ? "Delete for good" : `Empty the ${BIN}`}</button>
      </div>
      <div className="middle">
        <FileView
          source={source}
          mode={mode}
          cell={92}
          plain
          selected={selected}
          select={setSelected}
          open={(r) => {
            const t = about(r.id);
            if (t) dialog({ title: t.name, text: <>It was in <code className="path">{t.originalFolder}</code> and was moved here {when(r.modified)}.</> });
          }}
          menu={(x, y, r) => openMenu(x, y, r ? [{ label: "Put back", icon: RotateCcw, run: () => void restore() }, { label: "Delete for good…", icon: Trash2, danger: true, line: true, run: () => void erase(false) }] : [{ label: `Empty the ${BIN}…`, icon: Trash2, danger: true, disabled: !source.total, run: () => void erase(true) }])}
          empty={<><Trash2 size={36} /><b>The {BIN} is empty</b></>}
          onKey={(e) => {
            if (e.key !== "Delete" || !n) return false;
            void erase(false);
            return true;
          }}
        />
      </div>
      <footer className="status"><span>{n ? `${number(n)} of ${items(source.total)} selected` : items(source.total)}</span></footer>
    </>
  );
}
