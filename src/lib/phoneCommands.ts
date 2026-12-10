// What the search bar understands about the paired phone and the focus timer: « find my phone »,
// « screenshot to phone », « send to phone », « focus 25 », « stop focus ». Pure, for scripts/check-phone.mjs.
import { fold } from "./smartSearch";

export type PhoneCmd = "ring" | "screenshot" | "files" | "clipboard";

const PHONE_WORDS: Record<PhoneCmd, string[]> = {
  ring: ["find my phone", "find phone", "ring my phone", "ring phone", "where is my phone", "locate phone", "trouver mon téléphone", "faire sonner", "buscar mi teléfono", "handy finden", "trova telefono"],
  screenshot: ["screenshot to phone", "send screenshot", "screenshot to my phone", "screen to phone", "capture to phone", "capture vers le téléphone", "envoyer une capture"],
  files: ["send to phone", "send to my phone", "send file", "send files", "file to phone", "files to phone", "envoyer au téléphone", "enviar al teléfono", "an handy senden"],
  clipboard: ["send clipboard", "clipboard to phone", "copy to phone", "presse-papiers vers le téléphone"],
};

/** Phone commands the query asks for, best first. A prefix of four letters or more is enough (« find m »). */
export function phoneMatches(query: string): PhoneCmd[] {
  const q = fold(query.trim()).replace(/\s+/g, " ");
  if (q.length < 4) return [];
  return (Object.keys(PHONE_WORDS) as PhoneCmd[]).filter((cmd) => PHONE_WORDS[cmd].some((w) => fold(w) === q || fold(w).startsWith(q) || q.startsWith(fold(w))));
}

const FOCUS_WORDS = ["focus", "focus mode", "do not disturb", "dnd", "concentration", "concentre", "fokus", "concentracion", "concentrazione"];
const STOP_WORDS = ["stop", "end", "off", "cancel", "quit", "arreter", "fin", "terminer"];

/**
 * « focus » = 25 min, « focus 45 », « focus for 1 hour », « focus 90 min », « do not disturb 30 » → minutes;
 * « stop focus », « focus off », « end focus » → "stop". Anything else → null.
 */
export function focusMatch(query: string): number | "stop" | null {
  const q = ` ${fold(query.trim()).replace(/\s+/g, " ")} `;
  const topic = FOCUS_WORDS.map(fold).sort((a, b) => b.length - a.length).find((w) => q.includes(` ${w} `));
  if (!topic) return null;
  let rest = q.replace(` ${topic} `, " ").trim();
  if (STOP_WORDS.some((w) => rest === w || rest.split(" ").includes(w))) return "stop";
  rest = rest.replace(/^(for|pour|por|fur|per) /, "");
  if (rest === "") return 25;
  const m = rest.match(/^(\d{1,3}(?:[.,]\d)?)\s*(m|min|mins|minute|minutes|h|hr|hrs|hour|hours|heure|heures|hora|horas|stunde|stunden)?$/);
  if (!m) return null;
  const n = parseFloat(m[1].replace(",", "."));
  const minutes = m[2] && /^h/.test(m[2]) ? n * 60 : n;
  return minutes >= 1 && minutes <= 600 ? Math.round(minutes) : null;
}
