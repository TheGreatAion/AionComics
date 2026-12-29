<script lang="ts">
  import { pageUrl, remote, type Panel } from "$lib/api";
  import { held } from "$lib/os";
  import { untrack } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { motionMs } from "$lib/look.svelte";
  import type { Ctl } from "./ctl.svelte";
  import { DIM_BLEED, dimClip, outline } from "./outline";
  import PageStatus from "./PageStatus.svelte";
  import { DOUBLE_CLICK_MS, GUIDED_DIM, GUIDED_MS, prefs } from "./prefs.svelte";
  import { swiper } from "./swipe";

  // Tall panels (see `cam`): read in parts once the screen's width would show them this much
  // closer than they fit whole; each part overlapping the last by this share; at most this many;
  // and no closer than this many times the whole page (closer is art, not reading).
  const TALL = 1.8;
  const PART_ZOOM = 2.2;
  const OVERLAP = 0.15;
  const MAX_PARTS = 2;
  // A new page slides this far in from the way you're reading, fading in, as the last one goes.
  const TURN_MS = 300;
  const TURN_PX = 56;
  // Nothing lit: an outline closed down to a point.
  const HELD = outline({ x: 0.5, y: 0.5, w: 0, h: 0 }, 0, 0);
  // A phone or tablet: the page stays one picture the camera only moves and scales, which a phone
  // does smoothly on its graphics chip. Laying the page out again at each stop (sharper on the PC)
  // makes a phone redraw the whole page as each glide starts and ends, and it stutters.
  const touch = typeof matchMedia === "function" && matchMedia("(pointer: coarse)").matches;

  let {
    c,
    onzone,
    onready,
    arriving = false,
    img = $bindable(),
  }: {
    c: Ctl;
    /** The book is still opening onto the page. */
    arriving?: boolean;
    onzone: (z: "left" | "middle" | "right") => void;
    onready: (img: HTMLImageElement) => void;
    img?: HTMLImageElement;
  } = $props();

  let vw = $state(0);
  let vh = $state(0);
  let camera = $state<HTMLDivElement>();
  let settledKey = $state(""); // ease the camera only after a spread's first placement
  let announced = false;
  let failed = $state<number | null>(null);
  let retry = $state(0);

  const ms = $derived(GUIDED_MS[prefs.guidedSpeed]);
  const dim = $derived(GUIDED_DIM[prefs.guidedDim]);

  // The page, or the spread: in double page mode the camera roams across both pages.
  const shown = $derived(c.shown);
  const key = $derived(shown.join("-"));
  // Left to right on screen; a right-to-left spread puts the second page on the left.
  const order = $derived(c.flipped && shown.length === 2 ? [shown[1], shown[0]] : shown);

  // Pages laid side by side at the height of the tallest, in its own pixels so zooming stays sharp.
  const layout = $derived.by(() => {
    const dims = order.map((i) => c.dims[i]);
    if (!dims.every(Boolean)) return null;
    const H = Math.max(...dims.map((d) => d!.h));
    let x = 0;
    const pages: Record<number, { x: number; w: number }> = {};
    for (const [k, i] of order.entries()) {
      const w = (dims[k]!.w * H) / dims[k]!.h;
      pages[i] = { x, w };
      x += w;
    }
    return { W: x, H, pages };
  });

  let painted = $state<Record<number, boolean>>({});
  $effect(() => {
    void c.id;
    painted = {};
  });
  $effect(() => {
    if (!order.every((i) => painted[i])) return;
    const p = c.page;
    c.settleAt(p);
    for (const d of remote ? [1, -1] : [1, 2, -1, 3, -2]) c.measure(p + d);
  });

  // Which way the pages last turned, for the slide between them.
  let forward = true;
  let lastPage = untrack(() => c.page);
  $effect.pre(() => {
    const p = c.page;
    untrack(() => {
      if (p !== lastPage) [forward, lastPage] = [p > lastPage, p];
    });
  });

  /** The page coming in slides from the side you read toward (the right in comics, the left in
   *  manga) and the page going slides out the other way, each fading. */
  function turn(_: Element, _p: unknown, { direction }: { direction: "in" | "out" | "both" }) {
    const toward = (forward ? 1 : -1) * (c.flipped ? -1 : 1);
    const d = direction === "out" ? -toward : toward;
    return { duration: TURN_MS, easing: cubicOut, css: (t: number, u: number) => `opacity: ${t}; transform: translateX(${d * u * TURN_PX}px)` };
  }

  // A stop's panel in spread coordinates (0–1 across the whole spread), or a whole page.
  function inSpread(page: number, p: Panel | null, L: NonNullable<typeof layout>): Panel {
    const pg = L.pages[page];
    if (!p) return { x: pg.x / L.W, y: 0, w: pg.w / L.W, h: 1 };
    const sx = (v: number) => (pg.x + v * pg.w) / L.W;
    return {
      x: sx(p.x),
      y: p.y,
      w: (p.w * pg.w) / L.W,
      h: p.h,
      poly: p.poly?.map(([qx, qy]) => [sx(qx), qy] as [number, number]),
    };
  }

  // Camera: scale + translate that frames the current stop (or the whole page or spread).
  const cam = $derived.by(() => {
    const L = layout;
    if (!L || !vw || !vh) return null;
    const { W: nw, H: nh } = L;
    const fitScale = Math.min(vw / nw, vh / nh) * 0.98;
    const s0 = c.steps && c.step >= 0 ? c.steps[c.step] : null;
    if (!s0 || !L.pages[s0.page]) {
      // Whole, and lit; or dimmed all over for the moment a page waits for its panels (see `Ctl.holding`).
      const clip = dimClip(c.holding ? HELD : outline(null, 0, 0));
      return { s: fitScale, tx: (vw - nw * fitScale) / 2, ty: (vh - nh * fitScale) / 2, clip, parts: 1 };
    }
    const p = inSpread(s0.page, s0.panel, L);
    const pad = 0.008 * Math.max(nw, nh);
    const x = Math.max(0, p.x * nw - pad);
    const y = Math.max(0, p.y * nh - pad);
    const w = Math.min(nw, (p.x + p.w) * nw + pad) - x;
    const h = Math.min(nh, (p.y + p.h) * nh + pad) - y;
    const most = fitScale * 3.2;
    const s = Math.min((vw * 0.94) / w, (vh * 0.9) / h, most);
    // Frame the box with some room; light just the stop's real outline (slanted panels included)
    // and its border line, so the gutter around it stays dim instead of framing it in white.
    const lit = 0.0025 * Math.max(nw, nh);
    const clip = dimClip(outline(p, lit / nw, lit / nh));
    // A panel far taller than the screen shows no closer than the whole page. Read it in parts
    // instead, top to bottom at the width of the screen, each overlapping the one before.
    const across = Math.min((vw * 0.94) / w, fitScale * PART_ZOOM);
    if (prefs.guidedParts && across >= s * TALL) {
      let view = (vh * 0.9) / across; // page pixels down one part shows
      let n = Math.ceil((h - view * OVERLAP) / (view * (1 - OVERLAP)));
      if (n > MAX_PARTS) {
        n = MAX_PARTS;
        view = h / (n - (n - 1) * OVERLAP);
      }
      const sp = (vh * 0.9) / view;
      const k = Math.min(c.part, n - 1);
      const top = y + (k * (h - view)) / (n - 1);
      return { s: sp, tx: vw / 2 - (x + w / 2) * sp, ty: vh / 2 - (top + view / 2) * sp, clip, parts: n };
    }
    return { s, tx: vw / 2 - (x + w / 2) * s, ty: vh / 2 - (y + h / 2) * s, clip, parts: 1 };
  });

  // Next and back move through the parts first (see `Ctl.next`).
  $effect(() => {
    c.parts = cam?.parts ?? 1;
  });

  // What's on screen. While the camera glides it scales the whole page with a transform, which is
  // smooth but drawn soft (a panel came out about a quarter blurrier than the same pixels laid out
  // normally). Once it stops, the page is laid out at its final size instead and drawn sharp. The two
  // look the same, so the swap doesn't show.
  type Cam = NonNullable<typeof cam>;
  let view = $state<Cam | null>(null);
  let crisp = $state(false);
  let moving = $state(false);
  let token = 0;
  let settleTimer: ReturnType<typeof setTimeout> | undefined;

  function settleLater(t: number) {
    clearTimeout(settleTimer);
    settleTimer = setTimeout(() => {
      if (t !== token) return;
      moving = false;
      crisp = !touch;
    }, ms + 40);
  }

  $effect(() => {
    const next = cam;
    const k = key;
    if (!next) return;
    const t = ++token;
    untrack(() => {
      // A new page or spread, or the first frame: place it, no glide.
      if (!view || settledKey !== k) {
        clearTimeout(settleTimer);
        view = next;
        moving = false;
        crisp = !touch;
        return;
      }
      // Already gliding: retarget mid-flight.
      if (moving) {
        view = next;
        settleLater(t);
        return;
      }
      // Already a transform (a phone): glide straight away.
      if (touch) {
        moving = true;
        view = next;
        settleLater(t);
        return;
      }
      // Swap the sharp layout for the same picture as a transform, then glide to the new framing.
      crisp = false;
      requestAnimationFrame(() =>
        requestAnimationFrame(() => {
          if (t !== token) return;
          moving = true;
          view = next;
          settleLater(t);
        }),
      );
    });
  });
  $effect(() => () => clearTimeout(settleTimer));

  // ---------- the page coming apart ----------
  // The first step onto a panel: the paper goes and the panels move apart, then the camera goes in to
  // the first one as they close up again, onto the page as it always is in Guided View.
  const SPREAD = 0.26; // how much further from the middle each panel goes
  const BACK_OFF = 0.8; // the camera steps back to fit them
  let turnEl = $state<HTMLDivElement>();
  let partedOn = "";
  let mending: (() => void) | undefined; // puts the page back at once
  let closeUp: (() => void) | undefined; // goes in to the first panel

  function takeApart() {
    const [L, cameraEl, wrap, steps] = [layout, camera, turnEl, c.steps];
    const pages = cameraEl ? [...cameraEl.querySelectorAll<HTMLImageElement>(":scope > img")] : [];
    const [out, pause] = [motionMs(340, 500), motionMs(520, 720)];
    c.apart = false;
    if (!L || !cameraEl || !wrap || !steps?.length || !out) return void (c.step = 0);
    const lit = 0.0025 * Math.max(L.W, L.H);
    const bits = document.createElement("div");
    bits.className = "bits";
    bits.setAttribute("aria-hidden", "true");
    Object.assign(bits.style, { position: "absolute", inset: "0" });
    const pct = (v: number) => `${(v * 100).toFixed(3)}%`;
    const runs = steps.flatMap((s) => {
      const src = pages[order.indexOf(s.page)];
      if (!s.panel || !src || !L.pages[s.page]) return [];
      const ring = outline(inSpread(s.page, s.panel, L), lit / L.W, lit / L.H);
      const [xs, ys] = [ring.map((q) => q[0]), ring.map((q) => q[1])];
      const [x, y] = [Math.min(...xs), Math.min(...ys)];
      const [w, h] = [Math.max(...xs) - x, Math.max(...ys) - y];
      if (w <= 0 || h <= 0) return [];
      const bit = document.createElement("div");
      Object.assign(bit.style, {
        position: "absolute",
        left: pct(x),
        top: pct(y),
        width: pct(w),
        height: pct(h),
        overflow: "hidden",
        clipPath: `polygon(${ring.map(([a, b]) => `${pct((a - x) / w)} ${pct((b - y) / h)}`).join(", ")})`,
      });
      const pic = document.createElement("img");
      pic.decoding = "sync";
      pic.src = src.currentSrc || src.src;
      pic.alt = "";
      const pg = L.pages[s.page];
      Object.assign(pic.style, { left: pct((pg.x / L.W - x) / w), top: pct(-y / h), width: pct(pg.w / L.W / w), height: pct(1 / h) });
      bit.appendChild(pic);
      bits.appendChild(bit);
      // From the middle of the page or spread, in shares of the panel's own size.
      const to = `translate(${pct(((x + w / 2 - 0.5) * SPREAD) / w)}, ${pct(((y + h / 2 - 0.5) * SPREAD) / h)})`;
      return [{ bit, to }];
    });
    // Over the dimming, whose edges would show as lines across the pieces.
    cameraEl.appendChild(bits);
    const apart = "cubic-bezier(.2,1.3,.4,1)";
    const glide = "cubic-bezier(0.65, 0, 0.35, 1)";
    const all: Animation[] = [];
    const run = (el: Element, frames: Keyframe[], o: KeyframeAnimationOptions) => all.push(el.animate(frames, { fill: "forwards", ...o }));
    for (const { bit, to } of runs) run(bit, [{ transform: "none" }, { transform: to }], { duration: out, easing: apart });
    for (const p of pages) run(p, [{ opacity: 1 }, { opacity: 0 }], { duration: out * 0.45, easing: "ease-out" });
    run(wrap, [{ scale: 1 }, { scale: BACK_OFF }], { duration: out, easing: "cubic-bezier(.3,0,.2,1)" });
    let timer: ReturnType<typeof setTimeout>;
    partedOn = key;
    mending = () => {
      clearTimeout(timer);
      mending = closeUp = undefined;
      bits.remove();
      all.forEach((a) => a.cancel());
    };
    closeUp = () => {
      clearTimeout(timer);
      closeUp = undefined;
      c.step = 0;
      c.part = 0;
      for (const { bit, to } of runs) run(bit, [{ transform: to }, { transform: "none" }], { duration: ms, easing: glide });
      // The page is back, dimmed round its first panel, before the pieces fade off it.
      for (const p of pages) run(p, [{ opacity: 0 }, { opacity: 0, offset: 0.55 }, { opacity: 1, offset: 0.72 }, { opacity: 1 }], { duration: ms, easing: "linear" });
      run(bits, [{ opacity: 1 }, { opacity: 1, offset: 0.68 }, { opacity: 0 }], { duration: ms, easing: "linear" });
      run(wrap, [{ scale: BACK_OFF }, { scale: 1 }], { duration: ms, easing: glide });
      timer = setTimeout(() => mending?.(), ms + 60);
    };
    timer = setTimeout(() => closeUp?.(), pause);
  }
  $effect(() => {
    c.takeApart = takeApart;
    return () => {
      c.takeApart = null;
      mending?.();
    };
  });
  // Without the look at the whole page first, it comes apart by itself once it's there.
  $effect(() => {
    if (prefs.guidedOverview || !c.apart || arriving || c.step >= 0 || !c.steps?.length || !cam || !order.every((i) => painted[i])) return;
    const t = setTimeout(takeApart, 120);
    return () => clearTimeout(t);
  });
  // Any other move puts the page back together at once; going on early just closes it up sooner.
  $effect(() => {
    const now = `${key}:${c.step}`;
    const card = c.endCard;
    untrack(() => {
      if (!mending) return;
      if (now === `${partedOn}:0` && !card) closeUp?.();
      else if (now !== `${partedOn}:-1` || card) mending();
    });
  });

  /** Scale baked into the layout: the camera's when sharp, none while it glides. */
  const k = $derived(crisp && view ? view.s : 1);

  // Once a spread is placed: turn easing on, and fly the cover in the first time.
  $effect(() => {
    if (!cam) return;
    const k = key;
    const first = camera?.querySelector("img") ?? undefined;
    img = first;
    let f2 = 0;
    const f1 = requestAnimationFrame(() => {
      f2 = requestAnimationFrame(() => {
        // Not while a page waits dimmed for its panels: they then come in placed, not glided to.
        if (!c.holding) settledKey = k;
        if (!announced && first) {
          announced = true;
          onready(first);
        }
      });
    });
    return () => {
      cancelAnimationFrame(f1);
      if (f2) cancelAnimationFrame(f2);
    };
  });

  function loaded(i: number, e: Event) {
    const el = e.currentTarget as HTMLImageElement;
    const url = pageUrl(c.id, i);
    c.dims[i] = { w: el.naturalWidth, h: el.naturalHeight };
    if (c.isWarm(i, url)) {
      c.noteDecoded(i, url, el, true);
      painted[i] = true;
      return;
    }
    el.decode().then(
      () =>
        requestAnimationFrame(() => {
          c.noteDecoded(i, url, el, true);
          painted[i] = true;
        }),
      () => (painted[i] = true),
    );
  }

  // ---------- pointer: tap zones, double-click a panel, drag and Ctrl+wheel to look around ----------
  // Detection isn't always right, so the camera can be moved by hand: drag to pan, Ctrl+wheel to
  // zoom. The next step glides back to the panels.
  let stageEl = $state<HTMLDivElement>();
  let clickTimer: ReturnType<typeof setTimeout> | undefined;
  let drag: { x: number; y: number; tx: number; ty: number; moved: boolean } | null = null;
  let panning = $state(false);

  /** The page under the pointer, and where on it (0–1 across and down). */
  function pointAt(e: MouseEvent) {
    const L = layout;
    if (!L || !camera) return null;
    const r = camera.getBoundingClientRect();
    const sx = ((e.clientX - r.left) / r.width) * L.W;
    const y = (e.clientY - r.top) / r.height;
    for (const [p, g] of Object.entries(L.pages)) {
      if (sx >= g.x && sx <= g.x + g.w) return { page: +p, x: (sx - g.x) / g.w, y };
    }
    return null;
  }

  // On a touch screen, a flick steps to the next or previous panel, as tapping that side does.
  const flick = swiper((side) => onzone(side));

  function down(e: PointerEvent) {
    flick.down(e);
    if (e.button === 0 && view) drag = { x: e.clientX, y: e.clientY, tx: view.tx, ty: view.ty, moved: false };
  }

  function up(e: PointerEvent) {
    if (flick.up(e) && drag) drag.moved = true;
  }

  function move(e: PointerEvent) {
    if (!drag || !(e.buttons & 1) || !view) return;
    const [dx, dy] = [e.clientX - drag.x, e.clientY - drag.y];
    if (!drag.moved && Math.hypot(dx, dy) < 5) return;
    drag.moved = true;
    panning = true;
    moving = false;
    view = { ...view, tx: drag.tx + dx, ty: drag.ty + dy };
  }

  // The wheel steps through the panels, one notch a step, as it turns pages outside Guided View.
  let wheelAt = 0;
  let wheelSum = 0;
  function wheel(e: WheelEvent) {
    e.preventDefault();
    if (!held(e)) {
      const now = performance.now();
      if (now - wheelAt > 400) wheelSum = 0;
      wheelAt = now;
      wheelSum += e.deltaY;
      if (Math.abs(wheelSum) < 120) return;
      wheelSum = 0;
      if (e.deltaY > 0) c.next();
      else c.prev();
      return;
    }
    const L = layout;
    if (!view || !L || !stageEl) return;
    const fit = Math.min(vw / L.W, vh / L.H) * 0.98;
    const s = Math.max(fit * 0.6, Math.min(fit * 8, view.s * (e.deltaY < 0 ? 1.15 : 1 / 1.15)));
    const f = s / view.s;
    const r = stageEl.getBoundingClientRect();
    const [mx, my] = [e.clientX - r.left, e.clientY - r.top];
    moving = false;
    crisp = false;
    view = { ...view, s, tx: mx - (mx - view.tx) * f, ty: my - (my - view.ty) * f };
    settleLater(++token);
  }

  // A click waits a moment in case it's the first of a double-click.
  function click(e: MouseEvent) {
    const dragged = drag?.moved;
    drag = null;
    panning = false;
    clearTimeout(clickTimer);
    if (dragged || e.detail > 1) return;
    const x = e.clientX / window.innerWidth;
    const z = x < 0.33 ? "left" : x > 0.67 ? "right" : "middle";
    clickTimer = setTimeout(() => onzone(z), DOUBLE_CLICK_MS);
  }

  function dblclick(e: MouseEvent) {
    clearTimeout(clickTimer);
    const p = pointAt(e);
    if (p) c.zoomInto(p.page, p.x, p.y);
  }
  $effect(() => () => clearTimeout(clickTimer));
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<div
  class="stage"
  class:panning
  bind:this={stageEl}
  bind:clientWidth={vw}
  bind:clientHeight={vh}
  onclick={click}
  ondblclick={dblclick}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={() => flick.cancel()}
  onwheel={wheel}
  role="presentation"
