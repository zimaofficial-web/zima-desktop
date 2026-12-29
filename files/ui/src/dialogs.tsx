// Every question and form. Dangerous answers are never the one Enter gives.

import { AlertTriangle, Check, Copy, FileCheck2, KeyRound, X } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { api, BIN, WIN, baseOf, isFault, parentOf, readable, say, type Fault, type Job, type Login, type OpenApp, type Properties, type Row, type Sel, type Settings, type Sums, type TidyGroup } from "./api";
import { start } from "./actions";
import { items, number, size, whenFull } from "./format";
import { FileIcon, Mark } from "./icons";
import { dialog, fail, get, go, run, set, setShowProblems, setting, toast, track, use } from "./store";

export function Box({ title, close, children, foot, wide, icon }: { title: string; close: () => void; children?: ReactNode; foot?: ReactNode; wide?: boolean; icon?: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  // Noted before the box draws: a button in it that takes the keyboard at once would otherwise be "before".
  const [before] = useState(() => document.activeElement as HTMLElement | null);
  useEffect(() => {
    const el = ref.current!;
    if (!el.contains(document.activeElement)) (el.querySelector<HTMLElement>("[autofocus], input:not([type=checkbox]), footer button.main, footer button") ?? el).focus();
    // A moment later: the Enter that closed this box must not also press the button it returns to. After a choice in the
    // sidebar or the menu the keyboard belongs to the files.
    return () => void setTimeout(() => {
      if (document.activeElement && document.activeElement !== document.body) return;
      const to = before?.closest(".sidebar, .menu") || !before?.isConnected ? document.querySelector<HTMLElement>(".pane.active .scroll, .pane:only-child .scroll") : before;
      to?.focus({ preventScroll: true });
    });
  }, []);
  // A button that has just been switched off drops the keyboard; Escape must close the box all the same.
  const shut = useRef(close);
  shut.current = close;
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && !ref.current?.contains(document.activeElement?.matches(":disabled") ? null : document.activeElement) && shut.current();
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);
  return (
    <div className="shade" onPointerDown={(e) => e.target === e.currentTarget && close()}>
      <div
        ref={ref}
        className={`dialog ${wide ? "wide" : ""}`}
        role="dialog"
        aria-modal
        aria-label={title}
        tabIndex={-1}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") close();
          if (e.key !== "Tab") return;
          const f = [...ref.current!.querySelectorAll<HTMLElement>("button:not(:disabled), input:not(:disabled), select, textarea, [tabindex='0']")];
          const i = f.indexOf(document.activeElement as HTMLElement);
          if (e.shiftKey ? i <= 0 : i === f.length - 1) {
            e.preventDefault();
            f[e.shiftKey ? f.length - 1 : 0]?.focus();
          }
        }}
      >
        <header>
          {icon}
          <h2>{title}</h2>
          <button className="ghost" aria-label="Close" onClick={close} tabIndex={-1}>
            <X size={17} />
          </button>
        </header>
        <div className="body">{children}</div>
        {foot && <footer>{foot}</footer>}
      </div>
    </div>
  );
}

export function confirm(o: { title: string; text: ReactNode; yes: string; danger?: boolean }): Promise<boolean> {
  return new Promise((r) =>
    dialog((close) => {
      const end = (v: boolean) => (close(), r(v));
      return (
        <Box
          title={o.title}
          icon={o.danger && <AlertTriangle size={20} color="var(--red)" />}
          close={() => end(false)}
          foot={
            <>
              <button autoFocus={o.danger} onClick={() => end(false)}>Cancel</button>
              <button className={o.danger ? "danger" : "main"} autoFocus={!o.danger} onClick={() => end(true)}>{o.yes}</button>
            </>
          }
        >
          <p>{o.text}</p>
        </Box>
      );
    }),
  );
}

/** The engine stopped at something the system or an account depends on. */
export const sure = (f: Fault): Promise<boolean> =>
  confirm({ title: "This belongs to your system", danger: true, yes: "Go on anyway", text: <>{f.message}.{f.path && <code className="path">{f.path}</code>}</> });

