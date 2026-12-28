// Checks every outside library AionComics is built with (the exact versions in src-tauri/Cargo.lock
// and package-lock.json) against OSV, the public database of known security problems in libraries
// (it includes RustSec's and GitHub's). Run before a release:
//
//   node scripts/check-libraries.mjs
//
// Exits with 1 if any library has a known problem. Notes (a library no longer looked after, say)
// are listed but don't fail it. Only library names and versions are sent.
import { readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");

// Looked at and found not to reach AionComics, with why. Listed as notes, not problems. Take an
// entry out once the fix is in.
const NO_SERVER = "SvelteKit's server side; AionComics is built to plain files with no SvelteKit server (fixed only in SvelteKit 3)";
const ACCEPTED = {
  "GHSA-27mw-82g8-phjj": NO_SERVER,
  "GHSA-3r8g-jcqq-3p5j": NO_SERVER,
  "GHSA-6cf5-gc4q-fm3x": NO_SERVER,
  "GHSA-pfhg-q3qv-9q6r": NO_SERVER,
  "GHSA-pxg6-pf52-xh8x": "only SvelteKit's server reads cookies with it; AionComics has none (fixed only in SvelteKit 3)",
  "RUSTSEC-2026-0620": "only builds made with nightly Rust are affected, and never x25519, the one part used (by age, for backup passwords)",
  "RUSTSEC-2026-0724": "D-Bus, only in Linux builds of the single-instance plugin; the Windows app has none of it",
};
const libs = [];

// Cargo.lock: [[package]] blocks; only ones from crates.io (not the app itself or git sources).
for (const block of readFileSync(join(root, "src-tauri/Cargo.lock"), "utf8").split("[[package]]").slice(1)) {
  const name = block.match(/^name = "(.+)"$/m)?.[1];
  const version = block.match(/^version = "(.+)"$/m)?.[1];
  if (name && version && /^source = "registry\+/m.test(block)) libs.push({ ecosystem: "crates.io", name, version });
}
// package-lock.json: every installed package, by its folder under node_modules.
for (const [path, p] of Object.entries(JSON.parse(readFileSync(join(root, "package-lock.json"), "utf8")).packages ?? {})) {
  if (!path || !p.version || p.link) continue;
  libs.push({ ecosystem: "npm", name: p.name ?? path.slice(path.lastIndexOf("node_modules/") + 13), version: p.version, dev: !!p.dev });
}
const seen = new Set();
const unique = libs.filter((l) => !seen.has(`${l.ecosystem} ${l.name} ${l.version}`) && seen.add(`${l.ecosystem} ${l.name} ${l.version}`));

async function post(url, body) {
  const r = await fetch(url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) });
  if (!r.ok) throw new Error(`${url}: ${r.status} ${await r.text()}`);
  return r.json();
}

const found = new Map(); // advisory id -> libraries it was found in
for (let i = 0; i < unique.length; i += 500) {
  const part = unique.slice(i, i + 500);
  const { results } = await post("https://api.osv.dev/v1/querybatch", {
    queries: part.map((l) => ({ package: { ecosystem: l.ecosystem, name: l.name }, version: l.version })),
  });
  results.forEach((r, k) => (r.vulns ?? []).forEach((v) => found.set(v.id, [...(found.get(v.id) ?? []), part[k]])));
}

const records = new Map();
for (const id of found.keys()) records.set(id, await (await fetch(`https://api.osv.dev/v1/vulns/${id}`)).json());
// RustSec marks advisories that aren't security holes (unmaintained, unsound, yanked) as "informational".
const informational = (v) => (v.affected ?? []).map((a) => a.database_specific?.informational ?? a.ecosystem_specific?.informational).find(Boolean);
const problems = [];
const notes = [];
const done = new Set();
for (const [id, where] of found) {
  if (done.has(id)) continue;
  // The same problem is often listed twice (RustSec and GitHub): show it once, under both names.
  const same = [id, ...(records.get(id).aliases ?? [])].filter((a) => records.has(a));
  same.forEach((a) => done.add(a));
  const vs = same.map((a) => records.get(a));
  const accepted = same.map((a) => ACCEPTED[a]).find(Boolean);
  const info = vs.map(informational).find(Boolean) ?? (accepted && `doesn't apply: ${accepted}`);
  const fixed = [...new Set(vs.flatMap((v) => (v.affected ?? []).filter((a) => where.some((l) => l.name === a.package?.name))
    .flatMap((a) => (a.ranges ?? []).flatMap((r) => (r.events ?? []).map((e) => e.fixed).filter(Boolean)))))];
  const libsText = where.map((l) => `${l.name} ${l.version}${l.dev ? " (build tool only)" : ""}`).join(", ");
  const summary = vs.map((v) => v.summary).find(Boolean) ?? vs[0].details?.split("\n")[0] ?? "";
  const fix = fixed.length ? ` -> fixed in ${fixed.join(", ")}` : "";
  (info ? notes : problems).push(`${same.join(" / ")}${info ? ` [${info}]` : ""}: ${libsText}${fix}\n    ${summary}`);
}

const crates = unique.filter((l) => l.ecosystem === "crates.io").length;
console.log(`Checked ${crates} Rust libraries and ${unique.length - crates} web libraries.`);
if (notes.length) console.log(`\nNotes (${notes.length}):\n  ${notes.join("\n  ")}`);
if (problems.length) {
  console.log(`\nKnown problems (${problems.length}):\n  ${problems.join("\n  ")}`);
  process.exit(1);
}
console.log("\nNo known problems.");
