// Comic Vine's lists against the books here, with its answers faked (no network): a story arc's whole
// reading order, and a series' missing issues greyed in their place. Story arcs are a beta: off at
// first, with none of them anywhere, until Settings turns them on.
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
const ROOT = S + "io-comics";
const win = (p) => p.replaceAll("/", "\\");
const c = await connect(S + "shots/arcs/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(300); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 3 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
await wait(1500);
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await inv("set_library_root", { path: win(ROOT) });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
await q(`location.reload()`); await wait(2000);
await until(() => q(`!!window.__aionNav`), 10000);
const away = () => c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 895 });

const dc = (await inv("nav")).collections.find((x) => x.name === "DC").id;
const saga = (await inv("collection", { id: dc })).series.find((s) => s.name === "Saga");
const sb = (await inv("series", { id: saga.id })).sections.flatMap((x) => x.comics);
await inv("set_read", { id: sb[0].id, read: true });
const view = await inv("series", { id: saga.id });
const book = (b, read) => ({ id: b.id, seriesId: saga.id, label: b.label, read, currentPage: 0, numPages: 3 });
const ARC = {
  id: "50",
  name: '"Saga" The Zoo',
  deck: "Everyone ends up at the zoo.",
  image: null,
  publisher: "Image",
  parts: [
    { part: 1, issueId: "1", series: "Saga", number: "1", name: "Chapter One", date: "2012-03-14", image: null, book: book(sb[0], true) },
    { part: 2, issueId: "2", series: "Lying Cat", number: "1", name: null, date: "2012-04-11", image: null, book: null },
    { part: 3, issueId: "3", series: "Saga", number: "2", name: null, date: "2012-05-09", image: null, book: book(sb[1], false) },
    { part: 4, issueId: "4", series: "The Will", number: "3", name: "The End", date: "2013-01-02", image: null, book: null },
  ],
};
const MISSING = {
  kind: "issue",
  total: 5,
  have: 2,
  missing: [
    { issueId: "40", number: "4", name: "Chapter Four", date: "2012-06-13", image: null },
    { issueId: "30", number: "3", name: null, date: "2012-05-30", image: null },
    { issueId: "00", number: "0", name: "Prologue", date: "2011-12-01", image: null },
  ],
};
let realArcs = false;
// The series view is real except for its Comic Vine match, which the test copy hasn't got.
await c.intercept(async (cmd, args) => {
  if (cmd === "cv_arc") return { ok: true, body: args.name === "The Zoo" || args.name === '"Saga" The Zoo' ? ARC : null };
  if (cmd === "series_arcs" && realArcs) return null;
  if (cmd === "series_arcs") return { ok: true, body: args.seriesId === saga.id ? [[sb[0].id, '"Saga" The Zoo'], [sb[1].id, '"Saga" The Zoo']] : [] };
  if (cmd === "cv_missing") return { ok: true, body: args.seriesId === saga.id ? MISSING : null };
  if (cmd === "series" && args.id === saga.id) return { ok: true, body: { ...view, cvVolumeId: "900" } };
  return null;
});

