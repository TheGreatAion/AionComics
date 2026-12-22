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
  if (host === title) {
    // Keep the cover artwork still inside the SVG. Move the two prints as
    // whole layers so a landing doesn't repaint each clipped cover per frame.
    const paper = svg.cloneNode(false);
    paper.classList.add("paper-shadow");
    paper.append(back);
    host.style.setProperty("--dx", off + "px");
    host.style.setProperty("--dy", fs * .0125 + "px");
    host.replaceChildren(paper, svg);
  } else {
    host.replaceChildren(svg);
    host.dataset.size = fs;
  }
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
  stage.style.setProperty("--replay-bottom", bar.offsetHeight + 14 + "px");
  Object.assign(tier.style, { left: r.x + "px", top: r.y + "px", width: r.w + "px", height: r.h + "px" });
  Object.assign(hud.style, { width: fw + "px", height: fh + "px", transform: `scale(${1 / s})` });
  const gap = wide ? 44 : 18, n = setName($("#name"), fw - 8 - 2 * gap, wide ? ["AIONCOMICS"] : ["AION", "COMICS"], fh * 0.62);
  Object.assign($("#name").style, { left: (fw - 8 - n.w) / 2 + "px", top: (wide ? 40 : 24) + "px" });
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
// Guided View's cubic-bezier(.65,0,.35,1). Scrub the same curve on scroll.
function glide(x) {
  let lo = 0, hi = 1;
  for (let i = 0; i < 14; i++) {
    const t = (lo + hi) / 2;
    if (3 * t * (1 - t) * (.65 - .3 * t) + t ** 3 < x) lo = t;
    else hi = t;
  }
  return hi * hi * (3 - 2 * hi);
}
function draw() {
  const len = trip.offsetHeight - vh, raw = Math.min(1, Math.max(0, scrollY / len)) * (stops.length - 1);
  let i = Math.min(stops.length - 2, Math.floor(raw)), t = ease((raw - i - 0.12) / 0.7);
  const guided = i >= 1 && i < editor;
  if (guided) t = glide(raw - i);
  if (still) t = t < 0.5 ? 0 : 1;
  if (scrollY > 4 && tier.className) finishIntro();
  replay.hidden = still || scrollY > 4 || tier.classList.contains("waiting");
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
}
// A click or Space advances one panel at the reader's normal speed.
let flight = 0;
function stopGlide() { cancelAnimationFrame(flight); flight = 0; }
function stepReader(direction) {
  const unit = (trip.offsetHeight - vh) / H, start = scrollY;
  const target = Math.round(start / unit) + direction;
  if (target < 1 || target > editor || stepPanel.hidden) return false;
  stopGlide();
  const time = performance.now();
  const tick = now => {
    const progress = still ? 1 : Math.min(1, Math.max(0, (now - time) / 650));
    scrollTo(0, mix(start, target * unit, progress));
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
addEventListener("resize", () => { measure(); ask(); });
// Decode the opening panel and its ten covers before starting the press.
const title = $("#name");
function finishIntro() {
  tier.classList.remove("waiting", "playing");
}
function playIntro() {
  finishIntro();
  if (still || scrollY > 4) return;
  // Restart the CSS timeline even if Replay was pressed during the landing.
  void tier.offsetWidth;
  tier.classList.add("playing");
}
replay.onclick = playIntro;
tier.addEventListener("animationend", event => {
  if (event.animationName === "approach") finishIntro();
});
measure();
draw();
const typeReady = document.fonts.load('100px "Bebas Neue"').then(() => { measure(); draw(); });
if (still || scrollY > 4) {
  finishIntro();
} else {
  const sources = ["img/scene-ink.webp", "img/scene.webp",
    ...Array.from(title.querySelectorAll("image"), img => img.getAttribute("href"))];
  const artReady = sources.map(src => {
    const img = new Image();
    img.src = src;
    return img.decode();
  });
  // Leave the panel usable even on a slow connection or with a missing file.
  const fallback = setTimeout(() => { finishIntro(); draw(); }, 1800);
  Promise.allSettled([typeReady, ...artReady]).then(() => {
    clearTimeout(fallback);
    // Start after the first paint and a few steady frames. On slower
    // devices let the intro run after at most 600ms of preparation.
    const canTrackPaint = window.PerformanceObserver?.supportedEntryTypes?.includes("paint");
    const deadline = performance.now() + 600;
    let previous = -Infinity, steadySince;
    requestAnimationFrame(function start(now) {
      if (!tier.classList.contains("waiting")) return;
      const painted = !canTrackPaint || performance.getEntriesByType("paint").length > 0;
      if (!painted || now - previous > 34) steadySince = now;
      previous = now;
      if (now < deadline && now - steadySince < 60) {
        requestAnimationFrame(start);
        return;
      }
      tier.classList.replace("waiting", "playing");
      draw();
    });
  });
}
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
  $("#download time").dateTime = date.slice(0, 10);
  $("#download time").textContent = new Date(date).toLocaleDateString("en-US", { dateStyle: "long", timeZone: "UTC" });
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
