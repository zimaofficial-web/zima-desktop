// Drives the real app through WebKit's own WebDriver: real clicks, keys and drags, in a real window.
import { spawn } from "node:child_process";
import { setTimeout as sleep } from "node:timers/promises";

const KEYS = { Enter: "\uE007", Escape: "\uE00C", Backspace: "\uE003", Tab: "\uE004", Delete: "\uE017", ArrowDown: "\uE015", ArrowUp: "\uE013", ArrowLeft: "\uE012", ArrowRight: "\uE014", Home: "\uE011", End: "\uE010", PageDown: "\uE00F", PageUp: "\uE00E", Space: " ", Ctrl: "\uE009", Shift: "\uE008", Alt: "\uE00A", F2: "\uE032", F3: "\uE033", F4: "\uE034", F5: "\uE035", F6: "\uE036", F9: "\uE039", F11: "\uE03B" };
const ELEMENT = "element-6066-11e4-a52e-4f735466cecf";

export async function open(binary, args = [], port = 4491) {
  const driver = spawn("WebKitWebDriver", [`--port=${port}`], { env: { ...process.env, TAURI_AUTOMATION: "true", TAURI_WEBVIEW_AUTOMATION: "true" }, stdio: ["ignore", "ignore", "inherit"] });
  const call = async (method, path, body) => {
    const r = await fetch(`http://127.0.0.1:${port}${path}`, { method, body: body && JSON.stringify(body) });
    const v = (await r.json()).value;
    if (v?.error) throw new Error(`${v.error}: ${v.message}`);
    return v;
  };
  for (let i = 0; ; i++) {
    try {
      await call("GET", "/status");
      break;
    } catch (e) {
      if (i > 50) throw e;
      await sleep(100);
    }
  }
  const s = await call("POST", "/session", { capabilities: { alwaysMatch: { "webkitgtk:browserOptions": { binary, args } } } });
  const base = `/session/${s.sessionId}`;
  const js = (script, ...a) => call("POST", `${base}/execute/sync`, { script, args: a });
  const until = async (what, f, ms = 8000) => {
    const end = Date.now() + ms;
    let last;
    for (;;) {
      try {
        const v = await f();
        if (v) return v;
      } catch (e) {
        last = e;
      }
      if (Date.now() > end) throw new Error(`waited for: ${what}${last ? ` (${last.message})` : ""}`);
      await sleep(60);
    }
  };
  // Finds a visible element by selector and, optionally, its text.
  const find = (sel, text, ms) =>
    until(`${sel} ${text ?? ""}`, () => js(`const t=arguments[1]; return [...document.querySelectorAll(arguments[0])].filter((e)=>e.getClientRects().length && (t==null || e.textContent.trim()===t || (t.startsWith("~") && e.textContent.includes(t.slice(1))))).pop() ?? null`, sel, text ?? null), ms);
  const rect = (el) => js("const r=arguments[0].getBoundingClientRect(); return {x:Math.round(r.left+Math.min(r.width/2,90)),y:Math.round(r.top+r.height/2)}", el);
  const act = (actions) => call("POST", `${base}/actions`, { actions });
  const pointer = (...actions) => ({ type: "pointer", id: "mouse", parameters: { pointerType: "mouse" }, actions });
  const go = (p, duration = 0) => ({ type: "pointerMove", x: p.x, y: p.y, duration });
  const D = (button = 0) => ({ type: "pointerDown", button });
  const U = (button = 0) => ({ type: "pointerUp", button });
  const held = async (keys, f) => {
    if (!keys?.length) return f();
    await act([{ type: "key", id: "kb", actions: keys.map((k) => ({ type: "keyDown", value: KEYS[k] })) }]);
    await f();
    await act([{ type: "key", id: "kb", actions: keys.map((k) => ({ type: "keyUp", value: KEYS[k] })) }]);
  };
  const click = async (sel, text, o = {}) => {
    const el = typeof sel === "string" ? await find(sel, text, o.ms) : sel;
    const p = await rect(el);
    await held(o.with, () => act([pointer(go(p), ...(o.twice ? [D(), U(), D(), U()] : [D(o.button), U(o.button)]))]));
  };
  return {
    js, find, click, until, sleep,
    double: (sel, text) => click(sel, text, { twice: true }),
    right: (sel, text) => click(sel, text, { button: 2 }),
    row: (name) => find(".item", null).then(() => until(`file ${name}`, () => js(`return [...document.querySelectorAll(".pane.active .item, .pane:only-child .item")].find((e)=>(e.querySelector(".c-name > span:last-child, .g-name")?.textContent)===arguments[0]) ?? null`, name))),
    rows: () => js(`return [...document.querySelectorAll(".item")].map((e)=>e.querySelector(".c-name > span:last-child, .g-name")?.textContent)`),
    key: async (combo) => {
      const parts = combo.split("+");
      const k = parts.pop();
      const v = KEYS[k] ?? k;
      const mods = parts.map((m) => KEYS[m]);
      await act([{ type: "key", id: "kb", actions: [...mods.map((value) => ({ type: "keyDown", value })), { type: "keyDown", value: v }, { type: "keyUp", value: v }, ...mods.reverse().map((value) => ({ type: "keyUp", value }))] }]);
    },
    type: (text) => act([{ type: "key", id: "kb", actions: [...text].flatMap((value) => [{ type: "keyDown", value }, { type: "keyUp", value }]) }]),
    /** Types into the focused box, replacing what it holds. */
    fill: (text) => js(`const i = document.activeElement; if (i.tagName !== "INPUT") throw new Error("no text box has the keyboard"); i.select(); document.execCommand("insertText", false, arguments[0])`, text),
    picture: async (file) => (await import("node:fs/promises")).writeFile(file, Buffer.from(await call("GET", `${base}/screenshot`), "base64")),
    end: async () => {
      await call("DELETE", base).catch(() => {});
      driver.kill();
    },
    ELEMENT,
  };
}
