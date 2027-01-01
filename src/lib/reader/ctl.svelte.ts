// Everything the reader knows and can do. Views render it; actions.ts maps keys and menu items onto it.

import { getCurrentWindow } from "@tauri-apps/api/window";
import { open, save } from "@tauri-apps/plugin-dialog";
import { COMIC_FILES, STAR_WORDS, api, remote, pageUrl, screenUrl, type GuidedSpot, type Panel, type ReaderInfo } from "$lib/api";
import { takeReady } from "$lib/ready";
import { keepView, prefs, viewFor, type Fit, type View } from "./prefs.svelte";

export type Overlay = null | "flow" | "bookmarks" | "shortcuts" | "options" | "extract" | "editor";
export type Dims = { w: number; h: number };
/** One stop of Guided View: a panel on a page, or a whole page (a splash inside a spread). */
export type Step = { page: number; panel: Panel | null };

const LAST_PART = 99;

/** Books whose double page pairs are shifted by one page, remembered in this browser. */
const SHIFTED = "aion.shiftedBooks";
function shiftedBooks(): number[] {
  try {
    const list = JSON.parse(localStorage.getItem(SHIFTED) ?? "[]");
    return Array.isArray(list) ? list : [];
  } catch {
    return [];
  }
}

export const FIT_LABEL: Record<Fit, string> = {
  height: "Fit height",
  width: "Fit width",
  page: "Fit page",
  full: "Full size",
};

export class Ctl {
  info = $state<ReaderInfo | null>(null);
  error = $state<string | null>(null);
  /** First page on screen (the left page of a spread in comics, the right one in manga). */
  page = $state(0);
  /** Show this page alone in double page mode: turning back landed between a page standing alone
   *  and the spread just left, so pairing it would repeat a page. Cleared by any other move. */
  solo = $state(false);
  /** Where the book opened; progress is saved only once the page moves from here. */
  openedAt = 0;
  /** Bumped by navigation commands, so the continuous-scroll view knows to move. */
  seek = $state(0);
  /** Natural sizes of pages seen so far; spreads need to know which pages are wide. */
  dims = $state<Record<number, Dims>>({});
  /** URLs whose decoded pixels are currently pinned in `warm` (ready for frame-0 paint). */
  decoded = $state<Record<string, boolean>>({});
  /** Fit, scrolling, double page and Guided View, as this book's series is read (see View). */
  view = $state<View>(viewFor(false));
  /** In double page mode, page 1 stands alone, moving every pair after it over by one: for books
   *  whose spreads come out split across two screens. Kept for each book. */
  shifted = $state(false);
  zoom = $state(1);
  rotation = $state(0);
  magnifier = $state(false);
  lensZoom = $state(2.5);
  /** Guided View stops for the pages on screen, in reading order. */
  steps = $state<Step[] | null>(null);
  step = $state(-1); // -1 = the whole page or spread, then each stop
  /** A stop too tall to read whole at a good size is read in `parts` (set by Guided View), top to
   *  bottom; this is the one shown. LAST_PART stands for its last, however many there are. */
  part = $state(0);
  parts = $state(1);
  /** A page just turned to that will go straight to a panel, while its panels are still being
   *  found: Guided View keeps it dimmed for that moment instead of showing it whole. */
  holding = $state(false);
  /** The panel the book was left on, to go back to once the page's panels have come in. */
  resume = $state<GuidedSpot | null>(null);
  fullscreen = $state(false);
  /** Guided View has just been turned on, or a book opened in it: the first step onto a panel takes
   *  the page apart (see GuidedView). Once only; after that the camera just glides. */
  apart = $state(false);
  /** Set by Guided View: takes the page apart, then goes to its first panel. */
  takeApart: (() => void) | null = null;
  landOnLast = false; // stepping back into a page lands on its last panel
  /** A double-clicked point (page, and 0–1 across and down it) to zoom into once its panels load. */
  zoomAt: { page: number; x: number; y: number } | null = null;
  overlay = $state<Overlay>(null);
  /** The panel editor is showing a report what's wrong with a page's panels, not saving them. */
  reporting = $state(false);
  bookmarks = $state<number[]>([]);
  endCard = $state(false);
  /** At the end of a series, the book the end card offers from your pile (set by the reader). */
  fromPile: number | null = null;
  note = $state("");
  /** Your stars for this book, 1 to 5. */
  rating = $state<number | null>(null);
  /** The scrolling element of the current view, for Space to scroll before turning. */
  stage: HTMLElement | null = null;
  private noteTimer: ReturnType<typeof setTimeout> | undefined;
  private warm = new Map<string, { i: number; url: string; img: HTMLImageElement; bytes: number; ready: boolean }>();
  private warmBytes = 0;
  private prefetchQueue: { i: number; url: string; book: number; full: boolean }[] = [];
  private prefetchInFlight = 0;
  /** Decoded RGBA byte budget: ~160 MB on desktop, ~40 MB on mobile/remote browsers. */
  private get warmBudget() {
    return remote ? 40 * 1024 * 1024 : 160 * 1024 * 1024;
  }
  private get maxPrefetchInFlight() {
    return remote ? 2 : 3;
  }

