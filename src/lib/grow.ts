// A library's panel on Home, or a series' cover, opening up into its page: its frame grows into the
// frame round the name, its covers go to their places, and the rest of the screen makes way. Going
// back plays it the other way: the frame closes onto the panel or cover it came from.
// The old screen is gone as soon as the page changes, so what moves of it is a copy, under the bars.

import { motionMs } from "./look.svelte";
import { visible } from "./flight";

const EASE = "cubic-bezier(.65,0,.35,1)";
const OUT = "cubic-bezier(.2,.7,0,1)";
/** How long the panel waits for its page before it's let go. */
const WAIT = 1200;
/** Between two covers in a letter, as the name runs through them on the way back. */
const FLICK = 45;

/** How long the panel takes to grow, for the animations chosen in Settings (0: they're off). */
export const growMs = () => motionMs(430, 620);

type Box = { left: number; top: number; width: number; height: number };
type Loose = { cover: number | null; el: HTMLImageElement; w: number; h: number; cx: number; cy: number; turn: number; at: string; dim: string };
type Ghost = { ghost: HTMLElement; box: HTMLElement; timer: ReturnType<typeof setTimeout> };
/** A panel or cover on its way to the page `into`: "c4" is library 4, "s12" series 12. */
let going: (Ghost & { into: string; covers: Loose[] }) | null = null;
/** A page on its way back to `tile`, with where its covers were. */
let coming: (Ghost & { tile: string; inner: HTMLElement; name: Element | null; were: Map<number, { r: DOMRect; hide: () => void }>; spin: ReturnType<typeof setInterval> | undefined }) | null = null;
/** Where the frame of a page still opening has got to. */
let midway: (() => DOMRect) | null = null;
/** Ends the one that's landing. */
let landing: (() => void) | null = null;

const bookOf = (img: HTMLImageElement) => Number(/\/cover\/(\d+)/.exec(img.src)?.[1] ?? 0) || null;
const place = (x: number, y: number, w: number, h: number, turn = 0, scale = 1) =>
  `translate(${x - w / 2}px, ${y - h / 2}px) rotate(${turn}deg) scale(${scale})`;
const px = (b: Box) => ({ left: `${b.left}px`, top: `${b.top}px`, width: `${b.width}px`, height: `${b.height}px` });

/** The things on a screen that move on their own: each panel, cover or book, and what's between them. */
const UNIT = "[data-tile], [data-book], .slot";
function pieces(root: Element, out: HTMLElement[] = []) {
  for (const el of root.children) {
    if (!(el instanceof HTMLElement)) continue;
    if (!el.matches(`${UNIT}, .top`) && el.querySelector(UNIT)) pieces(el, out);
    else if (visible(el.getBoundingClientRect())) out.push(el);
  }
  return out;
}

/** A copy of a piece. A name whose letters are still running shows its own covers: a canvas's drawing
 *  isn't copied. */
function twinOf(el: HTMLElement) {
  const twin = el.cloneNode(true) as HTMLElement;
  twin.querySelectorAll("canvas").forEach((c) => c.remove());
  twin.querySelectorAll("svg.running:not(.hushed)").forEach((s) => s.classList.remove("running"));
  return twin;
}

/** A copy of each of these, in the same spot. What they're in comes along without a box of its own,
 *  so they look as they did there. */
function lift(screen: HTMLElement, els: HTMLElement[]) {
  const shells = new Map<Element, HTMLElement>();
  const shell = (el: HTMLElement): HTMLElement => {
    let s = shells.get(el);
    if (!s) {
      s = el.cloneNode(false) as HTMLElement;
      s.style.display = "contents";
      shells.set(el, s);
      if (el !== screen) shell(el.parentElement!).appendChild(s);
    }
    return s;
  };
  const copy = shell(screen);
  const boxes = els.map((el) => el.getBoundingClientRect());
  const list = els.map((el, i) => {
    const twin = twinOf(el);
    Object.assign(twin.style, { position: "absolute", margin: "0", boxSizing: "border-box", ...px(boxes[i]) });
    shell(el.parentElement!).appendChild(twin);
    return { el, twin, r: boxes[i] };
  });
  return { copy, list };
}

/** Which way each of these goes to clear the screen round `from`: up, down, or off to its side.
 *  Those going the same way go equally far, so they keep their spacing. The ones to the left fade on
 *  the way, before they show through the side panel. */
