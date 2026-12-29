// Where a list's rows come from. A folder keeps its rows in the backend and hands over the part on screen, so a folder
// of a million files costs the page nothing; search results and the like are plain lists.

import { useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";
import { api, isFault, joinPath, on, say, type Fault, type Folder, type Look, type Row, type Rows, type Sel } from "./api";

/** With `all`, everything is selected except `ids`. */
export interface Selected {
  all: boolean;
  ids: Set<string>;
  focus: number;
  anchor: number;
}
export const NONE: Selected = { all: false, ids: new Set(), focus: -1, anchor: -1 };
export const picked = (s: Selected, id: string): boolean => s.all !== s.ids.has(id);
export const howMany = (s: Selected, total: number): number => (s.all ? Math.max(0, total - s.ids.size) : s.ids.size);

export interface Source {
  /** Another key is another place: the scroll position and selection start over. */
  key: string;
  dir: string | null;
  total: number;
  loading: boolean;
  error: Fault | null;
  writable: boolean;
  hidden: number;
  row: (i: number) => Row | undefined;
  known: (id: string) => Row | undefined;
  want: (from: number, to: number) => void;
  path: (id: string) => string;
  ids: (from: number, to: number) => Promise<string[]>;
  position: (id: string) => Promise<number | null>;
  seek: (text: string, from: number) => Promise<number | null>;
  sel: (s: Selected) => Sel;
  refresh: () => void;
}

interface Live {
  id: number;
  offset: number;
  rows: Row[];
  meta: Rows | null;
  from: number;
  to: number;
  busy: boolean;
  again: boolean;
  known: Map<string, Row>;
}

export function useFolder(path: string, look: Look): { source: Source; info: Folder | null } {
  const [info, setInfo] = useState<Folder | null>(null);
  const [fault, setFault] = useState<Fault | null>(null);
  const [tick, bump] = useReducer((n: number) => n + 1, 0);
  const live = useRef<Live | null>(null);
  const lookRef = useRef(look);
  lookRef.current = look;

  const pull = useCallback(async (l: Live) => {
    if (l.busy) return void (l.again = true);
    l.busy = true;
    try {
      do {
        l.again = false;
        const offset = Math.max(0, l.from - 80);
        const r = await api.rows(l.id, offset, Math.min(1000, l.to - offset + 120));
        if (live.current !== l) return;
        if (l.known.size > 20_000) l.known.clear();
        for (const x of r.rows) l.known.set(x.id, x);
        l.offset = offset;
        l.rows = r.rows;
        l.meta = r;
        bump();
      } while (l.again);
    } catch (e) {
      if (live.current === l) setFault(isFault(e) ? e : { kind: "other", message: say(e) });
    } finally {
      l.busy = false;
    }
  }, []);

  useEffect(() => {
    let over = false;
    let off = () => {};
    live.current = null;
    setInfo(null);
    setFault(null);
    api
      .openFolder(path, lookRef.current)
      .then((f) => {
        if (over) return void api.closeFolder(f.id);
        const l: Live = { id: f.id, offset: 0, rows: [], meta: null, from: 0, to: 60, busy: false, again: false, known: new Map() };
        live.current = l;
        off = on<number>("listing", (id) => id === f.id && void pull(l));
        setInfo(f);
        void pull(l);
      })
      .catch((e) => over || setFault(isFault(e) ? e : { kind: "other", message: say(e) }));
    return () => {
      over = true;
      off();
      if (live.current) void api.closeFolder(live.current.id);
    };
  }, [path, pull]);

  const first = useRef(true);
  useEffect(() => {
    if (first.current) return void (first.current = false);
    const l = live.current;
    if (l) void api.setView(l.id, look).then(() => pull(l)).catch(() => {});
  }, [look.sort, look.descending, look.hidden, look.filter, pull]);

  const source = useMemo<Source>(() => {
    const l = info ? live.current : null;
    const m = l?.meta ?? null;
    return {
      key: path,
      dir: path,
      total: m?.total ?? 0,
      loading: !fault && (!m || m.loading),
      error: fault ?? m?.error ?? null,
      writable: m?.writable ?? false,
      hidden: m?.hidden ?? 0,
      row: (i) => l?.rows[i - l.offset],
      known: (id) => l?.known.get(id),
      want: (from, to) => {
        if (!l || (from === l.from && to === l.to)) return;
        l.from = from;
        l.to = to;
        const end = Math.min(to, l.meta?.total ?? to);
        if (from < l.offset || end > l.offset + l.rows.length) void pull(l);
      },
      path: (id) => joinPath(path, id),
      ids: (from, to) => (l ? api.ids(l.id, from, to + 1) : Promise.resolve([])),
      position: (id) => (l ? api.position(l.id, id) : Promise.resolve(null)),
      seek: (text, from) => (l ? api.seek(l.id, text, from) : Promise.resolve(null)),
      sel: (s) => ({ listing: l?.id ?? 0, all: s.all, ids: [...s.ids] }),
      refresh: () => void (l && api.refresh(l.id)),
    };
    // `tick` stands for the rows that arrived.
  }, [info, fault, tick, path, pull]);
  return { source, info };
}

/** A list held here (search results, recent files). Its rows' ids are full paths. */
export function listSource(key: string, rows: Row[], o: Partial<Source> = {}): Source {
  const by = new Map(rows.map((r) => [r.id, r]));
  const fold = (s: string) => s.toLocaleLowerCase();
  return {
    key,
    dir: null,
    total: rows.length,
    loading: false,
    error: null,
    writable: true,
    hidden: 0,
    row: (i) => rows[i],
    known: (id) => by.get(id),
    want: () => {},
    path: (id) => id,
    ids: (a, b) => Promise.resolve(rows.slice(Math.min(a, b), Math.max(a, b) + 1).map((r) => r.id)),
    position: (id) => Promise.resolve(rows.findIndex((r) => r.id === id)),
    seek: (text, from) => {
      const t = fold(text);
      const k = rows.findIndex((_, i) => fold(rows[(i + from) % rows.length]!.name).startsWith(t));
      return Promise.resolve(k < 0 ? null : (k + from) % rows.length);
    },
    sel: (s) => ({ paths: s.all ? rows.filter((r) => !s.ids.has(r.id)).map((r) => r.id) : [...s.ids] }),
    refresh: () => {},
    ...o,
  };
}
