<script lang="ts">
  // Move to: books into another series (or a new one), or a whole series into another library.
  // The files move inside the comics folder under their own names, and everything about them
  // (your place, ratings, details) comes along. Done as a job, with Undo.
  import { api, type SeriesSummary } from "$lib/api";
  import { files } from "$lib/files.svelte";
  import { lib, nav, undoableWith } from "$lib/state.svelte";
  import Icon from "./Icon.svelte";
  import Sheet from "./Sheet.svelte";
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
    // A whole series starts with no library picked, so the box never offers the one it is in.
    libraryId = now?.series != null ? null : now?.library ?? lib.collections[0]?.id ?? null;
  });

  const library = $derived(lib.collections.find((c) => c.id === libraryId));
  const ready = $derived(!busy && (whole ? !!library && library.id !== m?.library : !!picked || !!newName));
  const target = $derived(whole ? (library && library.id !== m?.library ? library.name : "") : picked?.name ?? newName ?? "");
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
  <Sheet label="Move {m.title}" caption="Move" title={whole ? m.title : m.books!.length === 1 ? "1 book" : `${m.books!.length} books`} sub={whole ? "The whole series, into another library" : m.title} onclose={close}>
    <SeriesPicker bind:libraryId bind:picked bind:newName {whole} here={m.seriesId ?? null} home={m.library ?? null} {say} />
    {#if error}<p class="err"><Icon name="alert" size={14} />{error}</p>{/if}
    {#snippet foot()}
      <span class="fine">
        {#if target}The files move into {library?.name ?? ""}{whole ? "" : ` › ${target}`}. Their names stay the same, and your progress comes along.{:else}Their names stay the same, and your progress comes along.{/if}
      </span>
      <span class="grow"></span>
      <button class="link" onclick={close}>Cancel</button>
      <button class="pill" disabled={!ready} onclick={go}><Icon name="move" size={15} />{target ? `Move to ${target}` : "Move"}</button>
    {/snippet}
  </Sheet>
{/if}

<style>
  .err {
    display: flex;
    gap: 8px;
    margin: 0;
    padding: 10px 34px 0;
    font-size: var(--u-body);
  }
</style>
