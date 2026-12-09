// Settings › Dock apps and the setup wizard: the apps pinned to the dock, in order. Remove one (×), move it
// (‹ ›), or add any installed app by typing its name. The dock reloads its apps every 1.5 s, so changes show at once.

import { ChevronLeft, ChevronRight, Plus, Search, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { AppIcon } from "./AppIcon";
import { useI18n } from "../i18n";
import { errorMessage, ipc } from "../lib/ipc";
import type { AppHit, DockPin } from "../types/zima";

export function DockAppsEditor({ compact = false }: { compact?: boolean }) {
  const { t } = useI18n();
  const [pins, setPins] = useState<DockPin[] | null>(null);
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<AppHit[]>([]);
  const [error, setError] = useState("");
  const seq = useRef(0);

  const reload = useCallback(() => {
    ipc.listPins().then(setPins, (e) => setError(errorMessage(e)));
  }, []);
  useEffect(reload, [reload]);

  useEffect(() => {
    const id = ++seq.current;
    const q = query.trim();
    if (!q) return setHits([]);
    const timer = window.setTimeout(() => {
      ipc.searchInstalledApps(q).then((h) => id === seq.current && setHits(h.slice(0, 6)), () => undefined);
    }, 120);
    return () => window.clearTimeout(timer);
  }, [query]);

  const act = (p: Promise<unknown>) => {
    setError("");
    p.then(reload, (e) => setError(errorMessage(e)));
  };
  const pinned = new Set((pins ?? []).map((p) => p.target.toLowerCase()));

  return (
    <div className="flex min-w-0 flex-col gap-2.5" data-testid="dock-apps-editor">
      <div className={`flex flex-wrap gap-2 ${compact ? "max-h-[150px]" : "max-h-[220px]"} overflow-y-auto`}>
        {pins?.length === 0 && <span className="text-[12px] lb-muted">{t("dockApps.empty")}</span>}
        {(pins ?? []).map((p, i) => (
          <div key={p.target} className="lgw-choice flex items-center gap-1.5 rounded-xl py-1 pl-2 pr-1" title={p.name}>
            <AppIcon iconKey={p.iconKey} size={20} />
            <span className="max-w-[110px] truncate text-[12px] font-medium">{p.name}</span>
            <button className="lb-focus grid h-5 w-5 place-items-center rounded-md border-none bg-transparent lb-muted disabled:opacity-30" aria-label={t("dockApps.left")} disabled={i === 0} onClick={() => act(ipc.movePin(p.target, i - 1))}>
              <ChevronLeft size={13} />
            </button>
            <button className="lb-focus grid h-5 w-5 place-items-center rounded-md border-none bg-transparent lb-muted disabled:opacity-30" aria-label={t("dockApps.right")} disabled={i === pins!.length - 1} onClick={() => act(ipc.movePin(p.target, i + 1))}>
              <ChevronRight size={13} />
            </button>
            <button className="lb-focus grid h-5 w-5 place-items-center rounded-md border-none bg-transparent" aria-label={`${t("apps.unpin")}: ${p.name}`} onClick={() => act(ipc.unpinApp(p.target))}>
              <X size={13} />
            </button>
          </div>
        ))}
      </div>
      <label className="lgw-choice flex items-center gap-2 rounded-xl px-3 py-2">
        <Search size={14} className="shrink-0 lb-muted" />
        <input
          className="min-w-0 flex-1 border-none bg-transparent text-[13px] outline-none"
          style={{ color: "inherit" }}
          placeholder={t("dockApps.add")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
      </label>
      {hits.length > 0 && (
        <div className="flex flex-col gap-1">
          {hits.map((h) => {
            const already = pinned.has(h.path.toLowerCase());
            return (
              <button
                key={h.path}
                className="lgw-choice lb-focus flex items-center gap-2 rounded-xl border-none px-2.5 py-1.5 text-left disabled:opacity-50"
                disabled={already}
                onClick={() => {
                  act(ipc.pinApp(h.path, h.name, h.path));
                  setQuery("");
                }}
              >
                <AppIcon iconKey={h.path} size={20} />
                <span className="min-w-0 flex-1 truncate text-[12.5px] font-medium">{h.name}</span>
                {already ? <span className="text-[11px] lb-muted">{t("dockApps.pinned")}</span> : <Plus size={14} />}
              </button>
            );
          })}
        </div>
      )}
      {error && <span className="text-[11.5px]" style={{ color: "var(--lb-red)" }}>{error}</span>}
    </div>
  );
}
