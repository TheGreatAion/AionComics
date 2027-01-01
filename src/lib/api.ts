import { invoke } from "@tauri-apps/api/core";
import { SvelteMap } from "svelte/reactivity";
import { gate } from "./gate.svelte";

export { gate };

/** Opened in a web browser on another device (see remote.rs), not in AionComics' own window. */
export const remote = typeof window !== "undefined" && !("__TAURI_INTERNALS__" in window);

/** Ask AionComics for something: through the window, or from another device over the network. */
async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!remote) return invoke<T>(cmd, args);
  const send = () =>
    fetch(`/api/${cmd}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(args ?? {}),
    });
  // A phone on Wi-Fi drops the odd request (waking up, switching networks): one more try first.
  const res = await send()
    .catch(() => new Promise((r) => setTimeout(r, 700)).then(send))
    .catch(() => {
      throw "Can't reach AionComics. Is the PC on, and AionComics open?";
    });
  if (res.status === 401) gate.locked = true;
  const body = await res.json().catch(() => null);
  if (!res.ok) throw typeof body === "string" ? body : `Something went wrong (${res.status})`;
  return body as T;
}

/** On another device, a problem the page ran into goes to a log on the PC (remote.log beside the
 *  library database): a phone's browser shows no errors of its own. A few per visit at most. */
let reported = 0;
export function report(what: unknown) {
  const text = what instanceof Error ? `${what.message} ${what.stack ?? ""}` : String(what);
  if (!remote || reported++ >= 20 || text === "Type the code") return;
  const where = `${location.pathname} ${innerWidth}x${innerHeight} ${navigator.userAgent}`;
  fetch("/api/report", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ text: `${text} | ${where}` }),
  }).catch(() => {});
}

/** On another device: whether it's in yet, and typing the code to get in. */
export const door = {
  logout: async () => {
    await call("logout", {});
    location.reload();
  },
  check: async () => {
    const res = await fetch("/api/hello", { cache: "no-store" });
    gate.locked = res.status === 401;
  },
  enter: async (code: string) => {
    const res = await fetch("/api/login", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ code }),
    });
    if (!res.ok) throw (await res.json().catch(() => null)) ?? "That didn't work.";
    gate.locked = false;
  },
};

export interface ComicCard {
  id: number;
  label: string;
  title: string | null;
  year: string | null;
  seriesId: number;
  seriesName: string;
  currentPage: number;
  numPages: number | null;
  read: boolean;
  isManga: boolean;
  /** Cover height / width. */
  coverRatio: number | null;
  lastReadAt: number | null;
  /** The color the cover reads as, "#rrggbb", once worked out. */
  coverColor: string | null;
  /** On the series page: the book's format, and the issues a collection holds ("#13–18"). */
  /** On the series page: the tab it's under ("folder:" and its subfolder). */
  edition?: string;
  /** On the series page: its format. */
  format?: EditionKind;
  collects?: string;
  /** On the series page: what an annual or special follows in the story ("#12"). */
  after?: string;
  /** Your stars for it, 1 to 5. */
  rating: number | null;
}

export type EditionKind = "volume" | "issue" | "chapter" | "collection" | "deluxe" | "omnibus" | "annual" | "special";

/** A book that wouldn't open: what's known about it without opening it. */
export interface BookTrouble {
  title: string;
  fileName: string;
  kind: "drive" | "missing" | "damaged";
  canShow: boolean;
  next: ComicCard | null;
}

/** A name a search found: a creator, a character or team, or a story arc. */
export interface NameHit {
  name: string;
  books: number;
  coverId: number;
  /** How closely it matches, the closest lowest. */
  close: number;
}

export interface SearchHits {
  series: SeriesSummary[];
  books: ComicCard[];
  creators: NameHit[];
  characters: NameHit[];
  arcs: NameHit[];
  /** The book you're partway through in the first series, if you are. */
  topReading: ComicCard | null;
}

export type PeopleKind = "creator" | "character" | "arc";

/** One format of a series ("Volumes", "Issues", "Annuals"…), its books in their subfolders; or, as
 *  "order", all of them together in the order the story runs. */
/** A book's reading state before a change, so the change can be undone. */
/** A book's format as set by hand (null: sorted automatically), for Undo. */
export interface EditionState {
  id: number;
  kind: EditionKind | null;
}

export interface ReadState {
  id: number;
  read: boolean;
  currentPage: number;
  lastReadAt: number | null;
  hiddenAt: number | null;
}

export interface Edition {
  /** Which tab: "folder:" and the series' subfolder it is ("folder:" for the series' own folder), or "order". */
  kind: string;
  name: string;
  /** The folder's own name, when you've given the tab another. */
  folderName: string | null;
  /** The format most of its books are. */
  format: EditionKind | "order";
  sections: { name: string; comics: ComicCard[] }[];
  /** Issue numbers missing from the run, when only a few are. */
  missing: number[];
}

export interface Home {
  continueReading: ComicCard[];
  pickUpAgain: ComicCard[];
}

/** A copy of the library database: reading progress, bookmarks, panel edits and metadata. */
export interface BackupCounts {
  books: number;
  read: number;
  bookmarks: number;
  ratings: number;
  matched: number;
  edits: number;
  panels: number;
  wanted: number;
}

export interface RestorePreview {
  token: number;
  source: string;
  backup: BackupCounts;
  root: string | null;
  artwork: number;
  preferences: boolean;
  comparison: null | {
    current: BackupCounts;
    matched: number;
    newer: number;
    added: number;
    missing: number;
    conflicts: number;
    examples: string[];
  };
}

export interface Backup {
  reason: string;
  pinned: boolean;
  label: string;
  verifiedAt: number | null;
  failed: boolean;
  counts: BackupCounts | null;
  name: string;
  /** Unix seconds. */
  madeAt: number;
  size: number;
}

export interface BackupDestination {
  folder: string | null;
  latest: number | null;
  error: string | null;
}

export interface CollectionSummary {
  id: number;
  name: string;
  isManga: boolean;
  seriesCount: number;
  comicCount: number;
  /** How you've said its series read, if you have. */
  reading: "comic" | "manga" | "webtoon" | null;
  /** Covers for its panel on Home: each series' first book, the most recently read first, then more
   *  books of the same series when there are few of them. */
  covers: number[];
}

export interface NavInfo {
  collections: CollectionSummary[];
  /** How many things are on Want to read. */
  wanted: number;
  /** The most recently added series across all libraries, for the side panel. */
  recentlyAdded: SeriesSummary[];
}

export interface BootInfo {
  home: Home;
  nav: NavInfo;
  hasRoot: boolean;
  scanning: boolean;
  storyArcs: boolean;
  testHome: boolean;
  openRequest: string | null;
}

/** Your Want to read list, the last put on first; `seriesAt` and `booksAt` say when each went on. */
export interface WantList {
  series: SeriesSummary[];
  seriesAt: number[];
  books: ComicCard[];
  booksAt: number[];
}

export interface SeriesSummary {
  group?: string;
  id: number;
  name: string;
  isManga: boolean;
  count: number;
  readCount: number;
  inProgress: boolean;
  coverId: number | null;
  coverRatio: number | null;
  lastReadAt: number | null;
  lastAddedAt: number | null;
  /** The first book's cover color, "#rrggbb". */
  coverColor: string | null;
  /** Whether that cover's print (for behind the collection's name) is made yet. */
  printed: boolean;
  /** How you've said this series reads, if you have. */
  reading: "comic" | "manga" | "webtoon" | null;
  /** On your Want to read list (and not started since). */
  wanted: boolean;
  /** Whether its cover is made already (library pages only). */
  coverReady: boolean;
  /** Your stars for it: your own rating of the series, else the average of its books you rated. */
  stars: number | null;
}

export interface CollectionView {
  id: number;
  name: string;
  isManga: boolean;
  series: SeriesSummary[];
}

export interface SeriesView {
  id: number;
  name: string;
  collectionId: number;
  collectionName: string;
  isManga: boolean;
  /** Its books whose cover is already printed: those show at once behind its name. */
  printed: number[];
  /** How you've said this series reads, if you have. */
  reading: "comic" | "manga" | "webtoon" | null;
  writer: string | null;
  /** Penciller or artist, when known. */
  artist: string | null;
  publisher: string | null;
  years: string | null;
  synopsis: string | null;
  sections: { name: string; comics: ComicCard[] }[];
  editions: Edition[];
  /** The order you've put its formats in, if you have. The first one is what the series opens on. */
  formatOrder: string[] | null;
  backfill: { beforeId: number; beforeLabel: string; count: number } | null;
  /** The Comic Vine series this one is matched to. */
  cvVolumeId: string | null;
  /** On your Want to read list, and which of its books are on it by themselves. */
  wanted: boolean;
  wantedBooks: number[];
  /** Issues (or manga volumes) out on Comic Vine past the last one here: "19", "20". */
  newIssues: string[];
  stars: SeriesStars;
}

/** A series' rating: your own, and the average of its books you rated (once two are). */
export interface SeriesStars {
  own: number | null;
  average: number | null;
  rated: number;
}

/** A writer or artist you rate highly, from at least three rated books. */
export interface Favorite {
  name: string;
  average: number;
  rated: number;
}

/** A series on your shelves you haven't started, picked from what you read and rated. */
export interface Suggestion {
  seriesId: number;
  name: string;
  books: number;
  isManga: boolean;
  covers: number[];
  /** The writer, artist or character it shares with `because`, a series you read or loved. */
  who: string;
  because: string;
  character: boolean;
  loved: boolean;
}

/** What each number of stars means. */
export const STAR_WORDS = ["Not for me", "It was okay", "Good", "Really good", "Loved it"];

/** Books that look like copies of one another, and why. Nothing is ever deleted for you. */
export interface DupGroup {
  key: string;
  reasons: string[];
  books: { comic: ComicCard; relPath: string; size: number | null }[];
}

/** One book's reading so far: every sitting with it. */
export interface BookStats {
  pages: number;
  sittings: number;
  seconds: number;
  firstAt: number | null;
  lastAt: number | null;
}

export interface ReadingPeriod {
  pages: number;
  seconds: number;
  sittings: number;
  finished: number;
}

export interface Ranked {
  name: string;
  pages: number;
  seriesId: number | null;
  coverId: number | null;
}

/** What your reading adds up to, recorded from the first sitting on. */
export interface ReadingStats {
  since: number | null;
  week: ReadingPeriod;
  month: ReadingPeriod;
  year: ReadingPeriod;
  all: ReadingPeriod;
  /** The last 12 weeks, oldest first: [Monday as days since 1970, pages]. */
  weeks: [number, number][];
  streak: number;
  bestStreak: number;
  series: Ranked[];
  creators: Ranked[];
  characters: Ranked[];
  finished: ComicCard[];
  favorites: Favorite[];
}

/** "2 h 14 min", "35 min", "under a minute". */
export function duration(seconds: number): string {
  const m = Math.round(seconds / 60);
  if (m < 1) return "under a minute";
  if (m < 60) return `${m} min`;
  const h = Math.floor(m / 60);
  return m % 60 ? `${h} h ${m % 60} min` : `${h} h`;
}

/** Everything by one creator, with one character or team in it, or in one story arc, by series. */
export interface PeopleView {
  name: string;
  kind: PeopleKind;
  /** What they did and in how many books, most first: ["pencils", 30]. */
  roles: [string, number][];
  books: number;
  series: { id: number; name: string; collectionName: string; comics: ComicCard[] }[];
}

/** Metadata fields a book can carry (names match the database columns). */
export type MetaField =
  | "title" | "number" | "volume" | "year" | "date" | "writer" | "penciller" | "inker" | "colorist"
  | "letterer" | "cover_artist" | "publisher" | "synopsis" | "characters" | "teams" | "locations"
  | "story_arc" | "arc_number" | "arc_count" | "genre" | "cv_id" | "cv_volume_id";

export interface ComicMeta {
  id: number;
  seriesId: number;
  seriesName: string;
  label: string;
  isManga: boolean;
  fileName: string;
  fields: Record<MetaField, string | null>;
  /** Fields you've edited by hand. */
  edited: MetaField[];
  /** Fields that came from AionComics' Comic Vine lookup. */
  fromCv: MetaField[];
  /** Credits that came from Metron, where Comic Vine had none. */
  fromMetron: MetaField[];
}

export interface CvVolume {
  id: string;
  name: string;
  startYear: string | null;
  publisher: string | null;
  count: number;
  image: string | null;
  deck: string | null;
  /** The full description (HTML). */
  description: string | null;
  /** An edition in another language than English ("Spanish"), or "UK edition", when that can be told. */
  language: string | null;
  /** "1 · Episode One: The Black Hand". */
  firstIssue: string | null;
  lastIssue: string | null;
  score: number;
}

export interface CvIssue {
  id: string;
  number: string | null;
  name: string | null;
  coverDate: string | null;
  /** The day it went on sale. */
  storeDate: string | null;
  image: string | null;
  /** Its story (HTML). */
  description: string | null;
}

/** What Comic Vine has on a character or creator. */
export interface CvAbout {
  name: string;
  image: string | null;
  deck: string | null;
  description: string | null;
  realName: string | null;
  aliases: string[];
  origin: string | null;
  publisher: string | null;
  issues: number | null;
  /** The issue they first appeared in, and your copy of it, if you have it. */
  first: { label: string; date: string | null; comicId: number | null; seriesId: number | null } | null;
  /** `first` is still to be asked for: ask again with `whole`. */
  more: boolean;
  creators: string[];
  country: string | null;
  hometown: string | null;
  born: string | null;
  died: string | null;
  site: string | null;
}

/** One of a book's covers, in two sizes, and what it's called when that's known. Now and then one of the sizes is missing. */
export interface CvCover {
  small: string;
  large: string;
  name?: string | null;
}

/** A character in a book; `debut` when it's the book they first appear in. */
export interface CvFace {
  name: string;
  image: string | null;
  debut: boolean;
}

/** A book a series' own Comic Vine match leaves out (an annual, a special, a trade), with what was found for it. */
/** A book here that's one part of a story arc. */
export type CvArcBook = { id: number; seriesId: number; label: string; read: boolean; currentPage: number; numPages: number | null };
/** One part of a story arc on Comic Vine, in reading order. */
export type CvArcPart = {
  part: number;
  issueId: string;
  series: string | null;
  number: string | null;
  name: string | null;
  date: string | null;
  image: string | null;
  book: CvArcBook | null;
};
export type CvArc = { id: string; name: string; deck: string | null; image: string | null; publisher: string | null; parts: CvArcPart[] };
/** An issue of a series that's out but not in the library. */
export type CvMissingIssue = { issueId: string; number: string | null; name: string | null; date: string | null; image: string | null };
/** A series' issues on Comic Vine against the books here; `kind` is the format tab they belong on. */
export type CvSeriesMissing = { kind: string; total: number; have: number; missing: CvMissingIssue[] };
export type CvOtherBook = {
  comicId: number;
  label: string;
  kind: string;
  fileName: string;
  /** What it was looked for by, to search again from. */
  query: string;
  volume: CvVolume | null;
  issue: CvIssue | null;
  confidence: "sure" | "check" | "none";
};

export interface CvProposal {
  comicId: number;
  label: string;
  section: string;
  issueId: string | null;
  confidence: "sure" | "check" | "none";
}

export interface CvStatus {
  hasKey: boolean;
  queued: number;
  /** Books matched to Comic Vine, of all `books`. */
  matched: number;
  books: number;
  lastError: string | null;
}

/** A panel in Guided View: the `panel`th stop on `page`, and how far down it if it's read in parts. */
export interface GuidedSpot {
  page: number;
  panel: number;
  part: number;
}

export interface ReaderInfo {
  comic: ComicCard;
  pageCount: number;
  startPage: number;
  prevId: number | null;
  next: ComicCard | null;
  /** Bookmarked pages, 0-based. */
  bookmarks: number[];
  /** Opened from outside the library: progress, bookmarks and panel edits aren't kept. */
  external: boolean;
  /** Reads right to left: manga, unless you've said it reads otherwise or it's a webtoon. */
  rtl: boolean;
  /** A webtoon (as you've said, or by its long pages): one long strip, read scrolling. */
  webtoon: boolean;
  /** The panel the book was left on in Guided View. */
  guidedSpot: GuidedSpot | null;
  /** Where its chapters start, when its pages say. */
  chapters: BookChapter[];
  /** Original pixel dimensions of `startPage` (and `startPage + 1`) when cheaply available. */
  startDims: [number, number] | null;
  nextDims: [number, number] | null;
}

/** A book got ready to open, and how it will. */
export interface ReadyBook {
  /** Its file's size and date: another means the file is. */
  file: string;
  startPage: number;
  pageCount: number;
  rtl: boolean;
  webtoon: boolean;
  /** It was left on a panel, so it opens in Guided View. */
  guided: boolean;
}

/** A series read to its end: every book read, and known to be over. */
export interface SeriesEnd {
  name: string;
  isManga: boolean;
  /** Every book in it, in reading order. */
  books: number[];
  pages: number;
  /** From the first book read to the last, in days. */
  days: number;
}

/** What the library check found wrong with a book. */
export type HealthKind = "missing" | "damaged" | "empty" | "cover";

export interface HealthStatus {
  running: boolean;
  done: number;
  total: number;
  /** When the last full check finished (seconds since the epoch). */
  finishedAt: number | null;
  problems: { comic: ComicCard; relPath: string; kind: HealthKind }[];
}

/** A chapter inside the book being read. */
export interface BookChapter {
  /** The page it starts on, from 0. */
  page: number;
  /** As the book writes it: "13", "105.5". */
  number: string;
  /** When the book names it. */
  title: string | null;
}

/** Normalized (0–1) panel rectangle, in reading order. */
export interface Panel {
  x: number;
  y: number;
  w: number;
  h: number;
  /** The panel's real outline when it isn't a plain rectangle (slanted gutters), clockwise, 0–1. */
  poly?: [number, number][];
}

export interface ScanStats {
  comics: number;
  series: number;
  collections: number;
  added: number;
  removed: number;
  seconds: number;
  finishedAt: number;
  /** Books that seemed missing but were kept, because too many vanished at once. */
  keptMissing?: number;
  suggestions?: number;
}

export type FolderRole = "library" | "group" | "series" | "section" | "ignore";
export type FolderRules = Record<string, FolderRole>;
export interface FolderPreview {
  token: string;
  rules: FolderRules;
  folders: { path: string; role: FolderRole; books: number; pages: boolean; suggestion: string | null }[];
  books: number;
  libraries: number;
  series: number;
  ignored: number;
  changed: number;
  merges: number;
  splits: number;
  examples: string[];
}

export interface Settings {
  organized: boolean;
  libraryRoot: string | null;
  lastScan: ScanStats | null;
  scanning: boolean;
  options: Options;
  /** Where the library database and backups are kept. */
  dataDir: string;
  /** The YACReader library in the comics folder, if there is one. */
  yacreader: YacStatus | null;
  /** How the folders at the top are read. */
  layout: "auto" | "libraries" | "series";
  /** A test copy (AION_TEST_HOME). */
  testHome: boolean;
}

/** Sending your reading to YACReader. */
export interface YacStatus {
  /** Books whose reading hasn't reached YACReader yet. */
  pending: number;
  /** Held back because YACReader is open. */
  waiting: boolean;
  lastSent: { at: number; books: number } | null;
}

/** Choices on the Settings page that the engine acts on. */
export interface Options {
  watchFolder: boolean;
  readFileDetails: boolean;
  /** Send your reading to YACReader's library too. */
  yacreaderSync: boolean;
  backupsKeep: number;
  /** Story arcs on screen (Settings, Beta; off at first). */
  storyArcs: boolean;
  /** Keep the PC from sleeping while another device can read. */
  remoteAwake: boolean;
}

/** Where a comic dropped on the window would be copied. */
export type Placement = {
  /** Its place in the plan, for choices made about it. */
  index: number;
  source: string;
  /** The file or folder that was dropped or picked, that it came from. */
  origin: string;
  fileName: string;
  /** Folder inside the comics folder, e.g. "DC/Absolute Batman". */
  folder: string | null;
  status: "add" | "exists" | "name-taken" | "new-series" | "no-place" | "not-comic" | "refused";
  /** Copied as it is, unpacked from a .zip or .rar of several books, or packed from a folder of pages. */
  how: "copy" | "unpack" | "pack";
  size: number;
  /** Why it was refused, or what's wrong with its name for Windows. */
  problem: string | null;
  /** A name Windows will take, for the copy. */
  fixedName: string | null;
  /** The size of the different file already there, for a taken name. */
  thereSize: number | null;
  /** The subfolder of its series it goes in ("Issues"), when the series keeps its kind of book in one. */
  section: string | null;
  /** A book the series has already under another name with the same number, that this one can replace. */
  replaces: { id: number; fileName: string; size: number } | null;
  /** For a book that's already there: the library's own, and whether this one can take its place. */
  there: { id: number | null; label: string | null; canReplace: boolean } | null;
};

/** A series books were just added to, and whether it's matched on Comic Vine (see cv_after_adding). */
export type CvAfterAdding = {
  hasKey: boolean;
  series: { folder: string; seriesId: number; name: string; isManga: boolean; matched: boolean }[];
};

export type Drive = { letter: string; label: string; serial: number; free: number };

/** A plan for adding, with what was checked (see plan_add). */
export type AddPlan = {
  id: number;
  places: Placement[];
  checks: { needed: number; drive: Drive | null; spare: number; answers: boolean; sameDrive: boolean };
};

/** What you chose on the review before adding. */
export type AddChoices = { clashes: Record<number, "skip" | "both" | "replace">; fixes: number[]; moveOriginals: boolean; replaceOld: number[] };

export type RecycleBin = { letter: string; capacity: number | null; used: number; missing: "off" | "none" | null };

/** What deleting would take (see delete_check). */
export type DeleteCheck = {
  books: number;
  bytes: number;
  read: number;
  others: string[];
  othersCount: number;
  bin: RecycleBin;
  fits: boolean;
  typed: boolean;
  library: boolean;
  answers: boolean;
};

export type JobNote = { name: string; why: string; path: string | null; item: number | null };

/** A file job as the activity panel shows it. */
export type Job = {
  id: number;
  kind: "add" | "delete" | "move" | "undo";
  title: string;
  state: "queued" | "running" | "paused" | "waiting" | "stopped" | "done" | "failed" | "cancelled";
  note: string | null;
  created: number;
  finished: number | null;
  done: number;
  total: number;
  totalBytes: number;
  outcome: {
    added: number;
    moved: number;
    binned: number;
    restored: number;
    originalsBinned: number;
    /** Older versions replaced by the books added. */
    replaced?: number;
    skipped: JobNote[];
    failed: JobNote[];
    places: string[];
    /** The same, as folders inside the comics folder ("DC/Saga"). */
    folders: string[];
    /** How many books went into each of those folders (missing on jobs from before it was kept). */
    counts?: number[];
    log: number[];
  };
  canUndo: boolean;
};

/** The book being worked on ("job-progress"). */
export type JobProgress = { id: number; done: number; current: string; bytes: number };

export type FileLogEntry = {
  id: number;
  at: number;
  job: number | null;
  action: "added" | "binned" | "moved" | "restored";
  path: string;
  fromPath: string | null;
  size: number | null;
  undone: boolean;
};

export type MissingBook = { id: number; label: string; series: string; relPath: string; since: number; until: number; reason: "gone" | "deleted" };

/** Square, rounded with the light around it, or maximized (see edge.rs). */
export type WindowShape = "plain" | "round" | "full";
export type DriveStatus = { answers: boolean; drive: Drive | null; sameDrive: boolean; elsewhere: Drive | null; folderGone: boolean };

/** Why the comics can't be reached: their drive is out, has another letter, lost the folder, or is on
 *  a network that isn't answering. */
export type Away = { why: "unplugged" | "moved" | "folder" | "offline"; letter: string | null; elsewhere: string | null };
/** A book that can't be opened until the drive is back. `shown`: the page there's a picture of (see
 *  heldUrl), `panel` the part of it to show; without one its cover stands in. */
export type Held = {
  series: string;
  label: string;
  pageCount: number | null;
  page: number;
  shown: number | null;
  size: [number, number] | null;
  panel: { x: number; y: number; w: number; h: number } | null;
};

/** The kinds of file that are comics, for file pickers. */
export const COMIC_FILES = [{ name: "Comics", extensions: ["cbz", "cbr", "cb7", "pdf", "epub", "zip", "rar", "7z"] }];

export const api = {
  settings: () => call<Settings>("get_settings"),
  setOptions: (options: Options) => call<void>("set_options", { options }),
  openDataFolder: () => call<void>("open_data_folder"),
  setLibraryRoot: (path: string) => call<void>("set_library_root", { path }),
  rescan: () => call<void>("rescan"),
  /** A Comics folder in Documents becomes the comics folder. Returns where it is. */
  startFresh: () => call<string>("start_fresh"),
  previewFolders: (layout: Settings["layout"], rules: FolderRules | null) => call<FolderPreview>("preview_folders", { layout, rules }),
  applyFolders: (layout: Settings["layout"], rules: FolderRules, token: string) => call<void>("apply_folders", { layout, rules, token }),
  setSeriesReading: (id: number, reading: string | null) => call<void>("set_series_reading", { id, reading }),
  /** Returns how they were, for Undo. */
  setFormatOrder: (id: number, order: string[] | null) => call<string[] | null>("set_format_order", { id, order }),
  setLibraryReading: (id: number, reading: string | null) => call<void>("set_library_reading", { id, reading }),
  /** Hide books, a series or a library: their files stay where they are. */
  hideBooks: (t: { books?: number[]; series?: number; library?: number; title: string }) =>
    call<void>("remove_books", { books: t.books ?? null, series: t.series ?? null, library: t.library ?? null, label: t.title }),
  deleteCheck: (t: { books?: number[]; series?: number; library?: number }) =>
    call<DeleteCheck>("delete_check", { books: t.books ?? null, series: t.series ?? null, library: t.library ?? null }),
  /** Delete into the Recycle Bin, as a job. Returns the job. */
  queueDelete: (t: { books?: number[]; series?: number; library?: number }, title: string) =>
    call<number>("queue_delete", { books: t.books ?? null, series: t.series ?? null, library: t.library ?? null, title }),
  /** Move books into a series (or a new one by name in a library), or a series into a library. */
  queueMove: (t: { books?: number[]; series?: number; toSeries?: number; name?: string; library?: number }, title: string) =>
    call<number>("queue_move", {
      books: t.books ?? null,
      series: t.series ?? null,
      toSeries: t.toSeries ?? null,
      name: t.name ?? null,
      library: t.library ?? null,
      title,
    }),
  jobs: () => call<Job[]>("jobs_list"),
  jobAction: (id: number, action: "pause" | "resume" | "cancel" | "dismiss") => call<void>("job_action", { id, action }),
  /** A new job for the books that failed in this one. */
  jobRetry: (id: number) => call<number>("job_retry", { id }),
  revealPath: (path: string) => call<void>("reveal_path", { path }),
  /** The series kept in a folder of the comics folder, if any. */
  seriesAt: (folder: string) => call<number | null>("series_at", { folder }),
  /** After adding: which of these folders' series are matched on Comic Vine, and whether a key is set. */
  cvAfterAdding: (folders: string[]) => call<CvAfterAdding>("cv_after_adding", { folders }),
  /** Undo a delete or move: a whole job, or one file log entry. Returns the job. */
  queueUndo: (t: { job?: number; entry?: number }, title: string) => call<number>("queue_undo", { job: t.job ?? null, entry: t.entry ?? null, title }),
  fileLog: () => call<FileLogEntry[]>("file_log"),
  missingList: () => call<MissingBook[]>("missing_list"),
  missingForget: (ids: number[]) => call<void>("missing_forget", { ids }),
  missingRestore: (ids: number[]) => call<number>("missing_restore", { ids }),
  driveStatus: () => call<DriveStatus>("drive_status"),
  driveAway: (look: boolean) => call<Away | null>("drive_away", { look }),
  heldPage: (id: number) => call<Held>("held_page", { id }),
  /** The Recycle Bin on the comics folder's drive. */
  recycleBin: () => call<RecycleBin>("recycle_bin"),
  hiddenList: () => call<{ label: string; at: number }[]>("hidden_list"),
  putBack: (label: string, at: number) => call<void>("put_back", { label, at }),
  /** A new, empty library: a folder at the top of the comics folder. Returns its id. */
  newLibrary: (name: string) => call<number>("new_library", { name }),
  backups: () => call<Backup[]>("backups"),
  backupNow: () => call<Backup>("backup_now"),
  backupDestination: () => call<BackupDestination>("backup_destination"),
  setBackupDestination: (folder: string | null) => call<void>("set_backup_destination", { folder }),
  exportBackup: (name: string, path: string) => call<void>("export_backup", { name, path }),
  editBackup: (name: string, label: string, pinned: boolean) => call<void>("edit_backup", { name, label, pinned }),
  exportPortable: (path: string, artwork: boolean, password: string) => call<void>("export_portable", { path, artwork, password }),
  previewBackup: (args: { name?: string; path?: string; password?: string }) => call<RestorePreview>("preview_backup", args),
  latestVerified: () => call<RestorePreview>("latest_verified"),
  recoveryInfo: () => call<[string, Backup[]]>("recovery_info"),
  cancelPreview: (token: number) => call<void>("cancel_preview", { token }),
  restoreBackup: (token: number, selection: Record<string, boolean> | null, root: string | null) =>
    call<void>("restore_backup", { token, selection, root }),
  saveBackupPreferences: (preferences: Record<string, string>) => call<void>("save_backup_preferences", { preferences }),
  boot: () => call<BootInfo>("boot"),
  home: () => call<Home>("home"),
  nav: () => call<NavInfo>("nav"),
  search: (q: string) => call<SearchHits>("search", { q }),
  collection: (id: number) => call<CollectionView>("collection", { id }),
  series: (id: number) => call<SeriesView>("series", { id }),
  seriesCovers: (id: number, most: number) => call<{ id: number; label: string }[]>("series_covers", { id, most }),
  seriesEnd: (id: number) => call<SeriesEnd | null>("series_end", { id }),
  people: (kind: PeopleKind, name: string) => call<PeopleView>("people", { kind, name }),
  bookTrouble: (id: number) => call<BookTrouble>("book_trouble", { id }),
  bookStats: (id: number) => call<BookStats>("book_stats", { id }),
  duplicates: () => call<DupGroup[]>("duplicates"),
  healthStart: () => call<void>("health_start"),
  healthStop: () => call<void>("health_stop"),
  healthStatus: () => call<HealthStatus>("health_status"),
  healthRecheck: (id: number) => call<HealthKind | null>("health_recheck", { id }),
  ignoreDuplicate: (key: string) => call<void>("ignore_duplicate", { key }),
  readingStats: () => call<ReadingStats>("reading_stats", { tzMinutes: -new Date().getTimezoneOffset() }),
  installKind: () => call<"here" | "elsewhere" | "none">("install_kind"),
  openRelease: (version: string) => call<void>("open_release", { version }),
  openProjectPage: (url: string) => call<void>("open_project_page", { url }),
  openSupportPage: () => call<void>("open_support_page"),
  rateBook: (id: number, stars: number | null) => call<void>("rate_book", { id, stars }),
  rateSeries: (id: number, stars: number | null) => call<SeriesStars>("rate_series", { id, stars }),
  suggestions: () => call<Suggestion[]>("suggestions", { tzMinutes: -new Date().getTimezoneOffset() }),
  skipSuggestion: (id: number) => call<void>("skip_suggestion", { id }),
  openComic: (id: number) => call<ReaderInfo>("open_comic", { id, screen: screenHeight }),
  closeComic: (id: number) => call<void>("close_comic", { id }),
  /** Read a book's first pages into memory before it's opened (see ready.ts). Null when it can't be yet. */
  readyComic: (id: number, screen: number | null) => call<ReadyBook | null>("ready_comic", { id, screen }),
  pagePanels: (id: number, page: number, rtl: boolean) => call<Panel[]>("page_panels", { id, page, rtl }),
  /** Guided View: work out the book's panels in the background, from page `from` on. */
  panelsAhead: (id: number, from: number, rtl: boolean) => call<void>("panels_ahead", { id, from, rtl }),
  comicMeta: (id: number) => call<ComicMeta>("comic_meta", { id }),
  /** Who's in each of these books: [teams, characters]. */
  casts: (ids: number[]) => call<[string | null, string | null][]>("casts", { ids }),
  editComicMeta: (id: number, changes: Partial<Record<MetaField, string | null>>) =>
    call<ComicMeta>("edit_comic_meta", { id, changes }),
  cvStatus: () => call<CvStatus>("cv_status"),
  cvOpenSite: () => call<void>("cv_open_site"),
  setEdition: (id: number, kind: EditionKind | null) => call<void>("set_edition", { id, kind }),
  /** Several books at once; returns how they were, for Undo (restoreEditions). */
  setEditions: (ids: number[], kind: EditionKind | null) => call<EditionState[]>("set_editions", { ids, kind }),
  restoreEditions: (states: EditionState[]) => call<void>("restore_editions", { states }),
  cvSetKey: (key: string) => call<void>("cv_set_key", { key }),
  cvSearch: (seriesId: number, query?: string) =>
    call<{ query: string; volumes: CvVolume[] }>("cv_search", { seriesId, query: query ?? null }),
  cvVolumeIssues: (volumeId: string) => call<CvIssue[]>("cv_volume_issues", { volumeId }),
  cvAbout: (kind: "character" | "creator", name: string, whole = true) => call<CvAbout | null>("cv_about", { kind, name, whole }),
  /** A book's credits and characters, ahead of the others still waiting for theirs. Whether they came. */
  cvDetailsNow: (id: number) => call<boolean>("cv_details_now", { id }),
  /** A book's covers, when there are others than its main one: Comic Vine's, or Metron's when it has none. */
  cvBookCovers: (id: number) => call<CvCover[]>("cv_book_covers", { id }),
  cvBookFaces: (id: number) => call<CvFace[]>("cv_book_faces", { id }),
  /** The teams in a book with their pictures. */
  cvBookTeams: (id: number) => call<CvFace[]>("cv_book_teams", { id }),
  /** Credits Comic Vine doesn't have for a book, from Metron. Whether any came. */
  metronFill: (id: number) => call<boolean>("metron_fill", { id }),
  /** `refused`: Metron turned the saved key down. */
  metronStatus: () => call<{ hasKey: boolean; refused: boolean }>("metron_status"),
  metronOpenSite: () => call<void>("metron_open_site"),
  metronOpenLicense: () => call<void>("metron_open_license"),
  metronSetKey: (key: string) => call<void>("metron_set_key", { key }),
  cvPlan: (seriesId: number, volumeId: string) =>
    call<{ issues: CvIssue[]; proposals: CvProposal[] }>("cv_plan", { seriesId, volumeId }),
  /** The issues being checked: their details are fetched meanwhile, until it's called again. */
  cvAhead: (issueIds: string[]) => call<void>("cv_ahead", { issueIds }),
  cvApply: (seriesId: number, volumeId: string, pairs: { comicId: number; issueId: string | null }[]) =>
    call<number>("cv_apply", { seriesId, volumeId, pairs }),
  cvApplyBook: (comicId: number, volumeId: string, issueId: string | null) =>
    call<number>("cv_apply_book", { comicId, volumeId, issueId }),
  /** Some books of a series, picked on its page: the rest of the series is left as it is. */
  cvApplyBooks: (volumeId: string, pairs: { comicId: number; issueId: string | null }[]) => call<number>("cv_apply_books", { volumeId, pairs }),
  /** What to search Comic Vine for to find one book (an annual's or special's own name, say). */
  cvBookQuery: (comicId: number) => call<string>("cv_book_query", { comicId }),
  /** How many of a series' books its own match leaves out (annuals, specials, trades). */
  cvOtherCount: (seriesId: number) => call<number>("cv_other_count", { seriesId }),
  /** Look for those books on Comic Vine: a proposal for each. */
  cvFindOthers: (seriesId: number) => call<CvOtherBook[]>("cv_find_others", { seriesId }),
  /** Give a series' tab a name of its own, or null for its folder's name again (the folder isn't renamed). */
  renameTab: (seriesId: number, tab: string, name: string | null) => call<void>("rename_tab", { seriesId, tab, name }),
  /** Each book's story arc in a series, for the books that have one: [book id, arc]. */
  /** Name the arc these books are in, by hand, as parts 1 to n in this order; null takes it back off. */
  nameArc: (ids: number[], arc: string | null) => call<void>("name_arc", { ids, arc }),
  seriesArcs: (seriesId: number) => call<[number, string][]>("series_arcs", { seriesId }),
  /** A story arc's reading order on Comic Vine, with the books here among it (null if unknown). */
  cvArc: (name: string) => call<CvArc | null>("cv_arc", { name }),
  /** A matched series' issues that are out but not here (null if not matched). */
  cvMissing: (seriesId: number) => call<CvSeriesMissing | null>("cv_missing", { seriesId }),
  cvApplyOthers: (pairs: { comicId: number; volumeId: string; issueId: string | null }[]) => call<number>("cv_apply_others", { pairs }),
  setUserPanels: (id: number, page: number, panels: Panel[] | null) =>
    call<void>("set_user_panels", { id, page, panels }),
  toggleBookmark: (id: number, page: number) => call<boolean>("toggle_bookmark", { id, page }),
  openPath: (path: string) => call<number>("open_path", { path }),
  takeOpenRequest: () => call<string | null>("take_open_request"),
  /** Where these would go, with what was checked. `name` puts everything for a collection into the
   *  one series of that name; `plan` and `regroup` send some of an earlier plan's books elsewhere. */
  planAdd: (
    paths: string[],
    seriesId: number | null,
    collectionId: number | null,
    name: string | null = null,
    plan: number | null = null,
    regroup: { indices: number[]; series: number | null; name: string | null } | null = null,
  ) => call<AddPlan>("plan_add", { paths, seriesId, collectionId, name, plan, regroup }),
  /** Add a plan's books as chosen, as a job. Returns the job. */
  queueAdd: (plan: number, choices: AddChoices, title: string) => call<number>("queue_add", { plan, choices, title }),
  savePage: (id: number, page: number, dest: string) => call<void>("save_page", { id, page, dest }),
  extractPages: (id: number, from: number, to: number, dir: string) =>
    call<number>("extract_pages", { id, from, to, dir }),
  saveProgress: (id: number, page: number, pageCount: number) =>
    call<void>("save_progress", { id, page, pageCount }),
  saveGuidedSpot: (id: number, spot: GuidedSpot | null) => call<void>("save_guided_spot", { id, spot }),
  // These return how the books were before, for Undo (restoreReading).
  setRead: (id: number, read: boolean) => call<ReadState[]>("set_read", { id, read }),
  setReadMany: (ids: number[], read: boolean) => call<ReadState[]>("set_read_many", { ids, read }),
  /** Off Continue reading, with the page you're on kept. Reading it again puts it back. */
  wantList: () => call<WantList>("want_list"),
  /** Put a series or one book on Want to read, or take it off. */
  setWanted: (t: { series?: number; book?: number }, on: boolean) => call<void>("set_wanted", { series: t.series ?? null, book: t.book ?? null, on }),
  hideFromReading: (id: number) => call<ReadState[]>("hide_from_reading", { id }),
  hideManyFromReading: (ids: number[]) => call<ReadState[]>("hide_many_from_reading", { ids }),
  markReadBefore: (id: number) => call<ReadState[]>("mark_read_before", { id }),
  setSeriesRead: (seriesId: number, read: boolean) => call<ReadState[]>("set_series_read", { seriesId, read }),
  restoreReading: (states: ReadState[]) => call<void>("restore_reading", { states }),
  /** Books taken off Continue reading and not read since. */
  takenOffReading: () => call<ComicCard[]>("taken_off_reading"),
  unhideFromReading: (id: number) => call<void>("unhide_from_reading", { id }),
  dismissBackfill: (seriesId: number) => call<void>("dismiss_backfill", { seriesId }),
  reveal: (id: number) => call<void>("reveal", { id }),
  /** The light round the window is drawn outside the page (see edge.rs); it follows the theme. */
  setEdge: (light: boolean) => call<void>("set_edge", { light }),
  windowShape: () => call<WindowShape>("window_shape"),
  remoteStatus: () => call<RemoteStatus>("remote_status"),
  setRemote: (on: boolean, address: string) => call<RemoteStatus>("set_remote", { on, address }),
  newRemoteCode: () => call<RemoteStatus>("new_remote_code"),
  /** Close the window and stay by the clock for other devices, or close AionComics altogether. */
  keepSharing: () => call<void>("keep_sharing"),
  quit: () => call<void>("quit"),
  panelModelStatus: () => call<PanelModelStatus>("panel_model_status"),
  setPanelModelEnabled: (enabled: boolean) => call<PanelModelStatus>("set_panel_model_enabled", { enabled }),
};

/** Advanced Guided View (the Kilo 89 panel detector). */
export interface PanelModelStatus {
  enabled: boolean;
  /** Whether this copy came with it: the portable one doesn't. */
  available: boolean;
  provider: string | null;
  worksAhead: boolean;
  error: string | null;
}

/** Reading from another device, as Settings shows it. */
export interface RemoteStatus {
  on: boolean;
  addresses: string[];
  address: string | null;
  url: string | null;
  qr: string | null;
  fingerprint: string | null;
  code: string;
  devices: number;
  problem: string | null;
}

// Custom protocol: Windows' WebView2 exposes it as http://aion.localhost. On another device, the
// same pictures come from AionComics' web server.
const base = remote ? "/img" : navigator.userAgent.includes("Windows") ? "http://aion.localhost" : "aion://localhost";
// Books whose file was replaced, and when: their pictures get a new address, or the window would go on
// showing the old file's. Remembered, since the window keeps them between starts.
const REPLACED = "aion.replaced";
const replaced = new SvelteMap<number, string>(
  (() => {
    try {
      return JSON.parse(localStorage.getItem(REPLACED) ?? "[]");
    } catch {
      return [];
    }
  })(),
);
const newFile = (id: number, join: "?" | "&") => (replaced.has(id) ? `${join}f=${replaced.get(id)}` : "");
/** Changes when a book's file does. */
export const fileStamp = (id: number) => replaced.get(id) ?? "";
export function fileReplaced(id: number) {
  replaced.delete(id);
  replaced.set(id, Date.now().toString(36));
  try {
    localStorage.setItem(REPLACED, JSON.stringify([...replaced].slice(-2000)));
  } catch {}
}
// "?v=2": some covers once came through broken, and the window keeps a cover for a year, so the
// address changed for it to ask again.
export const coverUrl = (id: number) => `${base}/cover/${id}?v=2${newFile(id, "&")}`;
/** A cover made from a file on the review before adding. */
export const planCoverUrl = (plan: number, index: number) => `${base}/plancover/${plan}/${index}`;
export const heldUrl = (id: number, n: number) => `${base}/held/${id}/${n}`;
export const pageUrl = (id: number, n: number) => `${base}/page/${id}/${n}`;
export const thumbUrl = (id: number, n: number) => `${base}/thumb/${id}/${n}`;
export const printUrl = (id: number) => `${base}/print/${id}${newFile(id, "?")}`;
/** Cached resume-page leaf for Home's Continue Reading pile (never triggers full-book unpacks). */
export const resumeUrl = (id: number, n: number) => `${base}/resume/${id}/${n}${newFile(id, "?")}`;
/** The screen's height in pixels, rounded up to a multiple of 120: big pages get copies this tall. */
export const screenHeight = Math.ceil((screen.height * devicePixelRatio) / 120) * 120;
/** A page to show whole: resized on the fly in RAM if oversized, else the page itself. */
export const screenUrl = (id: number, n: number) => `${base}/screen/${id}/${n}/${screenHeight}`;

export const unitWord = (isManga: boolean, n: number) =>
  isManga ? (n === 1 ? "volume" : "volumes") : n === 1 ? "issue" : "issues";

/** How far along a series you are, in words, for under its cover. */
export function howFar(s: { count: number; readCount: number; inProgress: boolean; isManga: boolean }): string {
  if (s.readCount >= s.count) return s.count === 1 ? "Read" : `All ${s.count} read`;
  if (s.readCount > 0) return `${s.readCount} of ${s.count} read`;
  return `${s.count} ${unitWord(s.isManga, s.count)}${s.inProgress ? " · started" : ""}`;
}

export const progressOf = (c: ComicCard) =>
  c.read ? 1 : c.numPages && c.currentPage > 0 ? (c.currentPage + 1) / c.numPages : 0;

/** Titles that only restate the number or the format ("Book 1", "Volume One", "TPB"); the same rule
 *  the library uses when it reads ComicInfo.xml and Comic Vine. */
const PLACEHOLDER_TITLE =
  /^(?:(?:v|vol\.?|volume|book|issue|no\.?|#|chapter|ch\.?|part)?\s*(?:\d+(?:\.\d+)?|one|two|three|four|five|six|seven|eight|nine|ten)|tpb|hc|hardcover|trade paperback|one[- ]shot|omnibus|o?gn)$/i;

/** The story title, unless it just repeats the label ("Vol. 1" / "Vol. 1"). */
export function storyTitle(c: ComicCard): string | null {
  const t = c.title?.trim();
  if (!t || PLACEHOLDER_TITLE.test(t)) return null;
  const norm = (x: string) => x.toLowerCase().replace(/[^a-z0-9]/g, "").replace(/^(vol|volume|issue|no)/, "");
  return norm(t) === norm(c.label) ? null : t;
}

/** A story arc's name without the quoted series Comic Vine puts in front of some: '"Saga" The War' is "The War". */
export const arcName = (a: string) => a.replace(/^"[^"]*"\s*/, "") || a;

export const percent = (c: ComicCard) => Math.max(1, Math.round(progressOf(c) * 100));

/** "Today", "3 days ago", "2 months ago". */
export function ago(t: number | null): string {
  if (!t) return "";
  const d = Math.floor((Date.now() / 1000 - t) / 86400);
  if (d < 1) return "Today";
  if (d < 2) return "Yesterday";
  if (d < 7) return `${d} days ago`;
  if (d < 30) return `${Math.round(d / 7)} week${d < 11 ? "" : "s"} ago`;
  if (d < 365) return `${Math.round(d / 30)} month${d < 45 ? "" : "s"} ago`;
  return `${Math.round(d / 365)} year${d < 548 ? "" : "s"} ago`;
}

/** Comic Vine synopses arrive as HTML; we only want the prose. */
export function plainText(html: string | null): string {
  if (!html) return "";
  // Chapter lists etc. follow the blurb; keep only the opening paragraphs.
  // Many open with a bold tagline paragraph ("FOR HONOR AND VENGEANCE") that reads as a run-on; drop it.
  const cut = html.split(/<h[1-6][^>]*>/i)[0].replace(/^\s*<p>\s*<(strong|b)>[\s\S]*?<\/\1>\s*<\/p>/i, "");
  const spaced = cut.replace(/<(br|\/p|\/div|\/li|\/h\d)[^>]*>/gi, "$& ");
  const doc = new DOMParser().parseFromString(spaced, "text/html");
  return (doc.body.textContent ?? "").replace(/\s+/g, " ").trim();
}

/** Comic Vine often opens a blurb in capitals ("ABSOLUTE SCARECROW EMERGES FROM…"). A run of
 *  shouted words is set in sentence case, keeping the capitals of names: those in `names` (the
 *  series, its people and characters), those written with capitals elsewhere in the text, single
 *  letters, and abbreviations with no vowel ("GCPD"). */
export function calmCaps(text: string, names: string[] = []): string {
  const known = new Map<string, string>();
  // "The Joker" doesn't make every "the" a name.
  const small = /^(a|an|and|as|at|but|by|for|from|in|into|of|on|or|the|to|with)$/;
  for (const n of names) for (const w of n.match(/[A-Z][a-z][\p{L}]*/gu) ?? []) if (!small.test(w.toLowerCase())) known.set(w.toLowerCase(), w);
  // Mid-sentence only, so a capital that just starts a sentence isn't taken for a name.
  for (const w of text.match(/(?<=[a-z,;]\s)[A-Z][a-z][\p{L}]*/gu) ?? []) if (!small.test(w.toLowerCase())) known.set(w.toLowerCase(), w);
  const RUN = /(?:\b[A-Z0-9][A-Z0-9'’-]*\b[\s,.:;!?…"()-]*){4,}/g;
  // A word in capitals outside the shouting is a name set that way ("the ARK M facility").
  for (const w of text.replace(RUN, " ").match(/\b[A-Z]{2,}\b/g) ?? []) if (!small.test(w.toLowerCase())) known.set(w.toLowerCase(), w);
  return text.replace(RUN, (run, at: number) => {
    if ((run.match(/\b[A-Z]{3,}/g) ?? []).length < 3) return run;
    let start = at === 0 || /[.!?…]["')\s]*$/.test(text.slice(0, at));
    return run.replace(/[A-Z0-9][A-Z0-9'’-]*|[.!?…]/g, (w) => {
      if (/^[.!?…]$/.test(w)) {
        start = true;
        return w;
      }
      const first = start;
      start = false;
      const base = w.replace(/['’]S$/, "");
      const tail = w.slice(base.length).toLowerCase();
      let out = known.get(base.toLowerCase());
      if (!out) {
        if ((base.length === 1 && base !== "A") || (/^[A-Z]{2,4}$/.test(base) && !/[AEIOUY]/.test(base))) out = base;
        else out = base.toLowerCase();
      }
      if (first) out = out.charAt(0).toUpperCase() + out.slice(1);
      return out + tail;
    });
  });
}

/** A Comic Vine story or biography as paragraphs of plain text: headings, pictures, tables and
 *  lists left out, at most `most` paragraphs. */
export function paragraphs(html: string | null, most = 6): string[] {
  if (!html) return [];
  const doc = new DOMParser().parseFromString(html, "text/html");
  doc.querySelectorAll("figure, table, img, script, style, h1, h2, h3, h4, h5, h6, ul, ol").forEach((e) => e.remove());
  const blocks = doc.body.querySelectorAll("p");
  const texts = (blocks.length ? [...blocks] : [doc.body]).map((p) => (p.textContent ?? "").replace(/\s+/g, " ").replace(/\s+([.,;:!?])/g, "$1").trim());
  return texts.filter((t) => t.length > 1).slice(0, most);
}

/** "Mar 14, 2012" from "2012-03-14". */
export const shortDate = (d: string | null | undefined) =>
  d ? new Date(d.slice(0, 10) + "T12:00").toLocaleDateString([], { month: "short", day: "numeric", year: "numeric" }) : "";

/** One chapter in a volume's list: "Chapter 301: Memory" is 301 and "Memory". */
export interface Chapter {
  n: string | null;
  title: string;
}
const CHAPTER_ITEM =
  /^(?:chapter|chap\.?|ch\.?|episode|ep\.?|file|act|lesson|part|night|round|story|stage|level|quest|#)\s*:?\s*(\d+(?:\.\d+)?)\s*(?:[:.\-–—]\s*)?(.*)$/i;

/** The chapters a volume holds (or the stories and issues a comic collects), from the list under
 *  its description's "Chapter Titles" (or "Contents", "Collects", "Chapter List"…) heading, as
 *  Comic Vine writes them. Read from the book's details each time they're shown, so a book added
 *  later shows its list as soon as its details arrive. */
export function chapterList(html: string | null): Chapter[] {
  if (!html) return [];
  const doc = new DOMParser().parseFromString(html, "text/html");
  const head = [...doc.querySelectorAll("h1, h2, h3, h4, h5, h6")].find((h) =>
    /chapter|contents|story titles|episode|collects|collected/i.test(h.textContent ?? ""),
  );
  const list = head?.nextElementSibling;
  if (!list || !/^(UL|OL)$/.test(list.tagName)) return [];
  return [...list.querySelectorAll(":scope > li")]
    .map((li) => {
      const t = (li.textContent ?? "").replace(/\s+/g, " ").trim();
      const m = CHAPTER_ITEM.exec(t);
      return m ? { n: m[1].replace(/^0+(?=\d)/, ""), title: m[2] || t } : { n: null, title: t };
    })
    .filter((c) => c.title);
}

/** Lists stored one per line read as "Thorfinn, Askeladd". */
export const listText = (v: string | null | undefined) =>
  (v ?? "")
    .split("\n")
    .map((x) => x.trim())
    .filter(Boolean)
    .join(", ");
