// The report dashboard: sign in, read reports, say where they stand and answer. Talks to /admin/api.

import { PATHS, OUTLINE } from "/admin/icons.js";

// ---------- what reports are ----------

const KINDS = {
  broke: { label: "Something broke", icon: "bug", family: "bug" },
  crash: { label: "Crash or freeze", icon: "crashed", family: "bug" },
  slow: { label: "Slow", icon: "clock", family: "bug" },
  pages: { label: "Pages look wrong", icon: "fitPage", family: "bug" },
  guided: { label: "Guided View", icon: "guided", family: "bug" },
  library: { label: "Library or files", icon: "folder", family: "bug" },
  details: { label: "Wrong details", icon: "tag", family: "bug" },
  hard: { label: "Hard to use", icon: "layout", family: "gripe" },
  bugs: { label: "It bugs me", icon: "frown", family: "gripe" },
  idea: { label: "An idea", icon: "idea", family: "idea" },
};
const kind = (k) => KINDS[k] ?? { label: "Report", icon: "bug", family: "bug" };
const FAMILIES = [
  { id: "bug", label: "Bugs", icon: "bug" },
  { id: "gripe", label: "What bugs them", icon: "frown" },
  { id: "idea", label: "Ideas", icon: "idea" },
];
// Where a report stands, as the maintainer says it (the app shows its own words).
const STATUS = {
  new: "Not started",
  looking: "Looking into it",
  waiting: "Waiting on them",
  thinking: "Thinking about it",
  planned: "Planned",
  fixed: "Fixed",
  released: "In an update",
  closed: "Closed",
  wontfix: "Won't change",
};
const OPEN = ["new", "looking", "waiting", "thinking", "planned"];
const DONE = ["fixed", "released", "closed", "wontfix"];
const ANSWERS = {
  happened: "What happened",
  expected: "What they expected",
  trying: "What they were trying to do",
  way: "What got in the way",
  change: "What they'd change",
  want: "The idea",
  why: "Why it would help",
};
const FACTS = [
  ["often", "How often"],
  ["sinceUpdate", "Since an update"],
  ["impact", "How much it gets in the way"],
  ["better", "Better before"],
  ["matters", "How much it matters"],
  ["where", "Where"],
  ["place", "Where they were"],
  ["book", "Book"],
];
const QUICK = [
  "Thanks for the report. I'm looking into it.",
  "Could you tell me the steps that lead to this?",
  "This is fixed and will be in the next update.",
];

// ---------- small helpers ----------

const $ = (sel, root = document) => root.querySelector(sel);
const esc = (v) =>
  String(v ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

function icon(name, size = 18, stroke = 1.5) {
  const d = PATHS[name] ?? "";
  const w = stroke * 1.5;
  const parts = (d.match(/[Mm][^Mm]*/g) ?? []).map((p) => {
    const fill = !OUTLINE.has(name) && /z\s*$/i.test(p.trim()) && !/a/i.test(p);
    return fill ? `<path d="${p}" fill="currentColor" stroke-width="${w * 0.6}"/>` : `<path d="${p}"/>`;
  });
  return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${parts.join("")}</svg>`;
}
const SUN = `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.25" stroke-linecap="round" aria-hidden="true"><circle cx="12" cy="12" r="4" fill="currentColor" stroke-width="1.35"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"/></svg>`;
const BELL = `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.25" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15z"/><path d="M10 21h4"/></svg>`;
const MOON = `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.25" stroke-linejoin="round" aria-hidden="true"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z" fill="currentColor" stroke-width="1.35"/></svg>`;

function ago(t) {
  if (!t) return "";
  const s = (Date.now() - t) / 1000;
  if (s < 60) return "Just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 2 * 86400) return "Yesterday";
  if (s < 7 * 86400) return `${Math.floor(s / 86400)} days ago`;
  return new Date(t).toLocaleDateString(undefined, { month: "short", day: "numeric", year: new Date(t).getFullYear() === new Date().getFullYear() ? undefined : "numeric" });
}
const stamp = (t) => new Date(t).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
const fileUrl = (id, name) => `/admin/api/reports/${id}/file/${encodeURIComponent(name)}`;
const isPic = (n) => /\.(png|jpe?g|gif|webp|bmp)$/i.test(n);
const isClip = (n) => /\.(webm|mp4|mov|mkv)$/i.test(n);
const isText = (n) => /\.(txt|log)$/i.test(n);
function statusClass(s) {
  if (s === "waiting") return "status you";
  if (DONE.includes(s)) return "status done";
  return "status";
}
const statusPill = (s) => `<span class="${statusClass(s)}">${s === "new" ? "" : '<i class="dot"></i>'}${esc(STATUS[s] ?? s)}</span>`;

async function api(path, opts = {}) {
  const res = await fetch(`/admin/api/${path}`, {
    method: opts.method ?? "GET",
    headers: opts.body ? { "Content-Type": "application/json" } : undefined,
    body: opts.body ? JSON.stringify(opts.body) : undefined,
    credentials: "same-origin",
  });
  const data = await res.json().catch(() => ({}));
  if (res.status === 401 && path !== "login") {
    state.signedIn = false;
    drawDoor();
    throw new Error("signed out");
  }
  if (!res.ok) throw new Error(data.error ?? `The report service answered ${res.status}.`);
  return data;
}

// ---------- state ----------

const state = {
  signedIn: false,
  reports: [],
  view: localStorage.getItem("aion.reportsView") ?? "open", // open | unread | waiting | done | all | a status
  family: "all",
  q: "",
  id: null,
  detail: null,
  loading: false,
  draft: { reply: "", status: null, version: "" },
  busy: false,
};

function shown() {
  const q = state.q.trim().toLowerCase();
  return state.reports.filter((r) => {
    if (state.family !== "all" && r.family !== state.family) return false;
    const v = state.view;
    if (v === "open" && !OPEN.includes(r.status)) return false;
    if (v === "unread" && !r.unread) return false;
    if (v === "done" && !DONE.includes(r.status)) return false;
    if (STATUS[v] && r.status !== v) return false;
    if (q && !`#${r.id} ${r.title} ${r.line} ${kind(r.kind).label} ${r.app ?? ""}`.toLowerCase().includes(q)) return false;
    return true;
  });
}
const count = (fn) => state.reports.filter(fn).length;

