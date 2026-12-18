// Pure spring-easing maths for the Live / Dynamic Island — no DOM, no React — so it can be unit-tested.

/**
 * Step response of an underdamped spring as a CSS `linear()` easing (Chromium 113+): one small overshoot,
 * settled in `ms`. omega = natural frequency (rad/s), zeta = damping ratio (< 1 for an overshoot).
 */
export function springEasing(omega = 18, zeta = 0.62, samples = 36): { easing: string; ms: number } {
  const wd = omega * Math.sqrt(1 - zeta * zeta);
  const settle = 4.6 / (zeta * omega);
  const points: number[] = [];
  for (let i = 0; i <= samples; i++) {
    const t = (settle * i) / samples;
    const x = 1 - Math.exp(-zeta * omega * t) * (Math.cos(wd * t) + (zeta / Math.sqrt(1 - zeta * zeta)) * Math.sin(wd * t));
    points.push(i === samples ? 1 : Number(x.toFixed(4)));
  }
  return { easing: `linear(${points.join(", ")})`, ms: Math.round(settle * 1000) };
}
