// Adding .rar and .7z archives end to end, in a test copy on the scratch comics folder.
import { connect, wait } from "./cdp.mjs";
import { existsSync, readdirSync } from "node:fs";
import { WORK as S, HOME, mine } from "./env.mjs";
const ROOT = S + "io-comics";
const DL = S + "io-downloads/archives";
const win = (p) => p.replaceAll("/", "\\");
const c = await connect(S + "shots/arcshots/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(300); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 5 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
await inv("set_library_root", { path: win(ROOT) });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
await c.reload();
await until(() => q(`!!window.__aionFiles`), 10000);
const nav = await inv("nav");
const dc = nav.collections.find((x) => x.name === "DC").id;

// ---- The review: every archive looked into, a line per series, covers from inside.
const R = '[aria-label="Adding comics"]';
const paths = readdirSync(DL).map((f) => win(`${DL}/${f}`));
await q(`window.__aionFiles.review = { paths: ${JSON.stringify(paths)}, target: { series: null, collection: ${dc}, title: "DC" } }; 1`);
await until(() => q(`document.querySelectorAll('${R} .group').length >= 6`), 20000);
// Its covers, and what each series has already, come in a moment later.
await until(() => q(`[...document.querySelectorAll('${R} .cov img')].filter((i) => i.naturalWidth > 0).length >= 11 && [...document.querySelectorAll('${R} .where')].some((w) => w.innerText.includes("there now"))`), 15000);
await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 895 });
await c.check("R1 review of rar and 7z");
const groups = await q(`[...document.querySelectorAll('${R} .group')].map((g) => g.querySelector('.name').innerText.replace(/\\s+/g, " ").trim() + " | " + g.querySelector('.where').innerText + " | " + g.querySelector('.n').innerText.replace("▾", "").trim())`);
console.log("   " + groups.join("\n   "));
const want = [
  ["Hellblazer", "DC › Hellblazer", "2 books"],
  ["Invincible", "DC › Invincible", "2 books"],
  ["Lazarus", "DC › Lazarus", "2 books"],
  ["Preacher", "DC › Preacher", "1 book"],
  ["Saga", "DC · 2 books there now", "2 books"],
  ["Sandman", "DC › Sandman", "2 books"],
];
for (const [name, where, n] of want) ok(`${name}: ${where}, ${n}`, groups.some((g) => g.startsWith(name) && g.includes(where) && g.endsWith(n)));
const covers = await q(`[...document.querySelectorAll('${R} .cov img')].filter((i) => i.naturalWidth > 0).length`);
ok("a cover for every book, from inside its archive", covers === 11, String(covers));
const label = await q(`[...document.querySelectorAll('${R} .pill')].pop().innerText`);
ok("Add 11", /Add 11/.test(label), label);

// ---- Add them.
await c.clickText(`${R} .pill`, "^Add");
const job = await until(async () => (await inv("jobs_list")).find((j) => j.kind === "add"));
const done = await until(async () => { const j = (await inv("jobs_list")).find((x) => x.id === job.id); return j && ["done", "failed", "cancelled"].includes(j.state) ? j : null; }, 60000);
ok("all 11 added, none failed", done?.state === "done" && done.outcome.added === 11 && !done.outcome.failed.length, JSON.stringify(done?.outcome));
const files = {
  "DC/Hellblazer/Hellblazer 001.cbz": 3, "DC/Hellblazer/Hellblazer 002.cbz": 3,
  "DC/Saga/Saga 006.cbz": 3, "DC/Saga/Saga 007.cbz": 3,
  "DC/Sandman/Sandman 01.cbz": 4, "DC/Sandman/Sandman 02.cbz": 4,
  "DC/Preacher/Preacher 001.cbr": 5,
  "DC/Lazarus/Lazarus 001.cbz": 3, "DC/Lazarus/Lazarus 002.cbz": 3,
  "DC/Invincible/Invincible 01.cbz": 4, "DC/Invincible/Invincible 02.cbz": 4,
};
const missing = Object.keys(files).filter((f) => !existsSync(`${ROOT}/${f}`));
ok("every book where it was shown to go", !missing.length, missing.join(", "));
const scratch = HOME + "/cache/bundles";
ok("nothing left unpacked in the scratch folder", !existsSync(scratch) || readdirSync(scratch).length === 0, existsSync(scratch) ? readdirSync(scratch).join(", ") : "");
ok("the originals are left where they were", readdirSync(DL).length === 6);
await until(async () => !(await inv("get_settings")).scanning, 20000);
ok("the job is named for where they went", done?.title === "11 to DC", done?.title);
// The finished job: a row per series, with how many went in.
await q(`window.__aionFiles.panel = true; 1`);
await until(() => q(`document.querySelectorAll(".activity .dest").length >= 6`), 8000);
const head = await q(`document.querySelector('.activity .job .t')?.innerText`);
const dests = await q(`[...document.querySelectorAll(".activity .dest")].map((d) => d.innerText.split(String.fromCharCode(10)).join(" ").trim())`);
console.log("   " + head + "\n   " + dests.join("\n   "));
ok("finished: titled by count, a row per series with its count", head === "Added 11 books" && dests.length === 6 && dests.some((d) => /^Saga 2 books/.test(d)) && dests.some((d) => /^Preacher 1 book/.test(d)));
await c.check("R1b finished job");
await q(`window.__aionFiles.panel = false; 1`);

// ---- Each one opens, with the right number of pages, and its pages show.
const view = await inv("collection", { id: dc });
for (const [rel, count] of Object.entries(files)) {
  const [, seriesName, file] = rel.split("/");
  const s = view.series.find((x) => x.name === seriesName);
  const sv = s && (await inv("series", { id: s.id }));
  let b = null;
  for (const x of sv?.sections.flatMap((y) => y.comics) ?? []) if ((await inv("book_trouble", { id: x.id })).fileName === file) b = x;
  const open = b && (await inv("open_comic", { id: b.id, screen: 900 }));
  const shown = b && (await q(`(async () => { const ok = []; for (let n = 0; n < ${count}; n++) { const r = await fetch("http://aion.localhost/page/${b.id}/" + n); const bmp = r.ok && await createImageBitmap(await r.blob()); ok.push(bmp ? bmp.width : 0); } return ok; })()`));
  ok(`${file}: opens with ${count} pages, each one shows`, open?.pageCount === count && Array.isArray(shown) && shown.every((w) => w === 60), `${open?.pageCount} pages, widths ${JSON.stringify(shown)}${b ? "" : " (book not found)"}`);
}
await c.check("R2 after adding");
await q(`window.__aionNav.nav.root({ name: "collection", id: ${dc} }); 1`);
await wait(2500);
await c.check("R3 the library after");
console.log(fails ? `${fails} FAILED` : "all passed", "· errors:", c.errors.length, c.errors.slice(0, 3));
c.ws.close();
process.exit(0);
