// The "read" check stamped onto a cover when it's marked read, and the cover giving a little under
// it. Several marked at once land one after another. Used as `in:stamp`, so it plays when a check
// arrives on a page that's already up, not when the page opens.

import { closeMs, visible } from "./flight";
import { motionMs } from "./look.svelte";
import { reader } from "./state.svelte";

/** Checks arriving this close together are one batch; past the last in turn they land together. */
const BATCH_MS = 60;
const IN_TURN = 12;
let last = -BATCH_MS;
let turn = 0;

const ease = (k: number) => 1 - (1 - k) ** 3;

export function stamp(node: Element) {
  const duration = motionMs(260, 380);
  const art = node.closest<HTMLElement>(".art");
  if (!duration || !art || !visible(node.getBoundingClientRect())) return { duration: 0 };
  const now = performance.now();
  turn = now - last < BATCH_MS ? turn + 1 : 0;
  last = now;
  // A book finished in the reader is stamped once its page has flown back onto the cover.
  const delay = (reader.id !== null ? closeMs() + 120 : 0) + Math.min(turn, IN_TURN) * motionMs(90, 130);
  art.animate([{ scale: 1 }, { scale: 0.975, offset: 0.35 }, { scale: 1 }], { duration, delay: delay + duration * 0.35, easing: "ease-out" });
  // The shade over a read cover comes with the check (see .card.done in Series).
  art.animate([{ opacity: 0, offset: 0 }], { duration, delay: delay + duration * 0.4, fill: "backwards", pseudoElement: "::after" });
  return {
    delay,
    duration,
    css: (t: number) => {
      const k = ease(t < 0.5 ? t * 2 : t * 2 - 1);
      return t < 0.5
        ? `opacity: ${k}; transform: scale(${2.1 - 1.22 * k}) rotate(${-16 + 19 * k}deg)`
        : `transform: scale(${0.88 + 0.12 * k}) rotate(${3 - 3 * k}deg)`;
    },
  };
}
