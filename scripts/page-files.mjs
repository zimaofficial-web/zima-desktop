// Puts new packages on the download page: Zima for Linux, and Zima Files for Windows and Linux. (Zima's own Windows
// installer goes through update-file.mjs, which also checks its signature and offers it to installed copies.)
//
//   node scripts/page-files.mjs <folder with the packages of one release> <zima-downloads folder>
//
// For each package it finds, the page's link, version, size and checksum change and the older file goes. It prints the
// checksums: compare them with the ones in the release build's log or its SHA256SUMS.txt.
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { newer } from "./update-file.mjs";

const V = String.raw`(\d+\.\d+\.\d+)`;
// [the name a build gives it, the name on the page (@ is the version), its folder]
const KINDS = [
  [`^Zima_${V}_amd64\\.deb$`, "Zima_@_amd64.deb", "linux"],
  [`^Zima-${V}-1\\.x86_64\\.rpm$`, "Zima-@-1.x86_64.rpm", "linux"],
  [`^Zima[ .-]Files_${V}_x64-setup\\.exe$`, "Zima-Files_@_x64-setup.exe", "windows"],
  [`^zima-files-portable\\.zip$`, "Zima-Files_@_portable.zip", "windows"],
  [`^Zima[ .-]Files_${V}_amd64\\.deb$`, "Zima-Files_@_amd64.deb", "linux"],
  [`^Zima[ .-]Files-${V}-1\\.x86_64\\.rpm$`, "Zima-Files-@-1.x86_64.rpm", "linux"],
];
const sha = (data) => createHash("sha256").update(data).digest("hex");
const short = (version) => version.replace(/\.0$/, "");

const [folder, downloads] = process.argv.slice(2);
if (!folder || !downloads) throw new Error("usage: node scripts/page-files.mjs <folder> <zima-downloads folder>");
const names = readdirSync(folder);
const filesVersion = names.map((n) => n.match(`^Zima[ .-]Files[_-]${V}`)?.[1]).find(Boolean);
const readme = join(downloads, "README.md");
let page = readFileSync(readme, "utf8");
const done = [];
for (const [from, to, dir] of KINDS) {
  const name = names.find((n) => new RegExp(from).test(n));
  if (!name) continue;
  const version = name.match(from)[1] ?? filesVersion;
  if (!version) throw new Error(`${name}: which version is it? Put the .deb or the installer beside it`);
  const now = page.match(new RegExp(to.replaceAll(".", "\\.").replace("@", V)));
  if (!now) throw new Error(`the page has no link to a ${to}`);
  if (newer(now[1], version)) throw new Error(`the page already has ${now[0]}: ${version} is older`);
  const old = join(downloads, dir, now[0]);
  const was = sha(readFileSync(old));
  if (page.split(was).length !== 2) throw new Error(`${now[0]}: its checksum is not on the page exactly once`);
  const data = readFileSync(join(folder, name));
  const next = to.replace("@", version);
  const label = to.startsWith("Zima-Files") ? [`Zima Files ${short(now[1])}`, `Zima Files ${short(version)}`] : [`Zima ${now[1]}`, `Zima ${version}`];
  page = page
    .split("\n")
    .map((line) => (line.includes(`/${now[0]})`) ? line.replace(now[0], next).replace(...label).replace(/\d+ MB/, `${Math.round(data.length / 1e6)} MB`) : line))
    .join("\n")
    .replace(was, sha(data));
  done.push({ old, next: join(downloads, dir, next), source: join(folder, name), hash: sha(data) });
}
if (!done.length) throw new Error(`no package of Zima for Linux or Zima Files in ${folder}`);
// Nothing on disk changes before every package was understood.
for (const { old, next, source, hash } of done) {
  copyFileSync(source, next);
  if (old !== next && existsSync(old)) rmSync(old);
  console.log(`${hash}  ${next}`);
}
writeFileSync(readme, page);
