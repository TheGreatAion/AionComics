import { api, coverUrl, printUrl, remote, type CollectionView, type SeriesSummary } from "./api";
import { hue } from "./color";

/** Bounding cap for remembered decoded URLs and pinned Image objects so RAM stays tiny. */
const MAX_DECODED = 2000;
const MAX_PINNED = 64;

/** URLs known to have finished decoding in this session: components skip blur/opacity fades for these. */
const decodedUrls = new Set<string>();
const inFlight = new Map<string, Promise<void>>();
/** Pinned HTMLImageElements (LRU) so Blink/WebView2 keeps pre-warmed header bitmaps decoded in RAM. */
const pinned = new Map<string, HTMLImageElement>();

export function isDecoded(url: string | null | undefined): boolean {
  return !!url && decodedUrls.has(url);
}

export function markDecoded(url: string | null | undefined) {
  if (!url) return;
  if (decodedUrls.has(url)) {
    decodedUrls.delete(url);
  } else if (decodedUrls.size >= MAX_DECODED) {
    const oldest = decodedUrls.values().next().value;
    if (oldest !== undefined) decodedUrls.delete(oldest);
  }
  decodedUrls.add(url);
}

function pin(url: string, img: HTMLImageElement) {
  if (pinned.has(url)) pinned.delete(url);
  pinned.set(url, img);
  if (pinned.size > MAX_PINNED) {
    const oldest = pinned.keys().next().value;
    if (oldest !== undefined) pinned.delete(oldest);
  }
}

/** Fetch and decode an image URL at high (or low) priority so SVG `<image>` and `<img>` paint on frame 0. */
export function warmImage(url: string, priority: "high" | "low" = "high"): Promise<void> {
  if (typeof Image === "undefined") return Promise.resolve();
  if (decodedUrls.has(url)) return Promise.resolve();
  const existing = inFlight.get(url);
  if (existing) return existing;

  const img = new Image();
  if ("fetchPriority" in img) {
    (img as HTMLImageElement & { fetchPriority?: string }).fetchPriority = priority;
  }
  img.decoding = "async";
  img.src = url;
  pin(url, img);

  const done = () => {
    if (img.naturalWidth > 0) markDecoded(url);
    inFlight.delete(url);
  };
  const p =
    typeof img.decode === "function"
      ? img.decode().then(done, () => {
          if (img.complete && img.naturalWidth > 0) markDecoded(url);
          inFlight.delete(url);
        })
      : new Promise<void>((res) => {
          if (img.complete) {
            done();
            res();
            return;
          }
          img.onload = () => {
            done();
            res();
          };
          img.onerror = () => {
            inFlight.delete(url);
            res();
          };
        });
  inFlight.set(url, p);
  return p;
}

// ---------- CollectionView cache & pre-picked header art ----------

export interface BackdropPick {
  id: number;
  hue: number | null;
  at: number;
}

export interface HeaderPick {
  letterCovers: number[];
  backdrop: BackdropPick | null;
}

interface CachedCol {
  version: number;
  data: CollectionView;
}

const colCache = new Map<number, CachedCol>();
const colInFlight = new Map<string, Promise<CollectionView>>();
const preparedPick = new Map<number, HeaderPick>();

export function getCachedCollection(id: number): CollectionView | null {
  return colCache.get(id)?.data ?? null;
}

export function isCollectionFresh(id: number, version: number): boolean {
  return colCache.get(id)?.version === version;
}

/** Deduplicated `api.collection(id)` loader backed by an in-memory cache per `lib.version`. */
export function loadCollection(id: number, version: number): Promise<CollectionView> {
  const cached = colCache.get(id);
  if (cached && cached.version === version) return Promise.resolve(cached.data);
  const key = `${id}:${version}`;
  const active = colInFlight.get(key);
  if (active) return active;

  const req = api
    .collection(id)
    .then((data) => {
      const prev = colCache.get(id);
      if (!prev || version >= prev.version) {
        colCache.set(id, { version, data });
      }
      return data;
    })
    .finally(() => {
      colInFlight.delete(key);
    });
  colInFlight.set(key, req);
  return req;
}

