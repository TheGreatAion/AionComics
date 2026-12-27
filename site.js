// The camera over one comic page. Every stop is a rectangle on the page (its pixels are 1920 x 2821).
const $ = (s) => document.querySelector(s);
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
const trip = $("#trip"), stage = $("#stage"), world = $("#world"), page = $("#page"), shade = $("#shade"), tier = $("#tier"), hud = $("#hud"), color = $("#scene .color"), bar = $("#bar"), found = document.querySelectorAll("#found i");
const replay = $("#replay");
const WHOLE = { x: 0, y: 0, w: 1920, h: 2821 };
// The night scene lies over the page's big panel, with more sky painted above it.
const SCENE = { x: 47, y: 380, w: 1808, h: 1250 };
// GuidedView and the editor use the same six boxes, in reading order.
const PANELS = Array.from(found, ({ style }) => ({
  x: parseFloat(style.left) * WHOLE.w / 100, y: parseFloat(style.top) * WHOLE.h / 100,
  w: parseFloat(style.width) * WHOLE.w / 100, h: parseFloat(style.height) * WHOLE.h / 100,
}));
const editor = PANELS.length + 2, R = editor + 1, H = R + 1;
const stepPanel = $("#step-panel");
const SHOT = { w: 1400, h: 900, page: { x: 393.73, y: 0, w: 612.55, h: 900 }, cover: { x: 1034.89, y: 197.41, w: 219.63, h: 322.58 } };
const k = WHOLE.w / SHOT.page.w, WIN = { x: -SHOT.page.x * k, y: -SHOT.page.y * k, w: SHOT.w * k, h: SHOT.h * k };
for (const i of [$("#shotR"), $("#shotL")]) Object.assign(i.style, { left: WIN.x + "px", top: WIN.y + "px", width: WIN.w + "px", height: WIN.h + "px" });
const COVER = { s: SHOT.cover.w / SHOT.page.w, x: WIN.x + SHOT.cover.x * k, y: WIN.y + SHOT.cover.y * k };

// AIONCOMICS the way the app sets a library's name (LetterHeadline.svelte): every letter cut out of
// a cover, an ink line round it, and a second print in paper white slightly off register.
const NS = "http://www.w3.org/2000/svg", pen = document.createElement("canvas").getContext("2d");
const el = (tag, set, text) => { const e = document.createElementNS(NS, tag); for (const k in set) e.setAttribute(k, set[k]); if (text) e.textContent = text; return e; };
function setName(host, width, rows, tallest) {
  const wideAt = (t) => pen.measureText(t).width;
  pen.font = '100px "Bebas Neue"';
  const lead = 0.09, cap = 0.7, widest = Math.max(...rows.map(wideAt)) / 100;
  const fs = Math.min(width / widest, tallest / (rows.length * cap + (rows.length - 1) * lead));
  pen.font = `${fs}px "Bebas Neue"`;
  const w = widest * fs, line = cap * fs, off = fs * .014, h = rows.length * line + (rows.length - 1) * lead * fs;
  const svg = el("svg", { width: w, height: h + off, "aria-hidden": true }), defs = svg.appendChild(el("defs", {}));
  const back = svg.appendChild(el("g", {})), front = svg.appendChild(el("g", {}));
  let k = 0;
  rows.forEach((row, r) => {
    const top = r * (line + lead * fs), indent = (w - wideAt(row)) / 2;
    [...row].forEach((ch, i) => {
      const x = indent + wideAt(row.slice(0, i)), cw = wideAt(row.slice(0, i + 1)) - x + indent, at = { x, y: top + line, "font-size": fs }, id = `${host.id}-${k}`;
      back.append(el("text", { ...at, class: "print", x: x + off, y: top + line + fs * .0125 }, ch));
      defs.appendChild(el("clipPath", { id })).append(el("text", at, ch));
      front.append(el("text", { ...at, class: "under" }, ch),
        // A close piece from below the cover's own title, so the letters don't argue with it.
        el("image", { href: `img/l${k}.webp`, x: x + (cw - line * 0.92) / 2, y: top - line * 0.36, width: line * 0.92, height: line * 1.39, preserveAspectRatio: "xMidYMid slice", "clip-path": `url(#${id})` }),
        el("text", { ...at, class: "line", "stroke-width": Math.max(2, fs * .006) }, ch));
      k++;
    });
  });
  host.replaceChildren(svg);
  host.dataset.size = fs;
  return { w, h, off };
}
// The second print slips out from behind the letters, one after another.
function slip(host, dx, dy) {
  if (still) return;
  dx ??= +host.dataset.size * .014;
  dy ??= +host.dataset.size * .0125;
  const letters = host.querySelectorAll(".print");
  const step = Math.min(28, 320 / letters.length);
  letters.forEach((e, i) => e.animate([
    { transform: `translate(${-dx}px,${-dy}px)` }, { transform: `translate(${dx * 1.3}px,${dy * 1.3}px)`, offset: 0.55 }, { transform: "none" },
  ], { duration: 360, delay: 230 + i * step, easing: "cubic-bezier(.2,.7,0,1)", fill: "backwards" }));
}

