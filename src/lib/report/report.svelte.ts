// Reports of bugs and of what bugs you: the draft being written, the tools that add to it (a
// screenshot, pointing at something, steps written down as you go, a short clip, a page's panels),
// and the reports kept on this PC. The files and the sending live in reports.rs; nothing leaves the
// PC until Send.

import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { remote, type Panel } from "$lib/api";
import { PC, SYSTEM } from "$lib/os";
import { nav, reader, type Route } from "$lib/state.svelte";
import type { IconName } from "$lib/components/Icon.svelte";
import { live } from "$lib/reader/live.svelte";
import { earlyErrors, noteErrorEarly, reportShell } from "./boot.svelte";
import "./report.css";

export type Kind = "broke" | "crash" | "slow" | "pages" | "guided" | "library" | "details" | "hard" | "bugs" | "idea";
export type Family = "bug" | "gripe" | "idea";

export const KINDS: { id: Kind; label: string; icon: IconName; family: Family }[] = [
  { id: "broke", label: "Something broke", icon: "bug", family: "bug" },
  { id: "crash", label: "Crash or freeze", icon: "crashed", family: "bug" },
  { id: "slow", label: "Slow", icon: "clock", family: "bug" },
  { id: "pages", label: "Pages look wrong", icon: "fitPage", family: "bug" },
  { id: "guided", label: "Guided View", icon: "guided", family: "bug" },
  { id: "library", label: "Library or files", icon: "folder", family: "bug" },
  { id: "details", label: "Wrong details", icon: "tag", family: "bug" },
  { id: "hard", label: "Hard to use", icon: "layout", family: "gripe" },
  { id: "bugs", label: "It bugs me", icon: "frown", family: "gripe" },
  { id: "idea", label: "An idea", icon: "idea", family: "idea" },
];
export const kindOf = (k: Kind | null) => KINDS.find((x) => x.id === k);
export const familyOf = (k: Kind | null): Family => kindOf(k)?.family ?? "bug";

/** Something added to a report. Each is a file in the report's folder. */
export type Att = {
  name: string;
  kind: "screenshot" | "pointed" | "panels" | "page" | "steps" | "clip" | "file";
  label: string;
  /** A line under it: what it shows. */
  note: string;
  size?: number;
  /** Switched on to go with the report (Ready to send). */
  send: boolean;
  /** A screenshot: the picture as taken (kept on this PC, never sent) and the marks drawn on it. */
  raw?: string;
  marks?: Mark[];
  /** Panels on a page: the page, the outlines, which were added, what was wrong. */
  page?: number;
  /** The page's width over its height, to draw its panels in proportion. */
  aspect?: number;
  panels?: Panel[];
  added?: number[];
  problems?: string[];
  /** Steps written down. */
  steps?: string[];
};

/** A mark drawn on a screenshot, in the picture's own pixels. */
export type Mark =
  | { t: "arrow" | "box" | "circle" | "highlight" | "hide" | "crop"; c: string; x: number; y: number; w: number; h: number }
  | { t: "pen"; c: string; pts: [number, number][] }
  | { t: "text"; c: string; x: number; y: number; text: string }
  | { t: "number"; c: string; x: number; y: number; n: number };

/** What the report is about, picked up from where you were. */
export type About = { id: string; icon: IconName; label: string };

export type Report = {
  id: string;
  createdAt: number;
  updatedAt?: number;
  status: "draft" | "queued" | "sent";
  kind: Kind | null;
  title: string;
  about: About[];
  answers: Record<string, string>;
  steps: string[];
  often?: string;
  sinceUpdate?: string;
  impact?: string;
  lost?: boolean;
  better?: string;
  matters?: string;
  where?: string;
  atts: Att[];
  /** Ready to send: which of what AionComics knows goes with it. */
  include: Record<string, boolean>;
  email?: string;
  context: Context;
  /** From the service, once sent. */
  remote?: { id: number | string };
  server?: Server;
  sentAt?: number;
  queued?: string | null;
  /** Replies already seen. */
  seen?: number;
  checkedAt?: number;
};

export type Message = { from: "you" | "team"; text: string; at: number; attachments?: string[] };
export type Server = { status: string; version?: string; messages: Message[] };

export type Context = {
  place: string;
  screen: string;
  window: string;
  book?: { id: number; name: string; page: number; pages: number; external: boolean };
  reader?: Record<string, string | number | boolean>;
  /** Guided View's panels on the page you were on: just the boxes. */
  panels?: { page: number; boxes: Panel[]; at: number };
  crash?: { at: number; text: string };
};

