<script lang="ts">
  import { thumbUrl } from "$lib/api";
  import type { Ctl } from "./ctl.svelte";

  // The page line as a row of ticks, one per page (or per few pages in a long book). Hovering shows
  // the page under the pointer (or its spread, in double page mode); a click goes there and a drag scrubs.
  let { c }: { c: Ctl } = $props();

  const SPACING = 7; // fewest pixels between ticks before pages start sharing one

  let width = $state(0);
  let row = $state<HTMLDivElement>();
  let hoverPage = $state<number | null>(null);
  let hoverX = $state(0);
  // Debounced page for the preview image so fast scrubbing across dozens of ticks doesn't queue
  // dozens of on-demand thumbnail extractions.
  let thumbPage = $state<number | null>(null);
  let thumbTimer: ReturnType<typeof setTimeout> | undefined;
  let lastHoverAt = 0;
  let moveRaf = 0;
  let pendingX = 0;
  let dragging = false;
  let rowRect: DOMRect | null = null;
  $effect(() => {
    void width;
    rowRect = null;
  });
  $effect(() => () => {
    clearTimeout(thumbTimer);
    if (moveRaf) cancelAnimationFrame(moveRaf);
  });

  const per = $derived(Math.max(1, Math.ceil(c.count / Math.max(1, Math.floor(width / SPACING)))));
  const ticks = $derived.by(() => {
    const shown = c.shown;
    const [lo, hi] = [shown[0], shown[shown.length - 1]];
    const marks = new Set(c.bookmarks);
    const starts = new Set(c.chapters.map((ch) => ch.page));
    return Array.from({ length: Math.ceil(c.count / per) }, (_, i) => {
      const [a, b] = [i * per, Math.min(c.count, (i + 1) * per) - 1];
      let mark = false;
      let chapter = false;
      for (let p = a; p <= b; p++) {
        mark ||= marks.has(p);
        chapter ||= starts.has(p) && p > 0;
      }
      return { a, b, here: a <= hi && b >= lo, read: b < lo, mark, chapter };
    });
  });

  function pageAt(clientX: number) {
    const r = (rowRect ??= row!.getBoundingClientRect());
    let f = Math.min(1, Math.max(0, (clientX - r.left) / r.width));
    if (c.flipped) f = 1 - f;
    return { page: Math.min(c.last, Math.floor(f * c.count)), x: clientX - r.left };
  }

  function setHoverPage(page: number | null) {
    if (hoverPage === page) return;
    hoverPage = page;
    clearTimeout(thumbTimer);
    if (page === null) {
      thumbPage = null;
      return;
    }
    const now = performance.now();
    const fast = now - lastHoverAt < 90 && thumbPage !== null;
    lastHoverAt = now;
    if (!fast) {
      thumbPage = page;
    } else {
      thumbTimer = setTimeout(() => {
        thumbPage = page;
      }, 75);
    }
  }

  function enter() {
    if (row) rowRect = row.getBoundingClientRect();
  }
  function move(e: PointerEvent) {
    const at = pageAt(e.clientX);
    setHoverPage(at.page);
    pendingX = at.x;
    if (!moveRaf) {
      moveRaf = requestAnimationFrame(() => {
        moveRaf = 0;
        hoverX = pendingX;
      });
    }
    if (dragging && !c.shown.includes(at.page)) c.goTo(at.page);
  }
  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    if (row) rowRect = row.getBoundingClientRect();
    dragging = true;
    row!.setPointerCapture(e.pointerId);
    const at = pageAt(e.clientX);
    hoverX = at.x;
    setHoverPage(at.page);
    c.goTo(at.page);
  }
  function up(e: PointerEvent) {
    dragging = false;
    row?.releasePointerCapture(e.pointerId);
  }

  // The preview shows what a click would put on screen: in double page mode, the whole spread.
  const spread = $derived(hoverPage !== null ? c.spreadAt(hoverPage) : []);
  const thumbSpread = $derived(thumbPage !== null ? c.spreadAt(thumbPage) : spread);
  const PAGE_W = 87; // one page in the preview
  // Which chapter the hovered page is in.
  const hoverChapter = $derived.by(() => {
    if (hoverPage === null) return null;
    const h = hoverPage;
    const ch = c.chapters.findLast((x) => x.page <= h);
    return ch ? (ch.title ? `Ch. ${ch.number} · ${ch.title}` : `Ch. ${ch.number}`) : null;
  });
  const previewW = $derived(spread.length * PAGE_W + (spread.length - 1) * 2 + 8);
  // The preview stays inside the row, however near the ends the pointer is.
  const previewX = $derived(hoverPage !== null ? Math.min(width - previewW / 2, Math.max(previewW / 2, hoverX)) : 0);