let vw, vh, wide, stops;
const fit = (r, bw, bh, ax, ay) => { const s = Math.min((vw * bw) / r.w, (vh * bh) / r.h); return { s, cx: r.x + r.w / 2, cy: r.y + r.h / 2, ax: vw * ax, ay: vh * ay }; };
function measure() {
  vw = stage.clientWidth; vh = stage.clientHeight; wide = vw > 860;
  // Opening: the panel in its frame, under the menu and over the line of text; on a phone, the
  // front of the car and her. The frame is laid out in window pixels and scaled to sit on the page.
  const pad = parseFloat(getComputedStyle(bar).paddingLeft), top = wide ? 76 : 62, fw = vw - 2 * pad, fh = vh - bar.offsetHeight - top;
  const s = fw / (wide ? SCENE.w : 1000), r = { w: fw / s, h: fh / s };
  r.x = SCENE.x + SCENE.w - r.w; r.y = SCENE.y + SCENE.h - r.h;
  const hero = { s, cx: r.x + r.w / 2, cy: r.y + r.h / 2, ax: vw / 2, ay: top + fh / 2 };
  stage.style.setProperty("--replay-bottom", bar.offsetHeight + 8 + "px");
  Object.assign(tier.style, { left: r.x + "px", top: r.y + "px", width: r.w + "px", height: r.h + "px" });
  Object.assign(hud.style, { width: fw + "px", height: fh + "px", transform: `scale(${1 / s})` });
  layName(pad, top, fw, fh);
  setName($("#name2"), $("#name2").clientWidth, ["AIONCOMICS"], 200);
  const a = wide ? [0.56, 0.84, 0.67, 0.53] : [0.88, 0.56, 0.5, 0.36];
  const g = wide ? [0.56, 0.82, 0.67, 0.535] : [0.9, 0.6, 0.5, 0.38];
  const w = wide ? [0.62, 0.84, 0.655, 0.52] : [0.94, 0.6, 0.5, 0.36];
  const overview = fit(WHOLE, ...a);
  const panelStops = PANELS.map(p => {
    const pad = WHOLE.h * .008;
    const x = Math.max(0, p.x - pad), y = Math.max(0, p.y - pad);
    const box = { x, y, w: Math.min(WHOLE.w, p.x + p.w + pad) - x, h: Math.min(WHOLE.h, p.y + p.h + pad) - y };
    const stop = fit(box, ...g);
    stop.s = Math.min(stop.s, 3.2 * overview.s);
    return stop;
  });
  stops = [hero, overview, ...panelStops, overview, fit(WIN, ...w), fit(WIN, ...w)];
  $("#found").style.setProperty("--inverse", 1 / overview.s);
  $("#found").style.setProperty("--pixel", 1 / overview.s + "px");
  // On a phone the whole window would be tiny: come closer, on the page and then on the book in progress.
  if (!wide) for (const [i, x] of [[R, 700], [H, 850]]) stops[i] = { s: (vh * 0.5) / WIN.h, cx: WIN.x + x * k, cy: WIN.y + WIN.h / 2, ax: vw / 2, ay: vh * 0.37 };
}
const ease = (t) => (t < 0 ? 0 : t > 1 ? 1 : t * t * t * (t * (6 * t - 15) + 10));
const mix = (a, b, t) => a + (b - a) * t;
const fade = (el, v) => { el.style.opacity = v; el.style.visibility = v < 0.01 ? "hidden" : "visible"; };
// A CSS cubic-bezier. Guided View moves on (.65,0,.35,1), scrubbed here on scroll.
function curve(x1, y1, x2, y2, x) {
  if (x <= 0 || x >= 1) return x <= 0 ? 0 : 1;
  let lo = 0, hi = 1;
  for (let i = 0; i < 16; i++) {
    const t = (lo + hi) / 2;
    if (3 * t * (1 - t) ** 2 * x1 + 3 * t * t * (1 - t) * x2 + t ** 3 < x) lo = t;
    else hi = t;
  }
  return 3 * hi * (1 - hi) ** 2 * y1 + 3 * hi * hi * (1 - hi) * y2 + hi ** 3;
}
const glide = (x) => curve(.65, 0, .35, 1, x);
// How far the page scrolls while the name draws up, before the camera moves.
const lead = () => vh * 1.1;
function draw() {
  const len = trip.offsetHeight - vh - lead(), raw = Math.min(1, Math.max(0, (scrollY - lead()) / len)) * (stops.length - 1);
  let i = Math.min(stops.length - 2, Math.floor(raw)), t = ease((raw - i - 0.12) / 0.7);
  const guided = i >= 1 && i < editor;
  if (guided) t = glide(raw - i);
  if (still) t = t < 0.5 ? 0 : 1;
  replay.hidden = still || !wide || scrollY > 4 || introAt !== null;
  const at = i + t, A = stops[i], B = stops[i + 1];
  const s = guided ? mix(A.s, B.s, t) : Math.exp(mix(Math.log(A.s), Math.log(B.s), t));
  // Going from one zoom to another, the center follows the zoom, so the move stays smooth at both ends.
  const q = guided ? t * B.s / s : Math.abs(A.s - B.s) < 1e-4 ? t : (1 / A.s - 1 / s) / (1 / A.s - 1 / B.s);
  const cx = mix(A.cx, B.cx, q), cy = mix(A.cy, B.cy, q);
  world.style.transform = `translate(${mix(A.ax, B.ax, t) - cx * s}px,${mix(A.ay, B.ay, t) - cy * s}px) scale(${s})`;
  // The panel brightens to the page's own colors, then gives way to the page it is on.
  color.style.opacity = mix(0.68, 1, ease((at - 0.02) / 0.35));
  fade(hud, 1 - ease((at - 0.35) / 0.5));
  tier.style.opacity = 1 - ease((at - 0.5) / 0.4);
  bar.style.transform = `translateY(${ease(at / 0.45) * 101}%)`; bar.inert = at > 0.4;
  fade($("#found"), ease((at - editor + .3) / .3) * (1 - ease((at - editor) / .35)));
  stepPanel.hidden = at < .9 || at > editor - .1;
  if (!stepPanel.hidden) {
    const target = at < 1.5 ? WHOLE : PANELS[Math.min(PANELS.length - 1, Math.round(at) - 2)];
    Object.assign(stepPanel.style, {
      left: mix(A.ax, B.ax, t) + (target.x - cx) * s + "px",
      top: mix(A.ay, B.ay, t) + (target.y - cy) * s + "px",
      width: target.w * s + "px", height: target.h * s + "px",
    });
  }
  stepPanel.setAttribute("aria-label", at >= editor - 1.5 ? "Show panel order" : "Next panel");
  // Everything but the panel being read goes dark.
  const on = Math.min(ease((at - 1.1) / 0.8), 1 - ease((at - editor + 0.95) / 0.6));
  fade(shade, on);
  const pi = Math.min(PANELS.length - 1, Math.max(0, at - 2)), p = PANELS[Math.floor(pi)], n = PANELS[Math.min(PANELS.length - 1, Math.floor(pi) + 1)], f = pi % 1;
  for (const [c, m] of [["left", "x"], ["top", "y"], ["width", "w"], ["height", "h"]]) shade.style[c] = mix(p[m], n[m], f) + (m === "x" || m === "y" ? -1 : 2) * WHOLE.h * .0025 + "px";
  fade($("#shotR"), Math.min(ease((at - R + 0.7) / 0.5), 1 - ease((at - R - 0.08) / 0.3)));
  fade($("#shotL"), at > R + 0.05 ? 1 : 0); // already there, under the reader, before that fades
  const b = ease((at - R - 0.3) / 0.7);
  page.style.transform = `translate(${COVER.x * b}px,${COVER.y * b}px) scale(${mix(1, COVER.s, b)})`;
  page.style.boxShadow = at > 0.6 && at < R - 0.4 ? "0 0 0 1px #000" : "none";
  for (const e of document.querySelectorAll(".say")) { const a = +e.dataset.from, z = +e.dataset.to; fade(e, Math.min(ease((at - a + 0.35) / 0.3), a === H ? 1 : 1 - ease((at - z - 0.12) / 0.25))); }
  document.body.classList.toggle("away", at > 0.3);
  const up = Math.min(1, Math.max(0, scrollY / lead()));
  opening(still ? Math.round(up) : up);
}
// A click or Space advances one panel at the reader's normal speed.
let flight = 0;
function stopGlide() { cancelAnimationFrame(flight); flight = 0; }
function stepReader(direction) {
  const unit = (trip.offsetHeight - vh - lead()) / H, start = scrollY - lead();
  const target = Math.round(start / unit) + direction;
  if (target < 1 || target > editor || stepPanel.hidden) return false;
  stopGlide();
  const time = performance.now();
  const tick = now => {
    const progress = still ? 1 : Math.min(1, Math.max(0, (now - time) / 650));
    scrollTo(0, lead() + mix(start, target * unit, progress));
    flight = progress < 1 ? requestAnimationFrame(tick) : 0;
  };
  tick(time);
  return true;
}
stepPanel.onclick = () => stepReader(1);
for (const event of ["wheel", "touchstart", "resize"]) addEventListener(event, stopGlide, { passive: true });
addEventListener("keydown", e => {
  if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || stepPanel.hidden) return;
  if (e.target !== document.body && e.target !== stepPanel) return;
  const direction = { " ": e.shiftKey ? -1 : 1, ArrowRight: 1, ArrowLeft: -1 }[e.key];
  if (direction && stepReader(direction)) e.preventDefault();
});
let due = false;
const ask = () => { if (!due) { due = true; requestAnimationFrame(() => { due = false; draw(); }); } };
addEventListener("scroll", ask, { passive: true });
addEventListener("resize", () => { finishIntro(); measure(); ask(); });
// The opening. The page is drawn the way Home is when the app starts: the frame in two pen strokes,
// then the picture and the name inked from the corner, each letter running through covers before it
// stops. The name fills the panel; scrolling draws it up to the top and brings in the color.
// Letter shapes from Bebas Neue, 700 units tall, so they can grow without their strokes getting thicker.
const LETTERS = {
  A: { w: 401, l: 12, r: 12, d: "M126 700L275 700L389 0L279 0L259 139L259 137L134 137L114 0L12 0ZM246 232L197 578L195 578L147 232Z" },
  I: { w: 192, l: 41, r: 41, d: "M41 700L151 700L151 0L41 0Z" },
  O: { w: 400, l: 33, r: 33, d: "M33 166L33 534Q33 618 76 664Q119 710 200 710Q281 710 324 664Q367 618 367 534L367 166Q367 82 324 36Q281 -10 200 -10Q119 -10 76 36Q33 82 33 166ZM257 159L257 541Q257 610 200 610Q143 610 143 541L143 159Q143 90 200 90Q257 90 257 159Z" },
  N: { w: 427, l: 41, r: 41, d: "M41 700L179 700L286 281L288 281L288 700L386 700L386 0L273 0L141 511L139 511L139 0L41 0Z" },
  C: { w: 383, l: 34, r: 25, d: "M34 162L34 538Q34 620 75.5 665Q117 710 196 710Q275 710 316.5 665Q358 620 358 538L358 464L254 464L254 545Q254 610 199 610Q144 610 144 545L144 154Q144 90 199 90Q254 90 254 154L254 261L358 261L358 162Q358 80 316.5 35Q275 -10 196 -10Q117 -10 75.5 35Q34 80 34 162Z" },
  M: { w: 538, l: 41, r: 41, d: "M41 700L198 700L268 199L270 199L340 700L497 700L497 0L393 0L393 530L391 530L311 0L219 0L139 530L137 530L137 0L41 0Z" },
  S: { w: 372, l: 22, r: 22, d: "M22 166L22 206L126 206L126 158Q126 90 183 90Q211 90 225.5 106.5Q240 123 240 160Q240 204 220 237.5Q200 271 146 318Q78 378 51 426.5Q24 475 24 536Q24 619 66 664.5Q108 710 188 710Q267 710 307.5 664.5Q348 619 348 534L348 505L244 505L244 541Q244 577 230 593.5Q216 610 189 610Q134 610 134 543Q134 505 154.5 472Q175 439 229 392Q298 332 324 283Q350 234 350 168Q350 82 307.5 36Q265 -10 184 -10Q104 -10 63 35.5Q22 81 22 166Z" },
};
for (const l of Object.values(LETTERS)) l.path = l.d.match(/[MLQZ][^MLQZ]*/g).map(c => [c[0], ...(c.slice(1).match(/-?[\d.]+/g) || []).map(Number)]);
// Where a letter may grow: [height in the letter, share of the extra height below it].
const GROW = { S: [[160, 0], [206, .5], [505, .5], [540, 1]], C: [[162, 0], [261, .32], [464, .68], [538, 1]] }, STEMS = [[282, 0], [510, 1]];
function lift(ch, y, extra) {
  const g = GROW[ch] || STEMS;
  if (y <= g[0][0]) return y;
  for (let i = 1; i < g.length; i++) if (y <= g[i][0]) return y + extra * mix(g[i - 1][1], g[i][1], (y - g[i - 1][0]) / (g[i][0] - g[i - 1][0]));
  return y + extra;
}
// A letter in place: {ch, x, base (its feet), s (pixels per unit), cap (its height)}.
function shape(b) {
  const extra = b.cap / b.s - 700;
  return new Path2D(LETTERS[b.ch].path.map(([op, ...v]) => op + v.map((n, i) => i % 2 ? b.base - lift(b.ch, n, extra) * b.s : b.x + n * b.s).join(" ")).join(""));
}
const unitsOf = (text) => [...text].reduce((n, ch) => n + LETTERS[ch].w, 0) - LETTERS[text[0]].l - LETTERS[text.at(-1)].r;
function setRow(text, x, width, top, cap) {
  const s = width / unitsOf(text), h = cap ?? 700 * s;
  let at = x - LETTERS[text[0]].l * s;
  return [...text].map(ch => { const b = { ch, x: at, base: top + h, s, cap: h }; at += LETTERS[ch].w * s; return b; });
}
const PAPER = "#e6dfd1", INK = "#0d0c0b";
const strokes = $("#strokes path"), reels = $("#reels"), scene = $("#scene"), ink = $("#scene .ink"), lamps = $("#scene .lamps"), title = $("#name"), claim = $("#bar h1"), actions = $("#bar .actions");
const covers = Array.from({ length: 10 }, (_, i) => Object.assign(new Image(), { src: `img/l${i}.webp` }));
let frame, tall, small, wiped = false; // the panel in the window, and the name in it at both sizes
function layName(x, y, w, h) {
  frame = { x, y, w, h };
  const rows = w > h * 1.5 ? ["AIONCOMICS"] : ["AION", "COMICS"], gap = rows.length > 1 ? Math.max(14, h * .035) : 0;
  const side = wide ? 48 : 22, top = wide ? 36 : 22, room = h - 2 * top;
  const natural = rows.reduce((n, r) => n + 700 * (w - 2 * side) / unitsOf(r), gap), k = Math.min(1, h * .6 / natural);
  const width = (w - 2 * side) * k, left = x + (w - width) / 2;
  small = []; tall = [];
  let at = y + top;
  rows.forEach((row, i) => {
    const cap = (room - gap) / rows.length;
    small.push(...setRow(row, left, width, at));
    tall.push(...setRow(row, left, width, y + top + i * (cap + gap), cap));
    at += small.at(-1).cap + gap;
  });
  setTitle();
}
// The covers are cut the way a series' name is in the app: ink round a second print, a paper edge, an ink line.
const landed = (i) => ({ now: covers[i], wipe: 1, up: 0, slip: 1.3 });
function drawName(canvas, w, h, letters, state) {
  const dpr = Math.min(2, devicePixelRatio || 1), W = Math.round(w * dpr), H = Math.round(h * dpr), g = canvas.getContext("2d");
  if (canvas.width !== W || canvas.height !== H) Object.assign(canvas, { width: W, height: H });
  g.setTransform(1, 0, 0, 1, 0, 0);
  g.clearRect(0, 0, W, H);
  g.lineJoin = "round";
  const all = letters.map((b, i) => ({ b, i, d: shape(b), line: Math.max(1.4, b.s * 12), ...state(i) }));
  const at = (l, off = 0) => g.setTransform(dpr, 0, 0, dpr, off * dpr, (off - l.up) * dpr);
  const stroke = (l, color, width) => { g.strokeStyle = color; g.lineWidth = width * l.line; g.stroke(l.d); };
  for (const l of all) { at(l, Math.max(2, l.b.s * 15) * l.slip); stroke(l, INK, 4); g.fillStyle = PAPER; g.fill(l.d); }
  for (const l of all) { at(l); stroke(l, PAPER, 4); }
  for (const l of all) {
    at(l);
    stroke(l, INK, 2);
    g.save();
    g.clip(l.d);
    if (l.wipe < 1) putCover(g, l.was, l.b, l.i);
    g.beginPath();
    g.rect(l.b.x, 0, LETTERS[l.b.ch].w * l.b.s * l.wipe + 2, h);
    g.clip();
    putCover(g, l.now, l.b, l.i);
    g.restore();
  }
}
function putCover(g, img, b, i) {
  const l = LETTERS[b.ch], x = b.x + l.l * b.s, w = (l.w - l.l - l.r) * b.s;
  // A cover that didn't load leaves its letter plain.
  if (!img.naturalWidth) { g.fillStyle = PAPER; g.fillRect(x - 9, b.base - b.cap * 1.1, w + 18, b.cap * 1.2); return; }
  const ratio = img.naturalWidth / img.naturalHeight, h = Math.max(b.cap * 1.18, w * 1.5 / ratio), spot = (i * .382 + .3) % 1;
  g.drawImage(img, x - spot * (h * ratio - w), b.base - b.cap - .45 * (h - b.cap), h * ratio, h);
}
// The name as part of the panel, for the camera to pull away from.
function setTitle() {
  drawName(title, frame.w, frame.h, small.map(b => ({ ...b, x: b.x - frame.x - 4, base: b.base - frame.y - 4 })), landed);
  Object.assign(title.style, { width: frame.w + "px", height: frame.h + "px" });
}
const part = (p, a, b) => ease((p - a) / (b - a));
// p: 0 on the first screen, 1 once the name is up and the camera starts.
function opening(p) {
  if (introAt !== null) return;
  if (p < 1) {
    const t = part(p, .03, .88), tint = part(p, .3, .85);
    drawName(reels, vw, vh, tall.map((b, i) => ({ ...b, base: mix(b.base, small[i].base, t), cap: mix(b.cap, small[i].cap, t) })), landed);
    wiped = false;
    color.style.opacity = .68 * part(p, .25, .9);
    lamps.style.opacity = .9 * part(p, .2, .55) - .64 * part(p, .6, 1);
    ink.style.filter = tint < 1 ? `grayscale(${1 - tint}) brightness(${mix(2.5, 1, tint)})` : "";
  } else if (!wiped) {
    reels.getContext("2d").clearRect(0, 0, reels.width, reels.height);
    wiped = true;
    lamps.style.opacity = ink.style.filter = "";
  }
  title.style.visibility = p < 1 ? "hidden" : "";
}

