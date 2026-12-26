// A library's panel on Home opening up into its page: the panel's frame grows into the frame round
// the library's name, its covers go to their places in the grid, and the rest of Home makes way.
// Home is gone as soon as the page changes, so what moves is a copy of it, under the bars.

import { motionMs } from "./look.svelte";
import { visible } from "./flight";

const EASE = "cubic-bezier(.65,0,.35,1)";
const OUT = "cubic-bezier(.2,.7,0,1)";
/** How long the panel waits for its page before it's let go. */
const WAIT = 1200;

/** How long the panel takes to grow, for the animations chosen in Settings (0: they're off). */
export const growMs = () => motionMs(430, 620);

type Loose = { cover: number | null; el: HTMLImageElement; w: number; h: number; cx: number; cy: number; turn: number; at: string };
type Grow = { library: number; ghost: HTMLElement; box: HTMLElement; covers: Loose[]; timer: ReturnType<typeof setTimeout> };
let going: Grow | null = null;

const bookOf = (img: HTMLImageElement) => Number(/\/cover\/(\d+)/.exec(img.src)?.[1] ?? 0) || null;
const place = (x: number, y: number, w: number, h: number, turn = 0, scale = 1) =>
  `translate(${x - w / 2}px, ${y - h / 2}px) rotate(${turn}deg) scale(${scale})`;

/** The panel clicked on Home, just before its library's page opens. */
export function growFrom(panel: HTMLElement, library: number) {
  letGo();
  const screen = panel.closest<HTMLElement>(".screen");
  if (!growMs() || !screen || !visible(panel.getBoundingClientRect())) return;
  const slot = panel.closest<HTMLElement>(".slot") ?? panel;
  const slots = [...screen.querySelectorAll<HTMLElement>(".slot, .shelf-h")];
  const from = panel.getBoundingClientRect();
  const boxes = slots.map((s) => s.getBoundingClientRect());

  const ghost = document.createElement("div");
  ghost.className = "growing";
  ghost.inert = true;
  Object.assign(ghost.style, { position: "fixed", inset: "0", zIndex: "calc(var(--z-bar) - 1)", overflow: "hidden", pointerEvents: "none" });
  const at = screen.getBoundingClientRect();
  const copy = screen.cloneNode(true) as HTMLElement;
  Object.assign(copy.style, { position: "absolute", left: `${at.left}px`, top: `${at.top}px`, width: `${at.width}px`, height: `${at.height}px` });
  ghost.appendChild(copy);

  // The panel itself: its frame and name, since its covers go on their own.
  const box = document.createElement("div");
  const style = getComputedStyle(panel);
  Object.assign(box.style, {
    position: "absolute",
    boxSizing: "border-box",
    left: `${from.left}px`,
    top: `${from.top}px`,
    width: `${from.width}px`,
    height: `${from.height}px`,
    border: `${style.borderTopWidth} solid ${style.borderTopColor}`,
    background: style.backgroundColor,
    overflow: "hidden",
  });
  const name = panel.querySelector<HTMLElement>(".caption");
  if (name) {
    // Its name fades as the page's own takes over. (Its looks come from being inside a panel.)
    const caption = name.cloneNode(true) as HTMLElement;
    const looks = getComputedStyle(name);
    for (const p of ["display", "position", "inset", "alignItems", "justifyContent", "gap", "padding", "margin", "border", "borderBottom", "background", "boxSizing", "width", "height"] as const) caption.style[p] = looks[p];
    box.appendChild(caption);
    caption.animate([{ opacity: 1 }, { opacity: 0 }], { duration: growMs() * 0.45, delay: growMs() * 0.1, fill: "forwards" });
  }
  ghost.appendChild(box);

  const covers = [...panel.querySelectorAll<HTMLElement>(".cover")].flatMap((c): Loose[] => {
    const img = c.querySelector("img");
    if (!img?.naturalWidth) return [];
    const r = c.getBoundingClientRect();
    const s = getComputedStyle(c);
    const m = new DOMMatrix(s.transform);
    const scale = Math.hypot(m.a, m.b);
    const [w, h] = [c.offsetWidth * scale, c.offsetHeight * scale];
    const el = document.createElement("img");
    el.decoding = "sync";
    el.src = img.currentSrc || img.src;
    el.alt = "";
    const [cx, cy, turn] = [r.left + r.width / 2, r.top + r.height / 2, (Math.atan2(m.b, m.a) * 180) / Math.PI];
    const start = place(cx, cy, w, h, turn);
    Object.assign(el.style, {
      position: "absolute",
      left: "0",
      top: "0",
      width: `${w}px`,
      height: `${h}px`,
      objectFit: "cover",
      borderRadius: "2px",
      boxShadow: s.boxShadow,
      filter: s.filter === "none" ? "brightness(1)" : s.filter,
      transform: start,
      zIndex: s.zIndex === "1" ? "2" : "1",
      willChange: "transform",
    });
    ghost.appendChild(el);
    return [{ cover: bookOf(img), el, w, h, cx, cy, turn, at: start }];
  });

  document.body.appendChild(ghost);
  // The rest of Home makes way: the book you're in goes up, the other panels off to their sides.
  const ms = growMs();
  const away = (el: Element | null | undefined, x: number, y: number) =>
    el?.animate([{ transform: "none" }, { transform: `translate(${x}px, ${y}px)` }], { duration: ms * 0.85, easing: "cubic-bezier(.5,0,.4,1)", fill: "forwards" });
  const hero = screen.querySelector<HTMLElement>(".hero")?.getBoundingClientRect();
  if (hero) away(copy.querySelector(".hero"), 0, -(hero.bottom + 20));
  [...copy.querySelectorAll<HTMLElement>(".slot, .shelf-h")].forEach((s, i) => {
    const r = boxes[i];
    if (slots[i] === slot) s.style.visibility = "hidden";
    else if (r.top > from.top + 20) away(s, 0, innerHeight - r.top + 20);
    else if (r.bottom < from.bottom - 20) away(s, 0, -(r.bottom + 20));
    else if (r.left < from.left) away(s, -(r.right + 20), 0);
    else away(s, innerWidth - r.left + 20, 0);
  });
  going = { library, ghost, box, covers, timer: setTimeout(letGo, WAIT) };
}