const HEADINGS = {
  open: "Open reports",
  unread: "New to you",
  done: "Done",
  all: "Every report",
  new: "Not started",
  looking: "Looking into it",
  waiting: "Waiting on them",
  thinking: "Thinking about it",
  planned: "Planned",
  fixed: "Fixed",
  released: "In an update",
  closed: "Closed",
  wontfix: "Won't change",
};

// ---------- signing in ----------

function drawDoor(why = "") {
  document.getElementById("app").innerHTML = `
    <div class="door">
      <form id="door" autocomplete="on">
        <div class="caption">AionComics</div>
        <h1>Reports</h1>
        <p>Bug reports, what bugs people and their ideas, sent from the app. Sign in with the report service's password.</p>
        <input class="field" id="pw" type="password" name="password" autocomplete="current-password" placeholder="Password" required />
        <div class="row">
          <span class="why" id="why">${esc(why)}</span>
          <button class="pill" type="submit">Sign in ${icon("arrowRight", 16)}</button>
        </div>
      </form>
    </div>`;
  const pw = $("#pw");
  pw.focus();
  $("#door").onsubmit = async (e) => {
    e.preventDefault();
    $("#why").textContent = "";
    try {
      await api("login", { method: "POST", body: { password: pw.value } });
      state.signedIn = true;
      start();
    } catch (err) {
      $("#why").textContent = err.message;
      pw.select();
    }
  };
}

// ---------- the page ----------

function drawShell() {
  document.getElementById("app").innerHTML = `
    <div class="shell">
      <aside class="side" id="side"></aside>
      <main>
        <header class="top" id="top"></header>
        <div class="split">
          <section class="list" id="list" aria-label="Reports"></section>
          <section id="detail" aria-live="polite"></section>
        </div>
      </main>
    </div>`;
}

