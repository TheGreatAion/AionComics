// Continue reading on Home: the book's name as a block, who made it, the page you're on and a mark
// for each, for the book on top of the pile; and that all of it fits in any window.
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
const c = await connect(S + "shots/reading/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(200); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 3 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await inv("set_library_root", { path: (S + "io-comics").replaceAll("/", "\\") });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);

const all = (await inv("nav")).collections;
const books = async (lib, name) => {
  const s = (await inv("collection", { id: all.find((x) => x.name === lib).id })).series.find((x) => x.name === name);
  return (await inv("series", { id: s.id })).sections.flatMap((x) => x.comics);
};
const [vagabond] = await books("Manga", "Vagabond");
const kingdom = (await books("Manga", "Kingdom"))[1];
const [saga] = await books("DC", "Saga");
await inv("edit_comic_meta", { id: saga.id, changes: { writer: "Brian K. Vaughan", penciller: "Fiona Staples" } });
await inv("edit_comic_meta", { id: kingdom.id, changes: { writer: "Yasuhisa Hara" } });
// Read a second apart, Saga last, so it's on top.
for (const [b, page, pageCount] of [[vagabond, 2, 30], [kingdom, 84, 1200], [saga, 5, 151]]) {
  await inv("save_progress", { id: b.id, page, pageCount });
  await wait(1100);
}
// A minute a page for Saga; the others have no reading to go by. Kingdom's artist is on Comic Vine.
const sought = [];
await c.intercept(async (cmd, args) => {
  if (cmd === "book_stats" && args.id === saga.id) return { ok: true, body: { pages: 20, sittings: 2, seconds: 1200, firstAt: 1, lastAt: 2 } };
  if (cmd !== "cv_details_now") return null;
  sought.push(args.id);
  if (args.id === kingdom.id) await inv("edit_comic_meta", { id: kingdom.id, changes: { penciller: "Yasuhisa Hara" } });
  return { ok: true, body: args.id === kingdom.id };
});
await c.reload();
await until(() => q(`!!document.querySelector(".hero .credits dd") && !!document.querySelector(".hero .pile .unit")`), 15000);
await wait(2500);

const hero = () =>
  q(`(() => {
    const t = (s) => document.querySelector(".hero " + s)?.textContent.replace(/\\s+/g, " ").trim() ?? null;
    const marks = [...document.querySelectorAll(".hero .marks path")].map((p) => (p.getAttribute("d").match(/M/g) ?? []).length);
    return { name: t("h1"), vol: t(".vol"), credits: [...document.querySelectorAll(".hero .credits > *")].map((e) => e.textContent.trim()), page: t(".page"), of: t(".of"), left: t(".left"), marks };
  })()`);
const a = await hero();
ok("the book on top, by name", a.name === "Saga", JSON.stringify(a));
ok("who wrote it and who drew it", a.credits.join("|") === "Story|Brian K. Vaughan|Art|Fiona Staples");
ok("the page you're on", a.page === "Page 6" && a.of === "of 151");
ok("about how long is left", a.left === "About 2 hr 25 min left", a.left);
// Marks up to the page you're on, as a share of them all (to the nearest mark).
const near = ([rest, read], page, pages) => rest + read > 60 && rest + read <= pages && Math.abs(read - (page / pages) * (rest + read)) <= 1;
ok("marks up to your page, then the rest", near(a.marks, 6, 151), a.marks.join());
await c.check("L1 a comic");

const next = async () => { await q(`document.querySelector('.hero [title="Next book"]').click(); 1`); await wait(1400); return hero(); };
const b = await next();
ok("a missing artist is looked up, and one person who did both is said once", b.name === "Kingdom" && b.credits.join("|") === "Story and art|Yasuhisa Hara", JSON.stringify(b));
ok("a long book's pages share the marks", b.marks[0] + b.marks[1] <= 160 && near(b.marks, 85, 1200), b.marks.join());
await c.check("L2 a long manga");
const v = await next();
ok("no names: nothing where they'd be", v.name === "Vagabond" && v.credits.length === 0 && !v.left, JSON.stringify(v));
ok("a short book: a mark for each page", v.marks[0] + v.marks[1] === 30 && v.marks[1] === 3, v.marks.join());
await c.check("L3 a short book");
await next();
ok("only books without an artist are looked up, once each", sought.sort().join() === [vagabond.id, kingdom.id].sort().join(), sought.join());

// Ready before it's opened (see ready.ts): its page is read ahead, and there as soon as the book is.
const asked = (id) => q(`performance.getEntriesByType("resource").map((r) => r.name).filter((n) => /\\/(screen|page)\\/${id}\\//.test(n)).length`);
const openPage = () => q(`(() => { const i = document.querySelector(".reader img[data-page]"); return i && i.complete && i.naturalWidth > 0 ? Number(i.dataset.page) : null; })()`);
const closeBook = async () => {
  for (const type of ["keyDown", "keyUp"]) await c.send("Input.dispatchKeyEvent", { type, key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
  return until(() => q(`window.__aionNav.reader.id === null && !document.querySelector(".reader")`), 5000);
};
ok("the book on top is ready before it's opened", await until(() => asked(saga.id), 5000));
const drawn = await q(`(async () => {
  performance.clearMarks();
  document.querySelector(".hero .play").click();
  const t = performance.now();
  while (performance.now() - t < 4000) { await new Promise(requestAnimationFrame); const m = performance.getEntriesByName("aion:shown")[0]; if (m) return Math.round(m.startTime - t); }
  return null;
})()`);
ok("and its page shows at once", drawn !== null && drawn < 400, `${drawn} ms`);
ok("on the page it was left on", (await openPage()) !== null);
ok("it closes again", await closeBook());
await wait(700);
await q(`window.__aionNav.nav.go({ name: "series", id: ${kingdom.seriesId} }); 1`);
const volumes = await books("Manga", "Kingdom");
const other = volumes.at(-1);
await until(() => q(`!!document.querySelector('[data-ready="${other.id}"] img')?.naturalWidth`), 8000);
await wait(900);
const before = await asked(other.id);
const spot = await q(`(() => { const r = document.querySelector('[data-ready="${other.id}"]').getBoundingClientRect(); return [r.left + r.width / 2, r.top + 40]; })()`);
await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: spot[0], y: spot[1] });
ok("pointing at a book gets it ready", !before && (await until(() => asked(other.id), 4000)), `${before} before`);
ok("without opening it or marking it read", await q(`window.__aionNav.reader.id === null`) && !(await books("Manga", "Kingdom")).at(-1).read);
await q(`window.__aionNav.nav.go({ name: "home" }); 1`);
await until(() => q(`!!document.querySelector(".hero .credits dd")`), 8000);
await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 895 });

