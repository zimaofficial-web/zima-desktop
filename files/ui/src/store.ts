// A small store: one object, changed with `set`, read with `use`. Tabs, panes, tasks, dialogs and preferences live here.

import { useSyncExternalStore, type ReactNode } from "react";
import { api, isFault, on, isTop, parentOf, say, type Fault, type Job, type Login, type Places, type Sel, type Settings } from "./api";

export type Where =
  | { t: "folder"; path: string; select?: string }
  | { t: "search"; text: string; inside: string | null; back: string }
  | { t: "recent" }
  | { t: "trash" }
  | { t: "storage"; path: string }
  | { t: "duplicates"; path: string };
export interface Pane {
  id: number;
  at: Where;
  back: Where[];
  forward: Where[];
}
export interface Tab {
  id: number;
  panes: Pane[];
  active: number;
}
export interface Toast {
  id: number;
  text: string;
  bad?: boolean;
  undo?: boolean;
  more?: { label: string; run: () => void };
}
export interface Dialog {
  id: number;
  body: (close: () => void) => ReactNode;
}
export interface State {
  home: string;
  version: string;
  admin: boolean;
  settings: Settings;
  tabs: Tab[];
  tab: number;
  places: Places | null;
  jobs: Record<number, Job>;
  toasts: Toast[];
  dialogs: Dialog[];
  login: Login | null;
  undo: string | null;
  terminal: boolean;
  /** What was cut or copied here, so cut files look faded. */
  cut: Set<string>;
}

let state: State = { home: "/", version: "", admin: false, settings: {}, tabs: [], tab: 0, places: null, jobs: {}, toasts: [], dialogs: [], login: null, undo: null, terminal: false, cut: new Set() };
const listeners = new Set<() => void>();
export const get = (): State => state;
export function set(p: Partial<State> | ((s: State) => Partial<State>)): void {
  state = { ...state, ...(typeof p === "function" ? p(state) : p) };
  listeners.forEach((l) => l());
}
export const use = <T,>(pick: (s: State) => T): T => useSyncExternalStore((l) => (listeners.add(l), () => void listeners.delete(l)), () => pick(state));

let next = 1;
export const newId = (): number => next++;

// ------------------------------------------------------------------------------------------------- moving around

export const newPane = (at: Where): Pane => ({ id: newId(), at, back: [], forward: [] });
export const currentTab = (s = state): Tab | undefined => s.tabs.find((t) => t.id === s.tab);
export const currentPane = (s = state): Pane | undefined => {
  const t = currentTab(s);
  return t?.panes[t.active];
};
export const folderOf = (w: Where, s = state): string => (w.t === "folder" || w.t === "storage" || w.t === "duplicates" ? w.path : w.t === "search" ? w.back : s.home);

function editPane(id: number, f: (p: Pane) => Pane): void {
  set((s) => ({ tabs: s.tabs.map((t) => (t.panes.some((p) => p.id === id) ? { ...t, panes: t.panes.map((p) => (p.id === id ? f(p) : p)) } : t)) }));
}
const same = (a: Where, b: Where): boolean => a.t === b.t && JSON.stringify({ ...a, select: 0 }) === JSON.stringify({ ...b, select: 0 });

