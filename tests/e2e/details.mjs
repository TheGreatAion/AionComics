// Comic Vine details arriving on screen, with its answers made up at the network level: a book
// waiting for its credits gets them first, its covers and characters stay up while other
// books' details come in, and a character's page shows before where they first appeared is known.
import { connect, wait } from "./cdp.mjs";
import { WORK as S, mine } from "./env.mjs";
const c = await connect(S + "shots/details/");
await c.size(1400, 900);
let fails = 0;
const ok = (what, cond, extra = "") => { if (!cond) fails++; console.log(cond ? "  ok  " : "  FAIL", what, extra); };
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 10000) { const t = Date.now(); while (Date.now() - t < ms) { const v = await fn(); if (v) return v; await wait(50); } return null; }
setTimeout(() => { console.log("TIMEOUT"); process.exit(2); }, 4 * 60e3).unref();
await until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, .welcome"))`), 30000);
if (!mine((await inv("get_settings")).dataDir)) { console.log("WRONG WINDOW"); process.exit(1); }
await inv("set_library_root", { path: (S + "io-comics").replaceAll("/", "\\") });
await until(async () => (await inv("get_settings")).lastScan?.comics === 8, 30000);
await c.reload();
const dc = (await inv("nav")).collections.find((x) => x.name === "DC").id;
const series = (await inv("collection", { id: dc })).series.find((s) => s.name === "Saga");
const books = (await inv("series", { id: series.id })).sections.flatMap((x) => x.comics);
const cover = (n) => ({ small: `http://aion.localhost/cover/${books[n].id}?v=1`, large: `http://aion.localhost/cover/${books[n].id}?v=2` });

const asked = [];
const about = { name: "Alana", image: cover(0).small, deck: "A soldier from Landfall who deserts for love.", description: null, realName: null, aliases: [], origin: "Alien", publisher: "Image", issues: 60, first: null, more: true, creators: [], country: null, hometown: null, born: null, died: null, site: null };
let queued = true;
// The covers fail to come once, and one of them has no small picture.
let failing = 1;
const broken = { small: `http://aion.localhost/cover/999999?v=1`, large: cover(1).large, name: "Cover B Jock Variant" };
// The first book's credits and characters.
const meta = await inv("comic_meta", { id: books[0].id });
meta.fields = { ...meta.fields, writer: "Brian K. Vaughan", penciller: "Fiona Staples", cover_artist: "Fiona Staples", characters: "Marko\nAlana\nThe Will", teams: "Robot Kingdom" };
// Metron knows its colorist. Its key is turned down the first time.
let missing = true;
const keys = [];
await c.intercept(async (cmd, args) => {
  if (cmd === "metron_set_key") return keys.push(args.key) === 1 ? { ok: false, body: "Metron didn't accept the key." } : { ok: true, body: null };
  if (cmd === "metron_status") return { ok: true, body: { hasKey: keys.length > 1, refused: false } };
  if (cmd === "metron_fill") {
    asked.push({ cmd, at: Date.now() });
    const came = missing && args.id === books[0].id;
    if (came) { missing = false; meta.fields.colorist = "Dave Stewart"; meta.fromMetron = ["colorist"]; }
    return { ok: true, body: came };
  }
  if ((!cmd.startsWith("cv_") && cmd !== "comic_meta") || cmd === "cv_status") return null;
  asked.push({ cmd, at: Date.now(), whole: args.whole });
  if (cmd === "cv_details_now") { const came = queued; queued = false; return { ok: true, body: came }; }
  if (cmd === "cv_book_covers") return failing-- > 0 ? { ok: false, body: "Couldn't reach Comic Vine." } : { ok: true, body: [cover(0), broken] };
  if (cmd === "cv_book_faces") { await wait(800); return { ok: true, body: [{ name: "Marko", image: null, debut: false }, { name: "The Will", image: broken.small, debut: false }, { name: "Alana", image: cover(0).small, debut: true }] }; }
  if (cmd === "cv_book_teams") return { ok: true, body: [{ name: "Robot Kingdom", image: cover(1).small, debut: false }] };
  if (cmd === "cv_about") {
    if (args.whole) await wait(1500);
    return { ok: true, body: args.whole ? { ...about, more: false, first: { label: "Saga #1", date: "2012-03-14", comicId: null, seriesId: null } } : about };
  }
  if (cmd === "comic_meta" && args.id === books[0].id) return { ok: true, body: meta };
  return cmd === "comic_meta" ? null : { ok: false, body: "refused in test" };
});
const names = (re) => asked.filter((a) => re.test(a.cmd)).map((a) => a.cmd);

