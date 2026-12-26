// The name of a library or series with each letter running through covers, like the reels of a slot
// machine, before it stops on the one it's cut from. Drawn on a canvas over the name, whose letters
// take over at the end.

import { motionMs } from "./look.svelte";

type Crop = { x: number; y: number; w: number; h: number; fit: string };
type Letter = { ch: string; x: number; base: number; crop: Crop };
/** `line` is the ink line round each letter (0: none is drawn). */
type Name = { letters: Letter[]; w: number; H: number; fs: number; line: number };

const PAD = 14; // room round the name for a letter kicking up
const KICK = 7;
/** The longest the name waits for the covers its letters run through. */
const READY_WAIT = 260;

const load = (url: string) => {
  const img = new Image();
  img.src = url;
  return img.decode().then(() => img, () => null);
};

/** Draws `img` over a letter's crop, filling it as the letter's own picture does. */
function fill(g: CanvasRenderingContext2D, img: HTMLImageElement, c: Crop) {
  const s = Math.max(c.w / img.naturalWidth, c.h / img.naturalHeight);
  const [w, h] = [img.naturalWidth * s, img.naturalHeight * s];
  g.drawImage(img, c.x + (c.w - w) * (c.fit.startsWith("xMax") ? 1 : 0.5), c.y + (c.h - h) / 2, w, h);
}

/** Runs the letters. `onstart` gets when each one stops, in ms from then. Returns a way to end it. */
export function flickLetters(
  canvas: HTMLCanvasElement,
  name: Name,
  o: { covers: string[]; own: (string | null)[]; font: string; wait: number; onstart: (lands: number[]) => void; onend: () => void },
): () => void {
  const speed = motionMs(0.68, 1);
  const began = performance.now();
  let frame = 0;
  let over = false;
  const end = () => {
    if (over) return;
    over = true;
    cancelAnimationFrame(frame);
    o.onend();
  };

  const pool: HTMLImageElement[] = [];
  const own: (HTMLImageElement | null)[] = o.own.map(() => null);
  const loads = [
    ...o.covers.map((u) => load(u).then((img) => img && pool.push(img))),
    ...o.own.map((u, i) => u && load(u).then((img) => (own[i] = img))),
  ];
  const late = new Promise((r) => setTimeout(r, READY_WAIT));
  const held = new Promise((r) => setTimeout(r, o.wait));
  Promise.all([Promise.race([Promise.all(loads), late]), held]).then(() => {
    if (over) return;
    const g = canvas.getContext("2d");
    if (!g || pool.length < 3 || performance.now() - began > o.wait + 1500) return end();
    const dpr = Math.min(2, devicePixelRatio || 1);
    const [W, H] = [name.w + PAD * 2, name.H + PAD * 2];
    Object.assign(canvas.style, { left: `${-PAD}px`, top: `${-PAD}px`, width: `${W}px`, height: `${H}px` });
    canvas.width = Math.ceil(W * dpr);
    canvas.height = Math.ceil(H * dpr);
    const ink = getComputedStyle(canvas).getPropertyValue("--ink").trim() || "#0d0c0b";

    // One letter at a time is cut out on its own, so covers never spill onto the next.
    const cut = document.createElement("canvas");
    const c = cut.getContext("2d")!;
    cut.width = canvas.width;
    cut.height = canvas.height;

    const runs = name.letters.map((_, i) => ({ covers: 8 + 2 * Math.min(i, 12), ms: (750 + 130 * Math.min(i, 9)) * speed, skip: (i * 5) % pool.length }));
    o.onstart(runs.map((r) => r.ms));
    let start = 0;
    const draw = (now: number) => {
      if (over) return;
      start ||= now;
      const t = now - start;
      g.setTransform(1, 0, 0, 1, 0, 0);
      g.clearRect(0, 0, canvas.width, canvas.height);
      let busy = false;
      name.letters.forEach((l, i) => {
        const run = runs[i];
        const p = Math.min(1, t / run.ms);
        const at = (1 - (1 - p) ** 2.2) * run.covers;
        const k = Math.min(run.covers - 1, Math.floor(at));
        const wipe = p === 1 ? 1 : at - k;
        const pick = (n: number) => (n >= run.covers - 1 ? own[i] : null) ?? pool[(run.skip + n) % pool.length];
        const kick = Math.min(1, Math.max(0, (t - run.ms) / (220 * speed)));
        if (kick < 1) busy = true;
        c.setTransform(dpr, 0, 0, dpr, PAD * dpr, PAD * dpr);
        c.font = o.font;
        const w = c.measureText(l.ch).width;
        // Only its own strip of the canvas is cleared, drawn and copied.
        c.clearRect(l.x - 8, -PAD, w + 16, H);
        c.globalCompositeOperation = "source-over";
        c.fillStyle = "#000";
        c.fillText(l.ch, l.x, l.base);
        c.globalCompositeOperation = "source-atop";
        if (wipe < 1) fill(c, pick(k > 0 ? k - 1 : run.covers + 3), l.crop);
        c.save();
        c.beginPath();
        c.rect(l.x, -PAD, w * wipe + (wipe === 1 ? 4 : 0), H);
        c.clip();
        fill(c, pick(k), l.crop);
        c.restore();
        c.globalCompositeOperation = "source-over";
        if (name.line) {
          c.strokeStyle = ink;
          c.lineWidth = name.line;
          c.lineJoin = "round";
          c.strokeText(l.ch, l.x, l.base);
        }
        const [sx, sw] = [Math.max(0, Math.floor((l.x - 4 + PAD) * dpr)), Math.ceil((w + 8) * dpr)];
        g.drawImage(cut, sx, 0, sw, cut.height, sx, name.line ? -Math.sin(Math.PI * kick) * KICK * dpr : 0, sw, cut.height);
      });
      if (busy) frame = requestAnimationFrame(draw);
      else end();
    };
    frame = requestAnimationFrame(draw);
  });
  return end;
}