export function ask(o: { title: string; label: string; value?: string; yes: string; note?: ReactNode; pick?: number }): Promise<string | null> {
  return new Promise((r) => dialog((close) => <Ask {...o} end={(v) => (close(), r(v))} />));
}
function Ask({ title, label, value = "", yes, note, pick, end }: { title: string; label: string; value?: string; yes: string; note?: ReactNode; pick?: number; end: (v: string | null) => void }) {
  const [v, setV] = useState(value);
  return (
    <Box
      title={title}
      close={() => end(null)}
      foot={
        <>
          <button onClick={() => end(null)}>Cancel</button>
          <button className="main" disabled={!v.trim()} onClick={() => end(v)}>{yes}</button>
        </>
      }
    >
      <label className="field">
        <span>{label}</span>
        <input autoFocus spellCheck={false} value={v} onFocus={(e) => e.currentTarget.setSelectionRange(0, pick ?? value.length)} onChange={(e) => setV(e.target.value)} onKeyDown={(e) => e.key === "Enter" && v.trim() && end(v)} />
      </label>
      {note && <p className="note">{note}</p>}
    </Box>
  );
}

setShowProblems((j: Job) =>
  dialog((close) => (
    <Box title="Left out" close={close} wide foot={<button className="main" onClick={close}>Close</button>}>
      <p>{j.title} is finished, except for these:</p>
      <ul className="problems">
        {j.outcome?.problems.map((p, i) => (
          <li key={i}>
            <b>{p.path}</b>
            <span>{p.message}</span>
          </li>
        ))}
      </ul>
    </Box>
  )),
);

// ------------------------------------------------------------------------------------------------ rename several

export const renameMany = (sel: Sel, n: number): void => dialog((close) => <RenameMany sel={sel} n={n} close={close} />);
function RenameMany({ sel, n, close }: { sel: Sel; n: number; close: () => void }) {
  const [mode, setMode] = useState<"pattern" | "find">("pattern");
  const [pattern, setPattern] = useState("{name} {n}");
  const [find, setFind] = useState("");
  const [replace, setReplace] = useState("");
  const [plan, setPlan] = useState<[string, string][]>([]);
  const [bad, setBad] = useState("");
  const a: [string, string, string] = mode === "pattern" ? [pattern, "", ""] : ["", find, replace];
  const ready = mode === "pattern" ? !!pattern.trim() : !!find;
  useEffect(() => {
    if (!ready) return setPlan([]), setBad("");
    let over = false;
    const t = window.setTimeout(() => {
      api
        .renamePreview(sel, ...a)
        .then((p) => over || (setPlan(p), setBad("")))
        .catch((e) => over || (setPlan([]), setBad(say(e))));
    }, 120);
    return () => ((over = true), window.clearTimeout(t));
  }, [mode, pattern, find, replace]);
  const changed = plan.filter(([x, y]) => x !== y).length;
  return (
    <Box
      wide
      title={`Rename ${items(n)}`}
      close={close}
      foot={
        <>
          <button onClick={close}>Cancel</button>
          <button className="main" disabled={!changed || !!bad} onClick={() => (close(), void run(() => api.renameMany(sel, ...a), () => `Renamed ${items(changed)}`))}>
            Rename {changed || ""}
          </button>
        </>
      }
    >
      <div className="seg">
        <button aria-pressed={mode === "pattern"} onClick={() => setMode("pattern")}>New name</button>
        <button aria-pressed={mode === "find"} onClick={() => setMode("find")}>Find and replace</button>
      </div>
      {mode === "pattern" ? (
        <label className="field">
          <span>Pattern</span>
          <input autoFocus spellCheck={false} value={pattern} onChange={(e) => setPattern(e.target.value)} />
          <small>
            <code>{"{name}"}</code> is the old name and <code>{"{n}"}</code> a number: 01, 02… Endings such as .jpg stay.
          </small>
        </label>
      ) : (
        <div className="two">
          <label className="field">
            <span>Find</span>
            <input autoFocus spellCheck={false} value={find} onChange={(e) => setFind(e.target.value)} />
          </label>
          <label className="field">
            <span>Replace with</span>
            <input spellCheck={false} value={replace} onChange={(e) => setReplace(e.target.value)} />
          </label>
        </div>
      )}
      {bad && <p className="bad">{bad}</p>}
      <div className="plan">
        {plan.slice(0, 200).map(([x, y], i) => (
          <div key={i} className={x === y ? "same" : ""}>
            <span>{x}</span>
            <b>{y}</b>
          </div>
        ))}
      </div>
    </Box>
  );
}

// ---------------------------------------------------------------------------------------------------- archives

