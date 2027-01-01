<script lang="ts" module>
  /** A tablet held upright (a finger, not a mouse, so the PC's own window never counts). Kept in
   *  step with the same rule in Home.svelte's styles. */
  const UPRIGHT_TABLET = "(max-width: 1100px) and (orientation: portrait) and (pointer: coarse)";
  /** Reading from another device. `narrow`: a phone, or a tablet held upright, where there's no room
   *  for the panel beside the page: it lies over the page instead, and starts hidden. `phone`: a
   *  phone-sized screen, where covers and tools get smaller too. */
  const query = (q: string) => (typeof matchMedia === "function" ? matchMedia(q) : null);
  const phone = query("(max-width: 700px)");
  const small = query(`(max-width: 700px), ${UPRIGHT_TABLET}`);
  export const viewport = $state({ narrow: !!small?.matches, phone: !!phone?.matches });
  small?.addEventListener("change", () => (viewport.narrow = !!small?.matches));
  phone?.addEventListener("change", () => (viewport.phone = !!phone?.matches));

  /** Shown or hidden, remembered between sessions (Ctrl B, or the panel button). Set after `small`
   *  above, which `load` reads. */
  export const side = $state({ open: load() });

  function load() {
    if (small?.matches) return false;
    try {
      return localStorage.getItem("aion.side") !== "0";
    } catch {
      return true;
    }
  }

  /** How many things on the page reach in under the panel, whose glass then lets them show through. */
  export const beneath = $state({ count: 0 });

  /** The row comics are being dragged over ("series:12", "collection:3"), set by the drop zone. */
  export const dropOn = $state({ key: null as string | null });

  export function toggleSide() {
    side.open = !side.open;
    try {
      localStorage.setItem("aion.side", side.open ? "1" : "0");
    } catch {
      // Not remembered; it still toggles.
    }
  }
</script>

<script lang="ts">
  import { away } from "$lib/away.svelte";
  // A side panel for getting around fast: the books you're partway through, the series added
  // lately, and every collection opening into its series, with a filter over all of them. While
  // it's open it is the app's navigation: the top bar keeps only back, search, stats and settings.
  import { addMenu, adding } from "$lib/add.svelte";
  import { libraryMenu, seriesMenu } from "$lib/manage.svelte";
  import { api, progressOf, remote, type SeriesSummary } from "$lib/api";
  import { loadCollection, warmCollection } from "$lib/preload";
  import { lib, loadHome, nav, openReader, showMenu, undoable } from "$lib/state.svelte";
  import { printed } from "$lib/titles";
  import Icon from "./Icon.svelte";

  const READING = 8;
  const COLLATOR = new Intl.Collator(undefined, { numeric: true });

  const reading = $derived(lib.home ? lib.home.continueReading.slice(0, READING) : []);
  let series = $state.raw<Record<number, SeriesSummary[]>>({});
  let filter = $state("");
  let filterQuery = $state("");
  $effect(() => {
    const q = filter.trim();
    if (!q) {
      filterQuery = "";
      return;
    }
    const t = setTimeout(() => {
      filterQuery = q;
    }, 140);
    return () => clearTimeout(t);
  });
  // Which collections and sections are open, remembered.
  let opened = $state<Record<string, boolean>>(remembered());

  function remembered(): Record<string, boolean> {
    try {
      return JSON.parse(localStorage.getItem("aion.side.open") ?? "") ?? {};
    } catch {
      return { reading: true, added: true };
    }
  }
  function flip(key: string) {
    opened[key] = !opened[key];
    try {
      localStorage.setItem("aion.side.open", JSON.stringify(opened));
    } catch {
      // Not remembered.
    }
  }

  const route = $derived(nav.current);
  const here = (r: { name: string; id?: number }) =>
    route.name === r.name && (r.id === undefined || ("id" in route && route.id === r.id));

  // Fresh Continue reading data when the side panel is visible (shared with Home per `lib.version`).
  $effect(() => {
    void lib.version;
    if (side.open) loadHome().catch(() => {});
  });

  // Series lists load only when the panel is open and a collection is unfolded or the filter is used.
  const loading = new Set<number>();
  const loadedAt = new Map<number, number>();
  function need(id: number) {
    const version = lib.version;
    if (loadedAt.get(id) === version || loading.has(id)) return;
    loading.add(id);
    loadedAt.set(id, version);
    loadCollection(id, version)
      .then((v) => {
        series = { ...series, [id]: [...v.series].sort((a, b) => COLLATOR.compare(a.name, b.name)) };
      })
      .finally(() => {
        loading.delete(id);
        // The library changed again while this was on its way.
        if (lib.version !== version && side.open && (opened[`c${id}`] || !!filterQuery)) need(id);
      });
  }
  $effect(() => {
    void lib.version;
    if (!side.open) return;
    for (const c of lib.collections) if (opened[`c${c.id}`] || filterQuery) need(c.id);
  });

  const added = $derived(lib.recentlyAdded);

  const words = $derived(filterQuery.toLowerCase().split(/\s+/).filter(Boolean));
  const shownByCol = $derived.by(() => {
    const out: Record<number, SeriesSummary[]> = {};
    for (const c of lib.collections) {
      const list = series[c.id] ?? [];
      out[c.id] = words.length ? list.filter((s) => words.every((w) => `${s.name} ${printed(s.name)}`.toLowerCase().includes(w))) : list;
    }
    return out;
  });
  const anyFiltered = $derived(lib.collections.some((c) => (shownByCol[c.id]?.length ?? 0) > 0));

  // On the series page of this series (or of a book in it).
  const seriesHere = (id: number) => route.name === "series" && route.id === id;

  // Comics held over a folded collection for a moment open it, so a series inside can be aimed at.
  $effect(() => {
    const key = dropOn.key;
    if (!key?.startsWith("collection:") || opened[`c${key.slice(11)}`]) return;
    const t = setTimeout(() => flip(`c${key.slice(11)}`), 700);
    return () => clearTimeout(t);
  });