export type Diagnostics = {
  version: string;
  windows: string;
  arch: string;
  memoryGb: number | null;
  libraries: number;
  series: number;
  books: number;
  crashes: string[];
  canSend: boolean;
};

// ---------- the state of it all ----------

export const rep = $state({
  /** The report open in the report box. */
  report: null as Report | null,
  step: 1,
  /** The box steps aside while a tool works on the window (a screenshot, pointing, recording). */
  hidden: false,
  tool: null as null | "point" | "steps" | "clip" | "panels",
  /** A screenshot being marked up. */
  markup: null as Att | null,
  /** A sent report open with its replies. */
  thread: null as Report | null,
  list: [] as Report[],
  diag: null as Diagnostics | null,
  crash: null as { at: number; text: string } | null,
  /** Sent reports with something new from the team: a reply, or where it stands. */
  news: [] as { r: Report; what: string }[],
  /** Pictures for the attachments, as data URLs, by file name. */
  thumbs: {} as Record<string, string>,
  /** What the last attempt to send said. */
  trouble: "",
  busy: false,
});

/** A report box is on screen, with the keyboard. */
export const reportUp = () => !!((rep.report && !rep.hidden) || rep.markup || rep.thread);

/** Settings opens at Help & feedback (from a report's reply, say). */
export const help = $state({ open: false });

const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);

// ---------- what went wrong lately ----------

const errors = earlyErrors;
/** Remembers a problem the window ran into, for "Recent errors". Folders are taken out on the PC. */
export const noteError = noteErrorEarly;
export const recentErrors = () => errors.filter((e) => Date.now() - e.at < 3600_000);

$effect.root(() => {
  $effect(() => {
    reportShell.hostNeeded = !!(rep.report || rep.thread || rep.crash || rep.news.length);
    reportShell.unread = unreadReplies();
  });
});

// ---------- where you are ----------

const PLACES: Record<Route["name"], string> = {
  home: "Home",
  collection: "Library page",
  series: "Series page",
  people: "Creator or character page",
  duplicates: "Duplicates",
  health: "Books that won't open",
  stats: "Stats",
  wanted: "Want to read",
  files: "Files",
  settings: "Settings",
};
export function placeName(): string {
  if (reader.id !== null) return "Reader";
  return PLACES[nav.current.name] ?? "AionComics";
}

function capture(): { context: Context; about: About[]; steps: string[] } {
  const context: Context = {
    place: placeName(),
    screen: `${screen.width} × ${screen.height} at ${Math.round(devicePixelRatio * 100)}%`,
    window: `${innerWidth} × ${innerHeight}`,
  };
  const about: About[] = [];
  const steps: string[] = [];
  const c = reader.id !== null ? live.c : null;
  if (c?.info) {
    const info = c.info;
    const name = info.external ? info.comic.title || info.comic.label : `${info.comic.seriesName} ${info.comic.label}`.trim();
    context.book = { id: info.comic.id, name, page: c.page + 1, pages: c.count, external: !!info.external };
    context.reader = {
      mode: c.mode,
      fit: c.view.fit,
      twoPages: c.double,
      mangaOrder: c.rtl,
      spreadsRightToLeft: c.pairRtl,
      webtoon: !!info.webtoon,
      zoom: Math.round(c.zoom * 100) / 100,
      rotation: c.rotation,
    };
    about.push({ id: "book", icon: "fitPage", label: `${name} · page ${c.page + 1}` });
    steps.push(`Open ${name}`);
    if (c.guided) {
      const here = (c.steps ?? []).filter((s) => s.page === c.page && s.panel).map((s) => s.panel!) ?? [];
      if (here.length) context.panels = { page: c.page + 1, boxes: here.map(({ x, y, w, h }) => ({ x, y, w, h })), at: c.step };
      about.push({ id: "guided", icon: "guided", label: c.step >= 0 ? `Guided View on, panel ${c.step + 1}` : "Guided View on" });
      steps.push("Turn on Guided View (V)");
    }
    if (c.page > 0) steps.push(`Go to page ${c.page + 1}`);
  } else {
    about.push({ id: "place", icon: "pointer", label: context.place });
  }
  return { context, about, steps };
}

// ---------- the report box ----------

