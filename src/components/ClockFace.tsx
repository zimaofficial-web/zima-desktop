// A clock face: digital (big time, optional seconds) or analog (SVG dial). Used by the cover screen and
// available for widgets. Pure presentational — the caller passes the Date and the styling.

export interface ClockFaceProps {
  now: Date;
  mode: "digital" | "analog";
  /** Clock diameter (analog) / font-size basis (digital), in px. */
  size: number;
  seconds?: boolean;
  /** CSS font-family for the digital readout. */
  fontFamily?: string;
  /** Main colour (hands, digits). Defaults to currentColor. */
  color?: string;
  /** 24-hour digital readout. Default follows the locale. */
  hour12?: boolean;
}

function pad(n: number): string {
  return String(n).padStart(2, "0");
}

export function ClockFace({ now, mode, size, seconds = false, fontFamily, color = "currentColor", hour12 }: ClockFaceProps) {
  if (mode === "analog") {
    const r = size / 2;
    const h = now.getHours() % 12;
    const m = now.getMinutes();
    const s = now.getSeconds();
    const hourAngle = h * 30 + m * 0.5;
    const minAngle = m * 6 + s * 0.1;
    const secAngle = s * 6;
    const hand = (angle: number, len: number, width: number, stroke: string, round = true) => {
      const rad = ((angle - 90) * Math.PI) / 180;
      return (
        <line
          x1={r}
          y1={r}
          x2={r + Math.cos(rad) * len}
          y2={r + Math.sin(rad) * len}
          stroke={stroke}
          strokeWidth={width}
          strokeLinecap={round ? "round" : "butt"}
        />
      );
    };
    const ticks = Array.from({ length: 12 }, (_, i) => {
      const rad = ((i * 30 - 90) * Math.PI) / 180;
      const outer = r - size * 0.03;
      const inner = r - size * (i % 3 === 0 ? 0.1 : 0.07);
      return (
        <line
          key={i}
          x1={r + Math.cos(rad) * inner}
          y1={r + Math.sin(rad) * inner}
          x2={r + Math.cos(rad) * outer}
          y2={r + Math.sin(rad) * outer}
          stroke={color}
          strokeOpacity={i % 3 === 0 ? 0.9 : 0.4}
          strokeWidth={i % 3 === 0 ? size * 0.012 : size * 0.008}
          strokeLinecap="round"
        />
      );
    });
    return (
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} role="img" aria-label="clock">
        <circle cx={r} cy={r} r={r - size * 0.015} fill="none" stroke={color} strokeOpacity={0.18} strokeWidth={size * 0.01} />
        {ticks}
        {hand(hourAngle, r * 0.5, size * 0.022, color)}
        {hand(minAngle, r * 0.72, size * 0.016, color)}
        {seconds && hand(secAngle, r * 0.78, size * 0.008, "var(--lb-accent, #ff5a5f)")}
        <circle cx={r} cy={r} r={size * 0.022} fill={color} />
      </svg>
    );
  }
  // digital
  let hr = now.getHours();
  const use12 = hour12 ?? (new Intl.DateTimeFormat(undefined, { hour: "numeric" }).resolvedOptions().hour12 ?? true);
  const suffix = use12 ? (hr < 12 ? " AM" : " PM") : "";
  if (use12) hr = hr % 12 === 0 ? 12 : hr % 12;
  const text = `${use12 ? hr : pad(hr)}:${pad(now.getMinutes())}${seconds ? ":" + pad(now.getSeconds()) : ""}`;
  return (
    <div style={{ fontFamily, color, fontSize: size, fontWeight: 600, lineHeight: 1, fontVariantNumeric: "tabular-nums", letterSpacing: "-0.02em", whiteSpace: "nowrap" }}>
      {text}
      {suffix && <span style={{ fontSize: size * 0.3, fontWeight: 500, opacity: 0.7, marginLeft: size * 0.06 }}>{suffix.trim()}</span>}
    </div>
  );
}