function drawSide() {
  const nav = (id, label, ic, n, hot = false) =>
    `<button class="nav ${state.view === id ? "on" : ""}" data-view="${id}">${icon(ic, 18)}<span>${esc(label)}</span>${n ? `<b class="${hot ? "new" : ""}">${n}</b>` : ""}</button>`;
  const fam = (id, label, ic, n) =>
    `<button class="nav ${state.family === id ? "on" : ""}" data-family="${id}">${icon(ic, 18)}<span>${esc(label)}</span>${n ? `<b>${n}</b>` : ""}</button>`;
  const light = document.documentElement.dataset.theme === "light";
  $("#side").innerHTML = `
    <div class="brand">${icon("bug", 20)} AionComics <small>reports</small></div>
    <label class="findbar">${icon("search", 16)}<input id="q" type="search" placeholder="Find a report" value="${esc(state.q)}" /></label>
    <nav class="group">
      ${nav("unread", "New to you", "eye", count((r) => r.unread), true)}
      ${nav("open", "Open", "steps", count((r) => OPEN.includes(r.status)))}
      ${nav("waiting", "Waiting on them", "clock", count((r) => r.status === "waiting"))}
      ${nav("done", "Done", "check", count((r) => DONE.includes(r.status)))}
      ${nav("all", "Everything", "layout", state.reports.length)}
    </nav>
    <nav class="group">
      <div class="eyebrow">Kind</div>
      ${fam("all", "All kinds", "tag", 0)}
      ${FAMILIES.map((f) => fam(f.id, f.label, f.icon, count((r) => r.family === f.id))).join("")}
    </nav>
    <nav class="group">
      <div class="eyebrow">Where they stand</div>
      ${Object.keys(STATUS)
        .filter((s) => s !== "waiting")
        .map((s) => {
          const n = count((r) => r.status === s);
          return n ? nav(s, STATUS[s], s === "new" ? "send" : DONE.includes(s) ? "check" : "clock", n) : "";
        })
        .join("")}
    </nav>
    <div class="foot">
      <button class="link" id="out">Sign out</button>
      ${"Notification" in window && Notification.permission !== "granted" ? `<button class="ico" id="notify" title="${Notification.permission === "denied" ? "Alerts are blocked in this browser's site settings" : "Alert me about new reports and messages while this page is open"}" aria-label="Turn on alerts">${BELL}</button>` : ""}
      <button class="ico" id="theme" title="${light ? "Dark" : "Paper"} look" aria-label="Switch the look">${light ? MOON : SUN}</button>
    </div>`;
}

function drawTop() {
  const famLabel = state.family === "all" ? "" : FAMILIES.find((f) => f.id === state.family)?.label;
  const tally = (view, n, label) => `<button data-view="${view}"><b>${n}</b><span>${label}</span></button>`;
  $("#top").innerHTML = `
    <div class="caption">${famLabel ? esc(famLabel) : "AionComics"}</div>
    <h1>${esc(HEADINGS[state.view] ?? "Reports")}</h1>
    <div class="tally">
      ${tally("unread", count((r) => r.unread), "New to you")}
      ${tally("open", count((r) => OPEN.includes(r.status)), "Open")}
      ${tally("waiting", count((r) => r.status === "waiting"), "Waiting on them")}
      ${tally("done", count((r) => DONE.includes(r.status)), "Done")}
    </div>`;
}

function drawList() {
  const list = shown();
  const el = $("#list");
  if (!state.reports.length) {
    el.innerHTML = `<div class="empty"><h2>No reports yet</h2><p>Reports sent from the app show up here.</p></div>`;
    return;
  }
  if (!list.length) {
    el.innerHTML = `<div class="empty"><h2>Nothing here</h2><p>${state.q ? "No report matches that." : "No reports in this list."}</p></div>`;
    return;
  }
  el.innerHTML = list
    .map((r) => {
      const k = kind(r.kind);
      const pic = r.picture
        ? `<img src="${fileUrl(r.id, r.picture)}" alt="" loading="lazy" />`
        : icon(k.icon, 26);
      return `
      <button class="card ${r.id === state.id ? "on" : ""} ${r.unread ? "unread" : ""}" data-id="${r.id}">
        ${r.unread ? '<span class="caption small flag">New</span>' : ""}
        <span class="pic">${pic}</span>
        <span>
          <span class="t">${esc(r.title)}</span>
          <span class="line">${esc(r.line || k.label)}</span>
          <span class="meta">
            ${statusPill(r.status)}
            <span>#${r.id}</span>
            ${r.files ? `<span title="Files">${icon("clip", 13)} ${r.files}</span>` : ""}
            ${r.messages ? `<span title="Messages">${icon("send", 13)} ${r.messages}</span>` : ""}
            <span class="when">${esc(ago(r.updated))}</span>
          </span>
        </span>
      </button>`;
    })
    .join("");
}

// ---------- one report ----------

function track(r, family) {
  if (r.status === "closed" || r.status === "wontfix") return "";
  const steps =
    family === "bug"
      ? [["new", "Sent"], ["looking", "Looking into it"], ["fixed", "Fixed"], ["released", "In an update"]]
      : [["new", "Sent"], ["thinking", "Thinking about it"], ["planned", "Planned"], ["released", "In an update"]];
  const at = { new: 0, looking: 1, waiting: 1, thinking: 1, planned: 2, fixed: 2, released: 3 }[r.status] ?? 0;
  if (r.status === "waiting") steps[1] = ["waiting", "Waiting on them"];
  return `<div class="track">${steps
    .map(([, label], i) => {
      const cls = i < at ? "done" : i === at ? "now" : "";
      return `${i ? `<b class="${i <= at ? "done" : ""}"></b>` : ""}<span class="${cls}"><i></i>${esc(label)}</span>`;
    })
    .join("")}</div>`;
}

function cells(d) {
  const atts = d.body.attachments ?? [];
  if (!atts.length) return "";
  const out = atts.map((a, i) => {
    const url = fileUrl(d.id, a.name);
    const cap = `<div class="caption small">${esc(a.label || a.name)}</div>`;
    const note = a.note ? `<div class="note" title="${esc(a.note)}">${esc(a.note)}</div>` : "";
    let inner;
    if (a.kind === "panels" || /^panels.*\.json$/i.test(a.name)) inner = `<div class="boxes" data-panels="${esc(url)}">Loading…</div>`;
    else if (a.kind === "steps" || isText(a.name)) inner = `<div class="text" data-text="${esc(url)}">Loading…</div>`;
    else if (isPic(a.name)) inner = `<button class="view" data-zoom="${esc(url)}" aria-label="Show it bigger"><img src="${url}" alt="${esc(a.label)}" loading="lazy" /></button>`;
    else if (isClip(a.name)) inner = `<video src="${url}" controls preload="metadata"></video>`;
    else inner = `<a class="file" href="${url}" download="${esc(a.name)}">${icon("clip", 18)} ${esc(a.name)}</a>`;
    return { html: `${cap}${inner}${isPic(a.name) || isClip(a.name) ? note : ""}`, i };
  });
  const n = out.length;
  return `<div class="page">${out
    .map(({ html }, i) => `<div class="cell ${n === 1 || (n % 2 === 1 && i === n - 1) ? "wide" : ""}">${html}</div>`)
    .join("")}</div>`;
}

function conversation(d) {
  if (!d.messages.length) return `<p class="said">No messages yet. What you write below goes to them in the app.</p>`;
  return `<div class="talk">${d.messages
    .map((m) => {
      const team = m.from === "team";
      const files = (m.files ?? []).length && !d.cleared
        ? `<div class="files">${m.files.map((f) => `<a href="${fileUrl(d.id, f)}" target="_blank" rel="noopener">${icon("clip", 13)} ${esc(f)}</a>`).join("")}</div>`
        : "";
      return `<div class="say ${team ? "team" : ""}">
        <div class="who"><b>${team ? "You" : "They wrote"}</b> · ${esc(stamp(m.at))}</div>
        <div class="${team ? "narration" : "balloon"}">${esc(m.text)}</div>
        ${files}
      </div>`;
    })
    .join("")}</div>`;
}

function details(d) {
  const b = d.body;
  const blocks = [];
  if (b.system) {
    const s = b.system;
    const rows = [
      ["App", s.app ?? d.app],
      ["Windows", s.windows],
      ["Chip", s.arch],
      ["Memory", s.memoryGb ? `${s.memoryGb} GB` : null],
      ["Screen", s.screen],
      ["Window", s.window],
      ["Library", s.library ? `${s.library.libraries} libraries, ${s.library.series} series, ${s.library.books} books` : null],
    ].filter(([, v]) => v);
    blocks.push(`<div class="block"><div class="eyebrow">Their PC</div><div class="facts">${rows.map(([k, v]) => `<div><span>${k}</span><span>${esc(v)}</span></div>`).join("")}</div></div>`);
  }
  if (b.reader) {
    blocks.push(`<div class="block"><div class="eyebrow">Reader settings</div><div class="facts">${Object.entries(b.reader)
      .map(([k, v]) => `<div><span>${esc(k)}</span><span>${esc(v === true ? "On" : v === false ? "Off" : v)}</span></div>`)
      .join("")}</div></div>`);
  }
  if (b.guidedPanels) blocks.push(`<div class="block"><div class="eyebrow">Guided View's panels, page ${esc(b.guidedPanels.page + 1)}</div><pre class="code">${esc(JSON.stringify(b.guidedPanels.boxes, null, 1))}</pre></div>`);
  if (b.errors?.length) blocks.push(`<div class="block"><div class="eyebrow">Recent errors</div><pre class="code">${esc(b.errors.join("\n\n"))}</pre></div>`);
  if (!blocks.length) return "";
  return `<details class="more" ${b.errors?.length ? "open" : ""}><summary>${icon("chevronRight", 16)} Their PC, settings and errors</summary><div class="inner">${blocks.join("")}</div></details>`;
}