const newId = () => `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;

/** Opens the report box: `start` picks the kind ("bug" leaves it to you), `kind` sets it outright. */
export function startReport(start: "bug" | "gripe" | Kind = "bug", extra?: Partial<Report>) {
  if (remote) return;
  if (rep.report) {
    rep.hidden = false;
    return;
  }
  const { context, about, steps } = capture();
  let kind: Kind | null = null;
  if (start === "gripe") kind = "bugs";
  else if (start !== "bug") kind = start;
  else if (context.reader?.mode === "guided") kind = "guided";
  rep.report = {
    id: newId(),
    createdAt: Date.now(),
    status: "draft",
    kind,
    title: "",
    about,
    answers: {},
    steps,
    atts: [],
    include: {},
    context,
    ...extra,
  };
  rep.step = 1;
  rep.trouble = "";
  rep.hidden = false;
  if (!rep.diag) diagnostics();
}

/** Picks a draft up again where it was left. */
export function openDraft(r: Report) {
  rep.report = structuredClone($state.snapshot(r)) as Report;
  rep.step = r.kind ? 2 : 1;
  rep.trouble = "";
  rep.hidden = false;
  rep.report.atts.forEach(loadThumb);
  if (!rep.diag) diagnostics();
}

export async function diagnostics() {
  rep.diag = await call<Diagnostics>("report_diagnostics").catch(() => null);
  return rep.diag;
}

/** Whether the draft has anything in it worth keeping. */
export function hasContent(r: Report) {
  return !!(r.title.trim() || Object.values(r.answers).some((v) => v.trim()) || r.atts.length);
}

let saveTimer: ReturnType<typeof setTimeout> | undefined;
/** Keeps the draft on this PC a moment after each change. */
export function saveSoon() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(saveNow, 600);
}
export async function saveNow() {
  clearTimeout(saveTimer);
  const r = rep.report;
  if (!r || r.status !== "draft" || !hasContent(r)) return;
  await call("report_save", { report: $state.snapshot(r) }).catch(noteError);
}

/** Closes the report box. A draft with something in it is kept, an empty one goes. */
export async function closeReport() {
  const r = rep.report;
  rep.report = null;
  rep.hidden = false;
  rep.tool = null;
  rep.markup = null;
  if (!r) return;
  clearTimeout(saveTimer);
  if (r.status === "draft" && hasContent(r)) await call("report_save", { report: $state.snapshot(r) }).catch(noteError);
  else if (r.status === "draft") await call("report_delete", { id: r.id }).catch(() => {});
  loadList();
}

export async function loadList() {
  const list = await call<Report[]>("report_list").catch(() => [] as Report[]);
  rep.list = list.sort((a, b) => (b.sentAt ?? b.updatedAt ?? b.createdAt) - (a.sentAt ?? a.updatedAt ?? a.createdAt));
  return rep.list;
}

export async function deleteReport(id: string) {
  await call("report_delete", { id });
  await loadList();
}
export async function deleteAll() {
  await call("report_delete_all");
  rep.list = [];
}

// ---------- adding things ----------

const frames = (n = 2) => new Promise<void>((done) => {
  const next = () => (--n <= 0 ? done() : requestAnimationFrame(next));
  requestAnimationFrame(next);
});

function nextName(prefix: string, ext: string) {
  const used = new Set(rep.report?.atts.flatMap((a) => [a.name, a.raw ?? ""]) ?? []);
  for (let i = 1; ; i++) {
    const name = `${prefix}-${i}.${ext}`;
    if (!used.has(name) && !used.has(`${prefix}-${i}.raw.${ext}`)) return name;
  }
}

export async function loadThumb(a: Att) {
  const r = rep.report ?? rep.thread;
  if (!r || rep.thumbs[a.name] || !/\.(png|jpe?g|gif|webp|bmp)$/i.test(a.name)) return;
  const url = await call<string>("report_file", { id: r.id, name: a.name }).catch(() => "");
  if (url) rep.thumbs = { ...rep.thumbs, [a.name]: url };
}

async function addAtt(a: Att, data?: string) {
  const r = rep.report;
  if (!r) return;
  if (data) a.size = await call<number>("report_add_file", { id: r.id, name: a.name, data });
  r.atts = [...r.atts, a];
  if (data && a.kind !== "clip") rep.thumbs = { ...rep.thumbs, [a.name]: data };
  saveSoon();
}

export async function removeAtt(a: Att) {
  const r = rep.report;
  if (!r) return;
  r.atts = r.atts.filter((x) => x !== a && x.name !== a.name);
  await call("report_remove_file", { id: r.id, name: a.name }).catch(() => {});
  if (a.raw) await call("report_remove_file", { id: r.id, name: a.raw }).catch(() => {});
  saveSoon();
}

/** A picture of the AionComics window, the report box out of the way. */
export async function grabWindow(restore = true): Promise<string> {
  const was = rep.hidden;
  rep.hidden = true;
  document.documentElement.classList.add("rp-shooting");
  await frames(3);
  try {
    return await call<string>("report_screenshot");
  } finally {
    document.documentElement.classList.remove("rp-shooting");
    if (restore) rep.hidden = was;
  }
}

/** Takes a screenshot and opens it to be marked up. */
export async function addScreenshot() {
  const r = rep.report;
  if (!r) return;
  try {
    // The box stays out of the way until the picture opens to be marked up.
    const shot = await grabWindow(false);
    const name = nextName("screenshot", "png");
    const raw = name.replace(/\.png$/, ".raw.png");
    await call("report_add_file", { id: r.id, name: raw, data: shot });
    rep.thumbs = { ...rep.thumbs, [raw]: shot };
    rep.markup = { name, raw, kind: "screenshot", label: "Screenshot", note: "", send: true, marks: [] };
  } catch (e) {
    rep.trouble = `Couldn't take a screenshot: ${e}`;
  } finally {
    rep.hidden = false;
  }
}

