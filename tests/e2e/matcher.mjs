// The matcher's last step, for one book and for a whole series, with Comic Vine's answers made up
// at the network level (nothing reaches Comic Vine; any other Comic Vine call is refused).
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
import { copyFileSync } from "node:fs";
const c = await connect(S + "shots/matcher/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(300); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 3 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, .welcome"))`));
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await inv("set_library_root", { path: (S + "io-comics").replaceAll("/", "\\") });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
await c.reload();
const dc = (await inv("nav")).collections.find((x) => x.name === "DC").id;
const series = (await inv("collection", { id: dc })).series.find((s) => s.name === "Saga");
const books = (await inv("series", { id: series.id })).sections.flatMap((x) => x.comics);
const cover = (id) => `http://aion.localhost/cover/${id}?v=2`;
const issues = [
  { id: "i1", number: "1", name: "Hunger", coverDate: "1988-01-01", storeDate: "1987-10-20", image: cover(books[0].id), description: "<p>John Constantine comes home to London.</p>" },
  { id: "i2", number: "2", name: "Going for It", coverDate: "1988-02-01", storeDate: "1987-11-17", image: cover(books[1].id), description: null },
  { id: "i3", number: "3", name: "Going for It, Part Two", coverDate: "1988-03-01", storeDate: "1987-12-15", image: null, description: null },
];
const volume = { id: "9001", name: "Saga", startYear: "1988", publisher: "DC Comics", count: 300, image: cover(books[0].id), deck: "The adventures of John Constantine.", description: null, language: null, firstIssue: "1 · Hunger", lastIssue: "300 · Tainted Love", score: 1 };
const refused = [];
// The issues whose details were fetched while the matches were checked.
const ahead = [];
let answer = (cmd, args) => {
  if (cmd === "cv_search") return { ok: true, body: { query: "Saga", volumes: [volume] } };
  if (cmd === "cv_volume_issues") return { ok: true, body: issues };
  if (cmd === "cv_plan") return { ok: true, body: { issues, proposals: books.map((b, i) => ({ comicId: b.id, label: b.label, section: "", issueId: issues[i].id, confidence: "sure" })) } };
  if (cmd === "cv_apply_book") return { ok: true, body: 1 };
  if (cmd === "cv_apply") return { ok: true, body: args.pairs.filter((p) => p.issueId).length };
  if (cmd === "cv_ahead") { ahead.push(args.issueIds); return { ok: true, body: null }; }
  if (cmd.startsWith("cv_") && cmd !== "cv_status" && cmd !== "cv_after_adding") { refused.push(cmd); return { ok: false, body: "refused in test" }; }
  return null;
};
await c.intercept((cmd, args) => answer(cmd, args));
const D = '[aria-label="Find on Comic Vine"]';
const step = async (label) => {
  await until(() => q(`!!document.querySelector('${D} .volume')`), 10000);
  await wait(800);
  await c.clickText(`${D} button`, "^Next$|Next");
  await until(() => q(`!!document.querySelector('${D} .issue, ${D} .pair')`), 10000);
  await wait(600);
  await c.clickText(`${D} .foot .pill`, "^Save");
  await until(() => q(`!!document.querySelector('${D} .result')`), 10000);
  await wait(1200);
  await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 895 });
  await c.check(label);
  return q(`document.querySelector('${D}').innerText.replace(/\\s+/g, " ")`);
};
// One book.
await q(`window.__aionNav.sheets.matching = { seriesId: ${series.id}, isManga: false, name: "Saga", comicId: ${books[0].id}, label: ${JSON.stringify(books[0].label)}, count: 2 }; 1`);
const one = await step("M1 one book matched");
ok("one book: says what it was matched to", /Matched/.test(one) && /#1 · Hunger/.test(one) && /Saga · 1988 · DC Comics/.test(one) && /fill in by themselves/.test(one), one);
ok("one book: its details were asked for while it was checked, then no more", JSON.stringify(ahead) === JSON.stringify([[issues[0].id], []]), JSON.stringify(ahead));
ok("one book: both covers shown", (await q(`[...document.querySelectorAll('${D} .both img')].filter((i) => i.naturalWidth > 0).length`)) === 2);
await c.clickText(`${D} .foot .pill`, "^Done$");
await wait(800);
// The whole series.
await q(`window.__aionNav.sheets.matching = { seriesId: ${series.id}, isManga: false, name: "Saga" }; 1`);
const all = await step("M2 series matched");
ok("series: says how many and to what", /2 of 2 issues matched/.test(all) && /Saga · 1988 · DC Comics/.test(all), all);
await c.clickText(`${D} .foot .pill`, "^Done$");
await wait(800);

// Two books picked on a series page (Ctrl+click), and only those two matched.
const manga = (await inv("nav")).collections.find((x) => x.name === "Manga").id;
const kingdom = (await inv("collection", { id: manga })).series.find((s) => s.name === "Kingdom");
const kb = (await inv("series", { id: kingdom.id })).sections.flatMap((x) => x.comics);
await q(`window.__aionNav.nav.go({ name: "series", id: ${kingdom.id} }); 1`);
await until(() => q(`!!document.querySelector('[data-book="${kb[2].id}"]')`), 10000);
await wait(800);
const fire = (id, type, ctrl) => q(`document.querySelector('[data-book="${id}"]').dispatchEvent(new MouseEvent(${JSON.stringify(type)}, { bubbles: true, cancelable: true, ctrlKey: ${ctrl}, clientX: 600, clientY: 400 })); 1`);
await fire(kb[0].id, "click", true);
await fire(kb[2].id, "click", true);
await fire(kb[2].id, "contextmenu", false);
await wait(500);
await c.check("M3a picked books menu");
// Its top row: Details (Find on Comic Vine…) among them; nothing for one book alone, like Read.
ok("the menu for two picked books has Find on Comic Vine", await q(`[...document.querySelectorAll('[role="menu"] .quick button')].some((b) => b.title === "Find on Comic Vine…" && /Details/.test(b.textContent)) && !/Edit details|Show in Explorer/.test(document.querySelector('[role="menu"]').innerText)`));
const vols = [1, 2, 3].map((n) => ({ id: `k${n}`, number: String(n), name: `Volume ${n}`, coverDate: "2006-01-01", storeDate: null, image: null, description: null }));
const kvol = { ...volume, id: "9002", name: "Kingdom", startYear: "2006", publisher: "Shueisha", count: 3, image: null, deck: null, firstIssue: null, lastIssue: null };
let applied = null;
answer = (cmd, args) => {
  if (cmd === "cv_search") return { ok: true, body: { query: "Kingdom", volumes: [kvol] } };
  if (cmd === "cv_volume_issues") return { ok: true, body: vols };
  // Comic Vine's plan is for the whole series; the matcher keeps the picked two.
  if (cmd === "cv_plan") return { ok: true, body: { issues: vols, proposals: kb.map((b, i) => ({ comicId: b.id, label: b.label, section: "", issueId: vols[i].id, confidence: "sure" })) } };
  if (cmd === "cv_apply_books") { applied = args; return { ok: true, body: args.pairs.length }; }
  if (cmd === "cv_ahead") return { ok: true, body: null };
  if (cmd.startsWith("cv_") && cmd !== "cv_status" && cmd !== "cv_after_adding" && cmd !== "cv_book_covers" && cmd !== "cv_book_faces" && cmd !== "cv_book_teams") { refused.push(cmd); return { ok: false, body: "refused in test" }; }
  return null;
};
await c.clickText('[role="menu"] [role="menuitem"]', "Find on Comic Vine");
await until(() => q(`!!document.querySelector('${D}')`), 10000);
ok("titled for the two books", /Find 2 volumes on Comic Vine/.test(await q(`document.querySelector('${D} h2')?.innerText ?? ""`)));
await until(() => q(`!!document.querySelector('${D} .volume')`), 10000);
await wait(800);
await c.clickText(`${D} button`, "^Next$|Next");
await until(() => q(`!!document.querySelector('${D} .pair')`), 10000);
await wait(600);
await c.check("M3b two picked books to check");
const rowsShown = await q(`document.querySelectorAll('${D} .pair').length`);
ok("only the two picked books are listed", rowsShown === 2, String(rowsShown));
await c.clickText(`${D} .foot .pill`, "^Save");
await until(() => q(`!!document.querySelector('${D} .result')`), 10000);
await wait(1000);
await c.check("M3c two picked books matched");
ok("only those two are saved, through the call that leaves the series alone", JSON.stringify(applied?.pairs?.map((p) => p.comicId)) === JSON.stringify([kb[0].id, kb[2].id]) && applied?.volumeId === "9002", JSON.stringify(applied));
ok("says 2 of 2 matched", /2 of 2 volumes matched/.test(await q(`document.querySelector('${D}').innerText.replace(/\\s+/g, " ")`)));
await c.clickText(`${D} .foot .pill`, "^Done$");
await wait(800);

// The other books: an annual and a trade in Saga, which matching Saga can't reach. Found, one
// changed by searching, saved each to its own Comic Vine series.
const sagaDir = S + "io-comics/DC/Saga";
copyFileSync(`${sagaDir}/Saga 001.cbz`, `${sagaDir}/Saga Annual 002 (2018).cbz`);
copyFileSync(`${sagaDir}/Saga 002.cbz`, `${sagaDir}/Saga vol. 01 - Book One (2012).cbz`);
await inv("rescan");
await until(async () => (await inv("get_settings")).lastScan?.comics === 10, 30000);
const sagaBooks = (await inv("series", { id: series.id })).sections.flatMap((x) => x.comics);
const annual = sagaBooks.find((b) => b.format === "annual");
const annualVol = { ...volume, id: "7001", name: "Saga Annual", startYear: "2016", count: 2, firstIssue: "1 · First", lastIssue: "2 · Second" };
const tradeVol = { ...volume, id: "7002", name: "Saga: Book One", startYear: "2012", count: 1, firstIssue: "1 · Book One", lastIssue: "1 · Book One" };
const annualIssues = [{ id: "a1", number: "1", name: "First", coverDate: "2016-06-01", storeDate: null, image: null, description: null }, { id: "a2", number: "2", name: "Second", coverDate: "2018-06-01", storeDate: null, image: null, description: null }];
const tradeIssues = [{ id: "t1", number: "1", name: "Book One", coverDate: "2012-10-01", storeDate: null, image: null, description: null }];
let appliedOthers = null;
answer = (cmd, args) => {
  if (cmd === "cv_search") return { ok: true, body: { query: args.query ?? "Saga", volumes: /book one/i.test(args.query ?? "") ? [tradeVol] : [volume] } };
  if (cmd === "cv_volume_issues") return { ok: true, body: args.volumeId === "7002" ? tradeIssues : args.volumeId === "7001" ? annualIssues : issues };
  if (cmd === "cv_plan") return { ok: true, body: { issues, proposals: books.map((b, i) => ({ comicId: b.id, label: b.label, section: "", issueId: issues[i].id, confidence: "sure" })) } };
  if (cmd === "cv_apply") return { ok: true, body: args.pairs.filter((p) => p.issueId).length };
  if (cmd === "cv_find_others") {
    const others = sagaBooks.filter((b) => !books.some((x) => x.id === b.id));
    return { ok: true, body: others.map((b) => b.id === annual?.id
      ? { comicId: b.id, label: b.label, kind: "annual", fileName: "Saga Annual 002 (2018).cbz", query: "Saga Annual", volume: annualVol, issue: annualIssues[1], confidence: "sure" }
      : { comicId: b.id, label: b.label, kind: "volume", fileName: "Saga vol. 01 - Book One (2012).cbz", query: "Saga Book One", volume: null, issue: null, confidence: "none" }) };
  }
  if (cmd === "cv_apply_others") { appliedOthers = args.pairs; return { ok: true, body: args.pairs.length }; }
  if (cmd.startsWith("cv_") && !["cv_status", "cv_after_adding", "cv_book_covers", "cv_book_faces", "cv_book_teams", "cv_other_count", "cv_book_query"].includes(cmd)) { refused.push(cmd); return { ok: false, body: "refused in test" }; }
  return null;
};
const otherCount = await inv("cv_other_count", { seriesId: series.id });
ok("the series has 2 other books", otherCount === 2, String(otherCount));
await q(`window.__aionNav.sheets.matching = { seriesId: ${series.id}, isManga: false, name: "Saga" }; 1`);
await until(() => q(`!!document.querySelector('${D} .volume')`), 10000);
await wait(600);
await c.clickText(`${D} button`, "^Next$|Next");
await until(() => q(`!!document.querySelector('${D} .pair')`), 10000);
await wait(400);
await c.clickText(`${D} .foot .pill`, "^Save");
await until(() => q(`!!document.querySelector('${D} .others-btn')`), 10000);
await wait(800);
await c.check("M4a series matched, other books offered");
ok("offers the 2 other books", /Find the other 2 books/.test(await q(`document.querySelector('${D} .others-btn')?.innerText ?? ""`)));
await c.clickText(`${D} .others-btn`, "Find the other");
await until(() => q(`document.querySelectorAll('${D} .other').length === 2`), 10000);
await wait(800);
await c.check("M4b other books found");
ok("the annual is found, the trade isn't yet", /Saga Annual/.test(await q(`[...document.querySelectorAll('${D} .other')].map((x) => x.innerText).join(" | ")`)) && (await q(`document.querySelectorAll('${D} .other.none').length`)) === 1);
// The trade: Change, search by its title, pick the series found.
await q(`[...document.querySelectorAll('${D} .other.none .link')][0].click(); 1`);
await until(() => q(`!!document.querySelector('${D} .change input')`), 5000);
await q(`(() => { const i = document.querySelector('${D} .change input'); i.value = "Saga Book One"; i.dispatchEvent(new Event("input", { bubbles: true })); return 1; })()`);
await q(`document.querySelector('${D} .change form').requestSubmit(); 1`);
await until(() => q(`!!document.querySelector('${D} .change .hit')`), 10000);
await wait(400);
await c.check("M4c changing the trade");
await c.clickText(`${D} .change .hit`, "Saga: Book One");
await until(() => q(`!document.querySelector('${D} .other.none')`), 10000);
await wait(500);
ok("Save counts both", /Save 2/.test(await q(`document.querySelector('${D} .foot .pill')?.innerText ?? ""`)));
await c.clickText(`${D} .foot .pill`, "^Save");
await until(() => q(`/other books matched/.test(document.querySelector('${D}')?.innerText ?? "")`), 10000);
await wait(800);
await c.check("M4d other books matched");
const sent = JSON.stringify((appliedOthers ?? []).map((p) => [p.volumeId, p.issueId]).sort());
ok("each saved to its own Comic Vine series", sent === JSON.stringify([["7001", "a2"], ["7002", "t1"]]), sent);
await c.clickText(`${D} .foot .pill`, "^Done$");
await wait(600);
// One book at a time: an annual's search starts with its own series' name, a trade's with its title.
const trade = sagaBooks.find((b) => b.format !== "annual" && !books.some((x) => x.id === b.id));
for (const [b, want] of [[annual, /^Saga Annual$/], [trade, /^Saga Book One$/]]) {
  await q(`window.__aionNav.sheets.matching = { seriesId: ${series.id}, isManga: false, name: "Saga", comicId: ${b.id}, label: ${JSON.stringify(b.label)}, count: 1 }; 1`);
  const got = await until(async () => { const v = await q(`document.querySelector('${D} .search input')?.value ?? ""`); return v && v !== "Saga" ? v : null; }, 8000);
  ok(`the search for ${b.label} starts with its own name`, want.test(got ?? ""), String(got));
  await q(`document.querySelector('${D} .x')?.click(); 1`);
  await wait(500);
}
console.log("   refused:", JSON.stringify(refused), "· errors:", c.errors.length);
console.log(fails ? `${fails} FAILED` : "all passed");
c.ws.close();
process.exit(0);