// The timings are the app's (ink.ts, flick.ts, Home.svelte), in ms.
const WAIT = 150, SPIN = WAIT + 420, STOPPED = SPIN + 1920 + 560;
const runs = covers.map((_, i) => ({ covers: 8 + 2 * i, ms: 750 + 130 * i, skip: i * 5 % 10 }));
const span = (t, from, ms) => Math.min(1, Math.max(0, (t - from) / ms));
const pace = (x) => x < .5 ? 2 * x * x : 1 - (-2 * x + 2) ** 2 / 2;
let introAt = null, introFrame = 0; // ms into the opening; null when it isn't playing
function drawIntro(T) {
  introAt = T;
  const t = T - WAIT, { x, y, w, h } = frame, stroke = pace(span(t, 0, 600)), turn = w / (w + h);
  const side = (from, to) => Math.min(1, Math.max(0, (stroke - from) / (to - from)));
  hud.style.borderColor = "transparent";
  title.style.visibility = "hidden";
  color.style.opacity = lamps.style.opacity = 0;
  ink.style.filter = "grayscale(1) brightness(2.5)";
  // Along the top and down, and down and along the foot.
  strokes.setAttribute("d", `M${x} ${y}h${side(0, turn) * w}v4h${-side(0, turn) * w}ZM${x + w - 4} ${y}h4v${side(turn, 1) * h}h-4ZM${x} ${y}h4v${side(0, 1 - turn) * h}h-4ZM${x} ${y + h - 4}h${side(1 - turn, 1) * w}v4h${-side(1 - turn, 1) * w}Z`);
  const wash = 2.4 * curve(.5, 0, .4, 1, span(t, 420, 550)), letters = 2.4 * curve(.5, 0, .4, 1, span(t, 500, 620));
  scene.style.clipPath = wash < 2.4 ? `polygon(0 0,${wash * 100}% 0,0 ${wash * 100}%)` : "";
  reels.style.clipPath = letters < 2.4 ? `polygon(${x}px ${y}px,${x + w * letters}px ${y}px,${x}px ${y + h * letters}px)` : "";
  const words = curve(.2, .7, 0, 1, span(t, 700, 450));
  Object.assign(claim.style, { opacity: words, transform: `translateX(${-26 * (1 - words)}px)` });
  actions.style.opacity = curve(.2, .7, 0, 1, span(t, 850, 450));
  if (letters <= 0) return;
  drawName(reels, vw, vh, tall, (i) => {
    const run = runs[i], since = T - SPIN, p = span(since, 0, run.ms), at = (1 - (1 - p) ** 2.2) * run.covers, n = Math.min(run.covers - 1, Math.floor(at));
    const pick = (n) => n >= run.covers - 1 ? covers[i] : covers[(run.skip + n) % 10], out = span(since, run.ms, 520);
    return {
      now: pick(n), was: n ? pick(n - 1) : covers[(run.skip + 3) % 10], wipe: p < 1 ? at - n : 1,
      up: 7 * Math.sin(Math.PI * span(since, run.ms, 220)),
      // The second print slips out from behind the letter as it stops.
      slip: 1.3 * (out < .55 ? 1.3 * ease(out / .55) : mix(1.3, 1, ease((out - .55) / .45))),
    };
  });
}
function finishIntro() {
  if (introAt === null) return;
  introAt = null;
  cancelAnimationFrame(introFrame);
  strokes.setAttribute("d", "");
  hud.style.borderColor = scene.style.clipPath = reels.style.clipPath = claim.style.opacity = claim.style.transform = actions.style.opacity = "";
  draw();
}
function playIntro() {
  cancelAnimationFrame(introFrame);
  replay.hidden = true;
  let began;
  drawIntro(0);
  introFrame = requestAnimationFrame(function tick(now) {
    began ??= now;
    if (scrollY > 4 || now - began >= STOPPED) return finishIntro();
    drawIntro(now - began);
    introFrame = requestAnimationFrame(tick);
  });
}
replay.onclick = playIntro;
measure();
const artReady = Promise.allSettled([...["img/scene-ink.webp", "img/scene.webp"].map(src => Object.assign(new Image(), { src })), ...covers].map(img => img.decode()));
if (still || scrollY > 4) {
  wiped = true;
  draw();
} else {
  // An empty page until the art is in, or for 1.8 seconds at most.
  drawIntro(0);
  draw();
  Promise.race([artReady, new Promise(done => setTimeout(done, 1800))]).then(() => { if (introAt === 0) playIntro(); });
}
artReady.then(() => { setTitle(); draw(); });
document.fonts.load('100px "Bebas Neue"').then(() => { measure(); draw(); });
new IntersectionObserver((e, o) => { if (e[0].isIntersecting) { slip($("#name2")); o.disconnect(); } }).observe($("#name2"));

