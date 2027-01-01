// Books got ready before they're opened: the one pointed at, pressed or selected, the ones on top of
// Home's pile, the next one of a series. Its first pages are read, drawn and held here, so the reader
// has them on its first frame (see Ctl.load). Only on the PC itself, never over Wi-Fi.
import { api, fileStamp, pageUrl, remote, screenHeight, screenUrl } from "./api";
import { away } from "./away.svelte";
import { prefs, viewFor } from "./reader/prefs.svelte";

export interface ReadyPage {
  page: number;
  url: string;
  img: HTMLImageElement;
}

/** As many as AionComics itself keeps (MAX_READY in pagecache.rs). */
const MOST = 4;
/** The pointer resting this long on a cover is pointing at it, not passing over. */
const REST_MS = 60;

const held = new Map<number, { file: string; stamp: string; pages: ReadyPage[] }>();
/** Asked for without anyone pointing at them, in order. */
let waiting: number[] = [];
let waitTimer: ReturnType<typeof setTimeout> | undefined;
let asked = 0;

/** Get book `id` ready now, ahead of any other. False when another was asked for meanwhile. */
export async function readyBook(id: number): Promise<boolean> {
  if (remote || id <= 0 || away.now) return true;
  const turn = ++asked;
  // Every book opening zoomed in or on a panel needs the pages themselves, not screen-size copies.
  const whole = prefs.fit === "page" || prefs.fit === "height";
  const r = await api.readyComic(id, whole ? screenHeight : null).catch(() => null);
  if (turn !== asked) return false;
  if (!r) return true;
  const view = viewFor(r.rtl, r.webtoon);
  const guided = view.guided || r.guided;
  // A strip or a page fitted another way is laid out by the reader.
  if (view.scroll && !guided) return true;
  const fitted = view.fit === "page" || view.fit === "height";
  const near = view.double && r.startPage > 0 ? [r.startPage - 1, r.startPage, r.startPage + 1] : [r.startPage];
  const before = held.get(id);
  const stamp = fileStamp(id);
  const pages = near
    .filter((p) => p < r.pageCount)
    .map((page) => {
      const url = fitted && !guided ? screenUrl(id, page) : pageUrl(id, page);
      const had = before?.stamp === stamp && before.file === r.file ? before.pages.find((x) => x.url === url) : undefined;
      if (had) return had;
      const img = new Image();
      img.decoding = "async";
      img.src = url;
      return { page, url, img };
    });
  held.delete(id);
  held.set(id, { file: r.file, stamp, pages });
  while (held.size > MOST) held.delete(held.keys().next().value!);
  await Promise.allSettled(pages.map((p) => p.img.decode()));
  return true;
}

/** Get these books ready when nothing else is being, `after` a moment for the page they're on to settle. */
export function readyLater(ids: number[], after = 400): () => void {
  if (remote) return () => {};
  clearTimeout(waitTimer);
  waiting = [...ids];
  const mine = waiting;
  const next = async () => {
    const id = mine[0];
    if (id === undefined || waiting !== mine) return;
    // Someone pointed at another book: this one goes after it.
    if (await readyBook(id)) mine.shift();
    if (waiting === mine && mine.length) waitTimer = setTimeout(next, 250);
  };
  waitTimer = setTimeout(next, after);
  return () => {
    if (waiting !== mine) return;
    clearTimeout(waitTimer);
    waiting = [];
  };
}

/** The pages held for a book about to open, drawn already. They're the reader's from here on. */
export function takeReady(id: number): ReadyPage[] {
  const book = held.get(id);
  held.delete(id);
  return book?.stamp === fileStamp(id) ? book.pages.filter((p) => p.img.complete && p.img.naturalWidth > 0) : [];
}

/** Watches for a book being pointed at, pressed or reached with the keyboard: anything marked
 *  `data-ready` with the book it opens. */
export function watchReady(): () => void {
  if (remote) return () => {};
  let rest: ReturnType<typeof setTimeout> | undefined;
  let on = 0;
  const bookAt = (e: Event) => Number((e.target as Element | null)?.closest?.<HTMLElement>("[data-ready]")?.dataset.ready) || 0;
  const point = (e: Event) => {
    const id = bookAt(e);
    if (id === on) return;
    on = id;
    clearTimeout(rest);
    if (id) rest = setTimeout(() => readyBook(id), REST_MS);
  };
  const press = (e: Event) => {
    const id = bookAt(e);
    if (!id) return;
    clearTimeout(rest);
    // Pointed at a good while ago, it may have been let go since.
    if (id !== on || !held.has(id)) readyBook(id);
    on = id;
  };
  document.addEventListener("pointerover", point, { passive: true });
  document.addEventListener("focusin", point);
  document.addEventListener("pointerdown", press, { passive: true });
  return () => {
    clearTimeout(rest);
    document.removeEventListener("pointerover", point);
    document.removeEventListener("focusin", point);
    document.removeEventListener("pointerdown", press);
  };
}
