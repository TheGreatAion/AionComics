// A book opening: its cover comes up off the page it was on, grows to where the pages go, and swings
// open on its spine. With one page showing, the cover lets go once it's open. With two, the closed
// book comes to the middle of the screen first, and the back of the cover is the other page. Manga
// opens the other way.

import { motionMs } from "./look.svelte";

type Box = { left: number; top: number; width: number; height: number };

const LIFT = 0.55; // the share of the time the book spends coming up
const FRAMES = 48;
const DECODE_WAIT = 150;

const mix = (a: number, b: number, k: number) => a + (b - a) * k;
const span = (t: number, from: number, to: number) => Math.min(1, Math.max(0, (t - from) / (to - from)));
const cubic = (x: number) => (x < 0.5 ? 4 * x ** 3 : 1 - (-2 * x + 2) ** 3 / 2);
const quad = (x: number) => (x < 0.5 ? 2 * x * x : 1 - (-2 * x + 2) ** 2 / 2);

/** How long a book takes to open, for the animations chosen in Settings (0: they're off). */
export const openingMs = () => motionMs(720, 1100);

function el(parent: HTMLElement, tag: string, style: Partial<CSSStyleDeclaration>) {
  const e = document.createElement(tag);
  Object.assign(e.style, { position: "absolute", left: "0", top: "0", width: "100%", height: "100%", ...style });
  parent.appendChild(e);
  return e;
}
function picture(parent: HTMLElement, src: string, style: Partial<CSSStyleDeclaration> = {}) {
  const img = el(parent, "img", { objectFit: "cover", ...style }) as HTMLImageElement;
  img.alt = "";
  img.decoding = "sync";
  img.src = src;
  return img;
}

/**
 * Opens `book` from the cover at `from` onto the page `under`, with `back` the page on the other side
 * of the spine when two show. `rtl` hinges it on the right. Returns a way to end it early; `done` runs
 * once either way.
 */
