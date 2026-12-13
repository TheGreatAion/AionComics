// Every reader tool, once. The menu, the shortcuts sheet and key handling all read this table.

import { remote } from "$lib/api";
import type { MenuItem } from "$lib/state.svelte";
import type { IconName } from "$lib/components/Icon.svelte";
import type { Ctl } from "./ctl.svelte";
import { pretty } from "./keys";
import { prefs, savePrefs } from "./prefs.svelte";
import { startReport } from "$lib/report/report.svelte";

export type Action = {
  id: string;
  label: string;
  /** Menu section; a separator goes between sections. */
  group: string;
  keys: string[];
  run: (c: Ctl) => void;
  checked?: (c: Ctl) => boolean;
  enabled?: (c: Ctl) => boolean;
  /** Keys-only actions (arrows, Space) stay out of the menu. */
  hidden?: boolean;
};

const pagesOnly = (c: Ctl) => c.mode === "pages";
const library = (c: Ctl) => !c.info?.external;

export const ACTIONS: Action[] = [
  { id: "open", label: "Open…", group: "file", keys: ["o"], run: (c) => c.openFile() },
  { id: "openFolder", label: "Open folder…", group: "file", keys: ["ctrl+o"], run: (c) => c.openFolder() },
  { id: "save", label: "Save page…", group: "file", keys: ["ctrl+s"], run: (c) => c.savePage() },
  { id: "extract", label: "Extract pages…", group: "file", keys: ["ctrl+e"], run: (c) => c.toggle("extract") },

  {
    id: "prevComic",
    label: "Previous book",
    group: "books",
    keys: ["ctrl+ArrowLeft"],
    run: (c) => c.info?.prevId && c.hooks.open(c.info.prevId),
    enabled: (c) => !!c.info?.prevId,
  },
  {
    id: "nextComic",
    label: "Next book",
    group: "books",
    keys: ["ctrl+ArrowRight"],
    run: (c) => c.info?.next && c.hooks.open(c.info.next.id),
    enabled: (c) => !!c.info?.next,
  },

  { id: "prev", label: "Previous page", group: "pages", keys: ["PageUp", "Backspace"], run: (c) => c.prev() },
  { id: "next", label: "Next page", group: "pages", keys: ["Space", "PageDown"], run: (c) => c.forward() },
  { id: "left", label: "Turn left", group: "pages", keys: ["ArrowLeft"], run: (c) => c.left(), hidden: true },
  { id: "right", label: "Turn right", group: "pages", keys: ["ArrowRight"], run: (c) => c.right(), hidden: true },
  { id: "first", label: "First page", group: "pages", keys: ["Home"], run: (c) => c.goTo(0), hidden: true },
  { id: "last", label: "Last page", group: "pages", keys: ["End"], run: (c) => c.goTo(c.last), hidden: true },
  { id: "goto", label: "Go to page…", group: "pages", keys: ["g"], run: (c) => c.hooks.focusPage?.() },
  {
    id: "prevChapter",
    label: "Previous chapter",
    group: "pages",
    keys: ["["],
    run: (c) => c.chapterStep(-1),
    enabled: (c) => c.chapters.length > 0,
  },
  {
    id: "nextChapter",
    label: "Next chapter",
    group: "pages",
    keys: ["]"],
    run: (c) => c.chapterStep(1),
    enabled: (c) => c.chapters.length > 0,
  },
  {
    id: "flow",
    label: "Page strip",
    group: "pages",
    keys: ["s"],
    run: (c) => c.toggle("flow"),
    checked: (c) => c.overlay === "flow",
  },

  {
    id: "fitHeight",
    label: "Fit height",
    group: "fit",
    keys: ["h"],
    run: (c) => c.setFit("height"),
    checked: (c) => c.view.fit === "height",
  },
  {
    id: "fitWidth",
    label: "Fit width",
    group: "fit",
    keys: ["f"],
    run: (c) => c.setFit("width"),
    checked: (c) => c.view.fit === "width",
  },
  {
    id: "fitPage",
    label: "Fit page",
    group: "fit",
    keys: ["p"],
    run: (c) => c.setFit("page"),
    checked: (c) => c.view.fit === "page",
  },
  {
    id: "fullSize",
    label: "Full size",
    group: "fit",
    keys: ["w"],
    run: (c) => c.setFit("full"),
    checked: (c) => c.view.fit === "full",
  },
  {
    id: "scroll",
    label: "Continuous scroll",
    group: "fit",
    keys: ["shift+c"],
    run: (c) => c.toggleScroll(),
    checked: (c) => c.view.scroll,
  },

  {
    id: "rotateLeft",
    label: "Rotate left",
    group: "layout",
    keys: ["l"],
    run: (c) => c.rotate(-90),
    enabled: pagesOnly,
  },
  {
    id: "rotateRight",
    label: "Rotate right",
    group: "layout",
    keys: ["r"],
    run: (c) => c.rotate(90),
    enabled: pagesOnly,
  },
  {
    id: "double",
    label: "Two pages",
    group: "layout",
    keys: ["d"],
    run: (c) => c.toggleDouble(),
    checked: (c) => c.double,
  },
  {
    id: "doubleManga",
    label: "Two pages, right to left",
    group: "layout",
    keys: ["j"],
    run: (c) => c.toggleMangaDouble(),
    checked: (c) => c.double && c.pairRtl,
  },
  {
    id: "shiftPairs",
    label: "Shift pairs by one page",
    group: "layout",
    keys: ["shift+d"],
    run: (c) => c.toggleShift(),
    checked: (c) => c.double && c.shifted,
    enabled: (c) => c.double,
  },

  {
    id: "magnifier",
    label: "Magnifying glass",
    group: "zoom",
    keys: ["z"],
    run: (c) => (c.magnifier = !c.magnifier),
    checked: (c) => c.magnifier,
    enabled: pagesOnly,
  },
  { id: "zoomIn", label: "Zoom in", group: "zoom", keys: ["+", "="], run: (c) => c.zoomBy(1.25), enabled: (c) => c.mode !== "guided" },
  { id: "zoomOut", label: "Zoom out", group: "zoom", keys: ["-"], run: (c) => c.zoomBy(0.8), enabled: (c) => c.mode !== "guided" },
  { id: "zoomReset", label: "Reset zoom", group: "zoom", keys: ["ctrl+0"], run: (c) => (c.zoom = 1) },

  {
    id: "bookmark",
    label: "Bookmark this page",
    group: "marks",
    keys: ["ctrl+m"],
    run: (c) => c.toggleBookmark(),
    checked: (c) => c.bookmarks.includes(c.page),
    enabled: library,
  },
  {
    id: "bookmarks",
    label: "Show bookmarks",
    group: "marks",
    keys: ["m"],
    run: (c) => c.toggle("bookmarks"),
    checked: (c) => c.overlay === "bookmarks",
    enabled: library,
  },

  {
    id: "guided",
    label: "Guided View",
    group: "guided",
    keys: ["v"],
    run: (c) => c.toggleGuided(),
    checked: (c) => c.guided,
  },
  {
    id: "editPanels",
    label: "Edit panels on this page",
    group: "guided",
    keys: ["e"],
    run: (c) => c.toggle("editor"),
    checked: (c) => c.overlay === "editor",
    enabled: library,
  },

  {
    id: "fullscreen",
    label: "Full screen",
    group: "view",
    keys: ["F11", "alt+Enter"],
    run: (c) => c.setFullscreen(!c.fullscreen),
    checked: (c) => c.fullscreen,
  },
  {
    id: "info",
    label: "Keep page number visible",
    group: "view",
    keys: ["i"],
    run: () => {
      prefs.info = !prefs.info;
      savePrefs();
    },
    checked: () => prefs.info,
  },
  { id: "shortcuts", label: "Keyboard shortcuts", group: "app", keys: ["?", "F1"], run: (c) => c.toggle("shortcuts") },
  { id: "options", label: "Options", group: "app", keys: ["c"], run: (c) => c.toggle("options") },
  { id: "report", label: "Report a bug…", group: "app", keys: ["ctrl+shift+f"], run: () => startReport("bug") },
  { id: "close", label: "Back to library", group: "close", keys: ["Escape"], run: (c) => c.hooks.close() },
  // Rate the book you're reading: 1 to 5 stars, the same number again to take it away.
  ...[1, 2, 3, 4, 5].map(
    (n): Action => ({ id: `rate${n}`, label: `Rate ${n} ${n === 1 ? "star" : "stars"}`, group: "books", keys: [String(n)], run: (c) => c.rate(n), enabled: library, hidden: true }),
  ),
];