// A book still waiting for its credits.
await q(`window.__aionNav.nav.go({ name: "series", id: ${series.id} }); 1`);
const more = `.bookbar .more`;
const height = () => q(`document.querySelector(".bookbar").offsetHeight`);
await until(() => q(`!!document.querySelector(".bookbar")`));
ok("folded, the bar shows no covers", !(await q(`!!document.querySelector(".bookbar .covers")`)));
const folded = await height();
await until(() => q(`!!document.querySelector("${more}")`));
await q(`document.querySelector("${more}").click()`);
ok("its characters' pictures show without waiting for the covers", !!(await until(() => q(`document.querySelectorAll(".bookbar .face").length === 4`))) && !(await q(`!!document.querySelector(".bookbar .covers img")`)));
const will = `[...document.querySelectorAll(".bookbar .face")].find((f) => f.innerText.includes("The Will"))`;
await q(`window.__again = 0; window.__img = ${will}.querySelector("img"); new MutationObserver((l) => (window.__again += l.length)).observe(window.__img, { attributes: true, attributeFilter: ["src"] }); 1`);
ok("covers that didn't come are asked for again", !!(await until(() => q(`document.querySelectorAll(".bookbar .covers img").length === 2`))) && names(/book_covers/).length >= 2);
ok("so is a picture that didn't load", !!(await until(() => q(`window.__again > 0`), 4000)));
ok("a team's too", !!(await until(() => q(`[...document.querySelectorAll(".bookbar .face")].some((f) => f.innerText.includes("Robot Kingdom") && !!f.querySelector("img"))`), 2000)));
ok("whoever first appears in it comes first, and is marked", !!(await until(() => q(`(() => { const f = document.querySelector(".bookbar .face"); return f.innerText.includes("Alana") && !!f.querySelector("img") && !!f.querySelector(".tag") && document.querySelectorAll(".bookbar .tag").length === 1; })()`), 3000)));
const jobs = await q(`[...document.querySelectorAll(".bookbar .body:not(.leaving) .made dt")].map((e) => e.textContent + ": " + e.nextElementSibling.innerText.trim()).join("; ")`);
ok("credits are listed by job, with the one Metron had", jobs === "writer: Brian K. Vaughan; pencils, cover: Fiona Staples; colors: Dave Stewart", jobs);
await until(() => names(/metron/).length >= 2, 4000);
ok("Metron is asked after Comic Vine, and what it adds isn't asked for again", /^cv_book_covers,.*cv_book_covers,metron_fill,cv_book_covers,metron_fill$/.test(names(/book_covers|metron/).join()), names(/book_covers|metron/).join());
ok("a cover with a name says it", (await q(`document.querySelectorAll(".bookbar .covers button")[1].title`)) === "Cover B Jock Variant");
ok("a cover without a small picture shows its large one", !!(await until(() => q(`[...document.querySelectorAll(".bookbar .covers img")].every((i) => i.complete && i.naturalWidth > 0)`), 4000)));
const order = names(/details_now|book_covers|book_faces/);
ok("its credits are asked for before the rest", /^cv_details_now,cv_details_now,cv_book_covers,cv_book_faces/.test(order.join()), order.join());
// A busy PC draws its movements late.
const settled = () => until(() => q(`!document.querySelector(".bookbar").getAnimations({ subtree: true }).length`), 5000);
await wait(500);
await settled();
ok("the bar grew, within the window", (await height()) > folded && (await height()) < (await q(`innerHeight * 0.7`)), `${folded} to ${await height()}`);
ok("notices sit above it", (await q(`getComputedStyle(document.documentElement).getPropertyValue("--below").trim()`)) === `${await height()}px`);
// The page's scrollbar: only there while the page moves, and clear of the top bar and this one.
await q(`scrollTo(0, 1); 1`);
ok("scrolling shows the page's scrollbar, between the bars", !!(await until(() => q(`(() => { const t = document.querySelector(".track.shown"); if (!t) return false; const r = t.getBoundingClientRect(); return r.top >= document.querySelector("header").getBoundingClientRect().bottom && r.bottom <= document.querySelector(".bookbar").getBoundingClientRect().top; })()`), 1500)));
ok("and it goes away again", !!(await until(() => q(`!document.querySelector(".track.shown")`), 3000)));
await c.check("V1 book details");

