<script lang="ts">
  import { thumbUrl } from "$lib/api";
  import type { Ctl } from "./ctl.svelte";
  import { chapterName } from "./actions";

  let { c }: { c: Ctl } = $props();
  let strip = $state<HTMLDivElement>();
  const pages = $derived(Array.from({ length: c.count }, (_, i) => i));
  const starts = $derived(new Map(c.chapters.map((ch) => [ch.page, ch])));
  const bookmarked = $derived(new Set(c.bookmarks));
  const ITEM_W = 90;
  const OVERSCAN = 12;
  let winLo = $state(0);
  let winHi = $state(40);
  let scrollRaf = 0;

  function updateWindow() {
    const el = strip;
    if (!el) return;
    const vw = el.clientWidth || 1000;
    const dist = Math.abs(el.scrollLeft);
    const first = Math.max(0, Math.floor(dist / ITEM_W) - OVERSCAN);
    const last = Math.min(c.count - 1, Math.ceil((dist + vw) / ITEM_W) + OVERSCAN);
    winLo = first;
    winHi = last;
  }

  function onscroll() {
    if (scrollRaf) return;
    scrollRaf = requestAnimationFrame(() => {
      scrollRaf = 0;
      updateWindow();
    });
  }

  $effect(() => () => {
    if (scrollRaf) cancelAnimationFrame(scrollRaf);
  });

  // Keep the current page in the middle of the strip.
  $effect(() => {
    const p = c.page;
    winLo = Math.min(winLo, Math.max(0, p - OVERSCAN));
    winHi = Math.max(winHi, Math.min(c.count - 1, p + OVERSCAN));
    const el = strip?.children[p] as HTMLElement | undefined;
    el?.scrollIntoView({ inline: "center", block: "nearest", behavior: "smooth" });
    requestAnimationFrame(updateWindow);
  });
</script>

<div class="flow" bind:this={strip} class:rtl={c.flipped} {onscroll} onwheel={(e) => strip && (strip.scrollLeft += e.deltaY)}>
  {#each pages as i (i)}
    {@const ch = starts.get(i)}
    <button class:on={c.shown.includes(i)} class:starts={!!ch} onclick={() => c.goTo(i)} title={ch ? `${chapterName(ch)}, page ${i + 1}` : `Page ${i + 1}`}>
      {#if starts.size}<span class="chmark fine">{ch ? `Ch. ${ch.number}` : ""}</span>{/if}
      {#if i >= winLo && i <= winHi}
        <img src={thumbUrl(c.id, i)} alt="" loading="lazy" decoding="async" draggable="false" />
      {:else}
        <span class="ph" aria-hidden="true"></span>
      {/if}
      <span class="fine">{i + 1}{#if bookmarked.has(i)}&ensp;●{/if}</span>
    </button>
  {/each}
</div>

<style>
  .flow {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 36px;
    z-index: var(--rz-strip);
    display: flex;
    gap: 10px;
    padding: 14px 28px 10px;
    overflow-x: auto;
    scrollbar-width: none;
    background: var(--glass);
    backdrop-filter: var(--glass-blur);
    box-shadow: var(--glass-edge);
    animation: rise 0.3s var(--ease);
  }
  .flow::-webkit-scrollbar {
    display: none;
  }
  .flow.rtl {
    flex-direction: row-reverse;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(12px);
    }
  }
  button {
    flex: none;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
  }
  img,
  .ph {
    height: 120px;
    width: auto;
    min-width: 78px;
    background: var(--r-bar);
    border-radius: var(--r-xs);
    outline: 1px solid transparent;
    outline-offset: 2px;
  }
  button:hover img {
    outline-color: var(--r-quiet);
  }
  button.on img {
    outline-color: var(--text);
  }
  .fine {
    color: var(--text-2);
    font-size: 12px;
  }
  /* Over the first page of each chapter; the same height empty elsewhere, so pages line up. */
  .chmark {
    align-self: stretch;
    min-height: 16px;
    padding-left: 6px;
    border-left: 1px solid transparent;
    color: var(--text);
    white-space: nowrap;
  }
  button.starts .chmark {
    border-left-color: var(--text-2);
  }
</style>