/** Keys in effect for an action: the user's override, or the default. */
/** "Ch. 421 · Herculopolis High", or "Ch. 13". */
export const chapterName = (ch: { number: string; title: string | null }) => (ch.title ? `Ch. ${ch.number} · ${ch.title}` : `Ch. ${ch.number}`);

export const keysFor = (a: Action, overrides: Record<string, string[]>) => overrides[a.id] ?? a.keys;

/** A finger, not a mouse and keyboard: a phone or tablet. */
const touch = () => typeof matchMedia === "function" && matchMedia("(pointer: coarse)").matches;

/** Tools that need this PC's files or change what's kept about a book: left out when reading from another device. */
export const PC_ONLY = new Set(["open", "openFolder", "save", "extract", "editPanels", "report"]);
/** Tools for a keyboard and mouse: left out on a phone or tablet. */
const POINTER_ONLY = new Set(["shortcuts", "magnifier"]);

/** The reader menu's icons, by action. */
const MENU_ICON: Partial<Record<string, IconName>> = {
  open: "files",
  openFolder: "folder",
  save: "arrived",
  extract: "strip",
  prevComic: "prevBook",
  nextComic: "nextBook",
  prev: "arrowLeft",
  next: "arrowRight",
  goto: "goto",
  prevChapter: "chevronLeft",
  nextChapter: "chevronRight",
  flow: "strip",
  fitHeight: "fitHeight",
  fitWidth: "fitWidth",
  fitPage: "fitPage",
  fullSize: "fullSize",
  scroll: "scroll",
  rotateLeft: "rotateLeft",
  rotateRight: "rotateRight",
  double: "double",
  doubleManga: "doubleRtl",
  shiftPairs: "shiftPairs",
  magnifier: "magnifier",
  zoomIn: "zoomIn",
  zoomOut: "zoomOut",
  zoomReset: "undo",
  bookmark: "bookmarkOutline",
  bookmarks: "bookmarks",
  guided: "guided",
  editPanels: "editPanels",
  fullscreen: "fullscreen",
  shortcuts: "keyboard",
  options: "options",
  report: "bug",
  close: "back",
};
/** The reader menu's row along its top, with their words there. */
const MENU_QUICK: Record<string, string> = { prev: "Previous", next: "Next", goto: "Go to page", bookmark: "Bookmark", close: "Library" };