/** The marked-up picture is done: it joins the report (or replaces the one marked again). */
export async function finishMarkup(a: Att, flat: string) {
  const r = rep.report;
  rep.markup = null;
  if (!r) return;
  const size = await call<number>("report_add_file", { id: r.id, name: a.name, data: flat });
  const done = { ...a, size };
  rep.thumbs = { ...rep.thumbs, [a.name]: flat };
  const at = r.atts.findIndex((x) => x.name === a.name);
  r.atts = at >= 0 ? r.atts.map((x, i) => (i === at ? done : x)) : [...r.atts, done];
  saveSoon();
}

export async function markAgain(a: Att) {
  const r = rep.report;
  if (!r || !a.raw) return;
  if (!rep.thumbs[a.raw]) {
    const url = await call<string>("report_file", { id: r.id, name: a.raw }).catch(() => "");
    if (url) rep.thumbs = { ...rep.thumbs, [a.raw]: url };
  }
  rep.markup = $state.snapshot(a) as Att;
}

export async function addFile() {
  const r = rep.report;
  if (!r) return;
  const path = await open({
    multiple: false,
    filters: [{ name: "Pictures, clips and text", extensions: ["png", "jpg", "jpeg", "gif", "webp", "bmp", "mp4", "webm", "mkv", "mov", "txt", "log", "json"] }],
  });
  if (typeof path !== "string") return;
  try {
    const got = await call<{ name: string; size: number }>("report_copy_file", { id: r.id, path });
    const clip = /\.(mp4|webm|mkv|mov)$/i.test(got.name);
    const a: Att = { name: got.name, kind: clip ? "clip" : "file", label: got.name.replace(/^file-\d+-/, ""), note: `Added from this ${PC}`, size: got.size, send: true };
    r.atts = [...r.atts, a];
    loadThumb(a);
    saveSoon();
  } catch (e) {
    rep.trouble = String(e);
  }
}

/** Pointing at something: what it is called, with a picture of it marked. */
export async function addPointed(label: string, shot: string) {
  rep.tool = null;
  rep.hidden = false;
  const r = rep.report;
  if (!r) return;
  r.where = label;
  saveSoon();
  if (!shot) return;
  const name = nextName("pointed", "png");
  await addAtt({ name, kind: "pointed", label: "Pointed at", note: label, send: true }, shot);
}

export async function addSteps(steps: string[]) {
  rep.tool = null;
  rep.hidden = false;
  if (!steps.length || !rep.report) return;
  const name = nextName("steps", "txt");
  const text = steps.map((s, i) => `${i + 1}. ${s}`).join("\n");
  await addAtt(
    { name, kind: "steps", label: `${steps.length} ${steps.length === 1 ? "step" : "steps"} recorded`, note: "Read and edit before sending", send: true, steps },
    btoa(unescape(encodeURIComponent(text))),
  );
}

