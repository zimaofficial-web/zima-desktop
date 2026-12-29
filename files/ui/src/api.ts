// The app's commands and events, typed. Paths and names travel in an exact form that survives names which aren't valid
// text, so they are only ever passed back, never taken apart here; `name` fields are for showing.

import { invoke, Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/** Paths have the same form on both systems, `C:/Users/ada` and `//server/share/` included; only what people read differs. */
export const WIN = navigator.userAgent.includes("Windows");
/** What the system calls the place deleted things wait in. */
export const BIN = WIN ? "Recycle Bin" : "Trash";

export type Family = "folder" | "image" | "video" | "audio" | "pdf" | "document" | "spreadsheet" | "presentation" | "text" | "code" | "archive" | "package" | "disk" | "font" | "program" | "other";
export type SortBy = "name" | "size" | "modified" | "type";
export interface Look {
  sort: SortBy;
  descending: boolean;
  hidden: boolean;
  filter: string;
}
export interface Row {
  i: number;
  id: string;
  name: string;
  folder: boolean;
  kind: string;
  family: Family;
  ext: string;
  link: boolean;
  broken: boolean;
  hidden: boolean;
  size: number;
  modified: number;
  mode: string;
  executable: boolean;
  owner: string;
  known: boolean;
}
export interface Fault {
  kind: string;
  message: string;
  path?: string | null;
}
export interface Rows {
  version: number;
  total: number;
  all: number;
  hidden: number;
  loading: boolean;
  error: Fault | null;
  writable: boolean;
  rows: Row[];
}
export interface Folder {
  id: number;
  path: string;
  display: string;
  parent: string | null;
  crumbs: { name: string; path: string }[];
  network: boolean;
}
/** What a command is about: rows of an open folder, or full paths. */
export interface Sel {
  listing?: number;
  all?: boolean;
  ids?: string[];
  paths?: string[];
}
export type Choice = "replace" | "merge" | "keepBoth" | "skip" | "retry" | "stop";
export interface Side {
  size: number;
  modified: number;
}
export interface Question {
  kind: "fileExists" | "folderExists" | "differentType" | "problem";
  path: string;
  name: string;
  message: string;
  error: string | null;
  incoming: Side | null;
  existing: Side | null;
  choices: Choice[];
}
export interface Problem {
  path: string;
  message: string;
}
export interface Job {
  id: number;
  kind: string;
  title: string;
  state: "running" | "paused" | "asking" | "done" | "failed" | "stopped";
  items: number;
  itemsTotal: number;
  bytes: number;
  bytesTotal: number;
  speed: number;
  current: string;
  elapsedMs: number;
  question: Question | null;
  error: Fault | null;
  outcome: { problems: Problem[]; skipped: number; created: string[]; touched: string[]; result: unknown } | null;
}
export interface Place {
  name: string;
  path: string;
  icon: string;
}
export interface Drive {
  path: string;
  name: string;
  fs: string;
  source: string;
  readOnly: boolean;
  network: boolean;
  removable: boolean;
  total: number | null;
  free: number | null;
}
export interface Volume {
  id: string;
  name: string;
  path: string | null;
  canEject: boolean;
  canUnmount: boolean;
  network: boolean;
}
export interface Places {
  home: Place[];
  bookmarks: Place[];
  drives: Drive[];
  volumes: Volume[];
}
export interface TrashItem {
  path: string;
  name: string;
  original: string;
  originalFolder: string;
  deleted: string;
  size: number;
  folder: boolean;
  family: Family;
}
export type Preview =
  | { type: "image"; width: number; height: number }
  | { type: "text"; text: string; cut: boolean }
  | { type: "archive"; entries: { name: string; size: number; folder: boolean }[]; count: number; size: number }
  | { type: "folder"; items: number; sample: string[] }
  | { type: "none"; reason: string };
export interface Properties {
  family: Family;
  ext: string;
  path: string;
  name: string;
  typeName: string;
  protected: boolean;
  [k: string]: unknown;
}
export interface Sums {
  path: string;
  name: string;
  md5: string;
  sha1: string;
  sha256: string;
  sha512: string;
  blake3: string;
}
export interface OpenApp {
  id: string;
  name: string;
  icon: string | null;
  default: boolean;
}
export interface Login {
  id: number;
  message: string;
  user: string;
  domain: string;
  needUser: boolean;
  needDomain: boolean;
  needPassword: boolean;
  canBeGuest: boolean;
  canSave: boolean;
  choices: string[];
}
export interface Part {
  path: string;
  name: string;
  folder: boolean;
  size: number;
  items: number;
  family: Family;
}
export interface Usage {
  path: string;
  total: number;
  items: number;
  parts: Part[];
  families: [Family, number][];
  biggest: Part[];
  unreadable: number;
}
export interface DupGroup {
  size: number;
  family: Family;
  files: { path: string; name: string; folder: string; modified: number; keep: boolean }[];
}
export interface Dups {
  groups: DupGroup[];
  count: number;
  wasted: number;
  looked: number;
}
export interface TidyGroup {
  folder: string;
  files: string[];
  size: number;
}
export interface Settings {
  theme?: "midnight" | "paper" | "system";
  accent?: string;
  mode?: "list" | "grid";
  gridSize?: number;
  sort?: SortBy;
  descending?: boolean;
  hidden?: boolean;
  index?: boolean;
  sidebar?: boolean;
  preview?: boolean;
  servers?: string[];
  confirmTrash?: boolean;
}
export interface Started {
  start: { folder: string | null; select: string | null; properties: boolean };
  home: string;
  settings: Settings;
  version: string;
  admin: boolean;
  undo: { label: string | null };
  jobs: Job[];
}

const c = invoke;
export const api = {
  start: () => c<Started>("start"),
  ready: () => c<void>("ready"),
  newWindow: (folder?: string) => c<void>("new_window", { folder }),
  locate: (text: string, base?: string) => c<{ uri?: string; folder?: string; select?: string }>("locate", { text, base }),
  suggest: (text: string) => c<string[]>("suggest", { text }),
  places: () => c<Places>("places"),
  openFolder: (path: string, look: Look) => c<Folder>("open_folder", { path, look }),
  setView: (id: number, look: Look) => c<void>("set_view", { id, look }),
  refresh: (id: number) => c<void>("refresh", { id }),
  closeFolder: (id: number) => c<void>("close_folder", { id }),
  rows: (id: number, offset: number, count: number) => c<Rows>("rows", { id, offset, count }),
  ids: (id: number, from: number, to: number) => c<string[]>("ids", { id, from, to }),
  position: (id: number, name: string) => c<number | null>("position", { id, name }),
  seek: (id: number, text: string, from: number) => c<number | null>("seek", { id, text, from }),
  pathsOf: (sel: Sel) => c<{ path: string; text: string; uri: string }[]>("paths_of", { sel }),
  dropped: () => c<string[]>("dropped"),
  dragOut: (sel: Sel) => c<void>("drag_out", { sel }),
  systemMenu: (sel: Sel) => c<void>("system_menu", { sel }),
  foldersHere: (on?: boolean) => c<boolean>("folders_here", { on }),
  systemProperties: (path: string) => c<void>("system_properties", { path }),
  rename: (path: string, name: string, confirmed: boolean) => c<string>("rename", { path, name, confirmed }),
  create: (dir: string, name: string, what: "folder" | "file" | "symbolicLink" | "hardLink", target: string | null, number: boolean) => c<string>("create", { dir, name, what, target, number }),
  properties: (path: string) => c<Properties>("properties", { path }),
  preview: (path: string) => c<{ preview: Preview; row: Row | null; typeName: string }>("preview_item", { path }),
  transfer: (sel: Sel, dest: string, cut: boolean | null, confirmed: boolean) => c<number>("transfer", { sel, dest, cut, confirmed }),
  trash: (sel: Sel, confirmed: boolean) => c<number>("trash", { sel, confirmed }),
  trashList: () => c<TrashItem[]>("trash_list"),
  trashRestore: (sel: Sel) => c<number>("trash_restore", { sel }),
  trashErase: (sel: Sel, everything: boolean) => c<number>("trash_erase", { sel, everything }),
  delete: (sel: Sel, confirmed: boolean) => c<number>("delete", { sel, confirmed }),
  renamePreview: (sel: Sel, pattern: string, find: string, replace: string) => c<[string, string][]>("rename_preview", { sel, pattern, find, replace }),
  renameMany: (sel: Sel, pattern: string, find: string, replace: string) => c<number>("rename_many", { sel, pattern, find, replace }),
  changeMode: (sel: Sel, change: { set: number; clear: number; recursive: boolean; group: number | null }, confirmed: boolean) => c<number>("change_mode", { sel, change, confirmed }),
  compress: (sel: Sel, dest: string, name: string, format: string) => c<number>("compress", { sel, dest, name, format }),
  extract: (sel: Sel, dest: string) => c<number>("extract", { sel, dest }),
  checksum: (sel: Sel) => c<number>("checksum", { sel }),
  checksumMatches: (sums: Sums, expected: string) => c<boolean | null>("checksum_matches", { sums, expected }),
  verify: (path: string) => c<number>("verify", { path }),
  duplicates: (dirs: string[], min: number, hidden: boolean) => c<number>("duplicates", { dirs, min, hidden }),
  usage: (path: string) => c<number>("usage", { path }),
  measure: (sel: Sel) => c<number>("measure", { sel }),
  tidyPlan: (dir: string, by: "kind" | "month") => c<TidyGroup[]>("tidy_plan", { dir, by }),
  tidyApply: (dir: string, groups: TidyGroup[]) => c<number>("tidy_apply", { dir, groups }),
  undo: () => c<number | null>("undo"),
  jobPause: (id: number, paused: boolean) => c<void>("job_pause", { id, paused }),
  jobCancel: (id: number) => c<void>("job_cancel", { id }),
  jobAnswer: (id: number, choice: Choice, forAll: boolean) => c<void>("job_answer", { id, choice, forAll }),
  search: (text: string, hidden: boolean, inside: string | null, limit: number) => c<{ found: { rows: Row[]; total: number; built: number; ms: number } | null; explain: string[]; after: number | null; before: number | null }>("search", { text, hidden, inside, limit }),
  searchLive: (dir: string, text: string, hidden: boolean) => c<number>("search_live", { dir, text, hidden }),
  indexState: () => c<{ busy: boolean; built: number | null; entries: number }>("index_state"),
  indexRefresh: () => c<void>("index_refresh"),
  indexClear: () => c<void>("index_clear"),
  /** The answer is a folder to show here instead, when a shortcut leads to one. */
  open: (sel: Sel, confirmed: boolean) => c<string | null>("open", { sel, confirmed }),
  appsFor: (path: string) => c<OpenApp[]>("apps_for", { path }),
  openWith: (sel: Sel, id: string, always: boolean) => c<void>("open_with", { sel, id, always }),
  recent: () => c<Row[]>("recent"),
  clipSet: (sel: Sel, cut: boolean) => c<number>("clip_set", { sel, cut }),
  clipGet: () => c<{ paths: string[]; cut: boolean }>("clip_get"),
  bookmark: (path: string, on: boolean) => c<void>("bookmark", { path, on }),
  mount: (id: string) => c<string>("mount", { id }),
  unmount: (id: string, path: string | null) => c<void>("unmount", { id, path }),
  connect: (uri: string) => c<string>("connect", { uri }),
  answerLogin: (answer: Record<string, unknown>) => c<void>("answer_login", { answer }),
  settingsSet: (value: Settings) => c<void>("settings_set", { value }),
  termOpen: (dir: string, cols: number, rows: number, output: Channel<ArrayBuffer>) => c<number>("term_open", { dir, cols, rows, output }),
  termWrite: (id: number, text: string) => c<void>("term_write", { id, text }),
  termResize: (id: number, cols: number, rows: number) => c<void>("term_resize", { id, cols, rows }),
  termClose: (id: number) => c<void>("term_close", { id }),
};
export { Channel };

/** Subscribes until the returned function is called, also when that happens before the listener is in place. */
export function on<T>(event: string, f: (v: T) => void): () => void {
  let off: (() => void) | null = null;
  let over = false;
  void listen<T>(event, (e) => over || f(e.payload)).then((u) => (over ? u() : (off = u)));
  return () => {
    over = true;
    off?.();
  };
}

export const isFault = (e: unknown): e is Fault => typeof e === "object" && e !== null && "message" in e && "kind" in e;
export const say = (e: unknown): string => (isFault(e) ? e.message : typeof e === "string" ? e : "Something went wrong");
// Names that aren't valid text arrive as NUL + hexadecimal; everything else is plain text.
const hex = (s: string): string => (s.startsWith("\0") ? s.slice(1) : Array.from(new TextEncoder().encode(s), (b) => b.toString(16).padStart(2, "0")).join(""));
function unhex(h: string): string {
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(Uint8Array.from(h.match(/../g) ?? [], (x) => parseInt(x, 16)));
  } catch {
    return `\0${h}`;
  }
}
/** How much of a path is the drive or the shared folder: there is nothing above that. */
const topOf = (p: string): number => (WIN ? (/^([A-Za-z]:\/|\/\/[^/]+\/[^/]+\/?)/.exec(p)?.[0].length ?? 1) : 1);
export const isTop = (p: string): boolean => parentOf(p) === p;
export function parentOf(p: string): string {
  if (!p.startsWith("\0")) {
    const top = topOf(p);
    return p.length <= top ? p : p.slice(0, Math.max(top, p.lastIndexOf("/")));
  }
  const parts: string[] = p.slice(1).match(/../g) ?? [];
  const top = topOf(plain(p));
  return unhex(parts.slice(0, Math.max(top, parts.lastIndexOf("2f"))).join(""));
}
export function joinPath(dir: string, id: string): string {
  if (dir.startsWith("\0") || id.startsWith("\0")) return `\0${hex(dir)}${hex(dir).endsWith("2f") ? "" : "2f"}${hex(id)}`;
  return dir.endsWith("/") ? dir + id : `${dir}/${id}`;
}
const plain = (p: string): string => (p.startsWith("\0") ? new TextDecoder().decode(Uint8Array.from(p.slice(1).match(/../g) ?? [], (x) => parseInt(x, 16))) : p);
/** For showing a path (or its last part) when only the exact form is at hand. */
export const readable = (p: string): string => (WIN ? plain(p).replaceAll("/", "\\") : plain(p));
export const baseOf = (p: string): string => plain(p).replace(/\/+$/, "").split("/").pop() || "/";
export const thumb = (path: string, size: number, modified: number): string => `${WIN ? "http://zthumb.localhost" : "zthumb://localhost"}/${encodeURIComponent(path)}?s=${size}&v=${modified}`;
