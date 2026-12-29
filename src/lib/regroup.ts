// A box whose contents are laid out afresh, as one movement: the box grows or shrinks to its new
// height with its bottom edge staying put, what's in both layouts glides to its new place, what's
// gone fades out (a copy of it, laid over the box a moment) and what's new fades in.
//
// The parts it follows carry `data-part`, a name that changes when the part should fade rather than
// glide. A part marked `data-band` has a background of its own only in the open layout.

const EASE = "cubic-bezier(0.32, 0.72, 0, 1)";

interface Place {
  x: number;
  y: number;
  /** The size of its letters, as drawn now. */
  font: number;
}
interface Before {
  height: number;
  places: Map<string, Place>;
  /** What was on show, to fade out. */
  copy: HTMLElement;
  scrolled: number;
}

export class Regroup {
  #before: Before | null = null;
  /** Growing and gliding: started afresh from wherever they are when something changes again. */
  #moving: Animation[] = [];
  /** Fading in: left to finish. */
  #fading = new WeakMap<Element, Animation>();

  #parts(body: HTMLElement) {
    return [...body.querySelectorAll<HTMLElement>("[data-part]")].filter((n) => n.getClientRects().length);
  }
  #place(n: HTMLElement): Place {
    const r = n.getBoundingClientRect();
    const s = getComputedStyle(n);
    // Without the small rise of a fade still going, which carries on by itself.
    const rise = parseFloat(s.translate.split(" ")[1] ?? "0") || 0;
    const scale = s.transform === "none" ? 1 : new DOMMatrixReadOnly(s.transform).a;
    return { x: r.left, y: r.top - rise, font: parseFloat(s.fontSize) * scale };
  }

  /** Just before the contents change. */
  note(box: HTMLElement, body: HTMLElement) {
    const copy = body.cloneNode(true) as HTMLElement;
    const parts = this.#parts(body);
    // Something still fading in fades out from there.
    const fading = new Map(parts.filter((n) => this.#fading.get(n)?.playState === "running").map((n) => [n.dataset.part, getComputedStyle(n).opacity]));
    for (const n of copy.querySelectorAll<HTMLElement>("[data-part]")) n.style.opacity = fading.get(n.dataset.part) ?? "";
    this.#before = {
      height: box.getBoundingClientRect().height,
      places: new Map(parts.map((n) => [n.dataset.part!, this.#place(n)])),
      copy,
      scrolled: body.firstElementChild?.scrollTop ?? 0,
    };
  }

  /** Once they have: `to` is the box's new height, `ms` how long it takes to get there (0: at once). */
  play(box: HTMLElement, body: HTMLElement, to: number, ms: number) {
    const was = this.#before;
    this.#before = null;
    for (const a of this.#moving) a.cancel();
    this.#moving = [];
    if (!was || !ms) return;
    const move = (n: HTMLElement, from: Keyframe, till: Keyframe) => this.#moving.push(n.animate([from, till], { duration: ms, easing: EASE }));

    const parts = this.#parts(body);
    // Read together, before anything is set moving. The box is held by its bottom edge, so its
    // contents start lower (or higher) by as much as its height has changed.
    const places = parts.map((n) => this.#place(n));
    const lift = to - was.height;
    const grows = Math.abs(lift) > 0.5;
    const stayed = new Set<string>();
    let late = 0;
    parts.forEach((n, i) => {
      const name = n.dataset.part!;
      const from = was.places.get(name);
      const at = places[i];
      if (from) {
        stayed.add(name);
        const [x, y, scale] = [from.x - at.x, from.y - at.y - lift, from.font / at.font];
        if (Math.abs(x) > 0.5 || Math.abs(y) > 0.5 || Math.abs(scale - 1) > 0.01)
          move(n, { transformOrigin: "0 0", transform: `translate(${x}px, ${y}px) scale(${scale})` }, { transformOrigin: "0 0", transform: "none" });
        return;
      }
      this.#fading.get(n)?.cancel();
      const first = n.closest("[data-band]");
      const delay = ms * (first ? 0.1 : 0.19 + 0.07 * Math.min(late++, 4));
      this.#fading.set(
        n,
        n.animate([{ opacity: 0, translate: `0 ${grows ? 12 : 5}px` }, { opacity: 1, translate: "0 0" }], { duration: ms * 0.72, delay, easing: EASE, fill: "backwards" }),
      );
    });
    if (grows) move(box, { height: `${was.height}px` }, { height: `${to}px` });

    if ([...was.places.keys()].every((name) => stayed.has(name))) return;
    const opened = body.classList.contains("open") && !was.copy.classList.contains("open");
    if (opened)
      for (const n of body.querySelectorAll<HTMLElement>("[data-band]"))
        this.#moving.push(n.animate([{ backgroundColor: "transparent" }, { backgroundColor: getComputedStyle(n).backgroundColor }], { duration: ms * 0.55 }));
    for (const n of was.copy.querySelectorAll<HTMLElement>("[data-part]")) if (stayed.has(n.dataset.part!)) n.style.visibility = "hidden";
    was.copy.inert = true;
    was.copy.setAttribute("aria-hidden", "true");
    was.copy.classList.add("leaving");
    box.append(was.copy);
    if (was.scrolled) was.copy.firstElementChild!.scrollTop = was.scrolled;
    const gone = was.copy.animate([{ opacity: 1 }, { opacity: 0 }], { duration: ms * 0.3, fill: "forwards" });
    gone.onfinish = gone.oncancel = () => was.copy.remove();
  }
}