export function go(at: Where, pane = currentPane()?.id): void {
  if (pane === undefined) return openTab(at);
  editPane(pane, (p) => {
    // Typing on in the search box refines one search; it isn't a trail of places to walk back through.
    if (same(p.at, at) || (p.at.t === "search" && at.t === "search")) return { ...p, at };
    return { ...p, at, back: [...p.back.slice(-99), p.at], forward: [] };
  });
}
export function goBack(pane: number, steps = 1): void {
  editPane(pane, (p) => {
    if (p.back.length < steps) return p;
    const all = [...p.back, p.at];
    const k = p.back.length - steps;
    const from = p.at.t === "folder" ? p.at.path : undefined;
    const to = all[k]!;
    // Coming back to the parent: the folder just left is selected.
    const at: Where = to.t === "folder" && from && parentOf(from) === to.path && from !== to.path ? { ...to, select: from.startsWith("\0") ? undefined : from.slice(from.lastIndexOf("/") + 1) } : to;
    return { ...p, at, back: all.slice(0, k), forward: [...all.slice(k + 1), ...p.forward] };
  });
}
/** Up to the folder above, with the one just left selected. */
export function goUp(path: string, pane: number): void {
  if (!isTop(path)) go({ t: "folder", path: parentOf(path), select: path.startsWith("\0") ? undefined : path.slice(path.lastIndexOf("/") + 1) }, pane);
}
export function goForward(pane: number): void {
  editPane(pane, (p) => (p.forward[0] ? { ...p, at: p.forward[0], back: [...p.back, p.at], forward: p.forward.slice(1) } : p));
}
export function openTab(at: Where, focus = true): void {
  const t: Tab = { id: newId(), panes: [newPane(at)], active: 0 };
  set((s) => {
    const i = s.tabs.findIndex((x) => x.id === s.tab);
    return { tabs: [...s.tabs.slice(0, i + 1), t, ...s.tabs.slice(i + 1)], tab: focus || !s.tab ? t.id : s.tab };
  });
}
export function closeTab(id: number): void {
  set((s) => {
    const i = s.tabs.findIndex((t) => t.id === id);
    const tabs = s.tabs.filter((t) => t.id !== id);
    return { tabs, tab: s.tab === id ? (tabs[Math.min(i, tabs.length - 1)]?.id ?? 0) : s.tab };
  });
}
export function stepTab(by: number): void {
  set((s) => ({ tab: s.tabs[(s.tabs.findIndex((t) => t.id === s.tab) + by + s.tabs.length) % s.tabs.length]?.id ?? s.tab }));
}
export function focusPane(id: number): void {
  const t = currentTab();
  const i = t?.panes.findIndex((p) => p.id === id) ?? -1;
  if (t && i >= 0 && i !== t.active) set((s) => ({ tabs: s.tabs.map((x) => (x.id === t.id ? { ...x, active: i } : x)) }));
}
export function toggleSplit(): void {
  set((s) => ({
    tabs: s.tabs.map((t) => (t.id !== s.tab ? t : t.panes.length > 1 ? { ...t, panes: [t.panes[t.active]!], active: 0 } : { ...t, panes: [t.panes[0]!, newPane({ t: "folder", path: folderOf(t.panes[0]!.at, s) })], active: 1 })),
  }));
}

// ------------------------------------------------------------------------------------------------------ messages

export function toast(text: string, more: Omit<Toast, "id" | "text"> = {}): void {
  const id = newId();
  set((s) => ({ toasts: [...s.toasts.slice(-3), { id, text, ...more }] }));
  window.setTimeout(() => dropToast(id), more.bad || more.more ? 12_000 : 6_000);
}
export const dropToast = (id: number): void => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));
export const fail = (e: unknown): void => {
  if (isFault(e) && e.kind === "cancelled") return;
  toast(say(e), { bad: true });
};
export function dialog(body: (close: () => void) => ReactNode): void {
  const id = newId();
  set((s) => ({ dialogs: [...s.dialogs, { id, body: () => body(() => set((x) => ({ dialogs: x.dialogs.filter((d) => d.id !== id) }))) }] }));
}

// --------------------------------------------------------------------------------------------------------- tasks

const waiting = new Map<number, (j: Job) => void>();
const watching = new Map<number, (j: Job) => void>();
/** Tasks whose own page shows them; the corner stays quiet. */
export const QUIET = new Set(["search", "usage", "measure", "duplicates", "checksum", "verify"]);
const ended = (j: Job): boolean => j.state === "done" || j.state === "failed" || j.state === "stopped";
const finished = new Map<number, Job>();

