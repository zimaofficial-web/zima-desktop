// Self-check of scripts/update-file.mjs with a throwaway key: node scripts/check-update-file.mjs
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { appendFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { newer, publish } from "./update-file.mjs";

const dir = mkdtempSync(join(tmpdir(), "zima-update-"));
const cli = "node_modules/@tauri-apps/cli/tauri.js";
const tauri = (...args) => execFileSync(process.execPath, [cli, "signer", ...args], { stdio: "pipe" });
try {
  for (const k of ["a", "b"]) tauri("generate", "--ci", "-p", "pw", "-w", join(dir, k));
  const pub = readFileSync(join(dir, "a.pub"), "utf8");
  const page = join(dir, "page");
  mkdirSync(join(page, "windows"), { recursive: true });
  const readme = `[Download Zima 1.0.0](https://x/windows/Zima_1.0.0_x64-setup.exe)\nSHA-256: \`${"0".repeat(64)}\`\n`;
  writeFileSync(join(page, "README.md"), readme);
  const make = (version, { key = "a", signedAs = version } = {}) => {
    const f = join(dir, `Zima_${version}_x64-setup.exe`);
    writeFileSync(f, `installer ${version}`);
    tauri("sign", "-f", join(dir, key), "-p", "pw", ...(signedAs ? ["--app-version", signedAs] : []), f);
    return f;
  };
  const refused = (file, why) => {
    const before = [readFileSync(join(page, "README.md"), "utf8")];
    assert.throws(() => publish(file, page, pub), why);
    assert.deepEqual([readFileSync(join(page, "README.md"), "utf8")], before, "a refused installer changes nothing");
  };

  const good = make("1.2.0");
  assert.equal(publish(good, page, pub), "1.2.0");
  const json = JSON.parse(readFileSync(join(page, "latest.json"), "utf8"));
  assert.equal(json.version, "1.2.0");
  assert.match(json.platforms["windows-x86_64"].url, /zima-downloads\/HEAD\/windows\/Zima_1\.2\.0_x64-setup\.exe$/);
  assert.match(readFileSync(join(page, "README.md"), "utf8"), /Download Zima 1\.2\.0\]\(https:\/\/x\/windows\/Zima_1\.2\.0_/);
  assert.equal(publish(good, page, pub), "1.2.0", "the same version again is fine");

  refused(make("1.1.9"), /already offered/);
  refused(make("1.3.0", { key: "b" }), /another key/);
  refused(make("1.3.0", { signedAs: "1.1.0" }), /signed as version 1\.1\.0/);
  refused(make("1.3.0", { signedAs: null }), /does not say which version/);
  const changed = make("1.3.0");
  appendFileSync(changed, "!");
  refused(changed, /changed after it was signed/);
  const bare = join(dir, "Zima_1.4.0_x64-setup.exe");
  writeFileSync(bare, "x");
  refused(bare, /\.sig is missing/);
  assert.ok(newer("1.10.0", "1.9.9") && !newer("1.2.0", "1.2.0") && !newer("0.9.0", "1.0.0"));
  console.log("update-file: ok");
} finally {
  rmSync(dir, { recursive: true, force: true });
}
