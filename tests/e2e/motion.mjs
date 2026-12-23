// Animations that carry you from one screen to the next: a cover flying to its series and back,
// covers closing up, checks stamped on, new comics dropping in, the next book stepping forward.
// Checks that each plays, that nothing is left behind after it, and that Off means off.
import { connect, wait } from "./cdp.mjs";
import { cpSync, mkdirSync } from "node:fs";
import { WORK as S, mine } from "./env.mjs";
const ROOT = S + "io-comics";
const c = await connect(S + "shots/motion/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, cond ? "" : JSON.stringify(extra)); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(200); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 4 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
await wait(1500);
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }

// Enough series for a grid of covers.
const NAMES = ["Akira", "Bone", "Chew", "Daredevil", "Hellboy", "Watchmen"];
const series = (name) => { mkdirSync(`${ROOT}/DC/${name}`, { recursive: true }); for (const n of ["001", "002"]) cpSync(`${ROOT}/DC/Saga/Saga ${n}.cbz`, `${ROOT}/DC/${name}/${name} ${n}.cbz`); };
NAMES.forEach(series);
await inv("set_library_root", { path: ROOT.replaceAll("/", "\\") });
const TOTAL = 8 + NAMES.length * 2;
await until(async () => (await inv("get_settings")).lastScan?.comics === TOTAL);

const motion = async (m) => {
  await q(`localStorage.setItem("aion.motion", "${m}"); localStorage.removeItem("aion.collectionShow"); location.reload()`);
  await wait(2000);
  await until(() => q(`!!window.__aionNav`), 10000);
  // Every animation started and every cover copied, noted as it happens.
  await q(`(() => {
    const was = Element.prototype.animate;
    window.__ran = [];
    Element.prototype.animate = function (f, o) { window.__ran.push({ el: this.className?.baseVal ?? this.className, tag: this.tagName, tile: this.dataset?.tile, moved: JSON.stringify(f).includes("translate"), drop: JSON.stringify(f).includes("rotate") }); return was.call(this, f, o); };
    window.__copies = 0;
    new MutationObserver((l) => l.forEach((m) => m.addedNodes.forEach((n) => n.tagName === "IMG" && window.__copies++))).observe(document.body, { childList: true });
  })()`);
};
const reset = () => q(`window.__ran.length = 0; window.__copies = 0; 1`);
const ran = () => q(`window.__ran`);
const copies = () => q(`window.__copies`);
/** Nothing left over the page: no copied covers, nothing still hidden. */
const clean = () => q(`document.querySelectorAll("body > img, body > .tile, body > .card, .reader > .finished").length === 0 && ![...document.querySelectorAll("main img, .reader img")].some((i) => i.style.visibility === "hidden")`);
const go = (r) => q(`window.__aionNav.nav.go(${JSON.stringify(r)}); 1`);

const dc = (await inv("nav")).collections.find((x) => x.name === "DC").id;
const list = async () => (await inv("collection", { id: dc })).series;
const bone = (await list()).find((s) => s.name === "Bone");
const books = (await inv("series", { id: bone.id })).sections.flatMap((x) => x.comics);
const tiles = () => q(`[...document.querySelectorAll(".grid .tile")].map((t) => t.querySelector(".name").textContent)`);

await motion("quick");
await go({ name: "collection", id: dc });
await until(async () => (await tiles()).length === 8);
await wait(1500);

// 1. Into a series and back.
await reset();
await q(`document.querySelector('[data-tile="s${bone.id}"]').click(); 1`);
ok("a cover is picked up", (await copies()) === 1, await copies());
await until(() => q(`!!document.querySelector('[data-book="${books[0].id}"]')`));
await wait(150);
await c.shot("1 on its way");
await wait(1300);
ok("it flew to its place", (await ran()).some((a) => a.tag === "IMG" && a.moved));
ok("nothing left behind", await clean());
await reset();
await q(`window.__aionNav.nav.back(); 1`);
await until(async () => (await tiles()).length === 8);
await wait(1500);
ok("it flew back", (await copies()) === 1 && (await ran()).some((a) => a.tag === "IMG" && a.moved), await ran());
ok("nothing left behind after Back", await clean());

// 2. A filter: what's left moves up, and back again.
const filter = (t) => q(`(() => { const i = document.querySelector('main .findbar input'); i.value = ${JSON.stringify(t)}; i.dispatchEvent(new Event("input", { bubbles: true })); return 1; })()`);
await reset();
await filter("sa");
await wait(60);
await c.shot("2 closing up");
await wait(700);
ok("the filter shows what matches", JSON.stringify(await tiles()) === '["Saga"]', await tiles());
ok("the rest closed up", (await ran()).some((a) => a.moved && !a.drop));
ok("nothing left behind after filtering", await clean());
await reset();
await filter("");
await wait(900);
ok("all back", (await tiles()).length === 8, await tiles());
ok("none of them dropped in as new", !(await ran()).some((a) => a.drop));
// Quick changes one after another end up right.
for (const t of ["b", "bo", "", "w", "", "a"]) { await filter(t); await wait(40); }
await filter("");
await wait(900);
ok("quick changes settle", (await tiles()).length === 8 && (await clean()));