>
  {#key key}
    <div class="turn" bind:this={turnEl} in:turn out:turn>
      <div
        class="camera"
        bind:this={camera}
        class:ready={!!cam}
        class:animate={moving}
        style:--ms="{ms}ms"
        style:width="{(layout?.W ?? 0) * k}px"
        style:height="{(layout?.H ?? 0) * k}px"
        style:transform={view ? `translate(${view.tx}px, ${view.ty}px)${crisp ? "" : ` scale(${view.s})`}` : "none"}
      >
        {#each order as i (i)}
          <img
            src={pageUrl(c.id, i) + (retry ? `?retry=${retry}` : "")}
            decoding={c.isWarm(i, pageUrl(c.id, i)) ? "sync" : "async"}
            alt="Page {i + 1}"
            draggable="false"
            style:left="{(layout?.pages[i]?.x ?? 0) * k}px"
            style:width="{(layout?.pages[i]?.w ?? 0) * k}px"
            onload={(e) => loaded(i, e)}
            onerror={() => (failed = i)}
          />
        {/each}
        {#if view}
          <div class="dim" style:inset="-{DIM_BLEED}px" style:--dim={dim} style:clip-path={view.clip}></div>
        {/if}
      </div>
    </div>
  {/key}
  <PageStatus
    waiting={!cam}
    failed={failed !== null && order.includes(failed) ? failed : null}
    onretry={() => ((failed = null), retry++)}
  />
</div>

<style>
  .stage {
    /* Fingers pan and flick here, not the browser. */
    touch-action: none;
    position: absolute;
    inset: 0;
    overflow: hidden;
  }
  .stage.panning {
    cursor: grabbing;
  }
  .turn {
    position: absolute;
    inset: 0;
  }
  .camera {
    position: absolute;
    left: 0;
    top: 0;
    transform-origin: 0 0;
    opacity: 0;
  }
  .camera.ready {
    opacity: 1;
  }
  .camera.animate {
    transition: transform var(--ms) cubic-bezier(0.65, 0, 0.35, 1);
  }
  .camera img,
  .camera :global(.bits img) {
    position: absolute;
    top: 0;
    height: 100%;
    max-width: none;
    user-select: none;
    filter: var(--page-filter, none);
  }
  .dim {
    position: absolute;
    /* Everything but the stop, in the reader's background color. */
    background: color-mix(in srgb, var(--reader-bg) calc(var(--dim) * 100%), transparent);
    pointer-events: none;
  }
  /* On its own layer while it glides: its outline changing each frame then redraws only the
     dimming, not the page under it. */
  .camera.animate .dim {
    transition: clip-path var(--ms) cubic-bezier(0.65, 0, 0.35, 1);
    will-change: transform;
  }
</style>
