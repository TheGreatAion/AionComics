<script lang="ts">
  // The page's own scrollbar: a slim one that keeps clear of the window's buttons and round corners.
  // It shows while the page moves or the mouse is near the window's right edge, and takes no room.
  // The wheel, keys and touch scroll the page as ever; this only follows, and can be dragged.
  import { onMount } from "svelte";

  const NEAR = 48; // how close to the right edge the mouse brings it up
  const REST = 900; // how long it stays after the page stops
  const LEAST = 44;

  let track = $state<HTMLDivElement>();
  let thumb = $state<HTMLDivElement>();
  let shown = $state(false);
  let needed = $state(false);
  let held = $state(false);

  const page = () => document.documentElement;
  const far = () => page().scrollHeight - innerHeight;
  /** How far the thumb can slide. */
  const slide = () => (track && thumb ? track.clientHeight - thumb.offsetHeight : 0);

  onMount(() => {
    // A finger scrolls without one.
    if (!matchMedia("(pointer: fine)").matches) return;
    let near = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const rest = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        if (!near && !held) shown = false;
      }, REST);
    };
    const place = () => {
      if (!track || !thumb) return;
      needed = far() > 1;
      if (!needed) return;
      thumb.style.height = `${Math.max(LEAST, (track.clientHeight * innerHeight) / page().scrollHeight)}px`;
      thumb.style.transform = `translateY(${slide() * Math.min(1, scrollY / far())}px)`;
    };
    const onscroll = () => {
      place();
      shown = true;
      rest();
    };
    const onmove = (e: PointerEvent) => {
      const now = e.pointerType === "mouse" && e.clientX > innerWidth - NEAR && e.clientY > (track?.getBoundingClientRect().top ?? 0);
      if (now === near) return;
      near = now;
      if (near) {
        place();
        shown = true;
      } else rest();
    };
    const onleave = () => {
      near = false;
      rest();
    };
    addEventListener("scroll", onscroll, { passive: true });
    addEventListener("pointermove", onmove, { passive: true });
    page().addEventListener("pointerleave", onleave);
    // The page grew or shrank, or the bar along the bottom came or went.
    const sizes = new ResizeObserver(place);
    sizes.observe(document.body);
    if (track) sizes.observe(track);
    return () => {
      clearTimeout(timer);
      removeEventListener("scroll", onscroll);
      removeEventListener("pointermove", onmove);
      page().removeEventListener("pointerleave", onleave);
      sizes.disconnect();
    };
  });

  let from = { y: 0, at: 0 };
  function grab(e: PointerEvent) {
    if (e.button !== 0 || !track || !thumb) return;
    e.preventDefault();
    const box = thumb.getBoundingClientRect();
    // Pressed beside the thumb: it comes to the mouse first.
    if (e.clientY < box.top || e.clientY > box.bottom) {
      const to = e.clientY - track.getBoundingClientRect().top - box.height / 2;
      scrollTo(0, (Math.min(1, Math.max(0, to / slide())) || 0) * far());
    }
    from = { y: e.clientY, at: scrollY };
    held = true;
    track.setPointerCapture(e.pointerId);
  }
  function drag(e: PointerEvent) {
    if (held && slide() > 0) scrollTo(0, from.at + ((e.clientY - from.y) / slide()) * far());
  }
</script>

<div
  class="track"
  class:shown={shown && needed}
  class:held
  bind:this={track}
  onpointerdown={grab}
  onpointermove={drag}
  onpointerup={() => (held = false)}
  onpointercancel={() => (held = false)}
  aria-hidden="true"
>
  <div class="thumb" bind:this={thumb}></div>
</div>

<style>
  .track {
    position: fixed;
    /* Over the page and under the top bar, from below it down to the corner or a book's details. */
    z-index: calc(var(--z-bar) - 2);
    top: 76px;
    right: 0;
    bottom: calc(max(28px, var(--below)) + 12px);
    width: 16px;
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--normal);
  }
  .track.shown {
    opacity: 1;
    pointer-events: auto;
  }
  .thumb {
    position: relative;
    height: 44px;
  }
  .thumb::after {
    content: "";
    position: absolute;
    inset: 0 5px 0 auto;
    width: 4px;
    border-radius: var(--r-full);
    background: rgb(var(--fg) / 0.26);
    transition:
      width var(--quick),
      background var(--quick);
  }
  .track:hover .thumb::after,
  .held .thumb::after {
    width: 7px;
    background: rgb(var(--fg) / 0.42);
  }
</style>
