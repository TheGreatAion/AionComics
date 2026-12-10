<script lang="ts" module>
  /** How wide a box is: small for a yes or no, medium for most, large and wide for long lists. */
  export type SheetSize = "small" | "medium" | "large" | "wide";
</script>

<script lang="ts">
  // Every box set over the page: a comic panel with a thick ink border, a caption box in its
  // corner, a big title and a row of buttons along the bottom. Each box keeps its own Escape
  // handling (some step back before they close); clicking the dimmed page around it closes it.
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import { modal } from "$lib/modal";

  let {
    label,
    caption,
    title = "",
    sub = "",
    size = "medium",
    tall = false,
    top = false,
    long = false,
    closeTitle = "Close",
    onclose,
    head,
    children,
    foot,
  }: {
    /** What a screen reader calls the box. */
    label: string;
    /** The word in the caption box, as WHAT'S NEW or MOVE. */
    caption: string;
    title?: string;
    /** A line of small print under the title. */
    sub?: string;
    size?: SheetSize;
    /** The same height whatever is in it, for boxes whose steps would otherwise jump. */
    tall?: boolean;
    /** Over everything else, other boxes included. */
    top?: boolean;
    /** A title that runs long (a file's name, say), set a size smaller. */
    long?: boolean;
    closeTitle?: string;
    onclose: () => void;
    /** In place of the title and its line. */
    head?: Snippet;
    children?: Snippet;
    foot?: Snippet;
  } = $props();
</script>

<div class="scrim" class:top role="presentation" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="sheet {size}" class:tall role="dialog" aria-modal="true" aria-label={label} use:modal>
    <div class="caption">{caption}</div>
    <button class="ico x" title="{closeTitle} (Esc)" aria-label={closeTitle} onclick={onclose}><Icon name="close" size={16} /></button>
    {#if head || title}
      <div class="head">
        {#if head}{@render head()}{:else}
          <h2 class:long>{title}</h2>
          {#if sub}<p class="fine">{sub}</p>{/if}
        {/if}
      </div>
    {/if}
    <div class="content">{@render children?.()}</div>
    {#if foot}<div class="foot">{@render foot()}</div>{/if}
  </div>
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: var(--z-sheet);
    display: grid;
    place-items: center;
    background: rgba(6, 6, 6, 0.72);
    backdrop-filter: blur(18px);
    animation: fade var(--normal) var(--ease);
  }
  .scrim.top {
    z-index: var(--z-top);
  }
  .sheet {
    position: relative;
    display: flex;
    flex-direction: column;
    width: min(720px, calc(100vw - 48px));
    max-height: calc(100vh - 80px);
    border: 4px solid var(--panel-line);
    background: var(--raised);
    box-shadow: var(--shadow-sheet);
    animation: drop-in var(--normal) var(--ease) both;
  }
  .small {
    width: min(480px, calc(100vw - 48px));
  }
  .large {
    width: min(980px, calc(100vw - 48px));
  }
  .wide {
    width: min(1180px, calc(100vw - 48px));
  }
  .tall {
    height: min(760px, calc(100vh - 80px));
  }
  /* The caption box lands on its panel a beat after it. */
  .caption {
    position: absolute;
    top: -4px;
    left: -4px;
    z-index: 1;
    animation: caption-in var(--normal) var(--ease) var(--quick) both;
  }
  .x {
    position: absolute;
    top: 12px;
    right: 12px;
    z-index: 1;
  }
  .head {
    flex: none;
    padding: 54px 34px 16px;
  }
  .small .head {
    padding-bottom: 6px;
  }
  .head :global(h2) {
    margin: 0;
    font: 400 var(--t-big) / 0.94 var(--display);
    letter-spacing: 0.015em;
    overflow-wrap: anywhere;
  }
  .head h2.long {
    font-size: var(--t-mid);
    line-height: 0.95;
    letter-spacing: 0.02em;
  }
  .head :global(.fine) {
    margin: 10px 0 0;
    color: var(--text-3);
    font-size: var(--u-fine);
  }
  /* What's in between: scrolls when it runs past the window, unless a part of it scrolls itself. */
  .content {
    flex: 1 1 auto;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow-y: auto;
  }
  .foot {
    flex: none;
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 14px 34px 18px;
    border-top: 1px solid var(--line);
  }
  .foot :global(.fine) {
    color: var(--text-3);
    font-size: 12px;
  }
  .foot :global(.grow) {
    flex: 1;
  }
  .foot :global(.link) {
    flex: none;
    white-space: nowrap;
  }
</style>
