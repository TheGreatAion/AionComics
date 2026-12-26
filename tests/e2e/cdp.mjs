// Shared bits for driving the test copy over its debug port.
import { writeFileSync, mkdirSync } from "node:fs";
import { PORT } from "./env.mjs";
export const wait = (ms) => new Promise((r) => setTimeout(r, ms));
// Waits for the app's first screen (Welcome on a new home, which has no <main>). A drive that stalls
// can hold it up for most of a minute; going on without it only fails later, somewhere else.
export async function opened(ev, ready = "true") {
  for (const end = Date.now() + 90e3; Date.now() < end; await wait(100))
    if ((await ev(`${ready} && !!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome"))`)) === true) return;
  throw Error("The app didn't show its first screen within 90 seconds");
}
export async function connect(outDir, port = PORT) {
  mkdirSync(outDir, { recursive: true });
  let t, seen;
  for (const end = Date.now() + 180e3; !t && Date.now() < end; ) {
    try { seen = await (await fetch("http://127.0.0.1:" + port + "/json")).json(); t = seen.find((t) => t.type === "page" && /tauri\.localhost/.test(t.url)); } catch {}
    if (!t) await wait(250);
  }
  if (!t) throw Error("The app's page didn't open within 3 minutes. " + (seen ? "Its web view had: " + (seen.map((t) => t.type + " " + t.url).join(", ") || "no pages") : "Its web view never answered"));
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  let id = 0;
  const pending = new Map();
  const errors = [];
  const listeners = [];
  ws.onmessage = (m) => {
    const d = JSON.parse(m.data);
    if (d.method === "Runtime.exceptionThrown") errors.push(d.params.exceptionDetails.exception?.description || d.params.exceptionDetails.text);
    for (const l of listeners) l(d);
    if (d.id && pending.has(d.id)) { pending.get(d.id)(d); pending.delete(d.id); }
  };
  await new Promise((r) => (ws.onopen = r));
  const send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
  await send("Runtime.enable");
  await send("Page.enable");
  // Another test's window opening takes the focus, and the app closes its menus when it loses it.
  await send("Emulation.setFocusEmulationEnabled", { enabled: true });
  const ev = async (expression) => {
    const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.result?.exceptionDetails) return "THROWN " + JSON.stringify(r.result.exceptionDetails).slice(0, 400);
    return r.result?.result?.value;
  };
  // Reloads and waits for the new page. The old one still answers for a moment, so it's marked first.
  const reload = async (first = "") => {
    await ev(`${first}; window.__old = 1; location.reload(); 1`);
    await opened(ev, `!window.__old && !!window.__aionNav`);
    // The page starts listening for drops, file jobs and updates a little after it draws.
    await wait(500);
  };
  await opened(ev);
  const key = async (k, code, vk, modifiers = 0) => {
    await send("Input.dispatchKeyEvent", { type: "keyDown", key: k, code, windowsVirtualKeyCode: vk, modifiers });
    await send("Input.dispatchKeyEvent", { type: "keyUp", key: k, code, windowsVirtualKeyCode: vk, modifiers });
  };
  const shot = async (name) => writeFileSync(outDir + name + ".png", Buffer.from((await send("Page.captureScreenshot", { format: "png" })).result.data, "base64"));
  const size = (width, height) => send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
  const clickText = (sel, re) => ev(`(() => { const b = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => new RegExp(${JSON.stringify(re)}, "i").test((x.textContent + " " + (x.getAttribute("aria-label") || "") + " " + (x.title || "")).trim())); if (!b) return "missing"; b.click(); return "ok"; })()`);
  // Type that breaks the rules: typewriter font outside codes, under 12px, thinner than 400, or cut off.
  const audit = `(() => {
    const bad = { mono: [], tiny: [], thin: [], cut: [] };
    const allowed = (e) => e.closest("kbd, .code, .url, .key, .hint, input");
    const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (w.nextNode()) {
      const text = w.currentNode.textContent.trim();
      if (!text) continue;
      const e = w.currentNode.parentElement;
      if (!e || ["SCRIPT", "STYLE"].includes(e.tagName) || e.closest("svg")) continue;
      const r = e.getBoundingClientRect();
      if (!r.width || !r.height) continue;
      const s = getComputedStyle(e);
      if (s.visibility === "hidden") continue;
      const show = text.slice(0, 36) + " <" + (e.className?.toString?.().replace(/svelte-\\S+/g, "").trim() || e.tagName) + ">";
      if (s.fontFamily.includes("Geist Mono") && !allowed(e)) bad.mono.push(show);
      if (parseFloat(s.fontSize) < 12 && !e.closest(".tick")) bad.tiny.push(s.fontSize + " " + show);
      if (+s.fontWeight < 400) bad.thin.push(show);
      if (s.fontFamily.includes("Bebas") && +s.fontWeight >= 600) bad.thin.push("heavy Bebas " + show);
      if (e.scrollWidth > e.clientWidth + 1 && e.clientWidth > 0 && s.overflow !== "visible" && s.textOverflow !== "ellipsis") bad.cut.push(show);
    }
    for (const k in bad) bad[k] = [...new Set(bad[k])].slice(0, 12);
    return bad;
  })()`;
  let problems = 0;
  const check = async (name) => {
    await wait(700);
    await shot(name);
    const b = await ev(audit);
    const n = typeof b === "string" ? 1 : Object.values(b).flat().length;
    problems += n;
    console.log(name.padEnd(24), n ? JSON.stringify(b) : "type ok");
  };
  // Answers chosen app calls with made-up replies (fn returns {ok, body} or null to let it through).
  // Every call's name is logged in `calls`.
  const calls = [];
  const intercept = async (fn) => {
    await send("Fetch.enable", { patterns: [{ urlPattern: "*ipc.localhost*", requestStage: "Request" }] });
    const cors = [
      { name: "Access-Control-Allow-Origin", value: "*" },
      { name: "Access-Control-Allow-Headers", value: "*" },
      { name: "Access-Control-Allow-Methods", value: "*" },
      { name: "Access-Control-Expose-Headers", value: "Tauri-Response" },
    ];
    listeners.push(async (d) => {
      if (d.method !== "Fetch.requestPaused") return;
      const { requestId, request } = d.params;
      const cmd = decodeURIComponent(new URL(request.url).pathname.slice(1));
      if (request.method === "OPTIONS") return send("Fetch.fulfillRequest", { requestId, responseCode: 204, responseHeaders: cors });
      calls.push(cmd);
      let args = {};
      try { args = JSON.parse(request.postData ?? "{}"); } catch {}
      const r = await fn(cmd, args);
      if (!r) return send("Fetch.continueRequest", { requestId });
      send("Fetch.fulfillRequest", {
        requestId,
        responseCode: 200,
        responseHeaders: [...cors, { name: "Content-Type", value: "application/json" }, { name: "Tauri-Response", value: r.ok ? "ok" : "error" }],
        body: Buffer.from(JSON.stringify(r.body)).toString("base64"),
      });
    });
  };
  return { ws, send, ev, reload, key, shot, size, clickText, check, errors, listeners, intercept, calls, problems: () => problems };
}
