<script lang="ts">
  // The first thing anyone sees: where their comics are (or a fresh start), then what was found there
  // and how the folders were read, with a way to correct that.
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, type CollectionSummary } from "$lib/api";
  import RestoreDialog from "$lib/components/RestoreDialog.svelte";
  import { chooseBackup } from "$lib/backups";
  import Icon from "$lib/components/Icon.svelte";
  import { lib, sheets } from "$lib/state.svelte";

  const SHOWN = 5;

  let step = $state<"start" | "fresh" | "looking" | "found">("start");
  let error = $state<string | null>(null);
  let books = $state(0);
  let series = $state(0);
  let libraries = $state<CollectionSummary[]>([]);
  let layout = $state<"auto" | "libraries" | "series">("auto");
  let suggestions = $state(0);
  let backupFile = $state<string | null>(null);
  let restoring = $state(false);

  async function restore() {
    restoring = true;
    error = null;
    try {
      backupFile = await chooseBackup();
    } catch (e) {
      error = String(e);
    } finally {
      restoring = false;
    }
  }

  async function begin(start: () => Promise<unknown>) {
    error = null;
    lib.welcoming = true;
    lib.scanning = true;
    try {
      await start();
      lib.hasRoot = true;
      step = "looking";
    } catch (e) {
      lib.welcoming = false;
      lib.scanning = false;
      error = String(e);
    }
  }

  async function pick(title: string) {
    error = null;
    const dir = await open({ directory: true, title });
    if (typeof dir === "string") begin(() => api.setLibraryRoot(dir));
  }

  // The folder's been read: show what's there, or go straight to the empty Home.
  $effect(() => {
    if (step === "looking" && !lib.scanning) show();
  });
  async function show() {
    const [s, n] = await Promise.all([api.settings(), api.nav()]);
    lib.collections = n.collections;
    if (!s.lastScan?.comics) {
      lib.welcoming = false;
      return;
    }
    books = s.lastScan.comics;
    series = s.lastScan.series;
    libraries = n.collections;
    layout = s.layout;
    suggestions = s.lastScan.suggestions ?? 0;
    step = "found";
  }

  const many = (n: number, one: string, more: string) => `${n.toLocaleString()} ${n === 1 ? one : more}`;
</script>

{#if backupFile}<RestoreDialog source={{ path: backupFile }} onclose={() => backupFile = null} />{/if}
<div class="welcome">
  <h1>AionComics</h1>
  {#if step === "start"}
    <p>A place for your comics and manga. It never renames what's in your comics folder, and only moves or deletes what you ask it to.</p>
    <div class="choices">
      <button class="btn" disabled={restoring} onclick={() => pick("Choose your comics folder")}><Icon name="folder" size={16} />I have a comics folder</button>
      <button class="btn quiet" disabled={restoring} onclick={() => (step = "fresh")}><Icon name="plus" size={16} />I'm starting fresh</button>
      <button class="link" disabled={restoring} onclick={restore}>{restoring ? "Checking backup…" : "Restore from a backup"}</button>
    </div>
  {:else if step === "fresh"}
    <p>A folder called Comics will be made in your Documents, to keep what you add.</p>
    <div class="choices">
      <button class="btn" onclick={() => begin(() => api.startFresh())}>Sounds good</button>
      <button class="link" onclick={() => pick("Choose where to keep your comics")}>Choose somewhere else</button>
      <button class="link" onclick={() => (step = "start")}>Back</button>
    </div>
  {:else if step === "looking"}
    <p class="looking"><span class="spin"><Icon name="rescan" size={15} /></span>Looking through your comics…</p>
  {:else}
    <p>Found {many(libraries.length, "library", "libraries")}, {many(series, "series", "series")} and {many(books, "book", "books")}.</p>
    <ul>
      {#each libraries.slice(0, SHOWN) as c (c.id)}
        <li><span>{c.name}</span><span class="fine">{many(c.seriesCount, "series", "series")} · {c.comicCount.toLocaleString()}</span></li>
      {/each}
      {#if libraries.length > SHOWN}<li class="rest">and {libraries.length - SHOWN} more</li>{/if}
    </ul>
    {#if suggestions}
      <p>{many(suggestions, "folder could", "folders could")} be one series or several. Review the suggestions or keep the current grouping.</p>
    {/if}
    <div class="choices">
      <button class="btn" onclick={() => (lib.welcoming = false)}>Looks right</button>
      <button class="link" onclick={() => (sheets.folders = { initial: layout, onapplied: show })}>Review folders</button>
    </div>
  {/if}
  {#if error}<p class="err"><Icon name="alert" size={14} />{error}</p>{/if}
</div>

<style>
  .welcome {
    max-width: 560px;
    padding: 22vh var(--pad) 40px;
    margin: 0 auto;
  }
  h1 {
    font-family: var(--display);
    font-weight: 400;
    font-size: var(--t-page);
    line-height: 0.92;
    letter-spacing: 0.01em;
  }
  p {
    margin: 24px 0 32px;
    color: var(--text-2);
    font-size: var(--u-read);
    line-height: 1.55;
  }
  .choices {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 22px;
  }
  .btn {
    display: inline-flex;
    align-items: center;
    gap: 10px;
  }
  /* The other way in: a fainter outline, and only a tint under the pointer. */
  .btn.quiet {
    border-color: var(--line);
    background: none;
  }
  .btn.quiet:hover {
    border-color: var(--field-edge);
    background: rgb(var(--fg) / 0.07);
    color: var(--text);
  }
  .looking {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .looking .spin {
    display: grid;
  }
  ul {
    margin: -12px 0 32px;
    padding: 0;
    list-style: none;
    font-size: var(--u-body);
  }
  li {
    display: flex;
    justify-content: space-between;
    gap: 20px;
    padding: 9px 0;
    border-bottom: 1px solid var(--line);
  }
  li .fine {
    color: var(--text-3);
    font-size: 12px;
    white-space: nowrap;
  }
  .rest {
    color: var(--text-3);
    font-size: var(--u-fine);
  }
  .err {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 20px 0 0;
    color: var(--danger-text);
  }
</style>