const FORMATS: [string, string, string][] = [
  ["zip", ".zip", "Opens everywhere"],
  ["tarZst", ".tar.zst", "Fast and small, for Linux"],
  ["tarXz", ".tar.xz", "Smallest, slower"],
  ["tarGz", ".tar.gz", "Opens on any Linux or Mac"],
  ["tar", ".tar", "No compression"],
];
export const compress = (sel: Sel, dest: string, name: string, n: number): void => dialog((close) => <Compress {...{ sel, dest, name, n, close }} />);
function Compress({ sel, dest, name, n, close }: { sel: Sel; dest: string; name: string; n: number; close: () => void }) {
  const [text, setText] = useState(name);
  const [f, setF] = useState(0);
  const start = () => {
    if (!text.trim()) return;
    close();
    void run(() => api.compress(sel, dest, text.trim() + FORMATS[f]![1], FORMATS[f]![0]), (j) => `Made ${j.outcome?.created[0] ?? "the archive"}`);
  };
  return (
    <Box title={`Compress ${n === 1 ? `“${name}”` : items(n)}`} close={close} foot={<><button onClick={close}>Cancel</button><button className="main" disabled={!text.trim()} onClick={start}>Compress</button></>}>
      <label className="field">
        <span>Name</span>
        <span className="suffix">
          <input autoFocus spellCheck={false} value={text} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => e.key === "Enter" && start()} />
          <em>{FORMATS[f]![1]}</em>
        </span>
      </label>
      <div className="choices" role="radiogroup" aria-label="Kind of archive">
        {FORMATS.map(([id, ext, why], i) => (
          <button key={id} role="radio" aria-checked={i === f} onClick={() => setF(i)}>
            <b>{ext}</b>
            <span>{why}</span>
          </button>
        ))}
      </div>
    </Box>
  );
}

export const isArchive = (name: string): boolean => /\.(zip|jar|war|apk|tar|7z|tgz|tbz2?|txz|tzst|tar\.(gz|bz2|xz|zst))$/i.test(name);
export async function extractTo(sel: Sel, dest: string): Promise<void> {
  const j = await run(() => api.extract(sel, dest), (j) => `Extracted ${j.outcome?.created.length === 1 ? `“${j.outcome.created[0]}”` : items(j.outcome?.created.length ?? 0)}`);
  const one = j?.outcome?.created[0];
  if (j?.state === "done" && one) go({ t: "folder", path: dest, select: one });
}
export const archive = (path: string, name: string): void =>
  dialog((close) => (
    <ArchiveBox path={path} name={name} close={close} />
  ));
function ArchiveBox({ path, name, close }: { path: string; name: string; close: () => void }) {
  const [p, setP] = useState<{ entries: { name: string; size: number; folder: boolean }[]; count: number; size: number } | null>(null);
  const [bad, setBad] = useState("");
  useEffect(() => {
    api
      .preview(path)
      .then(({ preview: v }) => (v.type === "archive" ? setP(v) : setBad(v.type === "none" ? v.reason : "This archive can't be read")))
      .catch((e) => setBad(say(e)));
  }, [path]);
  return (
    <Box
      wide
      title={name}
      close={close}
      foot={
        <>
          <button onClick={() => (close(), void start([path]))}>Open with another app</button>
          <button className="main" disabled={!p} onClick={() => (close(), void extractTo({ paths: [path] }, parentOf(path)))}>Extract here</button>
        </>
      }
    >
      {bad && <p className="bad">{bad}</p>}
      {p && (
        <>
          <p>{number(p.count)} {p.count === 1 ? "entry" : "entries"}, {size(p.size)} when extracted</p>
          <div className="entries">
            {p.entries.map((e, i) => (
              <div key={i}>
                <span>{e.name}</span>
                <em>{e.folder ? "Folder" : size(e.size)}</em>
              </div>
            ))}
            {p.count > p.entries.length && <div><span>…and {number(p.count - p.entries.length)} more</span></div>}
          </div>
        </>
      )}
    </Box>
  );
}

// --------------------------------------------------------------------------------------------------- properties

