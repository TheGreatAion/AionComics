// A panel's frame drawn on: two strokes from its top left corner, one along the top and down, one
// down and along the foot, meeting at the bottom right.

/** Draws `el`'s own border on over `ms`, after `delay`; its background comes in behind the pen. */
export function drawFrame(el: HTMLElement, delay: number, ms: number) {
  const style = getComputedStyle(el);
  const line = parseFloat(style.borderTopWidth) || 4;
  const color = style.borderTopColor; // before it's hidden below
  const { offsetWidth: w, offsetHeight: h } = el;
  const bare = { borderColor: "transparent", backgroundColor: "transparent" };
  el.animate([bare, { ...bare, offset: 0.35 }, { borderColor: "transparent", offset: 1 }], { duration: ms, delay, fill: "backwards" });
  const across = w / (w + h);
  // Each side: where it sits, which way it grows, and its share of the stroke.
  const sides: [Partial<CSSStyleDeclaration>, "X" | "Y", number, number][] = [
    [{ left: "0", top: "0", width: "100%", height: `${line}px` }, "X", 0, across],
    [{ right: "0", top: "0", width: `${line}px`, height: "100%" }, "Y", across, 1],
    [{ left: "0", top: "0", width: `${line}px`, height: "100%" }, "Y", 0, 1 - across],
    [{ left: "0", bottom: "0", width: "100%", height: `${line}px` }, "X", 1 - across, 1],
  ];
  const pen = document.createElement("span");
  Object.assign(pen.style, { position: "absolute", inset: `-${line}px`, zIndex: "3", pointerEvents: "none" });
  pen.setAttribute("aria-hidden", "true");
  // One pace for the whole stroke: slow to start, slow to stop.
  const pace = (x: number) => (x < 0.5 ? 2 * x * x : 1 - (-2 * x + 2) ** 2 / 2);
  for (const [place, axis, a, b] of sides) {
    const s = document.createElement("span");
    Object.assign(s.style, { position: "absolute", background: color, transformOrigin: "0 0", ...place });
    pen.appendChild(s);
    const frames = Array.from({ length: 25 }, (_, i) => ({ transform: `scale${axis}(${Math.min(1, Math.max(0, (pace(i / 24) - a) / (b - a || 1)))})` }));
    s.animate(frames, { duration: ms, delay, fill: "both", easing: "linear" });
  }
  el.appendChild(pen);
  setTimeout(() => pen.remove(), delay + ms);
}