  constructor(public hooks: { open: (id: number) => void; close: () => void; focusPage?: () => void }) {}

  get id() {
    return this.info?.comic.id ?? 0;
  }
  get rtl() {
    return this.info?.rtl ?? false;
  }
  get count() {
    return this.info?.pageCount ?? 0;
  }
  get last() {
    return Math.max(0, this.count - 1);
  }
  get guided() {
    return this.view.guided;
  }
  set guided(v: boolean) {
    this.view.guided = v;
    this.keep();
  }
  /** Spreads read right to left (J, or any manga). */
  get pairRtl() {
    return this.view.pairRtl;
  }
  get mode(): "guided" | "scroll" | "pages" {
    return this.guided ? "guided" : this.view.scroll ? "scroll" : "pages";
  }
  /** Two pages side by side, also while Guided View steps through them. */
  get double() {
    return this.view.double && this.mode !== "scroll";
  }

  /** Every book reads this way from now on. */
  private keep() {
    const info = this.info;
    // A webtoon's scrolling is its own: reading one doesn't set every book scrolling.
    if (info && !info.webtoon) keepView(this.view, this.rtl);
  }
  /** Turning direction on screen: manga, or a spread set to read right to left. */
  get flipped() {
    return this.rtl || (this.double && this.pairRtl);
  }

  load(info: ReaderInfo) {
    // Page sizes and decoded pages belong to the previous book. Cleared here, together with the
    // switch, so the old book's pages can't measure themselves into the new one in between.
    this.dims = {};
    this.decoded = {};
    for (const w of this.warm.values()) {
      if (!w.img.complete) w.img.src = "";
    }
    this.warm.clear();
    this.warmBytes = 0;
    this.prefetchQueue = [];
    this.prefetchInFlight = 0;
    this.info = info;
    if (info.startDims) this.dims[info.startPage] = { w: info.startDims[0], h: info.startDims[1] };
    if (info.nextDims && info.startPage + 1 < info.pageCount) {
      this.dims[info.startPage + 1] = { w: info.nextDims[0], h: info.nextDims[1] };
    }
    this.bookmarks = info.bookmarks;
    this.rating = info.comic.rating ?? null;
    this.view = viewFor(info.rtl, info.webtoon);
    this.shifted = !info.external && shiftedBooks().includes(info.comic.id);
    this.step = -1;
    this.part = 0;
    this.endCard = false;
    this.solo = false;
    // A book left on a panel opens on that panel, in Guided View, as long as it still opens on that
    // page (it may since have been finished, or marked unread).
    const spot = info.guidedSpot;
    const wasGuided = this.view.guided;
    if (spot) this.view.guided = true;
    this.page = this.align(info.startPage);
    this.resume = spot && this.shown.includes(spot.page) ? spot : null;
    if (!this.resume) this.view.guided = wasGuided;
    this.apart = this.view.guided && !this.resume;
    this.openedAt = this.page;
    // Pages drawn before the book was opened are there on the first frame (see ready.ts).
    for (const p of takeReady(info.comic.id)) this.noteDecoded(p.page, p.url, p.img, p.url.includes("/page/"));
    this.seek++;
  }

  /** The panel Guided View is on, to come back to; null on a whole page or out of Guided View;
   *  undefined while the page's panels are still coming in, when there's no telling. */
  get spot(): GuidedSpot | null | undefined {
    if (this.mode !== "guided") return null;
    if (!this.steps) return undefined;
    const s = this.steps[this.step];
    if (!s) return null;
    const panel = this.steps.slice(0, this.step).filter((x) => x.page === s.page).length;
    return { page: s.page, panel, part: this.partShown };
  }

