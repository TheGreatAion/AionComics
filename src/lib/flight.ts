// A cover flying from one place to another: a book opening into the reader and closing back, a series
// opening from its cover in a library, the next book stepping forward off the end card.

type Box = { left: number; top: number; width: number; height: number };

import { tick } from "svelte";
import { motionMs } from "./look.svelte";

const EASE = "cubic-bezier(.2,.7,0,1)";
/** Closing starts gently and settles slowly, in step with the library fading in behind it. */
export const CLOSE_EASE = "cubic-bezier(.32,.08,.16,1)";
/** How long a cover takes to fly, for the animations chosen in Settings (0: they're off). */
export const flightMs = () => motionMs(360, 620);
/** How long a page takes to fly back into its cover, and how long the reader fades when it can't. */
export const closeMs = () => motionMs(460, 680);
export const fadeMs = () => motionMs(220, 340);

// The longest a flight waits for a picture to be ready before going ahead anyway.
const DECODE_WAIT = 120;
const LANDING_WAIT = 220;
const LANDING_FADE = 130;

export function visible(r: Box) {
  return r.width > 0 && r.top + r.height > 0 && r.top < window.innerHeight;
}

/** Whether most of it can be seen, clear of the top bar. */
export function mostlyVisible(r: Box) {
  const [top, bottom] = [Math.max(r.top, 64), Math.min(r.top + r.height, window.innerHeight)];
  return visible(r) && bottom - top > r.height * 0.6;
}

/** Whichever comes first: the picture being ready to draw, or the wait running out. */
function ready(img: HTMLImageElement, wait: number) {
  return Promise.race([img.decode().catch(() => {}), new Promise((r) => setTimeout(r, wait))]);
}

/** A copy of a picture, drawn over everything at `box`. */
function copy(src: string, box: Box) {
  const img = document.createElement("img");
  // Drawn with the very next frame, so there's no gap when what it copies goes away.
  img.decoding = "sync";
  img.src = src;
  img.alt = "";
  Object.assign(img.style, {
    position: "fixed",
    zIndex: "300",
    objectFit: "cover",
    pointerEvents: "none",
    borderRadius: "2px",
    left: `${box.left}px`,
    top: `${box.top}px`,
    width: `${box.width}px`,
    height: `${box.height}px`,
    transformOrigin: "0 0",
    willChange: "transform",
  });
  document.body.appendChild(img);
  return img;
}

/**
 * Animate a copy of `src` from one box to another, hiding the real elements while it moves. With
 * `landing`, the copy keeps its shape on the way, lands at the height of that image, and melts into it
 * at the end rather than vanishing, so any small difference between the two doesn't show as a jump.
 * `clone` is a copy already on screen at `from` (see hold), flown instead of a new one.
 */
export function fly(
  src: string,
  from: Box,
  to: Box,
  opts: { hide?: HTMLElement[]; done?: () => void; ms?: number; easing?: string; landing?: HTMLImageElement; clone?: HTMLImageElement } = {},
) {
  const duration = opts.ms ?? flightMs();
  if (!duration) {
    opts.clone?.remove();
    return void opts.done?.();
  }
  // The copy is laid out at the larger of the two boxes and moved with a transform, which the GPU
  // animates on its own, smooth even while the next screen is still loading. Scaling down from the
  // larger box keeps it sharp the whole way; it would start blurry scaled up from the smaller.
  const base = from.width > to.width ? from : to;
  const at = (b: Box) =>
    `translate(${b.left - base.left}px, ${b.top - base.top}px) scale(${b.width / base.width}, ${b.height / base.height})`;
  // The same shape as the page it started as, centered on the box: a wide spread going into a narrow
  // space isn't squashed.
  const onto = (b: Box): Box => {
    if (!opts.landing) return b;
    const width = (from.width * b.height) / from.height;
    return { left: b.left + (b.width - width) / 2, top: b.top, width, height: b.height };
  };
  const clone = opts.clone ?? copy(src, base);
  Object.assign(clone.style, {
    left: `${base.left}px`,
    top: `${base.top}px`,
    width: `${base.width}px`,
    height: `${base.height}px`,
    transform: at(from),
  });
  const hidden = opts.hide ?? [];
  // The real picture stays up until its copy can be drawn, so nothing blinks at the start.
  ready(clone, DECODE_WAIT).then(() => {
    hidden.forEach((el) => (el.style.visibility = "hidden"));
    const end = onto(to);
    const anim = clone.animate([{ transform: at(from) }, { transform: at(end) }], {
      duration,
      easing: opts.easing ?? EASE,
      fill: "forwards",
    });
    anim.onfinish = async () => {
      const landing = opts.landing;
      if (landing?.isConnected) await ready(landing, LANDING_WAIT);
      hidden.forEach((el) => (el.style.visibility = ""));
      opts.done?.();
      if (!landing?.isConnected) return clone.remove();
      // The picture may have moved or changed shape while the copy was in the air: glide onto it.
      const last = onto(landing.getBoundingClientRect());
      clone.animate(
        [
          { opacity: 1, transform: at(end) },
          { opacity: 0, transform: at(last) },
        ],
        { duration: LANDING_FADE, easing: "ease-out", fill: "forwards" },
      ).onfinish = () => clone.remove();
    };
  });
}