export async function editSteps(a: Att, steps: string[]) {
  const r = rep.report;
  if (!r) return;
  const text = steps.map((s, i) => `${i + 1}. ${s}`).join("\n");
  await call("report_add_file", { id: r.id, name: a.name, data: btoa(unescape(encodeURIComponent(text))) });
  r.atts = r.atts.map((x) => (x.name === a.name ? { ...x, steps, label: `${steps.length} ${steps.length === 1 ? "step" : "steps"} recorded` } : x));
  saveSoon();
}

export async function addClip(blob: Blob, seconds: number) {
  rep.tool = null;
  rep.hidden = false;
  if (!rep.report || !blob.size) return;
  const data = await blobData(blob);
  const name = nextName("clip", blob.type.includes("mp4") ? "mp4" : "webm");
  await addAtt({ name, kind: "clip", label: "Short clip", note: `${Math.max(1, Math.round(seconds))} seconds of the window`, send: true }, data);
}

export function blobData(blob: Blob): Promise<string> {
  return new Promise((done, fail) => {
    const fr = new FileReader();
    fr.onload = () => done(String(fr.result));
    fr.onerror = () => fail(fr.error);
    fr.readAsDataURL(blob);
  });
}

/** From the panel tool in the reader: the right panels for a page, and what was wrong. */
export async function addPanels(got: { page: number; aspect: number; panels: Panel[]; added: number[]; problems: string[]; picture: string | null; found: Panel[] }) {
  const r = rep.report;
  finishPanels();
  if (!r) return;
  const name = nextName(`panels-p${got.page + 1}`, "json");
  const json = JSON.stringify({ page: got.page + 1, aspect: got.aspect, problems: got.problems, found: got.found, right: got.panels, added: got.added.map((i) => i + 1) }, null, 1);
  const what = got.problems.length ? got.problems.join(", ") : `${got.panels.length} panels`;
  await addAtt(
    {
      name,
      kind: "panels",
      label: `Panels on page ${got.page + 1}`,
      note: `Your fix: ${what}`,
      send: true,
      page: got.page,
      aspect: got.aspect,
      panels: got.panels,
      added: got.added,
      problems: got.problems,
    },
    btoa(unescape(encodeURIComponent(json))),
  );
  if (got.picture) {
    await addAtt({ name: nextName(`page-${got.page + 1}`, "jpg"), kind: "page", label: `Page ${got.page + 1}`, note: "The page itself", send: true }, got.picture);
  }
}

/** Opens the reader's panel tool for the page on screen. */
export function startPanels() {
  const c = live.c;
  if (!c?.info || c.info.external) return;
  rep.tool = "panels";
  rep.hidden = true;
  c.reporting = true;
  c.overlay = "editor";
}
export function finishPanels() {
  const c = live.c;
  if (c) {
    c.reporting = false;
    if (c.overlay === "editor") c.overlay = null;
  }
  rep.tool = null;
  rep.hidden = false;
}
/** A book is open that has panels to show. */
export const canShowPanels = () => reader.id !== null && !!live.c?.info && !live.c.info.external;

// ---------- reading it back, sending it ----------

const OFTEN: Record<string, string> = {};
export const pretty = (s?: string) => (s ? OFTEN[s] ?? s : "");

/** The switches on Ready to send, with what each would send. */
export type Item = { key: string; label: string; sub: string; on: boolean; peek: () => string | Att };

