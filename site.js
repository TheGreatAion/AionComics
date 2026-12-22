// The camera over one comic page. Every stop is a rectangle on the page (its pixels are 1920 x 2821).
const $ = (s) => document.querySelector(s);
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
const trip = $("#trip"), stage = $("#stage"), world = $("#world"), page = $("#page"), shade = $("#shade"), tier = $("#tier"), hud = $("#hud"), color = $("#scene .color"), bar = $("#bar"), found = document.querySelectorAll("#found i");
const WHOLE = { x: 0, y: 0, w: 1920, h: 2821 };
// The night scene lies over the page's big panel, with more sky painted above it.
const SCENE = { x: 47, y: 380, w: 1808, h: 1250 };
// The first five stops Guided View makes on this page in the app (it finds all six panels).
const PANELS = [[0.0098, 0.0078, 0.469, 0.28], [0.4837, 0.0089, 0.4902, 0.28], [0.0163, 0.2889, 0.9575, 0.2989], [0.0147, 0.5878, 0.3889, 0.3978], [0.4036, 0.59, 0.2565, 0.3967]].map(([x, y, w, h]) => ({ x: x * 1920, y: y * 2821, w: w * 1920, h: h * 2821 }));
const R = PANELS.length + 2, H = R + 1; // the stops for the reader and for Home
const SHOT = { w: 1400, h: 900, page: { x: 393.73, y: 0, w: 612.55, h: 900 }, cover: { x: 1030.13, y: 197.41, w: 219.16, h: 322 } };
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
  const w = widest * fs, line = cap * fs, off = fs * 0.02, h = rows.length * line + (rows.length - 1) * lead * fs;
  const svg = el("svg", { width: w, height: h + off, "aria-hidden": true }), defs = svg.appendChild(el("defs", {}));
  const back = svg.appendChild(el("g", {})), front = svg.appendChild(el("g", {}));
  let k = 0;
  rows.forEach((row, r) => {
    const top = r * (line + lead * fs), indent = (w - wideAt(row)) / 2;
    [...row].forEach((ch, i) => {
      const x = indent + wideAt(row.slice(0, i)), cw = wideAt(row.slice(0, i + 1)) - x + indent, at = { x, y: top + line, "font-size": fs }, id = `${host.id}-${k}`;
      back.append(el("text", { ...at, class: "print", x: x + off, y: top + line + off * 0.9 }, ch));
      defs.appendChild(el("clipPath", { id })).append(el("text", at, ch));
      front.append(el("text", { ...at, class: "under" }, ch),
        // A close piece from below the cover's own title, so the letters don't argue with it.
        el("image", { href: `img/l${k}.webp`, x: x + (cw - line * 0.92) / 2, y: top - line * 0.36, width: line * 0.92, height: line * 1.39, preserveAspectRatio: "xMidYMid slice", "clip-path": `url(#${id})` }),
        el("text", { ...at, class: "line", "stroke-width": Math.max(2, fs * 0.008) }, ch));
      k++;
    });
  });
  host.replaceChildren(svg);
  return { w, h, off };
}
// The second print slips out from behind the letters, one after another.
function slip(host) {
  if (still) return;
  const off = parseFloat(host.querySelector("text").getAttribute("font-size")) * 0.02;
  host.querySelectorAll(".print").forEach((e, i) => e.animate([
    { transform: `translate(${-off}px,${-off}px)` }, { transform: `translate(${off * 1.3}px,${off * 1.3}px)`, offset: 0.55 }, { transform: "none" },
  ], { duration: 520, delay: 340 + i * 40, easing: "cubic-bezier(.2,.7,0,1)", fill: "backwards" }));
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
  Object.assign(tier.style, { left: r.x + "px", top: r.y + "px", width: r.w + "px", height: r.h + "px" });
  Object.assign(hud.style, { width: fw + "px", height: fh + "px", transform: `scale(${1 / s})` });
  const gap = wide ? 44 : 18, n = setName($("#name"), fw - 8 - 2 * gap, wide ? ["AIONCOMICS"] : ["AION", "COMICS"], fh * 0.62);
  Object.assign($("#name").style, { left: (fw - 8 - n.w) / 2 + "px", top: (wide ? 40 : 24) + "px" });
  setName($("#name2"), $("#name2").clientWidth, ["AIONCOMICS"], 200);
  const a = wide ? [0.56, 0.84, 0.67, 0.53] : [0.88, 0.56, 0.5, 0.36];
  const g = wide ? [0.56, 0.82, 0.67, 0.535] : [0.9, 0.6, 0.5, 0.38];
  const w = wide ? [0.62, 0.84, 0.655, 0.52] : [0.94, 0.6, 0.5, 0.36];
  stops = [hero, fit(WHOLE, ...a), ...PANELS.map((p) => fit(p, ...g)), fit(WIN, ...w), fit(WIN, ...w)];
  // On a phone the whole window would be tiny: come closer, on the page and then on the book in progress.
  if (!wide) for (const [i, x] of [[R, 700], [H, 850]]) stops[i] = { s: (vh * 0.5) / WIN.h, cx: WIN.x + x * k, cy: WIN.y + WIN.h / 2, ax: vw / 2, ay: vh * 0.37 };
}
const ease = (t) => (t < 0 ? 0 : t > 1 ? 1 : t * t * t * (t * (6 * t - 15) + 10));
const mix = (a, b, t) => a + (b - a) * t;
const fade = (el, v) => { el.style.opacity = v; el.style.visibility = v < 0.01 ? "hidden" : "visible"; };
function draw() {
  const len = trip.offsetHeight - vh, raw = Math.min(1, Math.max(0, scrollY / len)) * (stops.length - 1);
  let i = Math.min(stops.length - 2, Math.floor(raw)), t = ease((raw - i - 0.12) / 0.7);
  if (still) t = t < 0.5 ? 0 : 1;
  const at = i + t, A = stops[i], B = stops[i + 1];
  const s = Math.exp(mix(Math.log(A.s), Math.log(B.s), t));
  // Going from one zoom to another, the center follows the zoom, so the move stays smooth at both ends.
  const q = Math.abs(A.s - B.s) < 1e-4 ? t : (1 / A.s - 1 / s) / (1 / A.s - 1 / B.s);
  const cx = mix(A.cx, B.cx, q), cy = mix(A.cy, B.cy, q);
  world.style.transform = `translate(${mix(A.ax, B.ax, t) - cx * s}px,${mix(A.ay, B.ay, t) - cy * s}px) scale(${s})`;
  // The panel brightens to the page's own colors, then gives way to the page it is on.
  color.style.opacity = mix(0.68, 1, ease((at - 0.02) / 0.35));
  fade(hud, 1 - ease((at - 0.35) / 0.5));
  tier.style.opacity = 1 - ease((at - 0.5) / 0.4);
  bar.style.transform = `translateY(${ease(at / 0.45) * 101}%)`; bar.inert = at > 0.4;
  found.forEach((e, i) => { e.style.opacity = Math.min(ease((at - 0.72 - i * 0.045) / 0.07), 1 - ease((at - 1.12) / 0.3)); });
  // Everything but the panel being read goes dark.
  const on = Math.min(ease((at - 1.1) / 0.8), 1 - ease((at - R + 0.95) / 0.6));
  fade(shade, on);
  const pi = Math.min(PANELS.length - 1, Math.max(0, at - 2)), p = PANELS[Math.floor(pi)], n = PANELS[Math.min(PANELS.length - 1, Math.floor(pi) + 1)], f = pi % 1;
  for (const [c, m] of [["left", "x"], ["top", "y"], ["width", "w"], ["height", "h"]]) shade.style[c] = mix(p[m], n[m], f) + "px";
  fade($("#shotR"), Math.min(ease((at - R + 0.7) / 0.5), 1 - ease((at - R - 0.08) / 0.3)));
  fade($("#shotL"), at > R + 0.05 ? 1 : 0); // already there, under the reader, before that fades
  const b = ease((at - R - 0.3) / 0.7);
  page.style.transform = `translate(${COVER.x * b}px,${COVER.y * b}px) scale(${mix(1, COVER.s, b)})`;
  page.style.boxShadow = at > 0.6 && at < R - 0.4 ? "0 0 0 1px #000" : "none";
  for (const e of document.querySelectorAll(".say")) { const a = +e.dataset.from, z = +e.dataset.to; fade(e, Math.min(ease((at - a + 0.35) / 0.3), a === H ? 1 : 1 - ease((at - z - 0.12) / 0.25))); }
  document.body.classList.toggle("away", at > 0.3);
}
let due = false;
const ask = () => { if (!due) { due = true; requestAnimationFrame(() => { due = false; draw(); }); } };
addEventListener("scroll", ask, { passive: true });
addEventListener("resize", () => { measure(); ask(); });
measure();
draw();
document.fonts.load('100px "Bebas Neue"').then(() => { measure(); draw(); slip($("#name")); });
new IntersectionObserver((e, o) => { if (e[0].isIntersecting) { slip($("#name2")); o.disconnect(); } }).observe($("#name2"));

