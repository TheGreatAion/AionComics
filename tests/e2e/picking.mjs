// Picking books on a series page with the mouse alone (no Ctrl or Shift), and the bar of buttons for
// them: the trash button goes straight to the Recycle Bin check.
import { connect, wait } from "./cdp.mjs";
import { existsSync } from "node:fs";
import { WORK as S, mine } from "./env.mjs";
const ROOT = S + "io-comics";
const win = (p) => p.replaceAll("/", "\\");
const c = await connect(S + "shots/picking/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(300); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 3 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
await wait(1500);
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await inv("set_library_root", { path: win(ROOT) });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
await q(`location.reload()`); await wait(2000);
await until(() => q(`!!window.__aionNav`), 10000);

// A real mouse: moved over a spot, then pressed and let go there.
const center = (sel) => q(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return null; e.scrollIntoView({ block: "center" }); const r = e.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
const move = (p) => c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: p.x, y: p.y });
async function click(sel) {
  const p = await center(sel);
  if (!p) return false;
  await move(p);
  await wait(150);
  await c.send("Input.dispatchMouseEvent", { type: "mousePressed", x: p.x, y: p.y, button: "left", clickCount: 1 });
  await c.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: p.x, y: p.y, button: "left", clickCount: 1 });
  await wait(250);
  return true;
}
const away = () => move({ x: 5, y: 895 });
const bar = () => q(`document.querySelector('[aria-label="Picked books"]')?.innerText.replace(/\\s+/g, " ") ?? ""`);
const picked = () => q(`[...document.querySelectorAll('.card[aria-pressed="true"]')].map((e) => +e.dataset.book)`);

const manga = (await inv("nav")).collections.find((x) => x.name === "Manga").id;
const kingdom = (await inv("collection", { id: manga })).series.find((s) => s.name === "Kingdom");
const kb = (await inv("series", { id: kingdom.id })).sections.flatMap((x) => x.comics);
await q(`window.__aionNav.nav.go({ name: "series", id: ${kingdom.id} }); 1`);
await until(() => q(`!!document.querySelector('[data-book="${kb[2].id}"]')`), 10000);
await wait(1000);

// 1. "Pick books", then plain clicks on covers.
ok("Pick books button", await click('[aria-label="Pick books"]'));
await wait(300);
ok("the bar says what to do", /Click books to pick them/.test(await bar()), await bar());
const shown = await q(`getComputedStyle(document.querySelector('[data-book="${kb[0].id}"] .pickme')).opacity`);
ok("every cover shows its circle while picking", shown === "1", shown);
await click(`[data-book="${kb[0].id}"]`);
await click(`[data-book="${kb[2].id}"]`);
await away();
await c.check("P1 two picked by clicking");
ok("a plain click picks", JSON.stringify(await picked()) === JSON.stringify([kb[0].id, kb[2].id]), JSON.stringify(await picked()));
ok("2 picked, with the buttons", /2 picked/.test(await bar()) && (await q(`!!document.querySelector('[aria-label="Picked books"] [aria-label="Delete"]')`)));
await click(`[data-book="${kb[2].id}"]`);
ok("clicking again unpicks", JSON.stringify(await picked()) === JSON.stringify([kb[0].id]));
await click('[aria-label="Stop picking"]');
ok("Done ends it", !(await q(`!!document.querySelector('[aria-label="Picked books"]')`)) && (await picked()).length === 0);

// 2. Without the button: the circle that shows on a hovered cover.
const hidden = await q(`getComputedStyle(document.querySelector('[data-book="${kb[1].id}"] .pickme')).opacity`);
ok("circles hidden when not picking", hidden === "0", hidden);
await move(await center(`[data-book="${kb[1].id}"]`));
await wait(400);
await c.check("P2 circle on hover");
ok("the circle shows on hover", (await q(`getComputedStyle(document.querySelector('[data-book="${kb[1].id}"] .pickme')).opacity`)) === "1");
await click(`[data-book="${kb[1].id}"] .pickme`);
ok("clicking the circle picks it", JSON.stringify(await picked()) === JSON.stringify([kb[1].id]));
await click(`[data-book="${kb[2].id}"]`);
ok("then a plain click picks another", (await picked()).length === 2);

// 3. The trash button: straight to the delete check, then the Recycle Bin.
await click('[aria-label="Picked books"] [aria-label="Delete"]');
const D = '[aria-label="Delete 2 books"]';
await until(() => q(`!!document.querySelector('${D} .pill')`), 10000);
await wait(500);
await away();
await c.check("P3 trash goes to the delete check");
ok("no Hide-or-Delete step first", !(await q(`!!document.querySelector('[aria-label="Remove 2 books"]')`)));
const delText = await q(`document.querySelector('${D}').innerText`);
ok("says it fits in the Recycle Bin", /Fits in the Recycle Bin/.test(delText));
ok("the book not picked isn't called an other file that stays", !/other file/.test(delText), delText);
await click(`${D} .pill`);
const job = await until(async () => (await inv("jobs_list")).find((j) => j.kind === "delete" && j.finished), 20000);
ok("2 to the Recycle Bin", job?.state === "done" && job.outcome.binned === 2, JSON.stringify(job?.outcome));
ok("those files gone, the other kept", !existsSync(`${ROOT}/Manga/Kingdom/Kingdom v02.cbz`) && !existsSync(`${ROOT}/Manga/Kingdom/Kingdom v03.cbz`) && existsSync(`${ROOT}/Manga/Kingdom/Kingdom v01.cbz`));
// Put back, so nothing of the test stays in the Recycle Bin.
const back = await inv("queue_undo", { job: job.id, entry: null, title: "2 books" });
await until(async () => (await inv("jobs_list")).find((j) => j.id === back && j.finished), 20000);
ok("put back", existsSync(`${ROOT}/Manga/Kingdom/Kingdom v02.cbz`) && existsSync(`${ROOT}/Manga/Kingdom/Kingdom v03.cbz`));
console.log(fails ? `${fails} failed` : "all passed", "· errors:", c.errors.length, c.errors.slice(0, 3));
process.exit(0);