// The three singles in this sample volume share its reading progress.
const singles = [...document.querySelectorAll("#editions .issues button")];
const segments = document.querySelectorAll("#editions .segments i");
const finishVolume = $("#finish-volume"), resetVolume = $("#reset-volume");
function updateVolume() {
  let count = 0;
  singles.forEach((button, i) => {
    const read = button.getAttribute("aria-pressed") === "true";
    segments[i].classList.toggle("read", read);
    if (read) count++;
  });
  const complete = count === singles.length;
  $("#editions").classList.toggle("complete", complete);
  $("#volume-status").textContent = complete ? "Volume 1 complete · Issue #4 is next" : `Volume 1 · ${count} of ${singles.length} issues read`;
  finishVolume.querySelector("span").textContent = complete ? "Volume 1 read" : "Finish Volume 1";
  finishVolume.disabled = complete;
  singles.forEach(button => { button.disabled = complete; });
  resetVolume.disabled = count === 0;
  $("#issue-hint").textContent = complete ? "The volume and all three issues are marked as read." : "Select a cover to mark that issue as read.";
}
singles.forEach(button => {
  button.onclick = () => {
    button.setAttribute("aria-pressed", String(button.getAttribute("aria-pressed") !== "true"));
    updateVolume();
  };
});
function setVolume(read) {
  let delay = 0;
  singles.forEach(button => {
    if (button.getAttribute("aria-pressed") === String(read)) return;
    button.style.setProperty("--stamp-delay", read ? delay + "ms" : "0ms");
    button.setAttribute("aria-pressed", String(read));
    delay += 90;
  });
  updateVolume();
}
finishVolume.onclick = () => setVolume(true);
resetVolume.onclick = () => setVolume(false);