// ---- A cover carried from one screen to the next ----

/** A cover picked up off a screen that's going away: it stays where it was until it's set down. */
export type Held = { src: string; box: Box; clone: HTMLImageElement; timer: ReturnType<typeof setTimeout> };

/** Picks a cover up. If nothing sets it down within `wait` (the next screen is slow), it fades. */
export function hold(img: HTMLImageElement | null | undefined, wait = 1200): Held | null {
  const box = img?.getBoundingClientRect();
  if (!img || !box || !flightMs() || !img.naturalWidth || !visible(box)) return null;
  const src = img.currentSrc || img.src;
  const held: Held = { src, box, clone: copy(src, box), timer: setTimeout(() => drop(held), wait) };
  return held;
}

/** Lets a held cover go: it fades where it is. */
export function drop(held: Held) {
  clearTimeout(held.timer);
  held.clone.animate([{ opacity: 1 }, { opacity: 0 }], { duration: fadeMs(), easing: "ease-out", fill: "forwards" }).onfinish = () => held.clone.remove();
}

/** Flies a held cover onto a picture on the new screen, or lets it go when that isn't in view. */
export function setDown(held: Held, onto: HTMLImageElement | null | undefined, opts: { ms?: number; easing?: string; done?: () => void } = {}) {
  if (!held.clone.isConnected || !onto || !visible(onto.getBoundingClientRect())) {
    drop(held);
    return void opts.done?.();
  }
  clearTimeout(held.timer);
  fly(held.src, held.box, onto.getBoundingClientRect(), { ...opts, clone: held.clone, hide: [onto], landing: onto });
}

/** Between a library (or Want to read) and a series' page. `tile` is its place in the library's
 *  grid, `cover` the book whose cover it is. */
type Trip = { tile: string; series: number; cover: number | null };
let carried: (Trip & { held: Held }) | null = null;
let camefrom: Trip | null = null;

/** The cover clicked in a library's grid goes along to the series' page. */
export function carryIn(trip: Trip, img: HTMLImageElement | null | undefined) {
  camefrom = trip;
  carry(trip, img);
}

/** On the way back, a cover from the series' page returns to the grid: the one it came in with if
 *  that's in view, else the first of `others` that is. */
export function carryBack(series: number, find: (book: number) => HTMLImageElement | null | undefined, others: (number | undefined)[]) {
  const trip = camefrom?.series === series ? camefrom : { tile: `s${series}`, series, cover: null };
  const imgs = [trip.cover, ...others].map((b) => (b != null ? find(b) : null));
  const img = imgs.find((img) => img && visible(img.getBoundingClientRect()));
  carry(trip, img);
  return img && carried ? { img, clone: carried.held.clone } : null;
}

/** A series' place on the screen it was opened from: its own, or that of one book on Want to read. */
export const tileOf = (series: number) => (camefrom?.series === series ? camefrom.tile : `s${series}`);

function carry(trip: Trip, img: HTMLImageElement | null | undefined) {
  if (carried) drop(carried.held);
  const held = hold(img);
  // Under the bars, with the rest of what moves between two screens (see grow.ts).
  if (held) held.clone.style.zIndex = "calc(var(--z-bar) - 2)";
  carried = held ? { ...trip, held } : null;
}

/** Whether a cover is on its way to the screen now opening. */
export const carrying = () => !!carried?.held.clone.isConnected;

/** The cover on its way here, if there is one: whoever takes it sets it down. */
export function takeCarried(series?: number) {
  const c = carried;
  if (!c || (series !== undefined && c.series !== series)) return null;
  carried = null;
  return c;
}

/** Once a screen just drawn has its final layout and scroll position. */
export async function laidOut() {
  await tick();
  for (let i = 0; i < 2; i++) await new Promise((r) => requestAnimationFrame(r));
}