  /** The stop for a saved spot, among the stops now on screen; -1 if it's no longer there (the page's
   *  panels may have been edited since). */
  stopOf(spot: GuidedSpot) {
    const onPage = (this.steps ?? []).flatMap((s, i) => (s.page === spot.page ? [i] : []));
    return onPage[spot.panel] ?? -1;
  }

  // ---------- pages ----------

  wide(i: number) {
    const d = this.dims[i];
    return !!d && d.w > d.h * 1.05;
  }

  /** Where a page is shown from. Shown whole (fit to the page or its height, not zoomed, guided, or
   *  turned), a big page comes as its copy at screen height, which decodes several times faster;
   *  otherwise as it is, every pixel there for zooming in. */
  src(i: number) {
    const whole =
      this.mode !== "guided" &&
      (this.view.fit === "page" || this.view.fit === "height") &&
      this.zoom === 1 &&
      !this.magnifier &&
      this.rotation % 180 === 0;
    return whole ? screenUrl(this.id, i) : pageUrl(this.id, i);
  }

  /** Whether `src(i)` is already decoded in the warm pool (ready for frame-0 paint). */
  isWarm(i: number, url = this.src(i)): boolean {
    return !!this.decoded[url] || !!this.warm.get(`${i}:${url}`)?.ready;
  }

  /** Record a page element that finished decoding on screen so returning to it paints on frame 0. */
  noteDecoded(i: number, url: string, el: HTMLImageElement, isFull: boolean) {
    if (el.naturalWidth > 0 && el.naturalHeight > 0) {
      if (isFull || !this.dims[i]) this.dims[i] = { w: el.naturalWidth, h: el.naturalHeight };
      const key = `${i}:${url}`;
      const bytes = Math.max(1, el.naturalWidth * el.naturalHeight * 4);
      const prev = this.warm.get(key);
      if (prev) {
        this.warmBytes = Math.max(0, this.warmBytes - prev.bytes) + bytes;
        prev.bytes = bytes;
        prev.ready = true;
        this.warm.delete(key);
        this.warm.set(key, prev);
      } else {
        this.warm.set(key, { i, url, img: el, bytes, ready: true });
        this.warmBytes += bytes;
      }
      this.decoded[url] = true;
      this.evictWarm(key);
    }
  }

  private evictWarm(protectKey?: string) {
    const budget = this.warmBudget;
    const maxItems = remote ? 6 : 18;
    for (const [k, w] of this.warm) {
      if (this.warmBytes <= budget && this.warm.size <= maxItems) break;
      if (k === protectKey || this.shown.includes(w.i)) continue;
      if (!w.img.complete) w.img.src = "";
      this.warmBytes = Math.max(0, this.warmBytes - w.bytes);
      this.warm.delete(k);
      delete this.decoded[w.url];
    }
  }

  /** Load and decode a page before it's shown: its size pairs spreads correctly, and the decoded
   *  pixels make the turn instant instead of decoding a big scan the moment it appears. */
  measure(i: number) {
    if (i < 0 || i > this.last) return;
    const url = this.src(i);
    const full = url.includes("/page/");
    const key = `${i}:${url}`;
    const existing = this.warm.get(key);
    if (existing) {
      this.warm.delete(key);
      this.warm.set(key, existing);
      return;
    }
    if (this.prefetchQueue.some((q) => q.i === i && q.url === url)) return;
    this.prefetchQueue.push({ i, url, book: this.id, full });
    this.pumpPrefetch();
  }

  private pumpPrefetch() {
    while (this.prefetchInFlight < this.maxPrefetchInFlight && this.prefetchQueue.length > 0) {
      const next = this.prefetchQueue.shift()!;
      if (next.book !== this.id) continue;
      const key = `${next.i}:${next.url}`;
      if (this.warm.has(key)) continue;
      const img = new Image();
      const estBytes = 8 * 1024 * 1024;
      const entry = { i: next.i, url: next.url, img, bytes: estBytes, ready: false };
      this.warm.set(key, entry);
      this.warmBytes += estBytes;
      this.evictWarm(key);
      this.prefetchInFlight++;
      img.decoding = "async";
      img.src = next.url;
      img
        .decode()
        .then(() => {
          if (this.id !== next.book) return;
          const actual = Math.max(1, img.naturalWidth * img.naturalHeight * 4);
          if (this.warm.get(key) === entry) {
            this.warmBytes = Math.max(0, this.warmBytes - entry.bytes) + actual;
            entry.bytes = actual;
            entry.ready = true;
            this.decoded[next.url] = true;
            this.evictWarm(key);
          }
          // Preserve original dims when already known; only overwrite with full-res `/page/` dims.
          if (next.full || !this.dims[next.i]) {
            this.dims[next.i] = { w: img.naturalWidth, h: img.naturalHeight };
          }
        })
        .catch(() => {
          if (this.id === next.book && this.warm.get(key) === entry) {
            this.warmBytes = Math.max(0, this.warmBytes - entry.bytes);
            this.warm.delete(key);
            delete this.decoded[next.url];
          }
        })
        .finally(() => {
          this.prefetchInFlight = Math.max(0, this.prefetchInFlight - 1);
          this.pumpPrefetch();
        });
    }
  }

