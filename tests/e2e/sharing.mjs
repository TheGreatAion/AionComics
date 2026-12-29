// Closing the window while another device can read: the note the first time, the icon by the clock
// and its menu, staying awake, and closing for good. Shares with this PC only (AION_REMOTE_LOCAL).
//   first   the note, coming back, the switches, and stopping with the window closed
//   quit    a later start: closing hides it with no note, and Quit ends it
//   instead the note's own Quit
//   off     not sharing: closing ends it, as ever
import { execFileSync } from "node:child_process";
import { request } from "node:https";
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
const [EXE, part] = process.argv.slice(2);
const c = await connect(S + "shots/sharing/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, cond ? "" : JSON.stringify(extra)); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
async function until(fn, ms = 10000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(100); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 2 * 60e3).unref();
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }

const tray = (pick = "") => execFileSync("pwsh", ["-NoProfile", "-File", new URL("fixtures/tray.ps1", import.meta.url).pathname.slice(1).replaceAll("%20", " "), "-Exe", EXE, ...(pick ? ["-Pick", pick] : [])], { encoding: "utf8" }).trim();
const running = () => execFileSync("pwsh", ["-NoProfile", "-Command", `@(Get-CimInstance Win32_Process | Where-Object ExecutablePath -eq '${EXE}').Count`], { encoding: "utf8" }).trim() !== "0";
const ended = () => until(() => !running(), 15000);
const close = () => c.ev(`window.__TAURI_INTERNALS__.invoke("plugin:window|close", { label: "main" }).then(() => 1, String)`);
const shown = () => inv("plugin:window|is_visible", { label: "main" });
// (connect() has pages pretend to be in front, which also hides whether they can be seen.)
await c.send("Emulation.setFocusEmulationEnabled", { enabled: false });
const page = () => c.ev("document.visibilityState");
const NOTE = `document.querySelector('[role=dialog][aria-label="Still sharing"]')`;
const note = () => c.ev(`!!${NOTE}`);
const answers = (url) => new Promise((r) => { const q = request(url, { rejectUnauthorized: false, timeout: 4000 }, (a) => { a.resume(); r(a.statusCode); }); q.on("error", () => r(0)); q.on("timeout", () => q.destroy()); q.end(); });
const share = async () => { const s = await inv("set_remote", { on: true, address: "127.0.0.1" }); if (!s.on) throw Error("sharing didn't start: " + JSON.stringify(s)); return s.url; };
const end = () => { console.log(fails ? `${fails} FAILED` : "all passed"); process.exit(0); };

if (part === "off") {
  ok("no icon while not sharing", tray() === "gone");
  void close();  // it's gone before it can answer
  ok("not sharing: closing ends AionComics", await ended());
  end();
}
if (part === "first") {
  await inv("set_library_root", { path: (S + "io-comics").replaceAll("/", "\\") });
  await until(async () => (await inv("get_settings")).lastScan?.comics === 8, 60000);
}
await c.reload();
const url = await share();
ok("sharing puts the icon by the clock", await until(() => tray() === "shown", 5000));

if (part === "quit") {
  await close();
  ok("closing hides it, with no note a second time", (await until(async () => !(await shown()))) && !(await note()));
  ok("the library still answers", (await answers(url)) > 0);
  const lines = tray("Quit");
  ok("the menu has its three lines", lines === "Open AionComics|Stop sharing|Quit", lines);
  ok("Quit ends AionComics", await ended());
  end();
}

await close();
ok("the first time, a note", await until(note));
ok("and the window stays meanwhile", (await shown()) === true);
if (part === "instead") {
  await wait(500);
  await c.clickText("[role=dialog] button", "Quit instead");
  ok("Quit instead ends AionComics", await ended());
  end();
}
await c.check("1 the note");
await c.ev(`window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", cancelable: true })); 1`);
ok("Escape keeps the window open", (await until(async () => !(await note()))) && (await shown()) === true && (await answers(url)) > 0);
await c.ev(`window.__aionNav.sheets.closing = true; 1`);
await until(note);
await c.clickText("[role=dialog] button", "Got it");
ok("Got it hides the window", await until(async () => (await shown()) === false));
ok("the page knows it's out of sight", await until(async () => (await page()) === "hidden"));
ok("the library still answers", (await answers(url)) > 0);
tray("click");
ok("a click on the icon brings it back", await until(async () => (await shown()) === true && (await page()) === "visible"));
ok("with the note gone", !(await note()));
await close();
ok("closing again hides it at once", (await until(async () => (await shown()) === false)) && !(await note()));
tray("Open AionComics");
ok("Open in the menu brings it back", await until(async () => (await shown()) === true && (await page()) === "visible"));

await inv("plugin:window|toggle_maximize", { label: "main" });
await until(() => inv("plugin:window|is_maximized", { label: "main" }));
await close();
await until(async () => (await shown()) === false);
tray("click");
await until(async () => (await shown()) === true);
ok("a maximized window comes back maximized", (await inv("plugin:window|is_maximized", { label: "main" })) === true);
await inv("plugin:window|toggle_maximize", { label: "main" });

await c.ev(`window.__aionNav.nav.go({ name: "settings" }); 1`);
await until(async () => (await c.clickText(".list button", "Other devices")) === "ok");
const AWAKE = `document.querySelector('[role=switch][aria-label="Keep this PC awake while sharing"]')`;
await until(() => c.ev(`!!${AWAKE}`));
ok("staying awake starts off", (await inv("get_settings")).options.remoteAwake === false);
await c.ev(`${AWAKE}.click(); 1`);
ok("and is kept once it's on", await until(async () => (await inv("get_settings")).options.remoteAwake === true));
await c.check("2 settings");

tray("Stop sharing");
ok("Stop sharing with the window open only stops it", (await until(async () => !(await inv("remote_status")).on)) && (await shown()) === true && (await answers(url)) === 0);
ok("and takes the icon away", await until(() => tray() === "gone", 5000));
const again = await share();
ok("sharing again brings it back", (await until(() => tray() === "shown", 5000)) && (await answers(again)) > 0);
await close();
await until(async () => (await shown()) === false);
tray("Stop sharing");
ok("Stop sharing with the window closed ends AionComics", await ended());
end();
