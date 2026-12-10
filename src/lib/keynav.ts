// Arrow keys on library pages: move between covers (anything marked data-nav) and press Enter to
// open the one picked. ← and → go through them in reading order; ↑ and ↓ to the nearest one in the
// row above or below.

const DIRS = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down" } as const;
type Dir = (typeof DIRS)[keyof typeof DIRS];

/** Handle an arrow key; true if it moved (or kept) the pick. With `sideways` false, ← and → are
 *  left to the page until a cover is picked (Home flips its pile with them). */
export function arrowNav(e: KeyboardEvent, sideways = true): boolean {
  const dir = DIRS[e.key as keyof typeof DIRS];
  if (!dir) return false;
  const all = [...document.querySelectorAll<HTMLElement>("main [data-nav]")];
  if (!all.length) return false;
  const cur = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("[data-nav]");
  const at = cur ? all.indexOf(cur) : -1;

  let to: HTMLElement | null | undefined;
  if (at < 0) {
    // Nothing picked yet: start from the first visible cover in view.
    if (dir === "up" || (!sideways && dir !== "down")) return false;
    let first: HTMLElement | undefined;
    for (const el of all) {
      const r = el.getBoundingClientRect();
      if (r.width === 0 && r.height === 0) continue;
      first ??= el;
      if (r.bottom > 80) {
        to = el;
        break;
      }
    }
    to ??= first;
  } else if (dir === "left" || dir === "right") {
    const step = dir === "right" ? 1 : -1;
    for (let i = at + step; i >= 0 && i < all.length; i += step) {
      const r = all[i].getBoundingClientRect();
      if (r.width > 0 || r.height > 0) {
        to = all[i];
        break;
      }
    }
    if (!to) return true;
  } else {
    to = nearest(all, all[at], dir);
    if (!to) {
      // Up from the top row lets go, back to the top of the page.
      if (dir === "up") {
        all[at].blur();
        window.scrollTo({ top: 0, behavior: "smooth" });
      }
      return true;
    }
  }
  if (!to) return false;
  to.focus({ preventScroll: true });
  to.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "smooth" });
  return true;
}

/** In the nearest row above or below, the one most nearly in line. */
export function nearest(items: HTMLElement[], from: HTMLElement, dir: Dir) {
  const a = from.getBoundingClientRect();
  const ax = a.left + a.width / 2;
  const sign = dir === "down" ? 1 : -1;
  let bestRow = Infinity;
  const candidates: { el: HTMLElement; dy: number; dx: number }[] = [];
  for (const el of items) {
    if (el === from) continue;
    const r = el.getBoundingClientRect();
    if (r.width === 0 && r.height === 0) continue;
    const dy = (r.top - a.top) * sign;
    if (dy <= a.height / 3) continue;
    if (dy < bestRow) bestRow = dy;
    candidates.push({ el, dy, dx: Math.abs(r.left + r.width / 2 - ax) });
  }
  if (!candidates.length) return null;
  const limit = bestRow + a.height / 2;
  let best: { el: HTMLElement; dx: number } | null = null;
  for (const c of candidates) {
    if (c.dy < limit && (!best || c.dx < best.dx)) best = c;
  }
  return best?.el ?? null;
}

/** Enter with nothing on the page picked (no cover, no button), as opposed to Enter on a button. */
export function bareEnter(e: KeyboardEvent) {
  if (e.key !== "Enter" || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return false;
  const el = document.activeElement;
  return !el || el === document.body || !el.closest("main");
}