/** Lets the panel go where it is, when its page never came or was left. */
export function letGo() {
  const g = going;
  if (!g) return;
  going = null;
  clearTimeout(g.timer);
  g.ghost.animate([{ opacity: 1 }, { opacity: 0 }], { duration: motionMs(160, 260), fill: "forwards" }).onfinish = () => g.ghost.remove();
}

/** Whether a panel is on its way to this library's page. */
export const growingInto = (library: number) => going?.library === library;

/**
 * The page is laid out: the panel grows onto `top`, the frame round the library's name, and its
 * covers onto theirs in the grid (`art` finds a cover's place). Returns a way to end it early; `done`
 * runs once the frame is there.
 */
export function growOnto(top: HTMLElement, art: (cover: number) => HTMLElement | null, done: () => void): () => void {
  const g = going;
  if (!g) return (done(), () => {});
  going = null;
  clearTimeout(g.timer);
  const ms = growMs();
  const to = top.getBoundingClientRect();
  const from = g.box.getBoundingClientRect();

  // The cover printed behind the name, zoomed out inside the frame as it opens.
  const print = top.querySelector<HTMLElement>(":scope > .print");
  if (print) {
    const inner = document.createElement("div");
    Object.assign(inner.style, { position: "absolute", left: "50%", top: "50%", width: `${to.width - 8}px`, height: `${to.height - 8}px`, translate: "-50% -50%" });
    inner.appendChild(print.cloneNode(true));
    g.box.prepend(inner);
    const small = Math.max(0.62, (from.height / to.height) * 1.02, (from.width / to.width) * 1.02);
    inner.animate([{ transform: `scale(${small})`, opacity: 0 }, { opacity: 1, offset: 0.4 }, { transform: "none", opacity: 1 }], { duration: ms, easing: EASE, fill: "both" });
  }

  const hidden: HTMLElement[] = [];
  const show = (e: HTMLElement) => (e.style.visibility = "");
  const flights = g.covers.map((c, i) => {
    const target = c.cover !== null ? art(c.cover) : null;
    if (target) target.closest<HTMLElement>("[data-tile]")?.style.setProperty("animation", "none");
    const r = target?.getBoundingClientRect();
    if (!target || !r || !visible(r)) {
      const drop = c.el.animate([{ opacity: 1 }, { opacity: 0, transform: `${place(c.cx, c.cy + 160, c.w, c.h, c.turn)}` }], { duration: ms * 0.7, easing: "ease-in", fill: "forwards" });
      return drop.finished;
    }
    target.style.visibility = "hidden";
    hidden.push(target);
    const settle = place(r.left + r.width / 2, r.top + r.height / 2, c.w, c.h, 0, r.width / c.w);
    const fly = c.el.animate([{ transform: c.at }, { transform: settle, filter: "brightness(1)" }], { duration: ms * 1.06, delay: i * ms * 0.08, easing: OUT, fill: "both" });
    return fly.finished.then(() => (show(target), c.el.remove()));
  });

  let ended = false;
  const framed = g.box.animate(
    [
      { left: `${from.left}px`, top: `${from.top}px`, width: `${from.width}px`, height: `${from.height}px` },
      { left: `${to.left}px`, top: `${to.top}px`, width: `${to.width}px`, height: `${to.height}px` },
    ],
    { duration: ms, easing: EASE, fill: "forwards" },
  );
  framed.finished.then(() => {
    if (ended) return;
    done();
    g.box.remove();
  }, () => {});
  const end = () => {
    if (ended) return;
    ended = true;
    hidden.forEach(show);
    g.ghost.remove();
    done();
  };
  Promise.allSettled([framed.finished, ...flights]).then(end);
  return end;
}