</script>

<div
  class="ticks"
  class:flipped={c.flipped}
  bind:this={row}
  bind:clientWidth={width}
  onpointerenter={enter}
  onpointermove={move}
  onpointerdown={down}
  onpointerup={up}
  onpointerleave={() => !dragging && setHoverPage(null)}
  role="slider"
  tabindex="-1"
  aria-label="Page"
  aria-valuemin={1}
  aria-valuemax={c.count}
  aria-valuenow={c.page + 1}
>
  <!-- A line under the ticks, filled as far as you've read. -->
  <i class="rail"><i class="fill" style:transform="scaleX({c.count > 1 ? c.page / (c.count - 1) : 1})"></i></i>
  {#each ticks as t (t.a)}
    {@const hot = spread.some((p) => p >= t.a && p <= t.b)}
    <span class="tick" class:here={t.here} class:read={t.read} class:hot class:chapter={t.chapter}>
      {#if t.mark}<i class="mark"></i>{/if}
    </span>
  {/each}

  {#if hoverPage !== null}
    <div class="preview" style:transform="translate3d({previewX - previewW / 2}px, 0, 0)" style:width="{previewW}px">
      <div class="pages" class:flipped={c.flipped}>
        {#each thumbSpread as p (p)}<img src={thumbUrl(c.id, p)} alt="" draggable="false" decoding="async" />{/each}
      </div>
      <span class="fine">{spread.map((p) => p + 1).join("–")}</span>
      {#if hoverChapter}<span class="fine ch">{hoverChapter}</span>{/if}
    </div>
  {/if}
</div>

<style>
  .ticks {
    position: relative;
    flex: 1;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    cursor: pointer;
    touch-action: none;
  }
  .ticks.flipped {
    flex-direction: row-reverse;
  }
  .rail {
    position: absolute;
    left: 0;
    right: 0;
    top: 50%;
    height: 2px;
    margin-top: -1px;
    display: flex;
    border-radius: var(--r-full);
    background: var(--r-rule);
    pointer-events: none;
  }
  .flipped .rail {
    flex-direction: row-reverse;
  }
  .fill {
    width: 100%;
    border-radius: inherit;
    background: var(--r-unread);
    transform-origin: left center;
    transition: transform var(--normal) var(--ease);
  }
  .flipped .fill {
    transform-origin: right center;
  }
  .tick {
    position: relative;
    width: 1px;
    height: 5px;
    background: var(--r-unread);
    transition:
      height 0.2s var(--ease),
      background 0.2s;
  }
  .tick.read {
    background: var(--r-read);
  }
  /* Where a chapter starts: a taller tick. */
  .tick.chapter {
    height: 11px;
  }
  .tick.hot {
    height: 10px;
    background: var(--r-bright);
  }
  .tick.here {
    height: 14px;
    background: var(--text);
  }
  .mark {
    position: absolute;
    left: -1px;
    bottom: calc(100% + 4px);
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: var(--r-quiet);
  }
  .preview {
    position: absolute;
    left: 0;
    bottom: calc(100% + 14px);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    padding: 4px 4px 5px;
    border-radius: var(--r-md);
    background: var(--glass);
    box-shadow: var(--glass-edge), var(--shadow-pop);
    pointer-events: none;
  }
  .pages {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .pages.flipped {
    flex-direction: row-reverse;
  }
  .preview img {
    flex: 1;
    min-width: 0;
    min-height: 75px;
    border-radius: var(--r-xs);
    background: var(--r-bar);
  }
  .preview .fine {
    color: var(--r-bright);
    font-size: 12px;
  }
  .preview .ch {
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--r-quiet);
  }
</style>