function ways(boxes: DOMRect[], from: Box, edge: number) {
  const round = (r: DOMRect) => r.top <= from.top && r.bottom >= from.top + from.height && r.left < from.left && r.right > from.left + from.width;
  const way = boxes.map((r) => (r.top > from.top + 40 ? "down" : r.bottom < from.top + 30 || round(r) ? "up" : r.left < from.left ? "left" : "right"));
  const far = (w: string, side: (r: DOMRect) => number, pick: (...n: number[]) => number) => pick(...boxes.filter((_, i) => way[i] === w).map(side));
  const by: Record<string, [number, number]> = {
    up: [0, -(far("up", (r) => r.bottom, Math.max) + 20)],
    down: [0, innerHeight - far("down", (r) => r.top, Math.min) + 20],
    left: [-(far("left", (r) => r.right, Math.max) - edge + 20), 0],
    right: [innerWidth - far("right", (r) => r.left, Math.min) + 20, 0],
  };
  return way.map((w) => ({ to: `translate(${by[w][0]}px, ${by[w][1]}px)`, left: w === "left" }));
}

function layer() {
  const ghost = document.createElement("div");
  ghost.className = "growing";
  ghost.inert = true;
  Object.assign(ghost.style, { position: "fixed", inset: "0", zIndex: "calc(var(--z-bar) - 2)", overflow: "hidden", pointerEvents: "none" });
  return ghost;
}

function frame(like: HTMLElement, at: Box) {
  const box = document.createElement("div");
  const s = getComputedStyle(like);
  const own = s.borderTopWidth !== "0px";
  Object.assign(box.style, { position: "absolute", boxSizing: "border-box", border: own ? `${s.borderTopWidth} solid ${s.borderTopColor}` : "4px solid var(--panel-line)", background: own ? s.backgroundColor : "var(--raised)", overflow: "hidden", ...px(at) });
  return box;
}

/** A panel's name bar. Its looks come from being inside the panel, so they're written down on it. */
function captionOf(panel: HTMLElement) {
  const name = panel.querySelector<HTMLElement>(".caption");
  if (!name) return null;
  const caption = name.cloneNode(true) as HTMLElement;
  const looks = getComputedStyle(name);
  for (const p of ["display", "position", "inset", "alignItems", "justifyContent", "gap", "padding", "margin", "borderTop", "borderRight", "borderBottom", "borderLeft", "background", "boxSizing", "width", "height"] as const) caption.style[p] = looks[p];
  return caption;
}

/** Loose copies of the covers in a panel. */
function fanOf(panel: HTMLElement, into: HTMLElement) {
  return [...panel.querySelectorAll<HTMLElement>(".cover")].flatMap((c): Loose[] => {
    const img = c.querySelector("img");
    if (!img) return [];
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
    const [at, dim] = [place(cx, cy, w, h, turn), s.filter === "none" ? "brightness(1)" : s.filter];
    Object.assign(el.style, {
      position: "absolute",
      left: "0",
      top: "0",
      width: `${w}px`,
      height: `${h}px`,
      objectFit: "cover",
      objectPosition: getComputedStyle(img).objectPosition,
      borderRadius: "2px",
      boxShadow: s.boxShadow,
      filter: dim,
      transform: at,
      zIndex: String((Number(s.zIndex) || 0) + 1),
      willChange: "transform",
    });
    into.appendChild(el);
    return [{ cover: bookOf(img), el, w, h, cx, cy, turn, at, dim }];
  });
}