const showMissing = $("#show-missing");
showMissing.onclick = () => {
  const show = showMissing.getAttribute("aria-checked") !== "true";
  showMissing.setAttribute("aria-checked", String(show));
  document.querySelectorAll("#issue-run .ghost").forEach(issue => issue.hidden = !show);
};

// The hitch-hiker in the eye watches the pointer.
const eye = $("#eye"), her = $("#her");
if (!still) addEventListener("pointermove", (e) => {
  if (e.pointerType !== "mouse") return;
  const r = eye.getBoundingClientRect();
  if (r.top > innerHeight || r.bottom < 0) return;
  const x = (e.clientX - (r.left + r.width * 0.525)) / r.width, y = (e.clientY - (r.top + r.height * 0.5)) / r.height;
  const far = Math.max(1, Math.hypot(x, y) * 2);
  her.style.transform = `translate(${(x * 2 / far) * 4.2}%,${(y * 2 / far) * 3.4}%)`;
}, { passive: true });

// Run once, when most of something first comes into view.
const once = (el, fn, part = 0.45) => new IntersectionObserver((e, o) => { if (e.some((x) => x.intersectionRatio >= part)) { o.disconnect(); fn(); } }, { threshold: part }).observe(el);

// The end card's stars, in the app's own words; each rating stamps the card again.
const WORDS = ["Not for me", "It was okay", "Good", "Really good", "Loved it"];
const stamp = $(".stamp"), stars = [...stamp.querySelectorAll("button")], word = stamp.querySelector("span"), pick = $("#pick"), why = $("#why");
let rated = 0;
const show = (n) => { stars.forEach((s, i) => s.classList.toggle("on", i < n)); word.textContent = n ? WORDS[n - 1] : "Rate it"; };
const thump = [
  { transform: "scale(1.16) rotate(-2deg)" },
  { transform: "scale(.97) rotate(.4deg)", offset: .55 },
  { transform: "none" },
];
if (!still) once(stamp, () => stamp.animate(thump, { duration: 450, easing: "cubic-bezier(.2,.7,0,1)" }));
function rate(n) {
  const playRating = rated !== n;
  rated = n;
  show(n);
  stars.forEach((s, i) => { s.setAttribute("aria-checked", i + 1 === n); s.tabIndex = i === Math.max(0, n - 1) ? 0 : -1; });
  stars.forEach((s, i) => { s.title = i + 1 === n ? "Take the rating away" : ""; });
  pick.classList.toggle("off", n < 4);
  why.textContent = n > 3 ? "Alvin Hollingsworth · you loved Eerie" : n ? "This rating won’t affect your recommendations. Try four or five stars." : "Choose a star rating to try the demo.";
  if (!still && playRating) {
    const timing = { duration: 260, easing: "cubic-bezier(.2,.7,0,1)" };
    stamp.animate(thump, timing);
    stamp.querySelectorAll(".on svg").forEach(svg =>
      svg.animate([{ transform: "scale(1.35)" }, { transform: "none" }], timing));
  }
}
stars.forEach((s, i) => {
  s.onpointerenter = (e) => e.pointerType === "mouse" && show(i + 1);
  s.onfocus = () => show(i + 1);
  s.onblur = () => show(rated);
  s.onclick = () => rate(rated === i + 1 ? 0 : i + 1);
  s.onkeydown = (e) => { const d = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 }[e.key]; if (d) { e.preventDefault(); const t = Math.min(4, Math.max(0, i + d)); rate(t + 1); stars[t].focus(); } };
});
stamp.querySelector('[role="radiogroup"]').onpointerleave = () => show(rated);
document.addEventListener("keydown", e => {
  if (e.defaultPrevented || e.ctrlKey || e.altKey || e.metaKey || e.repeat || !/^[1-5]$/.test(e.key)) return;
  if (document.querySelector("dialog[open]") || e.target.closest("input,textarea,select,[contenteditable]")) return;
  const r = stamp.getBoundingClientRect();
  const center = r.top + r.height / 2;
  if (center < $("header").offsetHeight || center > innerHeight) return;
  const n = Number(e.key);
  rate(rated === n ? 0 : n);
});
rate(0);

