import { addItems } from "./add.svelte";
import { files } from "./files.svelte";
import { api, unitWord, type SeriesSummary } from "./api";
import { lib, showMenu, undoableWith, type MenuItem } from "./state.svelte";

/** What the Remove box is asking about: some books, a series or a library. */
export type RemoveTarget = {
  books?: number[];
  series?: number;
  library?: number;
  title: string;
  /** How many books that is, in words. */
  detail: string;
  /** What "delete" takes: "the file", "the folder"... */
  what: string;
  /** The page you're on won't be there afterward. */
  leaves?: boolean;
  /** Straight to deleting (the trash button), past the choice of hiding or deleting. */
  deleteNow?: boolean;
};

export const removing = $state({ target: null as RemoveTarget | null });

export type Direction = "comic" | "manga" | "webtoon";
export type Reading = Direction | null;

/** The ways a series can read, with what usually reads that way. */
export const DIRECTIONS = [
  { key: "comic", name: "Left to right", for: "most comics", icon: "readLtr" },
  { key: "manga", name: "Right to left", for: "manga", icon: "readRtl" },
  { key: "webtoon", name: "Top to bottom", for: "manhwa and webtoons", icon: "readDown" },
] as const;

/** How a series reads, or a whole library's series: worked out, or what you say. */
export function readAsItems(current: Reading | undefined, pick: (r: Reading) => Promise<unknown>): MenuItem[] {
  const choose = (r: Reading) => () => pick(r).then(() => lib.version++);
  return [
    { label: "Automatic", checked: current === null, action: choose(null) },
    "separator",
    ...DIRECTIONS.map((d) => ({ label: `${d.name}: ${d.for}`, checked: current === d.key, action: choose(d.key) })),
  ];
}

/** Put a series or one book on Want to read, or take it off (which can be taken back). `name` says
 *  what it is, for the Undo bar. */
export async function want(t: { series?: number; book?: number }, on: boolean, name: string) {
  if (on) {
    await api.setWanted(t, true);
    lib.version++;
  } else {
    await undoableWith(`${name} taken off Want to read`, () => api.setWanted(t, false), () => api.setWanted(t, true));
  }
}

/** The Want to read line of a series' or book's menu. */
export function wantItem(t: { series?: number; book?: number }, on: boolean, name: string): Exclude<MenuItem, "separator"> {
  return on
    ? { label: "Take off Want to read", icon: "bookmark", action: () => want(t, false, name) }
    : { label: "Want to read", icon: "bookmarkOutline", action: () => want(t, true, name) };
}

/** A series' menu, when it's right-clicked anywhere but its own page. */
export function seriesMenu(e: MouseEvent, s: SeriesSummary, here: boolean) {
  const name = s.name.trim();
  showMenu(e, [
    // A series read all through has nothing left to want.
    ...(s.readCount < s.count || s.wanted ? [wantItem({ series: s.id }, s.wanted, name), "separator" as const] : []),
    { label: `Add ${unitWord(s.isManga, 2)}`, icon: "plus", items: addItems({ series: s.id, title: name }) },
    { label: "Reading direction", icon: "readRtl", items: readAsItems(s.reading, (r) => api.setSeriesReading(s.id, r)) },
    "separator",
    { label: "Move to another library…", icon: "move", action: () => (files.move = { series: s.id, title: name, library: libraryOf(s.id) }) },
    { label: "Remove…", icon: "bin", action: () => (removing.target = { series: s.id, title: name, detail: `${s.count.toLocaleString()} ${unitWord(s.isManga, s.count)}`, what: "its files", leaves: here }) },
  ]);
}

/** The library a series is in, from what's been loaded of the libraries. */
let seriesHome = new Map<number, number>();
export function noteLibrary(collection: number, series: number[]) {
  for (const s of series) seriesHome.set(s, collection);
}
function libraryOf(series: number): number | undefined {
  return seriesHome.get(series);
}

/** A library's menu, wherever it's right-clicked or its ⋯ pressed. */
export function libraryMenu(
  e: MouseEvent,
  c: { id: number; name: string; seriesCount: number; comicCount: number; reading?: Reading },
  here: boolean,
) {
  const series = c.seriesCount === 1 ? "1 series" : `${c.seriesCount.toLocaleString()} series`;
  const books = c.comicCount === 1 ? "1 book" : `${c.comicCount.toLocaleString()} books`;
  showMenu(e, [
    { label: "Add a series", icon: "plus", items: addItems({ collection: c.id, title: c.name }) },
    { label: "Reading direction", icon: "readRtl", items: readAsItems(c.reading, (r) => api.setLibraryReading(c.id, r)) },
    "separator",
    { label: "Remove…", icon: "bin", action: () => (removing.target = { library: c.id, title: c.name, detail: `${series}, ${books}`, what: "everything in it", leaves: here }) },
  ]);
}