// Everything in the panel, clear of the date and of the books, whatever the window.
const fits = () =>
  q(`(() => {
    const box = (s) => document.querySelector(".hero" + s)?.getBoundingClientRect();
    const h = box(""), when = box(" .when"), books = box(" .pile");
    const out = [];
    for (const e of document.querySelectorAll(".hero h1 > span, .hero .vol, .hero .credits dd, .hero .page, .hero .left, .hero .marks, .hero .actions > *")) {
      const r = e.getBoundingClientRect();
      if (!r.width || !r.height) continue;
      const n = e.className?.baseVal ?? e.className;
      if (r.top < h.top + 4 || r.bottom > h.bottom - 4 || r.left < h.left || r.right > h.right) out.push(n + " outside");
      if (r.top < when.bottom && r.left < when.right) out.push(n + " under the date");
      if (r.right > books.left && r.left < books.right && r.bottom > books.top && r.top < books.bottom) out.push(n + " over the books");
    }
    const rows = [...document.querySelectorAll(".hero .text > *")].map((e) => e.getBoundingClientRect()).filter((r) => r.height);
    rows.forEach((r, i) => { if (i && r.top < rows[i - 1].bottom - 1) out.push("row " + i + " over the one above"); });
    const title = Math.max(...[...document.querySelectorAll(".hero h1 > span > span")].map((e) => e.getBoundingClientRect().width));
    const row = [...document.querySelectorAll(".hero .marks path")].map((e) => e.getBoundingClientRect().right), svg = box(" .marks");
    if (Math.max(...row) < svg.right - 9) out.push("marks stop short");
    if (title > svg.width + 2) out.push("title wider than its room");
    const of = box(" .of"), left = box(" .left");
    if (left.width && left.left < of.right) out.push("time left over the page count");
    if (left.right > svg.right + 2 || of.right > svg.right + 2) out.push("the page's line runs past the marks");
    return out.join(", ");
  })()`);
