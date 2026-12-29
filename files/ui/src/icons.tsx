// File and folder pictures: drawn here, so they look the same on every desktop. A folder is Zima blue; a file is a sheet
// with its family's colour and sign.

import { AppWindow, Archive, Braces, CaseSensitive, Clapperboard, Disc3, File as Plain, FileText, Image as Picture, Link2, Music, Package, Presentation, Sheet, Text, type LucideIcon } from "lucide-react";
import { useState } from "react";
import { thumb, type Family } from "./api";

export const COLORS: Record<Family, string> = {
  folder: "#3d9bff", image: "#22b8a7", video: "#9b7bff", audio: "#f0719b", pdf: "#ef5f55", document: "#5b8def", spreadsheet: "#3fae6a", presentation: "#f09a4a",
  text: "#8f9bb0", code: "#5cb3d9", archive: "#d9a93c", package: "#b98a5e", disk: "#7d8799", font: "#c57bd6", program: "#6f7f9e", other: "#94a0b5",
};
const SIGNS: Record<Family, LucideIcon> = {
  folder: Plain, image: Picture, video: Clapperboard, audio: Music, pdf: FileText, document: FileText, spreadsheet: Sheet, presentation: Presentation, text: Text, code: Braces,
  archive: Archive, package: Package, disk: Disc3, font: CaseSensitive, program: AppWindow, other: Plain,
};

export function Glyph({ family, size, ext = "", link = false, broken = false }: { family: Family; size: number; ext?: string; link?: boolean; broken?: boolean }) {
  const Sign = SIGNS[family];
  const color = broken ? "var(--red)" : COLORS[family];
  return (
    <span className="glyph" style={{ width: size, height: size }} aria-hidden>
      {family === "folder" ? (
        <svg viewBox="0 0 48 48" width={size} height={size}>
          <path d="M5 13a4 4 0 0 1 4-4h9.2a4 4 0 0 1 2.9 1.2l2.6 2.8H39a4 4 0 0 1 4 4v4H5z" fill={color} opacity=".62" />
          <path d="M5 19.5A3.5 3.5 0 0 1 8.5 16h31a3.5 3.5 0 0 1 3.5 3.5V36a4 4 0 0 1-4 4H9a4 4 0 0 1-4-4z" fill={color} />
          <path d="M8.5 16h31a3.5 3.5 0 0 1 3.5 3.5v1A3.5 3.5 0 0 0 39.5 17h-31A3.5 3.5 0 0 0 5 20.500v-1A3.5 3.5 0 0 1 8.500 16z" fill="#fff" opacity=".35" />
        </svg>
      ) : (
        <>
          <svg viewBox="0 0 48 48" width={size} height={size}>
            <path d="M10 8a4 4 0 0 1 4-4h14.500L38 13.500V40a4 4 0 0 1-4 4H14a4 4 0 0 1-4-4z" fill="var(--sheet)" stroke="var(--sheet-line)" strokeWidth="1.200" />
            <path d="M28.500 4 38 13.500h-6.500a3 3 0 0 1-3-3z" fill={color} opacity=".55" />
            {size >= 40 && ext && ext.length <= 4 && (
              <text x="24" y="39.500" textAnchor="middle" fontSize="7.500" fontWeight="700" fill={color} letterSpacing=".3">
                {ext.toUpperCase()}
              </text>
            )}
          </svg>
          <Sign size={Math.round(size * 0.36)} color={color} strokeWidth={size < 28 ? 2.4 : 2} style={{ top: size >= 40 && ext && ext.length <= 4 ? "54%" : "60%" }} />
        </>
      )}
      {link && <Link2 className="linkmark" size={Math.max(9, Math.round(size * 0.3))} color={broken ? "var(--red)" : "var(--text)"} />}
    </span>
  );
}

/** Kinds that may have a picture of their content; videos and PDFs only when another program made one already. */
const PICTURED = new Set<Family>(["image", "video", "pdf"]);
const missing = new Set<string>();

export function FileIcon({ path, family, ext, size, modified, link, broken, plain }: { path: string; family: Family; ext: string; size: number; modified: number; link?: boolean; broken?: boolean; plain?: boolean }) {
  const px = size * window.devicePixelRatio > 128 ? 256 : 128;
  const src = thumb(path, px, modified);
  const [bad, setBad] = useState("");
  if (plain || broken || !PICTURED.has(family) || bad === src || missing.has(src)) return <Glyph family={family} size={size} ext={ext} link={link} broken={broken} />;
  return (
    <span className="glyph" style={{ width: size, height: size }} aria-hidden>
      <img
        src={src}
        alt=""
        draggable={false}
        decoding="async"
        onError={() => {
          if (missing.size > 5000) missing.clear();
          missing.add(src);
          setBad(src);
        }}
      />
      {link && <Link2 className="linkmark" size={Math.max(9, Math.round(size * 0.3))} />}
    </span>
  );
}

/** The Zima mark, as in the logo. */
export function Mark({ size }: { size: number }) {
  return (
    <svg viewBox="40 90 430 360" width={size} height={(size * 360) / 430} aria-hidden>
      <g transform="translate(70 0) skewX(-16)">
        <path d="M150 122 H340 L160 290 H352" fill="none" stroke="currentColor" strokeWidth="46" strokeMiterlimit="10" strokeLinecap="square" />
        <path d="M151 267 L58 313 L200 313 Z" fill="currentColor" />
      </g>
      <path d="M60 408 Q258 362 452 318 Q258 376 60 412 Z" fill="currentColor" />
      <circle cx="256" cy="398" r="32" fill="var(--accent)" />
    </svg>
  );
}