function drawDetail() {
  const el = $("#detail");
  if (!state.id) {
    el.innerHTML = `<div class="panel"><div class="caption">Pick a report</div><div class="head"><h2>Nothing open</h2><p class="said" style="margin-top:10px">Pick a report on the left to read it, see what came with it and answer.</p></div></div>`;
    return;
  }
  const d = state.detail;
  if (!d || d.id !== state.id) {
    el.innerHTML = `<div class="panel"><div class="caption">Report #${state.id}</div><div class="head"><h2>Opening…</h2></div></div>`;
    return;
  }
  const b = d.body;
  const k = kind(d.kind);
  const family = b.family ?? k.family;
  const answers = Object.entries(b.answers ?? {})
    .filter(([, v]) => String(v).trim())
    .sort(([x], [y]) => (Object.keys(ANSWERS).indexOf(x) + 1 || 99) - (Object.keys(ANSWERS).indexOf(y) + 1 || 99));
  const facts = FACTS.filter(([key]) => b[key]).map(([key, label]) => [label, b[key]]);
  if (b.lost) facts.unshift(["Lost or changed", "Something was lost or changed"]);
  const status = state.draft.status ?? d.status;
  el.innerHTML = `
    <article class="panel">
      <div class="caption">Report #${d.id}</div>
      <div class="tools">
        <button class="ico" data-act="mail" title="Copy as text" aria-label="Copy as text">${icon("steps", 18)}</button>
        <button class="ico" data-act="delete" title="Delete" aria-label="Delete">${icon("bin", 18)}</button>
      </div>
      <div class="head">
        <h2>${esc(d.title || "Untitled report")}</h2>
        <div class="sub">
          <span>${icon(k.icon, 15)} ${esc(k.label)}</span>
          ${d.app ? `<span>AionComics ${esc(d.app)}</span>` : ""}
          <span>Sent ${esc(stamp(d.created))}</span>
          ${d.version ? `<span>${icon("check", 15)} Fixed in ${esc(d.version)}</span>` : ""}
        </div>
        <div class="chips">
          ${statusPill(d.status)}
          ${b.email ? `<a class="chip strong" href="mailto:${esc(b.email)}">${icon("send", 13)} ${esc(b.email)}</a>` : `<span class="chip">Answers in the app only</span>`}
        </div>
      </div>
      ${track(d, family)}
      <div class="body">
        <div class="cols">
          <div class="block said-by">
            ${answers.length ? answers.map(([key, v]) => `<div class="block"><div class="eyebrow">${esc(ANSWERS[key] ?? key)}</div><p>${esc(v)}</p></div>`).join("") : `<p class="said">They didn't write anything beyond the title.</p>`}
            ${b.steps?.length ? `<div class="block"><div class="eyebrow">Steps</div><ol class="steps">${b.steps.map((s) => `<li>${esc(s)}</li>`).join("")}</ol></div>` : ""}
          </div>
          ${facts.length ? `<div class="block"><div class="eyebrow">About it</div><div class="facts">${facts.map(([k2, v]) => `<div><span>${esc(k2)}</span><span>${esc(v)}</span></div>`).join("")}</div></div>` : ""}
        </div>
        ${
          !b.attachments?.length
            ? ""
            : d.cleared
              ? `<div class="block"><div class="eyebrow">What came with it</div><p class="said">${b.attachments.length} ${b.attachments.length === 1 ? "file was" : "files were"} removed on ${esc(stamp(d.cleared))}, long after the report was done.</p></div>`
              : `<div class="block"><div class="eyebrow">What came with it</div>${cells(d)}</div>`
        }
        ${details(d)}
        <div class="block"><div class="eyebrow">Conversation</div>${conversation(d)}</div>
      </div>
      <form class="answer" id="answer">
        <div class="eyebrow">Where it stands</div>
        <div class="seg" role="radiogroup" aria-label="Where it stands">
          ${Object.entries(STATUS)
            .map(([s, label]) => `<button type="button" role="radio" aria-checked="${s === status}" class="${s === status ? "on" : ""}" data-status="${s}">${esc(label)}</button>`)
            .join("")}
        </div>
        <textarea class="field" id="reply" placeholder="Write to them. They see it in the app, under Help &amp; feedback.">${esc(state.draft.reply)}</textarea>
        <div class="row">
          <div class="chips" style="margin:0">${QUICK.map((t, i) => `<button type="button" class="chip" data-quick="${i}">${esc(t.split(/[.?]/)[0])}</button>`).join("")}</div>
        </div>
        <div class="row">
          <label class="version">Fixed in version <input class="field" id="version" placeholder="Like 1.4.0" value="${esc(state.draft.version)}" /></label>
          <span class="grow fine" id="said"></span>
          <button class="pill" type="submit" id="save">${icon("send", 16)} <span id="saveLabel">Send</span></button>
        </div>
      </form>
    </article>`;
  fillCells(d);
  updateSave();
}

function updateSave() {
  const d = state.detail;
  const btn = $("#save");
  if (!d || !btn) return;
  const reply = state.draft.reply.trim();
  const changed = (state.draft.status ?? d.status) !== d.status || state.draft.version.trim() !== (d.version ?? "");
  btn.disabled = state.busy || (!reply && !changed);
  $("#saveLabel").textContent = reply ? "Send reply" : "Save";
}

// Steps files and panel outlines, read once they're on the page.
async function fillCells(d) {
  for (const el of document.querySelectorAll("[data-text]")) {
    try {
      const text = await (await fetch(el.dataset.text)).text();
      const lines = text.split(/\r?\n/).map((l) => l.replace(/^\s*\d+[.)]\s*/, "").trim()).filter(Boolean);
      el.innerHTML = lines.length > 1 ? `<ol>${lines.map((l) => `<li>${esc(l)}</li>`).join("")}</ol>` : esc(text);
    } catch {
      el.textContent = "Couldn't open this file.";
    }
  }
  for (const el of document.querySelectorAll("[data-panels]")) {
    try {
      el.innerHTML = panelsSvg(await (await fetch(el.dataset.panels)).json());
    } catch {
      el.textContent = "Couldn't open the panels.";
    }
  }
  if (state.detail !== d) return;
}

function panelsSvg(p) {
  const aspect = p.aspect || 0.66;
  const W = 100 * aspect;
  const H = 100;
  const added = new Set((p.added ?? []).map((n) => n - 1));
  const shape = (b, attrs) =>
    b.poly?.length
      ? `<polygon points="${b.poly.map(([x, y]) => `${(x * W).toFixed(2)},${(y * H).toFixed(2)}`).join(" ")}" ${attrs}/>`
      : `<rect x="${(b.x * W).toFixed(2)}" y="${(b.y * H).toFixed(2)}" width="${(b.w * W).toFixed(2)}" height="${(b.h * H).toFixed(2)}" ${attrs}/>`;
  const found = (p.found ?? []).map((b) => shape(b, `fill="none" stroke="var(--text-3)" stroke-width=".6" stroke-dasharray="1.6 1.2"`)).join("");
  const right = (p.right ?? [])
    .map((b, i) => {
      const mine = added.has(i);
      const cx = (b.x + b.w / 2) * W;
      const cy = (b.y + b.h / 2) * H;
      return (
        shape(b, mine ? `fill="color-mix(in srgb, var(--mark) 14%, transparent)" stroke="var(--mark)" stroke-width="1" stroke-dasharray="2.2 1.4"` : `fill="none" stroke="var(--text)" stroke-width=".9"`) +
        `<text x="${cx.toFixed(2)}" y="${(cy + 2.4).toFixed(2)}" text-anchor="middle" font-size="7" font-family="var(--display)" fill="${mine ? "var(--mark)" : "var(--text-2)"}">${i + 1}</text>`
      );
    })
    .join("");
  const problems = p.problems?.length ? `<p><b>What was wrong:</b> ${esc(p.problems.join(", "))}</p>` : "";
  return `
    <svg viewBox="-2 -2 ${W + 4} ${H + 4}" role="img" aria-label="Panels on page ${esc(p.page)}">
      <rect x="0" y="0" width="${W}" height="${H}" fill="var(--bg)" stroke="var(--field-edge)" stroke-width=".5"/>
      ${found}${right}
    </svg>
    <div class="key">
      <span><i></i> Their panels (${(p.right ?? []).length})</span>
      <span><i class="mine"></i> Added or changed by them (${added.size})</span>
      <span><i class="was"></i> What Guided View found (${(p.found ?? []).length})</span>
      ${problems}
    </div>`;
}

function asText(d) {
  const b = d.body;
  const out = [`#${d.id} ${d.title}`, `${kind(d.kind).label} · AionComics ${d.app ?? "?"} · ${stamp(d.created)}`, ""];
  for (const [key, v] of Object.entries(b.answers ?? {})) out.push(`${ANSWERS[key] ?? key}:`, v, "");
  if (b.steps?.length) out.push("Steps:", ...b.steps.map((s, i) => `${i + 1}. ${s}`), "");
  for (const [key, label] of FACTS) if (b[key]) out.push(`${label}: ${b[key]}`);
  if (b.system) out.push("", JSON.stringify(b.system));
  if (b.errors?.length) out.push("", "Errors:", ...b.errors);
  return out.join("\n");
}