// 0. Off at first: no arcs on the series, in its menus or in picking, though there'd be some.
ok("story arcs start off", (await inv("get_settings")).options.storyArcs === false);
await q(`window.__aionNav.nav.go({ name: "series", id: ${saga.id} }); 1`);
await until(() => q(`!!document.querySelector(".cvbar") && !!document.querySelector(".card.ghost")`), 10000);
await wait(800);
ok("off: no arcs on the series", !(await q(`!!document.querySelector(".runmap .bracket, .arc-head, .arc-links")`)));
await q(`document.querySelector('[data-book="${sb[0].id}"]').dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, clientX: 500, clientY: 400 })); 1`);
await wait(300);
ok("off: not in a book's menu", (await q(`[...document.querySelectorAll(".menu button, [role=menuitem]")].length > 0 && ![...document.querySelectorAll(".menu button, [role=menuitem]")].some((b) => /Story arc/.test(b.textContent))`)));
await c.key("Escape", "Escape", 27);
await wait(200);
await q(`document.querySelector('[aria-label="Pick books"]').click(); 1`);
await wait(300);
await c.clickText('[aria-label="Picked books"] .link', "Pick all");
await wait(300);
ok("off: not among the picked books' tools", (await q(`!!document.querySelector('[aria-label="Picked books"] [aria-label="Find on Comic Vine"]')`)) && !(await q(`!!document.querySelector('[aria-label="Picked books"] [aria-label="Story arc"]')`)));
await q(`document.querySelector('[aria-label="Pick books"]').click(); 1`);
await wait(300);
// Turned on in Settings, under Beta.
await q(`window.__aionNav.nav.root({ name: "settings" }); 1`);
await until(() => q(`[...document.querySelectorAll("button")].some((b) => b.textContent.trim() === "Beta")`), 10000);
await q(`[...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Beta").click(); 1`);
await wait(300);
await away();
await c.check("A0 beta switch");
await q(`document.querySelector('[role=switch][aria-label="Story arcs"]').click(); 1`);
ok("the Beta switch turns them on", !!(await until(async () => (await inv("get_settings")).options.storyArcs === true, 5000)));
await q(`window.__aionNav.nav.go({ name: "series", id: ${saga.id} }); 1`);
await until(() => q(`!!document.querySelector(".runmap .bracket")`), 10000);
ok("on: the series shows its arcs", await q(`!!document.querySelector(".runmap .bracket")`));