// The covers: the one pointed at, clicked or reached with the keyboard opens up.
const wall = document.querySelectorAll("#wall button");
const open = (b) => wall.forEach((x) => x.classList.toggle("on", x === b));
wall.forEach((b) => { b.onpointerenter = (e) => e.pointerType === "mouse" && open(b); b.onclick = b.onfocus = () => open(b); });

// How the app marks books: a finished collection finishes its issues, every issue finishes the
// collection, and marking one unread changes only that one.
const books = [...document.querySelectorAll(".bk")], [thick, ...six] = books, finish = $("#finish");
const read = (b) => b.getAttribute("aria-pressed") === "true", mark = (b, on, wait = 0) => { b.style.setProperty("--d", wait + "s"); b.setAttribute("aria-pressed", on); };
function set(b, on) {
  mark(b, on);
  if (on && b === thick) six.filter((x) => !read(x)).forEach((x, i) => mark(x, true, 0.3 + i * 0.12));
  if (on && b !== thick && six.every(read)) mark(thick, true, 0.3);
  const n = six.filter(read).length;
  finish.textContent = read(thick) ? "Start over" : "Finish the book";
  $("#next").textContent = read(thick) && n === 6 ? "The book and all six issues are marked read." : n ? `${n} of 6 issues read.` : "Nothing read yet.";
}
books.forEach((b) => (b.onclick = () => set(b, !read(b))));
finish.onclick = () => { if (read(thick)) { books.forEach((b) => mark(b, false)); set(thick, false); } else set(thick, true); };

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
