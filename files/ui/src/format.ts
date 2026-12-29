import { WIN, type Family } from "./api";

const UNITS = ["B", "KB", "MB", "GB", "TB", "PB"];
/** As the rest of the system counts: in thousands on Linux, in 1024s on Windows. */
const STEP = WIN ? 1024 : 1000;
export function size(n: number): string {
  let i = 0;
  while (n >= STEP - 0.5 && i < UNITS.length - 1) {
    n /= STEP;
    i++;
  }
  return `${i === 0 || n >= 99.95 ? Math.round(n) : n.toFixed(1)} ${UNITS[i]}`;
}
export const number = (n: number): string => n.toLocaleString();
export const items = (n: number): string => (n === 1 ? "1 item" : `${number(n)} items`);

const day = (d: Date): number => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
const time = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" });
const date = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short", year: "numeric" });
const sameYear = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" });
const full = new Intl.DateTimeFormat(undefined, { dateStyle: "full", timeStyle: "medium" });
export function when(seconds: number): string {
  if (!seconds) return "—";
  const d = new Date(seconds * 1000);
  const days = Math.round((day(new Date()) - day(d)) / 86_400_000);
  if (days === 0) return `Today, ${time.format(d)}`;
  if (days === 1) return `Yesterday, ${time.format(d)}`;
  return d.getFullYear() === new Date().getFullYear() ? `${sameYear.format(d)}, ${time.format(d)}` : date.format(d);
}
/** The dates a search understood: "photos from this month" → "since Nov 29". */
export function dates(after: number | null, before: number | null): string[] {
  const on = (s: number): string => {
    const d = new Date(s * 1000);
    return (d.getFullYear() === new Date().getFullYear() ? sameYear : date).format(d);
  };
  return [...(after === null ? [] : [`since ${on(after)}`]), ...(before === null ? [] : [`before ${on(before)}`])];
}
export const whenFull = (seconds: number): string => (seconds ? full.format(new Date(seconds * 1000)) : "Unknown");

export function left(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "";
  if (seconds < 5) return "a few seconds left";
  if (seconds < 60) return `${Math.ceil(seconds / 5) * 5} seconds left`;
  if (seconds < 3600) return `${Math.ceil(seconds / 60)} min left`;
  return `${Math.floor(seconds / 3600)} h ${Math.round((seconds % 3600) / 60)} min left`;
}

const NAMES: Record<Family, string> = {
  folder: "Folder", image: "Picture", video: "Video", audio: "Audio", pdf: "PDF", document: "Document", spreadsheet: "Spreadsheet",
  presentation: "Presentation", text: "Text", code: "Code", archive: "Archive", package: "Installer", disk: "Disk image", font: "Font", program: "Program", other: "File",
};
export const familyName = (f: Family): string => NAMES[f];
export function typeName(r: { folder: boolean; family: Family; ext: string; kind: string }): string {
  if (r.folder) return "Folder";
  if (r.kind === "pipe" || r.kind === "socket") return "Connection point";
  if (r.kind === "charDevice" || r.kind === "blockDevice") return "Device";
  const e = r.ext.toUpperCase();
  return !e ? NAMES[r.family] : r.family === "other" ? `${e} file` : r.family === "pdf" ? "PDF" : `${e} ${NAMES[r.family].toLowerCase()}`;
}
