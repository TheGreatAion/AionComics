// The Comic Vine lines on a finished add job. Phase "nokey": add books, see "Add a key", which
// opens Settings at Details. Phase "key" (a dummy key put in the test database beforehand): each
// series added to has Find on Comic Vine, which opens the matcher for it. Every Comic Vine call is
// refused in the page, so nothing reaches Comic Vine.
import { connect, wait } from "./cdp.mjs";
import { readdirSync } from "node:fs";
import { WORK as S, mine } from "./env.mjs";
const PHASE = process.argv[2];
const c = await connect(S + "shots/comicvine/");
const refused = [];
await c.intercept((cmd) => (cmd.startsWith("cv_") && cmd !== "cv_status" && cmd !== "cv_after_adding" ? (refused.push(cmd), { ok: false, body: "refused in test" }) : null));
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(300); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 4 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
await wait(1500);
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
const panel = async () => { await q(`window.__aionFiles.panel = true; 1`); await wait(1500); };
const R = '[aria-label="Adding comics"]';

if (PHASE === "nokey") {
  await inv("set_library_root", { path: (S + "io-comics").replaceAll("/", "\\") });
  await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
  await q(`location.reload()`); await wait(2500);
  await until(() => q(`!!window.__aionFiles`), 10000);
  const dc = (await inv("nav")).collections.find((x) => x.name === "DC").id;
  const paths = readdirSync(S + "io-downloads/archives").map((f) => (S + "io-downloads/archives/" + f).replaceAll("/", "\\"));
  await q(`window.__aionFiles.review = { paths: ${JSON.stringify(paths)}, target: { series: null, collection: ${dc}, title: "DC" } }; 1`);
  await until(() => q(`document.querySelectorAll('${R} .group').length >= 6`), 20000);
  await wait(1500);
  await c.clickText(`${R} .pill`, "^Add");
  await until(async () => (await inv("jobs_list")).some((j) => j.kind === "add" && j.state === "done"), 60000);
  await until(async () => !(await inv("get_settings")).scanning, 20000);
  await wait(1500);
  await panel();
  await c.check("C1 no key");
  const t = await q(`document.querySelector('.activity .nokey')?.innerText ?? ""`);
  ok("no key: says Comic Vine can fill in details, with a key", /from Comic Vine/.test(t) && /Add a key/.test(t), t);
  await c.clickText(".activity .cvbtn", "Add a key");
  await wait(1500);
  const at = await q(`(() => { const h = [...document.querySelectorAll("section")].find((s) => s.offsetParent !== null && /comic vine/i.test(s.innerText)); return h ? Math.round(h.getBoundingClientRect().top) : null; })()`);
  ok("Add a key opens Settings at Book details", at !== null && at < 500 && /Book details/.test(await q(`document.querySelector('nav.list button.on')?.innerText ?? ""`)), String(at));
  await c.check("C2 settings at details");
} else {
  await until(() => q(`!!window.__aionFiles`), 10000);
  ok("the dummy key is in", (await inv("cv_status")).hasKey === true, JSON.stringify(await inv("cv_status")).slice(0, 120));
  await panel();
  await c.check("C3 with a key");
  const rows = await q(`[...document.querySelectorAll('.activity .dest')].map((r) => r.innerText.split(String.fromCharCode(10)).join(" ").trim())`);
  console.log("   " + rows.join("\n   "));
  ok("a line for each of the 6 series added to", rows.length === 6, String(rows.length));
  ok("none matched yet: each can be looked up", rows.every((r) => /Find on Comic Vine/.test(r)));
  await c.clickText(".activity .cvbtn", "Find on Comic Vine");
  await wait(1500);
  const m = await q(`document.querySelector('[aria-label="Find on Comic Vine"]') ? "open" : "closed"`);
  // The series it's looking for is in its search box (its search was refused, so nothing else says it).
  const which = await q(`document.querySelector('[aria-label="Find on Comic Vine"] input')?.value ?? ""`);
  ok("Find on Comic Vine opens the matcher for that series", m === "open" && /Hellblazer/.test(which), `${m} | ${which}`);
  ok("nothing reached Comic Vine", refused.length > 0, JSON.stringify(refused));
  ok("the panel closed for it", !(await q(`!!document.querySelector('.activity')`)));
  await c.check("C4 matcher");
  console.log("   Comic Vine calls refused:", JSON.stringify(refused));
}
console.log(fails ? `${fails} FAILED` : "all passed", "· errors:", c.errors.length, c.errors.slice(0, 2));
c.ws.close();
process.exit(0);
