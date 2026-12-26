// An accessibility sweep of every screen, in both themes: unnamed buttons and fields, things that
// react to a click but can't be reached with the keyboard, pictures with no description, text
// below the contrast minimum, small click targets, where Tab goes and whether you can see it,
// dialog boxes keeping focus, the right-click menu from the keyboard, the reader shutting off the
// page behind it, and the layout at 200% zoom. Writes report.json and pictures to shots, and
// checks the things that must hold. Reaches no one.
import { writeFileSync } from "node:fs";
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
// In two halves that run side by side: "dark" walks every screen with Tab and at 200%, "light" does
// the light theme's contrast, then search, the boxes, the menu and the reader.
const PART = process.argv[2];
const OUT = S + `shots/a11y-${PART}/`;
const c = await connect(OUT);
await c.size(1400, 900);
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(300); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 9 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, .welcome"))`));
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await inv("set_library_root", { path: (S + "io-comics").replaceAll("/", "\\") });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8);
// Story arcs are a beta, off at first.
await inv("set_options", { options: { ...(await inv("get_settings")).options, storyArcs: true } });

const dc = (await inv("nav")).collections.find((x) => x.name === "DC").id;
const saga = (await inv("collection", { id: dc })).series.find((s) => s.name === "Saga");
const sb = (await inv("series", { id: saga.id })).sections.flatMap((x) => x.comics);
await inv("save_progress", { id: sb[0].id, page: 1, pageCount: 3 });
await inv("set_wanted", { series: null, book: sb[1].id, on: true });
const book = (b) => ({ id: b.id, seriesId: saga.id, label: b.label, read: false, currentPage: 0, numPages: 3 });
const ARC = {
  id: "50", name: "The Zoo", deck: "Everyone ends up at the zoo.", image: null, publisher: "Image",
  parts: [
    { part: 1, issueId: "1", series: "Saga", number: "1", name: "Chapter One", date: "2012-03-14", image: null, book: book(sb[0]) },
    { part: 2, issueId: "2", series: "Lying Cat", number: "1", name: null, date: "2012-04-11", image: null, book: null },
  ],
};
await c.intercept((cmd) => {
  if (cmd === "cv_arc") return { ok: true, body: ARC };
  if (cmd.startsWith("cv_") && cmd !== "cv_status") return { ok: false, body: "refused in test" };
  return null;
});