// ---------- boxes over the page ----------

function zoom(url) {
  const box = document.createElement("div");
  box.className = "scrim zoom";
  box.innerHTML = `<img src="${esc(url)}" alt="" />`;
  box.onclick = () => box.remove();
  document.body.append(box);
}

function confirmDelete(d) {
  const box = document.createElement("div");
  box.className = "scrim";
  box.innerHTML = `
    <div class="sheet" role="dialog" aria-modal="true" aria-labelledby="delTitle">
      <div class="caption">Delete</div>
      <h2 id="delTitle">Delete report #${d.id}?</h2>
      <p>${esc(d.title)}. Its files and the conversation go too, and the person who sent it can't see it anymore.</p>
      <div class="foot">
        <button class="link" data-no>Keep it</button>
        <button class="pill danger" data-yes>${icon("bin", 16)} Delete</button>
      </div>
    </div>`;
  const close = () => box.remove();
  box.onclick = (e) => e.target === box && close();
  box.querySelector("[data-no]").onclick = close;
  box.querySelector("[data-yes]").onclick = async () => {
    try {
      await api(`reports/${d.id}`, { method: "DELETE" });
      close();
      state.reports = state.reports.filter((r) => r.id !== d.id);
      go(null);
      drawAll();
      toast(`Report #${d.id} deleted`);
    } catch (err) {
      toast(err.message);
    }
  };
  document.body.append(box);
  box.querySelector("[data-no]").focus();
}

