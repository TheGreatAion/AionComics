<script lang="ts">
  import { tick, untrack } from "svelte";
  import { STAR_WORDS, api, coverUrl, duration, remote, storyTitle, type BookStats, type BookTrouble, type ComicCard, type GuidedSpot, type Panel, type SeriesEnd as SeriesEndInfo } from "$lib/api";
  import Icon, { type IconName } from "$lib/components/Icon.svelte";
  import WindowControls from "$lib/components/WindowControls.svelte";
  import { viewport } from "$lib/components/SidePanel.svelte";
  import Wash from "$lib/components/Wash.svelte";
  import Stars from "$lib/components/Stars.svelte";
  import { motionMs } from "$lib/look.svelte";
  import { CLOSE_EASE, closeMs, drop, fadeMs, fly, flightMs, hold, setDown, visible, type Held } from "$lib/flight";
  import { lib, menu, reader, sheets, showMenu } from "$lib/state.svelte";
  import { ACTIONS, chapterName, keysFor, menuItems } from "./actions";
  import { Ctl, FIT_LABEL, type Step } from "./ctl.svelte";
  import { live } from "./live.svelte";
  import { reportUp } from "$lib/report/report.svelte";
  import GuidedView from "./GuidedView.svelte";
  import { chord, loadOverrides, pretty } from "./keys";
  import Lazy from "$lib/components/Lazy.svelte";
  import PageView from "./PageView.svelte";
  import { forget, panelsOf, peek } from "./panelCache";
  import { pageFilter, prefs } from "./prefs.svelte";
  import ScrollView from "./ScrollView.svelte";
  import Hints from "./Hints.svelte";
  import Ticks from "./Ticks.svelte";
  import { printed } from "$lib/titles";

  import { fade } from "svelte/transition";
  import { askDrive, away } from "$lib/away.svelte";
  import Cliffhanger from "./Cliffhanger.svelte";
  import SeriesEnd from "$lib/components/SeriesEnd.svelte";
  import { openBook } from "$lib/opening";
  import { readyLater } from "$lib/ready";

  const loadFlow = () => import("./Flow.svelte");
  const loadBookmarks = () => import("./Bookmarks.svelte");
  const loadOptions = () => import("./Options.svelte");
  const loadExtract = () => import("./Extract.svelte");
  const loadShortcuts = () => import("./Shortcuts.svelte");
  const loadPanelEditor = () => import("./PanelEditor.svelte");

  let { id, onclose, onopen }: { id: number; onclose: () => void; onopen: (id: number) => void } = $props();

  const c = new Ctl({
    open: (n) => step(n),
    close: () => close(),
    // G (Go to page) puts you in the page box in the toolbar.
    focusPage: () => {
      wake();
      tick().then(() => pageBox?.focus());
    },
  });
  live.c = c;
  $effect(() => () => {
    if (live.c === c) live.c = null;
  });
  let overrides = $state(loadOverrides());
  let pageImg = $state<HTMLImageElement>();
  let chrome = $state(true);
  let hideTimer: ReturnType<typeof setTimeout> | undefined;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let clock = $state(new Date());
  /** Bumped after panel edits so Guided View refetches. */
  let panelsRev = $state(0);

  // The cover (or page) the reader grew out of. It flies in onto the first page and back out on close.
  // (Not into continuous scroll, which has no one page to land on; see the load below.)
  let arriving = $state(!!reader.from && visible(reader.from.getBoundingClientRect()));
  let leaving = $state(false);
  // The cover stays lit where it is while the library dims, until its book is ready to open.
  let lit = untrack(() => (arriving && reader.cover ? hold(reader.cover, 1500) : null));
  function unlit() {
    if (!lit) return;
    clearTimeout(lit.timer);
    lit.clone.remove();
    lit = null;
  }
  $effect(() => unlit);
  // No page to land on after all (it scrolls, or was slow): it fades.
  $effect(() => {
    if (arriving || !lit) return;
    drop(lit);
    lit = null;
  });
  let leaveMs = $state(0);

  // Never leave a blank screen: if the first page is slow, skip the flight and bring the controls back.
  $effect(() => {
    if (!arriving) return;
    const t = setTimeout(() => (arriving = false), 1500);
    return () => clearTimeout(t);
  });

  // The next book, picked on the end card: its cover steps forward onto the page it opens on, while
  // the book you finished slides away. The cover waits in place until that page is ready.
  let stepping = $state.raw<Held | null>(null);
  let endCard = $state<HTMLElement>();
  function step(to: number) {
    if (stepping) return;
    stepping = c.endCard ? hold(endCard?.querySelector<HTMLImageElement>(".next img"), 1500) : null;
    if (stepping) {
      arriving = true;
      slideAway(endCard?.querySelector<HTMLElement>(".finished"));
    }
    onopen(to);
  }
  // A copy of it, since the end card itself is gone as soon as the next book opens.
  function slideAway(el: HTMLElement | null | undefined) {
    if (!el) return;
    const r = el.getBoundingClientRect();
    const copy = el.cloneNode(true) as HTMLElement;
    copy.inert = true;
    const stamp = copy.querySelector<HTMLElement>(".stamp");
    if (stamp) stamp.style.animation = "none";
    Object.assign(copy.style, { position: "fixed", left: `${r.left}px`, top: `${r.top}px`, width: `${r.width}px`, zIndex: "299" });
    el.closest(".reader")!.appendChild(copy);
    copy.animate([{ opacity: 1 }, { opacity: 0, transform: "translateX(-140px)" }], { duration: motionMs(270, 460), easing: "cubic-bezier(.4,0,.6,1)", fill: "forwards" }).onfinish = () => copy.remove();
  }
  // The page never came (it scrolls, wouldn't open, or was slow): the cover fades.
  $effect(() => {
    if (arriving || !stepping) return;
    drop(stepping);
    stepping = null;
  });

  // A book that won't open: what's wrong with it, in words, and where to go from there.
  let trouble = $state<BookTrouble | null>(null);
  let attempt = $state(0);
  const WRONG = {
    drive: "The drive or folder your comics are on isn't connected right now.",
    missing: "The file isn't where it was. It may have been moved or deleted.",
    damaged: "The file is damaged, or isn't a comic AionComics can read.",
  };

  // The comics drive is away: the book is held on a cliffhanger (see Cliffhanger) until it's back,
  // then opened under it.
  let cliff = $state(false);
  /** A page on screen wouldn't load, which may be the drive going. */
  let pageLost = $state(false);
  $effect(() => {
    void c.page;
    void c.id;
    pageLost = false;
  });
  function onerrorcapture(e: Event) {
    const page = (e.target as HTMLElement).closest?.("img[data-page]") as HTMLElement | null;
    if (!page || !c.shown.includes(Number(page.dataset.page)) || c.info?.external) return;
    pageLost = true;
    askDrive();
  }
  $effect(() => {
    if (!away.now || cliff || id < 0) return;
    if (!pageLost && !c.error) return;
    untrack(() => {
      flush();
      flushSpot();
      arriving = false;
      if (c.fullscreen) c.setFullscreen(false);
      c.info = null;
      cliff = true;
    });
  });
  let heldBack = false;
  $effect(() => {
    if (!cliff) return;
    if (away.now) return void (heldBack = true);
    if (!heldBack) return;
    heldBack = false;
    untrack(() => attempt++);
  });

  $effect(() => {
    const book = id;
    void attempt;
    c.error = null;
    trouble = null;
    if (book > 0 && untrack(() => away.now)) {
      c.info = null;
      arriving = false;
      cliff = true;
      return;
    }
    c.steps = null;
    c.overlay = null;
    c.rotation = 0;
    let opened = false;
    api
      .openComic(book)
      .then((r) => {
        if (book !== id) {
          api.closeComic(book).catch(() => {});
          return;
        }
        opened = true;
        c.load(r);
        if (c.mode === "scroll") arriving = false;
      })
      .catch((e) => {
        if (book !== id) return;
        // The last book's pages are gone: keys mustn't go on turning them out of sight.
        if (pending) flush();
        c.info = null;
        c.error = String(e);
        arriving = false;
        api.bookTrouble(book).then((t) => {
          if (book !== id) return;
          trouble = t;
          if (t.kind === "drive") askDrive();
        }, () => {});
      });
    return () => {
      if (opened) api.closeComic(book).catch(() => {});
    };
  });

  // Guided View stops for the page or spread on screen. The pages either side are asked for as
  // soon as this one is in, so a turn lands on its panel at once; the rest of the book is worked
  // out behind that.
  /** How long a page on its way to a panel stays dimmed, waiting for its panels, before it's shown whole. */
  const HOLD_MS = 450;
  $effect(() => {
    void panelsRev;
    if (!c.info || c.mode !== "guided") return;
    const [book, pages, rtl, count] = [c.id, c.shown, c.rtl, c.count];
    const key = pages.join("-");
    const here = () => book === c.id && key === c.shown.join("-") && c.mode === "guided";
    const land = (lists: Panel[][]) => {
      const steps: Step[] = [];
      lists.forEach((list, k) => {
        if (list.length) for (const panel of list) steps.push({ page: pages[k], panel });
        // In a spread, a page with no panels (splash art) still gets a stop of its own.
        else if (pages.length > 1) steps.push({ page: pages[k], panel: null });
      });
      c.steps = steps;
      const at = c.zoomAt;
      const back = c.resume;
      const stop = back && c.page === c.openedAt ? c.stopOf(back) : -1;
      c.resume = null;
      if (at || stop >= 0 || c.landOnLast || steps.length < 2 || !motionMs(1, 1)) c.apart = false;
      if (at && pages.includes(at.page)) {
        c.step = c.stopAt(at.page, at.x, at.y);
        c.part = 0;
      } else if (back && stop >= 0) {
        c.step = stop;
        c.part = back.part;
      } else if (c.landOnLast) c.step = steps.length - 1;
      // (With the page still to come apart, Guided View goes there itself.)
      else if (!prefs.guidedOverview && steps.length && c.step < 0 && !c.apart) c.step = 0;
      c.zoomAt = null;
      c.landOnLast = false;
      c.holding = false;
      // The pages a turn either way would show, then the rest of the book from the next page on,
      // in the background (after, so the two never work on the same page at once).
      const [first, last] = [pages[0], pages[pages.length - 1]];
      const near = [last + 1, last + 2, first - 1, first - 2].slice(0, pages.length > 1 ? 4 : 3).filter((p) => p >= 0 && p < count);
      Promise.allSettled(near.map((p) => panelsOf(book, p, rtl))).then(() => {
        if (here()) api.panelsAhead(book, last + 1, rtl).catch(() => {});
      });
    };
    const ready = pages.map((p) => peek(book, p, rtl));
    if (ready.every((list) => list)) {
      // Already here: no wait, so the page comes in on its panel.
      untrack(() => land(ready as Panel[][]));
      return;
    }
    let timer: ReturnType<typeof setTimeout> | undefined;
    untrack(() => {
      c.steps = null;
      c.holding = (!prefs.guidedOverview && !c.apart) || c.landOnLast || !!c.zoomAt || !!c.resume;
      if (c.holding) timer = setTimeout(() => (c.holding = false), HOLD_MS);
    });
    Promise.all(pages.map((p) => panelsOf(book, p, rtl).catch(() => [] as Panel[]))).then((lists) => {
      clearTimeout(timer);
      if (here()) land(lists);
    });
    return () => {
      clearTimeout(timer);
      c.holding = false;
    };
  });

  // Save progress shortly after the page settles. Opening a book isn't reading it: nothing is saved
  // until the page moves from where the book opened, so flipping through books leaves them as they were.
  let pending: [number, number, number] | null = null;
  let movedIn = 0;
  function flush() {
    clearTimeout(saveTimer);
    if (!pending) return Promise.resolve();
    const [book, p, count] = pending;
    pending = null;
    return api.saveProgress(book, p, count);
  }
  $effect(() => {
    if (!c.info) return;
    const [book, p, count] = [c.id, c.furthest, c.count];
    // A turn just before switching books still counts.
    if (pending && pending[0] !== book) flush();
    if (movedIn !== book) {
      if (c.page === c.openedAt) return;
      movedIn = book;
    }
    pending = [book, p, count];
    clearTimeout(saveTimer);
    saveTimer = setTimeout(flush, 400);
  });

  // Keep the panel Guided View is on, so the book reopens there. Unlike the page, stepping through a
  // page's panels counts even if the page never moves.
  let pendingSpot: [number, GuidedSpot | null] | null = null;
  let spotTimer: ReturnType<typeof setTimeout> | undefined;
  function flushSpot() {
    clearTimeout(spotTimer);
    if (!pendingSpot) return Promise.resolve();
    const [book, spot] = pendingSpot;
    pendingSpot = null;
    return api.saveGuidedSpot(book, spot);
  }
  $effect(() => {
    // Until the book is back on its saved panel, that's still the one to keep.
    if (!c.info || c.info.external || c.resume) return;
    const [book, spot] = [c.id, c.spot];
    if (pendingSpot && pendingSpot[0] !== book) flushSpot();
    if (spot === undefined) return;
    pendingSpot = [book, spot];
    clearTimeout(spotTimer);
    spotTimer = setTimeout(flushSpot, 400);
  });

  // The stars a click on the end card would give, while the pointer's on them.
  let starPreview = $state<number | null>(null);
  // Each new rating thumps the stamp down again, in place, its filled stars popping with it.
  let stampEl = $state<HTMLDivElement>();
  let stamped: number | null | undefined;
  $effect(() => {
    const r = c.rating;
    const el = stampEl;
    if (!el) return void (stamped = undefined);
    if (stamped === undefined || stamped === r || !motionMs(1, 1)) return void (stamped = r);
    stamped = r;
    const ms = motionMs(260, 380);
    el.animate(
      [
        { transform: "scale(1.16) rotate(-2deg)" },
        { transform: "scale(0.97) rotate(0.4deg)", offset: 0.55 },
        { transform: "none" },
      ],
      { duration: ms, easing: "cubic-bezier(0.2, 0.7, 0, 1)" },
    );
    el.querySelectorAll(".star.on svg").forEach((s) => s.animate([{ transform: "scale(1.35)" }, { transform: "none" }], { duration: ms, easing: "cubic-bezier(0.2, 0.7, 0, 1)" }));
  });
  // The end card says how the read went, once the last page's save is in.
  let read = $state<BookStats | null>(null);
  $effect(() => {
    if (!c.endCard || !c.info) return void (read = null);
    const book = c.id;
    flush().then(() => api.bookStats(book).then((s) => book === c.id && (read = s)));
  });
  // The end of a series: the book on top of your pile is offered instead of a next one.
  let waiting = $state<ComicCard | null>(null);
  $effect(() => {
    if (!c.endCard || !c.info || c.info.next || c.info.external) return void (waiting = null);
    const book = c.id;
    api.home().then((h) => {
      if (book === c.id) waiting = [...h.continueReading, ...h.pickUpAgain].find((b) => b.id !== book) ?? null;
    });
  });
  $effect(() => {
    c.fromPile = waiting?.id ?? null;
  });
  // The next book is ready by the time it's picked.
  const following = $derived(c.endCard && c.info ? (c.info.next?.id ?? waiting?.id ?? 0) : 0);
  $effect(() => {
    if (following) return readyLater([following], 0);
  });
  // The last book of a series known to be over, just read for the first time: the end card is the
  // whole run (see SeriesEnd). Caught up with one still coming out, it's the usual card.
  let over = $state<SeriesEndInfo | null>(null);
  let overKnown = $state(false);
  $effect(() => {
    if (!c.endCard || !c.info) return void (overKnown = !!(over = null));
    const book = c.id;
    if (c.info.external || c.info.comic.read) return void (overKnown = true);
    const settle = (v: SeriesEndInfo | null) => book === c.id && c.endCard && ((over = v), (overKnown = true));
    flush().then(() => api.seriesEnd(book)).then(settle, () => settle(null));
  });

  const readLine = $derived.by(() => {
    if (!read?.sittings) return [];
    const days = read.firstAt && read.lastAt ? Math.round((read.lastAt - read.firstAt) / 86_400) + 1 : 1;
    return [
      `${read.pages.toLocaleString()} ${read.pages === 1 ? "page" : "pages"}`,
      `${read.sittings} ${read.sittings === 1 ? "sitting" : "sittings"}`,
      duration(read.seconds),
      ...(days > 1 ? [`over ${days} days`] : []),
    ];
  });

  $effect(() => {
    const t = setInterval(() => (clock = new Date()), 15000);
    return () => clearInterval(t);
  });

  // Wherever the reader doesn't quite reach (a window edge mid-resize), the page background shows:
  // make that the reader's too. Not while it opens or closes: the library shows through then, and it
  // should be on its own background, not jump to it at the end.
  const readerBg = $derived(prefs.background === "gray" ? "#1b1b1b" : "#000");
  $effect(() => {
    if (arriving || leaving) return;
    document.documentElement.style.background = document.body.style.background = readerBg;
    return () => (document.documentElement.style.background = document.body.style.background = "");
  });

  function arrive(img: HTMLImageElement) {
    pageImg = img;
    if (stepping) {
      const held = stepping;
      stepping = null;
      return setDown(held, img, { done: () => (arriving = false) });
    }
    const from = reader.from;
    if (!arriving || !from) return (arriving = false);
    // On its first page the book is still closed: the cover is the page, and lands as itself. So it
    // does on a panel, where there's no whole page to open onto.
    const cover = reader.cover;
    if (cover?.isConnected && cover.naturalWidth && c.page > 0 && c.step < 0 && c.zoom === 1 && c.rotation === 0 && visible(cover.getBoundingClientRect())) {
      const pages = [...(img.parentElement?.querySelectorAll("img") ?? [])];
      const two = c.shown.length === 2 && pages.length === 2;
      // Under the cover is the page after the spine; its back is the one before.
      const [under, back] = two ? (c.flipped ? [pages[0], pages[1]] : [pages[1], pages[0]]) : [img, null];
      openedOn = c.page;
      stopOpening = openBook({ cover, sharp: c.src(0), under, back, rtl: c.flipped, started: unlit, done: () => (arriving = false) });
      return;
    }
    const clone = from === cover ? lit?.clone : undefined;
    if (clone && lit) clearTimeout(lit.timer);
    else unlit();
    lit = null;
    fly(from.currentSrc || from.src, from.getBoundingClientRect(), img.getBoundingClientRect(), {
      clone,
      hide: [from, img],
      done: () => (arriving = false),
    });
  }
  // Turning the page, or going, before the book is open: it's open.
  let stopOpening: (() => void) | undefined;
  let openedOn = 0;
  $effect(() => {
    if (c.page !== openedOn || c.step >= 0) stopOpening?.();
  });
  $effect(() => () => stopOpening?.());

  function close() {
    if (leaving) return;
    stopOpening?.();
    const wasFull = c.fullscreen;
    if (wasFull) c.setFullscreen(false);
    if (pending && pending[0] !== c.id) flush();
    if (c.info && movedIn === c.id) pending = [c.id, c.furthest, c.count];
    if (pendingSpot && pendingSpot[0] !== c.id) flushSpot();
    const spot = c.spot;
    if (c.info && !c.info.external && !c.resume && spot !== undefined) pendingSpot = [c.id, spot];
    const save = Promise.all([flush(), flushSpot()]);
    // The library catches up now, while the reader still mostly covers it: the page lands on the
    // page you stopped on, not on the old one that then changes.
    save.finally(() => lib.version++);
    const to = reader.from;
    // Shrink back only when the page is shown plainly; from a zoomed or turned page it would jump, and
    // leaving full screen moves everything mid-flight. Otherwise the reader fades away.
    const plain =
      !wasFull && !cliff && c.zoom === 1 && c.rotation === 0 && (c.mode === "pages" || (c.mode === "guided" && c.step === -1));
    if (to?.isConnected && pageImg?.isConnected && plain && visible(to.getBoundingClientRect())) {
      leaveMs = closeMs();
      leaving = true;
      fly(pageImg.currentSrc || pageImg.src, pageImg.getBoundingClientRect(), to.getBoundingClientRect(), {
        hide: [pageImg, to],
        ms: leaveMs,
        easing: CLOSE_EASE,
        landing: to,
        done: () => save.finally(onclose),
      });
    } else {
      leaveMs = fadeMs();
      leaving = true;
      setTimeout(() => save.finally(onclose), leaveMs);
    }
  }

  function onkey(e: KeyboardEvent) {
    // A box over the reader (a report, the note about sharing) has the keyboard.
    if (menu.open || leaving || reportUp() || sheets.closing) return;
    if (c.error || cliff) {
      if (e.key === "Escape") {
        e.preventDefault();
        close();
      }
      return;
    }
    if (e.key === "Escape" && c.overlay) {
      e.preventDefault();
      c.overlay = null;
      return;
    }
    // Typing a page number isn't turning pages.
    if (e.target === pageBox) return;
    if (e.key === "Escape" && c.endCard) {
      c.endCard = false;
      return;
    }
    // A held arrow key stops at the end card; going on to the next book takes a fresh press.
    if (c.endCard && e.repeat) {
      e.preventDefault();
      return;
    }
    // Esc leaves full screen before it leaves the book.
    if (e.key === "Escape" && c.fullscreen) {
      e.preventDefault();
      c.setFullscreen(false);
      return;
    }
    // The shortcuts sheet and the panel editor take the keyboard while open.
    if (c.overlay === "shortcuts" || c.overlay === "editor") return;
    const k = chord(e);
    const a = ACTIONS.find((x) => keysFor(x, overrides).includes(k));
    if (!a || (a.enabled && !a.enabled(c))) return;
    e.preventDefault();
    a.run(c);
    // Turning pages is reading: it puts the bars away rather than calling them up.
    if (PAGE_TURNS.has(a.id)) rest();
    else wake();
  }
  const PAGE_TURNS = new Set(["prev", "next", "left", "right", "first", "last", "prevComic", "nextComic"]);

  // The bars fade after a few idle seconds, but never from under the pointer: resting on the toolbar
  // or the page line keeps them, and leaving them starts the full wait again. Leaving the window
  // puts them away almost at once.
  const IDLE_MS = 3000;
  const AWAY_MS = 250;
  let overBars = false;
  function hideIn(ms: number) {
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => {
      if (!c.overlay && !menu.open && !overBars && !editing) chrome = false;
    }, ms);
  }

  // The page box in the toolbar: shows where you are, and takes a page number to go to.
  let pageBox = $state<HTMLInputElement>();
  let editing = $state(false);
  let draft = $state("");
  const pageText = $derived.by(() => {
    const s = c.shown;
    return s.length === 2 ? `${s[0] + 1}–${s[1] + 1}` : `${s[0] + 1}`;
  });
  function pageKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      const n = parseInt(draft, 10);
      if (n >= 1) c.goTo(Math.min(n, c.count) - 1);
      pageBox?.blur();
    } else if (e.key === "Escape") {
      pageBox?.blur();
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }
  let lastWake = 0;
  function wake() {
    chrome = true;
    lastWake = performance.now();
    hideIn(IDLE_MS);
  }
  function bars(over: boolean) {
    const changed = over !== overBars;
    overBars = over;
    if (chrome && !changed && performance.now() - lastWake < 300) return;
    wake();
  }
  function rest() {
    if (!overBars) hideIn(0);
  }

  $effect(() => {
    const html = document.documentElement;
    const away = () => {
      overBars = false;
      hideIn(AWAY_MS);
    };
    html.addEventListener("mouseleave", away);
    return () => html.removeEventListener("mouseleave", away);
  });

  function zone(z: "left" | "middle" | "right") {
    if (c.overlay && c.overlay !== "flow") {
      c.overlay = null;
      return;
    }
    if (z === "left") c.left();
    else if (z === "right") c.right();
    else if (chrome) chrome = false;
    else wake();
  }

  const openMenu = (e: MouseEvent) => showMenu(e, menuItems(c, overrides), true);

  $effect(() => {
    wake();
    return () => clearTimeout(hideTimer);
  });

  const count = $derived.by(() => {
    if (!c.info) return "";
    const s = c.shown;
    const pages = s.length === 2 ? `${s[0] + 1}–${s[1] + 1}` : `${s[0] + 1}`;
    return `${pages} / ${c.count}`;
  });
  const time = $derived(clock.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }));
  // Where Guided View is. On a page it found no panels on (past the cover), say how to draw them.
  // The chapter you're in, and how much of it is left: "Ch. 14 · 6 pages left".
  const chapter = $derived.by(() => {
    const k = c.chapterAt;
    if (k === null) return null;
    const list = c.chapters;
    const end = list[k + 1]?.page ?? c.count;
    const left = end - (c.shown[c.shown.length - 1] + 1);
    const rest = left <= 0 ? "last page" : left === 1 ? "1 page left" : `${left} pages left`;
    return { name: chapterName(list[k]), rest };
  });

  const panel = $derived.by(() => {
    if (c.mode !== "guided" || !c.steps) return "";
    if (c.steps.length && c.step >= 0) return `Panel ${c.step + 1} / ${c.steps.length}`;
    if (!c.steps.length && c.page > 0 && c.info?.external === false) {
      const k = keysFor(byId.editPanels, overrides)[0];
      return k ? `No panels found · ${pretty(k)} to draw them` : "No panels found";
    }
    return "";
  });
  const byId = Object.fromEntries(ACTIONS.map((a) => [a.id, a]));
  const FIT_ICON = { page: "fitPage", height: "fitHeight", width: "fitWidth" } as const;
  const tip = (id: string) => {
    const a = byId[id];
    const k = keysFor(a, overrides)[0];
    return k ? `${a.label} (${pretty(k)})` : a.label;
  };
  const marked = $derived(!!byId.bookmark.checked?.(c));
  const showChrome = $derived((chrome || c.endCard || !!c.overlay) && !arriving && !leaving && !cliff);