// Runs in the page: everything about what's on screen now.
const SCAN = `(() => {
  const vis = (e) => { const r = e.getBoundingClientRect(); const s = getComputedStyle(e); return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none" && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth; };
  const hiddenFromAT = (e) => !!e.closest('[aria-hidden="true"], [inert]');
  const desc = (e) => {
    const cls = [...e.classList].filter((k) => !k.startsWith("svelte-")).join(".");
    const t = (e.getAttribute("aria-label") || e.innerText || e.title || e.placeholder || "").trim().replace(/\\s+/g, " ").slice(0, 40);
    const up = e.parentElement ? [...e.parentElement.classList].filter((k) => !k.startsWith("svelte-")).join(".") : "";
    return e.tagName.toLowerCase() + (cls ? "." + cls : "") + (up ? " in ." + up : "") + (t ? ' "' + t + '"' : "");
  };
  const nameOf = (e) => {
    const lb = e.getAttribute("aria-labelledby");
    if (lb) return { name: lb.split(/\\s+/).map((id) => document.getElementById(id)?.textContent || "").join(" ").trim(), how: "labelledby" };
    const al = e.getAttribute("aria-label");
    if (al && al.trim()) return { name: al.trim(), how: "label" };
    if (["INPUT", "SELECT", "TEXTAREA"].includes(e.tagName)) {
      if (e.id) { const l = document.querySelector('label[for="' + CSS.escape(e.id) + '"]'); if (l && l.textContent.trim()) return { name: l.textContent.trim(), how: "label" }; }
      const l = e.closest("label"); if (l && l.textContent.trim()) return { name: l.textContent.trim(), how: "label" };
      if (["button", "submit"].includes(e.type) && e.value) return { name: e.value, how: "text" };
      if (e.title) return { name: e.title, how: "title" };
      if (e.placeholder) return { name: e.placeholder, how: "placeholder" };
      return { name: "", how: "" };
    }
    const t = (e.textContent || "").trim();
    if (t) return { name: t, how: "text" };
    const img = e.querySelector("img[alt]:not([alt=''])"); if (img) return { name: img.alt, how: "img" };
    if (e.title) return { name: e.title, how: "title" };
    return { name: "", how: "" };
  };
  const INTERACTIVE = 'button, a[href], input:not([type=hidden]), select, textarea, [role=button], [role=link], [role=tab], [role=menuitem], [role=menuitemradio], [role=checkbox], [role=switch], [role=option], [role=slider], [tabindex]:not([tabindex="-1"])';
  const all = [...document.querySelectorAll(INTERACTIVE)].filter((e) => vis(e) && !hiddenFromAT(e) && !e.disabled);
  const unnamed = [], weak = [], small = [];
  for (const e of all) {
    const n = nameOf(e);
    if (!n.name) unnamed.push(desc(e));
    else if (n.how === "title" || n.how === "placeholder") weak.push(desc(e) + " [" + n.how + " only]");
    const r = e.getBoundingClientRect();
    const inline = e.tagName === "A" && getComputedStyle(e).display === "inline";
    if (!inline && (r.width < 24 || r.height < 24)) small.push(desc(e) + " " + Math.round(r.width) + "x" + Math.round(r.height));
  }
  // Clicks Svelte listens for (it keeps them on the element as __click) on things the keyboard can't reach.
  const NATIVE = ["BUTTON", "A", "INPUT", "SELECT", "TEXTAREA", "LABEL", "SUMMARY", "OPTION"];
  const clickOnly = [];
  for (const e of document.querySelectorAll("*")) {
    if (!(e.__click || e.onclick || e.__pointerdown || e.__mousedown) || NATIVE.includes(e.tagName) || !vis(e)) continue;
    if (e.getAttribute("role") || e.tabIndex >= 0) continue;
    clickOnly.push(desc(e) + (e.__click || e.onclick ? "" : " [press]"));
  }
  const noAlt = [...document.querySelectorAll("img")].filter((i) => vis(i) && !i.hasAttribute("alt") && !hiddenFromAT(i)).map(desc);
  // Contrast of each piece of text against what's really behind it.
  const rgba = (s) => { const m = s.match(/[\\d.]+/g)?.map(Number) || [0, 0, 0, 0]; return { r: m[0], g: m[1], b: m[2], a: m[3] ?? 1 }; };
  const over = (f, b) => ({ r: f.r * f.a + b.r * (1 - f.a), g: f.g * f.a + b.g * (1 - f.a), b: f.b * f.a + b.b * (1 - f.a), a: 1 });
  const lum = (c) => { const ch = [c.r, c.g, c.b].map((v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }); return 0.2126 * ch[0] + 0.7152 * ch[1] + 0.0722 * ch[2]; };
  const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
  const behind = (e) => {
    const layers = [];
    for (let n = e; n; n = n.parentElement) {
      const s = getComputedStyle(n);
      if (s.backgroundImage !== "none" && !s.backgroundImage.startsWith("linear-gradient")) return null;
      const bg = rgba(s.backgroundColor);
      if (bg.a > 0) { layers.push(bg); if (bg.a >= 1) break; }
    }
    let b = { r: 0, g: 0, b: 0, a: 1 };
    const root = rgba(getComputedStyle(document.body).backgroundColor);
    if (root.a > 0) b = root;
    for (const l of layers.reverse()) b = over(l, b);
    return b;
  };
  const low = new Map();
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let t = walk.nextNode(); t; t = walk.nextNode()) {
    const e = t.parentElement;
    if (!t.textContent.trim() || !e || !vis(e) || hiddenFromAT(e) || e.closest("button:disabled, [aria-disabled=true], .ghost, svg")) continue;
    const s = getComputedStyle(e);
    let op = 1; for (let n = e; n; n = n.parentElement) op *= Number(getComputedStyle(n).opacity);
    const bg = behind(e); if (!bg) continue;
    const fg = rgba(s.color); fg.a *= op;
    const r = ratio(over(fg, bg), bg);
    const size = parseFloat(s.fontSize), bold = Number(s.fontWeight) >= 700;
    const need = size >= 24 || (size >= 18.66 && bold) ? 3 : 4.5;
    if (r < need) {
      const k = desc(e).replace(/ ".*/, "") + " " + s.color + " on rgb(" + [bg.r, bg.g, bg.b].map(Math.round) + ")";
      if (!low.has(k)) low.set(k, { where: k, ratio: Math.round(r * 100) / 100, need, size: s.fontSize, text: t.textContent.trim().slice(0, 30) });
    }
  }
  const landmarks = { lang: document.documentElement.lang, main: document.querySelectorAll("main, [role=main]").length, nav: document.querySelectorAll("nav, [role=navigation]").length, h1: [...document.querySelectorAll("h1")].filter(vis).map((h) => h.textContent.trim().slice(0, 30)) };
  const wide = document.documentElement.scrollWidth > innerWidth + 1 || [...document.querySelectorAll("main, .page")].some((m) => m.scrollWidth > m.clientWidth + 1 && getComputedStyle(m).overflowX !== "hidden");
  // What pokes past the edge of whatever scrolls sideways (its scroll bar's strip included).
  const scroller = [...document.querySelectorAll("main, .page")].find((m) => m.scrollWidth > m.clientWidth + 1);
  const edge = scroller ? scroller.getBoundingClientRect().left + scroller.clientWidth : innerWidth;
  const beyond = (e) => e.getBoundingClientRect().right > edge + 1;
  const past = wide ? [...(scroller ?? document).querySelectorAll("*")].filter((e) => beyond(e) && ![...e.children].some(beyond)).slice(0, 5).map((e) => desc(e) + " right " + Math.round(e.getBoundingClientRect().right) + " of " + Math.round(edge)) : [];
  return { unnamed, weak, small, clickOnly, noAlt, lowContrast: [...low.values()], landmarks, wide, past };
})()`;