// Stats.svelte animates the totals once. The weekly bars show their values immediately.
if (!still) {
  const totals = document.querySelectorAll(".tiles .big");
  totals.forEach(el => el.textContent = "0");
  once($(".tiles"), () => {
    const start = performance.now();
    function tick(t) {
      const k = Math.min(1, Math.max(0, (t - start) / 700));
      for (const el of totals) el.textContent = Math.round(+el.dataset.n * (1 - (1 - k) ** 3)).toLocaleString("en-US");
      if (k < 1) requestAnimationFrame(tick);
    }
    requestAnimationFrame(tick);
  }, .15);
}

// Navigation and gallery
const menu = $("#menu");
function setMenu(expanded) {
  menu.setAttribute("aria-expanded", String(expanded));
}
menu.onclick = () => setMenu(menu.getAttribute("aria-expanded") !== "true");
document.addEventListener("click", e => { if (!menu.contains(e.target)) setMenu(false); });
document.addEventListener("keydown", e => {
  if (e.key === "Escape" && menu.getAttribute("aria-expanded") === "true") {
    setMenu(false);
    menu.focus();
  }
});
$("header").onfocusout = e => { if (!$("header").contains(e.relatedTarget)) setMenu(false); };

const tabs = [...document.querySelectorAll("#tabs button")];
const themes = document.querySelectorAll("[data-theme]");
const zoom = $("#zoom"), actual = $("#actual");
let screenIndex = 0, theme = "dark";
function showScreen(index, focus = false) {
  screenIndex = (index + tabs.length) % tabs.length;
  const tab = tabs[screenIndex];
  tabs.forEach(t => {
    t.id = "tab-" + t.dataset.screen;
    t.setAttribute("aria-controls", "screen");
    t.setAttribute("aria-selected", String(t === tab));
    t.tabIndex = t === tab ? 0 : -1;
  });
  if (focus) tab.focus();
  themes.forEach(t => t.setAttribute("aria-pressed", String(theme === t.dataset.theme)));
  $("#expand").setAttribute("aria-label", "Enlarge " + tab.textContent + " screenshot");
  $("#screen").setAttribute("aria-labelledby", tab.id);
  $("#screen-note").textContent = tab.dataset.caption;
  const label = tab.textContent + " · " + (theme === "dark" ? "Dark" : "Light");
  $("#zoom-title").textContent = label;
  $("#counter").textContent = (screenIndex + 1) + " / " + tabs.length;
  actual.classList.remove("full");
  actual.setAttribute("aria-pressed", "false");
  for (const img of document.querySelectorAll("#expand img, #actual img")) {
    if (img.closest("dialog") && !zoom.open) continue;
    const src = "img/" + tab.dataset.screen + "-" + theme + ".webp";
    if (img.getAttribute("src") !== src) {
      img.src = src;
      if (!still) img.decode().then(() => {
        if (img.getAttribute("src") === src) img.animate([{ opacity: 0 }, { opacity: 1 }],
          { duration: 250, easing: "cubic-bezier(.2,.7,0,1)" });
      }).catch(() => {});
    }
    img.alt = "AionComics " + label + ". " + tab.dataset.caption;
  }
}
tabs.forEach((t, i) => t.onclick = () => showScreen(i));
themes.forEach(t => t.onclick = () => { theme = t.dataset.theme; showScreen(screenIndex); });
function stepScreen(e) {
  const target = { ArrowRight: screenIndex + 1, ArrowLeft: screenIndex - 1, Home: 0, End: tabs.length - 1 }[e.key];
  if (target === undefined) return;
  e.preventDefault();
  showScreen(target, !zoom.open);
}
$("#tabs").onkeydown = zoom.onkeydown = stepScreen;
$("#expand").onclick = () => { zoom.showModal(); showScreen(screenIndex); };
$("#close").onclick = () => zoom.close();
$("#prev").onclick = () => showScreen(screenIndex - 1);
$("#next-screen").onclick = () => showScreen(screenIndex + 1);
actual.onclick = () => actual.setAttribute("aria-pressed", String(actual.classList.toggle("full")));
zoom.onclick = e => { if (e.target === zoom) zoom.close(); };
showScreen(0);

