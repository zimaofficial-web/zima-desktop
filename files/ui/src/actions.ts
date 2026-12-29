// What can be done with the selected items, and the menus that offer it.

import { AppWindow, Archive, ArchiveRestore, Bookmark, BookmarkMinus, ClipboardPaste, Columns2, Copy, CopyPlus, FilePlus2, FileCheck2, FolderOpen, FolderPlus, HardDrive, Info, Link2, ListChecks, MoreHorizontal, Pencil, RefreshCw, Scissors, SquarePlus, TerminalSquare, Trash2, WandSparkles, Eye, Files } from "lucide-react";
import { api, baseOf, BIN, isFault, parentOf, readable, WIN, type Row } from "./api";
import { archive, ask, checksums, compress, confirm, extractTo, isArchive, openWith, properties, renameMany, sure, tidy, verifyList } from "./dialogs";
import { items } from "./format";
import type { Item } from "./Menu";
import { howMany, type Selected, type Source } from "./source";
import { fail, get, go, newPane, openTab, run, set, setting, toast } from "./store";

export interface Ctx {
  pane: number;
  source: Source;
  selected: Selected;
  /** Where new and pasted items go; null where that makes no sense (search results). */
  dir: string | null;
  startRename: (id: string) => void;
  reveal: (id: string) => void;
  look: () => void;
}
const n = (c: Ctx): number => howMany(c.selected, c.source.total);
const sel = (c: Ctx) => c.source.sel(c.selected);
/** The selected item, when there is exactly one. */
export function only(c: Ctx): Row | null {
  if (c.selected.all || c.selected.ids.size !== 1) return null;
  return c.source.known([...c.selected.ids][0]!) ?? null;
}
const chosen = (c: Ctx): Row[] => (c.selected.all ? [] : [...c.selected.ids].map((i) => c.source.known(i)).filter((r): r is Row => !!r));

export function openItem(c: Ctx, r: Row): void {
  const path = c.source.path(r.id);
  if (r.broken) return toast("This link leads to something that isn't there any more", { bad: true });
  if (r.folder) return go({ t: "folder", path }, c.pane);
  if (isArchive(r.name)) return archive(path, r.name);
  void start([path], c.pane);
}
/** Opens files with their usual apps. A program (on Windows, where a file is one by its name) asks first. */
export async function start(paths: string[], pane?: number): Promise<void> {
  try {
    let folder: string | null;
    try {
      folder = await api.open({ paths }, false);
    } catch (e) {
      if (!isFault(e) || e.kind !== "needsConfirmation") throw e;
      if (!(await confirm({ title: `Run “${baseOf((e.path ?? paths[0]!).replaceAll("\\", "/"))}”?`, yes: "Run it", text: `${e.message}.` }))) return;
      folder = await api.open({ paths }, true);
    }
    if (folder) go({ t: "folder", path: folder }, pane);
  } catch (e) {
    if (!(isFault(e) && e.kind === "cancelled")) fail(e);
  }
}
export function open(c: Ctx): void {
  const r = only(c);
  if (r) return openItem(c, r);
  const rows = chosen(c);
  if (!rows.length) return;
  const folders = rows.filter((x) => x.folder);
  const files = rows.filter((x) => !x.folder);
  folders.slice(0, 10).forEach((x) => openTab({ t: "folder", path: c.source.path(x.id) }, false));
  if (files.length) void start(files.map((x) => c.source.path(x.id)), c.pane);
}

export async function copy(c: Ctx, cut: boolean): Promise<void> {
  if (!n(c)) return;
  try {
    const k = await api.clipSet(sel(c), cut);
    set({ cut: new Set(cut && !c.selected.all ? [...c.selected.ids].map(c.source.path) : []) });
    toast(`${cut ? "Ready to move" : "Copied"} ${items(k)}`);
  } catch (e) {
    fail(e);
  }
}
export async function paste(c: Ctx, dest = c.dir): Promise<void> {
  if (!dest) return;
  try {
    const clip = await api.clipGet();
    if (!clip.paths.length) return toast("There are no files to paste");
    const j = await run((ok) => api.transfer({ paths: clip.paths }, dest, clip.cut, ok), (x) => `${clip.cut ? "Moved" : "Copied"} ${items(x.outcome?.created.length ?? 0)}`, sure);
    if (clip.cut) set({ cut: new Set() });
    const first = j?.outcome?.created[0];
    if (first && dest === c.dir) c.reveal(first);
  } catch (e) {
    fail(e);
  }
}