// Where the focus is and whether it can be seen.
const FOCUS = `(() => {
  const e = document.activeElement;
  if (!e || e === document.body) return { at: "body" };
  const s = getComputedStyle(e), r = e.getBoundingClientRect();
  const cls = [...e.classList].filter((k) => !k.startsWith("svelte-")).join(".");
  const t = (e.getAttribute("aria-label") || e.innerText || e.title || e.placeholder || "").trim().replace(/\\s+/g, " ").slice(0, 30);
  // A window button wears its outline on the circle inside it.
  const c = getComputedStyle(e, "::before");
  const ring = (s.outlineStyle !== "none" && parseFloat(s.outlineWidth) > 0) || s.boxShadow !== "none" || (c.content !== "none" && c.outlineStyle !== "none" && parseFloat(c.outlineWidth) > 0 && parseFloat(c.width) > 0);
  const typing = ["INPUT", "TEXTAREA"].includes(e.tagName) || e.isContentEditable;
  const onScreen = r.width > 0 && r.height > 0 && r.bottom > 0 && r.top < innerHeight && r.right > 0 && r.left < innerWidth;
  return { at: e.tagName.toLowerCase() + (cls ? "." + cls : "") + (t ? ' "' + t + '"' : ""), ring, typing, onScreen, outline: s.outlineWidth + " " + s.outlineStyle, dialog: !!e.closest("[role=dialog]"), behind: !!e.closest(".shell") };
})()`;