// With the longest line there is: a page in the thousands, hours to go.
await c.intercept((cmd, args) => (cmd === "book_stats" ? { ok: true, body: { pages: 20, sittings: 2, seconds: 1200, firstAt: 1, lastAt: 2 } } : null));
await inv("save_progress", { id: saga.id, page: 1010, pageCount: 1510 });
await c.reload();
await until(() => q(`/Page 1011/.test(document.querySelector(".hero .page")?.textContent ?? "") && !!document.querySelector(".hero .left")?.textContent`), 15000);
await wait(1500);
for (const [w, h] of [[2560, 1440], [1920, 1080], [1400, 900], [1100, 700], [960, 620], [1920, 620], [700, 1000], [390, 844]]) {
  await c.size(w, h);
  await wait(900);
  const bad = await fits();
  ok(`fits at ${w} × ${h}`, !bad, bad);
  await c.shot(`S ${w}x${h}`);
}
// More artists than the line holds: as many as fit, how many more, and everyone on pointing at them.
const SIXTEEN = ["Alec Stevens", "Bryan Talbot", "Dick Giordano", "Duncan Eagleson", "Gary Amaro", "Jill Thompson", "John Watkiss", "Kent Williams", "Mark Buckingham", "Michael Zulli", "Mike Deodato, Jr.", "P. Craig Russell", "Shea Anton Pensa", "Steve Leialoha", "Tony Harris", "Vincent Locke"];
await inv("edit_comic_meta", { id: saga.id, changes: { penciller: SIXTEEN.join("\n") } });
await c.size(1400, 900);
await c.reload();
await until(() => q(`!!document.querySelector(".hero .credits .more")`), 15000);
const line = () => q(`(() => { const b = document.querySelector(".hero .credits button"), s = b.querySelector(".some"); return { names: s.textContent.split(", "), more: +b.querySelector(".more").textContent.slice(1), cut: s.scrollWidth > s.clientWidth, over: b.getBoundingClientRect().right - document.querySelector(".hero .marks").getBoundingClientRect().right }; })()`);
const list = () => q(`[...document.querySelectorAll(".hero .credits li")].map((e) => e.textContent)`);
for (const [w, h] of [[2560, 1440], [1400, 900], [1100, 800], [1100, 700], [700, 1000], [390, 844]]) {
  await c.size(w, h);
  await wait(900);
  // A short panel lets the credits go.
  if (await q(`getComputedStyle(document.querySelector(".hero .credits")).display === "none"`)) { console.log(`  --   no credits at ${w} × ${h}`); continue; }
  const l = await line();
  ok(`names whole, and the rest counted, at ${w} × ${h}`, l.names.length >= 1 && l.names.length + l.more === 16 && !l.cut && l.over <= 1, JSON.stringify(l));
  const bad = await fits();
  ok(`  and the panel still fits`, !bad, bad);
  const at = await q(`(() => { const r = document.querySelector(".hero .credits button").getBoundingClientRect(); return [r.left + 20, r.top + r.height / 2]; })()`);
  await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at[0], y: at[1] });
  await until(async () => (await list()).length, 3000);
  await wait(300);
  ok("  pointing at them lists everyone", (await list()).join("|") === SIXTEEN.join("|"));
  const off = await q(`(() => { const r = document.querySelector(".hero .credits section").getBoundingClientRect(); return r.left < 0 || r.right > innerWidth || r.bottom > innerHeight && document.documentElement.scrollHeight <= innerHeight; })()`);
  ok("  all of it on screen", !off);
  const under = await q(`[...document.querySelectorAll(".hero .credits li")].filter((e) => { const r = e.getBoundingClientRect(); return !document.elementFromPoint(r.left + 20, r.top + r.height / 2)?.closest(".credits section"); }).length`);
  ok("  and nothing over it", under === 0, `${under} covered`);
  await c.shot(`N ${w}x${h}`);
  await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 3, y: 3 });
  ok("  and it goes away again", await until(async () => !(await list()).length, 3000));
}
await c.size(1400, 900);
await q(`document.querySelector(".hero .credits button").focus(); 1`);
const press = async (k, code) => { for (const type of ["keyDown", "keyUp"]) await c.send("Input.dispatchKeyEvent", { type, key: k, code: k, windowsVirtualKeyCode: code, ...(k === "Enter" && type === "keyDown" ? { text: "\r" } : {}) }); };
await press("Enter", 13);
ok("the keyboard opens it", await until(async () => (await list()).length === 16, 3000));
await press("Escape", 27);
ok("and Esc closes it", await until(async () => !(await list()).length, 3000));
ok("no errors", c.errors.length === 0, c.errors.join(" / "));
console.log(fails ? `${fails} failed` : "all passed");
process.exit(0);
