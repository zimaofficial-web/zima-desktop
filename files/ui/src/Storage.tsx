// What takes the space, and duplicate files.

import { ChevronRight, FolderOpen, RefreshCw, Trash2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, BIN, baseOf, isTop, parentOf, readable, say, type Dups, type Job, type Part, type Usage } from "./api";
import { confirm, sure } from "./dialogs";
import { familyName, items, number, size, when } from "./format";
import { COLORS, FileIcon } from "./icons";
import { go, run, track, use } from "./store";

/** Runs a quiet task for a page, stopping it when the page goes away. */
function useTask<T>(start: () => Promise<number>, deps: unknown[]): { result: T | null; job: Job | null; bad: string; again: () => void } {
  const [result, setResult] = useState<T | null>(null);
  const [job, setJob] = useState<Job | null>(null);
  const [bad, setBad] = useState("");
  const [n, setN] = useState(0);
  const f = useRef(start);
  f.current = start;
  useEffect(() => {
    let over = false;
    let id = 0;
    setResult(null);
    setBad("");
    setJob(null);
    f.current()
      .then(async (x) => {
        id = x;
        if (over) return void api.jobCancel(x).catch(() => {});
        const j = await track(x, (y) => over || setJob(y));
        id = 0;
        if (over) return;
        setJob(null);
        if (j.state === "done") setResult(j.outcome!.result as T);
        else setBad(j.error?.message ?? "Stopped");
      })
      .catch((e) => over || setBad(say(e)));
    return () => {
      over = true;
      if (id) void api.jobCancel(id).catch(() => {});
    };
  }, [...deps, n]);
  return { result, job, bad, again: useCallback(() => setN((x) => x + 1), []) };
}

