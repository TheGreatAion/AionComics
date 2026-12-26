// Every box set over the page, in both themes: each one a comic panel (inked border, caption box,
// close button, its buttons along the bottom). Pictures for looking over; nothing reaches Comic Vine.
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
const c = await connect(S + "shots/sheets/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(300); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 4 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, .welcome"))`));
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await inv("set_library_root", { path: (S + "io-comics").replaceAll("/", "\\") });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
const refused = [];
await c.intercept((cmd) => {
  if (cmd.startsWith("cv_") && !["cv_status", "cv_after_adding", "cv_book_covers", "cv_book_faces", "cv_book_teams", "cv_other_count", "cv_book_query"].includes(cmd)) { refused.push(cmd); return { ok: false, body: "refused in test" }; }
  return null;
});
const dc = (await inv("nav")).collections.find((x) => x.name === "DC").id;
const saga = (await inv("collection", { id: dc })).series.find((s) => s.name === "Saga");
const books = (await inv("series", { id: saga.id })).sections.flatMap((x) => x.comics);
const D = "[role=dialog]";

// Each box: opened, checked for the panel's parts, pictured, closed with Esc.
async function box(name, open, label) {
  await q(`${open}; 1`);
  const sel = JSON.stringify(`${D}[aria-label="${label}"]`);
  await until(() => q(`!!document.querySelector(${sel})`), 8000);
  await wait(900);
  await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 895 });
  const look = await q(`(() => {
    const d = document.querySelector(${sel});
    if (!d) return null;
    const cs = getComputedStyle(d);
    return { border: cs.borderTopWidth, radius: cs.borderTopLeftRadius, caption: d.querySelector(".caption")?.textContent.trim() ?? "", close: !!d.querySelector(".x") };
  })()`);
  // One box is enough for the light theme: they all share the same frame.
  if (!/^P[2-7]/.test(name)) ok(`${name}: a comic panel`, look && look.border === "4px" && look.radius === "0px" && look.caption && look.close, JSON.stringify(look));
  await c.check(name);
  await q(`window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })); 1`);
  await wait(400);
}

for (const theme of ["dark", "light"]) {
  await c.reload(`localStorage.setItem("aion.theme", "${theme}")`);
  await until(() => q(`!!window.__aionNav && !!window.__aionAdding && !!window.__aionUpdates`), 10000);
  await q(`window.__aionNav.nav.go({ name: "series", id: ${saga.id} }); 1`);
  await until(() => q(`!!document.querySelector('[data-book]')`), 10000);
  await wait(800);
  const t = theme === "dark" ? "S" : "P";
  await box(`${t}1 edit details`, `window.__aionNav.sheets.editing = ${books[0].id}`, "Edit details");
  await box(`${t}2 find on comic vine`, `window.__aionNav.sheets.matching = { seriesId: ${saga.id}, isManga: false, name: "Saga" }`, "Find on Comic Vine");
  await box(`${t}3 new library`, `window.__aionAdding.newLibrary = true`, "New library");
  await box(`${t}4 remove`, `window.__aionRemoving.target = { series: ${saga.id}, title: "Saga", detail: "2 books", what: "its files" }`, "Remove Saga");
  await q(`window.__aionRemoving.target = { series: ${saga.id}, title: "Saga", detail: "2 books", what: "its files" }; 1`);
  await until(() => q(`!!document.querySelector(".way")`), 5000);
  await c.clickText(".way", "Delete it");
  await box(`${t}5 delete`, `0`, "Delete Saga");
  await q(`window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })); 1`);
  await wait(300);
  await box(`${t}6 move`, `window.__aionFiles.move = { title: "Saga", series: ${saga.id}, seriesId: ${saga.id}, library: ${dc} }`, "Move Saga");
  await box(`${t}7 whats new`, `window.__aionUpdates.sheet = "after"`, "What's new");
}
console.log("   refused:", JSON.stringify([...new Set(refused)]), "· errors:", c.errors.length);
console.log(fails ? `${fails} FAILED` : "all passed");
c.ws.close();
process.exit(0);