async function tabWalk(n = 60) {
  await q(`document.activeElement?.blur(); window.focus(); window.__walked = new Set(); 1`);
  const seen = [];
  for (let i = 0; i < n; i++) {
    await c.key("Tab", "Tab", 9);
    await wait(60);
    // Back on something already visited: the rest would only repeat.
    if (await q(`(() => { const e = document.activeElement, w = window.__walked; if (!e || e === document.body) return false; if (w.has(e)) return true; w.add(e); return false; })()`)) break;
    let at = await q(FOCUS);
    // On a busy PC the outline can be drawn a moment late.
    for (let k = 0; k < 10 && at.at !== "body" && !at.ring && !at.typing; k++) { await wait(100); at = await q(FOCUS); }
    seen.push(at);
  }
  return seen;
}

const report = { pages: {}, dialogs: {}, reader: {} };
const pages = [
  ["home", { name: "home" }],
  ["library", { name: "collection", id: dc }],
  ["series", { name: "series", id: saga.id }],
  ["want to read", { name: "wanted" }],
  ["stats", { name: "stats" }],
  ["settings", { name: "settings" }],
  ["files", { name: "files" }],
  ["story arc", { name: "people", kind: "arc", value: "The Zoo" }],
];
const top = async () => { await q(`document.querySelectorAll("*").forEach((e) => { if (e.scrollTop) e.scrollTop = 0; }); 1`); await wait(300); };
{
  const theme = PART;
  await c.reload(`localStorage.setItem("aion.theme", "${theme}")`);
  for (const [name, route] of pages) {
    await q(`window.__aionNav.nav.go(${JSON.stringify(route)}); 1`);
    await wait(2000);
    await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 895 });
    await top();
    const found = await q(SCAN);
    const r = (report.pages[name] ??= {});
    r[theme] = theme === "dark" ? found : { lowContrast: found.lowContrast };
    if (theme === "dark") {
      r.tab = await tabWalk();
      await c.size(700, 450);
      await wait(800);
      await top();
      const z = await q(SCAN);
      r.zoom200 = z.wide;
      r.zoomPast = z.past;
      await c.shot(`${name} 200pct`);
      await c.size(1400, 900);
      await wait(500);
    }
    console.log(`  ${theme} ${name}: ${found.unnamed?.length ?? "-"} unnamed, ${found.clickOnly?.length ?? "-"} click-only, ${found.lowContrast.length} low contrast`);
  }
}

if (PART === "light") {
// Search (Ctrl+K).
await c.reload(`localStorage.setItem("aion.theme", "dark")`);
await c.key("k", "KeyK", 75, 2);
await wait(800);
report.search = { focusOnOpen: await q(FOCUS), scan: await q(SCAN) };
await c.key("Escape", "Escape", 27);
await wait(400);

// Dialog boxes: focus goes in, stays in, and comes back out to where it was.
await q(`window.__aionNav.nav.go({ name: "series", id: ${saga.id} }); 1`);
await until(() => q(`!!document.querySelector('[data-book]')`), 10000);
await wait(800);
for (const [name, open] of [
  ["edit details", `window.__aionNav.sheets.editing = ${sb[0].id}`],
  ["find on comic vine", `window.__aionNav.sheets.matching = { seriesId: ${saga.id}, isManga: false, name: "Saga" }`],
]) {
  await q(`document.querySelector("[data-book]")?.focus(); 1`);
  const before = await q(FOCUS);
  await q(`${open}; 1`);
  await wait(900);
  const first = await q(FOCUS);
  const walk = [];
  for (let i = 0; i < 25; i++) { await c.key("Tab", "Tab", 9); await wait(80); walk.push(await q(FOCUS)); }
  const box = await q(`(() => { const d = document.querySelector("[role=dialog]"); return d ? { modal: d.getAttribute("aria-modal"), label: d.getAttribute("aria-label") || d.getAttribute("aria-labelledby") } : null; })()`);
  const scan = await q(SCAN);
  await c.key("Escape", "Escape", 27);
  await wait(600);
  report.dialogs[name] = { box, before: before.at, first, leftTheBox: walk.filter((f) => !f.dialog).map((f) => f.at), noRing: walk.filter((f) => f.dialog && !f.ring && !f.typing).map((f) => f.at), after: (await q(FOCUS)).at, unnamed: scan.unnamed, weak: scan.weak, lowContrast: scan.lowContrast };
}

// The right-click menu, from the keyboard.
await until(() => q(`(() => { document.querySelector("[data-book]")?.focus(); return !!document.activeElement?.closest("[data-book]"); })()`), 10000);
const opener = (await q(FOCUS)).at;
const inMenu = `!!document.activeElement?.closest(".menu")`;
await c.key("ContextMenu", "ContextMenu", 93);
await until(() => q(inMenu), 5000);
await wait(300);
report.menu = { opener, byKey: await q(`!!document.querySelector(".menu")`), focus: await q(FOCUS), focusInMenu: await q(inMenu), roles: await q(`[...document.querySelectorAll(".menu [role], .menu")].slice(0, 4).map((e) => e.getAttribute("role"))`) };
await c.key("ArrowDown", "ArrowDown", 40);
await wait(150);
report.menu.afterArrow = await q(FOCUS);
report.menu.arrowInMenu = await q(inMenu);
await c.key("Escape", "Escape", 27);
await wait(300);
report.menu.afterEscape = (await q(FOCUS)).at;

// The reader.
await q(`window.__aionNav.openReader(${sb[0].id}); 1`);
await until(() => q(`!!document.querySelector(".reader img")`), 15000);
await wait(1500);
await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 700, y: 450 });
report.reader.scan = await q(SCAN);
report.reader.tab = await tabWalk(30);
await c.shot("reader");
await c.key("Escape", "Escape", 27);
}