// 1. The story arc page.
await q(`window.__aionNav.nav.go({ name: "people", kind: "arc", value: "The Zoo" }); 1`);
await until(() => q(`!!document.querySelector(".arc .order .part")`), 10000);
await wait(800);
await away();
await c.check("A1 story arc");
ok("titled without the event it's filed under", (await q(`document.querySelector(".arc h1")?.textContent`)) === "The Zoo");
ok("its facts", /4 parts across 3 series, 2012 to 2013/.test(await q(`document.querySelector(".arc .facts").textContent`)), await q(`document.querySelector(".arc .facts").textContent`));
ok("all four parts, two missing", (await q(`document.querySelectorAll(".arc .part").length`)) === 4 && (await q(`document.querySelectorAll(".arc .part.missing").length`)) === 2);
ok("the meter: one read, one here, two not", (await q(`[...document.querySelectorAll(".arc .meter i")].map((i) => i.className.replace(/\\s*svelte-\\S+/g, "").trim() || "-").join(" ")`)) === "have read - have -");
const nextT = await q(`document.querySelector(".nextup .t")?.textContent`);
ok("reads on with Saga #2", nextT === "Read next: Saga #2, part 3 of 4", nextT);
ok("says the part before it isn't here", /The part before it isn't in your library/.test(await q(`document.querySelector(".nextup .d").textContent`)));
await c.clickText(".arc .bar button", "^Missing");
await wait(300);
ok("Missing shows only those", (await q(`[...document.querySelectorAll(".arc .part .cap")].map((x) => x.textContent).join(", ")`)) === "Lying Cat #1, The Will #3");
await c.clickText(".arc .bar button", "^Reading order");
await q(`document.querySelectorAll(".arc button.part")[1].click(); 1`);
await until(() => q(`location.hash.includes("series") || !!document.querySelector(".card.on")`), 5000);
ok("a part here opens its series at the book", (await q(`document.querySelector(".card.on")?.dataset.book`)) === String(sb[1].id));

// An arc Comic Vine doesn't know: the books here, as before.
await q(`window.__aionNav.nav.go({ name: "people", kind: "arc", value: "Unknown Arc" }); 1`);
await wait(1500);
ok("falls back to the page it had", !(await q(`!!document.querySelector(".arc")`)) && (await q(`document.querySelector("h1")?.textContent`)) === "Unknown Arc");

// 2. The series: missing issues in their place.
await q(`window.__aionNav.nav.go({ name: "series", id: ${saga.id} }); 1`);
await until(() => q(`!!document.querySelector(".cvbar") && !!document.querySelector(".card.ghost")`), 10000);
await wait(600);
await away();
await c.check("A2 missing in place");
const bar = await q(`document.querySelector(".cvbar").textContent.replace(/\\s+/g, " ").trim()`);
ok("the bar", /2 of 5 issues · 3 not in your library, from Comic Vine/.test(bar), bar);
const order = await q(`[...document.querySelectorAll("nav.gallery .card .cap")].map((x) => (x.closest(".ghost") ? "g" : "") + x.firstChild.textContent.trim()).join(" ")`);
ok("each in its place by number", order === "g#0 #1 #2 g#3 g#4", order);
ok("ghosts aren't books (no picking, no reading)", !(await q(`!!document.querySelector(".card.ghost[data-book], .card.ghost[data-nav]")`)));
// The details open under the right row with the ghosts in it.
// (The page opens on #2, the next to read, with its details already open.)
await q(`(() => { const k = document.querySelector('[data-book="${sb[1].id}"]'); if (!k.classList.contains("open")) k.click(); return 1; })()`);
await until(() => q(`!!document.querySelector(".drawer")`), 5000);
await wait(500);
// Right after the last cover in #2's row (ghosts count), and nothing of that row after it.
const drawerAt = await q(`(() => { const d = document.querySelector(".drawer"); const row = document.querySelector('[data-book="${sb[1].id}"]').getBoundingClientRect().top; const prev = d.previousElementSibling, next = d.nextElementSibling; return [Math.abs(prev.getBoundingClientRect().top - row) < 30 ? 0 : Math.round(prev.getBoundingClientRect().top - row), next ? next.getBoundingClientRect().top > row + 30 : true].join(" "); })()`);
ok("details after the whole row", drawerAt === "0 true", drawerAt);
await away();
await c.check("A3 details with ghosts");
// The series' story arcs: bracketed under the run, a heading where each starts among the covers.
const card = await q(`document.querySelector(".runmap .bracket")?.innerText.replace(/\\s+/g, " ").trim()`);
ok("a bracket for the arc", card === "The Zoo 1 of 2 read", card);
const blocks = await q(`document.querySelectorAll(".runmap .blocks i").length + " " + document.querySelectorAll(".runmap .blocks i.n").length`);
ok("a block for each book, the next one ringed", blocks === "2 1", blocks);
const nextBtn = await q(`document.querySelector(".btn.next")?.innerText.replace(/\\s+/g, " ").trim()`);
ok("a Read next button", /^(Read|Continue) #2/.test(nextBtn), nextBtn);
const head = await q(`document.querySelector("nav.gallery .arc-head")?.innerText.replace(/\\s+/g, " ").trim()`);
ok("a heading where it starts", head === "The Zoo #1 to #2 · 1 of 2 read Reading order ›", head);
ok("the heading comes after the ghost before it", await q(`(() => { const h = document.querySelector(".arc-head"); return h.previousElementSibling?.classList.contains("ghost") && h.nextElementSibling?.dataset.book === "${sb[0].id}"; })()`));
await away();
await c.check("A4 arcs row and heading");
await c.clickText(".cvbar .sw", "Show missing");
await wait(400);
ok("the switch hides them", (await q(`document.querySelectorAll(".card.ghost").length`)) === 0);
await q(`location.reload()`); await wait(2000);
await until(() => q(`!!window.__aionNav`), 10000);
await q(`window.__aionNav.nav.go({ name: "series", id: ${saga.id} }); 1`);
await until(() => q(`!!document.querySelector(".cvbar")`), 10000);
await wait(500);
ok("and stays hidden", (await q(`document.querySelectorAll(".card.ghost").length`)) === 0);
await q(`document.querySelector(".runmap .bracket").click(); 1`);
await until(() => q(`!!document.querySelector(".arc .order .part")`), 10000);
ok("the bracket opens the arc's reading order", (await q(`document.querySelector(".arc h1")?.textContent`)) === "The Zoo");
await q(`window.__aionNav.nav.go({ name: "series", id: ${saga.id} }); 1`);
await until(() => q(`!!document.querySelector(".cvbar")`), 10000);
await wait(500);
await c.clickText(".cvbar .sw", "Show missing");

// 3. Naming an arc by hand for picked books (Comic Vine has none for them, say).
realArcs = true;
await q(`document.querySelector('[aria-label="Pick books"]').click(); 1`);
await wait(300);
await c.clickText('[aria-label="Picked books"] .link', "Pick all");
await wait(300);
await q(`document.querySelector('[aria-label="Picked books"] [aria-label="Story arc"]').click(); 1`);
await until(() => q(`!!document.querySelector('[role=dialog][aria-label="Story arc"] .as-input')`), 5000);
ok("the box is for both books, in order", /2 books/.test(await q(`document.querySelector('[role=dialog][aria-label="Story arc"] h2').textContent`)) && /#1 to #2/.test(await q(`document.querySelector('[role=dialog][aria-label="Story arc"] .head .fine').textContent`)));
await q(`(() => { const i = document.querySelector(".as-input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, "Agent of the Shinigami"); i.dispatchEvent(new Event("input", { bubbles: true })); return 1; })()`);
await wait(200);
await away();
await c.check("A5 naming an arc");
await c.clickText('[role=dialog][aria-label="Story arc"] .foot .pill', "Name it");
await until(() => q(`!document.querySelector('[role=dialog][aria-label="Story arc"]')`), 5000);
const m2 = await inv("comic_meta", { id: sb[1].id });
ok("saved as part 2 of 2, by hand", m2.fields.story_arc === "Agent of the Shinigami" && m2.fields.arc_number === "2" && m2.fields.arc_count === "2" && m2.edited.includes("story_arc"), JSON.stringify([m2.fields.story_arc, m2.fields.arc_number, m2.fields.arc_count]));
await until(() => q(`/Agent of the Shinigami/.test(document.querySelector(".runmap")?.textContent ?? "")`), 5000);
ok("the series shows it", /Agent of the Shinigami/.test(await q(`document.querySelector(".runmap")?.textContent ?? ""`)));
ok("the picks are done", !(await q(`!!document.querySelector('[aria-label="Picked books"]')`)));
// Taken off again from one book's menu.
await q(`document.querySelector('[data-book="${sb[0].id}"]').dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, clientX: 500, clientY: 400 })); 1`);
await wait(300);
await c.clickText(".menu button, [role=menuitem]", "^Story arc");
await until(() => q(`!!document.querySelector('[role=dialog][aria-label="Story arc"]')`), 5000);
ok("one book's box has its arc filled in", (await q(`document.querySelector(".as-input").value`)) === "Agent of the Shinigami");
await c.clickText('[role=dialog][aria-label="Story arc"] .foot .link', "Use Comic Vine");
await until(() => q(`!document.querySelector('[role=dialog][aria-label="Story arc"]')`), 5000);
const m1 = await inv("comic_meta", { id: sb[0].id });
ok("taken back off that book", !m1.fields.story_arc && !m1.edited.includes("story_arc"), JSON.stringify(m1.fields.story_arc));

// 4. Off again: the arc named for book 2 is kept, but neither search nor the series hands it out.
ok("on: search finds the arc", (await inv("search", { q: "Shinigami" })).arcs.length === 1);
await inv("set_options", { options: { ...(await inv("get_settings")).options, storyArcs: false } });
ok("off: search leaves it out", (await inv("search", { q: "Shinigami" })).arcs.length === 0);
ok("off: no arcs for the series", (await inv("series_arcs", { seriesId: saga.id })).length === 0);
ok("off: the arc is kept", (await inv("comic_meta", { id: sb[1].id })).fields.story_arc === "Agent of the Shinigami");
console.log(fails ? `${fails} failed` : "all passed", "· errors:", c.errors.length, c.errors.slice(0, 3));
process.exit(0);
