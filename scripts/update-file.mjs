// Puts a signed Windows installer on the download page and writes the `latest.json` that installed copies of Zima read.
//
//   node scripts/update-file.mjs <Zima_1.2.3_x64-setup.exe> <zima-downloads folder>   (its .sig must be beside it)
//   node scripts/update-file.mjs --check-key    signs a small file with TAURI_SIGNING_PRIVATE_KEY, before a long build
//
// It refuses what installed copies would refuse, or should: a signature that is not from Zima's key, a signature made
// for another version, a changed installer, and a version older than the one already offered.
import { execFileSync } from "node:child_process";
import { createHash, createPublicKey, verify } from "node:crypto";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const RAW = "https://raw.githubusercontent.com/zimaofficial-web/zima-downloads/HEAD/windows/";
const conf = () => JSON.parse(readFileSync(join(ROOT, "src-tauri/tauri.conf.json"), "utf8"));

const lines = (base64) => Buffer.from(base64.trim(), "base64").toString("utf8").trim().split(/\r?\n/);
/** Raw Ed25519 key -> the form Node verifies with. */
const ed25519 = (raw) => createPublicKey({ key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), raw]), format: "der", type: "spki" });

/** The version a minisign signature vouches for; throws unless it is a valid signature of `data` by `pubkey`. */
export function signedVersion(data, sig, pubkey) {
  const key = Buffer.from(lines(pubkey)[1], "base64");
  const [, main, trusted, global] = lines(sig);
  if (!global || !trusted.startsWith("trusted comment: ")) throw new Error("this is not a signature made by `tauri build`");
  const signature = Buffer.from(main, "base64");
  if (!signature.subarray(2, 10).equals(key.subarray(2, 10))) throw new Error("signed with another key than the one Zima trusts");
  const hashed = signature.subarray(0, 2).toString() === "ED";
  const pub = ed25519(key.subarray(10));
  const body = signature.subarray(10);
  if (!verify(null, hashed ? createHash("blake2b512").update(data).digest() : data, pub, body)) throw new Error("the file was changed after it was signed");
  const comment = trusted.slice("trusted comment: ".length);
  if (!verify(null, Buffer.concat([body, Buffer.from(comment)]), pub, Buffer.from(global, "base64"))) throw new Error("the signature's comment was changed");
  const version = comment.split("\t").find((f) => f.startsWith("version:"))?.slice(8);
  if (!version) throw new Error("the signature does not say which version it is for (sign with --app-version)");
  return version.replace(/^v/, "");
}

export function newer(a, b) {
  const [x, y] = [a, b].map((v) => v.split(".").map(Number));
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
}

/** Copies the installer and writes latest.json + the page's link and checksum. Returns the version. */
export function publish(installer, downloads, pubkey, notes = "") {
  const name = basename(installer);
  const data = readFileSync(installer);
  if (!existsSync(`${installer}.sig`)) throw new Error(`${name}.sig is missing: this installer was built without the signing key`);
  const signature = readFileSync(`${installer}.sig`, "utf8").trim();
  const version = signedVersion(data, signature, pubkey);
  if (name !== `Zima_${version}_x64-setup.exe`) throw new Error(`${name} is signed as version ${version}`);
  const file = join(downloads, "latest.json");
  if (existsSync(file)) {
    const offered = JSON.parse(readFileSync(file, "utf8")).version;
    if (newer(offered, version)) throw new Error(`${offered} is already offered: ${version} is older`);
  }
  const readme = join(downloads, "README.md");
  const page = readFileSync(readme, "utf8");
  const next = page
    .replace(/Download Zima \d+\.\d+\.\d+/g, `Download Zima ${version}`)
    .replace(/Zima_\d+\.\d+\.\d+_x64-setup\.exe/g, name)
    .replace(/SHA-256: `[0-9a-f]{64}`/, `SHA-256: \`${createHash("sha256").update(data).digest("hex")}\``);
  if (!next.includes(name)) throw new Error("the download page has no link to update");
  const target = join(downloads, "windows", name);
  if (resolve(target) !== resolve(installer)) copyFileSync(installer, target);
  writeFileSync(readme, next);
  const json = { version, notes, pub_date: new Date().toISOString(), platforms: { "windows-x86_64": { signature, url: RAW + name } } };
  writeFileSync(`${file}.new`, `${JSON.stringify(json, null, 2)}\n`);
  renameSync(`${file}.new`, file);
  return version;
}

/** Fails now, not after a 20-minute build, when the key or its password is missing or wrong. */
function checkKey() {
  if (!process.env.TAURI_SIGNING_PRIVATE_KEY) throw new Error("the secret TAURI_SIGNING_PRIVATE_KEY is not set: see docs/RELEASING.md");
  const dir = mkdtempSync(join(tmpdir(), "zima-key-"));
  try {
    const file = join(dir, "probe.txt");
    writeFileSync(file, "zima");
    const cli = join(ROOT, "node_modules/@tauri-apps/cli/tauri.js");
    try {
      execFileSync(process.execPath, [cli, "signer", "sign", "--app-version", "0.0.1", file], { stdio: ["ignore", "ignore", "pipe"] });
    } catch {
      throw new Error("the signing key could not be opened: check TAURI_SIGNING_PRIVATE_KEY and its password");
    }
    signedVersion(readFileSync(file), readFileSync(`${file}.sig`, "utf8"), conf().plugins.updater.pubkey);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const [a, b] = process.argv.slice(2);
    if (a === "--check-key") {
      checkKey();
      console.log("signing key: ok");
    } else if (a && b) {
      const version = publish(a, b, conf().plugins.updater.pubkey);
      console.log(`latest.json now offers ${version}. Commit and push ${b} to make it live.`);
    } else {
      throw new Error("usage: node scripts/update-file.mjs <installer.exe> <zima-downloads folder> | --check-key");
    }
  } catch (e) {
    console.error(`update-file: ${e.message}`);
    process.exit(1);
  }
}
