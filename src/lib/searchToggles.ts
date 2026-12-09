// Switches the search bar can flip: « hotspot », « turn off wifi », « bluetooth on », « désactiver le wifi », « mute ».
// Pure, so scripts/check-toggles.mjs can test it without a window.
import { fold } from "./smartSearch";

export type ToggleId = "hotspot-on" | "hotspot-off" | "wifi-on" | "wifi-off" | "bluetooth-on" | "bluetooth-off" | "mute" | "unmute";

/** What each switch is called, in the languages Zima speaks (folded and matched like the other command words). */
const TOGGLE_TOPICS: { on: ToggleId; off: ToggleId; words: string[] }[] = [
  { on: "hotspot-on", off: "hotspot-off", words: ["hotspot", "mobile hotspot", "tethering", "point d'accès", "point d'acces", "partage de connexion", "punto de acceso", "zona wifi", "zugangspunkt", "punto di accesso", "ponto de acesso", "hotspot mobile", "hot spot"] },
  { on: "wifi-on", off: "wifi-off", words: ["wifi", "wi-fi", "wlan", "wireless", "sans fil", "inalámbrica"] },
  { on: "bluetooth-on", off: "bluetooth-off", words: ["bluetooth", "bt"] },
  { on: "unmute", off: "mute", words: ["sound", "audio", "volume", "son", "sonido", "ton", "suono", "geluid", "som"] },
];
const ON_WORDS = ["on", "enable", "activate", "start", "turn on", "switch on", "allumer", "allume", "activer", "active", "encender", "enciende", "activar", "einschalten", "aktivieren", "accendi", "attiva", "aanzetten", "inschakelen", "ligar", "ativar"];
const OFF_WORDS = ["off", "disable", "deactivate", "stop", "turn off", "switch off", "éteindre", "éteins", "désactiver", "désactive", "couper", "coupe", "apagar", "apaga", "desactivar", "ausschalten", "deaktivieren", "spegni", "disattiva", "uitzetten", "uitschakelen", "desligar", "desativar"];
const MUTE_WORDS = ["mute", "silence", "muet", "couper le son", "silenciar", "stumm", "muto", "dempen"];
const UNMUTE_WORDS = ["unmute", "remettre le son", "activer le son", "reactivar sonido", "ton an", "riattiva audio"];
const FILLER = new Set(["turn", "switch", "the", "my", "le", "la", "les", "mon", "ma", "el", "mi", "den", "die", "das", "il"]);

/**
 * « hotspot » offers both switches (on first); « turn off hotspot », « wifi off », « désactiver bluetooth » offer the
 * one asked for; « mute » / « unmute » act on the sound. Exported for the self-check.
 */
export function toggleMatches(query: string): ToggleId[] {
  const q = fold(query.trim());
  if (q.length < 3) return [];
  const folded = (list: string[]) => list.map(fold);
  if (folded(UNMUTE_WORDS).some((w) => q === w || q.startsWith(w + " "))) return ["unmute"];
  if (folded(MUTE_WORDS).some((w) => q === w || q.startsWith(w + " ") || (w.length > 4 && w.startsWith(q)))) return ["mute"];
  let wantOn = false;
  let wantOff = false;
  let rest = ` ${q} `;
  for (const w of folded([...ON_WORDS, ...OFF_WORDS]).sort((a, b) => b.length - a.length)) {
    if (rest.includes(` ${w} `)) {
      if (folded(OFF_WORDS).includes(w)) wantOff = true;
      else wantOn = true;
      rest = rest.replace(` ${w} `, " ");
    }
  }
  rest = rest.split(/\s+/).filter((x) => x && !FILLER.has(x)).join(" ");
  if (rest.length < 2) return [];
  const out: ToggleId[] = [];
  for (const topic of TOGGLE_TOPICS) {
    const hit = topic.words.some((w) => {
      const f = fold(w);
      return rest === f || (rest.length >= 3 && (f.startsWith(rest) || rest.startsWith(f + " ")));
    });
    if (!hit) continue;
    // Plain « sound » is a volume search, not a switch: offer mute only when asked.
    if (topic.on === "unmute" && !wantOn && !wantOff) continue;
    if (wantOn || !wantOff) out.push(topic.on);
    if (wantOff || !wantOn) out.push(topic.off);
  }
  return out;
}