  /** The reader settled on page p: stop loading pages around where it was before. */
  settleAt(p: number) {
    const ahead = remote ? 2 : 5;
    const behind = remote ? 1 : 3;
    this.prefetchQueue = this.prefetchQueue.filter((q) => q.i - p <= ahead && p - q.i <= behind);
    for (const [key, w] of this.warm) {
      if (w.ready || (w.i - p <= ahead && p - w.i <= behind)) continue;
      w.img.src = "";
      this.warmBytes = Math.max(0, this.warmBytes - w.bytes);
      this.warm.delete(key);
      delete this.decoded[w.url];
    }
  }

  /** In double page mode, a page that can't share the screen: the last page, a wide page, or one
   *  whose neighbor is wide. (The cover, page 0, always stands alone too.) */
  private alone(p: number) {
    return p >= this.last || this.wide(p) || this.wide(p + 1) || (this.shifted && p === 1);
  }

  /** Move the double page pairs over by one page, or back. The page you're on stays on screen. */
  toggleShift() {
    if (!this.double) return;
    const here = this.shown[0];
    this.shifted = !this.shifted;
    if (!this.info?.external) {
      const others = shiftedBooks().filter((id) => id !== this.id);
      try {
        localStorage.setItem(SHIFTED, JSON.stringify(this.shifted ? [...others, this.id] : others));
      } catch {
        // Not remembered; it still shifts this time.
      }
    }
    this.goTo(here);
    this.say(this.shifted ? "Pairs shifted by one page" : "Pairs back as they were");
  }

  // ---------- chapters ----------

  get chapters() {
    return this.info?.chapters ?? [];
  }
  /** The chapter the first page on screen is in; null before the first one starts, or in a book
   *  whose pages don't say. */
  get chapterAt(): number | null {
    const list = this.chapters;
    let at: number | null = null;
    for (let k = 0; k < list.length && list[k].page <= this.shown[0]; k++) at = k;
    return at;
  }
  /** Go to the start of the next chapter, or back to the start of this one (the one before, from
   *  its first page). */
  chapterStep(dir: 1 | -1) {
    const list = this.chapters;
    if (!list.length) return;
    const at = this.chapterAt;
    let to: number;
    if (dir > 0) to = at === null ? 0 : at + 1;
    else to = at === null ? -1 : list[at].page < this.shown[0] ? at : at - 1;
    if (to < 0) return this.goTo(0);
    if (to >= list.length) return this.say("This is the last chapter");
    this.goTo(list[to].page);
  }

  /** Pages on screen, in reading order. */
  get shown(): number[] {
    const p = this.page;
    if (!this.double || p === 0 || this.solo || this.alone(p)) return [p];
    return [p, p + 1];
  }

  /** The pages that going to p would put on screen, in reading order. */
  spreadAt(p: number): number[] {
    const s = this.align(p);
    if (!this.double || s === 0 || this.alone(s)) return [s];
    return [s, s + 1];
  }

  /** The first page of the spread that holds p. Spreads are laid out from the cover on: 1–2, 3–4…,
   *  and every page standing alone shifts the pairs after it, so jumping, resuming and turning back
   *  all land on the same spreads as turning forward. */
  private align(p: number) {
    p = Math.max(0, Math.min(this.last, p));
    if (!this.double || p === 0) return p;
    let s = 1;
    for (;;) {
      const next = s + (this.alone(s) ? 1 : 2);
      if (p < next) return s;
      s = next;
    }
  }

  /** The spread before the one starting at p. Normally the laid-out one; but page sizes arrive as
   *  pages load, and a wide page found late can shift the layout under the reader, so never land
   *  on a spread that repeats a page just seen. */
  private backFrom(p: number) {
    if (p <= 1) return 0;
    const s = this.align(p - 1);
    const end = s === 0 || !this.double || this.alone(s) ? s : s + 1;
    if (end === p - 1) return s;
    // Pair the two pages before, or failing that show the one before by itself (see solo).
    return p - 2 >= 1 && !this.alone(p - 2) ? p - 2 : p - 1;
  }

