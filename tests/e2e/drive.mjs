// The drive the comics are on going and coming back, with a made-up drive letter: the closed sign on
// Home and the other pages, a book held on the page it was left on, and everything carrying on by
// itself when the drive returns.
import { execFileSync } from "node:child_process";
import { copyFileSync, readdirSync, renameSync } from "node:fs";
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
const win = (p) => p.replaceAll("/", "\\").replace(/\\$/, "");
const c = await connect(S + "shots/drive/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, cond ? "" : JSON.stringify(extra)); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 15000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(100); } return null; }

// A free letter, standing for a drive that can be unplugged.
const used = execFileSync("powershell", ["-NoProfile", "-Command", "[IO.DriveInfo]::GetDrives().Name -join ''"]).toString();
const D = [..."WXYVUTSRQP"].find((l) => !used.includes(`${l}:`)) + ":";
const plug = () => execFileSync("subst", [D, win(S)]);
const unplug = () => { try { execFileSync("subst", [D, "/D"], { stdio: "ignore" }); } catch {} };
process.on("exit", unplug);
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 3 * 60e3).unref();

await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
plug();
await inv("set_library_root", { path: D + "\\io-comics" });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
const dc = (await inv("nav")).collections.find((x) => x.name === "DC").id;
const saga = (await inv("collection", { id: dc })).series.find((s) => s.name === "Saga").id;
const books = (await inv("series", { id: saga })).sections.flatMap((s) => s.comics);
const [book, fresh] = books.map((b) => b.id);
// Reading one of them, as far as its second page, and closing it.
await c.reload();
await q(`window.__aionNav.openReader(${book}); 1`);
await until(() => q(`!!document.querySelector(".reader img[data-page]")`));
await wait(600);
await c.key("ArrowRight", "ArrowRight", 39);
await wait(900);
await c.key("Escape", "Escape", 27);
await until(() => q(`window.__aionNav.reader.id === null`));
await until(() => q(`!!document.querySelector(".hero")`));
await wait(1500);

const sign = () => q(`document.querySelector("main .door:not(.back) .face")?.innerText ?? ""`);
const lit = () => q(`!document.querySelector(".door, .dark") && !document.documentElement.dataset.lights`);
const dark = () => q(`getComputedStyle(document.querySelector(".hero > .dark") ?? document.body).opacity`);
const nav = (r) => q(`window.__aionNav.nav.go(${JSON.stringify(r)}); 1`);
ok("nothing is hung up while the drive is there", await lit());

// 1. Home.
unplug();
const said = await until(async () => (await sign()).includes("Back soon") && sign(), 8000);
ok("Home hangs the sign when the drive goes", !!said);
ok("it names the drive", said?.includes(`Drive ${D} is unplugged`), said);
await wait(2200);
ok("the lights are out", (await dark()) === "0.8", await dark());
ok("every library's rack is dark", await q(`[...document.querySelectorAll(".racks .col")].every((p) => p.querySelector(".dark"))`));
ok("it's said aloud", (await q(`document.querySelector(".said").innerText`)).includes("unplugged"));
await c.check("1 Home closed");

// 2. The other pages.
await nav({ name: "collection", id: dc });
ok("a library has the small sign", !!(await until(async () => (await sign()).includes("Look around"))));
ok("its covers are dim", (await until(() => q(`(() => { const e = document.querySelector(".grid .cover, .features .cover, .headline .cover"); return e && getComputedStyle(e, "::after").opacity; })()`))) === "0.5");
await wait(3500);
await c.check("2 library closed");
const cover = await q(`(() => { const r = document.querySelector(".grid .cover, .features .cover").getBoundingClientRect(); return [r.x + r.width / 2, r.y + Math.min(60, r.height / 2)]; })()`);
await c.send("Input.dispatchMouseEvent", { type: "mousePressed", x: cover[0], y: cover[1], button: "left", clickCount: 1 });
ok("pressing a cover swings the sign", await until(() => q(`document.querySelector(".hang").getAnimations().some((a) => !(a instanceof CSSAnimation))`), 1000));
await c.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: cover[0], y: cover[1], button: "left", clickCount: 1 });
ok("and the series opens all the same", !!(await until(() => q(`window.__aionNav.nav.current.name === "series"`), 4000)));
await nav({ name: "series", id: saga });
ok("a series has the small sign", !!(await until(async () => (await sign()).includes("Look around"))));
ok("its covers are dim", await until(() => q(`(() => { const s = getComputedStyle(document.querySelector(".gallery .cover") ?? document.body, "::after"); return s.opacity === "0.5" && parseFloat(s.width) > 40; })()`)));
await wait(900);
await c.check("3 series closed");