</script>

<!-- Always there, slid away when hidden, so it can glide in and out. -->
<aside class:open={side.open} class:dim={route.name === "home" && away.now} class:glass={viewport.narrow || beneath.count > 0} inert={!side.open} aria-label="Library">
  <!-- The panel's top is the window's top: where the app's name sits, and where it's dragged from. -->
  <div class="top" data-tauri-drag-region>
    <button class="ico" title="Hide the side panel (Ctrl+B)" aria-label="Hide the side panel" onclick={toggleSide}>
      <Icon name="sidebar" size={17} />
    </button>
    <button class="mark" onclick={() => nav.root({ name: "home" })}>AionComics</button>
  </div>

  <label class="find findbar">
    <Icon name="search" size={14} />
    <input bind:value={filter} placeholder="Find a series" aria-label="Find a series" spellcheck="false" />
    {#if filter}
      <button class="clear" aria-label="Clear" onclick={() => (filter = "")}><Icon name="close" size={12} /></button>
    {/if}
  </label>

  <div class="scroll">
    {#if !words.length}
      <button class="row home" class:on={here({ name: "home" })} onclick={() => nav.root({ name: "home" })}>Home</button>

      {#if reading.length}
        <button class="head" onclick={() => flip("reading")}>
          Continue reading<span class="chev" class:open={opened.reading}><Icon name="chevronRight" size={11} /></span>
        </button>
        {#if opened.reading}
          {#each reading as c (c.id)}
            <div
              class="book"
              class:on={seriesHere(c.seriesId)}
              class:dropping={dropOn.key === `series:${c.seriesId}`}
              data-drop="series:{c.seriesId}"
              role="group"
              oncontextmenu={(e) =>
                showMenu(e, [
                  { label: "Read", icon: "play", action: () => openReader(c.id) },
                  "separator",
                  { label: "Remove from Continue reading", icon: "close", action: () => undoable(`${printed(c.seriesName)} ${c.label} taken off`, () => api.hideFromReading(c.id)) },
                ])}
            >
              <button class="row" title="{printed(c.seriesName)} {c.label}" onclick={() => nav.go({ name: "series", id: c.seriesId, book: c.id })}>
                <span class="name">{printed(c.seriesName)}</span>
                <span class="sub">{c.label}</span>
                <i class="bar"><i style:width="{progressOf(c) * 100}%"></i></i>
              </button>
              <button class="play" data-ready={c.id} title="Read" aria-label="Read {printed(c.seriesName)} {c.label}" onclick={() => openReader(c.id)}>
                <Icon name="play" size={11} />
              </button>
            </div>
          {/each}
        {/if}
      {/if}

      {#if added.length}
        <button class="head" onclick={() => flip("added")}>
          Recently added<span class="chev" class:open={opened.added}><Icon name="chevronRight" size={11} /></span>
        </button>
      {/if}
      {#if opened.added}
        {#each added as s (s.id)}
          <button
            class="row"
            class:on={seriesHere(s.id)}
            class:dropping={dropOn.key === `series:${s.id}`}
            data-drop="series:{s.id}"
            onclick={() => nav.go({ name: "series", id: s.id })}
            oncontextmenu={(e) => seriesMenu(e, s, seriesHere(s.id))}
          >
            <span class="name">{printed(s.name)}</span>
          </button>
        {/each}
      {/if}
    {/if}

    <div class="head label">
      Library
      {#if !remote}
        <button class="fold new" title="New library" aria-label="New library" onclick={() => (adding.newLibrary = true)}>
          <Icon name="plus" size={13} />
        </button>
      {/if}
    </div>
    <!-- Your Want to read list, first among the libraries. -->
    {#if !words.length}
      <div class="coll" class:on={here({ name: "wanted" })}>
        <button class="row" onclick={() => nav.root({ name: "wanted" })}>
          <span class="name">Want to read</span>
          {#if lib.wanted}<span class="count">{lib.wanted}</span>{/if}
        </button>
        <span class="fold"></span>
      </div>
    {/if}
    {#each lib.collections as c (c.id)}
      {@const list = shownByCol[c.id] ?? []}
      {@const unfolded = opened[`c${c.id}`] || !!words.length}
      {#if !words.length || list.length}
        <div
          class="coll"
          class:on={here({ name: "collection", id: c.id })}
          class:dropping={dropOn.key === `collection:${c.id}`}
          data-drop="collection:{c.id}"
          role="group"
          oncontextmenu={(e) => libraryMenu(e, c, here({ name: "collection", id: c.id }))}
        >
          <button
            class="row"
            onpointerenter={() => warmCollection(c.id, lib.version, "high")}
            onfocus={() => warmCollection(c.id, lib.version, "high")}
            onclick={() => nav.root({ name: "collection", id: c.id })}
          >
            <span class="name">{c.name}</span>
            <span class="count">{words.length ? list.length : c.seriesCount}</span>
          </button>
          {#if unfolded && !remote}
            <button
              class="fold"
              title="Add a series to {c.name}"
              aria-label="Add a series to {c.name}"
              onclick={(e) => addMenu(e, { collection: c.id, title: c.name })}
            >
              <Icon name="plus" size={13} />
            </button>
          {/if}
          <button class="fold" aria-label={unfolded ? `Fold away ${c.name}` : `Show the series in ${c.name}`} onclick={() => flip(`c${c.id}`)}>
            <span class="chev" class:open={unfolded}><Icon name="chevronRight" size={12} /></span>
          </button>
        </div>
        {#if unfolded}
          <div class="list">
            {#each list as s (s.id)}
              <button
                class="row series"
                class:on={seriesHere(s.id)}
                class:done={s.count > 0 && s.readCount >= s.count}
                class:dropping={dropOn.key === `series:${s.id}`}
                data-drop="series:{s.id}"
                onclick={() => nav.go({ name: "series", id: s.id })}
                oncontextmenu={(e) => seriesMenu(e, s, seriesHere(s.id))}
              >
                <span class="name">{printed(s.name)}</span>
              </button>
            {/each}
          </div>
        {/if}
      {/if}
    {/each}
    {#if words.length && !anyFiltered}
      <p class="none">No series called that.</p>
    {/if}
  </div>
</aside>

<style>
  aside {
    position: fixed;
    top: 0;
    bottom: 0;
    left: 0;
    width: var(--side);
    z-index: var(--z-side);
    display: flex;
    flex-direction: column;
    background: var(--side-bg);
    box-shadow: inset -1px 0 0 rgb(var(--fg) / 0.04);
    transform: translateX(-100%);
    visibility: hidden;
    transition:
      transform var(--slow) var(--ease),
      visibility 0s linear var(--slow);
  }
  aside.open {
    transform: none;
    visibility: visible;
    transition:
      transform var(--slow) var(--ease),
      visibility 0s;
  }
  /* Home's lights are out while the comics drive is away: the panel is left dim beside them, until
     it's wanted. */
  aside > * {
    transition: opacity 0.5s;
  }
  aside.dim:not(:hover, :focus-within) > * {
    opacity: 0.35;
  }
  :global(:root[data-lights="back"]) aside > * {
    transition-delay: 0.9s;
  }
  /* Glass over the page on a phone, or over the shadow of a book's details. Else there's nothing
     underneath to blur, and blurring that anyway is most of the work of a scroll on a PC without
     graphics help. */
  aside.open.glass {
    backdrop-filter: blur(28px);
  }
  .top {
    flex: none;
    height: 64px;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 18px;
  }
  .mark {
    font-weight: 600;
    font-size: var(--u-body);
    letter-spacing: -0.01em;
  }
  /* The same quiet underline as the filter on a collection's page. */
  .find {
    flex: none;
    margin: 2px 20px 14px;
  }
  .clear {
    color: var(--text-3);
    display: flex;
  }
  .clear:hover {
    color: var(--text);
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    padding: 0 10px 32px;
    scrollbar-width: thin;
    scrollbar-color: transparent transparent;
  }
  .scroll:hover {
    scrollbar-color: var(--track) transparent;
  }
  .row {
    width: 100%;
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 5px 10px;
    border-radius: var(--r-md);
    text-align: left;
    color: var(--text-2);
    position: relative;
    transition:
      color var(--quick),
      background var(--quick);
  }
  .row:hover {
    color: var(--text);
  }
  .on > .row,
  .row.on {
    color: var(--text);
    background: rgb(var(--fg) / 0.07);
  }
  /* The row comics will go into when they're let go. */
  .dropping > .row,
  .row.dropping {
    color: var(--text);
    background: rgb(var(--fg) / 0.14);
    box-shadow: inset 0 0 0 1px rgb(var(--fg) / 0.28);
  }
  /* Home and the libraries, a little stronger than the series inside them. */
  .home,
  .coll .name {
    font-weight: 500;
    color: var(--text);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub,
  .count {
    flex: none;
    font-size: 12px;
    color: var(--text-3);
  }
  /* On the picked row's tint the faintest gray is too faint. */
  .on .sub,
  .on .count {
    color: var(--text-2);
  }
  /* Section titles in the big titles' face; everything under them is plain. */
  .head {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    margin: 28px 0 9px;
    padding: 0 10px;
    font: 400 var(--u-sub)/1 var(--display);
    letter-spacing: 0.045em;
    text-transform: uppercase;
    color: var(--text);
  }
  .head .chev {
    color: var(--text-3);
    opacity: 0;
    transition:
      opacity var(--normal),
      transform var(--normal) var(--ease);
  }
  /* The fold arrow shows when it matters: pointed at, or folded away. */
  .head:hover .chev,
  .head .chev:not(.open) {
    opacity: 1;
  }
  .chev {
    display: flex;
    transition: transform var(--normal) var(--ease);
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .book {
    position: relative;
  }
  .book .row {
    flex-wrap: wrap;
    padding-right: 32px;
    padding-bottom: 9px;
  }
  .bar {
    position: absolute;
    left: 10px;
    right: 32px;
    bottom: 3px;
    height: 2px;
    background: var(--track);
    border-radius: var(--r-xs);
  }
  .bar i {
    position: absolute;
    inset: 0 auto 0 0;
    background: var(--text-2);
    border-radius: var(--r-xs);
  }
  .play {
    position: absolute;
    right: 4px;
    top: 4px;
    width: 24px;
    height: 24px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    color: var(--text-3);
    opacity: 0;
    transition: opacity var(--quick);
  }
  .book:hover .play {
    opacity: 1;
  }
  .play:hover {
    color: var(--bg);
    background: var(--text);
  }
  .coll {
    display: flex;
    align-items: center;
  }
  .fold {
    flex: none;
    width: 26px;
    height: 28px;
    display: grid;
    place-items: center;
    color: var(--text-3);
  }
  .fold:hover {
    color: var(--text);
  }
  /* In line with the collections' own buttons below it. */
  .fold.new {
    margin-left: auto;
    margin-right: -10px;
    height: 20px;
  }
  .list {
    margin: 2px 0 10px;
  }
  .series {
    padding-left: 18px;
  }
  .series.done:not(.on) {
    color: var(--text-3);
  }
  .series.done:hover {
    color: var(--text);
  }
  .none {
    padding: 8px 10px;
    color: var(--text-3);
  }
</style>
