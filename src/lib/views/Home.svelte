<script module lang="ts">
  // Home is drawn on once, as AionComics starts.
  let drawn = false;
  // Books whose artist has been asked for.
  const sought = new Set<number>();
</script>

<script lang="ts">
  import { tick, untrack } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { SvelteMap } from "svelte/reactivity";
  import { addMenu, adding } from "$lib/add.svelte";
  import { libraryMenu, want } from "$lib/manage.svelte";
  import { ago, api, printUrl, progressOf, remote, resumeUrl, storyTitle, unitWord, type ComicCard, type Home, type Suggestion } from "$lib/api";
  import { readyLater } from "$lib/ready";
  import { dropSuggestion, lib, loadHome, loadSuggestions, nav, openReader, reader, search, sheets, showMenu, undoable } from "$lib/state.svelte";
  import { boxOpen } from "$lib/modal";
  import { bareEnter } from "$lib/keynav";
  import { hue } from "$lib/color";
  import BlockTitle from "$lib/components/BlockTitle.svelte";
  import Cover from "$lib/components/Cover.svelte";
  import { viewport } from "$lib/components/SidePanel.svelte";
  import Dark from "$lib/components/Dark.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import ShopSign from "$lib/components/ShopSign.svelte";
  import { away } from "$lib/away.svelte";
  import InkPrint from "$lib/components/InkPrint.svelte";
  import Names from "$lib/components/Names.svelte";
  import { look, motionMs } from "$lib/look.svelte";
  import { printed } from "$lib/titles";
  import { drawFrame } from "$lib/ink";
  import { growFrom, shrinkOnto, shrinking } from "$lib/grow";
  import { laidOut } from "$lib/flight";

  let data = $state.raw<Home | null>(null);
  // From your shelves: series you haven't started, picked from what you read and rated.
  let shelves = $state.raw<Suggestion[]>([]);
  // Beside why: a star for a series you rated, an open book for one you read.
  const STAR = "M12 3.6l2.55 5.2 5.75.84-4.16 4.05.98 5.72L12 16.7l-5.12 2.7.98-5.72L3.7 9.64l5.75-.84z";
  const OPEN_BOOK = "M11.2 6.2C9 4.7 6 4.2 2.8 4.4v13.4c3.2-.2 6.2.3 8.4 1.8zM12.8 6.2c2.2-1.5 5.2-2 8.4-1.8v13.4c-3.2-.2-6.2.3-8.4 1.8z";

  $effect(() => {
    const version = lib.version;
    loadHome().then((d) => {
      data = d;
      nav.restore();
      if (shrinking()) laidOut().then(() => screen && (landing = shrinkOnto(screen)));
    });
    // Suggestions sit below the fold on Home; defer slightly on initial boot so first paint stays uncontended.
    let timer: ReturnType<typeof setTimeout> | undefined;
    const fetchShelves = () => loadSuggestions().then((v) => (shelves = v)).catch(() => (shelves = []));
    if (version === 0) {
      timer = setTimeout(fetchShelves, 150);
    } else {
      fetchShelves();
    }
    return () => clearTimeout(timer);
  });
  // Back from a library or one of the series below: its page closes onto its panel.
  let landing: (() => void) | undefined;
  $effect(() => () => landing?.());
  async function notInterested(s: Suggestion) {
    shelves = shelves.filter((x) => x.seriesId !== s.seriesId);
    dropSuggestion(s.seriesId);
    await api.skipSuggestion(s.seriesId);
  }

  // Everything you're in the middle of, each book its cover and the page you're on, piled up.
  // The book on top is the one the hero describes; flipping changes only what's on top.
  const pile = $derived<ComicCard[]>(
    data ? (data.continueReading.length ? data.continueReading : data.pickUpAgain.slice(0, 12)) : [],
  );
  let topId = $state<number | null>(null);
  const at = $derived(Math.max(0, pile.findIndex((c) => c.id === topId)));
  const hero = $derived(pile[at]);
  const sub = $derived(hero ? storyTitle(hero) : null);
  const empty = $derived(data && !hero);
  // Nothing in the library at all, once that's known: somewhere to start, not "nothing in progress".
  const noBooks = $derived(lib.collectionsLoaded && !lib.scanning && lib.collections.every((c) => c.comicCount === 0));
  // With one library or none there's only one place to add to; with several, each has its own +.
  const addHere = $derived(
    lib.collections.length === 1
      ? { collection: lib.collections[0].id, title: lib.collections[0].name }
      : lib.collections.length === 0
        ? { title: "your comics" }
        : null,
  );
  // The splash panel prints the top book's cover in its own color; a gray cover, or one that would
  // print teal, prints in gray.
  const heroHue = $derived.by(() => {
    const c = hue(hero?.coverColor);
    return c && c.chroma > 0.12 && !(c.h >= 150 && c.h <= 200) ? c.h : null;
  });
  // Who made each book, and how long the rest of it should take at the pace you've read it. The
  // books either side are asked about too, so flipping to one shows all of it at once.
  type About = { credits: { role: string; names: string[] }[]; secsPerPage: number | null };
  const about = new SvelteMap<number, About>();
  async function learn(c: ComicCard) {
    const [m, s] = await Promise.all([api.comicMeta(c.id), api.bookStats(c.id).catch(() => null)]);
    const names = (v: string | null | undefined) => (v ?? "").split("\n").map((x) => x.trim()).filter(Boolean);
    const [story, art] = [names(m.fields.writer), names(m.fields.penciller)];
    const credits = story.length && story.join() === art.join() ? [{ role: "Story and art", names: story }] : [{ role: "Story", names: story }, { role: "Art", names: art }];
    about.set(c.id, { credits: credits.filter((x) => x.names.length), secsPerPage: s && s.pages >= 5 ? s.seconds / s.pages : null });
    // No artist: Comic Vine may know, and is asked once while AionComics is open.
    if (art.length || remote || sought.has(c.id)) return;
    sought.add(c.id);
    if (await api.cvDetailsNow(c.id).catch(() => false)) await learn(c);
  }
  $effect(() => {
    if (!hero) return;
    const near = new Set([hero, pile[(at + 1) % pile.length], pile[(at - 1 + pile.length) % pile.length]]);
    // A book that's gone (removed just now) leaves the pile in a moment.
    for (const c of near) learn(c).catch(() => {});
  });
  const shown = $derived(hero ? about.get(hero.id) : undefined);
  const timeLeft = $derived.by(() => {
    if (!hero?.numPages || !shown?.secsPerPage) return null;
    const mins = Math.round(((hero.numPages - hero.currentPage - 1) * shown.secsPerPage) / 60);
    if (mins < 3) return "A few minutes left";
    if (mins >= 600) return `About ${Math.round(mins / 60)} hr left`;
    return mins < 60 ? `About ${mins} min left` : `About ${Math.floor(mins / 60)} hr ${mins % 60} min left`;
  });

  /* ---- The hero and one row of libraries fit the window exactly, the row taking up to a third of
     its height. More libraries than one row holds carry on below, and only then does the page scroll. */
  const FAN_MIN = 96;
  const FAN_MAX = 172;
  const PANEL_FRAME = 80; // a panel's caption, frame and margins around its covers
  const LIBRARY_PAD = 30; // under the last row
  const HERO_MARGINS = 96; // above the hero (the top bar's room) and below it
  let winH = $state(0);
  let winW = $state(0);
  const fanH = $derived(Math.max(FAN_MIN, Math.floor(Math.min(FAN_MAX, winH * 0.32 - LIBRARY_PAD - PANEL_FRAME))));
  const heroH = $derived(Math.max(300, winH - HERO_MARGINS - (lib.collections.length ? fanH + PANEL_FRAME + LIBRARY_PAD : 0)));

  /* The words beside the book are drawn for a panel 654px tall and grow and shrink with it, as wide
     as 600px there, or the room they have. */
  const scale = $derived(viewport.narrow ? Math.min(1, winW / 640) : Math.min(1.4, Math.max(0.5, heroH / 654)));
  let textW = $state(0);
  const wordsW = $derived(Math.min(600 * scale, textW));
  const nameSize = $derived(Math.min(34, Math.max(18, 26 * scale))); // who made it
  /* How much smaller the page number is set when its line would run past the marks, and whether the
     time left still has room: a letter takes about 0.38 of its size in the title's type and half of
     it in the other. */
  const pageLine = $derived.by(() => {
    if (!hero || !wordsW) return { fit: 1, left: false };
    const of = hero.numPages ? `of ${hero.numPages}`.length * 0.38 * Math.max(18, 34 * scale) + 16 * scale : 0;
    const left = timeLeft ? timeLeft.length * 0.5 * Math.min(17, Math.max(12, 14 * scale)) + 16 * scale : 0;
    const full = `Page ${hero.currentPage + 1}`.length * 0.38 * 86 * scale;
    const fit = (wordsW - of - left) / full;
    return fit >= 0.6 ? { fit: Math.min(1, fit), left: true } : { fit: Math.max(0.6, Math.min(1, (wordsW - of) / full)), left: false };
  });
  /* A mark for each page, tall up to the one you're on, as wide as the title. A longer book shares
     them out, and close ones stand on whole screen pixels so they're evenly spaced. */
  const marks = $derived.by(() => {
    if (!hero?.numPages || !wordsW) return null;
    const dpr = devicePixelRatio || 1;
    const px = (v: number) => Math.max(1, Math.round(v * dpr)) / dpr;
    let step = px(4);
    while (step < 8 && Math.floor(wordsW / step) > hero.numPages) step += 1 / dpr;
    const close = step < 8;
    if (!close) step = wordsW / hero.numPages;
    const n = close ? Math.floor(wordsW / step) : hero.numPages;
    const wide = close ? px(step * 0.6) : step * 0.62;
    const on = Math.min(n - 1, Math.floor((hero.currentPage / hero.numPages) * n));
    const bar = (i: number, h: number) => `M${+(i * step).toFixed(3)} ${30 - h}h${+wide.toFixed(3)}V30H${+(i * step).toFixed(3)}z`;
    const some = (from: number, to: number, h: number) => Array.from({ length: Math.max(0, to - from) }, (_, k) => bar(from + k, h)).join("");
    return { read: some(0, on, 18) + bar(on, 30), rest: some(on + 1, n, 12) };
  });

  /* A library's panel is a shop rack: the series you read last along the front, and two rows behind
     with only their tops showing. As many go side by side as the panel has room for at a cover's shape. */
  const PANEL_GAP = 20;
  const PANEL_MIN = 130; // as in .cols
  const RACK_ROWS = [1, 0.955, 0.91]; // how large each row is, the front one first
  const MOST_ACROSS = 20; // three rows of the 60 covers a library comes with
  const RACK_TOP = 4;
  const RACK_FOOT = 9;
  const wallH = $derived(fanH + 36);
  const peek = $derived(Math.round(wallH * 0.135)); // how much shows of each row behind
  const rackH = $derived(wallH - RACK_TOP - RACK_FOOT - peek * (RACK_ROWS.length - 1));
  let colsW = $state(0);
  const across = $derived.by(() => {
    const row = Math.min(lib.collections.length, Math.max(1, Math.floor((colsW + PANEL_GAP) / (PANEL_MIN + PANEL_GAP))));
    const w = (colsW - PANEL_GAP * (row - 1)) / row - 8;
    return Math.min(MOST_ACROSS, Math.max(1, Math.round((w - 16) / (rackH / 1.52 + 10))));
  });

  const pages = new Map<number, HTMLImageElement>();
  const read = (id: number) => openReader(id, pages.get(id) ?? null, units.get(id)?.querySelector<HTMLImageElement>(".cover img"));
  const resume = () => hero && read(hero.id);

  // The book on top is ready to open before you reach for it, and the one under it next. Again when
  // you come back from reading, on the page you stopped on.
  const onTop = $derived(reader.id === null && hero ? [hero, pile[(at + 1) % pile.length]].map((c) => `${c.id}:${c.currentPage}`).join(" ") : "");
  $effect(() => {
    if (onTop) return readyLater([...new Set(onTop.split(" ").map((k) => parseInt(k)))]);
  });

  // Off the pile, with the page you're on kept; reading the book again brings it back. Taking off
  // the book on top leaves the next one on top.
  async function remove(c: ComicCard) {
    if (c.id === hero?.id && pile.length > 1) topId = pile[(at + 1) % pile.length].id;
    // Taken back, it's on top again.
    await undoable(`${printed(c.seriesName)} ${c.label} taken off`, () => api.hideFromReading(c.id), () => (topId = c.id));
  }
  const bookMenu = (e: MouseEvent, c: ComicCard) =>
    showMenu(e, [
      { label: "Resume", icon: "play", action: () => read(c.id) },
      { label: `All ${unitWord(c.isManga, 2)}`, icon: "arrowRight", action: () => nav.go({ name: "series", id: c.seriesId }) },
      "separator",
      { label: "Remove from Continue reading", icon: "close", action: () => remove(c) },
    ]);

  // How deep a book sits in the pile (0 = on top).
  const depth = (i: number, top = at) => (i - top + pile.length) % pile.length;

  /* ---- Layout. Sizes are shares of the book's height, so the pile looks the same at any window size. */
  const BEHIND = 3; // books you can see behind the top one; the rest wait hidden at the back
  const PEEK = 0.08; // how far each book behind rises straight up above the one in front
  const SHRINK = 0.05; // and how much smaller it is
  const LIFT = 1.3; // hovering spreads the pile by this much
  const COVER_RATIO = 1.54;
  const GAP = 4; // between a book's cover and its page
  const CAPTION = 58; // room under the pile for the arrows and counter

  let colW = $state(0);
  let colH = $state(0);
  // Each book's page shape (height / width), learned as the pages load.
  let ratios = $state<Record<number, number>>({});
  const ratioOf = (id: number) => ratios[id] ?? COVER_RATIO;

  const fit = $derived.by(() => {
    if (!colW || !colH || !hero) return null;
    const n = Math.min(pile.length - 1, BEHIND);
    const caption = pile.length > 1 ? CAPTION : 0;
    const wide = (h: number) => h / COVER_RATIO + GAP + h / ratioOf(hero.id);
    // Hovering lifts the pile into the space above the hero, so only the resting pile needs room here.
    let h = (colH - caption) / (1 + n * PEEK);
    if (wide(h) > colW) h *= colW / wide(h);
    const tall = h * (1 + n * PEEK);
    const w = wide(h);
    const left = (colW - w) / 2;
    const top = (colH - caption - tall) / 2 + tall - h;
    return { h, left, top, w, coverW: h / COVER_RATIO };
  });

  /* ---- Each book's place comes from its depth; CSS glides them between places. */
  let spread = $state(false);
  let flying = $state<number[]>([]);
  const units = new Map<number, HTMLElement>();
  const reg = (map: Map<number, HTMLElement>) => (el: HTMLElement, id: number) => {
    map.set(id, el);
    return { destroy: () => map.get(id) === el && map.delete(id) };
  };
  const regUnit = reg(units);
  const regPage = reg(pages as Map<number, HTMLElement>);

  // Books stand centered on the one on top, whatever the shape of their page.
  const unitLeft = (id: number) => (fit!.w - (fit!.coverW + GAP + fit!.h / ratioOf(id))) / 2;

  function place(d: number) {
    const h = fit!.h;
    const k = Math.min(d, BEHIND);
    const m = spread ? LIFT : 1;
    return {
      transform: `translateY(${-k * PEEK * h * m}px) scale(${1 - k * SHRINK})`,
      filter: `brightness(${1 - k * 0.2})`,
      opacity: d <= BEHIND ? 1 : 0,
      zIndex: 10 - k,
    };
  }

  let busy = false;
  let queued = 0;

  /** Bring the book `k` places back (k > 0) or the one `-k` from the back (k < 0) to the top. */
  async function flip(k: number) {
    const n = pile.length;
    if (n < 2 || !fit || k % n === 0) return;
    if (busy) return void (queued = k);
    busy = true;
    const from = at;
    const to = (((from + k) % n) + n) % n;
    // The books that go round: off the top and to the back (forward), or out from the back and on top.
    const moving = pile
      .map((c, i) => ({ c, a: depth(i, from), b: depth(i, to) }))
      .filter(({ a, b }) => (k > 0 ? b > a : b < a))
      .sort((x, y) => (k > 0 ? x.a - y.a : y.b - x.b));
    flying = moving.map((m) => m.c.id);
    topId = pile[to].id;
    await tick();
    const h = fit.h;
    // Slid straight out to the left, clear of the pile, before going to its new place.
    const out = { transform: `translate(${-h * 0.42}px, ${h * 0.04}px)`, filter: "brightness(1)", opacity: 1 };
    const [high, low] = [20, 10 - BEHIND - 1];
    const [lift, settle] = ["cubic-bezier(0.2, 0.7, 0.3, 1)", "cubic-bezier(0.45, 0, 0.1, 1)"];
    const runs = moving.map(({ c, a, b }, j) => {
      const el = units.get(c.id);
      if (!el) return Promise.resolve();
      const [p, q] = [place(a), place(b)];
      const frames =
        k > 0
          ? [
              { ...p, zIndex: high, easing: lift },
              { ...out, zIndex: high, offset: 0.4 },
              { ...out, zIndex: low, offset: 0.41, easing: settle },
              { ...q, zIndex: low },
            ]
          : [
              { ...p, opacity: 1, zIndex: low, easing: lift },
              { ...out, zIndex: low, offset: 0.4 },
              { ...out, zIndex: high, offset: 0.41, easing: settle },
              { ...q, zIndex: high },
            ];
      return el.animate(frames as Keyframe[], { duration: motionMs(680, 820), delay: motionMs(j * 80, j * 80), fill: "backwards" }).finished.catch(() => {});
    });
    await Promise.all(runs);
    flying = [];
    busy = false;
    if (queued) {
      const next = queued;
      queued = 0;
      flip(next);
    }
  }

  // The wheel over the pile flips through it; a flick is one book, however many wheel events it makes.
  let pileEl = $state<HTMLElement>();
  $effect(() => {
    const el = pileEl;
    if (!el) return;
    let sum = 0;
    let last = 0;
    const onwheel = (e: WheelEvent) => {
      e.preventDefault();
      sum += e.deltaY;
      const now = performance.now();
      if (Math.abs(sum) < 40 || now - last < 240) return;
      last = now;
      flip(sum > 0 ? 1 : -1);
      sum = 0;
    };
    el.addEventListener("wheel", onwheel, { passive: false });
    return () => el.removeEventListener("wheel", onwheel);
  });

  // ← and → flip the pile (once a collection's picked, they move between collections instead),
  // Enter resumes the book on top.
  function onkey(e: KeyboardEvent) {
    if (reader.id !== null || search.open || boxOpen() || e.defaultPrevented) return;
    if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    if ((e.target as HTMLElement)?.closest?.("input, textarea, select, [contenteditable]")) return;
    if (document.activeElement?.closest("[data-nav]")) return;
    if (bareEnter(e)) resume();
    else if (e.key === "ArrowRight") flip(1);
    else if (e.key === "ArrowLeft") flip(-1);
    else return;
    e.preventDefault();
  }

  /* ---- As AionComics starts, Home is drawn: the frames in two strokes each, the cover printed
     behind the book you're in, then the caption slapped on, the words, and the books dropped on the
     pile one at a time. Everything's in place underneath and can be pressed the whole time. */
  const START_WITHIN = 20_000; // after this Home isn't starting, only shown for the first time
  let screen = $state<HTMLElement>();
  const inking = untrack(() => !drawn && performance.now() < START_WITHIN && motionMs(1, 1) > 0);
  drawn = true;
  let inkedAt = 0;
  const ink = (el: Element | null | undefined, frames: Keyframe[], start: number, secs: number, easing = "cubic-bezier(.2,.7,0,1)") =>
    el?.animate(frames, {
      duration: motionMs(secs * 700, secs * 1000),
      delay: motionMs(start * 700, start * 1000) - (performance.now() - inkedAt),
      easing,
      fill: "backwards",
    });
  $effect(() => {
    if (!inking || !screen || inkedAt) return;
    inkedAt = performance.now();
    const panels = [...screen.querySelectorAll<HTMLElement>(".cols .col")];
    const box = screen.querySelector<HTMLElement>(".hero");
    let from = 0;
    const wipe = (el: Element | null, start = 0.42) => ink(el, [{ clipPath: "polygon(0 0, 0 0, 0 0)" }, { clipPath: "polygon(0 0, 240% 0, 0 240%)" }], start, 0.55, "cubic-bezier(.5,0,.4,1)");
    if (box) {
      const print = box.querySelector(".print");
      const paper = getComputedStyle(box).backgroundColor;
      drawFrame(box, 0, motionMs(420, 600));
      wipe(print);
      if (print) {
        // The paper under the picture is inked along with it: filled in first, it's a dark slab on a light page.
        const under = document.createElement("div");
        Object.assign(under.style, { position: "absolute", inset: "0", background: paper });
        print.before(under);
        const bare = { backgroundColor: "transparent" };
        box.animate([bare, bare], { duration: motionMs(680, 970) });
        wipe(under)?.finished.then(() => under.remove(), () => under.remove());
      }
      ink(box.querySelector(".when"), [{ opacity: 0, transform: "scale(1.7) rotate(-7deg)" }, { opacity: 1, offset: 0.3 }, { transform: "none" }], 0.62, 0.2, "cubic-bezier(.5,0,.8,.6)");
      ink(box.querySelector(".text"), [{ opacity: 0, transform: "translateX(-26px)" }, { opacity: 1, transform: "none" }], 0.7, 0.45);
      from = 0.28;
    }
    panels.forEach((p, i) => {
      const at = from + Math.min(i, 9) * 0.09;
      drawFrame(p, motionMs(at * 700, at * 1000), motionMs(290, 420));
      ink(p.querySelector(".caption"), [{ clipPath: "inset(0 100% 0 0)" }, { clipPath: "inset(0 0 0 0)" }], at + 0.24, 0.28);
      wipe(p.querySelector(".rack"), at + 0.3);
      ink(p.querySelector(".fan"), [{ opacity: 0, transform: "translateY(46px)" }, { opacity: 1, offset: 0.4 }, { transform: "none" }], at + 0.34, 0.42, "cubic-bezier(.3,1.35,.5,1)");
      ink(p.parentElement?.querySelector(":scope > :is(.add, .shelf-tools)"), [{ opacity: 0 }, { opacity: 1 }], at + 0.5, 0.3);
      ink(p.querySelector(".why"), [{ opacity: 0 }, { opacity: 1 }], at + 0.4, 0.3);
    });
  });
  // The pile is measured a moment after the rest, and the page behind each cover comes with it.
  let piled = false;
  $effect(() => {
    if (!inking || !fit || piled) return;
    piled = true;
    untrack(() => {
      const seen = Math.min(pile.length - 1, BEHIND);
      const books = [...(screen?.querySelectorAll<HTMLElement>(".pile .unit") ?? [])];
      books.forEach((book, i) => {
        const d = depth(i);
        if (d > seen) return;
        const [start, dy] = [0.78 + (seen - d) * 0.09, -150];
        ink(book, [{ opacity: 0, translate: `0 ${dy}px`, rotate: `${d % 2 ? 3 : -3}deg` }, { opacity: 1, offset: 0.35 }, { translate: "0 0", rotate: "0deg" }], start, 0.34, "cubic-bezier(.4,0,.5,1)");
      });
      ink(screen?.querySelector(".turns"), [{ opacity: 0 }, { opacity: 1 }], 1.25, 0.25);
    });
  });

  // The first time there's a pile, the top book lifts once to show there's more behind it.
  $effect(() => {
    if (pile.length < 2 || !fit) return;
    let seen = true;
    try {
      seen = localStorage.getItem("aion.pileHint") === "1";
    } catch {}
    if (seen || !motionMs(1, 1)) return;
    const id = untrack(() => hero.id);
    const h = untrack(() => fit.h);
    const t = setTimeout(() => {
      try {
        localStorage.setItem("aion.pileHint", "1");
      } catch {}
      units.get(id)?.animate(
        [
          { transform: "none" },
          { transform: `translate(${-h * 0.12}px, ${h * 0.03}px)`, offset: 0.4 },
          { transform: "none" },
        ],
        { duration: motionMs(1300, 1600), easing: "cubic-bezier(0.4, 0, 0.2, 1)", composite: "add" },
      );
    }, 1000);
    return () => clearTimeout(t);
  });