// Other books' details come in: each shows about as fast as it comes, and nothing here blinks.
await wait(4000);
await q(`(() => { const e = document.querySelector(".bookbar .covers"); window.__gone = 0; new MutationObserver(() => { if (!e.isConnected) window.__gone++; }).observe(document.body, { childList: true, subtree: true }); return 1; })()`);
const tell = async () => { const t = Date.now(); await inv("plugin:event|emit", { event: "metadata-changed", payload: { comicId: books[1].id, left: 5 } }); return t; };
const refreshed = async (since) => (await until(() => asked.find((a) => a.cmd === "comic_meta" && a.at >= since), 7000))?.at - since;
const first = await refreshed(await tell());
ok("the first details to come show within a second", first < 1000, `${first} ms`);
const again = Date.now() + 200;
await wait(200);
await tell();
const second = await refreshed(again);
ok("so do more of them", second < 1800, `${second} ms`);
await wait(1000);
ok("the covers never left the screen", (await q(`window.__gone`)) === 0 && (await q(`document.querySelectorAll(".bookbar .covers img").length`)) === 2);

ok("a picture that never loads gives way to a letter", !!(await until(() => q(`${will}.querySelector(".pic").innerText.trim() === "W"`), 35000)));

// Folding and unfolding: one even movement, with nothing of it left behind.
const press = (n) => q(`(async () => {
  const bar = document.querySelector(".bookbar"), inner = bar.querySelector(".in"), seen = { heights: [bar.offsetHeight], scrollbar: 0, copies: 0 };
  for (let i = 0; i < ${n}; i++) { setTimeout(() => document.querySelector("${more}").click(), i * 90); }
  for (const end = performance.now() + ${n} * 90 + 700; performance.now() < end || (bar.getAnimations({ subtree: true }).length && performance.now() < end + 5000); ) {
    await new Promise((r) => requestAnimationFrame(r));
    seen.heights.push(bar.offsetHeight);
    seen.scrollbar = Math.max(seen.scrollbar, inner.offsetWidth - inner.clientWidth);
    seen.copies = Math.max(seen.copies, bar.querySelectorAll(".leaving").length);
  }
  return { ...seen, open: bar.classList.contains("open"), left: bar.querySelectorAll(".leaving").length + bar.getAnimations({ subtree: true }).length };
})()`);
const tall = await height();
const folding = await press(1);
ok("folding goes through the heights between, and leaves nothing behind", !folding.open && folding.copies === 1 && !folding.left && folding.heights.some((h) => h > folded + 30 && h < tall - 30) && folding.heights.at(-1) === folded, `${tall} to ${folding.heights.at(-1)}`);
const growing = await press(1);
ok("unfolding shows no scrollbar on the way", growing.open && !growing.scrollbar && !growing.left && growing.heights.at(-1) === tall, `${growing.scrollbar} px, ${growing.heights.at(-1)}`);
const turned = await press(2);
ok("pressed again halfway, it turns round", turned.open && !turned.left && Math.min(...turned.heights) > folded && turned.heights.at(-1) === tall, `lowest ${Math.min(...turned.heights)}`);

