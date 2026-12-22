// Zima's volume pop-up (?window=volume, Windows): a small glass pill shown for a moment when a volume key is pressed, in
// place of Windows' own (src-tauri/src/volume_popup.rs shows, hides and closes the window). Only to look at: clicks go
// through it.

import { useEffect, useState } from "react";
import { useI18n } from "../i18n";
import { ipc, on } from "../lib/ipc";
import { VolumeGlyph, volumeLevel } from "../widgets/VolumeWidget";

export function VolumePopup() {
  const { td } = useI18n();
  const [level, setLevel] = useState({ volume: 0, muted: false });
  const [shown, setShown] = useState(false);
  useEffect(() => {
    const show = on("volume:show", (next) => {
      setLevel(next);
      setShown(true);
    });
    const hide = on("volume:hide", () => setShown(false));
    void Promise.all([show, hide]).then(() => ipc.volumePopupReady()).catch(() => undefined);
    return () => void Promise.all([show, hide]).then((offs) => offs.forEach((off) => off()));
  }, []);
  const filled = level.muted ? 0 : level.volume;
  return (
    <div className="flex h-full w-full items-center justify-center" dir="ltr">
      <div
        role="status"
        aria-label={`${td("settings.volumePopupName", "Volume")} ${filled}%`}
        className="lb-menu flex items-center gap-3.5"
        style={{
          width: 272,
          height: 48,
          padding: "0 18px",
          borderRadius: 24,
          color: "var(--lb-text)",
          opacity: shown ? 1 : 0,
          transform: shown ? "none" : "translateY(6px) scale(0.96)",
          transition: "opacity 160ms ease, transform 220ms cubic-bezier(0.2, 0.9, 0.3, 1.1)",
        }}
      >
        <VolumeGlyph level={volumeLevel(level.volume, level.muted)} size={19} />
        <span className="relative h-[6px] flex-1 overflow-hidden rounded-full" style={{ background: "var(--lb-track)" }}>
          <span className="absolute inset-y-0 left-0 rounded-full" style={{ width: `${filled}%`, background: "var(--lb-accent)", transition: "width 110ms ease-out" }} />
        </span>
        <span className="w-7 text-right text-[14px] font-semibold tabular-nums">{level.volume}</span>
      </div>
    </div>
  );
}