export function StoragePage({ path, pane }: { path: string; pane: number }) {
  const { result: u, job, bad, again } = useTask<Usage>(() => api.usage(path), [path]);
  const [tab, setTab] = useState<"map" | "list" | "biggest">("map");
  const drive = use((s) => s.places?.drives.find((d) => d.path === path));
  const into = (p: Part) => (p.folder ? go({ t: "storage", path: p.path }, pane) : go({ t: "folder", path: parentOf(p.path), select: p.path.startsWith("\0") ? undefined : baseOf(p.path) }, pane));
  return (
    <div className="page">
      <header className="pagehead">
        <div>
          <h1>{u ? size(u.total) : job ? size(job.bytes) : "…"}</h1>
          <p>
            used in <b>{readable(path)}</b>
            {u ? `, ${items(u.items)}` : job ? `, ${number(job.items)} items so far` : ""}
            {drive?.free != null && drive.total != null && `. The drive has ${size(drive.free)} free of ${size(drive.total)}`}
          </p>
        </div>
        <span className="grow" />
        {!isTop(path) && <button onClick={() => go({ t: "storage", path: parentOf(path) }, pane)}>Up</button>}
        <button onClick={() => go({ t: "folder", path }, pane)}><FolderOpen size={15} /> Open</button>
        <button onClick={again} aria-label="Measure again"><RefreshCw size={15} /></button>
      </header>
      {bad && <p className="bad">{bad}</p>}
      {!u && !bad && <progress />}
      {u && (
        <>
          <div className="mix" role="img" aria-label={u.families.map(([f, b]) => `${familyName(f)} ${size(b)}`).join(", ")}>
            {u.families.map(([f, b]) => <i key={f} style={{ flexGrow: b, background: COLORS[f] }} title={`${familyName(f)}: ${size(b)}`} />)}
          </div>
          <ul className="legend">
            {u.families.slice(0, 8).map(([f, b]) => <li key={f}><i style={{ background: COLORS[f] }} />{familyName(f)} <em>{size(b)}</em></li>)}
          </ul>
          <div className="seg">
            {([["map", "Map"], ["list", "List"], ["biggest", "Biggest files"]] as const).map(([k, l]) => <button key={k} aria-pressed={tab === k} onClick={() => setTab(k)}>{l}</button>)}
          </div>
          {tab === "map" ? <Map parts={u.parts} total={u.total} open={into} /> : <Bars parts={tab === "list" ? u.parts : u.biggest} total={u.total} open={into} />}
          {u.unreadable > 0 && <p className="note">{items(u.unreadable)} couldn't be read, so the real size may be larger.</p>}
        </>
      )}
    </div>
  );
}

function Bars({ parts, total, open }: { parts: Part[]; total: number; open: (p: Part) => void }) {
  const top = parts[0]?.size || 1;
  return (
    <div className="bars">
      {parts.slice(0, 300).map((p) => (
        <button key={p.path} onClick={() => open(p)}>
          <FileIcon path={p.path} family={p.family} ext="" size={22} modified={0} plain />
          <span className="b-name">{p.name}</span>
          <span className="b-bar"><i style={{ width: `${(p.size / top) * 100}%` }} /></span>
          <em>{size(p.size)}</em>
          <small>{total ? `${((p.size / total) * 100).toFixed(1)}%` : ""}</small>
          <ChevronRight size={14} style={{ visibility: p.folder ? "visible" : "hidden" }} />
        </button>
      ))}
    </div>
  );
}

interface Tile { p: Part; x: number; y: number; w: number; h: number }
/** Squarified treemap: areas are sizes, shapes stay close to squares. */
function layout(parts: Part[], w: number, h: number): Tile[] {
  const all = parts.reduce((a, p) => a + p.size, 0);
  if (!all || w < 10 || h < 10) return [];
  const area = parts.map((p) => ({ p, a: (p.size / all) * w * h })).filter((t) => t.a > 60);
  const out: Tile[] = [];
  let [x, y, rw, rh] = [0, 0, w, h];
  let i = 0;
  while (i < area.length && rw > 1 && rh > 1) {
    const side = Math.min(rw, rh);
    let row: typeof area = [];
    let sum = 0;
    let worst = Infinity;
    while (i < area.length) {
      const s = sum + area[i]!.a;
      const big = row[0]?.a ?? area[i]!.a;
      const bad = Math.max((side * side * big) / (s * s), (s * s) / (side * side * area[i]!.a));
      if (bad > worst) break;
      worst = bad;
      row = [...row, area[i]!];
      sum = s;
      i++;
    }
    const thick = sum / side;
    let at = 0;
    for (const t of row) {
      const len = t.a / thick;
      out.push(rw >= rh ? { p: t.p, x, y: y + at, w: thick, h: len } : { p: t.p, x: x + at, y, w: len, h: thick });
      at += len;
    }
    if (rw >= rh) (x += thick), (rw -= thick);
    else (y += thick), (rh -= thick);
  }
  return out;
}
function Map({ parts, total, open }: { parts: Part[]; total: number; open: (p: Part) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [s, setS] = useState({ w: 0, h: 0 });
  useEffect(() => {
    const o = new ResizeObserver(() => setS({ w: ref.current!.clientWidth, h: ref.current!.clientHeight }));
    o.observe(ref.current!);
    return () => o.disconnect();
  }, []);
  const tiles = useMemo(() => layout(parts, s.w, s.h), [parts, s]);
  return (
    <div className="map" ref={ref}>
      {tiles.map((t) => (
        <button key={t.p.path} className={t.p.folder ? "" : "file"} style={{ left: t.x, top: t.y, width: t.w - 3, height: t.h - 3, ["--deep" as string]: `${20 + Math.round(60 * Math.sqrt(t.p.size / total))}%` }} title={`${t.p.name}: ${size(t.p.size)}, ${items(t.p.items)}`} onClick={() => open(t.p)}>
          {t.w > 64 && t.h > 34 && <><b>{t.p.name}</b><span>{size(t.p.size)}</span></>}
        </button>
      ))}
    </div>
  );
}

export function DuplicatesPage({ path, pane }: { path: string; pane: number }) {
  const { result: d, job, bad, again } = useTask<Dups>(() => api.duplicates([path], 1024, false), [path]);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [shown, setShown] = useState(100);
  useEffect(() => setChosen(new Set()), [d]);
  const flip = (p: string) => setChosen((c) => { const n = new Set(c); if (!n.delete(p)) n.add(p); return n; });
  const suggest = () => setChosen(new Set(d?.groups.flatMap((g) => g.files.filter((f) => !f.keep).map((f) => f.path))));
  // At least one of each always stays, whatever is ticked.
  const whole = d?.groups.filter((g) => g.files.every((f) => chosen.has(f.path))).length ?? 0;
  const freed = d?.groups.reduce((a, g) => a + g.size * g.files.filter((f) => chosen.has(f.path)).length, 0) ?? 0;
  const remove = async () => {
    if (!(await confirm({ title: `Move ${items(chosen.size)} to the ${BIN}?`, yes: `Move to the ${BIN}`, text: `This frees ${size(freed)} once the ${BIN} is emptied. One copy of each file stays.` }))) return;
    const j = await run((ok) => api.trash({ paths: [...chosen] }, ok), () => `Moved ${items(chosen.size)} to the ${BIN}`, sure);
    if (j?.state === "done") again();
  };
  return (
    <div className="page">
      <header className="pagehead">
        <div>
          <h1>{d ? (d.count ? size(d.wasted) : "No duplicates") : "Looking…"}</h1>
          <p>
            {d ? (d.count ? <>taken by extra copies: {number(d.count)} files exist more than once in <b>{readable(path)}</b></> : <>{number(d.looked)} files in <b>{readable(path)}</b> are all different</>) : job ? `${number(job.items)} files so far` : ""}
          </p>
        </div>
        <span className="grow" />
        {!!d?.count && <button onClick={chosen.size ? () => setChosen(new Set()) : suggest}>{chosen.size ? "Clear" : "Tick extra copies"}</button>}
        {!!d?.count && <button className="danger" disabled={!chosen.size || whole > 0} onClick={() => void remove()}><Trash2 size={15} /> {chosen.size ? `Remove ${number(chosen.size)}, ${size(freed)}` : "Remove"}</button>}
        <button onClick={again} aria-label="Look again"><RefreshCw size={15} /></button>
      </header>
      {bad && <p className="bad">{bad}</p>}
      {!d && !bad && <progress max={job?.bytesTotal || undefined} value={job?.bytesTotal ? job.bytes : undefined} />}
      {whole > 0 && <p className="bad">Every copy of {whole === 1 ? "one file is" : `${whole} files are`} ticked. Leave at least one of each.</p>}
      <div className="dups">
        {d?.groups.slice(0, shown).map((g) => (
          <section key={g.files[0]!.path}>
            <header><FileIcon path={g.files[0]!.path} family={g.family} ext="" size={30} modified={g.files[0]!.modified} /><b>{g.files[0]!.name}</b><em>{g.files.length} × {size(g.size)}</em></header>
            {g.files.map((f) => (
              <label key={f.path}>
                <input type="checkbox" checked={chosen.has(f.path)} onChange={() => flip(f.path)} />
                <span>{f.name}<small>{f.folder}</small></span>
                <em>{when(f.modified)}</em>
                <button className="ghost" aria-label="Show in its folder" onClick={(e) => (e.preventDefault(), go({ t: "folder", path: parentOf(f.path), select: f.path.startsWith("\0") ? undefined : f.name }, pane))}><FolderOpen size={14} /></button>
              </label>
            ))}
          </section>
        ))}
        {d && d.groups.length > shown && <button onClick={() => setShown((s) => s + 200)}>Show more</button>}
      </div>
    </div>
  );
}
