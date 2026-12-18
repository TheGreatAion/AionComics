<script lang="ts">
  import { onMount } from "svelte";
  import { api, type FolderPreview, type FolderRole, type FolderRules, type Settings } from "$lib/api";
  import { lib } from "$lib/state.svelte";
  import Sheet from "./Sheet.svelte";
  import Icon from "./Icon.svelte";

  let { initial, onclose, onapplied }: {
    initial: Settings["layout"];
    onclose: () => void;
    onapplied?: () => void;
  } = $props();
  const names = { library: "Library", group: "Group", series: "Series", section: "Section", ignore: "Ignore" };
  let layout = $state<Settings["layout"]>("auto");
  let rules = $state.raw<FolderRules | null>(null);
  let result = $state.raw<FolderPreview | null>(null);
  let collapsed = $state.raw(new Set<string>());
  let query = $state("");
  let limit = $state(150);
  let busy = $state(false);
  let saving = $state(false);
  let error = $state("");
  let suggestions = $state(false);
  const hints = $derived(result?.folders.filter((f) => f.suggestion).length ?? 0);
  const rows = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return (result?.folders ?? []).filter((f) => {
      if (suggestions && !f.suggestion) return false;
      if (q || suggestions) return f.path.toLowerCase().includes(q);
      let end = f.path.indexOf("/");
      while (end >= 0) {
        if (collapsed.has(f.path.slice(0, end))) return false;
        end = f.path.indexOf("/", end + 1);
      }
      return true;
    });
  });
  const seriesFolders = $derived(new Set(result?.folders.filter((f) => f.role === "series" || f.role === "section").map((f) => f.path)));
  const parents = $derived(new Set(result?.folders.filter((f) => f.path.includes("/")).map((f) => f.path.slice(0, f.path.lastIndexOf("/")))));
  const locked = $derived(busy || saving || lib.scanning);
  const close = () => { if (!saving) onclose(); };

  onMount(() => {
    layout = initial;
    void preview();
  });
  async function preview() {
    busy = true;
    error = "";
    try {
      const next = await api.previewFolders(layout, rules);
      result = next;
      rules = next.rules;
      if (!next.folders.some((f) => f.suggestion)) suggestions = false;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  function choose(path: string, role: string) {
    const next = { ...rules };
    if (role) next[path] = role as FolderRole;
    else delete next[path];
    rules = next;
    void preview();
  }
  function toggle(path: string) {
    const next = new Set(collapsed);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    collapsed = next;
  }
  async function apply() {
    if (!result || locked || error) return;
    saving = true;
    try {
      await api.applyFolders(layout, result.rules, result.token);
      onclose();
      onapplied?.();
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
    }
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") close(); }} />
<Sheet label="Folder organization" caption="Library" title="Folder organization" size="large" tall onclose={close}
  sub="Preview how your books will appear. Applying saves a backup and leaves your files where they are.">
  <div class="bar">
    <label>Top folders
      <select disabled={locked} value={layout} onchange={(e) => { layout = e.currentTarget.value as Settings["layout"]; void preview(); }}>
        <option value="auto">Automatic</option>
        <option value="libraries">Libraries</option>
        <option value="series">Series</option>
      </select>
    </label>
    <label class="findbar"><Icon name="search" size={15} /><input aria-label="Find a folder" placeholder="Find a folder" bind:value={query} /></label>
    {#if hints}
      <button class="link" aria-pressed={suggestions} onclick={() => (suggestions = !suggestions)}>
        {suggestions ? "Show all" : "Review suggestions (" + hints + ")"}
      </button>
    {/if}
    {#if rules && Object.keys(rules).length}
      <button class="link" disabled={locked} onclick={() => { rules = {}; void preview(); }}>Reset folder choices</button>
    {/if}
  </div>
  {#if error}
    <div class="error" role="alert">{error} <button class="link" disabled={locked} onclick={preview}>Refresh preview</button></div>
  {/if}
  {#if result}
    <div class="summary" aria-live="polite">
      {result.libraries} {result.libraries === 1 ? "library" : "libraries"} · {result.series.toLocaleString()} series · {result.books.toLocaleString()} books
      {#if result.ignored} · {result.ignored} ignored{/if}
      {#if result.splits || result.merges}
        <p>{result.splits} series to split · {result.merges} to merge. Book progress stays with each book. Series ratings and settings may need review.</p>
      {/if}
      {#if result.examples.length}
        <details><summary>Preview changes to {result.changed.toLocaleString()} {result.changed === 1 ? "book" : "books"}</summary>
          {#each result.examples as example}<div>{example}</div>{/each}
          {#if result.examples.length === 20}<small>Showing the first 20 changes.</small>{/if}
        </details>
      {/if}
    </div>
    <div class="tree" aria-busy={busy}>
      {#each rows.slice(0, limit) as f (f.path)}
        {@const own = rules && Object.hasOwn(rules, f.path) ? rules[f.path] : ""}
        {@const canSection = seriesFolders.has(f.path.slice(0, f.path.lastIndexOf("/")))}
        {@const depth = query || suggestions ? 0 : f.path.split("/").length - 1}
        <div class="branch" class:manual={!!own} style:padding-left={Math.min(depth, 8) * 18 + "px"}>
          {#if parents.has(f.path) && !query && !suggestions}
            <button class="ico fold" aria-expanded={!collapsed.has(f.path)} aria-label={"Toggle " + f.path} onclick={() => toggle(f.path)}>
              {collapsed.has(f.path) ? "▸" : "▾"}
            </button>
          {:else}<span class="fold"></span>{/if}
          <div class="name" title={f.path}>
            {query || suggestions ? f.path.replaceAll("/", " › ") : f.path.split("/").at(-1)}
            {#if f.suggestion}
              <small>{f.suggestion}</small>
              <button class="link" disabled={locked} onclick={() => choose(f.path, "series")}>Keep together</button>
              <button class="link" disabled={locked} onclick={() => choose(f.path, "group")}>Separate series</button>
            {/if}
          </div>
          <span class="fine">{f.books.toLocaleString()} {f.books === 1 ? "book" : "books"}</span>
          <select aria-label={"Read " + f.path + " as"} disabled={locked} value={own} onchange={(e) => choose(f.path, e.currentTarget.value)}>
            <option value="">{own ? "Automatic" : "Auto · " + (f.pages ? "Pages" : names[f.role])}</option>
            {#if !f.pages}
              <option value="library">Library</option>
              <option value="group">Group</option>
              <option value="series">Series</option>
              {#if f.path.includes("/")}
                <option value="section" disabled={!canSection}>{canSection ? "Section" : "Section (needs a series)"}</option>
              {/if}
            {/if}
            <option value="ignore">Ignore</option>
          </select>
        </div>
      {:else}
        <p>{query || suggestions ? "No matching folders." : "No folders to organize. Loose books are grouped by name."}</p>
      {/each}
      {#if rows.length > limit}<button class="more link" onclick={() => (limit += 150)}>Show more folders</button>{/if}
    </div>
  {/if}
  {#snippet foot()}
    <span class="fine grow" role="status">{busy ? "Checking folders…" : saving ? "Applying changes…" : "A group holds series. A section belongs to a series."}</span>
    <button class="link" disabled={saving} onclick={close}>Cancel</button>
    <button class="btn" disabled={locked || !result || !!error} onclick={apply}>Apply</button>
  {/snippet}
</Sheet>

<style>
  .bar, .branch, .bar label { display: flex; align-items: center; gap: 12px; }
  .bar { flex-wrap: wrap; gap: 12px 24px; padding: 4px 34px 14px; }
  .bar, .summary, .tree, .error { font-size: var(--u-fine); }
  .findbar input { width: 140px; padding: 6px 0; }
  select { color: var(--text); background: var(--raised); border: 1px solid var(--field-edge); padding: 6px 8px; border-radius: 5px; font: inherit; }
  .summary, .error { padding: 12px 34px; background: rgb(var(--fg) / 0.05); line-height: 1.6; overflow-wrap: anywhere; }
  .error { color: var(--danger-text); }
  .summary p { margin: 4px 0; }
  summary { cursor: pointer; font-weight: 600; }
  details div { color: var(--text-2); }
  .tree { padding: 0 34px 18px; }
  .branch { border-bottom: 1px solid var(--line); padding: 8px 0; }
  .fold { width: 20px; flex: none; font-size: 16px; }
  .name { flex: 1; overflow-wrap: anywhere; }
  .name small { display: block; color: var(--text-2); margin: 5px 0; font-size: inherit; }
  .link + .link { margin-left: 12px; }
  .branch select { width: 144px; }
  .manual select { border-color: var(--text-2); font-weight: 600; }
  .fine { color: var(--text-3); }
  .more { margin-top: 18px; }
  @media (max-width: 640px) {
    .branch .fine { display: none; }
    .tree, .bar, .summary { padding-inline: 14px; }
    .branch { gap: 5px; }
    .branch select { width: 115px; }
  }
</style>