/** The panel on Home, or the cover in a library, clicked just before its page opens. */
export function growFrom(from: HTMLElement | null | undefined, into: string) {
  letGo();
  const ms = growMs();
  const screen = from?.closest<HTMLElement>(".screen, .page");
  const at = from?.getBoundingClientRect();
  if (!ms || !from || !at || !screen || !visible(at)) return;
  const ghost = layer();
  // A cover beside a library's name goes without the frame it's in.
  const { copy, list } = lift(screen, pieces(screen).filter((p) => !p.contains(from) || p.matches(".top")));
  for (const { el, twin } of list) if (el.contains(from)) (twin.querySelectorAll("*")[[...el.querySelectorAll("*")].indexOf(from)] as HTMLElement).style.visibility = "hidden";
  ghost.appendChild(copy);
  const box = frame(from, at);
  // A panel's name fades as the page's own takes over.
  const caption = captionOf(from);
  if (caption) {
    caption.style.width = "100%";
    box.appendChild(caption);
    caption.animate([{ opacity: 1 }, { opacity: 0 }], { duration: ms * 0.45, delay: ms * 0.1, fill: "forwards" });
  }
  ghost.appendChild(box);
  // A series' own cover goes along by itself (see carryIn).
  const covers = caption ? fanOf(from, ghost) : [];
  document.body.appendChild(ghost);

  const off = ways(list.map((p) => p.r), at, screen.getBoundingClientRect().left);
  list.forEach(({ twin }, i) =>
    twin.animate([{ transform: "none" }, ...(off[i].left ? [{ opacity: 0, offset: 0.6 }] : []), { transform: off[i].to, ...(off[i].left && { opacity: 0 }) }], { duration: ms * 0.85, easing: "cubic-bezier(.5,0,.4,1)", fill: "forwards" }),
  );
  going = { into, ghost, box, covers, timer: setTimeout(letGo, WAIT) };
}

/** Lets go of whatever is on its way, when its page never came or was left. */
export function letGo() {
  landing?.();
  for (const g of [going, coming]) {
    if (!g) continue;
    clearTimeout(g.timer);
    g.ghost.animate([{ opacity: 1 }, { opacity: 0 }], { duration: motionMs(160, 260), fill: "forwards" }).onfinish = () => g.ghost.remove();
  }
  clearInterval(coming?.spin);
  going = coming = null;
}

/** Whether a panel or cover is on its way to this page. */
export const growingInto = (page: string) => going?.into === page;

/** Runs `end` once, when everything has finished or it's called. */
function landed(all: Promise<unknown>[], after: () => void) {
  let ended = false;
  const end = () => {
    if (ended) return;
    ended = true;
    if (landing === end) landing = null;
    after();
  };
  landing = end;
  Promise.allSettled(all).then(end);
  return end;
}

/**
 * The page is laid out: the panel grows onto `top`, the frame round the name, and its covers onto
 * theirs (`art` finds a cover's place). Returns a way to end it early; `done` runs once the frame is
 * there.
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
    const twin = print.cloneNode(true) as HTMLElement;
    inner.appendChild(twin);
    g.box.prepend(inner);
    // Its sharp print comes in on the way, if it isn't there yet. The page's own is drawn the moment
    // it's shown, not a few frames later.
    const crisp = twin.querySelector<HTMLImageElement>("img.sharp:not(.in)");
    crisp?.decode().then(() => crisp.animate([{ opacity: 0 }, { opacity: 1 }], { duration: ms * 0.3, fill: "forwards" }), () => {});
    for (const img of print.querySelectorAll("img")) {
      img.decoding = "sync";
      img.decode().catch(() => {});
    }
    const small = Math.max(0.62, (from.height / to.height) * 1.02, (from.width / to.width) * 1.02);
    inner.animate([{ transform: `scale(${small})`, opacity: 0 }, { opacity: 1, offset: 0.4 }, { transform: "none", opacity: 1 }], { duration: ms, easing: EASE, fill: "both" });
  }

  // One after another, however many there are: the last leaves at the same moment.
  const gap = (ms * 0.16) / Math.max(2, g.covers.length - 1);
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
    const fly = c.el.animate([{ transform: c.at }, { transform: settle, filter: "brightness(1)" }], { duration: ms * 1.06, delay: i * gap, easing: OUT, fill: "both" });
    return fly.finished.then(() => (show(target), c.el.remove()));
  });

  const framed = g.box.animate([px(from), px(to)], { duration: ms, easing: EASE, fill: "forwards" });
  midway = () => g.box.getBoundingClientRect();
  let ended = false;
  framed.finished.then(() => {
    if (ended) return;
    midway = null;
    done();
    g.box.remove();
  }, () => {});
  return landed([framed.finished, ...flights], () => {
    ended = true;
    midway = null;
    hidden.forEach(show);
    g.ghost.remove();
    done();
  });
}

/**
 * A page about to be left for the one with its panel or cover on it (`tile`: "c4", "s12"). `top` is
 * the frame round its name; `taken` a cover already on its way back (see carryBack).
 */