/** Groups folded into a list of their own, to keep the menu short: the rest are used while reading. */
const FOLDED: Record<string, { label: string; icon: IconName }> = {
  file: { label: "File", icon: "files" },
  fit: { label: "Fit", icon: "fitPage" },
  layout: { label: "Layout", icon: "double" },
  zoom: { label: "Zoom", icon: "zoomIn" },
};

export function menuItems(c: Ctl, overrides: Record<string, string[]>): MenuItem[] {
  const items: MenuItem[] = [];
  let group = "";
  let fold: { label: string; icon: IconName; items: MenuItem[] } | null = null;
  let fit: Exclude<MenuItem, "separator"> | null = null;
  for (const a of ACTIONS) {
    if (a.hidden || (remote && PC_ONLY.has(a.id)) || (touch() && POINTER_ONLY.has(a.id))) continue;
    if (remote && a.id === "fullscreen" && !document.fullscreenEnabled) continue;
    if (a.group !== group) {
      // Folded lists sit together, with no line between them.
      if (group && !(FOLDED[group] && FOLDED[a.group])) items.push("separator");
      group = a.group;
      fold = FOLDED[group] ? { ...FOLDED[group], items: [] } : null;
      if (fold) {
        const entry = { label: fold.label, icon: fold.icon, items: fold.items };
        items.push(entry);
        if (group === "fit") fit = entry;
      }
    }
    const keys = keysFor(a, overrides);
    // Next/previous show their arrow, which depends on the reading direction.
    const arrow = a.id === "next" ? (c.flipped ? "ArrowLeft" : "ArrowRight") : a.id === "prev" ? (c.flipped ? "ArrowRight" : "ArrowLeft") : null;
    const item: MenuItem = {
      label: a.label,
      // No keys to show on a phone or tablet.
      hint: touch() ? undefined : arrow ? pretty(arrow) : keys[0] ? pretty(keys[0]) : undefined,
      checked: a.checked ? a.checked(c) : false,
      disabled: a.enabled ? !a.enabled(c) : false,
      icon: MENU_ICON[a.id],
      quick: a.id in MENU_QUICK,
      short: MENU_QUICK[a.id],
      action: () => a.run(c),
    };
    (fold ? fold.items : items).push(item);
    // The chapters themselves, to jump straight to one, after the page strip.
    if (a.id === "flow" && c.chapters.length) {
      const at = c.chapterAt;
      items.push({
        label: "Chapters",
        icon: "order",
        items: c.chapters.map((ch, k) => ({
          label: chapterName(ch),
          hint: String(ch.page + 1),
          checked: k === at,
          action: () => c.goTo(ch.page),
        })),
      });
    }
  }
  // What the page is fitted to shows beside Fit: "Fit  Page".
  const on = fit?.items?.find((i) => i !== "separator" && i.checked);
  if (fit && on && on !== "separator") fit.hint = on.label.replace(/^Fit (\w)/, (_, ch: string) => ch.toUpperCase());
  return items;
}