export async function remove(c: Ctx, forever: boolean): Promise<void> {
  const k = n(c);
  if (!k) return;
  const r = only(c);
  const what = r ? `“${r.name}”` : items(k);
  // The selection may change while a question is open: decide now what this is about.
  const s = sel(c);
  const erase = async (why: string) => {
    if (await confirm({ title: `Delete ${what} for good?`, danger: true, yes: "Delete for good", text: why })) await run((ok) => api.delete(s, ok), () => undefined, sure);
  };
  if (forever) return erase(`It won't go to the ${BIN} and can't be brought back.`);
  if (get().settings.confirmTrash && !(await confirm({ title: `Move ${what} to the ${BIN}?`, yes: `Move to the ${BIN}`, text: "You can bring it back from there." }))) return;
  const j = await run((ok) => api.trash(s, ok), () => `Moved ${what} to the ${BIN}`, sure);
  if (j?.state === "failed" && j.error?.kind === "unsupported") await erase(`This drive has no ${BIN}, so it can't be brought back afterwards.`);
}

export function rename(c: Ctx): void {
  const k = n(c);
  const r = only(c);
  if (r) c.startRename(r.id);
  else if (k > 1) renameMany(sel(c), k);
}
export async function finishRename(c: Ctx, id: string, name: string | null): Promise<void> {
  if (name === null) return;
  const path = c.source.path(id);
  try {
    let next: string;
    try {
      next = await api.rename(path, name, false);
    } catch (e) {
      const f = e as { kind?: string; message: string };
      if (f.kind !== "needsConfirmation" || !(await sure({ kind: f.kind, message: f.message, path: readable(path) }))) throw e;
      next = await api.rename(path, name, true);
    }
    if (c.dir) c.source.refresh();
    c.reveal(next);
  } catch (e) {
    if ((e as { kind?: string }).kind !== "needsConfirmation") fail(e);
  }
}

export async function create(c: Ctx, what: "folder" | "file"): Promise<void> {
  if (!c.dir) return;
  const first = what === "folder" ? "New folder" : "New file.txt";
  const name = await ask({ title: what === "folder" ? "New folder" : "New file", label: "Name", value: first, yes: "Create", pick: what === "file" ? 8 : undefined });
  if (!name) return;
  try {
    c.reveal(await api.create(c.dir, name.trim(), what, null, false));
  } catch (e) {
    fail(e);
  }
}
async function link(c: Ctx, r: Row, hard: boolean): Promise<void> {
  if (!c.dir) return;
  const name = await ask({ title: hard ? "New hard link" : "New link", label: "Name", value: `Link to ${r.name}`, yes: "Create", note: hard ? "A second name for the same file. Changes show under both names, and the file stays until both are deleted." : "A small pointer that opens the original." });
  if (!name) return;
  await api.create(c.dir, name, hard ? "hardLink" : "symbolicLink", c.source.path(r.id), false).then(c.reveal, fail);
}
export async function copyPath(c: Ctx): Promise<void> {
  try {
    const p = n(c) ? await api.pathsOf(sel(c)) : [];
    await navigator.clipboard.writeText(p.length ? p.map((x) => x.text).join("\n") : readable(c.dir ?? ""));
    toast("Path copied");
  } catch (e) {
    fail(e);
  }
}
export const selectAll = (c: Ctx): Selected => (c.dir ? { all: true, ids: new Set(), focus: c.selected.focus, anchor: c.selected.anchor } : { all: true, ids: new Set(), focus: 0, anchor: 0 });
const bookmarked = (p: string): boolean => !!get().places?.bookmarks.some((b) => b.path === p);
export const toggleTerminal = (): void => set((s) => ({ terminal: !s.terminal }));