writeFileSync(OUT + "report.json", JSON.stringify(report, null, 1));

let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
for (const [name, p] of Object.entries(report.pages)) {
  if (PART === "light") { ok(`${name}: text contrast, light`, !p.light.lowContrast.length, JSON.stringify(p.light.lowContrast)); continue; }
  ok(`${name}: every button and field has a name`, !p.dark.unnamed.length, p.dark.unnamed.join(" ;; "));
  ok(`${name}: nothing only works with a mouse`, !p.dark.clickOnly.length, p.dark.clickOnly.join(" ;; "));
  ok(`${name}: every picture is described`, !p.dark.noAlt.length, p.dark.noAlt.join(" ;; "));
  ok(`${name}: text contrast, dark`, !p.dark.lowContrast.length, JSON.stringify(p.dark.lowContrast));
  const unseen = p.tab.filter((f) => f.at !== "body" && !f.ring && !f.typing);
  ok(`${name}: you can see where Tab is`, !unseen.length, unseen.map((f) => `${f.at} [${f.outline}]`).join(" ;; "));
  ok(`${name}: no sideways scrolling at 200%`, !p.zoom200, (p.zoomPast ?? []).join(" ;; "));
}
for (const [name, d] of Object.entries(report.dialogs)) {
  ok(`${name} box: takes the focus`, d.first.dialog, d.first.at);
  ok(`${name} box: Tab stays inside`, !d.leftTheBox.length, d.leftTheBox.slice(0, 3).join(" ;; "));
  ok(`${name} box: gives the focus back`, d.after === d.before, d.after);
}
if (PART === "light") {
ok("menu: opens from the keyboard onto its first item", report.menu.byKey && report.menu.focusInMenu && report.menu.roles[0] === "menu", report.menu.focus.at);
ok("menu: arrow keys move through it", report.menu.afterArrow.at !== report.menu.focus.at && report.menu.arrowInMenu, report.menu.afterArrow.at);
ok("menu: Escape gives the focus back", report.menu.afterEscape === report.menu.opener, report.menu.afterEscape);
const behind = report.reader.tab.filter((f) => f.behind);
ok("reader: Tab stays on the reader, not the page behind it", !behind.length, behind.slice(0, 4).map((f) => f.at).join(" ;; "));
}
console.log(fails ? `${fails} FAILED` : "all passed");
console.log("errors:", c.errors.length, JSON.stringify(c.errors.slice(0, 3)));
c.ws.close();
process.exit(0);