export function openBook(o: {
  cover: HTMLImageElement;
  /** The cover at full size: the book's first page. */
  sharp: string;
  under: HTMLImageElement;
  back: HTMLImageElement | null;
  rtl: boolean;
  /** The copy is on screen, over the cover. */
  started?: () => void;
  done: () => void;
}): () => void {
  const duration = openingMs();
  const from: Box = o.cover.getBoundingClientRect();
  const to: Box = o.under.getBoundingClientRect();
  const other = o.back?.getBoundingClientRect();
  const filter = getComputedStyle(o.under).filter;

  const stage = document.createElement("div");
  stage.className = "opening";
  stage.setAttribute("aria-hidden", "true");
  Object.assign(stage.style, { position: "fixed", inset: "0", zIndex: "300", pointerEvents: "none", perspective: "2600px", overflow: "hidden" });
  const book = el(stage, "div", {
    left: `${to.left}px`,
    top: `${to.top}px`,
    width: `${to.width}px`,
    height: `${to.height}px`,
    transformOrigin: "0 0",
    transformStyle: "preserve-3d",
    willChange: "transform",
  });
  const page = el(book, "div", {});
  picture(page, o.under.currentSrc || o.under.src, { filter });
  const shade = el(page, "div", { background: `linear-gradient(${o.rtl ? 270 : 90}deg, rgb(0 0 0 / 0.75), rgb(0 0 0 / 0.3))` });

  const cover = el(book, "div", { transformOrigin: `${o.rtl ? "100%" : "0"} 50%`, transformStyle: "preserve-3d", willChange: "transform" });
  const face = { backfaceVisibility: "hidden", overflow: "hidden" };
  const front = el(cover, "div", face);
  const small = picture(front, o.cover.currentSrc || o.cover.src);
  // The small cover is soft at this size: the sharp one takes its place as soon as it's in.
  // (Not when it's another picture: some covers are made from a later page.)
  const shape = o.cover.naturalHeight / o.cover.naturalWidth;
  const sharp = picture(front, o.sharp, { opacity: "0", filter });
  sharp.decoding = "async";
  sharp.decode().then(() => {
    if (Math.abs(sharp.naturalHeight / sharp.naturalWidth / shape - 1) < 0.03) sharp.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 120, fill: "forwards" });
  }, () => {});
  const dusk = el(front, "div", { background: "#000", opacity: "0" });
  const back = el(cover, "div", { ...face, transform: "rotateY(180deg)", background: o.rtl ? "linear-gradient(270deg, #57534a, #8b867a 30%, #6a665c)" : "linear-gradient(90deg, #6a665c, #8b867a 70%, #57534a)" });
  let night: HTMLElement | null = null;
  if (o.back && other) {
    // As wide and tall as the page really is, against the spine.
    Object.assign(back.style, {
      width: `${other.width}px`,
      height: `${other.height}px`,
      top: `${other.top - to.top}px`,
      left: o.rtl ? `${to.width - other.width}px` : "0",
    });
    picture(back, o.back.currentSrc || o.back.src, { filter });
    night = el(back, "div", { background: "#000", opacity: "0.5" });
  }

  // The closed book sits in the middle of the two pages until it opens.
  const middle = other ? (Math.min(to.left, other.left) + Math.max(to.left + to.width, other.left + other.width)) / 2 - to.width / 2 - to.left : 0;
  const path: Keyframe[] = [];
  const swing: Keyframe[] = [];
  const turned = (t: number) => (other ? quad(span(t, 0.32, 1)) : cubic(span(t, 0.27, 1)));
  for (let i = 0; i <= FRAMES; i++) {
    const t = i / FRAMES;
    const k = cubic(span(t, 0, LIFT));
    const q = turned(t);
    const x = mix(from.left - to.left, middle * (1 - q), k);
    const y = mix(from.top - to.top, 0, k) - 26 * Math.sin(Math.PI * k);
    path.push({ transform: `translate(${x}px, ${y}px) scale(${mix(from.width / to.width, 1, k)}, ${mix(from.height / to.height, 1, k)})` });
    swing.push({ transform: `rotateY(${(o.rtl ? 180 : -180) * q}deg)` });
  }

  let ended = false;
  let waiting: ReturnType<typeof setTimeout> | undefined;
  const hidden = [o.cover, o.under, ...(o.back ? [o.back] : [])];
  function end() {
    if (ended) return;
    ended = true;
    clearTimeout(waiting);
    hidden.forEach((e) => (e.style.visibility = ""));
    stage.remove();
    o.done();
  }
  // The pages wait out of sight; the cover stays until its copy can be drawn.
  hidden.slice(1).forEach((e) => (e.style.visibility = "hidden"));
  const start = () => {
    if (ended || stage.isConnected) return;
    clearTimeout(waiting);
    document.body.appendChild(stage);
    o.started?.();
    o.cover.style.visibility = "hidden";
    const run = (e: HTMLElement, frames: Keyframe[]) => e.animate(frames, { duration, easing: "linear", fill: "both" });
    run(cover, swing);
    run(shade, [{ opacity: 1 }, { opacity: 1, offset: 0.35 }, { opacity: 0, offset: 0.92 }, { opacity: 0 }]);
    run(dusk, [{ opacity: 0 }, { opacity: 0, offset: 0.35 }, { opacity: 0.5, offset: 0.68 }, { opacity: 0.5 }]);
    if (night) run(night, [{ opacity: 0.5 }, { opacity: 0.5, offset: 0.66 }, { opacity: 0, offset: 0.96 }, { opacity: 0 }]);
    else run(back, [{ opacity: 1 }, { opacity: 1, offset: 0.68 }, { opacity: 0, offset: 0.97 }, { opacity: 0 }]);
    run(book, path).onfinish = end;
  };
  // Drawn from its very first frame, so the cover on the page never blinks out.
  Promise.all([small.decode(), ...[...page.querySelectorAll("img")].map((i) => i.decode())]).then(start, start);
  waiting = setTimeout(start, DECODE_WAIT);
  return end;
}
