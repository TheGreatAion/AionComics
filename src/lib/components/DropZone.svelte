<script lang="ts">
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { onMount } from "svelte";
  import { adding } from "$lib/add.svelte";
  import { api, type AddPlan, type Placement } from "$lib/api";
  import { files } from "$lib/files.svelte";
  import { lib, nav, reader } from "$lib/state.svelte";
  import Icon from "./Icon.svelte";
  import { dropOn, side } from "./SidePanel.svelte";

  // Drop comics on the window to copy them into the comics folder: onto a series page or a series
  // in the side panel, into that series; onto a collection page or a collection in the side panel,
  // into the series of the same name (or a new one). Folders bring the comics inside them (a folder
  // of loose pages becomes one book), and a .zip or .rar of several books is unpacked. While
  // dragging, the overlay says where each book will go; nothing is copied until you let go. A
  // drop that's all plain (every book new, into the series you dropped on) goes straight in; any
  // other is looked over first on the review (see ReviewSheet), as the + buttons' picks are.
  let plan = $state<Placement[] | null>(null);

  type Target = { key: string; series: number | null; collection: number | null };

  // The side panel row under the pointer, or else the page you're on.
  function targetAt(pos?: { x: number; y: number }): Target {
    if (pos && side.open) {
      const px = window.devicePixelRatio || 1;
      const row = document.elementFromPoint(pos.x / px, pos.y / px)?.closest<HTMLElement>("[data-drop]");
      const key = row?.dataset.drop;
      if (key) {
        const [kind, id] = key.split(":");
        return { key, series: kind === "series" ? +id : null, collection: kind === "collection" ? +id : null };
      }
    }
    const r = nav.current;
    const series = r.name === "series" ? r.id : null;
    const collection = r.name === "collection" ? r.id : null;
    return { key: `page:${series}:${collection}`, series, collection };
  }

  let paths: string[] = [];
  let aimed = "";
  let asked = 0;
  async function aim(t: Target) {
    // With the review open, a drop joins it: shown going where the review's books go.
    const open = files.review;
    if (open) t = { key: "review", series: open.target.series, collection: open.target.collection };
    if (t.key === aimed) return;
    aimed = t.key;
    dropOn.key = t.key.startsWith("page:") || t.key === "review" ? null : t.key;
    const n = ++asked;
    const p = await api.planAdd(paths, t.series, t.collection).catch(() => null);
    if (n === asked && aimed) plan = p?.places ?? null;
  }
  function stop() {
    asked++;
    aimed = "";
    dropOn.key = null;
    plan = null;
  }

  /** What a drop is into, in words: the one series it all goes to, or the library. */
  function titleFor(t: Target, p: AddPlan): string {
    const folders = [...new Set(p.places.filter((x) => x.folder && ["add", "new-series"].includes(x.status)).map((x) => x.folder!))];
    if (folders.length === 1) return folders[0].split("/").pop() ?? folders[0];
    const c = lib.collections.find((c) => c.id === t.collection);
    return c?.name ?? "your library";
  }

  /** Plain enough to go straight in: every book new, into the series it was dropped on, nothing to decide. */
  function plain(t: Target, p: AddPlan): boolean {
    const books = p.places.filter((x) => x.status !== "not-comic");
    return (
      t.series !== null &&
      books.length > 0 &&
      // A new version of a book you have needs your say: replace it, or keep both.
      books.every((x) => x.status === "add" && !x.problem && !x.replaces) &&
      p.checks.answers &&
      (!p.checks.drive || p.checks.drive.free - p.checks.needed >= p.checks.spare)
    );
  }

  // A new library: named here, made at once, and opened ready for its first series.
  let libraryName = $state("");
  let libraryError = $state("");
  function closeLibrary() {
    adding.newLibrary = false;
    libraryName = libraryError = "";
  }
  async function makeLibrary() {
    if (!libraryName.trim()) return;
    try {
      const id = await api.newLibrary(libraryName);
      closeLibrary();
      lib.version++;
      nav.root({ name: "collection", id });
    } catch (err) {
      libraryError = String(err);
    }
  }
  function libraryKeys(e: KeyboardEvent) {
    if (!adding.newLibrary || (e.key !== "Escape" && e.key !== "Enter")) return;
    if (e.key === "Enter" && e.target instanceof HTMLButtonElement) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") closeLibrary();
    else makeLibrary();
  }
  function pickAll(el: HTMLInputElement) {
    el.focus();
    el.select();
  }

  onMount(() => {
    const off = getCurrentWebview().onDragDropEvent(async (e) => {
      const ev = e.payload;
      if (reader.id !== null) return;
      if (ev.type === "enter") {
        paths = ev.paths;
        aimed = "";
        aim(targetAt(ev.position));
      } else if (ev.type === "over") {
        if (aimed) aim(targetAt(ev.position));
      } else if (ev.type === "leave") {
        stop();
      } else if (ev.type === "drop") {
        const t = targetAt(ev.position);
        stop();
        // More dropped while the review is still open: they join it, going where it was going,
        // rather than take its place. (It's looked over again with them in.)
        const open = files.review;
        if (open) {
          // Named for the library it's going into, unless it was all for the one series.
          const library = open.target.series === null ? lib.collections.find((c) => c.id === open.target.collection)?.name : undefined;
          const target = { ...open.target, title: library ?? open.target.title };
          files.review = { paths: [...new Set([...open.paths, ...ev.paths])], target };
          return;
        }
        // Planned again for where it landed: the pointer may have moved since the last plan.
        const p = await api.planAdd(ev.paths, t.series, t.collection).catch(() => null);
        if (!p) return;
        const target = { series: t.series, collection: t.collection, title: titleFor(t, p) };
        if (plain(t, p)) {
          const n = p.places.filter((x) => x.status === "add").length;
          await api.queueAdd(p.id, { clashes: {}, fixes: [], moveOriginals: false, replaceOld: [] }, `${n} to ${target.title}`).catch(() => {
            files.review = { paths: ev.paths, target, plan: p };
          });
        } else {
          files.review = { paths: ev.paths, target, plan: p };
        }
      }
    });
    return () => {
      off.then((un) => un());
    };
  });

  // One line per destination folder, while dragging.
  const groups = $derived.by(() => {
    if (!plan) return [];
    const by = new Map<string, { folder: string; n: number; isNew: boolean }>();
    for (const p of plan) {
      if ((p.status === "add" || p.status === "new-series") && p.folder) {
        const g = by.get(p.folder) ?? { folder: p.folder, n: 0, isNew: p.status === "new-series" };
        g.n++;
        by.set(p.folder, g);
      }
    }
    return [...by.values()];
  });
  const count = (s: Placement["status"]) => plan?.filter((p) => p.status === s).length ?? 0;
  const made = (how: Placement["how"]) => plan?.filter((p) => p.how === how && (p.status === "add" || p.status === "new-series")).length ?? 0;
  const pretty = (folder: string) => folder.split("/").join("  /  ");
