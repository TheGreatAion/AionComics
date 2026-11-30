// Two AionComics windows on one library: window A copies a big book while window B adds another.
// B waits its turn with a notice, then its book goes in, and both windows end up showing it done.
import { wait } from "./cdp.mjs";
import { spawn } from "node:child_process";
import { existsSync, readdirSync, statSync, writeFileSync, mkdirSync } from "node:fs";
import { WORK as S, HOME, mine } from "./env.mjs";
const ROOT = S + "io-comics";
const DL = S + "io-downloads";
const EXE = process.argv[2];
const win = (p) => p.replaceAll("/", "\\");
const OUT = S + "twoshots/";
mkdirSync(OUT, { recursive: true });
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 6 * 60e3).unref();
async function until(fn, ms = 30000, step = 300) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(step); } return null; }

// A page of the shared web view, by target id.
async function attach(t) {
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  let id = 0;
  const pending = new Map();
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && pending.has(d.id)) { pending.get(d.id)(d); pending.delete(d.id); } };
  await new Promise((r) => (ws.onopen = r));
  const send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
  const ev = async (expression) => { const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }); return r.result?.exceptionDetails ? "THROWN " + JSON.stringify(r.result.exceptionDetails).slice(0, 300) : r.result?.result?.value; };
  await send("Emulation.setDeviceMetricsOverride", { width: 1300, height: 860, deviceScaleFactor: 1, mobile: false });
  const shot = async (name) => writeFileSync(OUT + name + ".png", Buffer.from((await send("Page.captureScreenshot", { format: "png" })).result.data, "base64"));
  const inv = (cmd, args = {}) => ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
  return { ws, ev, shot, inv, id: t.id };
}
const pages = async () => (await (await fetch("http://127.0.0.1:9333/json")).json()).filter((t) => t.type === "page" && /tauri\.localhost/.test(t.url));
await until(async () => { try { return (await pages()).length >= 1; } catch { return false; } });
const A = await attach((await pages())[0]);
await until(() => A.ev(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`));
await wait(1500);
await A.inv("set_library_root", { path: win(ROOT) });
await until(async () => (await A.inv("get_settings")).lastScan?.comics === 8);
await A.ev(`location.reload(); 1`);
await wait(2500);

// Window B: the same exe on the same library (its own process, same web view folder).
const env = { ...process.env, AION_TEST_HOME: win(HOME), AION_MULTI_INSTANCE: "1", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=9333", WEBVIEW2_USER_DATA_FOLDER: win(HOME) + "\\webview" };
spawn(EXE, [], { env, detached: true, stdio: "ignore" }).unref();
const bt = await until(async () => (await pages()).find((t) => t.id !== A.id), 30000);
ok("a second window opened", !!bt);
const B = await attach(bt);
await until(() => B.ev(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header"))`));
await wait(2500);
await until(() => B.ev(`!!window.__aionFiles`), 10000);
const nav = await B.inv("nav");
const dc = nav.collections.find((x) => x.name === "DC").id;
const dcView = await B.inv("collection", { id: dc });
const saga = dcView.series.find((s) => s.name === "Saga").id;

// A copies a big book (600 MB) into Saga.
const big = await A.inv("plan_add", { paths: [win(`${DL}/big/Saga 010.cbz`)], seriesId: saga, collectionId: null, name: null, plan: null, regroup: null });
const jobA = await A.inv("queue_add", { plan: big.id, choices: { clashes: {}, fixes: [], moveOriginals: false }, title: "1 to Saga" });
await until(() => existsSync(`${ROOT}/DC/Saga/Saga 010.cbz.aion-part`), 20000, 50);
ok("window A is copying", existsSync(`${ROOT}/DC/Saga/Saga 010.cbz.aion-part`));

// Meanwhile B adds a small one: it waits its turn, and says so.
const small = await B.inv("plan_add", { paths: [win(`${DL}/extra/Saga 005.cbz`)], seriesId: saga, collectionId: null, name: null, plan: null, regroup: null });
const jobB = await B.inv("queue_add", { plan: small.id, choices: { clashes: {}, fixes: [], moveOriginals: false }, title: "1 to Saga" });
const toast = await until(() => B.ev(`!!document.querySelector('.toast[role="status"]') && document.querySelector('.toast[role="status"]').innerText.includes("other AionComics window")`), 15000);
ok("window B says it's waiting for the other window", !!toast);
await B.shot("W1 window B waiting");
const bWhile = (await B.inv("jobs_list")).find((j) => j.id === jobB);
ok("B's job waits, not started", bWhile?.state === "waiting" && !existsSync(`${ROOT}/DC/Saga/Saga 005.cbz`), JSON.stringify(bWhile && { state: bWhile.state, note: bWhile.note }));

// Both finish, one after the other, and nothing is left half-done.
const doneA = await until(async () => { const j = (await A.inv("jobs_list")).find((x) => x.id === jobA); return j?.state === "done" ? j : null; }, 120000);
ok("A's big book went in whole", !!doneA && existsSync(`${ROOT}/DC/Saga/Saga 010.cbz`) && statSync(`${ROOT}/DC/Saga/Saga 010.cbz`).size === statSync(`${DL}/big/Saga 010.cbz`).size);
const doneB = await until(async () => { const j = (await B.inv("jobs_list")).find((x) => x.id === jobB); return j?.state === "done" ? j : null; }, 60000);
ok("then B's book went in", !!doneB && existsSync(`${ROOT}/DC/Saga/Saga 005.cbz`));
ok("no half-copied files left", !readdirSync(`${ROOT}/DC/Saga`).some((f) => f.endsWith(".aion-part")), readdirSync(`${ROOT}/DC/Saga`).join(", "));
// What each window shows, a little after (with nothing done to them).
await wait(8000);
const shownB = await B.ev(`JSON.stringify(window.__aionFiles.jobs.map((j) => [j.id, j.state, j.note]))`);
const toastB = await B.ev(`!!document.querySelector('.toast[role="status"]')`);
ok("window B's notice is gone", !toastB);
ok("window B shows its job done", JSON.parse(shownB).some(([id, st]) => id === jobB && st === "done"), shownB);
const shownA = await A.ev(`JSON.stringify(window.__aionFiles.jobs.map((j) => [j.id, j.state, j.note]))`);
ok("window A shows both jobs done", JSON.parse(shownA).filter(([id, st]) => [jobA, jobB].includes(id) && st === "done").length === 2, shownA);
await B.shot("W2 window B after");
await A.shot("W3 window A after");
console.log(fails ? `${fails} FAILED` : "all passed");
A.ws.close();
B.ws.close();
process.exit(0);
