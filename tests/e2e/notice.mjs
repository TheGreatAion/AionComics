// The top bar's warning leads to where it's written out: Settings, on its Library section.
import { connect, wait } from "./cdp.mjs";
import { WORK as S } from "./env.mjs";
const ROOT = S + "io-comics";
const win = (p) => p.replaceAll("/", "\\");
const c = await connect(S + "shots/noticeshots/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(400); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 3 * 60e3).unref();
const ready = () => until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
await ready();
await inv("set_library_root", { path: win(ROOT) });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
await c.reload();
// A scan finishing clears the warning: let the one after the reload end first.
await until(() => q(`!window.__aionNav.lib.scanning`), 30000);
await wait(3000);
const MSG = "1,234 books couldn't be found, so they were kept. Reconnect the drive and rescan.";
const BTN = 'header button[aria-label="Some books missing"]';
for (const from of ["home", "settings"]) {
  // From Home, and from Settings already open on another section.
  await q(`window.__aionNav.nav.root({ name: ${JSON.stringify(from)} }); 1`);
  await wait(800);
  if (from === "settings") await c.clickText('nav.list button', "^Look$");
  // Put up again each time it's looked for: a late scan's end would take it down.
  const warn = `Object.assign(window.__aionNav.lib, { notice: ${JSON.stringify(MSG)}, noticeLabel: "Some books missing" })`;
  await until(() => q(`${warn}; !!document.querySelector('${BTN}') && (document.querySelector('${BTN}').click(), true)`), 15000);
  const shown = await until(() => q(`${warn}; [...document.querySelectorAll("section.shown")].some((s) => s.innerText.includes(${JSON.stringify(MSG)}))`), 15000);
  ok(`from ${from}: the warning's message is on screen`, !!shown);
  const pick = await q(`document.querySelector('nav.list [aria-current="page"]')?.innerText ?? ""`);
  ok(`from ${from}: Library is the section picked`, /Library/.test(pick), pick);
}
console.log(fails ? `${fails} failed` : "all passed");
process.exit(0);
