import { createRoot } from "react-dom/client";
import { api, isFault, joinPath, say, WIN } from "./api";
import { App } from "./App";
import { properties } from "./dialogs";
import { listenAll, loadPlaces, openTab, set } from "./store";
import "./style.css";

async function start() {
  document.documentElement.classList.toggle("win", WIN);
  listenAll();
  const s = await api.start();
  set({ home: s.home, version: s.version, admin: s.admin, settings: s.settings, undo: s.undo.label, jobs: Object.fromEntries(s.jobs.filter((j) => j.state === "running" || j.state === "paused" || j.state === "asking").map((j) => [j.id, j])) });
  openTab({ t: "folder", path: s.start.folder ?? s.home, select: s.start.select ?? undefined });
  loadPlaces();
  createRoot(document.getElementById("root")!).render(<App />);
  if (s.start.properties && s.start.folder && s.start.select) properties(joinPath(s.start.folder, s.start.select));
  // Shown once there is something to see: no white flash. (A hidden window gets no animation frames: a timer does.)
  window.setTimeout(() => void api.ready(), 30);
}
start().catch((e) => {
  document.getElementById("root")!.textContent = `Zima Files couldn't start: ${isFault(e) ? e.message : say(e)}`;
  void api.ready();
});
