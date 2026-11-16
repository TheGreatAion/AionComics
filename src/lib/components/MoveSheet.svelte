<script lang="ts">
  // Move to: books into another series (or a new one), or a whole series into another library.
  // The files move inside the comics folder under their own names, and everything about them
  // (your place, ratings, details) comes along. Done as a job, with Undo.
  import { api, coverUrl, type SeriesSummary } from "$lib/api";
  import { files } from "$lib/files.svelte";
  import { lib, nav, undoableWith } from "$lib/state.svelte";
  import Icon from "./Icon.svelte";

  const m = $derived(files.move);
  const whole = $derived(m?.series != null);
  let libraryId = $state<number | null>(null);
  let series = $state<SeriesSummary[]>([]);
  let query = $state("");
  let picked = $state<SeriesSummary | null>(null);
  let newName = $state<string | null>(null);
  let busy = $state(false);
  let error = $state("");

  $effect(() => {
    const now = files.move;
    query = "";
    picked = null;
    newName = null;
    error = "";
    libraryId = now?.library ?? lib.collections[0]?.id ?? null;
  });
  $effect(() => {
    const id = libraryId;
    series = [];
    if (id == null || whole) return;
    api.collection(id).then((v) => libraryId === id && (series = v.series));
  });

  const shown = $derived(
    series
      .filter((s) => !query.trim() || s.name.toLowerCase().includes(query.trim().toLowerCase()))
      .sort((a, b) => Number(b.id === m?.seriesId) - Number(a.id === m?.seriesId) || a.name.localeCompare(b.name))
      .slice(0, 60),
  );
  const exact = $derived(series.some((s) => s.name.toLowerCase() === query.trim().toLowerCase()));
  const library = $derived(lib.collections.find((c) => c.id === libraryId));
  const ready = $derived(!busy && (whole ? !!library && library.id !== m?.library : !!picked || !!newName));
  const target = $derived(whole ? library?.name ?? "" : picked?.name ?? newName ?? "");

  function close() {
    files.move = null;
  }
  async function go() {
    if (!m || !ready) return;
    busy = true;
    error = "";
    const what = whole ? m.title : m.books!.length === 1 ? m.title : `${m.books!.length} books`;
    const title = `${what} to ${target}`;
    try {
      await undoableWith(
        `Moved ${title}`,
        () =>
          api.queueMove(
            whole
              ? { series: m.series, library: libraryId! }
              : { books: m.books, toSeries: picked?.id, name: newName ?? undefined, library: libraryId ?? undefined },
            title,
          ),
        (job) => api.queueUndo({ job }, what).then(() => {}),
      );
      close();
      if (whole) nav.root({ name: "collection", id: libraryId! });
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  function onkey(e: KeyboardEvent) {
    if (m && e.key === "Escape") {
      e.stopPropagation();
      close();
    }
  }
  function focus(el: HTMLElement) {
    el.focus();
  }
</script>

<svelte:window onkeydowncapture={onkey} />

{#if m}
  <div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && close()}>
    <div class="sheet" role="dialog" aria-modal="true" aria-label="Move {m.title}">
      <div class="caption">Move</div>
      <button class="ico x" title="Close (Esc)" aria-label="Close" onclick={close}><Icon name="close" size={16} /></button>
      <div class="head">
        <h2>{whole ? m.title : m.books!.length === 1 ? "1 book" : `${m.books!.length} books`}</h2>
        <p class="fine">{whole ? "The whole series, into another library" : m.title}</p>
      </div>
      <div class="pick">
        <div class="libs">
          {#each lib.collections as c (c.id)}
            <button class:on={c.id === libraryId} onclick={() => ((libraryId = c.id), (picked = null), (newName = null))}>
              {c.name}{#if whole && c.id === m.library}<small>where it is</small>{/if}
            </button>
          {/each}
        </div>
        <div class="list">
          {#if whole}
            <p class="say">
              {#if library && library.id !== m.library}
                {m.title} moves into {library.name}, folder and all. Nothing inside it is renamed.
              {:else}
                Pick the library it should move to.
              {/if}
            </p>
          {:else}
            <label class="search"><Icon name="search" size={15} /><input bind:value={query} use:focus spellcheck="false" placeholder="Find a series" /></label>
            {#each shown as s (s.id)}
              <button class="opt" class:on={picked?.id === s.id} onclick={() => ((picked = s), (newName = null))}>
                <span class="cov">{#if s.coverId}<img src={coverUrl(s.coverId)} alt="" />{/if}</span>
                <span class="nm">{s.name}</span>
                <span class="n">{s.count} {s.count === 1 ? "book" : "books"}{s.id === m.seriesId ? " · where they are now" : ""}</span>
              </button>
            {/each}
            {#if query.trim() && !exact}
              <button class="opt new" class:on={newName === query.trim()} onclick={() => ((newName = query.trim()), (picked = null))}>
                <span class="cov plus"><Icon name="plus" size={14} /></span>
                <span class="nm">New series called "{query.trim()}"</span>
              </button>
            {/if}
          {/if}
        </div>
      </div>
      {#if error}<p class="err"><Icon name="alert" size={14} />{error}</p>{/if}
      <div class="foot">
        <span class="fine">
          {#if target}The files move into {library?.name ?? ""}{whole ? "" : ` › ${target}`}. Their names stay the same, and your progress comes along.{:else}Their names stay the same, and your progress comes along.{/if}
        </span>
        <span class="grow"></span>
        <button class="link" onclick={close}>Cancel</button>
        <button class="pill" disabled={!ready} onclick={go}><Icon name="move" size={15} />{target ? `Move to ${target}` : "Move"}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 160;
    display: grid;
    place-items: center;
    background: rgba(6, 6, 6, 0.72);
    backdrop-filter: blur(18px);
    animation: fade var(--normal) var(--ease);
  }
  .sheet {
    position: relative;
    display: flex;
    flex-direction: column;
    width: min(760px, calc(100vw - 48px));
    max-height: calc(100vh - 80px);
    border: 4px solid var(--ink);
    background: var(--raised);
    box-shadow: 0 30px 80px rgba(0, 0, 0, 0.7);
    animation: drop-in var(--normal) var(--ease);
  }
  .sheet > .caption {
    position: absolute;
    top: -4px;
    left: -4px;
  }
  .x {
    position: absolute;
    top: 12px;
    right: 12px;
  }
  .head {
    padding: 54px 34px 16px;
  }
  h2 {
    margin: 0;
    font: 400 58px / 0.9 var(--display);
    letter-spacing: 0.02em;
    overflow-wrap: anywhere;
  }
  .head .fine {
    margin: 10px 0 0;
    color: var(--text-3);
    font-size: 13px;
  }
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
  .err {
    display: flex;
    gap: 8px;
    margin: 0;
    padding: 10px 34px 0;
    font-size: 13px;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 14px 34px 18px;
    border-top: 1px solid var(--line);
  }
  .foot .fine {
    color: var(--text-3);
    font-size: 12px;
  }
  .grow {
    flex: 1;
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    height: 40px;
    padding: 0 20px;
    border-radius: 999px;
    background: var(--text);
    color: var(--bg);
    font-size: 14px;
    white-space: nowrap;
  }
  .pill:disabled {
    opacity: 0.35;
    pointer-events: none;
  }
</style>