export function items(r: Report, d: Diagnostics | null): Item[] {
  const inc = (k: string, by = true) => r.include[k] ?? by;
  const out: Item[] = [];
  out.push({
    key: "system",
    label: d ? `AionComics ${d.version} and ${d.windows.replace(/ \(.*$/, "")}` : `AionComics and ${SYSTEM} versions`,
    sub: `Screen ${r.context.screen}${d ? ` · ${d.books.toLocaleString()} books` : ""}`,
    on: inc("system", false),
    peek: () => JSON.stringify(system(r, d), null, 2),
  });
  if (r.context.reader)
    out.push({
      key: "reader",
      label: "Reader settings",
      sub: "Fit, two pages, reading order, Guided View",
      on: inc("reader"),
      peek: () => JSON.stringify(r.context.reader, null, 2),
    });
  if (r.context.panels)
    out.push({
      key: "guidedPanels",
      label: `Panel outlines for page ${r.context.panels.page}`,
      sub: "Just the boxes Guided View found, not the art",
      on: inc("guidedPanels"),
      peek: () => JSON.stringify(r.context.panels, null, 2),
    });
  for (const a of r.atts)
    out.push({
      key: `att:${a.name}`,
      label: a.kind === "screenshot" ? "Your screenshot" : a.kind === "page" ? `The picture of page ${(a.page ?? 0) + 1}` : a.label,
      sub: a.kind === "screenshot" || a.kind === "pointed" ? "It shows what was on screen. Turn off to leave it out" : a.note,
      on: inc(`att:${a.name}`, a.send),
      peek: () => a,
    });
  if (r.context.book)
    out.push({ key: "book", label: "The book's name", sub: r.context.book.name, on: inc("book", r.kind === "details"), peek: () => r.context.book!.name });
  const errs = errorLines(r, d).length;
  if (errs)
    out.push({
      key: "errors",
      label: "Recent errors",
      sub: `${errs} recent errors. Review before sending`,
      on: inc("errors", false),
      peek: () => errorLines(r, d).join("\n\n"),
    });
  return out;
}

function system(r: Report, d: Diagnostics | null) {
  return {
    app: d?.version,
    windows: d?.windows,
    arch: d?.arch,
    memoryGb: d?.memoryGb,
    screen: r.context.screen,
    window: r.context.window,
    library: d ? { libraries: d.libraries, series: d.series, books: d.books } : undefined,
    place: r.context.place,
  };
}

function errorLines(r: Report, d: Diagnostics | null) {
  return [
    ...(r.context.crash ? [`Closed by itself: ${r.context.crash.text}`] : []),
    ...(d?.crashes ?? []).filter((c) => c !== r.context.crash?.text).map((c) => `Closed by itself: ${c}`),
    ...recentErrors().map((e) => `${new Date(e.at).toLocaleTimeString()} ${e.text}`),
  ];
}

const ANSWER_LABELS: Record<string, string> = {
  happened: "What happened",
  expected: "Expected",
  trying: "Trying to do",
  way: "What got in the way",
  change: "Would change",
  want: "The idea",
  why: "Why it would help",
};
export const answerLabel = (k: string) => ANSWER_LABELS[k] ?? k;
/** Answers in the order they're asked, with only those filled in. */
export function answersInOrder(a: Record<string, string>): [string, string][] {
  const order = Object.keys(ANSWER_LABELS);
  return Object.entries(a)
    .filter(([, v]) => v?.trim())
    .sort(([x], [y]) => (order.indexOf(x) + 1 || 99) - (order.indexOf(y) + 1 || 99));
}

/** Exactly what goes: only what's switched on. */
export function payload(r: Report, d: Diagnostics | null) {
  const on = new Map(items(r, d).map((i) => [i.key, i.on]));
  const answers = Object.fromEntries(answersInOrder(r.answers));
  const book = r.context.book;
  return {
    kind: r.kind,
    family: familyOf(r.kind),
    title: r.title.trim() || kindOf(r.kind)?.label || "Report",
    answers,
    steps: r.steps.filter((s) => s.trim()),
    often: r.often,
    sinceUpdate: r.sinceUpdate,
    impact: r.impact,
    lost: r.lost || undefined,
    better: r.better,
    matters: r.matters,
    where: r.where,
    place: r.context.place,
    book: book ? (on.get("book") ? `${book.name}, page ${book.page} of ${book.pages}` : `A book, page ${book.page} of ${book.pages}`) : undefined,
    system: on.get("system") ? system(r, d) : undefined,
    reader: on.get("reader") ? r.context.reader : undefined,
    guidedPanels: on.get("guidedPanels") ? r.context.panels : undefined,
    errors: on.get("errors") ? errorLines(r, d) : undefined,
    email: r.include.email && r.email?.includes("@") ? r.email.trim() : undefined,
    attachments: r.atts.filter((a) => on.get(`att:${a.name}`)).map((a) => ({ name: a.name, kind: a.kind, label: a.label, note: a.note })),
  };
}