// 3. New comics drop in, and only they do.
await reset();
series("Elektra");
await inv("rescan").catch(() => {});
await until(async () => (await tiles()).length === 9, 20000);
await wait(1800);
const drops = async () => (await ran()).filter((a) => a.drop && a.tile).length;
ok("a new series below the window waits", (await drops()) === 0, await ran());
await q(`window.scrollTo(0, 9999); 1`);
await wait(900);
ok("and drops in, alone, when scrolled to", (await drops()) === 1, await ran());
await reset();
series("Astro City");
await inv("rescan").catch(() => {});
await until(async () => (await tiles()).length === 10, 20000);
await wait(1800);
ok("one in view drops in at once, the rest making room", (await drops()) === 1 && (await ran()).some((a) => a.tile && a.moved && !a.drop), await ran());
ok("nothing left behind after adding", await clean());

// 4. Checks: stamped when marked, already there when the page opens.
await go({ name: "series", id: bone.id });
await until(() => q(`!!document.querySelector('[data-book="${books[0].id}"]')`));
await wait(800);
await reset();
await inv("set_read", { id: books[0].id, read: true });
await q(`window.__aionNav.lib.version++; 1`);
await until(() => q(`!!document.querySelector('[data-book="${books[0].id}"] .tick')`), 5000);
await wait(800);
ok("the check was stamped on", (await ran()).some((a) => /tick/.test(a.el)) && (await ran()).some((a) => /\bart\b/.test(a.el)), await ran());
ok("and shows", (await q(`getComputedStyle(document.querySelector('[data-book="${books[0].id}"] .tick')).opacity`)) === "1");
await q(`window.__aionNav.nav.back(); 1`);
await wait(1000);
await reset();
await go({ name: "series", id: bone.id });
await until(() => q(`!!document.querySelector('.tick')`));
await wait(700);
ok("no stamp on a page just opened", !(await ran()).some((a) => /tick/.test(a.el)), await ran());

// 5. The end card: the next book steps forward.
const read = async (id) => { await q(`document.querySelector('[data-book="${id}"]').dispatchEvent(new MouseEvent("dblclick", { bubbles: true })); 1`); await until(() => q(`!!document.querySelector(".reader img")`)); await wait(1200); };
const toEnd = async () => { for (let i = 0; i < 12 && !(await q(`!!document.querySelector(".reader .end")`)); i++) { await c.key("ArrowRight", "ArrowRight", 39); await wait(250); } };
await read(books[0].id);
await toEnd();
await wait(700);
await reset();
await q(`document.querySelector(".end .next").click(); 1`);
ok("the next cover is picked up", (await copies()) === 1, await copies());
await wait(120);
await c.shot("5 stepping forward");
await wait(1600);
ok("the next book is open", await q(`!document.querySelector(".reader .end") && !!document.querySelector(".reader img")`));
ok("nothing left behind in the reader", await clean());
await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 700, y: 450 });
await wait(700);
const bar = await q(`(() => { const r = document.querySelector(".reader header .tab").getBoundingClientRect(); return [r.top, r.height]; })()`);
ok("the reader's bar hangs from the top edge", bar[0] === 0 && bar[1] > 0, bar);
await c.shot("5 next book");
await c.key("Escape", "Escape", 27);
await wait(1200);
ok("the reader closes", await q(`!document.querySelector(".reader")`));

// Finished in the reader: its check waits for the page to fly back, then lands.
await read(books[1].id);
await toEnd();
await wait(700);
await reset();
// Escape puts the end card away first, then closes the book.
await c.key("Escape", "Escape", 27);
await wait(300);
await c.key("Escape", "Escape", 27);
await wait(1800);
const tick = `[data-book="${books[1].id}"] .tick`;
ok("a book finished in the reader is stamped", (await ran()).some((a) => /tick/.test(a.el)) && (await q(`getComputedStyle(document.querySelector('${tick}')).opacity`)) === "1", await ran());
ok("nothing left behind after closing", await clean());

// 6. Off: none of it.
await motion("off");
await go({ name: "collection", id: dc });
await until(async () => (await tiles()).length === 10);
await wait(500);
await reset();
await q(`document.querySelector('[data-tile="s${bone.id}"]').click(); 1`);
await until(() => q(`!!document.querySelector('[data-book="${books[0].id}"]')`));
await wait(400);
await q(`window.__aionNav.nav.back(); 1`);
await until(async () => (await tiles()).length === 10);
await filter("sa");
await wait(300);
ok("with animations off, nothing moves", !(await ran()).length && !(await copies()), await ran());
ok("and the filter still works", JSON.stringify(await tiles()) === '["Saga"]', await tiles());

ok("no errors", !c.errors.length, c.errors.slice(0, 3));
console.log(fails ? `${fails} failed` : "all passed");
c.ws.close();
process.exit(fails ? 1 : 0);
