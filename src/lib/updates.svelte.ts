// New versions of AionComics: looked for on GitHub, downloaded in the background, installed on a
// restart when you say so. What changed comes with them (the release notes), and the first start
// after updating shows it once.

import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { api, remote } from "./api";
import { mac } from "./os";

type Phase = "idle" | "checking" | "none" | "found" | "downloading" | "ready" | "installing" | "error";

export const updates = $state({
  /** This copy's version, "1.3.0". */
  current: "",
  /** The newer version out, and what changed in it. */
  next: null as null | { version: string; date: string | null; notes: string },
  phase: "idle" as Phase,
  /** While downloading, 0 to 1. */
  progress: 0,
  error: "",
  /** A copy that isn't installed, with none installed on this PC either: it can't update, so it
   * sends you to the download instead. */
  portable: false,
  /** A copy that isn't installed, with one installed on this PC: updating updates that one. */
  elsewhere: false,
  /** Download new versions without being asked (Settings). */
  auto: true,
  /** The What's new sheet: about a version waiting to install, or the one just installed. */
  sheet: null as null | "next" | "after",
});

const AUTO = "aion.autoUpdate";
const SEEN = "aion.seenVersion";
const STARTUP_DELAY_MS = 500;
const CHECK_EVERY_MS = 60 * 60_000;
const FOCUS_COOLDOWN_MS = 15 * 60_000;
const RETRY_COOLDOWN_MS = 60_000;
let pending: Update | null = null;
let started = false;
let lastCheckedAt = 0;

const stored = (k: string) => {
  try {
    return localStorage.getItem(k);
  } catch {
    return null;
  }
};
const store = (k: string, v: string) => {
  try {
    localStorage.setItem(k, v);
  } catch {
    // Asked again next time.
  }
};

/** The release notes bundled with this copy, loaded on demand by version. */
const NOTE_LOADERS = import.meta.glob("/release-notes/*.md", { query: "?raw", import: "default" }) as Record<string, () => Promise<string>>;
const loadedNotes = $state<Record<string, string>>({});
export const notesFor = (version: string) => loadedNotes[version] ?? "";
export async function loadNotesFor(version: string): Promise<string> {
  if (loadedNotes[version] !== undefined) return loadedNotes[version];
  const load = NOTE_LOADERS[`/release-notes/v${version}.md`];
  const md = load ? await load() : "";
  loadedNotes[version] = md;
  return md;
}

/** Once, when the app starts. */
export async function startUpdates() {
  if (remote || started) return;
  started = true;
  const [current, kind] = await Promise.all([
    getVersion(),
    api.installKind().catch(() => "here" as const),
  ]);
  updates.current = current;
  updates.auto = stored(AUTO) !== "0";
  updates.portable = kind === "none";
  updates.elsewhere = kind === "elsewhere";
  // The first start after an update: what changed.
  const seen = stored(SEEN);
  if (seen && seen !== updates.current && (await loadNotesFor(updates.current))) updates.sheet = "after";
  store(SEEN, updates.current);
  // Shortly after starting, every hour while open, and when returning to the window after a break.
  if (updates.auto) setTimeout(() => updates.auto && look(true), STARTUP_DELAY_MS);
  setInterval(() => updates.auto && look(true), CHECK_EVERY_MS);
  const onFocus = () => {
    if (!updates.auto || document.visibilityState === "hidden") return;
    if (Date.now() - lastCheckedAt >= FOCUS_COOLDOWN_MS) look(true);
  };
  window.addEventListener("focus", onFocus);
  document.addEventListener("visibilitychange", onFocus);
}

export function setAuto(on: boolean) {
  updates.auto = on;
  store(AUTO, on ? "1" : "0");
  if (on && updates.phase === "idle") look(true);
}

/** Look for a newer version. In the background one is downloaded at once (not for the portable copy). */
export async function look(background = false) {
  if (remote || ["checking", "downloading", "installing"].includes(updates.phase)) return;
  if (updates.phase === "ready") return;
  lastCheckedAt = Date.now();
  updates.phase = "checking";
  updates.error = "";
  try {
    const u = await check();
    if (!u) {
      updates.phase = "none";
      return;
    }
    pending = u;
    updates.next = { version: u.version, date: u.date ?? null, notes: u.body ?? "" };
    updates.phase = "found";
    if (background && !updates.portable) await download();
  } catch (e) {
    // The newest release has no Mac version in it: nothing to update to yet.
    if (mac && /platform/i.test(String(e))) {
      updates.phase = "none";
      return;
    }
    updates.phase = background ? "idle" : "error";
    updates.error = String(e);
    if (background) lastCheckedAt = Date.now() - FOCUS_COOLDOWN_MS + RETRY_COOLDOWN_MS;
  }
}

export async function download() {
  if (!pending || updates.portable) return;
  updates.phase = "downloading";
  updates.progress = 0;
  let total = 0;
  let got = 0;
  try {
    await pending.download((ev) => {
      if (ev.event === "Started") total = ev.data.contentLength ?? 0;
      else if (ev.event === "Progress") {
        got += ev.data.chunkLength;
        updates.progress = total ? Math.min(1, got / total) : 0;
      }
    });
    updates.phase = "ready";
  } catch (e) {
    updates.phase = "error";
    updates.error = String(e);
  }
}

/** Install what's downloaded (downloading it first if need be) and start again on the new version.
 * From a copy that isn't installed, the installer updates the installed one and opens that. */
export async function install() {
  if (updates.portable) {
    if (updates.next) await api.openRelease(updates.next.version);
    return;
  }
  if (!pending) return;
  if (updates.phase !== "ready") await download();
  if (updates.phase !== "ready") return;
  updates.phase = "installing";
  try {
    await pending.install();
    await relaunch();
  } catch (e) {
    updates.phase = "error";
    updates.error = String(e);
  }
}

/** "1.3.0" as people say it: "1.3". */
export const shortVersion = (v: string) => v.replace(/\.0$/, "");

export type Note = { kind: "bullet" | "text" | "link"; lead: string; rest: string; url?: string };

/** Release notes as the sheet shows them: the "### Area" sections with their bullets, paragraphs and
 * links, without the download list at the top. */
export function noteSections(md: string): { title: string; items: Note[] }[] {
  const out: { title: string; items: Note[] }[] = [];
  for (const raw of md.split(/\r?\n/)) {
    const line = raw.trim();
    const h = /^###\s+(.+)$/.exec(line);
    if (h) {
      out.push({ title: h[1], items: [] });
      continue;
    }
    if (!line || !out.length) continue;
    const link = /^\[(.+)\]\((\S+)\)$/.exec(line);
    if (link) {
      out[out.length - 1].items.push({ kind: "link", lead: "", rest: link[1], url: link[2] });
      continue;
    }
    const b = /^[-*]\s+(.+)$/.exec(line);
    const text = b ? b[1] : line;
    const m = /^\*\*(.+?)\*\*\s*(.*)$/.exec(text);
    out[out.length - 1].items.push({ kind: b ? "bullet" : "text", lead: m ? m[1] : "", rest: m ? m[2] : text });
  }
  return out.filter((s) => s.items.length && s.title !== "Download");
}