const matchButtons = document.querySelectorAll("[data-match]");
matchButtons.forEach(button => button.onclick = () => {
  const before = button.dataset.match === "before";
  $("#matched").hidden = before;
  $("#filename").hidden = !before;
  matchButtons.forEach(b => b.setAttribute("aria-pressed", String(b === button)));
});

const weeks = document.querySelectorAll(".weeks button");
function selectWeek(button) {
  $("#week-label").textContent = button.getAttribute("aria-label").replace(": ", " · ");
  weeks.forEach(b => b.setAttribute("aria-pressed", String(b === button)));
}
weeks.forEach(b => b.onclick = () => selectWeek(b));
selectWeek(weeks[weeks.length - 1]);

// Keep the verified links in the HTML if GitHub is unavailable or rate limited.
async function latestRelease() {
  const repo = "TheGreatAion/AionComics";
  const response = await fetch("https://api.github.com/repos/" + repo + "/releases/latest", { credentials: "omit", signal: AbortSignal.timeout(6000) });
  if (!response.ok) return;
  const { tag_name: tag, published_at: date, assets } = await response.json();
  if (!/^v\d+\.\d+\.\d+$/.test(tag) || !Number.isFinite(Date.parse(date))) return;
  const builds = [["installer", "-setup.exe"], ["portable", "_portable.exe"]].map(([id, suffix]) => {
    const name = "AionComics_" + tag.slice(1) + "_x64" + suffix;
    return { id, asset: assets.find(a => a.name === name && a.state === "uploaded" && a.size > 0) };
  });
  if (builds.some(b => !b.asset)) return;
  const releases = "https://github.com/" + repo + "/releases/";
  for (const { id, asset } of builds) {
    $("#" + id).href = releases + "download/" + tag + "/" + asset.name;
    $("#" + id + " span").textContent = (asset.size / 1e6).toFixed(1) + " MB";
  }
  $("#notes").href = releases + "tag/" + tag;
  $("#version").textContent = "Version " + tag.slice(1);
  $("#download time").dateTime = date;
  $("#download time").textContent = new Date(date).toLocaleDateString("en-US", { dateStyle: "long" });
}
latestRelease().catch(() => {});

