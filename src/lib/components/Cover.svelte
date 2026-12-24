<script lang="ts">
  import { coverUrl } from "$lib/api";
  import { isDecoded, markDecoded } from "$lib/preload";

  // ratio = height / width; reserving it up front keeps rows from jumping.
  let {
    id,
    ratio = null,
    width,
    pages,
    eager = false,
  }: {
    id: number | null | undefined;
    ratio?: number | null;
    /** Fixed width in px; otherwise the cover fills its column. */
    width?: number;
    /**
     * Draw it as a book: a spine down the left and the edge of its pages on the right, as thick as
     * its page count (null when that isn't known: a slim book). Left out, it's a flat picture.
     */
    pages?: number | null;
    /** Fetch immediately without waiting for lazy-loading intersection checks (for above-the-fold Home covers). */
    eager?: boolean;
  } = $props();

  let img = $state<HTMLImageElement>();
  const url = $derived(id != null ? coverUrl(id) : null);
  const preDecoded = $derived(isDecoded(url));
  // Which cover has finished loading. Keyed by id rather than reset on change: a cached image can
  // finish before any reset runs, and a reset would then hide it for good.
  let loadedId = $state<number | null>(null);
  let instantId = $state<number | null>(null);
  const loaded = $derived(preDecoded || (loadedId === id && id != null));
  const instant = $derived(preDecoded || (instantId === id && id != null));
  // Odd scans (spines, double-wide covers) fall back to a normal book shape.
  const shape = $derived(ratio && ratio > 0.9 && ratio < 2.1 ? ratio : 1.5);

  // How thick the page edge is: about 1px per 55 pages on a 150px-wide cover, scaled purely in CSS
  // with the cover's width so an omnibus looks heavy beside a single issue without ResizeObservers.
  const book = $derived(pages !== undefined);
  const edge = $derived(book ? `clamp(2px, ${(((pages ?? 60) / 55 / 150) * 100).toFixed(3)}%, 16px)` : null);

  // A cover loaded ahead of scrolling to it is just there when you arrive: fading in covers nobody
  // can see was a good part of the work of scrolling a library.
  function unseen(el: HTMLElement) {
    const r = el.getBoundingClientRect();
    return r.bottom < 0 || r.top > innerHeight || r.right < 0 || r.left > innerWidth;
  }

  // An image can be complete before its load listener is attached.
  $effect.pre(() => {
    if (img?.complete && img.naturalWidth > 0 && id != null) {
      markDecoded(url);
      instantId = id;
      loadedId = id;
    }
  });
</script>

<div
  class="cover"
  class:book
  style:aspect-ratio="1 / {shape}"
  style:width={width ? `${width}px` : undefined}
  style:--edge={edge ?? undefined}
>
  <div class="face">
    {#if id != null}
      {#key id}
        <img
          bind:this={img}
          src={url!}
          alt=""
          loading={eager ? "eager" : "lazy"}
          decoding="async"
          draggable="false"
          class:loaded
          class:instant
          onload={() => {
            markDecoded(url);
            if (img && unseen(img)) instantId = id;
            loadedId = id;
          }}
        />
      {/key}
    {/if}
  </div>
  {#if book}<div class="pages" aria-hidden="true"></div>{/if}
</div>

<style>
  .cover {
    position: relative;
    width: 100%;
    flex: none;
    border-radius: var(--r-xs);
  }
  .face {
    position: absolute;
    inset: 0;
    overflow: hidden;
    border-radius: inherit;
    background: var(--raised);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0;
    transition: opacity var(--slow);
  }
  img.loaded {
    opacity: 1;
  }
  img.instant {
    opacity: 1;
    transition: none;
  }
  /* The spine: where a real cover folds round, a soft crease down the left. */
  .book .face::after {
    content: "";
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: 6%;
    background: linear-gradient(to right, rgba(0, 0, 0, 0.38), rgba(0, 0, 0, 0.08) 55%, rgba(255, 255, 255, 0.07) 70%, transparent);
    pointer-events: none;
  }
  /* The block of pages showing past the cover's right edge, a shade inset top and bottom. */
  .pages {
    position: absolute;
    top: 2px;
    bottom: 1px;
    left: 100%;
    width: var(--edge);
    border-radius: 0 var(--r-xs) var(--r-xs) 0;
    background: repeating-linear-gradient(to right, #cac6bb 0 2px, #b8b3a6 2px 3px);
    box-shadow:
      inset -1px 0 0 rgba(0, 0, 0, 0.22),
      inset 0 1px 0 rgba(255, 255, 255, 0.34);
  }
</style>
