<script lang="ts">
  // A series (or one book) in a grid of covers: its cover, a run of books standing as a small pile
  // behind it, a slim bar that fills in once you start reading, and its name. A ribbon on the cover says
  // it's on your Want to read list.
  import Cover from "./Cover.svelte";

  let {
    coverId,
    ratio,
    books = 1,
    read = 0,
    name,
    detail,
    tag,
    stars = null,
    ribbon = false,
    tile,
    onclick,
    oncontextmenu,
  }: {
    coverId: number | null;
    ratio: number | null;
    /** How many books it holds: two or more stand behind the cover. */
    books?: number;
    /** How many of them are read. */
    read?: number;
    name: string;
    detail: string;
    /** A small paper label before the detail ("Book"). */
    tag?: string;
    /** Your stars for it, shown after the detail. */
    stars?: number | null;
    ribbon?: boolean;
    /** Marks its place in the grid, for a cover flying back to it. */
    tile?: string;
    onclick: (e: MouseEvent) => void;
    oncontextmenu?: (e: MouseEvent) => void;
  } = $props();
</script>

<button class="tile" data-nav data-tile={tile} {onclick} {oncontextmenu}>
  <span class="art">
    {#if books > 2}<span class="sheet far"></span>{/if}
    {#if books > 1}<span class="sheet"></span>{/if}
    <Cover id={coverId} {ratio} pages={null} />
    {#if ribbon}
      <svg class="ribbon" width="18" height="28" viewBox="0 0 18 28" role="img" aria-label="On your Want to read list">
        <path d="M1.5 0v26L9 20.5l7.5 5.5V0" style="fill: var(--paper); stroke: var(--ink)" stroke-width="1.5" stroke-linejoin="round" />
      </svg>
    {/if}
  </span>
  <span class="mark" class:blank={!read} title={read ? `${read} of ${books} read` : undefined}>
    {#if read > 0}<i style:width="{(read / books) * 100}%"></i>{/if}
  </span>
  <span class="cap">
    <span class="name">{name}</span>
    <span class="detail">{#if tag}<span class="tag">{tag}</span>{/if}{detail}{#if stars}<span class="stars" title="Your rating">{#if detail}<span class="sep">·</span>{/if}<svg width="11" height="11" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3.6l2.55 5.2 5.75.84-4.16 4.05.98 5.72L12 16.7l-5.12 2.7.98-5.72L3.7 9.64l5.75-.84z" /></svg>{Number.isInteger(stars) ? stars : stars.toFixed(1)}</span>{/if}</span>
  </span>
</button>

<style>
  .stars {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .stars svg {
    fill: currentColor;
  }
  .sep {
    margin: 0 6px;
    color: var(--text-3);
  }
  .tile {
    display: block;
    text-align: left;
    min-width: 0;
    padding: 18px 10px 4px;
    margin: -18px -10px -4px;
    content-visibility: auto;
    contain-intrinsic-size: auto 310px;
    overflow-clip-margin: 48px;
  }
  .art {
    position: relative;
    display: block;
    transition: transform var(--slow) var(--ease);
  }
  .art::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: var(--r-xs);
    box-shadow: var(--shadow-cover);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--slow) var(--ease);
  }
  /* The books behind the first: plain paper backs, stepping up and to the right. */
  .sheet {
    position: absolute;
    inset: 0;
    border-radius: var(--r-xs);
    background: var(--edge);
    box-shadow: 0 0 0 1px rgb(var(--fg) / 0.06);
    transform: translate(5px, -5px);
    transition: transform var(--slow) var(--ease);
  }
  .sheet.far {
    background: var(--edge-far);
    transform: translate(10px, -10px);
  }
  .tile:hover .sheet {
    transform: translate(7px, -7px);
  }
  .tile:hover .sheet.far {
    transform: translate(14px, -14px);
  }
  .tile:hover .art {
    transform: translateY(-4px);
  }
  .tile:hover .art::after {
    opacity: 1;
  }
  /* A paper bookmark, inked round its edge, tucked in over the top of the cover. */
  .ribbon {
    position: absolute;
    top: -5px;
    right: 12px;
    z-index: 1;
    filter: drop-shadow(0 2px 2px rgb(0 0 0 / 0.5));
  }
  /* A slim gray track; what you've read fills in from the left. */
  .mark {
    position: relative;
    display: block;
    height: 3px;
    margin-top: 10px;
    border-radius: var(--r-xs);
    background: var(--track);
    overflow: hidden;
  }
  .mark.blank {
    background: none;
  }
  .mark i {
    position: absolute;
    inset: 0 auto 0 0;
    background: var(--text);
  }
  .cap {
    display: block;
    height: 58px;
    margin-top: 13px;
  }
  .name {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font-size: var(--u-body);
    font-weight: 500;
    line-height: 1.3;
    color: var(--text);
  }
  .detail {
    display: block;
    margin-top: 3px;
    font-size: 12px;
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tag {
    display: inline-block;
    margin-right: 6px;
    padding: 0 5px;
    border-radius: var(--r-xs);
    background: var(--text);
    color: var(--bg);
    font-size: 12px;
    line-height: 1.4;
  }
</style>