/** The same as words, for the file saved instead of sent. */
export function markdown(p: ReturnType<typeof payload>) {
  const out = [`# ${p.title}`, "", `${kindOf(p.kind as Kind)?.label ?? "Report"} · ${p.place}${p.book ? ` · ${p.book}` : ""}`, ""];
  for (const [k, v] of Object.entries(p.answers)) out.push(`## ${answerLabel(k)}`, "", v, "");
  if (p.steps.length) out.push("## Steps", "", ...p.steps.map((s, i) => `${i + 1}. ${s}`), "");
  const facts = [
    ["How often", p.often],
    ["Since an update", p.sinceUpdate],
    ["How much it gets in the way", p.impact],
    ["Something was lost or changed", p.lost ? "Yes" : undefined],
    ["Better before", p.better],
    ["How much it matters", p.matters],
    ["Where", p.where],
  ].filter(([, v]) => v);
  if (facts.length) out.push(...facts.map(([k, v]) => `- ${k}: ${v}`), "");
  if (p.attachments.length) out.push("## With it", "", ...p.attachments.map((a) => `- ${a.label}${a.note ? `: ${a.note}` : ""} (files/${a.name})`), "");
  if (p.system) out.push("## System", "", "```json", JSON.stringify(p.system, null, 2), "```", "");
  if (p.reader) out.push("## Reader settings", "", "```json", JSON.stringify(p.reader, null, 2), "```", "");
  if (p.errors?.length) out.push("## Recent errors", "", ...p.errors.map((e) => `- ${e}`), "");
  return out.join("\n");
}

export async function sendReport(reviewed: ReturnType<typeof payload>) {
  const r = rep.report;
  if (!r || rep.busy) return;
  rep.busy = true;
  rep.trouble = "";
  try {
    await call("report_save", { report: $state.snapshot(r) });
    const sent = await call<Report>("report_send", { id: r.id, payload: reviewed });
    rep.report = null;
    await loadList();
    rep.thread = sent;
  } catch (e) {
    rep.trouble = String(e);
  } finally {
    rep.busy = false;
  }
}