export function shrinkFrom(top: HTMLElement | null | undefined, tile: string, taken?: { img: HTMLImageElement; clone: HTMLImageElement } | null) {
  // Left while still opening, it turns round where it is.
  const mid = midway?.() ?? going?.box.getBoundingClientRect();
  if (going) (going.ghost.remove(), clearTimeout(going.timer), (going = null));
  letGo();
  const ms = growMs();
  const screen = top?.parentElement;
  if (!ms || !top || !screen) return;
  const r = top.getBoundingClientRect();
  // Scrolled far past its name, it comes from just over the top.
  const at = mid ?? { left: r.left, top: Math.max(r.top, 56 - r.height), width: r.width, height: r.height };
  const ghost = layer();
  // Until the other screen is ready to be seen.
  ghost.style.background = "var(--bg)";
  const { copy, list } = lift(screen, pieces(screen).filter((p) => p !== top));
  ghost.appendChild(copy);
  copy.style.display = "block";
  copy.style.position = "static";
  copy.animate([{ opacity: mid ? 0 : 1 }, { opacity: 0 }], { duration: ms * 0.45, fill: "forwards" });

  const were = new Map<number, { r: DOMRect; hide: () => void }>();
  for (const p of list) {
    const twins = p.twin.querySelectorAll("img");
    p.el.querySelectorAll("img").forEach((img, i) => {
      const hide = () => ((twins[i].closest<HTMLElement>(".art, .cover") ?? twins[i]).style.visibility = "hidden");
      const [book, b] = [bookOf(img), img.getBoundingClientRect()];
      if (img === taken?.img) hide();
      else if (book !== null && p.el.matches(UNIT) && visible(b) && !were.has(book)) were.set(book, { r: b, hide });
    });
  }

  const box = frame(top, at);
  const inner = twinOf(top);
  Object.assign(inner.style, { position: "absolute", left: "50%", top: "50%", translate: "-50% -50%", margin: "0", boxSizing: "border-box", width: `${r.width}px`, height: `${r.height}px`, borderColor: "transparent", background: "none" });
  box.appendChild(inner);
  ghost.appendChild(box);
  for (const c of inner.querySelectorAll(":scope > .caption")) c.animate([{ opacity: 1 }, { opacity: 0 }], { duration: ms * 0.25, fill: "forwards" });

  // Its letters run through covers again.
  const name = inner.querySelector(".headline");
  const letters = [...(name?.querySelectorAll("image") ?? [])];
  const pool = [...new Set([...letters.map((l) => l.getAttribute("href")!), ...[...screen.querySelectorAll<HTMLImageElement>("[data-tile] img, [data-book] img")].slice(0, 14).filter((i) => i.naturalWidth).map((i) => i.src)])];
  let n = 0;
  const spin = pool.length > 1 ? setInterval(() => (n++, letters.forEach((l, i) => l.setAttribute("href", pool[(i * 5 + n) % pool.length]))), FLICK) : undefined;

  // A book's details along the bottom slide away.
  const bar = document.querySelector<HTMLElement>(".bookbar");
  if (bar) {
    const b = bar.getBoundingClientRect();
    const twin = bar.cloneNode(true) as HTMLElement;
    Object.assign(twin.style, { position: "absolute", right: "auto", bottom: "auto", zIndex: "3", ...px(b) });
    ghost.appendChild(twin);
    twin.animate([{ transform: "none" }, { transform: `translateY(${b.height + 40}px)` }], { duration: ms * 0.5, easing: "cubic-bezier(.4,0,.7,1)", fill: "forwards" });
  }

  document.body.insertBefore(ghost, taken?.clone.isConnected ? taken.clone : null);
  coming = { tile, ghost, box, inner, name, were, spin, timer: setTimeout(letGo, WAIT) };
}

/** Whether a page is closing back onto the screen now opening. */
export const shrinking = () => !!coming;

/**
 * The screen gone back to is laid out: the page's frame closes onto the panel or cover it came from,
 * its covers go back to their places, and the rest of the screen comes back in. When that place isn't
 * in view, the screen is simply there. Returns a way to end it early.
 */