  goTo(p: number) {
    this.step = -1;
    this.part = 0;
    this.endCard = false;
    this.solo = false;
    this.page = this.align(p);
    this.seek++;
  }

  next() {
    const info = this.info;
    if (!info) return;
    if (this.endCard) {
      const to = info.next?.id ?? this.fromPile;
      if (to) this.hooks.open(to);
      else this.hooks.close();
      return;
    }
    if (this.mode === "guided" && this.step >= 0 && this.partShown < this.parts - 1) {
      this.part = this.partShown + 1;
      return;
    }
    if (this.mode === "guided" && this.steps && this.step < this.steps.length - 1) {
      if (this.step < 0 && this.apart && this.takeApart) return this.takeApart();
      this.step++;
      this.part = 0;
      return;
    }
    const n = this.page + this.shown.length;
    if (n <= this.last) {
      this.step = -1;
      this.part = 0;
      this.solo = false;
      this.page = n;
      this.seek++;
    } else this.endCard = true;
  }

  prev() {
    if (!this.info) return;
    if (this.endCard) {
      this.endCard = false;
      return;
    }
    if (this.mode === "guided" && this.step >= 0 && this.partShown > 0) {
      this.part = this.partShown - 1;
      return;
    }
    // Without the whole-page stop, stepping back from the first panel goes to the page before.
    if (this.mode === "guided" && this.step > (prefs.guidedOverview || !this.steps?.length ? -1 : 0)) {
      this.step--;
      this.part = LAST_PART;
      return;
    }
    if (this.page > 0) {
      this.step = -1;
      this.part = LAST_PART;
      this.landOnLast = this.mode === "guided";
      const from = this.page;
      const to = this.backFrom(from);
      this.solo = this.double && to > 0 && to + 1 >= from && !this.alone(to);
      this.page = to;
      this.seek++;
    }
  }

  // Physical directions follow the reading direction.
  right() {
    if (this.flipped) this.prev();
    else this.next();
  }
  left() {
    if (this.flipped) this.next();
    else this.prev();
  }

  /** Space: scroll the page first if it doesn't fit, then turn. */
  forward() {
    const s = this.stage;
    if (s && this.mode !== "guided" && !this.endCard && s.scrollTop + s.clientHeight < s.scrollHeight - 4) {
      s.scrollBy({ top: s.clientHeight * 0.85, behavior: "smooth" });
      return;
    }
    if (this.mode === "scroll" && this.page >= this.last) {
      this.endCard = true;
      return;
    }
    this.next();
  }

  /** The last page in view, which is what progress should record. */
  get furthest() {
    return Math.max(...this.shown);
  }

  // ---------- view modes ----------

  setFit(f: Fit) {
    this.view.fit = f;
    this.zoom = 1;
    this.keep();
  }

  cycleFit() {
    const order: Fit[] = ["page", "height", "width", "full"];
    this.setFit(order[(order.indexOf(this.view.fit) + 1) % order.length]);
  }

  toggleScroll() {
    const v = this.view;
    v.scroll = !v.scroll;
    if (v.scroll) v.guided = false;
    this.resume = null;
    this.solo = false;
    this.rotation = 0;
    this.keep();
    this.seek++;
  }

  toggleDouble() {
    const v = this.view;
    if (this.double) v.double = false;
    else {
      v.double = true;
      v.scroll = false;
      v.pairRtl = this.rtl;
    }
    this.keep();
    this.goTo(this.page);
  }

  toggleMangaDouble() {
    const v = this.view;
    if (this.double && v.pairRtl) v.double = false;
    else {
      v.double = true;
      v.scroll = false;
      v.pairRtl = true;
    }
    this.keep();
    this.goTo(this.page);
  }

  /** The part of the current stop on screen. */
  get partShown() {
    return Math.min(this.part, this.parts - 1);
  }

  /** The stop for a point on a page: the smallest panel holding it, else the nearest; -1 if none. */
  stopAt(page: number, x: number, y: number) {
    const steps = this.steps ?? [];
    let best = -1;
    let bestScore = Infinity;
    steps.forEach((s, i) => {
      if (s.page !== page || !s.panel) return;
      const p = s.panel;
      const inside = x >= p.x && x <= p.x + p.w && y >= p.y && y <= p.y + p.h;
      const dist = Math.hypot(x - (p.x + p.w / 2), y - (p.y + p.h / 2));
      const score = inside ? p.w * p.h : 10 + dist;
      if (score < bestScore) [best, bestScore] = [i, score];
    });
    return best;
  }

