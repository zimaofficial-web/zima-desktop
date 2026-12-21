// Instant open: when the user has turned it on, typing an app's exact name in the search bar launches it
// without pressing Enter. Pure and deterministic so it is unit-testable and safe — it fires only on a single
// exact full-name match, and (in "allowed" scope) only for apps the user has allowed. It never matches a
// prefix, so typing "word" on the way to "wordpad" does not open Word; the caller adds a typing debounce.

import { fold } from "./smartSearch";

export interface InstantApp {
  name: string;
  path: string;
}

export interface InstantOpenConfig {
  instantOpen: boolean;
  instantOpenScope: "exact" | "allowed";
  instantOpenApps: string[];
}

/**
 * The single app to launch for `query`, or null. Returns null unless instant open is on, the query exactly
 * equals exactly one app's name (case/accents ignored), and — in "allowed" scope — that app is allowed.
 */
export function instantOpenMatch(query: string, apps: InstantApp[], cfg: InstantOpenConfig | null | undefined): InstantApp | null {
  if (!cfg || !cfg.instantOpen) return null;
  const q = fold(query.trim());
  if (q.length < 2) return null;
  const exact = apps.filter((a) => fold(a.name) === q);
  if (exact.length !== 1) return null; // zero, or ambiguous → never guess
  const app = exact[0];
  if (cfg.instantOpenScope === "allowed" && !(cfg.instantOpenApps ?? []).includes(app.path)) return null;
  return app;
}

/** Toggle a path in the allow-list (used by the search result menu). Returns a new array. */
export function toggleAllowedApp(list: string[] | null | undefined, path: string): string[] {
  const cur = list ?? [];
  return cur.includes(path) ? cur.filter((p) => p !== path) : [...cur, path];
}
