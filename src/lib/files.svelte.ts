// File jobs as the window sees them: adding, deleting, moving and putting back, one at a time (see
// jobs.rs), with the review before adding, Move to, and the drive's state.

import { listen } from "@tauri-apps/api/event";
import { api, remote, type AddPlan, type DriveStatus, type Job, type JobProgress } from "./api";
import { lib } from "./state.svelte";

export type ReviewTarget = { series: number | null; collection: number | null; title: string };

export const files = $state({
  jobs: [] as Job[],
  /** The book the running job is on. */
  progress: null as JobProgress | null,
  /** The activity panel is open. */
  panel: false,
  drive: null as DriveStatus | null,
  /** The review before adding: what was dropped or picked, where to, and its plan once worked out. */
  review: null as null | { paths: string[]; target: ReviewTarget; plan?: AddPlan },
  /** Move to: some books, or a whole series. */
  move: null as null | { books?: number[]; series?: number; title: string; library?: number; seriesId?: number },
  /** Stopped jobs already asked about this session. */
  asked: [] as number[],
  /** Settings opened from the panel to add a Comic Vine key: straight to Details. */
  toDetails: false,
  /** Now, in seconds, a little behind: what's recent in the chip is worked out from it. */
  now: Math.floor(Date.now() / 1000),
});

const OPEN = ["queued", "running", "paused", "waiting"];
export const isOpen = (j: Job) => OPEN.includes(j.state);

/** The job the chip in the top bar is about: one under way, else one stopped, else one that just ended. */
export function headline(): Job | null {
  const now = files.now;
  return (
    files.jobs.find((j) => j.state === "running") ??
    files.jobs.find(isOpen) ??
    files.jobs.find((j) => j.state === "stopped") ??
    files.jobs.find((j) => j.finished && now - j.finished < 90 && j.state !== "cancelled") ??
    null
  );
}

/** How many books a job has finished: the live count while it runs. */
export function doneOf(j: Job): number {
  const p = files.progress;
  return p && p.id === j.id && j.state === "running" ? Math.max(j.done, p.done) : j.done;
}

// Folders named for a format, kept inside a series ("Issues").
const FORMAT_FOLDERS = new Set(["issues", "chapters", "volumes", "tpb", "tpbs", "trades", "omnibus", "omnibuses", "annuals", "specials", "one-shots", "one shots"]);

/** The series a folder of the comics folder holds: "Indie/Saga/Issues" is Saga. */
export function placeName(folder: string): string {
  const parts = folder.split("/").filter(Boolean);
  const last = parts[parts.length - 1] ?? folder;
  return parts.length > 1 && FORMAT_FOLDERS.has(last.toLowerCase()) ? parts[parts.length - 2] : last;
}

/** What `n` books going into these folders are called: "2 to Saga", "11 to DC", or "11 books". */
export function addTitle(n: number, folders: string[]): string {
  const dirs = [...new Set(folders)];
  if (dirs.length && new Set(dirs.map(placeName)).size === 1 && new Set(dirs.map((f) => f.split("/")[0])).size === 1) return `${n} to ${placeName(dirs[0])}`;
  const libs = new Set(dirs.map((f) => (f.includes("/") ? f.split("/")[0] : "")));
  if (libs.size === 1 && !libs.has("")) return `${n} to ${[...libs][0]}`;
  return `${n} ${n === 1 ? "book" : "books"}`;
}

/** "Adding 5 of 13", "Deleting", "Paused" and the like. */
export function chipText(j: Job): string {
  const verb = { add: "Adding", delete: "Deleting", move: "Moving", undo: "Putting back" }[j.kind];
  if (j.state === "paused") return j.note === "drive" ? "Waiting for the drive" : j.note === "space" ? "Out of room" : "Paused";
  if (j.state === "waiting") return "Waiting";
  if (j.state === "stopped") return "Unfinished";
  if (j.state === "queued") return `${verb} next`;
  if (j.state === "running") return j.total > 1 ? `${verb} ${Math.min(doneOf(j) + 1, j.total)} of ${j.total}` : verb;
  const o = j.outcome;
  if (j.state === "failed" || o.failed.length) return o.failed.length ? `${o.failed.length} didn't work` : "Didn't work";
  if (j.kind === "add") return `Added ${o.added}`;
  if (j.kind === "delete") return `Deleted ${o.binned}`;
  if (j.kind === "move") return `Moved ${o.moved}`;
  return `Put back ${o.restored}`;
}

/** How far a job has got, 0 to 1, counting the book it's on. */
export function fraction(j: Job): number {
  if (!j.total) return 0;
  const p = files.progress;
  const per = j.totalBytes / j.total;
  const part = p && p.id === j.id && per > 0 ? Math.min(1, p.bytes / per) : 0;
  return Math.min(1, (doneOf(j) + part) / j.total);
}

let started = false;

/** Expose test hooks when running under AION_TEST_HOME, reusing the boot `settings()` response. */
export function exposeTestHooks(testHome: boolean) {
  if (remote || !testHome) return;
  const w = window as unknown as Record<string, unknown>;
  w.__aionFiles = files;
  import("./manage.svelte").then((m) => (w.__aionRemoving = m.removing));
  import("./add.svelte").then((m) => (w.__aionAdding = m.adding));
  import("./updates.svelte").then((m) => (w.__aionUpdates = m.updates));
  import("./away.svelte").then((m) => (w.__aionAway = m.away));
  import("./state.svelte").then((m) => (w.__aionNav = { nav: m.nav, openReader: m.openReader, reader: m.reader, lib: m.lib, sheets: m.sheets }));
}

/** Once, when the app starts. */
export async function startFiles() {
  if (remote || started) return;
  started = true;
  const finished = new Set<number>();
  let first = true;
  const take = (jobs: Job[]) => {
    // Jobs that have just ended have changed the library. The first list is of ones that ended before
    // the library was loaded, so it changes nothing.
    const ended = jobs.filter((j) => j.finished && !finished.has(j.id));
    for (const j of ended) finished.add(j.id);
    if (ended.length && !first) lib.version++;
    first = false;
    files.jobs = jobs;
    files.now = Math.floor(Date.now() / 1000);
    if (jobs.some((j) => j.state === "paused" && j.note === "drive")) checkDrive();
  };
  take(await api.jobs().catch(() => []));
  listen<Job[]>("jobs", (e) => take(e.payload));
  listen<JobProgress>("job-progress", (e) => (files.progress = e.payload));
  setInterval(() => {
    const now = Math.floor(Date.now() / 1000);
    if (files.jobs.some((j) => j.finished && now - j.finished < 95 && j.state !== "cancelled")) {
      files.now = now;
    }
  }, 5000);
  // Another AionComics window on the same library may do this one's waiting jobs (or this one
  // its), and only tells its own window: while any job is unfinished, look at the list now and then.
  setInterval(() => {
    if (files.jobs.some((j) => !j.finished)) api.jobs().then(take).catch(() => {});
  }, 2500);
  checkDrive();
}

let looking = false;
export async function checkDrive() {
  if (looking) return;
  looking = true;
  try {
    files.drive = await api.driveStatus();
  } finally {
    looking = false;
  }
}

/** "3.4 GB", "820 MB". */
export function bytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(n >= 1e11 ? 0 : 1)} GB`;
  if (n >= 1e6) return `${Math.round(n / 1e6)} MB`;
  return `${Math.max(1, Math.round(n / 1e3))} KB`;
}

/** "2:14 PM", or "Nov 14" for another day. */
export function clock(t: number): string {
  const d = new Date(t * 1000);
  const today = new Date().toDateString() === d.toDateString();
  return today ? d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" }) : d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}
