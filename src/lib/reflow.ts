// Covers moving to their new places when what's on a page changes: a filter, a sort, a book taken
// away or some just added. Only covers on screen (or just off it) move; the rest are simply there.

import { motionMs } from "./look.svelte";

const EASE = "cubic-bezier(.2,.7,0,1)";
/** How long a new cover waits for its picture before dropping in anyway. */
const PICTURE_WAIT = 400;
/** New covers land one after another, up to this many; any more land together. */
const IN_TURN = 8;

export class Reflow {
  #covers: () => HTMLElement[];
  #frame: () => HTMLElement | undefined;
  #was: Map<HTMLElement, DOMRect> | null = null;
  #top = 0;
  #runs = new Set<Animation>();
  /** New covers further down the page, dropped in when they're scrolled to. */
  #later: IntersectionObserver | null = null;
  #waiting = new Set<HTMLElement>();

  /** `frame` holds the covers: they move within it, so a page that gets shorter and scrolls up
   *  takes them along instead of leaving them over what's above. */
  constructor(frame: () => HTMLElement | undefined, covers: () => HTMLElement[]) {
    this.#frame = frame;
    this.#covers = covers;
  }

  /** Where everything is, noted just before the page changes. */
  before() {
    const els = motionMs(1, 1) ? this.#covers() : [];
    this.#was = els.length ? new Map(els.map((el) => [el, el.getBoundingClientRect()])) : null;
    this.#top = this.#frame()?.getBoundingClientRect().top ?? 0;
  }

  /** The page has changed: everything glides from where it was. `added` says which are new to it. */
  after(added: (el: HTMLElement) => boolean) {
    const was = this.#was;
    this.#was = null;
    if (!was) return;
    const els = this.#covers();
    const before = [...was.keys()];
    if (els.length === before.length && els.every((el, i) => el === before[i])) return;

    // Measured as they'll come to rest, not partway through an earlier move.
    for (const a of this.#runs) a.cancel();
    this.#runs.clear();
    const waiting = new Set(this.#waiting);
    this.stop();
    const now = els.map((el) => el.getBoundingClientRect());
    const shift = (this.#frame()?.getBoundingClientRect().top ?? this.#top) - this.#top;
    if (shift) for (const [el, r] of was) was.set(el, new DOMRect(r.x, r.y + shift, r.width, r.height));
    const H = window.innerHeight;
    const near = (r: DOMRect, by = 0) => r.width > 0 && r.bottom > -by && r.top < H + by;

    for (const [el, r] of was) if (!el.isConnected && near(r)) this.#leave(el, r);
    let n = 0;
    els.forEach((el, i) => {
      const b = now[i];
      const a = was.get(el);
      if (!near(b)) {
        if (waiting.has(el) || (!a && added(el))) this.#wait(el);
        return;
      }
      if (a && near(a, H / 2)) {
        const [dx, dy] = [a.left - b.left, a.top - b.top];
        if (Math.abs(dx) + Math.abs(dy) > 1) this.#run(el, [{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "none" }], { duration: motionMs(320, 480) });
      } else if (!a && added(el)) this.#drop(el, motionMs(180, 260) + Math.min(n++, IN_TURN) * motionMs(130, 190));
      else this.#run(el, [{ opacity: 0, transform: "scale(0.94)" }, { opacity: 1, transform: "none" }], { duration: motionMs(220, 340), delay: motionMs(110, 160) });
    });
  }

  /** Forgets the covers still waiting to be scrolled to (the page is going away). */
  stop() {
    this.#later?.disconnect();
    this.#later = null;
    this.#waiting.clear();
  }

  #wait(el: HTMLElement) {
    this.#later ??= new IntersectionObserver((seen) => {
      seen
        .filter((s) => s.isIntersecting)
        .forEach((s, i) => {
          const cover = s.target as HTMLElement;
          this.#later?.unobserve(cover);
          this.#waiting.delete(cover);
          if (motionMs(1, 1)) this.#drop(cover, Math.min(i, IN_TURN) * motionMs(130, 190));
        });
    });
    this.#waiting.add(el);
    this.#later.observe(el);
  }

  #run(el: HTMLElement, frames: Keyframe[], timing: KeyframeAnimationOptions) {
    const a = el.animate(frames, { easing: EASE, fill: "backwards", ...timing });
    this.#runs.add(a);
    a.onfinish = () => this.#runs.delete(a);
    return a;
  }

  /** A cover taken off the page fades where it stood, while the others close up. */
  #leave(el: HTMLElement, r: DOMRect) {
    el.inert = true;
    el.removeAttribute("data-book");
    el.removeAttribute("data-tile");
    Object.assign(el.style, {
      position: "fixed",
      zIndex: "1",
      boxSizing: "border-box",
      margin: "0",
      left: `${r.left}px`,
      top: `${r.top}px`,
      width: `${r.width}px`,
      height: `${r.height}px`,
      pointerEvents: "none",
    });
    document.body.appendChild(el);
    const a = el.animate([{ opacity: 1 }, { opacity: 0, transform: "scale(0.94)" }], { duration: motionMs(140, 220), easing: "ease-out", fill: "forwards" });
    a.onfinish = a.oncancel = () => el.remove();
  }

  /** A new cover drops into its place once the others have made room and its picture is in. */
  #drop(el: HTMLElement, delay: number) {
    const a = this.#run(
      el,
      [
        { opacity: 0, zIndex: 1, transform: "translateY(-52px) scale(1.14) rotate(-2deg)" },
        { opacity: 1, zIndex: 1, transform: "translateY(0) scale(0.975) rotate(0.4deg)", offset: 0.6 },
        { opacity: 1, zIndex: 1, transform: "none" },
      ],
      { duration: motionMs(380, 540), delay, easing: "cubic-bezier(.35,.1,.3,1)" },
    );
    const img = el.querySelector("img");
    if (!img || (img.complete && img.naturalWidth)) return;
    a.pause();
    const go = () => a.playState === "paused" && a.play();
    img.addEventListener("load", go, { once: true });
    setTimeout(go, PICTURE_WAIT);
  }
}