export function onJob(j: Job): void {
  watching.get(j.id)?.(j);
  if (ended(j)) {
    const w = waiting.get(j.id);
    waiting.delete(j.id);
    watching.delete(j.id);
    if (w) w(j);
    else {
      // Quick tasks can end before the number of the task has reached us.
      finished.set(j.id, j);
      if (finished.size > 50) finished.delete(finished.keys().next().value!);
    }
    set((s) => {
      const { [j.id]: _, ...jobs } = s.jobs;
      return { jobs };
    });
  } else if (!QUIET.has(j.kind)) set((s) => ({ jobs: { ...s.jobs, [j.id]: j } }));
}

/** Resolves when the task ends. */
export function track(id: number, progress?: (j: Job) => void): Promise<Job> {
  const over = finished.get(id);
  if (over) {
    finished.delete(id);
    return Promise.resolve(over);
  }
  if (progress) watching.set(id, progress);
  return new Promise((r) => waiting.set(id, r));
}

/**
 * Starts a task and tells the person how it ended. When the engine wants a clear yes first (system files), asks and
 * starts again with it.
 */
export async function run(start: (confirmed: boolean) => Promise<number>, done?: (j: Job) => void | string, sure?: (f: Fault) => Promise<boolean>): Promise<Job | null> {
  let confirmed = false;
  for (;;) {
    let job: Job;
    try {
      job = await track(await start(confirmed));
    } catch (e) {
      fail(e);
      return null;
    }
    if (job.state === "failed" && job.error?.kind === "needsConfirmation" && !confirmed && sure) {
      if (!(await sure(job.error))) return null;
      confirmed = true;
      continue;
    }
    // The caller offers to delete for good instead.
    if (job.state === "failed" && !(job.kind === "trash" && job.error?.kind === "unsupported")) toast(job.error ? `${job.error.message}${job.error.path ? ` (${job.error.path})` : ""}` : "That didn't work", { bad: true });
    if (job.state === "done") {
      const problems = job.outcome?.problems.length ?? 0;
      const text = done?.(job);
      if (problems) toast(`Finished, but ${problems === 1 ? "1 item was" : `${problems} items were`} left out`, { bad: true, more: { label: "Show", run: () => showProblems(job) } });
      else if (text) toast(text, { undo: true });
    }
    return job;
  }
}
let showProblems: (j: Job) => void = () => {};
export const setShowProblems = (f: (j: Job) => void): void => void (showProblems = f);

export async function undo(): Promise<void> {
  const label = get().undo;
  if (!label) return toast("There is nothing to undo");
  try {
    const id = await api.undo();
    if (id === null) return;
    const j = await track(id);
    if (j.state === "failed") toast(j.error?.message ?? "It couldn't be undone", { bad: true });
    else if (j.outcome?.problems.length) showProblems(j);
    else toast("Undone");
  } catch (e) {
    fail(e);
  }
}

// --------------------------------------------------------------------------------------------------- preferences

let saving = 0;
export function setting(p: Partial<Settings>): void {
  set((s) => ({ settings: { ...s.settings, ...p } }));
  window.clearTimeout(saving);
  saving = window.setTimeout(() => void api.settingsSet(get().settings).catch(fail), 400);
}

let placesTimer = 0;
export function loadPlaces(): void {
  window.clearTimeout(placesTimer);
  placesTimer = window.setTimeout(() => void api.places().then((places) => set({ places })).catch(fail), 60);
}

/** The items being dragged inside this window. */
export const drag: { sel: Sel | null; from: string | null } = { sel: null, from: null };

export function listenAll(): void {
  on<Job>("job", onJob);
  on<{ label: string | null }>("undo", (u) => set({ undo: u.label }));
  on("places", loadPlaces);
  on<Login>("login", (login) => set({ login }));
  on<number>("login-end", (id) => get().login?.id === id && set({ login: null }));
  on<Settings>("settings", (settings) => JSON.stringify(settings) !== JSON.stringify(get().settings) && set({ settings }));
  // A drive about to be removed: every pane showing it steps aside first.
  on<string>("leave", (path) => {
    for (const t of get().tabs) for (const p of t.panes) if (p.at.t === "folder" && p.at.path === path) go({ t: "folder", path: get().home }, p.id);
  });
}
