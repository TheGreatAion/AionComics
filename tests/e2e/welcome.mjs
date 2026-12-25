// Setting up as someone new would. "folder" drops the scratch library in and goes through every
// step; "fresh" has a Comics folder made. The answers to the two keys are made up here, so nothing
// is sent to Comic Vine or Metron.
import { existsSync } from "node:fs";
import { connect, wait } from "./cdp.mjs";
import { HOME, WORK, mine } from "./env.mjs";

const way = process.argv[2] ?? "folder";
const c = await connect(WORK + "shots/welcome/");
const q = c.ev;
const inv = (cmd, args = {}) => q(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
async function until(fn, ms = 20000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(100); } return null; }
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, cond ? "" : extra); };
const title = () => q(`document.querySelector(".welcome h2")?.textContent ?? ""`);
const at = (re) => until(async () => re.test(await title()));
const press = (re) => c.clickText(".welcome footer button, .welcome .choice button", re);
const flip = (label) => q(`document.querySelector('.welcome [role=switch][aria-label="${label}"]').click(); 1`);
const on = (label) => q(`document.querySelector('.welcome [role=switch][aria-label="${label}"]')?.getAttribute("aria-checked") === "true"`);
const event = (event, payload) => inv("plugin:event|emit", { event, payload });

await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector(".welcome h2"))`), 30000);
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await c.size(1400, 900);
await wait(500);

if (way === "fresh") {
  ok("a new copy opens on the setup", /where are your comics/i.test(await title()));
  await press("Make my folder");
  ok("a fresh start goes on to the look, with no shelves to check", await at(/how do you like it/i), await title());
  ok("four steps, not five", (await q(`document.querySelectorAll(".welcome li").length`)) === 4);
  ok("the folder is made", existsSync(HOME + "/Documents/Comics"));
  await press("^Skip$");
  await at(/fill in the details/i);
  await press("^Skip$");
  await at(/last bits/i);
  await press("Start reading");
  ok("it ends on Home", await until(() => q(`!document.querySelector(".welcome") && /no comics yet/i.test(document.body.innerText)`)));
} else {
  // Neither key goes anywhere: "good" is taken, anything else turned down.
  const keys = { cv: false, metron: false };
  await c.intercept(async (cmd, args) => {
    if (cmd === "cv_set_key" || cmd === "metron_set_key") {
      if (args.key !== "good") return { ok: false, body: "That key didn't work." };
      keys[cmd.split("_")[0]] = true;
      return { ok: true, body: null };
    }
    return null;
  });
  await c.check("1 Your comics");
  const root = (WORK + "io-comics").replaceAll("/", "\\");
  const spot = { x: 700, y: 400 };
  await event("tauri://drag-enter", { paths: [root], position: spot });
  ok("dragging a folder over says so", await until(() => q(`/drop it here/i.test(document.querySelector(".welcome .choice h3").textContent)`), 4000));
  await event("tauri://drag-leave", {});
  await event("tauri://drag-drop", { paths: [root + "\\DC\\Saga\\Saga 001.cbz"], position: spot });
  ok("a comic dropped there isn't taken for a folder", await until(() => q(`/one folder/i.test(document.querySelector(".welcome .err")?.textContent ?? "")`), 4000));
  await event("tauri://drag-drop", { paths: [root], position: spot });
  ok("dropping the folder shows what's in it", await at(/does this look right/i), await title());
  ok("nothing else opened from the drop", !(await q(`!!document.querySelector("[role=dialog]")`)));
  await until(() => q(`document.querySelectorAll(".welcome .shelf").length === 2`));
  ok("every book is counted", /4 series and 8 books/.test(await q(`document.querySelector(".welcome .sub").textContent`)));
  const dir = (of) => q(`document.querySelector('[aria-label="Reading direction of ${of}"] .on')?.getAttribute("aria-label")`);
  const turn = (of, name) => q(`document.querySelector('[aria-label="Reading direction of ${of}"] [aria-label="${name}"]').click(); 1`);
  ok("Manga reads right to left, DC left to right", (await dir("Manga")) === "Right to left" && (await dir("DC")) === "Left to right");
  ok("the arrows go left, down, right", (await q(`[...document.querySelectorAll('[aria-label="Reading direction of DC"] button')].map((b) => b.getAttribute("aria-label")).join()`)) === "Right to left,Top to bottom,Left to right");
  await c.check("2 Your shelves");
  await turn("DC", "Top to bottom");
  const lib = async (name) => (await inv("nav")).collections.find((x) => x.name === name);
  ok("a library set to top to bottom is kept", await until(async () => (await lib("DC")).reading === "webtoon"));
  await until(async () => (await dir("DC")) === "Top to bottom");
  await turn("DC", "Left to right");
  ok("and back to automatic when it's put back", await until(async () => { const l = await lib("DC"); return !l.isManga && l.reading === null; }));
  await until(async () => (await dir("DC")) === "Left to right");
  // One series that reads another way than its library.
  await q(`[...document.querySelectorAll(".welcome .shelf")].find((s) => /Manga/.test(s.querySelector(".cap").textContent)).querySelector(".reads .link").click(); 1`);
  await until(() => dir("Vagabond"));
  ok("its series start out as the library reads", (await dir("Vagabond")) === "Right to left");
  await turn("Vagabond", "Top to bottom");
  const series = async (name) => (await inv("collection", { id: (await lib("Manga")).id })).series.find((s) => s.name === name);
  ok("one series set to top to bottom is kept", await until(async () => (await series("Vagabond")).reading === "webtoon" && (await dir("Vagabond")) === "Top to bottom"));
  ok("the others stay as they were", (await series("Kingdom")).reading === null && (await dir("Kingdom")) === "Right to left");
  await c.check("2 One series");
  const strip = (await inv("series", { id: (await series("Vagabond")).id })).sections[0].comics[0].id;
  const info = await inv("open_comic", { id: strip });
  ok("its book opens scrolling down", info.webtoon && !info.rtl, JSON.stringify({ webtoon: info.webtoon, rtl: info.rtl }));
  await c.key("Escape", "Escape", 27);
  ok("Esc closes the list", await until(() => q(`!document.querySelector("[role=dialog]")`), 3000));

  await press("Looks right");
  await at(/how do you like it/i);
  ok("each picture has its panels drawn", await q(`[...document.querySelectorAll(".welcome .sw i")].every((i) => i.offsetWidth > 9 && i.offsetHeight > 9)`));
  await c.check("3 Look and reading");
  const pick = (name) => c.clickText(".welcome .pick, .welcome .seg button", `^\\s*${name}`);
  await pick("Light");
  ok("light is on at once", (await q(`document.documentElement.dataset.theme`)) === "light");
  await c.check("3 in light");
  await pick("Panel by panel");
  await flip("Double page");
  await pick("Full");
  const kept = JSON.parse(await q(`localStorage.getItem("aion.reader")`));
  ok("panel by panel and double page are kept", kept.guidedComics && kept.guidedManga && kept.double, JSON.stringify(kept));
  ok("so are the animations", (await q(`localStorage.getItem("aion.motion")`)) === "full");
  await flip("Match Windows");
  ok("Match Windows is kept", await on("Match Windows"));
  await pick("Dark");
  ok("choosing dark turns it off again", !(await on("Match Windows")));

  await c.clickText(".welcome li button", "Your shelves");
  ok("a finished step opens again", await at(/does this look right/i));
  await press("Looks right");
  await at(/how do you like it/i);
  await press("^Next");
  await at(/fill in the details/i);
  await wait(300);
  const type = (name, text) => q(`(() => { const i = document.querySelector('.welcome input[aria-label="${name} key"]'); i.value = ${JSON.stringify(text)}; i.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await c.check("4 Book details");
  await type("Comic Vine", "bad");
  await press("^Next");
  ok("a key that's turned down says so and stays", (await until(() => q(`/didn't work/.test(document.querySelector(".welcome .source .err")?.textContent ?? "")`))) && /fill in/i.test(await title()));
  await type("Comic Vine", "good");
  await c.clickText(".welcome .key button", "Save Comic Vine key");
  ok("one that's taken says what to do next", await until(() => q(`/Find on Comic Vine/.test(document.querySelector(".welcome .then")?.textContent ?? "")`)));
  await c.check("4 with a key");
  await type("Metron", "good");
  await flip("Read details inside your files");
  ok("reading the files' details is turned off", await until(async () => !(await inv("get_settings")).options.readFileDetails));
  await press("^Next");
  ok("a key left in its box is saved on the way", (await at(/last bits/i)) && keys.cv && keys.metron);
  await c.check("5 Updates and backups");
  await flip("Auto update");
  await flip("Auto add comics");
  ok("adding comics by itself is turned off", await until(async () => !(await inv("get_settings")).options.watchFolder));
  ok("so are updates", (await q(`localStorage.getItem("aion.autoUpdate")`)) === "0");
  // The smallest window: everything's still in reach.
  await c.size(960, 600);
  for (const [n, name] of [[1, "Your comics"], [2, "Your shelves"], [3, "Look and reading"], [4, "Book details"], [5, "Updates and backups"]]) {
    await c.clickText(".welcome li button", name);
    await c.check(`small ${n}`);
    ok(`nothing runs off the side at step ${n}`, await q(`(() => { const s = document.querySelector(".welcome .step"); return s.scrollWidth <= s.clientWidth + 1; })()`));
  }
  ok("all five steps fit down the side", await q(`(() => { const s = document.querySelector(".welcome aside"); return s.scrollHeight <= s.clientHeight + 1; })()`));
  await press("Start reading");
  ok("it ends on Home with the library", await until(() => q(`!document.querySelector(".welcome") && !!document.querySelector(".library .col")`)));
  ok("no type breaks the rules", c.problems() === 0);
}
ok("no errors", c.errors.length === 0, c.errors.join("\n"));
console.log(fails ? `${fails} FAILED` : "all passed");
c.ws.close();
process.exit(0);