/** Compute a fresh random header pick (letter covers + inked backdrop) for a collection. */
export function computeHeaderPick(data: CollectionView, keepBackdrop?: BackdropPick | null, keepLetters?: number[] | null): HeaderPick {
  const letters = [...data.name].filter((ch) => ch !== " ").length;
  const seed = Math.floor(Math.random() * 2 ** 32);
  const shuffled = (n: number) => Math.imul(n ^ seed, 2654435761) >>> 0;

  let letterCovers: number[];
  if (keepLetters?.length) {
    letterCovers = keepLetters;
  } else {
    letterCovers = data.series
      .filter((s) => s.coverId != null)
      .sort((a, b) => Number(b.coverReady) - Number(a.coverReady) || shuffled(a.id) - shuffled(b.id))
      .slice(0, letters)
      .map((s) => s.coverId!);
  }

  const pool = data.series
    .filter((s) => {
      const c = hue(s.coverColor);
      return s.coverId != null && !!c && c.chroma > 0.12 && !(c.h >= 150 && c.h <= 200);
    })
    .sort((a, b) => shuffled(a.id) - shuffled(b.id));
  const free = pool.filter((s) => !letterCovers.includes(s.coverId!));
  const choice = free.length ? free : pool;

  let backdrop: BackdropPick | null = null;
  if (keepBackdrop && choice.some((s) => s.coverId === keepBackdrop.id)) {
    backdrop = keepBackdrop;
  } else {
    const s: SeriesSummary | undefined = choice.find((x) => x.printed) ?? choice[0];
    if (s) {
      backdrop = { id: s.coverId!, hue: hue(s.coverColor)!.h, at: 20 + (shuffled(s.id) % 61) };
    } else if (keepBackdrop) {
      backdrop = keepBackdrop;
    } else {
      const any = data.series.find((x) => x.coverId != null);
      if (any) backdrop = { id: any.coverId!, hue: null, at: 20 + (shuffled(any.id) % 61) };
    }
  }

  return { letterCovers, backdrop };
}

/** Kick off high-priority pre-decoding for a header's letter covers and backdrop print. */
export function warmHeaderPick(pick: HeaderPick, priority: "high" | "low" = "high") {
  if (pick.backdrop) {
    warmImage(printUrl(pick.backdrop.id), priority);
  }
  for (const cid of pick.letterCovers) {
    warmImage(coverUrl(cid), priority);
  }
}

/** Consume the pre-warmed header pick for a collection visit, or compute and warm one immediately. */
export function takeHeaderPick(data: CollectionView): HeaderPick {
  const ready = preparedPick.get(data.id);
  if (ready) {
    // Verify the pre-picked covers still exist in this collection (e.g. after a scan/delete).
    const ids = new Set(data.series.map((s) => s.coverId).filter((x): x is number => x != null));
    const lettersValid = ready.letterCovers.every((id) => ids.has(id));
    const backdropValid = !ready.backdrop || ids.has(ready.backdrop.id);
    if (lettersValid && backdropValid) {
      preparedPick.delete(data.id);
      warmHeaderPick(ready, "high");
      return ready;
    }
    preparedPick.delete(data.id);
  }
  const fresh = computeHeaderPick(data);
  warmHeaderPick(fresh, "high");
  return fresh;
}

/** Pre-pick and quietly decode the next visit's header art so revisiting is both fresh and instant.
 *  A pick that hasn't been used yet is kept: `takeHeaderPick` checks its covers are still there. */
export function prepareNextHeader(data: CollectionView, priority: "high" | "low" = "low") {
  if (!data.series.length || preparedPick.has(data.id)) return;
  const next = computeHeaderPick(data);
  preparedPick.set(data.id, next);
  warmHeaderPick(next, priority);
}

/** Warm a publisher/collection tab's data and upcoming header art (called on hover/focus or idle). */
export function warmCollection(id: number, version: number, priority: "high" | "low" = "high") {
  if (remote) return;
  const cached = colCache.get(id);
  if (cached && cached.version === version) {
    const existing = preparedPick.get(id);
    if (existing) {
      warmHeaderPick(existing, priority);
    } else {
      prepareNextHeader(cached.data, priority);
    }
    return;
  }
  loadCollection(id, version)
    .then((data) => {
      if (!preparedPick.has(id)) {
        prepareNextHeader(data, priority);
      } else {
        warmHeaderPick(preparedPick.get(id)!, priority);
      }
    })
    .catch(() => {});
}
