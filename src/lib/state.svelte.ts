import { api, remote, type BootInfo, type CollectionSummary, type Home, type ReadState, type SeriesSummary, type Suggestion } from "./api";
import type { IconName } from "./components/Icon.svelte";

export type Route =
  | { name: "home" }
  | { name: "collection"; id: number }
  /** `book`: the book to show first, instead of the one you're on. */
  | { name: "series"; id: number; book?: number }
  /** Everything by a creator, or with a character or team in it. */
  | { name: "people"; kind: "creator" | "character" | "arc"; value: string }
  /** Books that may be in the library twice. */
  | { name: "duplicates" }
  /** Books that wouldn't open: missing, damaged, empty, or a cover that won't load. */
  | { name: "health" }
  /** What your reading adds up to. */
  | { name: "stats" }
  /** Series and books you mean to read. */
  | { name: "wanted" }
  /** Your comic files: the drive, what's being added, deleted or moved, missing books, the file log. */
  | { name: "files" }
  | { name: "settings" };

/** `visit` tells two visits to the same page apart. */
type Entry = { route: Route; scroll: number; visit: number };

/** How many pages Back remembers; past that the oldest go, but never Home. */
const STEPS = 60;

class Nav {
  /** Where you've been, Home first: Back always ends there. */
  stack = $state<Entry[]>([{ route: { name: "home" }, scroll: 0, visit: 0 }]);
  private visits = 0;

  get current(): Route {
    return this.stack[this.stack.length - 1].route;
  }
  get visit() {
    return this.stack[this.stack.length - 1].visit;
  }
  /** Where Back goes. */
  get previous(): Route | undefined {
    return this.stack[this.stack.length - 2]?.route;
  }
  get canGoBack() {
    return this.stack.length > 1;
  }
  private here(r: Route) {
    return JSON.stringify(r) === JSON.stringify(this.current);
  }
  /** Opens a page, remembering this one and where you were on it. The page you're on opens afresh. */
  go(r: Route) {
    const next = { route: r, scroll: 0, visit: ++this.visits };
    if (this.here(r)) {
      this.stack[this.stack.length - 1] = next;
      return;
    }
    this.stack[this.stack.length - 1].scroll = window.scrollY;
    this.stack.push(next);
    if (this.stack.length > STEPS) this.stack.splice(1, 1);
  }
  /** Goes to one of the app's own pages. Home starts over; the page you're on goes back to its top. */
  root(r: Route) {
    const here = this.here(r);
    if (!here && r.name !== "home") return this.go(r);
    if (!here) this.leaving?.(r);
    const top = { route: r, scroll: 0, visit: here ? this.visit : ++this.visits };
    this.stack = r.name === "home" ? [top] : [...this.stack.slice(0, -1), top];
  }
  /** The page you're on isn't in the library anymore: on to the one before it. */
  gone(visit: number) {
    if (this.stack.length > 1 && this.visit === visit) this.stack.pop();
  }
  /** Set by a page that has something to do just before Back or Home takes it away. */
  leaving: ((to: Route) => void) | null = null;
  back() {
    if (this.stack.length < 2) return;
    this.leaving?.(this.previous!);
    this.stack.pop();
  }
  /** Views call this once their content is on screen, so Back lands where you left off. */
  restore() {
    const y = this.stack[this.stack.length - 1].scroll;
    if (y) requestAnimationFrame(() => window.scrollTo(0, y));
  }
}

export const nav = new Nav();

/** Bumped whenever library data may have changed, so views refetch. */
export const lib = $state({
  version: 0,
  scanning: false,
  hasRoot: true as boolean | null,
  /** Still on the welcome screen, after the folder's been chosen. */
  welcoming: false,
  collections: [] as CollectionSummary[],
  /** Whether `collections` has been fetched yet: nothing in it means no libraries only once it has. */
  collectionsLoaded: false,
  /** How many things are on Want to read. */
  wanted: 0,
  /** Most recently added series across all libraries, for the side panel. */
  recentlyAdded: [] as SeriesSummary[],
  /** Shared Home payload so Home and SidePanel never fire duplicate `home` IPCs for the same version. */
  home: null as Home | null,
  /** Why the last scan changed nothing (drive missing), or what it held back. Shown in the top bar. */
  notice: "",
  /** A few words for the top bar; the full notice is its tooltip and appears in Settings. */
  noticeLabel: "",
  /** Settings was opened from the notice: show its Library section, where the notice is. */
  toLibrary: false,
});

/** Features in Settings' Beta section, as last saved. */
export const beta = $state({ storyArcs: false });

let bootReq: Promise<BootInfo | null> | null = null;
let bootStarted = false;

/** Single startup payload, reusing the early IPC kicked off in `app.html` when available. */
export function loadBoot(): Promise<BootInfo | null> {
  if (!bootStarted) {
    bootStarted = true;
    const w = typeof window !== "undefined" ? (window as unknown as { __aionBoot?: Promise<BootInfo | null> }) : null;
    if (w?.__aionBoot) {
      bootReq = w.__aionBoot;
      delete w.__aionBoot;
    } else if (!remote) {
      bootReq = api.boot().catch(() => null);
    }
  }
  return bootReq ?? Promise.resolve(null);
}