let toastTimer;
function toast(text) {
  document.querySelector(".toast")?.remove();
  const t = document.createElement("div");
  t.className = "toast";
  t.textContent = text;
  document.body.append(t);
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.remove(), 2600);
}

// ---------- moving around ----------

function go(id) {
  location.hash = id ? `#/report/${id}` : "#/";
}

async function route() {
  if (!state.signedIn || !$("#list")) return;
  const m = location.hash.match(/^#\/report\/(\d+)/);
  const id = m ? Number(m[1]) : null;
  if (id === state.id && state.detail?.id === id) return;
  state.id = id;
  state.draft = { reply: "", status: null, version: "" };
  drawList();
  drawDetail();
  if (!id) return;
  try {
    const d = await api(`reports/${id}`);
    if (state.id !== id) return;
    state.detail = d;
    state.draft.version = d.version ?? "";
    const row = state.reports.find((r) => r.id === id);
    if (row?.unread) {
      state.reports = state.reports.map((r) => (r.id === id ? { ...r, unread: false } : r));
      tell(null);
      drawSide();
      drawTop();
      drawList();
    }
    drawDetail();
    if (innerWidth <= 1180) $("#detail").scrollIntoView({ behavior: "smooth", block: "start" });
  } catch (err) {
    if (err.message !== "signed out") $("#detail").innerHTML = `<div class="panel"><div class="caption">Report #${id}</div><div class="head"><h2>Couldn't open it</h2><p class="said" style="margin-top:10px">${esc(err.message)}</p></div></div>`;
  }
}

async function save() {
  const d = state.detail;
  if (!d || state.busy) return;
  const body = { reply: state.draft.reply.trim() };
  if (state.draft.status && state.draft.status !== d.status) body.status = state.draft.status;
  if (state.draft.version.trim() !== (d.version ?? "")) body.version = state.draft.version.trim();
  state.busy = true;
  updateSave();
  try {
    const next = await api(`reports/${d.id}`, { method: "POST", body });
    state.detail = next;
    state.draft = { reply: "", status: null, version: next.version ?? "" };
    state.reports = state.reports.map((r) =>
      r.id === next.id ? { ...r, status: next.status, version: next.version, updated: next.updated, messages: next.messages.length, unread: false } : r,
    );
    state.reports.sort((a, b) => b.updated - a.updated);
    drawAll();
    toast(body.reply ? "Sent. They'll see it in the app." : "Saved");
  } catch (err) {
    if (err.message !== "signed out") toast(err.message);
  } finally {
    state.busy = false;
    updateSave();
  }
}

function drawAll() {
  drawSide();
  drawTop();
  drawList();
  drawDetail();
}

async function load() {
  const data = await api("reports");
  state.reports = data.reports;
}

// What's new since the last look: reports or messages not read. Said in the tab's title, and as
// an alert from the browser when that's switched on and the page isn't in front.
function tell(before) {
  const unread = state.reports.filter((r) => r.unread).length;
  document.title = unread ? `(${unread}) AionComics reports` : "AionComics reports";
  if (!before) return;
  const old = new Map(before.map((r) => [r.id, r]));
  const fresh = state.reports.filter((r) => r.unread && r.id !== state.id && (!old.has(r.id) || old.get(r.id).updated < r.updated));
  if (!fresh.length || !("Notification" in window) || Notification.permission !== "granted" || document.hasFocus()) return;
  const one = fresh.length === 1 ? fresh[0] : null;
  const alert = new Notification(one ? (old.has(one.id) ? `New message on #${one.id}` : `New report #${one.id}`) : `${fresh.length} reports have news`, {
    body: one ? one.title : fresh.slice(0, 3).map((r) => `#${r.id} ${r.title}`).join("\n"),
    tag: "aion-reports",
    icon: "/admin/icon.png",
  });
  alert.onclick = () => {
    focus();
    if (one) go(one.id);
    alert.close();
  };
}

async function refresh() {
  if (!state.signedIn) return;
  try {
    const before = state.reports;
    await load();
    tell(before);
    const key = (list) => JSON.stringify(list.map((r) => [r.id, r.updated, r.unread, r.status]));
    if (key(state.reports) === key(before)) return;
    drawSide();
    drawTop();
    drawList();
    // The open report changed (they answered): show it, unless a reply is being written.
    const open = state.reports.find((r) => r.id === state.id);
    const was = before.find((r) => r.id === state.id);
    if (open && was && open.updated > was.updated && document.activeElement?.id !== "reply") {
      state.detail = await api(`reports/${open.id}`);
      // Shown, so read.
      state.reports = state.reports.map((r) => (r.id === open.id ? { ...r, unread: false } : r));
      tell(null);
      drawSide();
      drawList();
      drawDetail();
    }
  } catch {}
}

function wire() {
  const app = document.getElementById("app");
  app.addEventListener("click", (e) => {
    const t = e.target.closest("button, a");
    if (!t) return;
    if (t.dataset.view) {
      state.view = t.dataset.view;
      localStorage.setItem("aion.reportsView", state.view);
      drawSide();
      drawTop();
      drawList();
    } else if (t.dataset.family) {
      state.family = t.dataset.family;
      drawSide();
      drawTop();
      drawList();
    } else if (t.dataset.id) {
      go(Number(t.dataset.id));
    } else if (t.dataset.status) {
      state.draft.status = t.dataset.status;
      for (const b of document.querySelectorAll("[data-status]")) {
        const on = b.dataset.status === t.dataset.status;
        b.classList.toggle("on", on);
        b.setAttribute("aria-checked", on);
      }
      updateSave();
    } else if (t.dataset.quick) {
      const box = $("#reply");
      box.value = (box.value.trim() ? box.value.trim() + "\n\n" : "") + QUICK[Number(t.dataset.quick)];
      state.draft.reply = box.value;
      box.focus();
      updateSave();
    } else if (t.dataset.zoom) {
      zoom(t.dataset.zoom);
    } else if (t.dataset.act === "delete") {
      confirmDelete(state.detail);
    } else if (t.dataset.act === "mail") {
      navigator.clipboard.writeText(asText(state.detail)).then(() => toast("Copied as text"));
    } else if (t.id === "out") {
      api("logout", { method: "POST" }).finally(() => {
        state.signedIn = false;
        drawDoor();
      });
    } else if (t.id === "notify") {
      Notification.requestPermission().then((p) => {
        drawSide();
        if (p === "granted") toast("Alerts are on while this page is open");
      });
    } else if (t.id === "theme") {
      const next = document.documentElement.dataset.theme === "light" ? "dark" : "light";
      document.documentElement.dataset.theme = next;
      localStorage.setItem("aion.reportsTheme", next);
      drawSide();
    }
  });
  app.addEventListener("input", (e) => {
    if (e.target.id === "q") {
      state.q = e.target.value;
      drawList();
    } else if (e.target.id === "reply") {
      state.draft.reply = e.target.value;
      updateSave();
    } else if (e.target.id === "version") {
      state.draft.version = e.target.value;
      updateSave();
    }
  });
  app.addEventListener("submit", (e) => {
    if (e.target.id !== "answer") return;
    e.preventDefault();
    save();
  });
  addEventListener("keydown", (e) => {
    const scrim = document.querySelector(".scrim");
    if (e.key === "Escape" && scrim) return scrim.remove();
    const typing = /^(INPUT|TEXTAREA)$/.test(document.activeElement?.tagName);
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && document.activeElement?.id === "reply") return save();
    if (typing || scrim || !state.signedIn) return;
    if (e.key === "/") {
      e.preventDefault();
      $("#q")?.focus();
    } else if (e.key === "j" || e.key === "k") {
      const list = shown();
      const at = list.findIndex((r) => r.id === state.id);
      const next = list[Math.max(0, Math.min(list.length - 1, at + (e.key === "j" ? 1 : -1)))];
      if (next) {
        go(next.id);
        document.querySelector(`[data-id="${next.id}"]`)?.scrollIntoView({ block: "nearest" });
      }
    } else if (e.key === "Escape" && state.id) go(null);
  });
  addEventListener("hashchange", route);
  setInterval(refresh, 30_000);
  document.addEventListener("visibilitychange", refresh);
}

async function start() {
  try {
    await load();
  } catch (err) {
    if (err.message !== "signed out") drawDoor(err.message);
    return;
  }
  state.signedIn = true;
  tell(null);
  drawShell();
  drawAll();
  route();
}

wire();
api("me")
  .then(() => start())
  .catch((err) => err.message !== "signed out" && drawDoor(err.message));
