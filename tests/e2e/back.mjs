// Back: on every page but Home, one page at a time, and always ending at Home.
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
const ROOT = S + "io-comics";
const c = await connect(S + "shots/back/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, cond ? "" : JSON.stringify(extra)); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 15000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(100); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 2 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await inv("set_library_root", { path: ROOT.replaceAll("/", "\\") });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
await c.reload();

const BACK = `document.querySelector('header button[aria-label="Back"]')`;
const at = () => q(`(() => { const r = window.__aionNav.nav.current; return r.name + (r.id ?? ""); })()`);
const arrow = () => q(`!!${BACK}`);
const back = async () => { await q(`${BACK}.click(); 1`); await wait(250); };
const press = async (sel, re) => { const r = await until(async () => (await c.clickText(sel, re)) === "ok"); await wait(300); return r; };
const home = async () => { await q(`window.__aionNav.nav.root({ name: "home" }); 1`); await wait(300); };

const libraries = (await inv("nav")).collections;
const [dc, manga] = ["DC", "Manga"].map((n) => libraries.find((x) => x.name === n).id);
const saga = (await inv("collection", { id: dc })).series.find((s) => s.name === "Saga").id;

await until(() => q(`!!document.querySelector('.cols .col[title="DC"]')`));
ok("Home has no Back", !(await arrow()));

// 1. Every page opened from the bar and the side panel has it, and it goes Home.
await q(`document.querySelector('.cols .col[title="DC"]').click(); 1`);
await wait(300);
ok("a library opened from Home has Back", (await at()) === `collection${dc}` && (await arrow()), await at());
await back();
ok("and it goes Home", (await at()) === "home" && !(await arrow()), await at());
for (const [name, label] of [["settings", "Settings"], ["stats", "Your reading"]]) {
  await press("header button", `${label}`);
  ok(`${name} has Back`, (await at()) === name && (await arrow()), await at());
  await back();
  ok(`${name}: Back goes Home`, (await at()) === "home", await at());
}

// 2. A longer way round comes back page by page.
await q(`document.querySelector('.cols .col[title="DC"]').click(); 1`);
await until(() => q(`!!document.querySelector('[data-tile="s${saga}"]')`));
await q(`document.querySelector('[data-tile="s${saga}"] :is(.art, .fcover)').click(); 1`);
await until(() => q(`!!document.querySelector("[data-book]")`));
await press("header button", "Settings");
await press("header button", "Settings");
await q(`window.__aionNav.nav.root({ name: "collection", id: ${manga} }); 1`);
await wait(300);
const seen = [await at()];
while ((await arrow()) && seen.length < 12) { await back(); seen.push(await at()); }
ok("each page once, then Home", JSON.stringify(seen) === JSON.stringify([`collection${manga}`, "settings", `series${saga}`, `collection${dc}`, "home"]), seen);
ok("Home is on screen", !!(await until(() => q(`!!document.querySelector('.cols .col[title="DC"]')`))));

// 3. Alt+Left and the mouse's Back button do the same.
await press("header button", "Settings");
await c.key("ArrowLeft", "ArrowLeft", 37, 1);
await wait(250);
ok("Alt+Left goes Home", (await at()) === "home", await at());
await press("header button", "Settings");
await q(`window.dispatchEvent(new MouseEvent("mouseup", { button: 3 })); 1`);
await wait(250);
ok("the mouse's Back button goes Home", (await at()) === "home", await at());

// 4. Home starts over; and however far you go, Back still ends there.
await press("header button", "Settings");
await home();
ok("going Home yourself leaves nothing to go back to", !(await arrow()));
await q(`for (let i = 0; i < 100; i++) window.__aionNav.nav.root(i % 2 ? { name: "stats" } : { name: "settings" }); 1`);
await wait(500);
const left = await q(`(() => { const n = window.__aionNav.nav; let k = 0; while (n.canGoBack && k < 500) n.back(), k++; return [k, n.current.name]; })()`);
ok("after a hundred pages it ends at Home", left[0] < 100 && left[1] === "home", left);

// 5. A series that has been hidden since is passed over.
await wait(300);
await q(`window.__aionNav.nav.go({ name: "stats" }); window.__aionNav.nav.go({ name: "series", id: ${saga} }); 1`);
await until(() => q(`!!document.querySelector("[data-book]")`));
await press("header button", "Settings");
await inv("remove_books", { books: null, series: saga, library: null, label: "Saga" });
await back();
ok("Back passes over a series no longer there", !!(await until(async () => (await at()) === "stats", 5000)), await at());
await back();
ok("and on to Home", (await at()) === "home", await at());

console.log(fails ? `${fails} failed` : "all passed");
process.exit(0);