</script>

<svelte:window onkeydown={onkey} />
<!-- In a web browser, full screen can also end by the browser's own gesture or button. -->
<svelte:document onfullscreenchange={() => remote && (c.fullscreen = !!document.fullscreenElement)} />

<div
  class="reader"
  class:has-flow={c.overlay === "flow"}
  class:hide-cursor={!chrome && !c.magnifier && !cliff}
  class:leaving
  class:arriving
  style:--fade="{flightMs()}ms"
  style:--leave="{leaveMs}ms"
  style:--reader-bg={readerBg}
  style:--page-filter={pageFilter()}
  onmousemove={(e) => bars(!!(e.target as Element).closest?.(".readbar.shown, .bottom.shown"))}
  oncontextmenu={openMenu}
  {onerrorcapture}
  role="presentation"
>
  {#if cliff}
    <div class="cliff" out:fade={{ duration: motionMs(200, 300) }}>
      <Cliffhanger {id} ready={!!c.info || !!c.error} onclose={close} ondone={() => (cliff = false)} />
    </div>
  {/if}
  {#if c.error}
    <div class="center msg trouble" role="alert">
      <h2>Can’t open {trouble?.title || "this book"}</h2>
      <p>{trouble ? WRONG[trouble.kind] : "Something went wrong opening it."}</p>
      {#if trouble}<p class="file code" title={c.error}>{trouble.fileName}</p>{/if}
      <div class="ways">
        {#if trouble?.next}
          <button class="btn icon-btn" onclick={() => onopen(trouble!.next!.id)}><Icon name="play" size={14} />{trouble.next.label}</button>
        {/if}
        <button class="ico" title="Try again" aria-label="Try again" onclick={() => attempt++}><Icon name="rescan" size={18} /></button>
        {#if trouble?.canShow}
          <button class="ico" title="Show in Explorer" aria-label="Show in Explorer" onclick={() => api.reveal(id)}><Icon name="folder" size={18} /></button>
        {/if}
        <button class="ico" title="Back to library (Esc)" aria-label="Back to library" onclick={close}><Icon name="back" size={18} /></button>
      </div>
    </div>
  {:else if c.info}
    {#key c.id}
      {#if c.mode === "guided"}
        <GuidedView {c} {arriving} onzone={zone} onready={arrive} bind:img={pageImg} />
      {:else if c.mode === "scroll"}
        <ScrollView {c} onzone={zone} />
      {:else}
        <PageView {c} onzone={zone} onready={arrive} bind:img={pageImg} />
      {/if}
    {/key}

    {#if c.endCard}
      {@const nextTitle = c.info.next ? storyTitle(c.info.next) : null}
      {@const shown = starPreview ?? c.rating}
      <div class="end" class:stepping={!!stepping} bind:this={endCard} role="dialog" aria-label="Finished">
        <!-- In the next book's color: it's what's waiting. -->
        <Wash color={(c.info.next ?? c.info.comic).coverColor} height="100%" strength={0.3} />
        {#if over}
          {@const w = c.info.next ?? waiting}
          <SeriesEnd end={over}>
            <div class="end-foot">
              {#if !c.info.external}
                <Stars value={c.rating} size={24} gap={6} onrate={(n) => c.rate(n)} bind:preview={starPreview} label="Rate {c.info.comic.label || 'this book'}" />
                <span class="word">{shown ? STAR_WORDS[shown - 1] : `Rate ${c.info.comic.label || "it"}`}</span>
              {/if}
              <span class="end-ways">
                {#if w}<button class="btn icon-btn" onclick={() => step(w.id)}><Icon name="play" size={14} />{printed(w.seriesName)} {w.label}</button>{/if}
                <button class="btn icon-btn" onclick={close}><Icon name="back" size={15} />Library</button>
              </span>
            </div>
          </SeriesEnd>
        {:else}
        <div class="end-card" class:unsure={!overKnown}>
          <p class="done">You finished {[printed(c.info.comic.seriesName), c.info.comic.label].filter(Boolean).join(" ")}.</p>
          {#if readLine.length}
            <p class="read fine">{#each readLine as part, i}{#if i}<span class="dot">·</span>{/if}<span>{part}</span>{/each}</p>
          {:else}
            <p class="read fine">&nbsp;</p>
          {/if}
          <div class="end-body">
            <!-- The book you finished, framed, and your rating of it stamped across its foot. -->
            <div class="finished">
              <div class="caption">The end</div>
              <img class="framed" src={coverUrl(c.info.comic.id)} alt="" />
              {#if !c.info.external}
                <!-- Stamped down again with each rating (see stampEl). -->
                <div class="stamp" bind:this={stampEl}>
                  <Stars value={c.rating} size={26} gap={6} onrate={(n) => c.rate(n)} bind:preview={starPreview} label="Rate {c.info.comic.label || 'this book'}" />
                  <span class="word">{shown ? STAR_WORDS[shown - 1] : "Rate it"}</span>
                </div>
                <p class="rate-hint fine">Rate with the stars or <kbd>1</kbd>–<kbd>5</kbd></p>
              {/if}
            </div>
            <div class="after">
              {#if c.info.next}
                <span class="up fine">Up next</span>
                <button class="next" onclick={() => step(c.info!.next!.id)}>
                  <img src={coverUrl(c.info.next.id)} alt="" />
                  <span class="nl">{c.info.next.label}</span>
                  {#if nextTitle}<span class="nt">{nextTitle}</span>{/if}
                </button>
                <div class="end-actions">
                  <button class="btn icon-btn" onclick={() => step(c.info!.next!.id)}><Icon name="play" size={14} />Read</button>
                  <button class="ico" title="Back to library" aria-label="Back to library" onclick={close}><Icon name="back" size={18} /></button>
                </div>
              {:else if waiting}
                {@const w = waiting}
                <span class="up fine">Next from your pile</span>
                <button class="next" onclick={() => step(w.id)}>
                  <img src={coverUrl(w.id)} alt="" />
                  <span class="nl">{printed(w.seriesName)}</span>
                  <span class="nt">{w.label}{#if w.numPages}&ensp;·&ensp;page {w.currentPage + 1} of {w.numPages}{/if}</span>
                </button>
                <div class="end-actions">
                  <button class="btn icon-btn" onclick={() => step(w.id)}><Icon name="play" size={14} />Resume</button>
                  <button class="ico" title="Back to library" aria-label="Back to library" onclick={close}><Icon name="back" size={18} /></button>
                </div>
              {:else}
                <span class="up fine">That's the last one here</span>
                <div class="end-actions">
                  <button class="btn icon-btn" onclick={close}><Icon name="back" size={15} />Library</button>
                  <button class="link" onclick={() => (c.endCard = false)}>Stay</button>
                </div>
              {/if}
            </div>
          </div>
        </div>
        {/if}
      </div>
    {/if}

    <!-- The page number stays on screen after everything else has faded: always in full screen,
         and otherwise when asked for (I, or Options). -->
    {#if (prefs.info || c.fullscreen) && !showChrome}
      <div class="pin fine">{#if panel}{panel}&ensp;·&ensp;{/if}{count}&ensp;·&ensp;{time}</div>
    {/if}

    {#snippet tool(id: string, icon: IconName | null, word: string)}
      {@const a = byId[id]}
      <button
        class="tool named"
        class:on={a.checked?.(c)}
        disabled={a.enabled ? !a.enabled(c) : false}
        title={tip(id)}
        aria-label={a.label}
        onclick={() => (a.run(c), wake())}
      >
        {#if icon}<Icon name={icon} />{/if}<span class="name">{word}</span>
      </button>
    {/snippet}

    <!-- The top strip drags the window; the tools hang from its middle in one solid tab. -->
    <header
      class="readbar"
      class:shown={showChrome}
      data-tauri-drag-region
      role="toolbar"
      tabindex="-1"
      onpointerenter={() => bars(true)}
      onpointerleave={() => bars(false)}
    >
      <div class="tab" data-tauri-drag-region>
        <button class="tool back" onclick={close} title="Back to library (Esc)" aria-label="Back to library">
          <Icon name="back" />
        </button>
        <div class="title" data-tauri-drag-region>
          <span>{printed(c.info.comic.seriesName)}</span>
          {#if c.info.comic.label}<span class="dim">{c.info.comic.label}</span>{/if}
          {#if c.rtl}<span class="dim rtl" title="Reads right to left"><Icon name="readRtl" size={14} /></span>{/if}
        </div>
        <i class="sep"></i>
        <!-- The handful used while reading; everything else is in ⋯ (or right-click) and on the keyboard. -->
        <div class="tools">
          {@render tool("flow", "strip", "Page strip")}
          <button
            class="tool named"
            title="{FIT_LABEL[c.view.fit]} (click to change)"
            aria-label="Fit: {FIT_LABEL[c.view.fit]}"
            onclick={() => (c.cycleFit(), wake())}
          >
            {#if c.view.fit === "full"}<span class="txt fine">1:1</span>{:else}<Icon name={FIT_ICON[c.view.fit]} />{/if}<span class="name">Fit</span>
          </button>
          {#if !viewport.phone}{@render tool("double", "double", "Two pages")}{/if}
          {@render tool("guided", "guided", "Guided")}
          <button
            class="tool named mark"
            class:marked
            disabled={byId.bookmark.enabled ? !byId.bookmark.enabled(c) : false}
            title={tip("bookmark")}
            aria-label={byId.bookmark.label}
            aria-pressed={marked}
            onclick={() => (byId.bookmark.run(c), wake())}
          >
            <Icon name={marked ? "bookmark" : "bookmarkOutline"} /><span class="name">{marked ? "Bookmarked" : "Bookmark"}</span>
          </button>
          {@render tool("options", "options", "Options")}
          <button class="tool named" onclick={openMenu} title="All tools (or right-click the page)" aria-label="All tools">
            <Icon name="more" /><span class="name">More</span>
          </button>
        </div>
        <i class="sep"></i>
        <!-- Type a page number and press Enter to go there. -->
        <label class="status fine" title="Type a page and press Enter">
          <input
            class="pageno"
            bind:this={pageBox}
            value={editing ? draft : pageText}
            inputmode="numeric"
            spellcheck="false"
            aria-label="Page number"
            onfocus={(e) => {
              const box = e.currentTarget;
              editing = true;
              draft = String(c.shown[0] + 1);
              tick().then(() => box.select());
            }}
            oninput={(e) => (draft = e.currentTarget.value.replace(/\D/g, ""))}
            onkeydown={pageKey}
            onblur={() => ((editing = false), wake())}
          />
          <span class="dim">/ {c.count}</span>
          <span class="dim clock">{time}</span>
        </label>
        <button
          class="tool named"
          class:on={c.fullscreen}
          hidden={remote && !document.fullscreenEnabled}
          onclick={() => c.setFullscreen(!c.fullscreen)}
          title={tip("fullscreen")}
          aria-label="Full screen"
        >
          <Icon name={c.fullscreen ? "exitFullscreen" : "fullscreen"} /><span class="name">{c.fullscreen ? "Exit full screen" : "Full screen"}</span>
        </button>
      </div>
      {#if !c.fullscreen && !remote}<div class="win"><WindowControls /></div>{/if}
    </header>

    <div class="bottom" class:shown={showChrome} onpointerenter={() => bars(true)} onpointerleave={() => bars(false)} role="presentation">
      {#if chapter}<span class="chapter fine" title="{chapter.name} · {chapter.rest}"><span class="chname">{chapter.name}</span><span class="dim">&nbsp;· {chapter.rest}</span></span>{/if}
      <Ticks {c} />
      {#if panel}<span class="panel fine">{panel}</span>{/if}
    </div>

    {#if c.overlay === "flow"}<Lazy load={loadFlow} props={{ c }} />{/if}
    {#if c.overlay === "bookmarks"}<Lazy load={loadBookmarks} props={{ c }} />{/if}
    {#if c.overlay === "options"}<Lazy load={loadOptions} props={{ c }} />{/if}
    {#if c.overlay === "extract"}<Lazy load={loadExtract} props={{ c }} />{/if}
    {#if c.overlay === "shortcuts"}
      {#await loadShortcuts() then { default: Shortcuts }}
        <Shortcuts bind:overrides onclose={() => (c.overlay = null)} />
      {/await}
    {/if}
    {#if c.overlay === "editor"}
      <Lazy load={loadPanelEditor} props={{ c, report: c.reporting, onsaved: () => (forget(), panelsRev++) }} />
    {/if}

    <div class="note glass" class:on={!!c.note}>{c.note}</div>
    {#if !arriving && !cliff}<Hints {c} {overrides} />{/if}
  {:else if !arriving}
    <div class="center spinner"></div>
  {/if}
</div>

<style>
  .reader {
    position: fixed;
    inset: 0;
    z-index: var(--z-reader);
    background: var(--reader-bg);
    color: var(--text);
    /* The library dims away behind the page as it flies in, and returns as it flies back. */
    animation: dim var(--fade) ease-out;
  }
  /* The page isn't seen until the cover gets there. */
  .reader.arriving :global(.stage :is(img, .dim)) {
    visibility: hidden;
  }
  @keyframes dim {
    from {
      background: rgba(0, 0, 0, 0);
    }
  }
  /* Opacity and scale alone, which the GPU animates by itself while the library refreshes behind. */
  .reader.leaving {
    opacity: 0;
    transform: scale(0.985);
    pointer-events: none;
    transition:
      opacity var(--leave) cubic-bezier(0.4, 0, 0.2, 1),
      transform var(--leave) cubic-bezier(0.4, 0, 0.2, 1);
  }
  .reader.hide-cursor {
    cursor: none;
  }

  .cliff {
    position: absolute;
    inset: 0;
    z-index: var(--rz-box);
  }
  .center {
    position: absolute;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
  }
  .msg {
    text-align: center;
  }
  .trouble {
    width: min(620px, calc(100vw - 64px));
  }
  .trouble h2 {
    font: 400 var(--t-mid)/0.95 var(--display);
    letter-spacing: 0.02em;
    overflow-wrap: anywhere;
  }
  .trouble p {
    margin-top: 14px;
    color: var(--text-2);
    font-size: var(--u-read);
  }
  .trouble .file {
    margin-top: 8px;
    color: var(--text-3);
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .ways {
    margin-top: 26px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 12px;
  }
  .spinner {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 2px solid rgba(255, 255, 255, 0.15);
    border-top-color: rgba(255, 255, 255, 0.7);
    animation: spin 0.8s linear infinite;
    animation-delay: 0.25s;
    opacity: 0;
    animation-fill-mode: forwards;
  }
  @keyframes spin {
    from {
      opacity: 1;
      transform: translate(-50%, -50%) rotate(0);
    }
    to {
      opacity: 1;
      transform: translate(-50%, -50%) rotate(360deg);
    }
  }

  /* The tools hang from the top edge and the page ticks rise from the bottom one, with no bar
     across the page. */
  .readbar,
  .bottom {
    position: absolute;
    z-index: var(--rz-bars);
    opacity: 0;
    pointer-events: none;
    transition:
      opacity 0.35s,
      transform 0.45s var(--ease);
  }
  .readbar.shown,
  .bottom.shown {
    opacity: 1;
    transform: none;
    pointer-events: auto;
  }
  .bottom {
    background: var(--glass);
    backdrop-filter: var(--glass-blur);
    box-shadow: var(--glass-edge);
  }
  /* Frosted dark glass, square at the top edge it hangs from, matching the bottom bar. */
  .tab,
  .win {
    background: var(--glass);
    backdrop-filter: var(--glass-blur);
    box-shadow: var(--glass-edge), var(--shadow-small);
  }
  /* A full-width strip, so the window drags from anywhere along the top; only the tab shows. */
  .readbar {
    top: 0;
    left: 0;
    right: 0;
    height: 52px;
    display: flex;
    justify-content: center;
    align-items: flex-start;
    transform: translateY(-8px);
  }
  .tab {
    height: 52px;
    max-width: calc(100% - 300px);
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 8px 0 6px;
    border-radius: 0 0 var(--r-lg) var(--r-lg);
  }
  .sep {
    flex: none;
    width: 1px;
    height: 16px;
    margin: 0 6px;
    background: var(--r-rule);
  }
  .bottom {
    left: 16px;
    right: 16px;
    bottom: 0;
    height: 36px;
    display: flex;
    align-items: center;
    padding: 0 18px;
    border-bottom: 0;
    border-radius: var(--r-lg) var(--r-lg) 0 0;
    transform: translateY(8px);
  }
  .title {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 240px;
    display: flex;
    align-items: baseline;
    gap: 10px;
    white-space: nowrap;
    overflow: hidden;
    color: var(--r-bright);
    font-size: var(--u-body);
  }
  .title > span:first-child {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dim {
    color: var(--r-faint);
  }
  .rtl {
    display: inline-grid;
    align-self: center;
  }
  .tools {
    flex: 0 1 auto;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 2px;
    overflow: hidden;
  }
  .tool[hidden] {
    display: none;
  }
  /* A tool that says what it is under its icon. */
  .tool.named {
    width: auto;
    min-width: 44px;
    height: 44px;
    padding: 0 7px;
    display: inline-flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 5px;
    border-radius: var(--r-md);
  }
  .tool.named .name {
    font-size: 12px;
    font-weight: 500;
    line-height: 13px;
    letter-spacing: 0.01em;
    white-space: nowrap;
  }
  .tool.named .txt {
    line-height: 16px;
  }
  .tool {
    width: 32px;
    height: 32px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: var(--r-sm);
    color: var(--r-quiet);
    transition:
      background 0.15s,
      color 0.15s;
  }
  .tool:hover:not(:disabled) {
    background: var(--r-hover);
    color: var(--strong);
  }
  .tool.on {
    background: var(--r-on);
    color: var(--strong);
  }
  /* A bookmarked page shows a solid bookmark, not a lit button: it's the page, not a mode. */
  .tool.marked {
    color: var(--strong);
  }
  /* Wide enough for "Bookmarked", so the toolbar doesn't shift when it changes. */
  .tool.mark {
    min-width: 78px;
  }
  .tool:disabled {
    opacity: 0.3;
    cursor: default;
  }
  .back {
    color: var(--r-bright);
  }
  .txt {
    font-size: 12px;
    letter-spacing: -0.02em;
  }
  .status {
    flex: none;
    display: flex;
    align-items: baseline;
    gap: 6px;
    white-space: nowrap;
    color: var(--r-bright);
    cursor: text;
  }
  .pageno {
    field-sizing: content;
    min-width: 24px;
    padding: 3px 5px;
    margin-right: -2px;
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: right;
    outline: none;
    transition: background 0.15s;
  }
  .pageno:hover {
    background: var(--r-hover);
  }
  .pageno:focus {
    background: var(--r-on);
    color: var(--strong);
  }
  .clock {
    margin-left: 6px;
  }
  /* The window buttons keep their corner, on a tab of their own. */
  .win {
    position: absolute;
    top: 0;
    right: 0;
    height: 52px;
    display: flex;
    border-right: 0;
    border-radius: 0 0 0 var(--r-lg);
    overflow: hidden;
  }
  .chapter {
    display: flex;
    max-width: 34%;
    margin-right: 18px;
    color: var(--r-bright);
    white-space: nowrap;
  }
  .chname {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .panel {
    margin-left: 18px;
    color: var(--r-quiet);
    white-space: nowrap;
  }
  /* Readable over white margins as well as black ones. */
  .pin {
    position: absolute;
    top: 12px;
    right: 14px;
    z-index: var(--rz-status);
    padding: 4px 9px;
    border-radius: var(--r-sm);
    background: var(--glass);
    backdrop-filter: var(--glass-blur);
    color: var(--r-bright);
    pointer-events: none;
  }
  .note {
    position: absolute;
    left: 50%;
    bottom: 62px;
    z-index: var(--rz-note);
    transform: translate(-50%, 6px);
    padding: 8px 14px;
    color: var(--text);
    font-size: var(--u-body);
    opacity: 0;
    pointer-events: none;
    transition:
      opacity 0.3s,
      transform 0.3s var(--ease);
  }
  .note.on {
    opacity: 1;
    transform: translate(-50%, 0);
  }
  /* Above the page strip while it's open, not on top of it. */
  .reader.has-flow .note {
    bottom: 218px;
  }

  .end {
    isolation: isolate;
    position: absolute;
    inset: 0;
    z-index: var(--rz-strip);
    display: grid;
    place-items: center;
    background: rgba(0, 0, 0, 0.86);
    backdrop-filter: blur(12px);
    animation: dim 0.4s ease-out;
  }
  /* The next book has been picked: its cover (a copy, see step) is all that stays. */
  .end.stepping {
    background: var(--reader-bg);
    pointer-events: none;
  }
  .end.stepping .next img,
  .end.stepping .finished {
    visibility: hidden;
  }
  .end.stepping :is(.done, .read, .up, .nl, .nt, .end-actions) {
    opacity: 0;
  }
  .end.stepping > :global(.wash) {
    opacity: 0 !important;
  }
  .end :is(.done, .read, .up, .nl, .nt, .end-actions) {
    transition: opacity var(--quick) ease-out;
  }
  /* Until it's known which card this is (a few thousandths of a second), neither shows. */
  .unsure {
    visibility: hidden;
  }
  .end-foot {
    display: flex;
    align-items: center;
    justify-content: center;
    flex-wrap: wrap;
    gap: 10px 16px;
    color: var(--text-2);
  }
  .end-ways {
    display: flex;
    gap: 10px;
    margin-left: 18px;
  }
  .end-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
  }
  .done {
    color: var(--text-2);
    margin: 0;
  }
  /* How the read went: "226 pages · 3 sittings · 2 h 10 min · over 4 days". */
  .read {
    margin: 10px 0 34px;
    color: var(--text);
    display: flex;
    gap: 10px;
  }
  .read .dot {
    color: var(--text-3);
  }
  /* The book you finished on the left, what's next on the right. */
  .end-body {
    display: grid;
    grid-template-columns: auto auto;
    align-items: center;
    gap: 64px;
    text-align: left;
  }
  .finished {
    display: flex;
    flex-direction: column;
    align-items: center;
  }
  .finished > .caption {
    position: relative;
    z-index: 1;
    align-self: flex-start;
    margin-bottom: -3px;
  }
  .framed {
    display: block;
    /* Short windows keep the whole card on screen. */
    width: min(300px, calc((100vh - 330px) * 2 / 3));
    aspect-ratio: 2 / 3;
    object-fit: cover;
    border: 3px solid var(--ink);
    box-shadow: var(--shadow-pop);
  }
  /* A caption box stamped across the cover's foot. */
  .stamp {
    /* Lands with the end card. */
    animation: thump var(--slow) var(--ease);
    position: relative;
    z-index: 1;
    margin-top: -34px;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 18px 8px;
    background: var(--paper);
    color: var(--paper-ink);
    border: 3px solid var(--ink);
    --star-on: var(--paper-ink);
    --star-off: rgba(20, 20, 20, 0.3);
  }
  .word {
    min-width: 7.2em;
    padding-top: 3px;
    font: 400 var(--t-cap)/1 var(--display);
    letter-spacing: 0.05em;
    text-transform: uppercase;
  }
  .rate-hint {
    margin: 16px 0 0;
    color: var(--text-3);
  }
  .rate-hint kbd {
    padding: 0 5px;
    border-radius: var(--r-sm);
    box-shadow: inset 0 0 0 1px var(--line);
    font-family: var(--mono);
    font-size: 12px;
    color: var(--text-2);
  }
  .after {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    width: 220px;
  }
  .up {
    margin-bottom: 12px;
    color: var(--text-3);
  }
  .next {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    text-align: left;
  }
  .next img {
    width: 160px;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    border-radius: var(--r-xs);
    transition: transform 0.5s var(--ease);
  }
  .next:hover img {
    transform: translateY(-4px);
  }
  .nl {
    margin-top: 16px;
    font-family: var(--display);
    font-weight: 400;
    font-size: var(--t-sec);
    line-height: 1;
    letter-spacing: 0.03em;
  }
  .nt {
    margin-top: 4px;
    color: var(--text-2);
    font-size: var(--u-fine);
  }
  .end-actions {
    display: flex;
    align-items: center;
    gap: 20px;
    margin-top: 22px;
  }
  .icon-btn {
    display: inline-flex;
    align-items: center;
    gap: 9px;
  }
  /* A medium window: keep every tool visible by collapsing labels to icons (tooltips stay). */
  @media (max-width: 1120px) {
    .readbar,
    .tab,
    .win {
      height: 44px;
    }
    .tool.named {
      width: 34px;
      min-width: 34px;
      height: 34px;
      padding: 0;
    }
    .tool.mark {
      min-width: 34px;
    }
    .tool.named .name {
      display: none;
    }
  }
  /* A phone: the toolbar takes the screen's width, keeping the tools and the page number; the
     book's name and the clock make way. */
  @media (max-width: 700px) {
    .end-body {
      grid-template-columns: 1fr;
      justify-items: center;
      gap: 28px;
    }
    .framed {
      width: min(200px, calc((100vh - 420px) * 2 / 3));
    }
    .after {
      align-items: center;
    }
    .after .next {
      flex-direction: row;
      gap: 14px;
      align-items: center;
    }
    .after .next img {
      width: 64px;
    }
    .tab {
      max-width: calc(100% - 12px);
    }
    .title,
    .title + .sep,
    .clock {
      display: none;
    }
  }
</style>