// Esc folds it, then closes it; another book opens folded.
const key = (k) => q(`window.dispatchEvent(new KeyboardEvent("keydown", { key: "${k}", bubbles: true, cancelable: true })); 1`);
await key("Escape");
ok("Esc folds the bar", !!(await until(() => q(`!!document.querySelector(".bookbar:not(.open)")`), 2000)));
await key("Escape");
ok("Esc again closes it", !!(await until(() => q(`!document.querySelector(".bookbar")`), 2000)) && (await q(`document.documentElement.style.getPropertyValue("--below")`)) === "");
// The wheel over the bar, in a window too short for all of it.
await c.size(1400, 520);
await q(`document.querySelector('[data-book="${books[0].id}"]').click()`);
await until(() => q(`!!document.querySelector("${more}")`));
await wait(500);
const wheel = async (deltaY) => {
  const [x, y] = await q(`(() => { const r = document.querySelector(".bookbar").getBoundingClientRect(); return [r.left + r.width / 2, r.top + 30]; })()`);
  await c.send("Input.dispatchMouseEvent", { type: "mouseWheel", x, y, deltaX: 0, deltaY });
  await wait(600);
};
const at = () => q(`(() => { const i = document.querySelector(".bookbar .in"); return { open: !!document.querySelector(".bookbar.open"), top: Math.round(i.scrollTop), page: Math.round(scrollY) }; })()`);
const start = await at();
await wheel(100);
const unfolded = await at();
ok("the wheel over the bar unfolds it, the page staying put", !start.open && unfolded.open && unfolded.top === 0 && unfolded.page === start.page, JSON.stringify([start, unfolded]));
await wheel(100);
const further = await at();
ok("then scrolls through it", further.open && further.top > 0 && further.page === start.page, JSON.stringify(further));
await wheel(-600);
const back = await at();
await wheel(-100);
const refolded = await at();
ok("and folds it from its top", back.open && back.top === 0 && !refolded.open && refolded.page === start.page, JSON.stringify([back, refolded]));
await c.size(1400, 900);
await key("Escape");
await until(() => q(`!document.querySelector(".bookbar")`), 2000);
// By keyboard: from the cover to its details and back.
await q(`document.querySelector('[data-book="${books[0].id}"]').click()`);
await until(() => q(`!!document.querySelector(".bookbar")`));
await q(`document.querySelector('[data-book="${books[0].id}"]').focus()`);
await q(`document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", bubbles: true, cancelable: true })); 1`);
ok("Tab goes from the cover to its details", await q(`!!document.activeElement.closest(".bookbar")`));
await q(`document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", shiftKey: true, bubbles: true, cancelable: true })); 1`);
ok("and Shift+Tab back", await q(`document.activeElement.dataset.book === "${books[0].id}"`));

// A character's page.
await q(`window.__aionNav.nav.go({ name: "people", kind: "character", value: "Alana" }); 1`);
const line = `document.querySelector(".page header .deck")?.innerText ?? ""`;
ok("what's known shows first", /deserts for love/.test((await until(() => q(line), 1200)) ?? "") && !(await q(`/Saga #1/.test(document.querySelector(".page header").innerText)`)));
ok("then where they first appeared", !!(await until(() => q(`/Saga #1/.test(document.querySelector(".page header").innerText)`), 4000)));
await c.check("V2 character");

// The Metron key in Settings.
await q(`window.__aionNav.nav.go({ name: "settings" }); 1`);
await until(() => q(`[...document.querySelectorAll("button")].some((b) => b.innerText.trim() === "Book details")`));
await q(`[...document.querySelectorAll("button")].find((b) => b.innerText.trim() === "Book details").click()`);
const field = `document.querySelector('input[aria-label="Metron key"]')`;
await until(() => q(`!!${field}?.offsetParent`));
const save = async (k) => { await q(`(() => { const i = ${field}; i.value = "${k}"; i.dispatchEvent(new Event("input", { bubbles: true })); return 1; })()`); await wait(100); await q(`document.querySelector('[aria-label="Save Metron key"]').click()`); };
await save("wrong");
ok("a Metron key that's turned down says so", !!(await until(() => q(`/Metron didn't accept the key/.test(document.querySelector("section.shown").innerText)`), 3000)));
await c.check("V3 Metron key");
await save("right");
ok("one that's taken is saved, and can be removed", !!(await until(() => q(`!!document.querySelector('[aria-label="Remove Metron key"]') && /saved/.test(${field}.placeholder)`), 3000)) && keys.join() === "wrong,right", keys.join());
console.log(fails ? `${fails} FAILED` : "all passed", "· errors:", c.errors.length, c.errors.slice(0, 2));
c.ws.close();
process.exit(0);
