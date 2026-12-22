<script lang="ts">
  // Point at it: the part of the window under the pointer is outlined; a click picks it, and a
  // picture of the window with it outlined goes with the report. Nothing else is clicked meanwhile.
  import { onMount } from "svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { addPointed, grabWindow, placeName, rep } from "./report.svelte";
  import { describe } from "./describe";

  let box = $state<DOMRect | null>(null);
  let label = $state("");
  let picking = $state(false);

  // Something that does something comes first (a button, not the icon on it), then anything named.
  const ACTIVE = 'button, a, input, select, textarea, [role="button"], [role="tab"], [role="switch"], [role="radio"], [role="menuitem"], [role="slider"]';
  const NAMED = "img, h1, h2, h3, [aria-label], [title], li, section, .caption";

  function target(x: number, y: number): HTMLElement | null {
    for (const el of document.elementsFromPoint(x, y)) {
      if (!(el instanceof HTMLElement || el instanceof SVGElement) || el.closest(".rp-point")) continue;
      return ((el as Element).closest(ACTIVE) ?? (el as Element).closest(NAMED) ?? el) as HTMLElement;
    }
    return null;
  }

  function move(e: PointerEvent) {
    if (picking) return;
    const t = target(e.clientX, e.clientY);
    if (!t || t === document.body || t === document.documentElement) {
      box = null;
      return;
    }
    box = t.getBoundingClientRect();
    const place = placeName();
    label = [place, ...describe(t).filter((p) => p !== place)].join(" › ");
  }

  async function pick(e: MouseEvent) {
    if ((e.target as HTMLElement)?.closest?.(".rp-bar")) return;
    e.preventDefault();
    e.stopPropagation();
    if (picking || !box) return;
    picking = true;
    try {
      const shot = await grabWindow();
      await addPointed(label, shot);
    } catch {
      await addPointed(label, "");
    }
  }

  function stop() {
    rep.tool = null;
    rep.hidden = false;
  }

  // Everything the pointer would do to the window is caught first.
  function swallow(e: Event) {
    if ((e.target as HTMLElement)?.closest?.(".rp-bar")) return;
    e.preventDefault();
    e.stopPropagation();
  }
  function onkey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      stop();
    }
  }

  onMount(() => {
    const opts = { capture: true };
    addEventListener("pointermove", move, opts);
    addEventListener("click", pick, opts);
    for (const t of ["pointerdown", "pointerup", "mousedown", "mouseup", "dblclick", "contextmenu", "auxclick"]) addEventListener(t, swallow, opts);
    addEventListener("keydown", onkey, opts);
    return () => {
      removeEventListener("pointermove", move, opts);
      removeEventListener("click", pick, opts);
      for (const t of ["pointerdown", "pointerup", "mousedown", "mouseup", "dblclick", "contextmenu", "auxclick"]) removeEventListener(t, swallow, opts);
      removeEventListener("keydown", onkey, opts);
    };
  });
</script>

<div class="rp-point">
  {#if box}
    <div class="dim" style:left="{box.left - 3}px" style:top="{box.top - 3}px" style:width="{box.width + 6}px" style:height="{box.height + 6}px"></div>
    <div class="tag" style:left="{Math.min(box.left, innerWidth - 360)}px" style:top="{box.bottom + 14 > innerHeight - 50 ? box.top - 44 : box.bottom + 14}px">
      <Icon name="pointer" size={14} /><span>{label}</span>
    </div>
  {/if}
  <div class="rp-bar rp-hide-shot" role="status">
    <Icon name="pointer" size={16} />
    <span>{picking ? "Got it" : "Click the part you mean"}</span>
    <kbd>Esc</kbd><span class="q">to stop</span>
    <button class="pill small" onclick={stop}>Cancel</button>
  </div>
</div>

<style>
  .rp-point {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-top) + 10);
    pointer-events: none;
    cursor: crosshair;
  }
  .dim {
    position: fixed;
    border-radius: 6px;
    outline: 3px solid #f2c230;
    outline-offset: 2px;
    box-shadow:
      0 0 0 6px rgb(0 0 0 / 0.45),
      0 0 0 9999px rgb(0 0 0 / 0.5);
    transition:
      left 0.08s,
      top 0.08s,
      width 0.08s,
      height 0.08s;
  }
  .tag {
    position: fixed;
    display: flex;
    align-items: center;
    gap: 8px;
    max-width: 360px;
    padding: 7px 12px;
    background: #f2c230;
    color: #111;
    font-size: var(--u-fine);
    font-weight: 500;
    border-radius: 4px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tag span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rp-bar {
    position: fixed;
    top: 18px;
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 8px 8px 18px;
    border-radius: var(--r-full);
    background: var(--raised);
    border: 1px solid rgb(var(--fg) / 0.12);
    color: var(--text);
    box-shadow: var(--shadow-pop);
    font-size: 14px;
    pointer-events: auto;
    cursor: default;
  }
  .rp-bar kbd {
    font: 12px var(--mono);
    padding: 3px 7px;
    border: 1px solid var(--field-edge);
    border-radius: 4px;
    color: var(--text-2);
  }
  .q {
    color: var(--text-3);
    font-size: var(--u-body);
  }
</style>