export function shrinkOnto(root: HTMLElement): () => void {
  const g = coming;
  if (!g) return () => {};
  const goal = root.querySelector<HTMLElement>(`[data-panel="${g.tile}"], [data-tile="${g.tile}"] :is(.art, .fcover)`);
  const to = goal?.getBoundingClientRect();
  coming = null;
  clearTimeout(g.timer);
  if (!goal || !to || !visible(to)) {
    clearInterval(g.spin);
    g.ghost.remove();
    return () => {};
  }
  const ms = growMs();
  g.ghost.style.background = "";
  const from = g.box.getBoundingClientRect();

  const rest = pieces(root).filter((p) => !p.contains(goal));
  const off = ways(rest.map((p) => p.getBoundingClientRect()), to, root.getBoundingClientRect().left);
  const moves = rest.map((p, i) =>
    p.animate([{ transform: off[i].to, ...(off[i].left && { opacity: 0 }) }, ...(off[i].left ? [{ opacity: 0, offset: 0.4 }] : []), { transform: "none" }], { duration: ms * 0.85, delay: ms * 0.15, easing: "cubic-bezier(.6,0,.4,1)", fill: "backwards" }),
  );

  const panel = goal.dataset.panel !== undefined;
  let flights: Promise<unknown>[] = [];
  if (panel) {
    const caption = captionOf(goal);
    if (caption) {
      caption.style.width = "100%";
      g.box.appendChild(caption);
      caption.animate([{ opacity: 0 }, { opacity: 0, offset: 0.55 }, { opacity: 1 }], { duration: ms, fill: "both" });
    }
    flights = fanOf(goal, g.ghost).map((c) => {
      const was = c.cover !== null ? g.were.get(c.cover) : undefined;
      was?.hide();
      const start = was
        ? { transform: place(was.r.left + was.r.width / 2, was.r.top + was.r.height / 2, c.w, c.h, 0, was.r.width / c.w), filter: "brightness(1)", opacity: 1 }
        : { transform: place(c.cx, c.cy + 160, c.w, c.h, c.turn), filter: c.dim, opacity: 0 };
      return c.el.animate([start, { transform: c.at, filter: c.dim, opacity: 1 }], { duration: ms, easing: EASE, fill: "both" }).finished;
    });
    // Not seen yet, but it can be pressed again already.
    goal.style.opacity = "0";
    // Its buttons come once it's there.
    for (const b of goal.parentElement?.querySelectorAll(":scope > :not([data-panel])") ?? []) b.animate([{ opacity: 0 }, {}], { duration: motionMs(130, 200), delay: ms, fill: "backwards" });
  } else {
    goal.closest("[data-tile]")?.animate([{ opacity: 0 }, { opacity: 0, offset: 0.85 }, {}], { duration: ms, fill: "backwards" });
  }

  const full = g.inner.offsetHeight;
  const small = Math.max(0.5, (to.height / full) * 1.02);
  const big = Math.min(1, Math.max(0.62, (from.height / full) * 1.02, (from.width / g.inner.offsetWidth) * 1.02));
  g.inner.animate([{ transform: `scale(${big})`, opacity: 1 }, { opacity: 1, offset: 0.55 }, { transform: `scale(${small})`, opacity: 0 }], { duration: ms, easing: EASE, fill: "both" });
  g.name?.animate([{ opacity: 1 }, { opacity: 1, offset: 0.3 }, { opacity: 0, offset: 0.7 }, { opacity: 0 }], { duration: ms, fill: "both" });
  // The page's paper turns into the panel's: over a printed cover it's dark in either theme.
  g.box.animate([{}, { backgroundColor: panel ? getComputedStyle(goal).backgroundColor : "transparent" }], { duration: ms * 0.7, easing: "ease-in", fill: "forwards" });
  const framed = g.box.animate([px(from), px(to)], { duration: ms, easing: EASE, fill: "forwards" });
  let early = true;
  framed.finished.then(() => (early = false), () => {});
  return landed([framed.finished, ...flights], () => {
    clearInterval(g.spin);
    goal.style.opacity = "";
    if (early) moves.forEach((m) => m.cancel());
    if (panel || early) g.ghost.remove();
    else g.ghost.animate([{ opacity: 1 }, { opacity: 0 }], { duration: motionMs(100, 140), fill: "forwards" }).onfinish = () => g.ghost.remove();
  });
}