let homeVersion = -1;
let homeReq: Promise<Home> | null = null;
let sugVersion = -1;
let sugDay = -1;
let sugReq: Promise<Suggestion[]> | null = null;

/** Deduplicated `api.home()` fetch shared by Home and SidePanel per `lib.version`. */
export function loadHome(): Promise<Home> {
  const version = lib.version;
  if (homeVersion === version && homeReq) return homeReq;
  homeVersion = version;
  const req = (
    version === 0 && !remote
      ? loadBoot().then((b) => (b ? b.home : api.home()))
      : api.home()
  ).then((h) => {
    if (homeVersion === version) lib.home = h;
    return h;
  });
  homeReq = req;
  req.catch(() => {
    if (homeReq === req) {
      homeReq = null;
      homeVersion = -1;
    }
  });
  return req;
}

/** Deduplicated `api.suggestions()` cached per `lib.version` and local calendar day. */
export function loadSuggestions(): Promise<Suggestion[]> {
  const version = lib.version;
  const day = Math.floor((Date.now() - new Date().getTimezoneOffset() * 60_000) / 86_400_000);
  if (sugVersion === version && sugDay === day && sugReq) return sugReq;
  sugVersion = version;
  sugDay = day;
  const req = api.suggestions();
  sugReq = req;
  req.catch(() => {
    if (sugReq === req) {
      sugReq = null;
      sugVersion = -1;
    }
  });
  return req;
}

export function dropSuggestion(seriesId: number) {
  if (!sugReq) return;
  const prev = sugReq;
  sugReq = prev.then((list) => list.filter((x) => x.seriesId !== seriesId));
}

/** The last change to what's read, offered back for a few seconds: Undo, or Ctrl+Z. */
export const undo = $state({ text: "", run: null as null | (() => Promise<void>) });
let undoTimer: ReturnType<typeof setTimeout> | undefined;
const UNDO_MS = 7000;

/** Mark something read, or take it off Continue reading, and offer to take it back. `after` runs
 *  once it's been taken back. */
export function undoable(text: string, change: () => Promise<ReadState[]>, after?: () => void) {
  return undoableWith(text, change, api.restoreReading, after);
}

/** Any change that returns how things were, and `restore` to put them back. */
export async function undoableWith<T>(text: string, change: () => Promise<T>, restore: (before: T) => Promise<void>, after?: () => void) {
  const before = await change();
  lib.version++;
  undo.text = text;
  undo.run = async () => {
    await restore(before);
    lib.version++;
    after?.();
  };
  holdUndo(false);
}

/** Something you did didn't work: said in the same bar, with no Undo. */
export function sayTrouble(why: string) {
  undo.text = why;
  undo.run = null;
  holdUndo(false);
}

export function takeBack() {
  const run = undo.run;
  dropUndo();
  return run?.();
}

export function dropUndo() {
  clearTimeout(undoTimer);
  undo.text = "";
  undo.run = null;
}

/** The pointer over the bar keeps it up. */
export function holdUndo(hold: boolean) {
  clearTimeout(undoTimer);
  if (!hold && undo.text) undoTimer = setTimeout(dropUndo, UNDO_MS);
}

export const reader = $state({
  id: null as number | null,
  /** The image the reader grew out of, so it can shrink back into it. */
  from: null as HTMLImageElement | null,
  /** The book's cover on screen, which opens like a book, when `from` isn't it. */
  cover: null as HTMLImageElement | null,
});

export function openReader(id: number, from: HTMLImageElement | null = null, cover: HTMLImageElement | null = null) {
  reader.from = from;
  reader.cover = cover ?? from;
  reader.id = id;
}

export const search = $state({ open: false });

/** The book whose details are being edited, and the series being matched on Comic Vine. */
export const sheets = $state({
  folders: null as { initial: "auto" | "series" | "libraries"; onapplied?: () => void } | null,
  editing: null as number | null,
  /** With `comicId`, just that one book is matched (`label` names it; `count`: how many books of its format the series has). */
  matching: null as { seriesId: number; isManga: boolean; name: string; comicId?: number; comicIds?: number[]; label?: string; count?: number; others?: boolean } | null,
  /** Closing the window while another device can read (see SharingSheet). */
  closing: false,
});

export type MenuItem =
  | {
      label: string;
      action?: () => void;
      /** A list that opens beside this item (then there's no action of its own). */
      items?: MenuItem[];
      /** Keyboard shortcut shown on the right. */
      hint?: string;
      /** Toggle state: true shows a tick, false reserves the space. */
      checked?: boolean;
      disabled?: boolean;
      /** Drawn beside it. */
      icon?: IconName;
      /** One of the menu's most-used actions: in the row of icons along its top, under `short`. */
      quick?: boolean;
      short?: string;
    }
  | "separator";

export const menu = $state({
  open: false,
  x: 0,
  y: 0,
  items: [] as MenuItem[],
});

/** `anywhere`: this menu works from another device too (the reader's tools). The library's menus
 *  (mark read, hide, edit details…) are for the PC only. */
export function showMenu(e: MouseEvent, items: MenuItem[], anywhere = false) {
  e.preventDefault();
  e.stopPropagation();
  if (remote && !anywhere) return;
  menu.x = e.clientX;
  menu.y = e.clientY;
  menu.items = items;
  menu.open = true;
}