</script>

<svelte:window onkeydown={onkey} bind:innerHeight={winH} bind:innerWidth={winW} />

{#if data}
  <!-- The first screen: the book you're in, with your library along the bottom. -->
  <div class="screen" class:solo={!hero} bind:this={screen}>
    <!-- The book you're in tints the top of Home in its cover's color. -->
    {#if hero}
      <!-- A splash panel: the book you're in, over its cover printed in one ink. -->
      <section class="hero" class:inked={look.backdrop} style:height={viewport.narrow ? undefined : `${heroH}px`}>
        {#if look.backdrop}
          {#key hero.id}
            <div class="print" transition:fade={{ duration: motionMs(300, 600) }}>
              <InkPrint id={hero.id} hue={heroHue} at={40} />
            </div>
          {/key}
        {/if}
        <div class="caption when">{ago(hero.lastReadAt)}</div>
        {#key hero.id}
          <div class="text" style:--s={scale} bind:clientWidth={textW} in:fly={{ y: 10, duration: motionMs(200, 420) }}>
            <BlockTitle text={printed(hero.seriesName)} width={wordsW} height={246 * scale} />
            <div class="vol" title={sub ? `${hero.label} — ${sub}` : hero.label}>{hero.label}{#if sub}&ensp;&mdash;&ensp;{sub}{/if}</div>
            <dl class="credits" class:waiting={!shown} style:width="{wordsW}px" style:--name="{nameSize}px">
              {#each shown?.credits ?? [] as c}
                <dt>{c.role}</dt>
                <Names role={c.role} names={c.names} size={nameSize} line={wordsW} />
              {/each}
            </dl>
            <div class="where" style:width="{wordsW}px" style:--fit={pageLine.fit}>
              <span class="page">Page {hero.currentPage + 1}</span>
              {#if hero.numPages}<span class="of">of {hero.numPages}</span>{/if}
              <span class="left">{pageLine.left ? timeLeft : ""}</span>
            </div>
            {#if marks}
              <svg class="marks" viewBox="0 0 {wordsW} 30" width={wordsW} preserveAspectRatio="none" aria-hidden="true">
                <path d={marks.rest} opacity="0.31" />
                <path d={marks.read} />
              </svg>
            {/if}
            <div class="actions">
              <button class="btn play" data-ready={hero.id} onclick={resume}><Icon name="play" size={14} />Resume</button>
              <button
                class="ico"
                title="All {unitWord(hero.isManga, 2)}"
                aria-label="All {unitWord(hero.isManga, 2)}"
                onclick={() => nav.go({ name: "series", id: hero.seriesId })}
              >
                <Icon name="strip" size={18} />
              </button>
              <button class="ico pc-only" title="Remove from Continue reading" aria-label="Remove from Continue reading" onclick={() => remove(hero)}>
                <Icon name="close" size={16} />
              </button>
            </div>
          </div>
        {/key}

        <div class="stage" bind:clientWidth={colW} bind:clientHeight={colH}>
          {#if fit}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              class="pile"
              bind:this={pileEl}
              style:left="{fit.left}px"
              style:top="{fit.top}px"
              style:height="{fit.h}px"
              onpointerenter={() => (spread = true)}
              onpointerleave={() => (spread = false)}
            >
              {#each pile as c, i (c.id)}
                {@const d = depth(i)}
                {@const p = place(d)}
                <button
                  class="unit"
                  class:flying={flying.includes(c.id)}
                  class:top={d === 0}
                  use:regUnit={c.id}
                  data-ready={c.id}
                  title={d === 0 ? "Resume" : `${printed(c.seriesName)} ${c.label}`}
                  aria-label={d === 0 ? `Resume ${printed(c.seriesName)} ${c.label}` : `${printed(c.seriesName)} ${c.label}`}
                  tabindex={d <= BEHIND ? 0 : -1}
                  style:left="{unitLeft(c.id)}px"
                  style:transform={p.transform}
                  style:filter={p.filter}
                  style:opacity={p.opacity}
                  style:z-index={p.zIndex}
                  style:pointer-events={p.opacity ? undefined : "none"}
                  onclick={() => (d === 0 ? resume() : flip(d))}
                  oncontextmenu={(e) => bookMenu(e, c)}
                >
                  <Cover id={c.id} ratio={COVER_RATIO} width={fit.coverW} eager={d <= BEHIND} />
                  <div class="leaf" style:width="{fit.h / ratioOf(c.id)}px">
                    {#if d <= BEHIND + 1 || flying.includes(c.id)}
                      <img
                        use:regPage={c.id}
                        src={resumeUrl(c.id, c.currentPage)}
                        alt=""
                        decoding="async"
                        draggable="false"
                        onload={(e) => {
                          const im = e.currentTarget as HTMLImageElement;
                          if (im.naturalWidth) ratios[c.id] = im.naturalHeight / im.naturalWidth;
                        }}
                      />
                    {/if}
                  </div>
                </button>
              {/each}
            </div>

            {#if pile.length > 1}
              <!-- Under the book: arrows to turn to the next, and where you are in the pile. -->
              <div class="turns" style:left="{fit.left + fit.w / 2}px" style:top="{fit.top + fit.h + 14}px">
                <button class="ico" title="Previous book" aria-label="Previous book" onclick={() => flip(-1)}><Icon name="arrowLeft" size={22} /></button>
                <span class="count fine">{at + 1} of {pile.length}</span>
                <button class="ico" title="Next book" aria-label="Next book" onclick={() => flip(1)}><Icon name="arrowRight" size={22} /></button>
              </div>
            {/if}
          {/if}
        </div>
        <Dark />
        <ShopSign />
      </section>
    {:else if away.now || away.back}
      <div class="porch"><ShopSign /></div>
    {/if}

    {#if lib.collections.length}
      <!-- The library as a tier of panels, each collection's name and counts in a caption box. -->
      <section class="library racks" aria-label="Library">
        <div class="cols" bind:clientWidth={colsW}>
          {#each lib.collections as c, i (c.id)}
            <div class="slot" role="group" oncontextmenu={(e) => libraryMenu(e, c, false)}>
              <button class="col" data-nav data-panel="c{c.id}" title={c.name} onclick={(e) => (growFrom(e.currentTarget, `c${c.id}`), nav.root({ name: "collection", id: c.id }))}>
                <div class="caption">
                  <span class="named">{c.name}</span><span class="fine">{c.seriesCount.toLocaleString()} series · {c.comicCount.toLocaleString()}</span>
                </div>
                <div class="rack" class:tight={wallH < 170} style:height="{wallH}px" style:--across={across}>
                  {#each RACK_ROWS as size, row}
                    <div class="row" style:--size={size} style:top="{RACK_TOP + peek * (RACK_ROWS.length - 1 - row)}px" style:height="{rackH * size}px">
                      {#each c.covers.slice(row * across, (row + 1) * across) as id (id)}<Cover {id} eager />{/each}
                    </div>
                  {/each}
                </div>
                <Dark at={0.95 + Math.min(i, 9) * 0.16} />
              </button>
              <button class="ico add pc-only" title="Add a series to {c.name}" aria-label="Add a series to {c.name}" onclick={(e) => addMenu(e, { collection: c.id, title: c.name })}>
                <Icon name="plus" size={16} />
              </button>
            </div>
          {/each}
        </div>
      </section>
    {/if}

    {#if shelves.length}
      <!-- Series waiting on your shelves, picked from what you read and rated. Each says why. -->
      <section class="library shelves" aria-label="From your shelves">
        <div class="shelf-h">
          <h2>From your shelves</h2>
          <span class="fine">Not started yet, picked from what you have read and rated</span>
        </div>
        <div class="cols">
          {#each shelves as s, i (s.seriesId)}
            <div class="slot" role="group">
              <button class="col" data-nav data-panel="s{s.seriesId}" title={printed(s.name)} onclick={(e) => (growFrom(e.currentTarget, `s${s.seriesId}`), nav.go({ name: "series", id: s.seriesId }))}>
                <div class="caption">
                  <span class="named">{printed(s.name)}</span><span class="fine">{s.books} {unitWord(s.isManga, s.books)}</span>
                </div>
                <div class="fan" style:height="{fanH}px">
                  {#each s.covers as id (id)}<Cover {id} width={Math.round(fanH * 0.65)} pages={null} />{/each}
                </div>
                <div class="why">
                  <svg width="12" height="12" viewBox="0 0 24 24" aria-hidden="true"><path d={s.loved ? STAR : OPEN_BOOK} /></svg>
                  <span>{s.character ? "More " : ""}{s.who} · you {s.loved ? "loved" : "read"} {printed(s.because)}</span>
                </div>
                <Dark at={1.25 + Math.min(i, 9) * 0.16} />
              </button>
              <div class="shelf-tools">
                <button class="ico" title="Want to read" aria-label="Put {printed(s.name)} on Want to read" onclick={() => want({ series: s.seriesId }, true, printed(s.name))}>
                  <Icon name="plus" size={16} />
                </button>
                <button class="ico" title="Not interested" aria-label="Not interested in {printed(s.name)}" onclick={() => notInterested(s)}>
                  <Icon name="close" size={15} />
                </button>
              </div>
            </div>
          {/each}
        </div>
      </section>
    {/if}
  </div>

  {#if empty && noBooks}
    <div class="start">
      <h1>No comics yet</h1>
      {#if addHere}
        <p>Add some here, or drag files and folders anywhere in this window.</p>
        <div class="ways pc-only">
          <button class="btn" onclick={(e) => addMenu(e, addHere)}><Icon name="plus" size={16} />Add comics</button>
          <button class="link" onclick={() => (adding.newLibrary = true)}>New library</button>
        </div>
      {:else}
        <p>Open a library above and press + to add a series to it.</p>
      {/if}
    </div>
  {:else if empty}
    <p class="empty">Nothing in progress yet. Open something from your library and it will wait for you here.</p>
  {/if}
{/if}

<style>
  /* The hero takes what one row of libraries leaves of the window (its height is worked out above),
     and what's in it gives way as that gets short (see below). */
  .screen {
    position: relative;
    isolation: isolate;
    container-type: inline-size;
    display: flex;
    flex-direction: column;
  }
  .screen.solo {
    padding-top: max(76px, 14vh);
  }
  /* With nothing in progress, room for the closed sign to hang over the library. */
  .porch {
    position: relative;
    container-type: inline-size;
    height: 340px;
  }
  /* The splash panel: inked frame, the cover printed behind, when you last read in a caption box
     on its corner. */
  .hero {
    flex: none;
    /* What's inside sizes itself to this panel's height. */
    container-type: size;
    position: relative;
    display: grid;
    grid-template-columns: minmax(380px, 5fr) 7fr;
    grid-template-rows: minmax(0, 1fr);
    gap: 48px;
    margin: 76px var(--pad) 20px;
    padding: 40px 48px 16px;
    border: 4px solid var(--panel-line);
    background: var(--raised);
    align-items: center;
  }
  /* With little width (a small window, or the side panel taking some), the book gets an even share. */
  @container (max-width: 900px) {
    .hero {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
      gap: 24px;
      padding: 40px 28px 16px;
    }
  }
  .print {
    position: absolute;
    inset: 0;
  }
  /* Over the whole pile, and a book on its way round it. */
  .hero > :global(.dark) {
    z-index: 24;
  }
  .hero > :global(.door) {
    z-index: 25;
  }
  .hero > .when {
    position: absolute;
    left: -4px;
    top: -4px;
    z-index: 2;
  }
  .library {
    flex: none;
    padding: 0 var(--pad) 30px;
  }
  .text {
    position: relative;
    grid-column: 1;
    grid-row: 1;
    min-width: 0;
  }
  .vol {
    margin-top: calc(20px * var(--s));
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: clamp(14px, calc(20px * var(--s)), 24px);
    line-height: 1.3;
    color: var(--text-2);
    letter-spacing: -0.01em;
  }
  /* Who made it: what they did, small, and their name in the title's letters. */
  .credits {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: calc(5px * var(--s)) 16px;
    align-items: baseline;
    margin: calc(14px * var(--s)) 0 0;
  }
  /* Their room is kept while they're looked up. */
  .credits.waiting {
    height: calc(var(--name) * 2 + 5px * var(--s));
  }
  .credits dt {
    font-size: clamp(12px, calc(13px * var(--s)), 16px);
    line-height: 1;
    color: var(--text-2);
  }
  /* How far along: the page in large numbers, the time the rest should take, and a mark a page. */
  .where {
    margin-top: calc(24px * var(--s));
    display: flex;
    align-items: baseline;
    gap: calc(16px * var(--s));
    line-height: 0.74;
    white-space: nowrap;
  }
  .page {
    font-family: var(--display);
    font-size: calc(86px * var(--s) * var(--fit));
  }
  .of {
    font-family: var(--display);
    font-size: max(18px, calc(34px * var(--s)));
    color: var(--text-2);
  }
  .left {
    margin-left: auto;
    font-size: clamp(12px, calc(14px * var(--s)), 17px);
    line-height: 1;
    color: var(--text-2);
  }
  .marks {
    display: block;
    height: calc(30px * var(--s));
    margin-top: calc(12px * var(--s));
    fill: var(--text);
  }
  .actions {
    margin-top: calc(20px * var(--s));
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .play {
    display: inline-flex;
    align-items: center;
    gap: 9px;
  }
  /* A short panel lets the extras go, the least needed first. */
  @container (max-height: 430px) {
    .credits {
      display: none;
    }
  }
  @container (max-height: 300px) {
    .vol {
      display: none;
    }
  }

  .stage {
    grid-column: 2;
    grid-row: 1;
    position: relative;
    height: 100%;
    min-height: 0;
  }
  .pile {
    position: absolute;
  }
  /* One book: its cover with the page you're on beside it. Behind ones rise straight up, centered,
     each a little smaller from the top down, so the whole of each rise shows. */
  .unit {
    position: absolute;
    top: 0;
    height: 100%;
    display: flex;
    gap: 4px;
    transform-origin: top center;
    transition:
      transform var(--long) var(--ease),
      filter var(--long) var(--ease),
      opacity var(--long) var(--ease);
  }
  .unit.flying {
    transition: none;
  }
  .unit > :global(.cover),
  .leaf {
    box-shadow: var(--shadow-cover);
  }
  .leaf {
    height: 100%;
    flex: none;
    overflow: hidden;
    background: var(--raised);
  }
  .leaf img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: top;
  }
  .unit.top .leaf img {
    object-fit: contain;
  }
  .unit.top:hover {
    translate: 0 -4px;
  }
  .turns {
    position: absolute;
    translate: -50% 0;
    display: flex;
    align-items: center;
    gap: 14px;
    z-index: 11;
  }
  .turns .ico {
    color: var(--text);
    opacity: 0.75;
  }
  .turns .ico:hover {
    opacity: 1;
  }
  .count {
    color: var(--text-2);
    white-space: nowrap;
  }

  /* Every panel the same width, on every row. */
  .cols {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(130px, 1fr));
    gap: 20px;
  }
  .slot {
    container-type: inline-size;
    position: relative;
    display: flex;
    min-width: 0;
  }
  /* A narrow panel has room for its name but not its counts. */
  @container (max-width: 235px) {
    .caption .fine {
      display: none;
    }
  }
  /* At the end of the panel's caption box. */
  .slot > .add {
    position: absolute;
    right: 6px;
    top: 4px;
    z-index: 3;
  }
  .racks .col > .caption {
    padding-right: 44px;
  }
  :global(html.remote) .racks .col > .caption {
    padding-right: 14px;
  }
  @container (max-width: 265px) {
    .racks .caption .fine {
      display: none;
    }
  }
  /* As a flex box, the slot kept the height of the rack before when the window changed size. */
  .racks .slot {
    display: block;
  }
  .racks .col {
    width: 100%;
    padding: 36px 0 0;
  }
  .rack {
    --pad: 13px;
    --gap: 10px;
    position: relative;
    overflow: hidden;
    /* Its rows overlap among themselves only. */
    isolation: isolate;
    background: linear-gradient(color-mix(in srgb, var(--raised) 86%, var(--ink)), var(--raised));
  }
  .rack.tight {
    --pad: 8px;
    --gap: 5px;
  }
  .row {
    position: absolute;
    left: var(--pad);
    right: var(--pad);
    display: grid;
    grid-template: minmax(0, 1fr) / repeat(var(--across), minmax(0, 1fr));
    gap: var(--gap);
  }
  .row :global(.cover) {
    width: calc(100% * var(--size));
    height: 100%;
    justify-self: center;
    box-shadow:
      0 0 0 1px rgb(0 0 0 / 0.6),
      0 -4px 12px rgb(0 0 0 / 0.5);
    transition:
      transform var(--long) var(--ease),
      filter var(--long) var(--ease);
  }
  /* A title is mostly at the top: what doesn't fit goes from the bottom. */
  .row :global(img) {
    object-position: 50% 0;
  }
  .row:nth-child(1) :global(.cover) {
    z-index: 3;
  }
  .row:nth-child(2) :global(.cover) {
    z-index: 2;
    filter: brightness(0.88);
  }
  .row:nth-child(3) :global(.cover) {
    z-index: 1;
    filter: brightness(0.76);
  }
  /* Pointed at, more shows of the rows behind. */
  .col:is(:hover, :focus-visible) .row:nth-child(1) :global(.cover) {
    transform: translateY(7px);
  }
  .col:is(:hover, :focus-visible) .row:nth-child(2) :global(.cover) {
    filter: brightness(1);
  }
  .col:is(:hover, :focus-visible) .row:nth-child(3) :global(.cover) {
    transform: translateY(-3px);
    filter: brightness(0.95);
  }
  .col {
    position: relative;
    display: block;
    flex: 1;
    min-width: 0;
    padding: 52px 0 20px;
    border: 4px solid var(--panel-line);
    background: var(--raised);
  }
  /* The panel's whole width, so every box is one length: the name, and its counts at the far end. */
  .col > .caption {
    position: absolute;
    left: -4px;
    right: -4px;
    top: -4px;
    z-index: 2;
    width: auto;
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
  }
  .caption .named {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .caption .fine {
    flex: none;
    font-size: 12px;
    letter-spacing: 0;
    text-transform: none;
    color: var(--caption-gray);
    vertical-align: 3px;
  }
  /* Covers leaning out stop at the panel's frame, as art does in a comic. Above and below, they've
     room to rise and lean. */
  .fan {
    position: relative;
    clip-path: inset(-40px 0 -20px 0);
  }
  .fan :global(.cover) {
    position: absolute;
    bottom: 0;
    left: 50%;
    /* In a narrow panel, room left for the two leaning out from behind. */
    max-width: 58cqw;
    box-shadow: var(--shadow-cover-up);
    transform-origin: bottom center;
    transition:
      transform var(--long) var(--ease),
      filter var(--long) var(--ease);
  }
  /* The first book in front; the two behind lean out from under it. */
  .fan :global(.cover:nth-child(1)) {
    transform: translateX(-50%);
    z-index: 1;
  }
  .fan :global(.cover:nth-child(2)) {
    transform: translateX(-80%) rotate(-6deg) scale(0.88);
    filter: brightness(0.55);
  }
  .fan :global(.cover:nth-child(3)) {
    transform: translateX(-20%) rotate(6deg) scale(0.88);
    filter: brightness(0.55);
  }
  .col:hover .fan :global(.cover:nth-child(1)) {
    transform: translateX(-50%) translateY(-6px);
  }
  .col:hover .fan :global(.cover:nth-child(2)) {
    transform: translateX(-96%) rotate(-10deg) scale(0.88);
    filter: brightness(0.8);
  }
  .col:hover .fan :global(.cover:nth-child(3)) {
    transform: translateX(-4%) rotate(10deg) scale(0.88);
    filter: brightness(0.8);
  }
  .shelves {
    padding-top: 14px;
  }
  .shelf-h {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 6px 14px;
    margin: 6px 0 18px;
  }
  .shelf-h h2 {
    margin: 0;
    font: 400 var(--t-sec)/1 var(--display);
    letter-spacing: 0.03em;
    text-transform: uppercase;
  }
  .shelf-h .fine {
    color: var(--text-3);
  }
  .shelves .col {
    display: flex;
    flex-direction: column;
    padding-bottom: 0;
  }
  /* Why it's here, along the panel's foot, as tall as its words need. Panels in a row match the
     tallest. */
  .why {
    position: relative;
    z-index: 2;
    flex: 1 0 auto;
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: 50px;
    margin-top: 12px;
    padding: 9px 76px 9px 14px;
    background: var(--bg);
    box-shadow: 0 -1px 0 var(--line);
    color: var(--text-2);
    font-size: 12px;
    line-height: 1.35;
    text-align: left;
  }
  .why span {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .why svg {
    flex: none;
    fill: currentColor;
  }
  /* In a narrow panel the words take the whole width, with the buttons on a line below them. */
  @container (max-width: 235px) {
    .why {
      align-items: flex-start;
      padding: 9px 12px 40px;
    }
    .why svg {
      margin-top: 2px;
    }
  }
  /* Want to read and Not interested, at the end of the panel's foot. */
  .shelf-tools {
    position: absolute;
    right: 6px;
    bottom: 4px;
    z-index: 3;
    display: flex;
    gap: 0;
  }
  .shelf-tools .ico {
    width: 30px;
    height: 30px;
  }
  .empty {
    padding: 160px var(--pad) 0;
  }
  .start {
    padding: 14vh var(--pad) 0;
    max-width: 640px;
  }
  .start h1 {
    font-family: var(--display);
    font-weight: 400;
    font-size: var(--t-page);
    line-height: 0.92;
    letter-spacing: 0.01em;
  }
  .start p {
    margin: 22px 0 30px;
    color: var(--text-2);
    font-size: var(--u-read);
  }
  .ways {
    display: flex;
    align-items: center;
    gap: 22px;
  }
  .ways .btn {
    display: inline-flex;
    align-items: center;
    gap: 10px;
  }
  /* A phone, or a tablet held upright (the same rule as UPRIGHT_TABLET in SidePanel.svelte): the
     book's name across the panel's whole width, and the pile under it with room of its own, about
     as tall as the screen is wide, instead of what's left of a screen-high panel. The panel grows to
     hold both, so it sizes by its width only. */
  @media (max-width: 700px), (max-width: 1100px) and (orientation: portrait) and (pointer: coarse) {
    .hero {
      container-type: inline-size;
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: auto auto;
      gap: 20px;
      padding: 50px 18px 8px;
      margin-top: 64px;
    }
    .stage {
      grid-column: 1;
      grid-row: 2;
      height: clamp(300px, 100vw, 560px);
    }
  }
</style>
