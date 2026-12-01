// A manga series' details from MangaBaka, with its answers faked (no network): the check for a name
// that isn't an exact match, the About section, related series, and picking another series.
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
const ROOT = S + "io-comics";
const win = (p) => p.replaceAll("/", "\\");
const c = await connect(S + "shots/manga/");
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

const manga = (await inv("nav")).collections.find((x) => x.name === "Manga").id;
const list = (await inv("collection", { id: manga })).series;
const kingdom = list.find((s) => s.name === "Kingdom");
const vagabond = list.find((s) => s.name === "Vagabond");
const ABOUT = {
  id: 642, title: "Kingdom", url: "https://mangabaka.org/manga/642/Kingdom", description: "In the Warring States period, a war orphan dreams of becoming a great general.",
  authors: ["Yasuhisa Hara"], artists: ["Yasuhisa Hara"], start: "2006-01-26", end: null, status: "releasing", finalVolume: "70",
  genres: ["action", "historical", "seinen"], publishers: ["VIZ Media"], relations: [[700, "spin_off"], [701, "prequel"]], cover: null,
};
const CANDIDATES = [
  { id: 641, title: "Kingdom Hearts", year: 2005, volumes: "4", authors: ["Shiro Amano"], cover: null },
  { id: 642, title: "Kingdom", year: 2006, volumes: "70", authors: ["Yasuhisa Hara"], cover: null },
];
const RELATED = [
  { id: 701, title: "Vagabond", relation: "prequel", year: 1998, kind: "manga", cover: null, seriesId: vagabond.id },
  { id: 700, title: "Kingdom: The Spin-off", relation: "spin_off", year: 2019, kind: "one_shot", cover: null, seriesId: null },
];
const picks = [];
const searches = [];
let state = { state: "unsure", candidates: CANDIDATES };
await c.intercept(async (cmd, args) => {
  if (cmd === "mb_about") return { ok: true, body: args.seriesId === kingdom.id ? state : { state: "none" } };
  if (cmd === "mb_related") return { ok: true, body: args.seriesId === kingdom.id ? RELATED : [] };
  if (cmd === "mb_search") { searches.push(args.query); return { ok: true, body: CANDIDATES.slice().reverse() }; }
  if (cmd === "mb_pick") {
    picks.push(args.mbId);
    state = args.mbId == null ? { state: "none" } : { state: "found", about: ABOUT, picked: true };
    return { ok: true, body: state };
  }
  return null;
});

// 1. A name that isn't an exact match: a line asking, then the box to pick it.
await q(`window.__aionNav.nav.go({ name: "series", id: ${kingdom.id} }); 1`);
await until(() => q(`!!document.querySelector(".mb-ask")`), 10000);
ok("asks which series it is", /names like this one/.test(await q(`document.querySelector(".mb-ask").textContent`)));
ok("no About section yet", !(await q(`!!document.querySelector(".mb-about")`)));
await c.clickText(".mb-ask .link", "Pick the right one");
await until(() => q(`!!document.querySelector(".mbsheet .mb-c")`), 5000);
ok("the closest few, the first marked", (await q(`document.querySelectorAll(".mbsheet .mb-c").length`)) === 2 && /Closest/.test(await q(`document.querySelector(".mbsheet .mb-c").textContent`)));
await q(`document.querySelectorAll(".mbsheet .mb-c")[1].click(); 1`);
await wait(200);
ok("the button names the one picked", /Use Kingdom$/.test((await q(`document.querySelector(".mbsheet .pill").textContent`)).trim()));
await away();
await c.check("M1 pick the series");
await q(`document.querySelector(".mbsheet .pill").click(); 1`);
await until(() => q(`!!document.querySelector(".mb-about")`), 5000);
ok("saved the one picked", JSON.stringify(picks) === "[642]", JSON.stringify(picks));

// 2. The About section and related series.
await wait(500);
const facts = await q(`[...document.querySelectorAll(".mb-facts dt")].map((t) => t.textContent + ": " + t.nextElementSibling.textContent).join(" | ")`);
ok("facts", facts === "Story and art: Yasuhisa Hara | First published: 2006 | Status: Still coming out, 70 volumes so far | In English: VIZ Media | You have: 3 of 70 volumes", facts);
ok("genres", (await q(`[...document.querySelectorAll(".mb-genres span")].map((x) => x.textContent).join(",")`)) === "Action,Historical,Seinen");
// Related series: folded into one line until opened.
ok("related folded, naming the one you have", !(await q(`!!document.querySelector(".mb-related .mb-it")`)) && /Related series · 2 · Vagabond is in your library/.test((await q(`document.querySelector(".mb-fold").textContent`)).replace(/\s+/g, " ")), (await q(`document.querySelector(".mb-fold")?.textContent`))?.replace(/\s+/g, " "));
await away();
await c.check("M2a related folded");
await q(`document.querySelector(".mb-fold").click(); 1`);
await until(() => q(`!!document.querySelector(".mb-related .mb-it")`), 3000);
await wait(400);
ok("related: yours first", (await q(`[...document.querySelectorAll(".mb-related .mb-it")].map((x) => x.querySelector(".mb-n").textContent + "/" + x.querySelector(".mb-s").textContent).join(" | ")`)) === "Vagabond/In your library | Kingdom: The Spin-off/2019 · One-shot · not in your library");
ok("credit shown", /Series details from MangaBaka/.test(await q(`document.querySelector(".mb-credit").textContent`)));
await q(`(() => { const e = document.querySelector(".mb-about"); scrollTo(0, e.getBoundingClientRect().top + scrollY - 120); return 1; })()`);
await wait(400);
await away();
await c.check("M2 about and related");
await q(`document.querySelector(".mb-related button.mb-it").click(); 1`);
const vb = (await inv("series", { id: vagabond.id })).sections.flatMap((x) => x.comics)[0].id;
ok("a related series you have opens it", !!(await until(() => q(`!!document.querySelector('[data-book="${vb}"]')`), 5000)));

// 3. Not this series: searching another name, then none of these.
await q(`window.__aionNav.nav.go({ name: "series", id: ${kingdom.id} }); 1`);
await until(() => q(`!!document.querySelector(".mb-credit")`), 10000);
await c.clickText(".mb-credit .link", "Not this series");
await until(() => q(`!!document.querySelector(".mbsheet .mb-c")`), 5000);
ok("looks again by the series' name", searches[0] === "Kingdom", JSON.stringify(searches));
await c.clickText(".mbsheet .as-foot .link", "None of these");
await until(() => q(`!document.querySelector(".mbsheet")`), 5000);
ok("none of these: nothing shown, nothing asked", !(await q(`!!document.querySelector(".mb-about, .mb-ask")`)) && picks[1] === null, JSON.stringify(picks));

// 4. Not manga: nothing asked.
const before = c.calls.filter((x) => x === "mb_about").length;
const dc = (await inv("nav")).collections.find((x) => x.name === "DC").id;
const saga = (await inv("collection", { id: dc })).series.find((s) => s.name === "Saga");
await q(`window.__aionNav.nav.go({ name: "series", id: ${saga.id} }); 1`);
await wait(1500);
ok("a comics series doesn't ask MangaBaka", c.calls.filter((x) => x === "mb_about").length === before);
console.log(fails ? `${fails} failed` : "all passed", "· errors:", c.errors.length, c.errors.slice(0, 3));
process.exit(0);
