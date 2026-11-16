<script lang="ts">
  // Move to: books into another series (or a new one), or a whole series into another library.
  // The files move inside the comics folder under their own names, and everything about them
  // (your place, ratings, details) comes along. Done as a job, with Undo.
  import { api, type SeriesSummary } from "$lib/api";
  import { files } from "$lib/files.svelte";
  import { lib, nav, undoableWith } from "$lib/state.svelte";
  import Icon from "./Icon.svelte";
  import SeriesPicker from "./SeriesPicker.svelte";

  const m = $derived(files.move);
  const whole = $derived(m?.series != null);
  let libraryId = $state<number | null>(null);
  let picked = $state<SeriesSummary | null>(null);
  let newName = $state<string | null>(null);
  let busy = $state(false);
  let error = $state("");

  $effect(() => {
    const now = files.move;
    picked = null;
    newName = null;
    error = "";
    libraryId = now?.library ?? lib.collections[0]?.id ?? null;
  });

  const library = $derived(lib.collections.find((c) => c.id === libraryId));
  const ready = $derived(!busy && (whole ? !!library && library.id !== m?.library : !!picked || !!newName));
  const target = $derived(whole ? library?.name ?? "" : picked?.name ?? newName ?? "");
  const say = $derived(
    m && library && library.id !== m.library ? `${m.title} moves into ${library.name}, folder and all. Nothing inside it is renamed.` : "Pick the library it should move to.",
  );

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
      <SeriesPicker bind:libraryId bind:picked bind:newName {whole} here={m.seriesId ?? null} home={m.library ?? null} {say} />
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
