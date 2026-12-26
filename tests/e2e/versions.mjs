// New versions of books you have (official releases of fan translations, say): the adding screen
// pairs them by number, and replacing carries your place, read marks, ratings and the rest over to
// the new files, with the old files in the Recycle Bin.
import { connect, wait } from "./cdp.mjs";
import { existsSync } from "node:fs";
import { WORK as S, mine } from "./env.mjs";
const ROOT = S + "io-comics";
const DL = S + "io-downloads";
const win = (p) => p.replaceAll("/", "\\");
const c = await connect(S + "shots/versions/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(400); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 4 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await inv("set_library_root", { path: win(ROOT) });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
await c.reload();
await until(() => q(`!!window.__aionFiles`), 10000);

const manga = (await inv("nav")).collections.find((x) => x.name === "Manga").id;
const kingdom = (await inv("collection", { id: manga })).series.find((s) => s.name === "Kingdom");
const cards = async () => (await inv("series", { id: kingdom.id })).sections.flatMap((s) => s.comics);
const before = await cards();
const vol = (list, n) => list.find((b) => b.label.trim().endsWith(String(n)));
const [v2, v3] = [vol(before, 2), vol(before, 3)];
// What's kept about them: a place, a rating and a bookmark on v02; v03 not started, on Want to read.
await inv("save_progress", { id: v2.id, page: 1, pageCount: 3 });
await inv("rate_book", { id: v2.id, stars: 4 });
await inv("toggle_bookmark", { id: v2.id, page: 1 });
await inv("set_wanted", { series: null, book: v3.id, on: true });

const R = '[aria-label="Adding comics"]';
await q(`window.__aionFiles.review = { paths: [${JSON.stringify(win(`${DL}/official`))}], target: { series: ${kingdom.id}, collection: null, title: "Kingdom" } }; 1`);
const call = `${R} [aria-label="New versions in Kingdom"]`;
await until(() => q(`!!document.querySelector('${call}')`), 15000);
await wait(900);
await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 895 });
await c.check("V1 new versions found");
const t1 = await q(`document.querySelector('${call}').innerText`);
ok("two new versions, paired with the old files", /2 new versions of books in Kingdom/.test(t1) && /Kingdom v02\.cbz[\s\S]*Kingdom v02 \(2026\)/.test(t1) && /Kingdom v03\.cbz[\s\S]*Kingdom v03 \(2026\)/.test(t1), t1);
ok("v04 isn't one: nothing has its number", !/v04/.test(t1));
ok("keeps both until you say", await q(`document.querySelector('${call} .seg button.on')?.innerText === "Keep both"`));
await c.clickText(`${call} .seg button`, "Replace the old ones");
await wait(500);
await c.check("V2 replace chosen");
const swaps = await q(`document.querySelectorAll('${R} .cov i.swap').length`);
ok("the shelf marks the two that replace", swaps === 2, String(swaps));
const label = await q(`[...document.querySelectorAll('${R} .pill')].pop().innerText`);
ok("Add counts all three", /Add 3/.test(label), label);
await c.clickText(`${R} .pill`, "^Add");
const job = await until(async () => (await inv("jobs_list")).find((j) => j.kind === "add" && j.finished));
ok("3 added, 2 old versions replaced", job?.state === "done" && job.outcome.added === 3 && job.outcome.replaced === 2, JSON.stringify(job?.outcome));
await until(async () => !(await inv("get_settings")).scanning, 20000);
// The new one is in once the scan after the job has run.
await until(async () => (await cards()).length === 4, 10000);

const K = `${ROOT}/Manga/Kingdom`;
ok("old files gone, new ones in", !existsSync(`${K}/Kingdom v02.cbz`) && !existsSync(`${K}/Kingdom v03.cbz`) && existsSync(`${K}/Kingdom v02 (2026) (Digital).cbz`) && existsSync(`${K}/Kingdom v03 (2026) (Digital).cbz`));
const after = await cards();
ok("4 books, no doubles", after.length === 4, after.map((b) => b.label).join(", "));
const n2 = after.find((b) => b.id === v2.id);
const n3 = after.find((b) => b.id === v3.id);
ok("v02 is the same book: place, rating kept", n2?.currentPage === 1 && n2?.rating === 4, JSON.stringify(n2));
ok("the year is the new file's", n2?.year === "2026", n2?.year);
const wanted = await inv("want_list").catch((e) => String(e));
ok("v03 still on Want to read", JSON.stringify(wanted).includes(`"id":${v3.id}`) && !!n3, JSON.stringify(wanted).slice(0, 200));
const open = await inv("open_comic", { id: v2.id, screen: 900 });
ok("opens the new file (5 pages, not 3)", open.pageCount === 5, String(open.pageCount));
ok("bookmark kept", open.bookmarks.includes(1), JSON.stringify(open.bookmarks));
await inv("close_comic", { id: v2.id }).catch(() => {});
await c.clickText("header button", "Files:");
await wait(800);
await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 895 });
await c.check("V3 activity panel");
const panel = await q(`document.querySelector('.activity')?.innerText ?? ""`);
ok("the panel says what was replaced", /in place of 2 older versions, now in the Recycle Bin/.test(panel), panel.slice(0, 200));
console.log(fails ? `${fails} failed` : "all passed");
process.exit(0);
