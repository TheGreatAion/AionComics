<script module lang="ts">
  let sharedCtx: CanvasRenderingContext2D | null = null;
  function measureCtx(): CanvasRenderingContext2D {
    if (!sharedCtx) sharedCtx = document.createElement("canvas").getContext("2d")!;
    return sharedCtx;
  }

  let bebasLoaded = typeof document !== "undefined" && document.fonts.check('100px "Bebas Neue"');
  const bebasPromise: Promise<void> =
    typeof document !== "undefined"
      ? document.fonts.load('100px "Bebas Neue"').then(() => {
          bebasLoaded = true;
        })
      : Promise.resolve();

  // Remember the measured headline width per layout slot & viewport state so switching publisher
  // tabs computes the SVG layout on frame 0 instead of waiting for ResizeObserver.
  const widthsBySlot = new Map<string, { w: number; winW: number; side: string }>();
  function sideNow() {
    return typeof document !== "undefined" ? document.documentElement.style.getPropertyValue("--side-now") : "";
  }
</script>

<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { coverUrl, remote } from "$lib/api";
  import { motionMs } from "$lib/look.svelte";
  import { warmImage } from "$lib/preload";
  import { LEAD, setName, setSub, splitTitle } from "$lib/titles";
  import { flickLetters } from "$lib/flick";

  // A name set huge, each letter cut out of a cover. Covers take the letters in turn, so with fewer
  // books than letters they repeat, each time cut from a different part of the cover; with none the
  // letters are only outlined. Behind the covers the
  // name is printed again, a little down and right, as if slightly off register: white on a dark
  // theme, black on a light one. The name spans the width unless that would make it taller than `tallest` (short names), and then `aside`, when
  // given, sits beside it if there's room (`beside` says whether it did).
  // A series' name can be any length and its covers any color, so it's set its own way (`series`):
  // on as many lines as its letters need to show a cover, with a paper edge all the way round each
  // letter, and what follows a dash or colon in plain letters underneath.
  let {
    text,
    covers,
    tallest = 400,
    aside,
    asideWidth = 460,
    beside = $bindable(false),
    series = false,
    flick = [],
    wait = 0,
    onsettle,
  }: {
    text: string;
    covers: number[];
    tallest?: number;
    aside?: Snippet;
    asideWidth?: number;
    beside?: boolean;
    /** A series' name, set by the rules in titles.ts; `tallest` and `aside` don't apply. */
    series?: boolean;
    /** Covers each letter runs through before it stops on its own (none: it's just there). */
    flick?: number[];
    /** How long to hold off that, in ms, while the page is still opening. */
    wait?: number;
    /** The letters have stopped, or never ran. */
    onsettle?: () => void;
  } = $props();

  // A cover that doesn't load (one being made for the first time can take a moment) is asked for
  // again a few times; one that never does leaves its letter outlined, never a broken picture.
  const TRIES = 3;
  let tries = $state<Record<number, number>>({});
  let waiting = $state<Record<number, boolean>>({});
  function missed(cover: number) {
    const n = (tries[cover] ?? 0) + 1;
    waiting[cover] = true;
    if (n > TRIES) return void (tries[cover] = n);
    setTimeout(() => {
      tries[cover] = n;
      waiting[cover] = false;
    }, 1500 * n);
  }
  const src = (cover: number) => coverUrl(cover) + (tries[cover] ? `&try=${tries[cover]}` : "");

  const GAP = 64;
  const uid = $props.id();
  const slotKey = $derived(`${tallest}:${series}`);
  const initialW = untrack(() => {
    const saved = widthsBySlot.get(`${tallest}:${series}`);
    if (saved && typeof window !== "undefined" && saved.winW === window.innerWidth && saved.side === sideNow()) {
      return saved.w;
    }
    return 0;
  });
  let host = $state<HTMLDivElement>();
  let width = $state(initialW);
  const initFontReady = bebasLoaded || (typeof document !== "undefined" && document.fonts.check('100px "Bebas Neue"'));
  let fontReady = $state(initFontReady);
  if (!initFontReady) {
    bebasPromise.then(() => (fontReady = true));
  }

  $effect.pre(() => {
    if (host && host.clientWidth > 0 && width !== host.clientWidth) {
      width = host.clientWidth;
    }
  });
  $effect(() => {
    if (width > 0 && typeof window !== "undefined") {
      widthsBySlot.set(slotKey, { w: width, winW: window.innerWidth, side: sideNow() });
    }
  });
  // Fetch letter covers at high priority so SVG <image> never queues behind grid thumbnails.
  $effect.pre(() => {
    for (const c of covers) warmImage(coverUrl(c), "high");
  });

  const ctx = measureCtx();
  const title = $derived(series ? splitTitle(text) : { main: text, sub: "" });
  const word = $derived(title.main.toUpperCase().trim().replace(/\s+/g, " "));

  const DISPLAY_FONT = '"Bebas Neue", "Geist Variable", system-ui, sans-serif';

  const layout = $derived.by(() => {
    if (!fontReady || !width || !word.trim()) return null;
    ctx.font = `100px ${DISPLAY_FONT}`;
    const m100 = ctx.measureText(word);
    const capAt100 = m100.actualBoundingBoxAscent + Math.max(0, m100.actualBoundingBoxDescent);
    const widths = new Map<string, number>();
    const at100 = (t: string) => {
      let w = widths.get(t);
      if (w === undefined) widths.set(t, (w = ctx.measureText(t).width));
      return w;
    };
    let rows = [word];
    let fs: number;
    let side = false;
    let sub: { rows: string[]; fs: number } | null = null;
    if (series) {
      ({ rows, fs } = setName(word, width, at100, capAt100 / 100));
      if (title.sub) sub = setSub(title.sub.toUpperCase(), width, at100);
    } else {
      const byHeight = (100 * tallest) / capAt100;
      side = !!aside && (at100(word) * byHeight) / 100 + GAP + asideWidth <= width;
      fs = Math.min((100 * (side ? width - GAP - asideWidth : width)) / at100(word), byHeight);
    }
    ctx.font = `${fs}px ${DISPLAY_FONT}`;
    const m = ctx.measureText(word);
    const asc = Math.ceil(m.actualBoundingBoxAscent);
    const desc = Math.max(0, Math.ceil(m.actualBoundingBoxDescent));
    const cap = asc + desc;
    const lineH = cap + 4;
    const gap = Math.round(cap * LEAD);
    const w = series ? width : Math.ceil(ctx.measureText(word).width);
    // Each letter starts where its line up to it ends, so kerning is kept; each line is centered.
    // When covers repeat, each letter shows its cover zoomed in and from its own spot on it (the
    // face, the logo, a corner), so the letters don't all look alike.
    const repeat = covers.length > 0 && covers.length < [...word].filter((ch) => ch !== " ").length;
    const spot = (k: number, step: number) => (k * step + 0.3) % 1;
    let k = 0;
    // The cover drawn `h` tall behind a letter `cw` wide, `down` of the way down it.
    const cut = (x: number, top: number, cw: number, h: number, down: number) => {
      const w = Math.max(cw, h * 0.66);
      // From the right, so a wraparound cover (back and front side by side) shows its front.
      return { x: x - spot(k, 0.382) * (w - cw), y: top - down * (h - lineH), w, h, fit: "xMaxYMid slice" };
    };
    const letters = rows.flatMap((row, r) => {
      const top = r * (lineH + gap);
      const indent = (w - ctx.measureText(row).width) / 2;
      return [...row].flatMap((ch, i) => {
        if (ch === " ") return [];
        const x = indent + ctx.measureText(row.slice(0, i)).width;
        const cw = ctx.measureText(row.slice(0, i + 1)).width - x + indent;
        let crop = { x, y: top, w: cw, h: lineH, fit: "xMidYMid slice" };
        if (series) {
          // A close piece in every letter, repeated or not, from the middle of the cover: a face or
          // a figure, seldom the logo.
          const h = lineH * (repeat ? 1.9 + 0.9 * spot(k, 0.618) : 1.55);
          crop = cut(x, top, cw, h, 0.3 + 0.45 * spot(k, 0.754));
        } else if (repeat) {
          // Two to four lines tall, so a letter shows a part of the cover, not all of it; kept
          // below the top quarter or so, where a cover's title and logo sit.
          const h = lineH * (2.4 + 1.4 * spot(k, 0.618));
          crop = cut(x, top, cw, h, 0.3 + 0.7 * spot(k, 0.754));
        }
        return [{ ch, x, top, base: top + asc + 2, crop, cover: covers.length ? covers[k++ % covers.length] : null }];
      });
    });
    // How far the second print sits off the first, and how heavy the ink line round each letter
    // is, in step with the letters' size.
    const off = series ? { x: Math.max(3, fs * 0.02), y: Math.max(3, fs * 0.02) * 0.9 } : { x: fs * 0.014, y: fs * 0.0125 };
    const line = Math.max(2, fs * (series ? 0.012 : 0.006));
    let H = rows.length * lineH + (rows.length - 1) * gap;
    // The rest of the name, centered under it.
    const under: { text: string; y: number }[] = [];
    if (sub) {
      let y = H + off.y + 14;
      for (const text of sub.rows) {
        under.push({ text, y: y + sub.fs * 0.72 });
        y += sub.fs * 0.88;
      }
      H = Math.ceil(y - sub.fs * 0.12);
    }
    return { fs, H, lineH, w, side, letters, off, line, under, underFs: sub?.fs ?? 0 };
  });
  $effect(() => {
    beside = layout?.side ?? false;
  });

  // When the name first shows, its second print starts hidden behind the letters and slips out to
  // its place, letter by letter, as a press goes off register. The letters themselves never wait.
  const STEP = 28;
  const ALL_STEPS = 320;
  let svg = $state<SVGSVGElement>();
  let slipped = false;
  let canvas = $state<HTMLCanvasElement>();
  // While its letters run through covers the name is drawn on the canvas; before, not at all.
  const flicks = untrack(() => !remote && flick.length >= 4 && covers.length > 0 && motionMs(1, 1) > 0);
  let running = $state(flicks);
  let hushed = $state(flicks);
  let stop: (() => void) | undefined;
  $effect(() => () => stop?.());
  $effect(() => {
    if (!svg || !layout || slipped) return;
    slipped = true;
    const { off, letters } = layout;
    if (!motionMs(1, 1)) return onsettle?.();
    const step = Math.min(STEP, ALL_STEPS / letters.length);
    if (flicks && canvas) {
      // A series' letters have an edge of their own round them already.
      stop = flickLetters(canvas, series ? { ...layout, line: 0 } : layout, {
        covers: untrack(() => flick).map(coverUrl),
        own: letters.map((l) => (l.cover === null ? null : coverUrl(l.cover))),
        font: `${layout.fs}px ${DISPLAY_FONT}`,
        wait: untrack(() => wait),
        // The second print slips out from behind each letter as it stops.
        onstart: (lands) => {
          hushed = false;
          slip(off, (i) => lands[i]);
        },
        onend: () => {
          running = hushed = false;
          onsettle?.();
        },
      });
      return;
    }
    slip(off, (i) => untrack(() => wait) + motionMs(230, 340) + i * motionMs(step, step * 1.4));
    onsettle?.();
  });
  // A name laid out again (the window resized) is no place for letters still running. Fresh details of
  // the same books don't move it.
  const shape = $derived(layout ? `${word}|${layout.w}|${layout.fs}|${layout.H}` : "");
  $effect(() => {
    void shape;
    return () => stop?.();
  });
  function slip(off: { x: number; y: number }, delay: (letter: number) => number) {
    for (const el of svg!.querySelectorAll<SVGTextElement>("[data-second]"))
      el.animate(
        [
          { transform: `translate(${-off.x}px, ${-off.y}px)` },
          { transform: `translate(${off.x * 1.3}px, ${off.y * 1.3}px)`, offset: 0.55 },
          { transform: "none" },
        ],
        { duration: motionMs(360, 520), delay: delay(Number(el.dataset.second)), easing: "cubic-bezier(.2,.7,0,1)", fill: "backwards" },
      );
  }
