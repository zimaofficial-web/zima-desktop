// The panel on the right and the large view on Space. Text is shown as text, never as a page.

import { useEffect, useState } from "react";
import { api, say, thumb, type Preview as Kind, type Row } from "./api";
import { items, number, size, typeName, whenFull } from "./format";
import { FileIcon } from "./icons";

interface Got {
  path: string;
  preview?: Kind;
  typeName?: string;
  bad?: string;
}
export function Content({ path, row, large }: { path: string; row: Row; large?: boolean }) {
  const [got, setGot] = useState<Got | null>(null);
  const [broken, setBroken] = useState(false);
  useEffect(() => {
    let over = false;
    setBroken(false);
    // Holding an arrow key passes over many files: only read the one it stops at.
    const t = window.setTimeout(() => {
      api
        .preview(path)
        .then((r) => over || setGot({ path, ...r }))
        .catch((e) => over || setGot({ path, bad: say(e) }));
    }, 60);
    return () => ((over = true), window.clearTimeout(t));
  }, [path, row.modified, row.size]);
  const g = got?.path === path ? got : null;
  const p = g?.preview;
  const pictured = (row.family === "image" || row.family === "video" || row.family === "pdf") && !broken;
  return (
    <div className={`content ${large ? "large" : ""}`}>
      {pictured ? (
        <img className="shot" src={thumb(path, large ? 1024 : 512, row.modified)} alt={row.name} onError={() => setBroken(true)} />
      ) : p?.type === "text" ? (
        <pre>{p.text}{p.cut ? "\n\n… only the beginning is shown" : ""}</pre>
      ) : p?.type === "archive" ? (
        <div className="entries">
          {p.entries.slice(0, large ? 500 : 60).map((e, i) => (
            <div key={i}><span>{e.name}</span><em>{e.folder ? "" : size(e.size)}</em></div>
          ))}
        </div>
      ) : p?.type === "folder" ? (
        <div className="sample">
          <FileIcon path={path} family="folder" ext="" size={large ? 120 : 84} modified={0} />
          <p>{p.sample.join(", ")}{p.items > p.sample.length ? "…" : ""}</p>
        </div>
      ) : (
        <div className="sample">
          <FileIcon path={path} family={row.family} ext={row.ext} size={large ? 120 : 84} modified={0} plain />
          <p>{g?.bad ?? (p?.type === "none" ? p.reason : "")}</p>
        </div>
      )}
      <div className="caption">
        <b>{row.name}</b>
        <dl>
          <dt>Kind</dt><dd>{row.folder ? "Folder" : (g?.typeName ?? typeName(row))}</dd>
          {!row.folder && <><dt>Size</dt><dd>{size(row.size)}</dd></>}
          {p?.type === "folder" && <><dt>Holds</dt><dd>{items(p.items)}</dd></>}
          {p?.type === "image" && <><dt>Picture</dt><dd>{number(p.width)} × {number(p.height)}</dd></>}
          {p?.type === "archive" && <><dt>Holds</dt><dd>{number(p.count)} entries, {size(p.size)}</dd></>}
          <dt>Changed</dt><dd>{whenFull(row.modified)}</dd>
          <dt>Owner</dt><dd>{row.owner} <code>{row.mode}</code></dd>
        </dl>
      </div>
    </div>
  );
}