export async function exportReport() {
  const r = rep.report;
  if (!r) return;
  const p = payload(r, rep.diag);
  const safe = p.title.replace(/[^\w\- ]+/g, "").trim().slice(0, 50) || "report";
  const path = await save({ defaultPath: `AionComics report - ${safe}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] });
  if (!path) return;
  try {
    await call("report_save", { report: $state.snapshot(r) });
    await call("report_export", { id: r.id, path, text: markdown(p), payload: p });
    rep.trouble = "";
    return path;
  } catch (e) {
    rep.trouble = String(e);
  }
}

// ---------- sent reports ----------

export const STATUS: Record<string, { label: string; tone?: "you" | "done" }> = {
  new: { label: "Sent" },
  looking: { label: "Looking into it" },
  waiting: { label: "Waiting on you", tone: "you" },
  thinking: { label: "Thinking about it" },
  planned: { label: "Planned" },
  fixed: { label: "Fixed", tone: "done" },
  released: { label: "In an update", tone: "done" },
  closed: { label: "Closed", tone: "done" },
  wontfix: { label: "Won't change", tone: "done" },
};
export function statusOf(r: Report): { label: string; tone?: "you" | "done" } {
  if (r.status === "draft") return { label: "Not sent" };
  if (r.status === "queued") return { label: "Waiting to send" };
  const s = r.server?.status ?? "new";
  if (s === "released" && r.server?.version) return { label: `Fixed in ${r.server.version}`, tone: "done" };
  return STATUS[s] ?? { label: s };
}
export const newReplies = (r: Report) => Math.max(0, (r.server?.messages ?? []).filter((m) => m.from === "team").length - (r.seen ?? 0));

/** Sent reports with replies not read yet. */
export const unreadReplies = () => rep.list.filter((r) => newReplies(r) > 0).length;

export async function openThread(r: Report) {
  rep.news = rep.news.filter((n) => n.r.id !== r.id);
  rep.thread = r;
  markSeen(r);
  if (r.status === "sent") {
    const fresh = await call<Report>("report_refresh", { id: r.id }).catch(() => null);
    if (fresh && rep.thread?.id === r.id) {
      rep.thread = fresh;
      markSeen(fresh);
    }
  }
}

async function markSeen(r: Report) {
  const team = (r.server?.messages ?? []).filter((m) => m.from === "team").length;
  if ((r.seen ?? 0) === team) return;
  r.seen = team;
  await call("report_save", { report: $state.snapshot(r) }).catch(() => {});
  loadList();
}

export async function reply(r: Report, text: string, atts: Att[]) {
  for (const a of atts) a.send = true;
  const got = await call<Report>("report_reply", { id: r.id, text, files: atts.map((a) => ({ name: a.name, kind: a.kind, label: a.label })) });
  rep.thread = got;
  markSeen(got);
  loadList();
}

/** Reports that waited for the internet go, and sent ones hear back: at start, then every few
 *  minutes while AionComics is open. Something new from the team shows a note. */
const CHECK_EVERY = 10 * 60_000;
const told = new Set<string>();
export async function checkReports() {
  if (remote) return;
  const list = await loadList();
  if (list.some((r) => r.status === "queued")) await call<number>("report_send_waiting").catch(() => 0);
  const due = list.filter((r) => r.status === "sent" && !["closed", "wontfix"].includes(r.server?.status ?? "") && Date.now() - (r.checkedAt ?? 0) > CHECK_EVERY - 30_000);
  const moved = new Map<string, string>();
  for (const r of due.slice(0, 20)) {
    const fresh = await call<Report>("report_refresh", { id: r.id }).catch(() => null);
    if (!fresh) break;
    fresh.checkedAt = Date.now();
    await call("report_save", { report: fresh }).catch(() => {});
    const was = r.server?.status ?? "new";
    const now = fresh.server?.status ?? "new";
    if (now !== was) moved.set(r.id, now);
  }
  const fresh = due.length ? await loadList() : list;
  // What hasn't been told yet: replies not read, or a report that moved along.
  const news: { r: Report; what: string }[] = [];
  for (const r of fresh) {
    if (rep.thread?.id === r.id) continue;
    const n = newReplies(r);
    const team = (r.server?.messages ?? []).filter((m) => m.from === "team").length;
    if (n > 0 && !told.has(`${r.id}:${team}`)) {
      told.add(`${r.id}:${team}`);
      news.push({ r, what: n === 1 ? "A reply to your report" : `${n} replies to your report` });
    } else if (moved.has(r.id) && !told.has(`${r.id}:${moved.get(r.id)}`)) {
      told.add(`${r.id}:${moved.get(r.id)}`);
      news.push({ r, what: `Your report is now: ${statusOf(r).label}` });
    }
  }
  if (!news.length) return;
  rep.news = [...rep.news.filter((n) => !news.some((m) => m.r.id === n.r.id)), ...news];
  // Not looking at AionComics: its button on the taskbar lights up.
  import("@tauri-apps/api/window")
    .then(({ getCurrentWindow, UserAttentionType }) => {
      if (!document.hasFocus()) return getCurrentWindow().requestUserAttention(UserAttentionType.Informational);
    })
    .catch(() => {});
}

let checking: ReturnType<typeof setInterval> | undefined;
export function watchReports() {
  if (remote || checking) return;
  setTimeout(() => checkReports().catch(() => {}), 15_000);
  checking = setInterval(() => checkReports().catch(() => {}), CHECK_EVERY);
}

export const dismissNews = () => (rep.news = []);

// ---------- after a crash ----------

const CRASH_OFFER = "aion.crashOffer";
export const crashOffer = $state({ on: typeof localStorage === "undefined" || localStorage.getItem(CRASH_OFFER) !== "off" });
export function setCrashOffer(on: boolean) {
  crashOffer.on = on;
  localStorage.setItem(CRASH_OFFER, on ? "on" : "off");
}

export async function checkCrash() {
  if (remote || !crashOffer.on) return;
  rep.crash = await call<{ at: number; text: string } | null>("report_crash_pending").catch(() => null);
}

export function crashLater() {
  const c = rep.crash;
  rep.crash = null;
  if (c) call("report_crash_seen", { at: c.at }).catch(() => {});
}

export function reportCrash() {
  const c = rep.crash;
  crashLater();
  if (!c) return;
  startReport("crash", { title: "AionComics closed by itself" });
  if (rep.report) {
    rep.report.context.crash = c;
    rep.report.about = [{ id: "crash", icon: "crashed", label: `Closed by itself ${when(c.at * 1000)}` }];
    rep.report.steps = [];
    rep.step = 2;
  }
}

/** "today at 11:48 PM", "yesterday at 9:02 AM", "on Dec 9". */
export function when(ms: number) {
  const d = new Date(ms);
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(new Date()) - day(d)) / 86400_000);
  const time = d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  if (diff === 0) return `today at ${time}`;
  if (diff === 1) return `yesterday at ${time}`;
  return `on ${d.toLocaleDateString([], { month: "short", day: "numeric" })}`;
}
