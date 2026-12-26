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
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }

// Enough series for a grid of covers.
const NAMES = ["Akira", "Bone", "Chew", "Daredevil", "Hellboy", "Watchmen"];
const series = (name) => { mkdirSync(`${ROOT}/DC/${name}`, { recursive: true }); for (const n of ["001", "002"]) cpSync(`${ROOT}/DC/Saga/Saga ${n}.cbz`, `${ROOT}/DC/${name}/${name} ${n}.cbz`); };
NAMES.forEach(series);
await inv("set_library_root", { path: ROOT.replaceAll("/", "\\") });
const TOTAL = 8 + NAMES.length * 2;
await until(async () => (await inv("get_settings")).lastScan?.comics === TOTAL);

const motion = async (m) => {
  await c.reload(`localStorage.setItem("aion.motion", "${m}"); localStorage.removeItem("aion.collectionShow")`);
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
const clean = () => q(`document.querySelectorAll("body > img, body > .tile, body > .card, body > .opening, body > .growing, .bits, .headline canvas, .reader > .finished").length === 0 && ![...document.querySelectorAll("main img, main .art, main .cover, .reader img")].some((i) => i.style.visibility === "hidden")`);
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

// 1. Into a series and back: its cover opens up into the page, and the page closes onto it again.
const ghosts = () => q(`document.querySelectorAll("body > .growing").length`);
await reset();
await q(`document.querySelector('[data-tile="s${bone.id}"]').click(); 1`);
ok("a cover is picked up", (await copies()) === 1, await copies());
ok("and opens up", (await ghosts()) === 1, await ghosts());
await until(() => q(`!!document.querySelector('[data-book="${books[0].id}"]')`));
await wait(150);
await c.shot("1 on its way");
ok("the letters of its name run through its covers", await until(() => q(`!!document.querySelector(".headline canvas")`), 3000));
await until(() => q(`!document.querySelector(".headline canvas")`), 5000);
await wait(600);
ok("the series' name shows", (await q(`getComputedStyle(document.querySelector(".top")).visibility + getComputedStyle(document.querySelector(".headline image")).visibility`)) === "visiblevisible");
ok("it flew to its place", (await ran()).some((a) => a.tag === "IMG" && a.moved));
ok("nothing left behind", await clean());
await reset();
await q(`window.__aionNav.nav.back(); 1`);
ok("the page closes on the way back", (await ghosts()) === 1, await ghosts());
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
await until(() => q(`!document.querySelector(".reader")`), 5000);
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

// 6. A library's panel on Home opens up into its page, the letters of its name run through covers,
// and the mouse looks through a series.
const move = (x, y) => c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
const home = async () => { await q(`window.__aionNav.nav.root({ name: "home" }); 1`); await until(() => q(`!!document.querySelector('.cols .col[title="DC"] .wall img')`)); await wait(700); };
const intoLibrary = () => q(`document.querySelector('.cols .col[title="DC"]').click(); 1`);
await home();
await reset();
await intoLibrary();
ok("the panel is on its way", await q(`document.querySelectorAll("body > .growing").length === 1`));
await until(async () => (await tiles()).length === 10);
await c.shot("6 panel opening");
await until(() => q(`!!document.querySelector(".headline canvas")`), 3000);
await wait(2600);
ok("nothing left behind after it opens", await clean());
await reset();
await q(`window.__aionNav.nav.back(); 1`);
ok("going back closes the library", (await ghosts()) === 1, await ghosts());
await until(() => q(`!!document.querySelector('.cols .col[title="DC"] .wall img')`));
await wait(1500);
ok("onto its panel, whole again", (await clean()) && (await q(`getComputedStyle(document.querySelector('.cols .col[title="DC"]')).opacity`)) === "1");
await intoLibrary();
await until(async () => (await tiles()).length === 10);
await wait(120);
await q(`window.__aionNav.nav.back(); 1`);
await wait(1800);
ok("turned back halfway, nothing stays behind", (await clean()) && (await q(`getComputedStyle(document.querySelector('.cols .col[title="DC"]')).opacity`)) === "1");
await intoLibrary();
await until(async () => (await tiles()).length === 10);
await wait(2600);
ok("the library's name shows", (await q(`getComputedStyle(document.querySelector(".top")).visibility + getComputedStyle(document.querySelector(".headline image")).visibility`)) === "visiblevisible");
await home();
await intoLibrary();
await wait(120);
await q(`window.__aionNav.nav.go({ name: "stats" }); 1`);
await wait(1500);
ok("left while opening, nothing stays behind", await clean());
await go({ name: "collection", id: dc });
await until(async () => (await tiles()).length === 10);
await wait(2600);
const spot = await q(`(() => { const r = document.querySelector('[data-tile="s${bone.id}"] .art').getBoundingClientRect(); return [r.left, r.top, r.width, r.height]; })()`);
const over = (k) => move(spot[0] + spot[2] * k, spot[1] + spot[3] / 2);
await over(0.1);
await until(() => q(`!!document.querySelector(".leaves")`), 4000);
await over(0.9);
await wait(500);
ok("the mouse at the right shows the last book", (await q(`document.querySelectorAll(".leaves img.turned").length`)) === 1 && (await q(`document.querySelector(".which").textContent`)) === books[1].label, await q(`document.querySelector(".leaves")?.outerHTML`));
await move(700, 20);
await wait(900);
ok("and away from it the cover closes", await q(`!document.querySelector(".leaves")`));

// 7. A book left partway opens on its spine, with one page and with two, and in Guided View its first
// page comes apart.
const PAGES = await q(`window.__TAURI_INTERNALS__.invoke("open_comic", { id: ${books[0].id} }).then((r) => r.pageCount)`);
const view = async (v) => { await q(`localStorage.setItem("aion.reader", JSON.stringify(${JSON.stringify(v)})); 1`); await motion("quick"); await inv("save_progress", { id: books[0].id, page: 1, pageCount: PAGES }); await go({ name: "series", id: bone.id }); await until(() => q(`!!document.querySelector('[data-book="${books[0].id}"] img')`)); await wait(900); };
const openIt = () => q(`document.querySelector('[data-book="${books[0].id}"]').dispatchEvent(new MouseEvent("dblclick", { bubbles: true })); 1`);
for (const two of [false, true]) {
  await view({ double: two });
  await openIt();
  ok(two ? "with two pages the book opens" : "the book opens", await until(() => q(`document.querySelectorAll("body > .opening").length === 1`), 3000));
  await wait(1300);
  ok("and nothing's left of it", (await clean()) && (await q(`document.querySelectorAll(".reader .stage img").length`)) >= 1);
  await c.key("Escape", "Escape", 27);
  await wait(1200);
}
await view({ double: false });
await openIt();
await until(() => q(`document.querySelectorAll("body > .opening").length === 1`), 3000);
await c.key("ArrowRight", "ArrowRight", 39);
await wait(250);
ok("a page turned while it opens ends that at once", await clean());
await c.key("Escape", "Escape", 27);
await wait(1200);

const half = (x) => ({ x, y: 0, w: 0.5, h: 1 });
await view({ guidedComics: true });
await inv("save_guided_spot", { id: books[0].id, spot: null });
// Answers made up for the app: two panels on every page, and later a series that's over.
let answer = { page_panels: [half(0), half(0.5)] };
await c.intercept((cmd) => (answer[cmd] ? { ok: true, body: answer[cmd] } : null));
await openIt();
await wait(1800);
await c.key("ArrowRight", "ArrowRight", 39);
ok("the first page of Guided View comes apart", await until(() => q(`document.querySelectorAll(".reader .bits > div").length === 2`), 2000), await q(`document.querySelector(".reader")?.textContent`));
await wait(2200);
ok("and is whole again on its first panel", (await clean()) && (await q(`!!document.querySelector(".reader .camera")`)));
await c.key("ArrowLeft", "ArrowLeft", 37);
await wait(900);
await c.key("ArrowRight", "ArrowRight", 39);
await wait(150);
ok("only the once", await q(`!document.querySelector(".bits")`));
await c.send("Fetch.disable");
await c.key("Escape", "Escape", 27);
await wait(1200);
await inv("save_guided_spot", { id: books[0].id, spot: null });

// 8. The end of a series, only when it's over.
await view({});
await openIt();
await wait(1500);
await toEnd();
await wait(600);
ok("caught up isn't the end", await q(`!!document.querySelector(".end .done") && !document.querySelector(".end .all")`));
await c.key("Escape", "Escape", 27);
await c.key("Escape", "Escape", 27);
await wait(1200);
await inv("set_read", { id: books[0].id, read: false });
await view({});
answer = { series_end: { name: "Bone", isManga: false, books: books.map((b) => b.id), pages: 24, days: 3 } };
await c.send("Fetch.enable", { patterns: [{ urlPattern: "*ipc.localhost*", requestStage: "Request" }] });
await openIt();
await wait(1500);
await toEnd();
await wait(2400);
ok("a series that's over is dealt out and stamped", (await q(`document.querySelector(".end .all")?.textContent`)) === "All 2 read" && (await q(`document.querySelectorAll(".end .fan img").length`)) === 2);
await c.shot("8 series over");
await c.send("Fetch.disable");
await c.key("Escape", "Escape", 27);
await c.key("Escape", "Escape", 27);
await wait(1200);
await q(`localStorage.removeItem("aion.reader"); 1`);

// 9. Off: none of it.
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
await home();
await intoLibrary();
await until(async () => (await tiles()).length === 10);
await wait(300);
ok("nor does a panel open up, nor letters run", !(await ran()).length && (await clean()), await ran());
await home();
ok("nor does a page close", !(await ran()).length && (await clean()), await ran());
await intoLibrary();
await until(async () => (await tiles()).length === 10);
await wait(300);
await filter("sa");
await wait(200);
ok("and the filter still works", JSON.stringify(await tiles()) === '["Saga"]', await tiles());

ok("no errors", !c.errors.length, c.errors.slice(0, 3));
console.log(fails ? `${fails} failed` : "all passed");
c.ws.close();
process.exit(fails ? 1 : 0);
