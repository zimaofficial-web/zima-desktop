// The corner where long work reports, asks and ends.

import { Pause, Play, X } from "lucide-react";
import { useState } from "react";
import { api, type Choice, type Job } from "./api";
import { left, number, size, when } from "./format";
import { dropToast, fail, undo, use } from "./store";

const WORDS: Record<Choice, string> = { replace: "Replace", merge: "Merge folders", keepBoth: "Keep both", skip: "Skip", retry: "Try again", stop: "Stop" };

export function Corner() {
  const jobs = use((s) => s.jobs);
  const toasts = use((s) => s.toasts);
  const canUndo = use((s) => s.undo);
  // A copy that takes a blink shouldn't flash a card.
  const shown = Object.values(jobs).filter((j) => j.elapsedMs > 350 || j.question);
  return (
    <div className="corner">
      <div role="status" aria-live="polite">
        {toasts.map((t) => (
          <div key={t.id} className={`toast ${t.bad ? "bad" : ""}`}>
            <span>{t.text}</span>
            {t.more && <button onClick={() => (dropToast(t.id), t.more!.run())}>{t.more.label}</button>}
            {t.undo && canUndo && <button onClick={() => (dropToast(t.id), void undo())}>Undo</button>}
            <button className="ghost" aria-label="Dismiss" onClick={() => dropToast(t.id)}><X size={14} /></button>
          </div>
        ))}
      </div>
      {shown.map((j) => <Card key={j.id} j={j} />)}
    </div>
  );
}

function Card({ j }: { j: Job }) {
  const byBytes = j.bytesTotal > 0;
  const part = byBytes ? j.bytes / j.bytesTotal : j.itemsTotal ? j.items / j.itemsTotal : 0;
  const rest = j.speed > 0 && byBytes ? left((j.bytesTotal - j.bytes) / j.speed) : "";
  return (
    <div className="job" role="group" aria-label={j.title}>
      <header>
        <b>{j.title}</b>
        {!j.question && (
          <button className="ghost" aria-label={j.state === "paused" ? "Go on" : "Pause"} onClick={() => void api.jobPause(j.id, j.state !== "paused").catch(fail)}>
            {j.state === "paused" ? <Play size={15} /> : <Pause size={15} />}
          </button>
        )}
        <button className="ghost" aria-label="Stop" onClick={() => void api.jobCancel(j.id).catch(fail)}><X size={15} /></button>
      </header>
      {j.question ? (
        <Ask key={j.question.path} j={j} />
      ) : (
        <>
          <progress max={1} value={part || undefined} />
          <small>
            {j.state === "paused" ? "Paused" : byBytes ? `${size(j.bytes)} of ${size(j.bytesTotal)}` : `${number(j.items)}${j.itemsTotal ? ` of ${number(j.itemsTotal)}` : ""}`}
            {j.state !== "paused" && j.speed > 0 && ` · ${size(j.speed)}/s`}
            {j.state !== "paused" && rest && ` · ${rest}`}
          </small>
          <small className="current">{j.current}</small>
        </>
      )}
    </div>
  );
}

function Ask({ j }: { j: Job }) {
  const q = j.question!;
  const [all, setAll] = useState(false);
  const answer = (c: Choice) => void api.jobAnswer(j.id, c, all && c !== "stop").catch(fail);
  const side = (label: string, s: typeof q.incoming) => s && <div><em>{label}</em><span>{q.kind === "folderExists" ? "" : size(s.size)}</span><span>{when(s.modified)}</span></div>;
  return (
    <div className="ask">
      <p><b>{q.name}</b> {q.message}</p>
      {(q.incoming || q.existing) && <div className="sides">{side("New", q.incoming)}{side("Already there", q.existing)}</div>}
      <label className="check"><input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} /> Do this for all the others too</label>
      <div className="answers">{q.choices.map((c) => <button key={c} className={c === "keepBoth" || c === "retry" ? "main" : ""} onClick={() => answer(c)}>{WORDS[c]}</button>)}</div>
    </div>
  );
}
