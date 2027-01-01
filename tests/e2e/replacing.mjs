// Adding books the library already has: it says so and goes to them, and can put the new files in
// place of the old ones anyway (a good copy of a damaged file, say), with everything kept about them.
import { connect, wait } from "./cdp.mjs";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { WORK as S, mine } from "./env.mjs";
const ROOT = S + "io-comics";
const DL = S + "io-downloads";
const K = `${ROOT}/Manga/Kingdom`;
const win = (p) => p.replaceAll("/", "\\");
const c = await connect(S + "shots/replacing/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(300); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 4 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await inv("set_library_root", { path: win(ROOT) });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
await c.reload();
await until(() => q(`!!window.__aionFiles && !!window.__aionNav`), 10000);

const A = '[aria-label="Adding comics"]';
const R = '[aria-label="Replace books"]';
const text = (sel) => q(`document.querySelector('${sel}')?.innerText ?? ""`);
const away = () => c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 895 });
const esc = async () => {
  for (const type of ["keyDown", "keyUp"]) await c.send("Input.dispatchKeyEvent", { type, key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
  await wait(400);
};
const review = (paths, target = `{ series: null, collection: null, title: "your library" }`) =>
  q(`window.__aionFiles.review = { paths: ${JSON.stringify(paths.map(win))}, target: ${target} }; 1`);
const adds = async () => (await inv("jobs_list")).filter((j) => j.kind === "add");
const finished = (n) => until(async () => { const l = (await adds()).filter((j) => j.finished); return l.length === n ? l.sort((a, b) => b.id - a.id)[0] : null; }, 30000);
const same = (a, b) => readFileSync(a).equals(readFileSync(b));
// A cover as the page shows it: its address, and a sum of the picture there.
const shown = (id) =>
  q(`(async () => {
    const img = [...document.images].find((i) => i.src.includes("/cover/${id}?"));
    if (!img) return null;
    const b = new Uint8Array(await (await fetch(img.src)).arrayBuffer());
    return { src: img.src, sum: b.reduce((n, x) => (n * 31 + x) >>> 0, 7), drawn: img.naturalWidth > 0 };
  })()`);

const manga = (await inv("nav")).collections.find((x) => x.name === "Manga").id;
const kingdom = (await inv("collection", { id: manga })).series.find((s) => s.name === "Kingdom");
const cards = async () => (await inv("series", { id: kingdom.id })).sections.flatMap((s) => s.comics);
const vol = (list, n) => list.find((b) => b.label.trim().endsWith(String(n)));
const v2 = vol(await cards(), 2);
await inv("save_progress", { id: v2.id, page: 1, pageCount: 3 });
await inv("rate_book", { id: v2.id, stars: 4 });
await inv("toggle_bookmark", { id: v2.id, page: 1 });
await q(`window.__aionNav.nav.go({ name: "series", id: ${kingdom.id} }); 1`);
const before = await until(() => shown(v2.id), 10000);

// ---- Every book is one the library has.
const again = readdirSync(`${DL}/again`).map((f) => `${DL}/again/${f}`);
ok("the new v02 is another file of the same size", !same(`${DL}/again/Kingdom v02.cbz`, `${K}/Kingdom v02.cbz`) && readFileSync(`${DL}/again/Kingdom v02.cbz`).length === readFileSync(`${K}/Kingdom v02.cbz`).length);
await q(`window.__aionNav.nav.root({ name: "home" }); 1`);
await review([`${DL}/again`]);
await until(() => q(`document.querySelectorAll('${A} .shelf .bk').length === 3`), 15000);
await wait(900);
await away();
await c.check("R1 you already have these");
const t1 = await text(A);
ok("says they're already there, and where", /You already have these 3 books/i.test(t1) && /They're in Manga › Kingdom, with the same names and sizes/.test(t1), t1.replace(/\s+/g, " "));
ok("named as the library names them", /Vol\. 1[\s\S]*Vol\. 2[\s\S]*Vol\. 3/.test(t1));
ok("no Add button or originals box", !(await q(`[...document.querySelectorAll('${A} button')].some((b) => /^Add|originals/.test(b.innerText.trim()))`)));
await until(() => q(`[...document.querySelectorAll('${A} .pill')].some((b) => /Go to Kingdom/.test(b.innerText))`), 5000);
await c.clickText(`${A} .pill`, "Go to Kingdom");
await wait(900);
ok("goes to the series", await q(`!document.querySelector('${A}') && window.__aionNav.nav.current?.id === ${kingdom.id} || /Kingdom/i.test(document.querySelector("main h1")?.innerText ?? "")`));

// ---- Replace them anyway: pick one.
await review([`${DL}/again`]);
await until(() => q(`document.querySelectorAll('${A} .shelf .bk').length === 3`), 15000);
await c.clickText(`${A} .link`, "Replace them anyway");
await until(() => q(`document.querySelectorAll('${R} .bk').length === 3`), 5000);
ok("nothing is picked to begin with", await q(`document.querySelectorAll('${R} .bk.on').length === 0 && document.querySelector('${R} .pill').disabled`));
await esc();
ok("Escape goes back one box", await q(`!document.querySelector('${R}') && !!document.querySelector('${A}')`));
await c.clickText(`${A} .link`, "Replace them anyway");
await until(() => q(`document.querySelectorAll('${R} .bk').length === 3`), 5000);
await c.clickText(`${R} .link`, "Pick all");
ok("Pick all picks every one", /Replace 3/.test(await text(`${R} .pill`)) && /Pick none/.test(await text(R)));
await c.clickText(`${R} .link`, "Pick none");
await c.clickText(`${R} .bk`, "Vol. 2");
await wait(700);
await away();
await c.check("R2 pick which to replace");
ok("one picked", /Replace 1/.test(await text(`${R} .pill`)), await text(`${R} .pill`));
const others = [1, 3].map((n) => readFileSync(`${K}/Kingdom v0${n}.cbz`));
await c.clickText(`${R} .pill`, "^Replace");
const first = await finished(1);
ok("one replaced, nothing failed", first?.state === "done" && first.outcome.added === 1 && first.outcome.replaced === 1 && !first.outcome.failed.length, JSON.stringify(first?.outcome));
ok("both boxes closed", await until(() => q(`!document.querySelector('${R}') && !document.querySelector('${A}')`), 5000));
ok("the new file is in place", same(`${DL}/again/Kingdom v02.cbz`, `${K}/Kingdom v02.cbz`));
ok("the others weren't touched", others.every((b, i) => b.equals(readFileSync(`${K}/Kingdom v0${[1, 3][i]}.cbz`))));
ok("the original stays where it was", existsSync(`${DL}/again/Kingdom v02.cbz`));
ok("nothing unfinished left", readdirSync(K).length === 3, readdirSync(K).join(", "));
await until(async () => !(await inv("get_settings")).scanning, 20000);
await wait(1500);
const now2 = (await cards()).find((b) => b.id === v2.id);
ok("the same book: place and rating kept", now2?.currentPage === 1 && now2?.rating === 4, JSON.stringify(now2));
const open = await inv("open_comic", { id: v2.id, screen: 900 });
ok("opens, with its bookmark", open.pageCount === 3 && open.bookmarks.includes(1), JSON.stringify(open.bookmarks));
await inv("close_comic", { id: v2.id }).catch(() => {});
const after = await until(async () => { const s = await shown(v2.id); return s && s.sum !== before.sum ? s : null; }, 8000);
ok("its page shows the new file's cover", !!after?.drawn, JSON.stringify({ before, after }));
await c.reload();
await until(() => q(`!!window.__aionFiles && !!window.__aionNav`), 10000);
await q(`window.__aionNav.nav.go({ name: "series", id: ${kingdom.id} }); 1`);
const later = await until(() => shown(v2.id), 10000);
ok("and still does after starting again", later?.sum === after?.sum, JSON.stringify(later));

// ---- Some new, some there: the usual review, with the same choice on its line.
await review([...again, `${DL}/official/Kingdom v04 (2026) (Digital).cbz`]);
await until(() => q(`!!document.querySelector('${A} .again')`), 15000);
ok("the usual review, three left out", /Already there, left out · 3/.test(await text(A)) && /Add 1/.test(await text(`${A} .foot .pill`)), await text(`${A} .foot .pill`));
await c.clickText(`${A} .again`, "Replace them anyway");
await until(() => q(`document.querySelectorAll('${R} .bk').length === 3`), 5000);
await c.clickText(`${R} .bk`, "Vol. 1");
await c.clickText(`${R} .bk`, "Vol. 3");
await c.clickText(`${R} .pill`, "Replace 2");
await wait(700);
await away();
await c.check("R3 some new, two to replace");
ok("back on the review, counted in", /3, 2 to be replaced/.test(await text(A)) && /Add 3/.test(await text(`${A} .foot .pill`)), await text(`${A} .foot .pill`));
await c.clickText(`${A} .foot .pill`, "^Add");
const second = await finished(2);
ok("three in, two of them replaced", second?.outcome.added === 3 && second.outcome.replaced === 2 && !second.outcome.failed.length, JSON.stringify(second?.outcome));
await until(async () => (await cards()).length === 4, 10000);
ok("four books, no doubles", (await cards()).length === 4);

// ---- One book, and the library's own file.
await review([`${DL}/again/Kingdom v01.cbz`]);
await until(() => q(`!!document.querySelector('${A} .shelf .bk')`), 15000);
ok("one book is said as one", /You already have this book/i.test(await text(A)) && /It's in Manga › Kingdom, with the same name and size/.test(await text(A)));
await c.clickText(`${A} .link`, "Replace it anyway");
await until(() => q(`!!document.querySelector('${R}')`), 5000);
await wait(600);
await c.check("R4 replace one");
ok("no picking for one", /Replace this book\?/i.test(await text(R)) && (await q(`!document.querySelector('${R} .pill').disabled`)) && !/Pick all/.test(await text(R)));
await esc();
await esc();
await review([`${K}/Kingdom v01.cbz`]);
await until(() => q(`!!document.querySelector('${A} .shelf .bk')`), 15000);
const t4 = await text(A);
ok("a file from the library itself can't replace itself", /already in your comics folder/.test(t4) && !/anyway/.test(t4), t4.replace(/\s+/g, " "));
await esc();
console.log(fails ? `${fails} failed` : "all passed");
process.exit(0);
