<script lang="ts">
  // A series (or one book) in a grid of covers: its cover, a run of books standing as a small pile
  // behind it, a slim bar that fills in once you start reading, and its name. A ribbon on the cover says
  // it's on your Want to read list.
  // Moving the mouse across the cover of a series looks through its books, left to right, their covers
  // turning like pages.
  import { api, coverUrl, remote } from "$lib/api";
  import { motionMs } from "$lib/look.svelte";
  import { lib } from "$lib/state.svelte";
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
    series,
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
    /** The series, whose books can be looked through. */
    series?: number;
    onclick: (e: MouseEvent) => void;
    oncontextmenu?: (e: MouseEvent) => void;
  } = $props();

  const LEAVES = 12;
  const REST_MS = 140; // the mouse only passing over a cover opens nothing
  const TURN_MS = 45; // between one cover turning and the next
  type Leaf = { id: number; label: string };
  let leaves = $state.raw<Leaf[]>([]);
  let at = $state(0);
  let art = $state<HTMLElement>();
  let target = 0;
  let inside = false;
  let resting: ReturnType<typeof setTimeout> | undefined;
  let turning: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => (clearTimeout(resting), clearTimeout(turning)));

  function enter(e: PointerEvent) {
    if (remote || e.pointerType !== "mouse" || series === undefined || books < 2 || !motionMs(1, 1)) return;
    inside = true;
    looked = false;
    aim(e);
  }
  // Only once the mouse is moved here: a page opening under one that's lying still asks for nothing.
  let looked = false;
  function move(e: PointerEvent) {
    if (!inside) return;
    aim(e);
    if (looked || (!e.movementX && !e.movementY)) return;
    looked = true;
    clearTimeout(resting);
    resting = setTimeout(look, REST_MS);
  }
  async function look() {
    if (leaves.length || series === undefined) return;
    const version = lib.version;
    const all = await api.seriesCovers(series, LEAVES).catch(() => [] as Leaf[]);
    // The cover already showing comes first, whatever else does.
    const rest = all.filter((l) => l.id !== coverId);
    if (rest.length === all.length || !rest.length) return;
    await Promise.all(
      rest.map((l) => {
        const img = new Image();
        img.src = coverUrl(l.id);
        return img.decode().catch(() => {});
      }),
    );
    if (!inside || version !== lib.version) return;
    leaves = [all.find((l) => l.id === coverId)!, ...rest];
    at = 0;
    turn();
  }
  let across = 0;
  function aim(e: PointerEvent) {
    const r = art?.getBoundingClientRect();
    if (r) across = Math.min(0.999, Math.max(0, (e.clientX - r.left) / r.width));
    turn();
  }
  function turn() {
    if (!leaves.length || turning) return;
    target = inside ? Math.floor(across * leaves.length) : 0;
    if (at === target) {
      // Closed again: gone once the last cover has swung back.
      if (!inside) turning = setTimeout(() => ((turning = undefined), inside ? turn() : (leaves = [])), 260);
      return;
    }
    at += Math.sign(target - at);
    turning = setTimeout(() => ((turning = undefined), turn()), TURN_MS);
  }
  function leave() {
    inside = false;
    clearTimeout(resting);
    turn();
  }
  function press(e: MouseEvent) {
    // The cover that goes along to the series' page is its first.
    inside = false;
    clearTimeout(resting);
    leaves = [];
    onclick(e);
  }
</script>

<button class="tile" data-nav data-tile={tile} onclick={press} {oncontextmenu}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <span class="art" bind:this={art} onpointerenter={enter} onpointermove={move} onpointerleave={leave}>
    {#if books > 2}<span class="sheet far"></span>{/if}
    {#if books > 1}<span class="sheet"></span>{/if}
    <Cover id={coverId} {ratio} pages={null} />
    {#if leaves.length}
      <span class="leaves" aria-hidden="true">
        {#each leaves as l, i (l.id)}
          <img src={coverUrl(l.id)} alt="" decoding="sync" draggable="false" class:turned={i < at} style:z-index={leaves.length - i} />
        {/each}
        {#if leaves[at].label}<span class="which">{leaves[at].label}</span>{/if}
      </span>
    {/if}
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
  /* The covers looked through: a stack, each turning away on its left edge to show the next. */
  .leaves {
    position: absolute;
    inset: 0;
    z-index: 0;
    perspective: 900px;
  }
  .leaves img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: var(--r-xs);
    transform-origin: 0 50%;
    backface-visibility: hidden;
    transition:
      transform 0.24s cubic-bezier(0.4, 0, 0.3, 1),
      opacity 0.24s cubic-bezier(0.7, 0, 1, 1);
  }
  .leaves img.turned {
    transform: rotateY(-112deg);
    opacity: 0;
  }
  .which {
    position: absolute;
    left: -4px;
    bottom: 10px;
    z-index: 40;
    max-width: calc(100% - 12px);
    padding: 6px 9px 3px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    background: var(--caption-bg);
    color: var(--caption-ink);
    border: 2px solid var(--caption-edge);
    font: 400 17px/1 var(--display);
    letter-spacing: 0.04em;
    text-transform: uppercase;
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