// Series ID, title, ink hue, issue count and focal point on the scan.
// The letters, tinted backdrop and cover all share the same image.
function libraryArtwork() {
  const libraries = {
    Horror: [
      [4, "Adventures into Darkness", 38, 1, 0.29, 0.3],
      [5, "Adventures into the Unknown", 350, 1, 0.57, 0.59],
      [6, "Eerie", 57, 1, 0.25, 0.37],
      [7, "Startling Terror Tales", 38, 1, 0.51, 0.41],
      [8, "Weird Tales", 52, 10, 0.6, 0.34],
    ],
    "Science Fiction": [
      [10, "Fantastic", 249, 1, 0.52, 0.57],
      [12, "Planet Comics", 352, 3, 0.5, 0.55],
      [11, "Planet Stories", 28, 1, 0.35, 0.43],
    ],
    Adventure: [
      [1, "Blue Bolt", 51, 1, 0.6, 0.36],
      [2, "Captain Flight Comics", 26, 1, 0.48, 0.42],
      [3, "Contact Comics", 4, 1, 0.73, 0.62],
    ],
  };
  const sample = $("#sample-library"), host = $("#library-name"), grid = $(".library-covers");
  const buttons = [...document.querySelectorAll("#artwork button")];
  const font = '"Bebas Neue", "Geist", system-ui, sans-serif';
  const fontReady = document.fonts.load("100px " + font);
  const ease = "cubic-bezier(.2,.7,0,1)";
  const url = series => "img/library/" + series[1].toLowerCase().replaceAll(" ", "-") + ".webp";

  // preload.ts shuffles the series once per visit. All three samples have
  // fewer covers than letters, and all their hues qualify for the backdrop.
  function pick(name) {
    const seed = Math.floor(Math.random() * 2 ** 32);
    const rank = ([id]) => Math.imul(id ^ seed, 2654435761) >>> 0;
    const covers = [...libraries[name]].sort((a, b) => rank(a) - rank(b));
    return { name, covers, at: 20 + rank(covers[0]) % 61 };
  }

  // InkPrint.svelte maps grayscale from near-black to the cover's hue.
  function inkPrint({ covers: [cover], at }) {
    const hue = cover[2];
    const channels = [0, 8, 4].map(n => {
      const k = (n + hue / 30) % 12;
      return .33 - .46 * .33 * Math.max(-1, Math.min(k - 3, 9 - k, 1));
    });
    const transfer = $("#library-ink feComponentTransfer");
    [18, 16, 14].forEach((from, i) => {
      transfer.children[i].setAttribute("tableValues", (from / 255).toFixed(3) + " " + channels[i].toFixed(3));
    });
    const image = $(".library-print img");
    image.style.objectPosition = "50% " + at + "%";
    image.src = url(cover);
  }

  // LetterHeadline.svelte, single-line library layout with repeated covers.
  // Measure each prefix to retain kerning. Spaces don't consume a cover.
  function headline({ name, covers }, animate) {
    const word = name.toUpperCase();
    const width = text => pen.measureText(text).width;
    pen.font = "100px " + font;
    const m = pen.measureText(word);
    const cap = m.actualBoundingBoxAscent + Math.max(0, m.actualBoundingBoxDescent);
    const size = Math.min(100 * host.clientWidth / m.width, 100 * 400 / cap);
    pen.font = size + "px " + font;
    const metrics = pen.measureText(word);
    const asc = Math.ceil(metrics.actualBoundingBoxAscent);
    const height = asc + Math.max(0, Math.ceil(metrics.actualBoundingBoxDescent)) + 4;
    const w = Math.ceil(metrics.width), indent = (w - metrics.width) / 2;
    const dx = size * .014, dy = size * .0125;
    const svg = el("svg", { width: w, height, "aria-hidden": true });
    const defs = svg.appendChild(el("defs", {})), front = el("g", {});
    let index = 0;
    const spot = step => (index * step + .3) % 1;
    [...word].forEach((ch, i) => {
      if (ch === " ") return;
      const x = indent + width(word.slice(0, i)), y = asc + 2;
      const letterWidth = width(word.slice(0, i + 1)) - x + indent;
      // Preserve enough detail for 2x screens. Place the subject on a letter
      // stroke and vary the crop when the same cover appears again.
      const cover = covers[index % covers.length];
      const h = height * (1.35 + .15 * spot(.618)), cropWidth = Math.max(letterWidth, h * .66);
      const first = index < covers.length;
      const cropX = first ? cover[4] * cropWidth - letterWidth * .18 : spot(.382) * (cropWidth - letterWidth);
      const cropY = first ? cover[5] * h - height * .32 : spot(.754) * (h - height);
      const at = { x, y, "font-size": size }, id = "library-letter-" + index;
      defs.appendChild(el("clipPath", { id })).append(el("text", at, ch));
      svg.append(el("text", { ...at, class: "print", x: x + dx, y: y + dy }, ch));
      front.append(
        el("text", { ...at, class: "under" }, ch),
        el("image", {
          href: url(cover),
          x: x - Math.max(0, Math.min(cropX, cropWidth - letterWidth)),
          y: -Math.max(0, Math.min(cropY, h - height)),
          width: cropWidth, height: h, preserveAspectRatio: "xMidYMid slice", "clip-path": "url(#" + id + ")",
        }),
        el("text", { ...at, class: "line", "stroke-width": Math.max(2, size * .006) }, ch)
      );
      index++;
    });
    svg.append(front);
    host.setAttribute("aria-label", name);
    host.replaceChildren(svg);
    if (animate) slip(host, dx, dy);
  }

  function showSeries(name) {
    const series = libraries[name];
    const books = series.reduce((sum, s) => sum + s[3], 0);
    $(".library-panel .caption").textContent = series.length + " series · " + books + " books";
    grid.style.setProperty("--series", series.length);
    grid.replaceChildren(...series.map((entry, i) => {
      const [, title, , count] = entry;
      const item = document.createElement("li"), image = new Image();
      const label = document.createElement("span"), detail = document.createElement("small");
      image.src = url(entry);
      image.alt = "";
      if (count > 1) {
        const stack = item.appendChild(document.createElement("span"));
        stack.className = "stack";
        stack.append(image);
      } else item.append(image);
      label.className = "series-name";
      label.textContent = title;
      detail.textContent = count + (count === 1 ? " issue" : " issues");
      label.append(detail);
      item.append(label);
      if (!still) item.animate([{ opacity: 0, transform: "translateY(14px)" }, { opacity: 1, transform: "none" }],
        { duration: 450, delay: i * 25, easing: ease, fill: "backwards" });
      return item;
    }));
  }

  // Decode the next pick before switching so no blank letters flash on screen.
  const prepared = new Map();
  function prepare(name) {
    if (!prepared.has(name)) {
      const choice = pick(name);
      const ready = Promise.all(choice.covers.map(cover => {
        const image = new Image();
        image.src = url(cover);
        return image.decode().catch(() => {});
      }));
      prepared.set(name, { choice, ready });
    }
    return prepared.get(name);
  }

  let current, pending, width;
  async function select(button) {
    const name = button.textContent;
    const next = pending = prepare(name);
    await Promise.all([fontReady, next.ready]);
    if (pending !== next) return;
    pending = null;
    prepared.delete(name);
    current = next.choice;
    buttons.forEach(b => b.setAttribute("aria-pressed", String(b === button)));
    width = host.clientWidth;
    inkPrint(current);
    headline(current, !still);
    showSeries(name);
    if (!still) sample.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 250, easing: ease });
  }
  buttons.forEach(button => {
    button.onpointerenter = button.onfocus = () => prepare(button.textContent);
    button.onclick = () => select(button);
  });
  new ResizeObserver(() => {
    if (current && width !== host.clientWidth && host.clientWidth) {
      width = host.clientWidth;
      headline(current, false);
    }
  }).observe(host);
  new IntersectionObserver(([entry], observer) => {
    if (!entry.isIntersecting) return;
    observer.disconnect();
    prepare(buttons[0].textContent);
  }, { rootMargin: "500px" }).observe(sample);
  once(sample.querySelector(".library-panel"), () => {
    if (!current && !pending) select(buttons[0]);
  }, .15);
}
libraryArtwork();