</script>

<div class="headline" class:side={layout?.side} bind:this={host} bind:clientWidth={width}>
  <h1 aria-label={text}>
    {#if layout}
      <svg bind:this={svg} class:running class:hushed width={layout.w} height={layout.H} aria-hidden="true">
        <defs>
          {#each layout.letters as l, i (i)}
            <clipPath id="{uid}-{i}">
              <text x={l.x} y={l.base} font-size={layout.fs}>{l.ch}</text>
            </clipPath>
          {/each}
        </defs>
        {#if series}
          <!-- Each letter's edges, bottom up: ink round the second print, the print, a paper edge,
               an ink line. Every letter's before the next, so neighbors never cut into each other. -->
          {#each layout.letters as l, i (i)}
            <text class="ink" data-second={i} x={l.x + layout.off.x} y={l.base + layout.off.y} font-size={layout.fs} stroke-width={4 * layout.line + 4}>{l.ch}</text>
          {/each}
          {#each layout.letters as l, i (i)}
            <text class="edge" data-second={i} x={l.x + layout.off.x} y={l.base + layout.off.y} font-size={layout.fs} stroke-width="0">{l.ch}</text>
          {/each}
          {#each layout.letters as l, i (i)}
            <text class="edge" x={l.x} y={l.base} font-size={layout.fs} stroke-width={4 * layout.line}>{l.ch}</text>
          {/each}
          {#each layout.letters as l, i (i)}
            <text class="ink" x={l.x} y={l.base} font-size={layout.fs} stroke-width={2 * layout.line}>{l.ch}</text>
          {/each}
          {#each layout.under as u, i (i)}
            <text class="rest" x={layout.w / 2} y={u.y} font-size={layout.underFs}>{u.text}</text>
          {/each}
        {:else if covers.length}
          {#each layout.letters as l, i (i)}
            <text class="print" data-second={i} x={l.x + layout.off.x} y={l.base + layout.off.y} font-size={layout.fs}>{l.ch}</text>
          {/each}
        {/if}
        {#each layout.letters as l, i (i)}
          {#if l.cover !== null && (tries[l.cover] ?? 0) <= TRIES}
            <!-- The letter in a dark tone first, so it shows before its cover has loaded. -->
            <text class="under" x={l.x} y={l.base} font-size={layout.fs}>{l.ch}</text>
            <image
              href={src(l.cover)}
              class:waiting={waiting[l.cover]}
              onerror={() => missed(l.cover!)}
              x={l.crop.x}
              y={l.crop.y}
              width={l.crop.w}
              height={l.crop.h}
              preserveAspectRatio={l.crop.fit}
              clip-path="url(#{uid}-{i})"
            />
            {#if !series}
              <!-- An ink line round the letter keeps its shape on a pale cover. -->
              <text class="line" x={l.x} y={l.base} font-size={layout.fs} stroke-width={layout.line}>{l.ch}</text>
            {/if}
          {:else if !series}
            <text class="outline" x={l.x} y={l.base} font-size={layout.fs}>{l.ch}</text>
          {/if}
        {/each}
      </svg>
      {#if running}<canvas bind:this={canvas} aria-hidden="true"></canvas>{/if}
    {/if}
  </h1>
  {#if aside && layout?.side}
    <div class="aside" style:width="{asideWidth}px">{@render aside()}</div>
  {/if}
</div>

<style>
  /* The name centered; with its aside beside it, the two share the width. */
  .headline {
    display: flex;
    align-items: flex-start;
    justify-content: center;
    gap: 64px;
  }
  .headline.side {
    justify-content: space-between;
  }
  h1 {
    position: relative;
    margin: 0;
    font-weight: 400;
    line-height: 0;
  }
  /* Clicks go through: a letter's text box reaches well past its shape, over whatever is below
     (a collection's filter and sort buttons). */
  svg {
    display: block;
    overflow: visible;
    font-family: var(--display);
    pointer-events: none;
  }
  .under {
    fill: var(--raised);
  }
  svg.hushed,
  svg.running :is(.under, image, .line, .outline) {
    visibility: hidden;
  }
  canvas {
    position: absolute;
    pointer-events: none;
  }
  image.waiting {
    visibility: hidden;
  }
  .print {
    fill: var(--print);
  }
  .line {
    fill: none;
    stroke: var(--ink);
    stroke-linejoin: round;
  }
  /* A series' name: the same paper and ink in either theme, as on the covers behind it. */
  .ink {
    fill: var(--ink);
    stroke: var(--ink);
    stroke-linejoin: round;
  }
  .edge {
    fill: var(--paper);
    stroke: var(--paper);
    stroke-linejoin: round;
  }
  .rest {
    fill: var(--print);
    text-anchor: middle;
  }
  /* Over a printed cover it needs an outline to stand clear of the drawing. */
  :global(.inked) .rest {
    fill: var(--paper);
    stroke: var(--ink);
    stroke-width: 7;
    stroke-linejoin: round;
    paint-order: stroke;
  }
  .outline {
    fill: none;
    stroke: var(--field-edge);
    stroke-width: 3;
  }
  .aside {
    flex: none;
  }
</style>