  /** Double-click on the page: Guided View, at the panel under the pointer. */
  zoomInto(page: number, x: number, y: number) {
    if (this.mode === "guided" && this.steps) {
      const i = this.stopAt(page, x, y);
      // On the stop already shown, a double-click goes back out to the whole page.
      this.step = i === this.step ? -1 : i;
      this.part = 0;
      return;
    }
    this.zoomAt = { page, x, y };
    if (!this.guided) this.toggleGuided();
    this.apart = false;
  }

  toggleGuided() {
    this.guided = !this.guided;
    this.step = -1;
    this.part = 0;
    this.resume = null;
    this.apart = this.guided;
    if (this.guided) this.magnifier = false;
  }

  async setFullscreen(on: boolean) {
    if (remote) {
      // In a web browser, the page itself goes full screen (where the browser allows it).
      if (on) await document.documentElement.requestFullscreen?.().catch(() => {});
      else if (document.fullscreenElement) await document.exitFullscreen().catch(() => {});
      this.fullscreen = !!document.fullscreenElement;
      return;
    }
    await getCurrentWindow().setFullscreen(on);
    this.fullscreen = on;
  }

  rotate(by: number) {
    this.rotation = (this.rotation + by + 360) % 360;
  }

  zoomBy(f: number) {
    this.zoom = Math.max(0.25, Math.min(8, +(this.zoom * f).toFixed(3)));
  }

  // ---------- bookmarks ----------

  async toggleBookmark() {
    if (!this.info) return;
    const page = this.page;
    try {
      const on = await api.toggleBookmark(this.id, page);
      this.bookmarks = on ? [...this.bookmarks, page].sort((a, b) => a - b) : this.bookmarks.filter((b) => b !== page);
      this.say(on ? `Bookmarked page ${page + 1}` : `Removed the bookmark on page ${page + 1}`);
    } catch (e) {
      this.say(String(e));
    }
  }

  /** Give this book `stars`; the same again takes the rating away. */
  async rate(stars: number) {
    if (!this.info || this.info.external) return;
    const was = this.rating;
    const to = was === stars ? null : stars;
    this.rating = to;
    try {
      await api.rateBook(this.id, to);
      // On the end card the stars say it; while reading, a word does.
      if (!this.endCard) this.say(to ? `${"★".repeat(to)}${"☆".repeat(5 - to)}  ${STAR_WORDS[to - 1]}` : "Rating taken away");
    } catch (e) {
      this.rating = was;
      this.say(String(e));
    }
  }

  // ---------- files ----------

  async openFile() {
    const path = await open({
      title: "Open a comic",
      filters: COMIC_FILES,
    });
    if (typeof path === "string") this.openPath(path);
  }

  async openFolder() {
    const path = await open({ title: "Open a folder of images", directory: true });
    if (typeof path === "string") this.openPath(path);
  }

  private async openPath(path: string) {
    try {
      this.hooks.open(await api.openPath(path));
    } catch (e) {
      this.say(String(e));
    }
  }

  async savePage() {
    if (!this.info) return;
    const c = this.info.comic;
    const name = `${[c.seriesName.trim(), c.label].filter(Boolean).join(" ")} - ${String(this.page + 1).padStart(3, "0")}.jpg`;
    const dest = await save({ title: "Save page", defaultPath: name });
    if (!dest) return;
    try {
      await api.savePage(this.id, this.page, dest);
      this.say(`Saved page ${this.page + 1}`);
    } catch (e) {
      this.say(String(e));
    }
  }

  async extract(from: number, to: number) {
    const dir = await open({ title: "Choose a folder for the pages", directory: true });
    if (typeof dir !== "string") return;
    try {
      const n = await api.extractPages(this.id, from, to, dir);
      this.overlay = null;
      this.say(`Saved ${n} ${n === 1 ? "page" : "pages"}`);
    } catch (e) {
      this.say(String(e));
    }
  }

  // ---------- small things ----------

  say(text: string) {
    clearTimeout(this.noteTimer);
    this.note = text;
    this.noteTimer = setTimeout(() => (this.note = ""), 3000);
  }

  toggle(o: Exclude<Overlay, null>) {
    this.overlay = this.overlay === o ? null : o;
  }
}
