<script lang="ts">
  // Somewhere for books to go: a library on the left, and on the right one of its series or a new
  // one by name. With `whole`, only a library is picked (for moving a whole series). Used by Move to
  // and by Change on the review before adding.
  import { api, coverUrl, type SeriesSummary } from "$lib/api";
  import { lib } from "$lib/state.svelte";
  import Icon from "./Icon.svelte";

  let {
    libraryId = $bindable(null),
    picked = $bindable(null),
    newName = $bindable(null),
    whole = false,
    here = null,
    home = null,
    say = "",
  }: {
    libraryId: number | null;
    picked: SeriesSummary | null;
    newName: string | null;
    /** Only a library is picked. */
    whole?: boolean;
    /** The series the books are in now, marked as such. */
    here?: number | null;
    /** The library they're in now, marked as such. */
    home?: number | null;
    /** What a whole-series pick does, in words. */
    say?: string;
  } = $props();

  let series = $state<SeriesSummary[]>([]);
  let query = $state("");
  $effect(() => {
    const id = libraryId;
    series = [];
    if (id == null || whole) return;
    api.collection(id).then((v) => libraryId === id && (series = v.series));
  });
  const shown = $derived(
    series
      .filter((s) => !query.trim() || s.name.toLowerCase().includes(query.trim().toLowerCase()))
      .sort((a, b) => Number(b.id === here) - Number(a.id === here) || a.name.localeCompare(b.name))
      .slice(0, 60),
  );
  const exact = $derived(series.some((s) => s.name.toLowerCase() === query.trim().toLowerCase()));
  function focus(el: HTMLElement) {
    el.focus();
  }
</script>

<div class="pick">
  <div class="libs">
    {#each lib.collections as c (c.id)}
      <button class:on={c.id === libraryId} onclick={() => ((libraryId = c.id), (picked = null), (newName = null))}>
        {c.name}{#if c.id === home}<small>where {whole ? "it is" : "they are"}</small>{/if}
      </button>
    {/each}
  </div>
  <div class="list">
    {#if whole}
      <p class="say">{say}</p>
    {:else}
      <label class="search"><Icon name="search" size={15} /><input bind:value={query} use:focus spellcheck="false" placeholder="Find a series, or type a new one" /></label>
      {#each shown as s (s.id)}
        <button class="opt" class:on={picked?.id === s.id} onclick={() => ((picked = s), (newName = null))}>
          <span class="cov">{#if s.coverId}<img src={coverUrl(s.coverId)} alt="" />{/if}</span>
          <span class="nm">{s.name}</span>
          <span class="n">{s.count} {s.count === 1 ? "book" : "books"}{s.id === here ? " · where they are now" : ""}</span>
        </button>
      {/each}
      {#if query.trim() && !exact}
        <button class="opt new" class:on={newName === query.trim()} onclick={() => ((newName = query.trim()), (picked = null))}>
          <span class="cov plus"><Icon name="plus" size={14} /></span>
          <span class="nm">New series called "{query.trim()}"</span>
        </button>
      {/if}
      {#if !shown.length && !query.trim()}<p class="say">No series in this library yet. Type a name for a new one.</p>{/if}
    {/if}
  </div>
</div>

<style>
  .pick {
    display: grid;
    grid-template-columns: 170px 1fr;
    min-height: 320px;
    max-height: 50vh;
    border-top: 1px solid var(--line);
  }
  .libs {
    padding: 10px 0;
    overflow: auto;
    border-right: 1px solid var(--line);
  }
  .libs button {
    display: flex;
    flex-direction: column;
    width: 100%;
    padding: 9px 22px;
    color: var(--text-2);
    font-size: 14px;
    text-align: left;
  }
  .libs button.on {
    background: rgb(var(--fg) / 0.06);
    box-shadow: inset 3px 0 0 var(--text);
    color: var(--text);
  }
  .libs small {
    color: var(--text-3);
    font-size: 12px;
  }
  .list {
    padding: 12px 22px;
    overflow: auto;
  }
  .say {
    margin: 8px 0;
    color: var(--text-2);
    font-size: 14px;
    line-height: 1.55;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 38px;
    margin-bottom: 8px;
    padding: 0 14px;
    border-radius: 999px;
    background: rgb(var(--fg) / 0.06);
    color: var(--text-3);
  }
  .search input {
    flex: 1;
    border: 0;
    background: none;
    color: var(--text);
    font-size: 14px;
    outline: none;
  }
  .opt {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 7px 8px;
    border-radius: 4px;
    color: var(--text-2);
    font-size: 14px;
    text-align: left;
  }
  .opt:hover,
  .opt.on {
    background: rgb(var(--fg) / 0.08);
    color: var(--text);
  }
  .cov {
    display: grid;
    place-items: center;
    flex: none;
    width: 28px;
    aspect-ratio: 2 / 3;
    overflow: hidden;
    background: var(--track);
  }
  .cov img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .cov.plus {
    border: 1px dashed var(--text-3);
    background: none;
    color: var(--text-3);
  }
  .nm {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .n {
    color: var(--text-3);
    font-size: 12px;
    white-space: nowrap;
  }
</style>