</script>

<svelte:window onkeydowncapture={libraryKeys} />

{#if plan}
  <div class="drop" role="presentation">
    <div class="card">
      <span class="icon"><Icon name={groups.length ? "plus" : "alert"} size={30} stroke={1.2} /></span>
      {#each groups as g (g.folder)}
        <p class="dest">
          {pretty(g.folder)}
          <span class="fine">{g.isNew ? "new · " : ""}{g.n}</span>
        </p>
      {/each}
      {#if count("exists")}<p class="aside">{count("exists")} already there</p>{/if}
      {#if count("name-taken")}<p class="aside">{count("name-taken")} with a name that's taken there: you'll be asked</p>{/if}
      {#if count("refused")}<p class="aside">{plan.find((p) => p.status === "refused")?.problem}</p>{/if}
      {#if count("no-place")}<p class="aside">Open a collection, or point at one in the side panel, to add new series</p>{/if}
      {#if count("not-comic")}<p class="aside">{count("not-comic")} not a comic, a folder or a .zip of comics</p>{/if}
      {#if made("unpack")}<p class="aside">{made("unpack")} unpacked from a .zip or .rar</p>{/if}
      {#if made("pack")}<p class="aside">{made("pack")} made from {made("pack") === 1 ? "a folder" : "folders"} of pages</p>{/if}
      {#if groups.length}<p class="hint fine">{files.review ? "joins the comics you're looking over" : "copied in, your originals stay where they are"}</p>{/if}
    </div>
  </div>
{/if}

{#if adding.newLibrary}
  <div class="drop asking" role="presentation" onclick={(e) => e.target === e.currentTarget && closeLibrary()}>
    <div class="card" role="dialog" aria-modal="true" aria-label="New library">
      <h2>New library</h2>
      <label class="named">
        <span>Name</span>
        <input bind:value={libraryName} oninput={() => (libraryError = "")} use:pickAll spellcheck="false" />
      </label>
      {#if libraryError}<p class="aside">{libraryError}</p>{/if}
      <p class="hint fine">a new folder in your comics folder</p>
      <div class="choices">
        <button class="link" onclick={closeLibrary}>Cancel</button>
        <button class="btn" disabled={!libraryName.trim()} onclick={makeLibrary}>Create</button>
      </div>
    </div>
  </div>
{/if}

<style>
  /* Over the page, leaving the side panel clear to aim at. */
  .drop {
    position: fixed;
    inset: 0 0 0 var(--side-now);
    z-index: 300;
    display: grid;
    place-items: center;
    background: rgba(6, 6, 6, 0.78);
    backdrop-filter: blur(14px);
    pointer-events: none;
    animation: fade var(--quick) var(--ease);
  }
  /* Waiting on an answer: over everything, and it takes the clicks. */
  .drop.asking {
    inset: 0;
    pointer-events: auto;
  }
  h2 {
    margin: 0 0 8px;
    font-size: 19px;
    font-weight: 500;
    letter-spacing: -0.01em;
  }
  .named {
    align-self: stretch;
    display: flex;
    align-items: baseline;
    gap: 12px;
    margin-bottom: 10px;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--line);
    color: var(--text-3);
    font-size: 13px;
    text-align: left;
  }
  .named:focus-within {
    border-color: var(--text-2);
  }
  .named input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: none;
    color: var(--text);
    font-size: 16px;
  }
  .named input:focus-visible {
    outline: none;
  }
  .choices {
    align-self: stretch;
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 22px;
    margin-top: 14px;
  }
  .choices .btn:disabled {
    opacity: 0.4;
    pointer-events: none;
  }
  .card {
    min-width: 360px;
    max-width: 560px;
    padding: 34px 40px;
    border-radius: 14px;
    box-shadow: 0 0 0 1px var(--line);
    background: var(--raised);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    text-align: center;
  }
  .icon {
    display: grid;
    margin-bottom: 8px;
    color: var(--text);
  }
  .dest {
    font-size: 17px;
    font-weight: 400;
    letter-spacing: -0.01em;
  }
  .dest .fine {
    margin-left: 10px;
    color: var(--text-3);
  }
  .aside {
    color: var(--text-2);
    font-size: 13px;
  }
  .hint {
    margin-top: 10px;
    color: var(--text-3);
    font-size: 12px;
  }
</style>
