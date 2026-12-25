<script lang="ts">
  // The reading direction of each series in a library, for the ones that go another way than the rest.
  import { api, type SeriesSummary } from "$lib/api";
  import { DIRECTIONS, type Direction } from "$lib/manage.svelte";
  import { printed } from "$lib/titles";
  import DirectionPick from "./DirectionPick.svelte";
  import Icon from "./Icon.svelte";
  import Sheet from "./Sheet.svelte";

  let { id, name, library, onclose }: { id: number; name: string; /** How the library itself reads. */ library: Direction; onclose: () => void } = $props();

  let series = $state.raw<SeriesSummary[]>([]);
  let typed = $state("");
  let error = $state("");
  const shown = $derived(series.filter((s) => s.name.toLowerCase().includes(typed.trim().toLowerCase())));

  const load = () => api.collection(id).then((c) => (series = c.series)).catch((e) => (error = String(e)));
  $effect(() => void load());

  async function pick(s: SeriesSummary, d: Direction) {
    error = "";
    // The library's own way needs no exception.
    const reading = d === library ? null : d;
    try {
      await api.setSeriesReading(s.id, reading);
      series = series.map((x) => (x.id === s.id ? { ...x, reading } : x));
    } catch (e) {
      error = String(e);
    }
  }
  function onkeydown(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    onclose();
  }
</script>

<svelte:window onkeydowncapture={onkeydown} />

<Sheet label="Reading direction" caption="Reading direction" title={name} sub="Set a series here if it reads a different way from the rest." tall={series.length > 8} long {onclose}>
  {#if series.length > 8}
    <label class="find"><Icon name="search" size={16} /><input bind:value={typed} placeholder="Find a series" aria-label="Find a series" spellcheck="false" /></label>
  {/if}
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  <ul>
    {#each shown as s (s.id)}
      {@const now = s.reading ?? library}
      <li>
        <span class="name">{printed(s.name)}<small>{DIRECTIONS.find((d) => d.key === now)?.name}</small></span>
        <DirectionPick value={now} of={printed(s.name)} onpick={(d) => pick(s, d)} />
      </li>
    {:else}
      {#if typed}<li class="none">No series called that</li>{/if}
    {/each}
  </ul>
  {#snippet foot()}<span class="grow"></span><button class="btn" onclick={onclose}>Done</button>{/snippet}
</Sheet>

<style>
  .find {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 0 34px 10px;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--field-edge);
    color: var(--text-2);
  }
  .find:focus-within {
    border-color: var(--text);
  }
  .find input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: none;
    color: var(--text);
    outline: none;
  }
  ul {
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: 0 34px 16px;
    overflow-y: auto;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
    padding: 9px 0;
    border-bottom: 1px solid var(--line);
    font-size: var(--u-body);
    /* A big library's list: rows out of sight aren't drawn. */
    content-visibility: auto;
    contain-intrinsic-size: auto 56px;
  }
  .name {
    min-width: 0;
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  small {
    display: block;
    margin-top: 2px;
    color: var(--text-2);
    font-size: 12px;
    font-weight: 400;
  }
  .none {
    color: var(--text-2);
  }
  .err {
    margin: 0 34px 10px;
    color: var(--danger-text);
    font-size: var(--u-body);
  }
</style>
