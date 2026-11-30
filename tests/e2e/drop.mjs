// Two drops in a row onto the DC library page, sent as the same events a real drop raises:
// the second joins the review the first opened.
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
const B = (S + "io-downloads/batch/").replaceAll("/", "\\");
const c = await connect(S + "shots/drop/");
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(300); } return null; }
await until(() => c.ev(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
await wait(1500);
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
// The scratch library, on its DC page.
await inv("set_library_root", { path: (S + "io-comics").replaceAll("/", "\\") });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
await c.ev(`location.reload(); 1`);
await wait(2500);
await until(() => c.ev(`!!window.__aionNav`), 10000);
const dc = (await inv("nav")).collections.find((x) => x.name === "DC").id;
await c.ev(`window.__aionNav.nav.root({ name: "collection", id: ${dc} }); 1`);
await wait(1500);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const drop = (paths) => inv("plugin:event|emit", { event: "tauri://drag-drop", payload: { paths, position: { x: 900, y: 500 } } });
const R = '[aria-label="Adding comics"]';
await c.ev(`window.__aionFiles.review = null; 1`);
await wait(600);
const text = () => c.ev(`(document.querySelector('${R}')?.innerText ?? "").split(String.fromCharCode(10)).join(" ").split("  ").join(" ")`);
console.log(await drop([B + "Saga 003.cbz"]));
for (let i = 0; i < 30 && !(await text()).includes("Saga"); i++) await wait(300);
await wait(800);
const first = await text();
ok("the first drop opens the review", /1 BOOK/i.test(first) && /DC · \d+ books? there now/.test(first), first.slice(0, 120));
console.log(await drop([B + "Saga 004.cbz", B + "CON v01.cbz"]));
for (let i = 0; i < 30 && !/3 BOOKS/i.test(await text()); i++) await wait(300);
await wait(800);
const both = await text();
ok("the second drop joins it: 3 books", /3 BOOKS/i.test(both), both.slice(0, 160));
ok("Saga 003 is still in it", (await c.ev(`JSON.stringify(window.__aionFiles.review.paths)`)).includes("Saga 003"));
ok("still going into DC", both.includes("into DC") && /Saga DC · \d+ books? there now 2 books/.test(both), both.slice(0, 600));
await c.shot("D3 two drops in one review");
console.log(fails ? `${fails} FAILED` : "all passed");
c.ws.close();
process.exit(0);
