<script lang="ts">
  import { onMount } from "svelte";
  import { api, type Backup } from "$lib/api";
  import { chooseBackup } from "$lib/backups";
  import RestoreDialog from "$lib/components/RestoreDialog.svelte";

  let failure = $state("");
  let backups = $state.raw<Backup[]>([]);
  let source = $state<{ name?: string; path?: string; latest?: boolean } | null>(null);
  function refresh() {
    api.recoveryInfo().then(([message, list]) => {
      failure = message;
      backups = list;
    }).catch((e) => failure = String(e));
  }
  onMount(refresh);

  async function browse() {
    const path = await chooseBackup();
    if (path) source = { path };
  }
</script>

<main>
  <div class="caption">AionComics</div>
  <h1>Recover your library</h1>
  <p>AionComics couldn't open your library. If another app is using it, close that app and restart AionComics. You can also review a backup before restoring it.</p>
  <details><summary>What happened</summary>{failure}</details>
  <div class="actions">
    {#if backups.length}<button class="btn" onclick={() => source = {latest:true}}>Find latest verified backup</button>{/if}
    <button class="link" onclick={browse}>Choose a backup file</button>
  </div>
  {#each backups as b (b.name)}
    <button class="item" onclick={() => source = { name:b.name }}>
      <span>{b.label || b.reason || "Library backup"}{b.pinned ? " · Pinned" : ""}{b.failed ? " · Verification failed" : b.verifiedAt ? " · Verified" : ""}</span>
      <time>{new Date(b.madeAt*1000).toLocaleString()}</time>
    </button>
  {/each}
</main>
{#if source}<RestoreDialog {source} onclose={() => { source = null; refresh(); }} />{/if}

<style>
  /* An ordinary window with an ordinary scrollbar. */
  :global(html body::-webkit-scrollbar) { width: 10px; }
  main { max-width: 640px; margin: 10vh auto; padding: 0 24px; }
  h1 { font: 400 52px var(--display); margin: 20px 0; }
  p, details, time { color: var(--text-2); font-size: 14px; line-height: 1.6; }
  details { margin-top: 12px; overflow-wrap: anywhere; }
  summary { cursor: pointer; }
  .actions, .item { display: flex; gap: 20px; align-items: center; }
  .actions { margin: 28px 0; }
  .item { width: 100%; justify-content: space-between; padding: 16px 0; border-top: 1px solid var(--line); font-size: 14px; }
  .item:hover { background: rgb(var(--fg) / .05); }
</style>