export const properties = (path: string): void => dialog((close) => <Props path={path} close={close} />);
const WHO: [string, number][] = [["Owner", 6], ["Group", 3], ["Everyone else", 0]];
function Props({ path, close }: { path: string; close: () => void }) {
  const [p, setP] = useState<Properties | null>(null);
  const [bad, setBad] = useState("");
  const [sum, setSum] = useState<{ size: number; disk: number; files: number; folders: number } | null>(null);
  const [mode, setMode] = useState(0);
  const [deep, setDeep] = useState(false);
  const load = () =>
    api
      .properties(path)
      .then((x) => (setP(x), setMode((x.mode as number) & 0o777)))
      .catch((e) => setBad(say(e)));
  useEffect(() => {
    void load();
    let job = 0;
    void api.measure({ paths: [path] }).then(async (id) => {
      job = id;
      const j = await track(id, (x) => setSum({ size: x.bytes, disk: 0, files: x.items, folders: 0 }));
      job = 0;
      if (j.state === "done") setSum(j.outcome!.result as { size: number; disk: number; files: number; folders: number });
    }).catch(() => {});
    return () => void (job && api.jobCancel(job));
  }, [path]);
  if (!p) return <Box title="Properties" close={close}>{bad ? <p className="bad">{bad}</p> : <p>Reading…</p>}</Box>;
  const folder = p.kind === "folder";
  const old = (p.mode as number) & 0o777;
  const row = (k: string, v: ReactNode) => v !== null && v !== undefined && v !== "" && (<><dt>{k}</dt><dd>{v}</dd></>);
  const apply = async () => {
    const j = await run((ok) => api.changeMode({ paths: [path] }, { set: mode & ~old, clear: old & ~mode, recursive: deep, group: null }, ok), () => "Permissions changed", sure);
    if (j) void load();
  };
  // Windows: 1 is read-only, 2 is hidden.
  const mark = async (bit: number) => {
    const on = !(mode & bit);
    if (await run((ok) => api.changeMode({ paths: [path] }, { set: on ? bit : 0, clear: on ? 0 : bit, recursive: false, group: null }, ok), () => undefined, sure)) void load();
  };
  return (
    <Box
      wide
      title={p.name}
      close={close}
      icon={<FileIcon path={path} family={folder ? "folder" : p.family} ext={p.ext} size={30} modified={p.modified as number} />}
      foot={
        <>
          {!folder && <button onClick={() => (close(), checksums({ paths: [path] }))}><FileCheck2 size={15} /> Checksums</button>}
          <button className="main" onClick={close}>Close</button>
        </>
      }
    >
      <dl className="facts">
        {row("Kind", folder ? "Folder" : p.typeName)}
        {row("Where", p.folderPath as string)}
        {row("Links to", p.target ? <>{p.target as string}{p.broken ? " (missing)" : ""}</> : null)}
        {row("Size", sum ? <>{size(sum.size)} <small>({number(sum.size)} bytes{sum.disk ? `, ${size(sum.disk)} on the drive` : ""})</small></> : "…")}
        {folder && row("Contains", sum ? `${number(sum.files)} files, ${number(Math.max(0, sum.folders - 1))} folders` : "…")}
        {row("Changed", whenFull(p.modified as number))}
        {row("Opened", whenFull(p.accessed as number))}
        {row("Created", p.created ? whenFull(p.created as number) : null)}
        {row("Owner", WIN ? (p.owner as string) : `${p.owner as string}, group ${p.group as string}`)}
        {row("Drive", `${p.drive as string} (${p.fileSystem as string})`)}
        {(p.links as number) > 1 && !folder && row("Names", `${p.links as number} names share this file (hard links)`)}
        {WIN && row("Came from", p.downloaded ? "The internet" : null)}
        {!WIN && row("Rights", <code>{p.modeText as string} {((p.mode as number) & 0o7777).toString(8)}</code>)}
      </dl>
      {WIN && p.kind !== "link" && (
        <section className="rights">
          <label className="check"><input type="checkbox" checked={!!(mode & 1)} disabled={folder} onChange={() => void mark(1)} /> Read-only</label>
          <label className="check"><input type="checkbox" checked={!!(mode & 2)} onChange={() => void mark(2)} /> Hidden</label>
          <h3>Who can do what</h3>
          <table>
            <tbody>
              {(p.access as { who: string; what: string; allow: boolean }[]).map((a, i) => <tr key={i}><th>{a.who}</th><td>{a.allow ? a.what : `Not allowed: ${a.what.toLowerCase()}`}</td></tr>)}
            </tbody>
          </table>
          <button onClick={() => void api.systemProperties(path).catch(fail)}>Change in Windows…</button>
        </section>
      )}
      {!WIN && p.kind !== "link" && (
        <section className="rights">
          <h3>Who can do what</h3>
          <table>
            <thead><tr><th /><th>Read</th><th>Change</th><th>{folder ? "Open" : "Run"}</th></tr></thead>
            <tbody>
              {WHO.map(([who, shift]) => (
                <tr key={who}>
                  <th>{who}</th>
                  {[4, 2, 1].map((b) => (
                    <td key={b}>
                      <input type="checkbox" aria-label={`${who} ${b === 4 ? "read" : b === 2 ? "change" : "run"}`} disabled={!p.canChmod} checked={!!(mode & (b << shift))} onChange={() => setMode((m) => m ^ (b << shift))} />
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
          {!p.canChmod && <p className="note">Only the owner can change these.</p>}
          {!!p.accessList && <p className="note">An access list adds rules that aren't shown here.</p>}
          {!!p.canChmod && folder && <label className="check"><input type="checkbox" checked={deep} onChange={(e) => setDeep(e.target.checked)} /> Also everything inside</label>}
          {!!p.canChmod && (mode !== old || deep) && <button className="main" onClick={() => void apply()}>Apply</button>}
        </section>
      )}
    </Box>
  );
}

// ---------------------------------------------------------------------------------------------------- checksums

export const checksums = (sel: Sel): void => dialog((close) => <Checks sel={sel} close={close} />);
function Checks({ sel, close }: { sel: Sel; close: () => void }) {
  const [job, setJob] = useState<Job | null>(null);
  const [list, setList] = useState<Sums[] | null>(null);
  const [bad, setBad] = useState("");
  const [want, setWant] = useState("");
  const [ok, setOk] = useState<boolean | null>(null);
  const id = useRef(0);
  useEffect(() => {
    void api.checksum(sel).then(async (n) => {
      id.current = n;
      const j = await track(n, setJob);
      id.current = 0;
      if (j.state === "done") setList(j.outcome!.result as Sums[]);
      else setBad(j.error?.message ?? "Stopped");
    }).catch((e) => setBad(say(e)));
    return () => void (id.current && api.jobCancel(id.current));
  }, []);
  useEffect(() => {
    if (list?.length === 1 && want.trim()) void api.checksumMatches(list[0]!, want).then(setOk);
    else setOk(null);
  }, [want, list]);
  const copy = (t: string) => void navigator.clipboard.writeText(t).then(() => toast("Copied"));
  return (
    <Box wide title="Checksums" close={close} foot={<button className="main" onClick={close}>Close</button>}>
      {bad && <p className="bad">{bad}</p>}
      {!list && !bad && <><p>Reading {job?.current ?? ""}…</p><progress max={job?.bytesTotal || 1} value={job?.bytes ?? 0} /></>}
      {list?.length === 1 && (
        <>
          <label className="field">
            <span>Paste the checksum from the download page to compare</span>
            <input autoFocus spellCheck={false} value={want} onChange={(e) => setWant(e.target.value)} />
          </label>
          {want.trim() && (ok === true ? <p className="good"><Check size={16} /> It matches. This is exactly the file it should be.</p> : ok === false ? <p className="bad">It doesn't match. The file is damaged or isn't the original: don't use it.</p> : <p className="note">That isn't a complete checksum yet.</p>)}
          <dl className="sums">
            {(["sha256", "sha512", "sha1", "md5", "blake3"] as const).map((k) => (
              <div key={k}>
                <dt>{{ sha256: "SHA-256", sha512: "SHA-512", sha1: "SHA-1", md5: "MD5", blake3: "BLAKE3" }[k]}</dt>
                <dd>{list[0]![k]}</dd>
                <button className="ghost" aria-label={`Copy ${k}`} onClick={() => copy(list[0]![k])}><Copy size={14} /></button>
              </div>
            ))}
          </dl>
        </>
      )}
      {list && list.length > 1 && (
        <>
          <p>SHA-256 of {items(list.length)}</p>
          <pre className="sumlist">{list.map((s) => `${s.sha256}  ${s.name}`).join("\n")}</pre>
          <button onClick={() => copy(list.map((s) => `${s.sha256}  ${s.name}\n`).join(""))}><Copy size={14} /> Copy list</button>
        </>
      )}
    </Box>
  );
}
export async function verifyList(path: string): Promise<void> {
  try {
    const j = await track(await api.verify(path));
    if (j.state !== "done") return void toast(j.error?.message ?? "Stopped", { bad: true });
    const r = j.outcome!.result as { name: string; state: "ok" | "different" | "missing" }[];
    const good = r.filter((x) => x.state === "ok").length;
    dialog((close) => (
      <Box wide title={good === r.length ? "Every file is right" : `${items(r.length - good)} not right`} close={close} foot={<button className="main" onClick={close}>Close</button>}>
        <div className="entries">
          {r.map((x, i) => (
            <div key={i}><span>{x.name}</span><em className={x.state === "ok" ? "good" : "bad"}>{{ ok: "Right", different: "Different", missing: "Missing" }[x.state]}</em></div>
          ))}
        </div>
      </Box>
    ));
  } catch (e) {
    fail(e);
  }
}

// ---------------------------------------------------------------------------------------------------- open with

export const openWith = (sel: Sel, row: Row, path: string): void => dialog((close) => <With {...{ sel, row, path, close }} />);
function With({ sel, row, path, close }: { sel: Sel; row: Row; path: string; close: () => void }) {
  const [apps, setApps] = useState<OpenApp[] | null>(null);
  const [q, setQ] = useState("");
  const [always, setAlways] = useState(false);
  useEffect(() => void api.appsFor(path).then(setApps).catch((e) => (fail(e), close())), [path]);
  const shown = apps?.filter((a) => a.name.toLowerCase().includes(q.toLowerCase())) ?? [];
  return (
    <Box title={`Open “${row.name}” with`} close={close}>
      <input className="find" autoFocus placeholder="Find an app" value={q} onChange={(e) => setQ(e.target.value)} />
      <div className="apps">
        {shown.map((a) => (
          <button key={a.id} onClick={() => (close(), void api.openWith(sel, a.id, always).catch(fail))}>
            {a.icon ? <img src={a.icon} alt="" width={28} height={28} /> : <i />}
            <span>{a.name}</span>
            {a.default && <em>Usual</em>}
          </button>
        ))}
        {apps && !shown.length && <p className="note">No app found.</p>}
      </div>
      <label className="check"><input type="checkbox" checked={always} onChange={(e) => setAlways(e.target.checked)} /> Always use it for this kind of file</label>
    </Box>
  );
}

// ------------------------------------------------------------------------------------------------------ network

export const connect = (): void => dialog((close) => <Connect close={close} />);
function Connect({ close }: { close: () => void }) {
  const saved = use((s) => s.settings.servers) ?? [];
  const [uri, setUri] = useState("");
  const [busy, setBusy] = useState(false);
  const [bad, setBad] = useState("");
  const start = async (u: string) => {
    setBusy(true);
    setBad("");
    try {
      const path = await api.connect(u.trim());
      setting({ servers: [u.trim(), ...saved.filter((x) => x !== u.trim())].slice(0, 12) });
      close();
      go({ t: "folder", path });
    } catch (e) {
      if (!(isFault(e) && e.kind === "cancelled")) setBad(say(e));
      setBusy(false);
    }
  };
  return (
    <Box title={WIN ? "Connect to a shared folder" : "Connect to a server"} close={close} foot={<><button onClick={close}>Cancel</button><button className="main" disabled={busy || !uri.trim()} onClick={() => void start(uri)}>{busy ? "Connecting…" : "Connect"}</button></>}>
      <label className="field">
        <span>Address</span>
        <input autoFocus spellCheck={false} placeholder={WIN ? "\\\\server\\folder" : "sftp://name@server/folder"} value={uri} onChange={(e) => setUri(e.target.value)} onKeyDown={(e) => e.key === "Enter" && uri.trim() && void start(uri)} />
        <small>{WIN ? "A shared folder on another computer or a NAS. When a password is needed, Windows asks for it in its own window; Zima Files never sees it." : "sftp:// for a Linux server, smb:// for a Windows or NAS share. The password is asked for next and Zima Files never keeps it."}</small>
      </label>
      {bad && <p className="bad">{bad}</p>}
      {saved.length > 0 && (
        <div className="saved">
          {saved.map((s) => (
            <div key={s}>
              <button disabled={busy} onClick={() => (setUri(s), void start(s))}>{s}</button>
              <button className="ghost" aria-label={`Forget ${s}`} onClick={() => setting({ servers: saved.filter((x) => x !== s) })}><X size={14} /></button>
            </div>
          ))}
        </div>
      )}
    </Box>
  );
}

export function LoginBox({ l }: { l: Login }) {
  const [user, setUser] = useState(l.user);
  const [domain, setDomain] = useState(l.domain);
  const [password, setPassword] = useState("");
  const [guest, setGuest] = useState(false);
  const [save, setSave] = useState(false);
  const send = (a: Record<string, unknown>) => {
    set({ login: null });
    void api.answerLogin({ id: l.id, cancel: false, guest: false, user: null, domain: null, password: null, save: false, choice: null, ...a }).catch(fail);
  };
  const [first, ...rest] = l.message.split("\n");
  if (l.choices.length)
    return (
      <Box title="A question from the server" close={() => send({ cancel: true })} foot={l.choices.map((c, i) => <button key={i} onClick={() => send({ choice: i })}>{c}</button>)}>
        <p><b>{first}</b></p>
        <p className="pre">{rest.join("\n").trim()}</p>
      </Box>
    );
  const go = () => send(guest ? { guest: true } : { user: l.needUser ? user : null, domain: l.needDomain ? domain : null, password: l.needPassword ? password : null, save });
  return (
    <Box title="Sign in" icon={<KeyRound size={18} />} close={() => send({ cancel: true })} foot={<><button onClick={() => send({ cancel: true })}>Cancel</button><button className="main" onClick={go}>Connect</button></>}>
      <form onSubmit={(e) => (e.preventDefault(), go())}>
        <p>{rest.join(" ").trim() || first}</p>
        {l.canBeGuest && <label className="check"><input type="checkbox" checked={guest} onChange={(e) => setGuest(e.target.checked)} /> As a guest</label>}
        {!guest && l.needUser && <label className="field"><span>Name</span><input value={user} spellCheck={false} autoComplete="off" onChange={(e) => setUser(e.target.value)} /></label>}
        {!guest && l.needDomain && <label className="field"><span>Domain</span><input value={domain} spellCheck={false} autoComplete="off" onChange={(e) => setDomain(e.target.value)} /></label>}
        {!guest && l.needPassword && <label className="field"><span>Password</span><input type="password" autoFocus value={password} autoComplete="off" onChange={(e) => setPassword(e.target.value)} /></label>}
        {!guest && l.canSave && <label className="check"><input type="checkbox" checked={save} onChange={(e) => setSave(e.target.checked)} /> Remember it in the desktop's password store</label>}
        <button hidden type="submit" />
      </form>
    </Box>
  );
}

// ------------------------------------------------------------------------------------------------------ tidy up

export const tidy = (dir: string): void => dialog((close) => <Tidy dir={dir} close={close} />);
function Tidy({ dir, close }: { dir: string; close: () => void }) {
  const [by, setBy] = useState<"kind" | "month">("kind");
  const [plan, setPlan] = useState<TidyGroup[] | null>(null);
  const [off, setOff] = useState<Set<string>>(new Set());
  const [bad, setBad] = useState("");
  useEffect(() => {
    setPlan(null);
    setOff(new Set());
    api.tidyPlan(dir, by).then(setPlan).catch((e) => setBad(say(e)));
  }, [dir, by]);
  const chosen = plan?.filter((g) => !off.has(g.folder)) ?? [];
  const n = chosen.reduce((a, g) => a + g.files.length, 0);
  return (
    <Box
      wide
      title={`Tidy up “${baseOf(dir)}”`}
      close={close}
      foot={<><button onClick={close}>Cancel</button><button className="main" disabled={!n} onClick={() => (close(), void run(() => api.tidyApply(dir, chosen), () => `Moved ${items(n)} into folders`))}>Move {n ? items(n) : ""}</button></>}
    >
      <div className="seg">
        <button aria-pressed={by === "kind"} onClick={() => setBy("kind")}>By kind</button>
        <button aria-pressed={by === "month"} onClick={() => setBy("month")}>By month</button>
      </div>
      <p>The loose files here would move into these folders. Folders you made stay as they are, and Undo puts everything back.</p>
      {bad && <p className="bad">{bad}</p>}
      {plan && !plan.length && <p className="note">There is nothing loose to tidy up here.</p>}
      <div className="tidy">
        {plan?.map((g) => (
          <label key={g.folder}>
            <input type="checkbox" checked={!off.has(g.folder)} onChange={() => setOff((o) => { const n = new Set(o); if (!n.delete(g.folder)) n.add(g.folder); return n; })} />
            <FileIcon path="" family="folder" ext="" size={26} modified={0} />
            <span><b>{g.folder}</b><small>{g.files.slice(0, 3).map(readable).join(", ")}{g.files.length > 3 ? "…" : ""}</small></span>
            <em>{items(g.files.length)}, {size(g.size)}</em>
          </label>
        ))}
      </div>
    </Box>
  );
}

// ------------------------------------------------------------------------------------------------------ settings

const ACCENTS = ["#3d9bff", "#7c6cff", "#22b8a7", "#3fae6a", "#f09a4a", "#ef5f7f"];
export const settings = (): void => dialog((close) => <Prefs close={close} />);
function Prefs({ close }: { close: () => void }) {
  const s = use((x) => x.settings);
  const [ix, setIx] = useState<{ busy: boolean; built: number | null; entries: number } | null>(null);
  const [ours, setOurs] = useState<boolean | null>(null);
  useEffect(() => void (WIN && api.foldersHere().then(setOurs).catch(() => {})), []);
  const look = () => void api.indexState().then(setIx).catch(() => {});
  useEffect(() => {
    look();
    const t = window.setInterval(look, 1500);
    return () => window.clearInterval(t);
  }, []);
  const check = (k: keyof Settings, label: string, note: string, def = false) => (
    <label className="option">
      <span><b>{label}</b><small>{note}</small></span>
      <input type="checkbox" className="switch" checked={(s[k] as boolean | undefined) ?? def} onChange={(e) => setting({ [k]: e.target.checked })} />
    </label>
  );
  return (
    <Box wide title="Settings" close={close} foot={<button className="main" onClick={close}>Done</button>}>
      <div className="option">
        <span><b>Look</b><small>Midnight, paper, or whatever the desktop uses</small></span>
        <div className="seg">
          {(["midnight", "paper", "system"] as const).map((t) => <button key={t} aria-pressed={(s.theme ?? "system") === t} onClick={() => setting({ theme: t })}>{t[0]!.toUpperCase() + t.slice(1)}</button>)}
        </div>
      </div>
      <div className="option">
        <span><b>Colour</b></span>
        <div className="accents">
          {ACCENTS.map((a) => <button key={a} aria-label={a} aria-pressed={(s.accent ?? ACCENTS[0]) === a} style={{ background: a }} onClick={() => setting({ accent: a })} />)}
        </div>
      </div>
      {check("hidden", "Show hidden files", WIN ? "What Windows marks as hidden: mostly settings of programs (Ctrl H)" : "Names that start with a dot: mostly settings of programs (Ctrl H)")}
      {check("confirmTrash", `Ask before moving to the ${BIN}`, "Things there can be brought back, so it's off at first")}
      <div className="option">
        <span>
          <b>Instant search</b>
          <small>{ix ? (ix.busy ? "Reading your home folder…" : ix.built ? `Knows ${number(ix.entries)} names. The list stays on this computer, readable only by you.` : "Off: searches read the drive each time") : ""}</small>
        </span>
        <input type="checkbox" className="switch" checked={s.index ?? true} onChange={(e) => {
          setting({ index: e.target.checked });
          void (e.target.checked ? api.indexRefresh() : api.indexClear()).then(look).catch(fail);
        }} />
      </div>
      {ours !== null && (
        <label className="option">
          <span><b>Use Zima Files instead of Explorer</b><small>Folders opened from other programs and Windows + E come here. Switching it off gives them back to Explorer.</small></span>
          <input type="checkbox" className="switch" checked={ours} onChange={(e) => void api.foldersHere(e.target.checked).then(setOurs).catch(fail)} />
        </label>
      )}
      <div className="about">
        <Mark size={34} />
        <span><b>Zima Files {get().version}</b><small>Nothing leaves this computer: no account, no tracking.</small></span>
      </div>
    </Box>
  );
}

const KEYS: [string, string][] = [
  ["Open", "Enter"], ["Up to the parent folder", "Alt ↑ or Backspace"], ["Back, forward", "Alt ← →"], ["Type an address", "Ctrl L"], ["Search", "Ctrl F"], ["Look inside", "Space"],
  ["New tab, close tab", "Ctrl T, Ctrl W"], ["Next tab", "Ctrl Tab"], ["New window", "Ctrl N"], ["Split view", "F3"], ["Other pane", "F6"], ["Terminal", "F4"], ["Rename", "F2"], ["New folder", "Ctrl Shift N"],
  ["Copy, cut, paste", "Ctrl C, X, V"], ["Undo", "Ctrl Z"], ["Select all", "Ctrl A"], [`Move to the ${BIN}`, "Delete"], ["Delete for good", "Shift Delete"], ["Hidden files", "Ctrl H"], ["List, grid", "Ctrl 1, Ctrl 2"], ["Preview panel", "F11"], ["Properties", "Alt Enter"], ["Read again", "F5"],
];
export const keys = (): void =>
  dialog((close) => (
    <Box wide title="Keyboard" close={close} foot={<button className="main" onClick={close}>Close</button>}>
      <dl className="keys">{KEYS.map(([a, b]) => <div key={a}><dt>{a}</dt><dd><kbd>{b}</kbd></dd></div>)}</dl>
    </Box>
  ));

/** Something to read, with one button. */
export const note = (o: { title: string; text: ReactNode }): void =>
  dialog((close) => (
    <Box title={o.title} close={close} foot={<button className="main" onClick={close}>Close</button>}>
      <p>{o.text}</p>
    </Box>
  ));