export function itemMenu(c: Ctx, r: Row): Item[] {
  const k = n(c);
  const one = k === 1;
  const path = c.source.path(r.id);
  const rows = chosen(c);
  const packed = rows.length > 0 && rows.length === k && rows.every((x) => !x.folder && isArchive(x.name));
  const files = !rows.some((x) => x.folder) && !c.selected.all;
  const free = c.dir ?? parentOf(path);
  const name = one ? (r.folder || !r.ext ? r.name : r.name.slice(0, -r.ext.length - 1)) : baseOf(free);
  const v: (Item | false)[] = [
    { label: one ? "Open" : `Open ${items(k)}`, icon: FolderOpen, keys: "Enter", run: () => open(c), disabled: c.selected.all },
    one && r.folder && { label: "Open in new tab", icon: SquarePlus, run: () => openTab({ t: "folder", path }) },
    one && r.folder && { label: "Open in other pane", icon: Columns2, run: () => otherPane(path) },
    one && r.folder && { label: "Open in new window", icon: AppWindow, run: () => void api.newWindow(path) },
    files && {
      label: "Open with",
      icon: AppWindow,
      sub: async () => {
        const apps = await api.appsFor(path).catch(() => []);
        return [...apps.slice(0, 7).map((a): Item => ({ label: a.name, image: a.icon, run: () => void api.openWith(sel(c), a.id, false).catch(fail) })), // Only Windows' own window may set what opens a kind of file.
          { label: "Another app…", line: true, run: () => (WIN ? void api.openWith(sel(c), "", false).catch((e) => (isFault(e) && e.kind === "cancelled") || fail(e)) : openWith(sel(c), r, path)) }];
      },
    },
    one && { label: "Look inside", icon: Eye, keys: "Space", run: c.look },
    !c.dir && one && { label: "Show in its folder", icon: FolderOpen, run: () => go({ t: "folder", path: parentOf(path), select: r.id.startsWith("\0") ? undefined : r.id.slice(r.id.lastIndexOf("/") + 1) }, c.pane) },
    { label: "Cut", icon: Scissors, keys: "Ctrl X", line: true, run: () => void copy(c, true) },
    { label: "Copy", icon: Copy, keys: "Ctrl C", run: () => void copy(c, false) },
    one && r.folder && { label: "Paste into it", icon: ClipboardPaste, run: () => void paste(c, path) },
    { label: "Duplicate", icon: CopyPlus, disabled: !c.dir, run: () => c.dir && void run((ok) => api.transfer(sel(c), c.dir!, false, ok), (j) => `Made ${items(j.outcome?.created.length ?? 0)}`) },
    { label: "Copy path", icon: ListChecks, run: () => void copyPath(c) },
    { label: one ? "Rename" : "Rename all…", icon: Pencil, keys: "F2", line: true, run: () => rename(c) },
    packed && { label: "Extract here", icon: ArchiveRestore, run: () => void extractTo(sel(c), free) },
    { label: "Compress…", icon: Archive, run: () => compress(sel(c), free, name, k) },
    files && { label: "Checksums…", icon: FileCheck2, run: () => checksums(sel(c)) },
    one && /(sums?|\.(sha\d*|md5))(\.txt)?$/i.test(r.name) && { label: "Check the files in this list", icon: FileCheck2, run: () => void verifyList(path) },
    one && !!c.dir && { label: "Make a link", icon: Link2, sub: [{ label: "Link", run: () => void link(c, r, false) }, { label: "Hard link", disabled: r.folder, run: () => void link(c, r, true) }] },
    one && r.folder && { label: bookmarked(path) ? "Take out of the sidebar" : "Keep in the sidebar", icon: bookmarked(path) ? BookmarkMinus : Bookmark, run: () => void api.bookmark(path, !bookmarked(path)).catch(fail) },
    one && r.folder && { label: "What takes the space", icon: HardDrive, run: () => go({ t: "storage", path }, c.pane) },
    { label: `Move to the ${BIN}`, icon: Trash2, keys: "Delete", line: true, danger: true, run: () => void remove(c, false) },
    { label: "Delete for good…", icon: Trash2, keys: "Shift Delete", danger: true, run: () => void remove(c, true) },
    one && { label: "Properties", icon: Info, keys: "Alt Enter", line: true, run: () => properties(path) },
    WIN && { label: "More from Windows…", icon: MoreHorizontal, line: !one, run: () => void api.systemMenu(sel(c)).catch(fail) },
  ];
  return v.filter((x): x is Item => !!x);
}

export function placeMenu(c: Ctx): Item[] {
  const d = c.dir;
  if (!d) return [{ label: "Select all", icon: ListChecks, keys: "Ctrl A", disabled: true }];
  const s = get().settings;
  return [
    { label: "New folder", icon: FolderPlus, keys: "Ctrl Shift N", disabled: !c.source.writable, run: () => void create(c, "folder") },
    { label: "New file", icon: FilePlus2, disabled: !c.source.writable, run: () => void create(c, "file") },
    { label: "Paste", icon: ClipboardPaste, keys: "Ctrl V", line: true, disabled: !c.source.writable, run: () => void paste(c) },
    { label: "Tidy up…", icon: WandSparkles, disabled: !c.source.writable, run: () => tidy(d) },
    { label: "Find duplicates", icon: Files, run: () => go({ t: "duplicates", path: d }, c.pane) },
    { label: "What takes the space", icon: HardDrive, run: () => go({ t: "storage", path: d }, c.pane) },
    { label: "Open terminal here", icon: TerminalSquare, keys: "F4", line: true, run: () => set({ terminal: true }) },
    { label: bookmarked(d) ? "Take out of the sidebar" : "Keep in the sidebar", icon: bookmarked(d) ? BookmarkMinus : Bookmark, run: () => void api.bookmark(d, !bookmarked(d)).catch(fail) },
    { label: "Copy path", icon: Copy, run: () => void copyPath(c) },
    { label: "Show hidden files", keys: "Ctrl H", checked: !!s.hidden, run: () => setting({ hidden: !s.hidden }) },
    { label: "Read again", icon: RefreshCw, keys: "F5", run: c.source.refresh },
    { label: "Properties", icon: Info, line: true, run: () => properties(d) },
  ];
}

export function otherPane(path: string): void {
  set((s) => ({
    tabs: s.tabs.map((t) => {
      if (t.id !== s.tab) return t;
      if (t.panes.length === 1) return { ...t, panes: [t.panes[0]!, newPane({ t: "folder", path })] };
      const k = 1 - t.active;
      return { ...t, panes: t.panes.map((p, i) => (i === k ? { ...p, at: { t: "folder", path }, back: [...p.back, p.at], forward: [] } : p)) };
    }),
  }));
}
