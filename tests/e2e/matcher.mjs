// The matcher's last step, for one book and for a whole series, with Comic Vine's answers made up
// at the network level (nothing reaches Comic Vine; any other Comic Vine call is refused).
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
const c = await connect(S + "shots/matcher/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(300); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 3 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main"))`));
await wait(1500);
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await inv("set_library_root", { path: (S + "io-comics").replaceAll("/", "\\") });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
await q(`location.reload()`); await wait(2500);
await until(() => q(`!!window.__aionNav`), 10000);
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
await c.intercept((cmd, args) => {
  if (cmd === "cv_search") return { ok: true, body: { query: "Saga", volumes: [volume] } };
  if (cmd === "cv_volume_issues") return { ok: true, body: issues };
  if (cmd === "cv_plan") return { ok: true, body: { issues, proposals: books.map((b, i) => ({ comicId: b.id, label: b.label, section: "", issueId: issues[i].id, confidence: "sure" })) } };
  if (cmd === "cv_apply_book") return { ok: true, body: 1 };
  if (cmd === "cv_apply") return { ok: true, body: args.pairs.filter((p) => p.issueId).length };
  if (cmd.startsWith("cv_") && cmd !== "cv_status" && cmd !== "cv_after_adding") { refused.push(cmd); return { ok: false, body: "refused in test" }; }
  return null;
});
const D = '[aria-label="Find on Comic Vine"]';
const step = async (label) => {
  await until(() => q(`!!document.querySelector('${D} .volume')`), 10000);
  await wait(800);
  await c.clickText(`${D} button`, "^Next$|Next");
  await until(() => q(`!!document.querySelector('${D} .issue, ${D} .pair')`), 10000);
  await wait(600);
  await c.clickText(`${D} footer .btn`, "^Save");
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
ok("one book: both covers shown", (await q(`[...document.querySelectorAll('${D} .both img')].filter((i) => i.naturalWidth > 0).length`)) === 2);
await c.clickText(`${D} footer .btn`, "^Done$");
await wait(800);
// The whole series.
await q(`window.__aionNav.sheets.matching = { seriesId: ${series.id}, isManga: false, name: "Saga" }; 1`);
const all = await step("M2 series matched");
ok("series: says how many and to what", /2 of 2 issues matched/.test(all) && /Saga · 1988 · DC Comics/.test(all), all);
console.log("   refused:", JSON.stringify(refused), "· errors:", c.errors.length);
console.log(fails ? `${fails} FAILED` : "all passed");
c.ws.close();
process.exit(0);
