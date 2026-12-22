<script lang="ts">
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, type RestorePreview, type BackupCounts } from "$lib/api";

  let { source, onclose }: { source: { name?: string; path?: string; latest?: boolean }; onclose: () => void } = $props();
  let dialog: HTMLDialogElement;
  let preview = $state.raw<RestorePreview | null>(null);
  let password = $state("");
  let needsPassword = $state(false);
  let error = $state("");
  let busy = $state(false);
  let partial = $state(false);
  let root = $state<string | null>(null);
  let choices = $state<string[]>([]);
  const fields: [keyof BackupCounts, string][] = [
    ["books","Comics"], ["read","Read"], ["bookmarks","Bookmarks"], ["ratings","Ratings"],
    ["wanted","Want to Read"], ["matched","Comic Vine matches"], ["edits","Edited books"], ["panels","Pages with panel fixes"],
  ];
  const categories = [
    ["reading","Progress and reading history"], ["bookmarks","Bookmarks"], ["ratings","Ratings"],
    ["wanted","Want to Read"], ["matches","Comic Vine matches"], ["edits","Metadata edits"],
    ["guided","Guided View corrections"], ["preferences","App preferences"],
  ];
  let disposed = false;
  onMount(() => {
    dialog.showModal();
    void check();
    return () => {
      disposed = true;
      if (preview) void api.cancelPreview(preview.token);
    };
  });

  async function check() {
    busy = true;
    error = "";
    try {
      const result = source.latest ? await api.latestVerified() : await api.previewBackup({ ...source, password });
      if (disposed) return void api.cancelPreview(result.token);
      preview = result;
      needsPassword = false;
    } catch (e) {
      error = String(e);
      needsPassword = error.toLowerCase().includes("password");
    } finally {
      password = "";
      busy = false;
    }
  }

  async function restore() {
    if (!preview) return;
    busy = true;
    error = "";
    try {
      const selected = partial ? Object.fromEntries(choices.map((key) => [key, true])) : null;
      await api.restoreBackup(preview.token, selected, partial ? null : root);
    } catch (e) {
      error = String(e);
      busy = false;
    }
  }
  async function reconnect() {
    const path = await open({ directory: true, title: "Choose the folder containing the same comics" });
    if (path) root = path;
  }
</script>

<dialog bind:this={dialog} aria-labelledby="restore-heading" oncancel={(e) => { e.preventDefault(); if (!busy) onclose(); }}>
  <header>
    <div class="caption">Library recovery</div>
    <h2 id="restore-heading">{preview ? "Review backup" : needsPassword ? "Unlock backup" : busy ? "Checking backup…" : "Couldn't open backup"}</h2>
  </header>
  {#if preview}
    {@const diff = preview.comparison}
    <p class="source">Verified · {preview.source}</p>
    <table>
      <thead><tr><th>Library</th>{#if diff}<th>Current</th>{/if}<th>Backup</th></tr></thead>
      <tbody>
        {#each fields as [key, label]}
          <tr><td>{label}</td>{#if diff}<td>{diff.current[key].toLocaleString()}</td>{/if}
            <td class:changed={diff && diff.current[key] !== preview.backup[key]}>{preview.backup[key].toLocaleString()}</td></tr>
        {/each}
      </tbody>
    </table>
    {#if diff}
      <p>{diff.matched.toLocaleString()} matching comics · {diff.added} only in your library · {diff.missing} only in this backup</p>
      {#if diff.examples.length}
        <details><summary>Unmatched files</summary>{#each diff.examples as path}<div>{path}</div>{/each}</details>
      {/if}
      {#if diff.newer || diff.conflicts}
        <p class="warn">{diff.newer} books have newer progress. {diff.conflicts} books have different edits in your library.</p>
      {/if}
      <div class="modes">
        <button aria-pressed={!partial} onclick={() => partial = false}>Entire library</button>
        <button aria-pressed={partial} onclick={() => partial = true}>Choose what to restore</button>
      </div>
    {/if}
    {#if partial}
      <div class="choices">
        {#each categories as [key,label]}
          <label><input type="checkbox" value={key} bind:group={choices} disabled={key !== "preferences" && !diff?.matched} />{label}</label>
        {/each}
      </div>
      <p>Selected data replaces current entries on matching books and series, including entries missing from the backup. Other books stay as they are.</p>
      {#if choices.includes("preferences") && !preview.preferences}<p>This older copy has no appearance, shortcut or reader preferences. Those settings will stay as they are.</p>{/if}
    {:else}
      <div class="folder">
        <div><strong>Comics folder</strong><p>{root ?? preview.root ?? "No folder saved"}</p></div>
        <button class="link" onclick={reconnect}>Reconnect folder</button>
      </div>
      <p>Replaces the current library database. Your comic files stay where they are.{preview.artwork ? ` Includes ${preview.artwork.toLocaleString()} cached images.` : ""}</p>
    {/if}
    <p>{diff ? "AionComics will back up your current library before restarting." : "The damaged database and its journals will be saved in the app data folder."} Only restore files you trust.</p>
  {:else if needsPassword}
    <form id="unlock" onsubmit={(e) => { e.preventDefault(); void check(); }}>
      <label>Password <input type="password" autocomplete="off" bind:value={password} required /></label>
    </form>
  {/if}
  {#if error}<p class="warn" role="alert">{error}</p>{/if}
  <footer>
    <button class="link" disabled={busy} onclick={onclose}>Cancel</button>
    {#if preview}
      <button class="btn" disabled={busy || (partial && !choices.length)} onclick={restore}>{busy ? "Preparing restore…" : "Restore and restart"}</button>
    {:else if needsPassword}
      <button class="btn" form="unlock" disabled={busy || !password}>{busy ? "Checking…" : "Unlock"}</button>
    {/if}
  </footer>
</dialog>

<style>
  dialog { margin: auto; width: min(560px, 92vw); max-height: 90vh; padding: 26px 30px 0; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: var(--r-lg); box-shadow: var(--shadow-sheet); font-size: var(--u-body); overflow: auto; }
  dialog::backdrop { background: rgb(0 0 0 / .6); }
  h2 { margin: 8px 0; font-size: 24px; letter-spacing: -.04em; }
  p, details { color: var(--text-2); line-height: 1.5; margin: 10px 0; overflow-wrap: anywhere; }
  summary { cursor: pointer; }
  .source { font-size: 12px; user-select: text; }
  table { width: 100%; border-collapse: collapse; font-variant-numeric: tabular-nums; margin: 14px 0; }
  th, td { text-align: right; padding: 5px 0; border-bottom: 1px solid var(--line); }
  th:first-child, td:first-child { text-align: left; }
  th { color: var(--text-2); font-weight: 500; font-size: 12px; }
  .changed { font-weight: 700; }
  .warn { color: var(--danger-text); }
  .modes, .choices { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; margin: 16px 0; }
  .modes button { padding: 9px; border-radius: var(--r-sm); border: 1px solid var(--line); }
  .modes button[aria-pressed="true"] { background: var(--text); color: var(--bg); }
  .folder, footer, label { display: flex; align-items: center; gap: 10px; }
  .folder { justify-content: space-between; }
  .folder button { flex: none; }
  .folder p { margin: 4px 0; }
  label { cursor: pointer; }
  input { accent-color: var(--text); }
  input[type=password] { padding: 9px; border: 1px solid var(--line); flex: 1; }
  footer { justify-content: flex-end; gap: 20px; position: sticky; bottom: 0; padding: 18px 0; background: var(--bg); border-top: 1px solid var(--line); }
</style>
