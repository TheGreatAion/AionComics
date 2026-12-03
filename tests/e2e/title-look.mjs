// Each page's title panel on the dark theme, as it is and with its frame drawn in the cream the
// boxes use (--panel-line). Pictures for looking over; checks nothing, reaches no one.
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
const c = await connect(S + "shots/titles/");
await c.size(1400, 900);
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(300); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 4 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main"))`));
await wait(1500);
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await inv("set_library_root", { path: (S + "io-comics").replaceAll("/", "\\") });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
await q(`localStorage.setItem("aion.theme", "dark"); location.reload()`);
await wait(2500);
await until(() => q(`!!window.__aionNav`), 10000);

const dc = (await inv("nav")).collections.find((x) => x.name === "DC").id;
const saga = (await inv("collection", { id: dc })).series.find((s) => s.name === "Saga");
const sb = (await inv("series", { id: saga.id })).sections.flatMap((x) => x.comics);
await inv("save_progress", { id: sb[0].id, page: 1, pageCount: 3 });
await inv("set_wanted", { series: null, book: sb[1].id, on: true });
const book = (b, read) => ({ id: b.id, seriesId: saga.id, label: b.label, read, currentPage: 0, numPages: 3 });
const ARC = {
  id: "50", name: "The Zoo", deck: "Everyone ends up at the zoo.", image: null, publisher: "Image",
  parts: [
    { part: 1, issueId: "1", series: "Saga", number: "1", name: "Chapter One", date: "2012-03-14", image: null, book: book(sb[0], false) },
    { part: 2, issueId: "2", series: "Lying Cat", number: "1", name: null, date: "2012-04-11", image: null, book: null },
    { part: 3, issueId: "3", series: "Saga", number: "2", name: null, date: "2012-05-09", image: null, book: book(sb[1], false) },
  ],
};
await c.intercept((cmd, args) => {
  if (cmd === "cv_arc") return { ok: true, body: ARC };
  if (cmd.startsWith("cv_") && cmd !== "cv_status") return { ok: false, body: "refused in test" };
  return null;
});

// Every 4px frame in the page's ink color, redrawn in the boxes' cream.
const cream = `(() => {
  const t = document.createElement("i"); t.style.color = "var(--ink)"; document.body.append(t);
  const ink = getComputedStyle(t).color; t.remove();
  let n = 0;
  for (const e of document.querySelectorAll("main *")) {
    const s = getComputedStyle(e);
    if (s.borderTopWidth === "4px" && s.borderTopStyle === "solid" && s.borderTopColor === ink) { e.style.borderColor = "var(--panel-line)"; n++; }
  }
  return n;
})()`;

const pages = [
  ["1 home", { name: "home" }],
  ["2 library", { name: "collection", id: dc }],
  ["3 series", { name: "series", id: saga.id }],
  ["4 want to read", { name: "wanted" }],
  ["5 settings", { name: "settings" }],
  ["6 story arc", { name: "people", kind: "arc", value: "The Zoo" }],
];
for (const [name, route] of pages) {
  await q(`window.__aionNav.nav.go(${JSON.stringify(route)}); 1`);
  await wait(2200);
  await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 895 });
  await q(`document.querySelectorAll("*").forEach((e) => { if (e.scrollTop) e.scrollTop = 0; }); 1`);
  await wait(500);
  await c.shot(`${name} a now`);
  const n = await q(cream);
  await wait(300);
  await c.shot(`${name} b cream`);
  console.log("  pictured", name, "frames:", n);
}
console.log("errors:", c.errors.length, JSON.stringify(c.errors.slice(0, 3)));
c.ws.close();
process.exit(0);