// 3. Books.
const cliff = () => q(`document.querySelector(".reader .cliff")?.innerText ?? ""`);
const art = () => q(`document.querySelector(".cliff img.drawn")?.src ?? ""`);
await q(`window.__aionNav.openReader(${fresh}); 1`);
await until(art);
ok("a book never opened is held on its cover", (await cliff()).includes("this book opens by itself") && (await art()).includes("/cover/"), [await cliff(), await art()]);
await c.key("Escape", "Escape", 27);
ok("Esc goes back", !!(await until(() => q(`window.__aionNav.reader.id === null`))));
await q(`window.__aionNav.openReader(${book}); 1`);
await until(art);
ok("a book you're in is held on its page", (await cliff()).includes(`Plug in drive ${D} and page 2 opens by itself`) && (await art()).includes(`/held/${book}/1`), [await cliff(), await art()]);
ok("to be continued", /to be continued/i.test(await cliff()) && /meanwhile, the drive is unplugged/i.test(await cliff()));
await wait(500);
await c.check("4 To be continued");

// 4. Back again.
plug();
ok("the story goes on when the drive is back", !!(await until(async () => /then, suddenly/i.test(await cliff()), 6000)));
ok("the book opens where it was left", !!(await until(() => q(`!document.querySelector(".cliff") && !!document.querySelector('.reader img[data-page="1"]')?.naturalWidth`), 9000)));
await wait(400);
await c.check("5 page open");

// 5. The drive going while a book is open.
unplug();
await until(() => q(`!!window.__aionAway.now`), 6000);
ok("a page that's already here stays", await q(`!document.querySelector(".cliff")`));
await c.key("ArrowRight", "ArrowRight", 39);
await wait(300);
const turned = await q(`!!document.querySelector(".cliff") || !!document.querySelector('.reader img[data-page="2"]')?.naturalWidth`);
ok("the next page is either here or held", !!turned || !!(await until(() => q(`!!document.querySelector(".cliff")`), 5000)));
await c.key("Escape", "Escape", 27);
await until(() => q(`window.__aionNav.reader.id === null`));

// 6. Home again, turned over to Open and taken down.
await q(`window.__aionNav.nav.root({ name: "home" }); 1`);
await until(async () => (await sign()).includes("closed"));
// Another book put on it meanwhile, on some other PC.
const folder = S + "io-comics/DC/Saga/";
copyFileSync(folder + readdirSync(folder).find((f) => f.endsWith(".cbz")), folder + "Saga 099.cbz");
plug();
ok("the sign turns over to Open", !!(await until(() => q(`!!document.querySelector(".door.back .face.open")?.innerText.includes(${JSON.stringify(`Drive ${D} is back`)})`), 6000)));
await wait(1100);
await c.shot("6 Home opening");
ok("then it's taken down", !!(await until(lit, 6000)));
ok("a book added to it meanwhile is found", !!(await until(async () => (await inv("get_settings")).lastScan?.comics === 9)), (await inv("get_settings")).lastScan);
ok("with no warning left", (await q(`window.__aionNav.lib.notice`)) === "");

// 7. The drive's there, the folder isn't.
renameSync(S + "io-comics", S + "io-comics-moved");
try {
  await inv("drive_away", { look: true });
  ok("a folder that's gone is called that, not an unplugged drive", !!(await until(async () => /comics folder isn't/.test(await sign()), 8000)), await sign());
} finally {
  renameSync(S + "io-comics-moved", S + "io-comics");
}
ok("and it's noticed when it's back", !!(await until(lit, 12000)));

// 8. Without animations, and starting with the drive already gone.
await q(`localStorage.setItem("aion.motion", "off"); 1`);
unplug();
await until(() => q(`!!window.__aionAway.now`), 6000);
await c.reload();
ok("starting without the drive: closed from the start", !!(await until(async () => (await sign()).includes("Back soon"), 8000)));
ok("with no warning in the top bar as well", await q(`!document.querySelector('header button[aria-label="Library not found"]')`));
ok("nothing moves with animations off", await q(`document.getAnimations().filter((a) => a.effect?.target?.closest?.(".door, .dark")).length === 0`));
plug();
ok("and the lights are on at once", !!(await until(lit, 6000)));
ok("no errors", c.errors.length === 0, c.errors);
ok("type is right", c.problems() === 0);
console.log(fails ? `${fails} failed` : "all passed");
process.exit(fails ? 1 : 0);
