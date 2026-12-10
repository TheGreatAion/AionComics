<script lang="ts">
  // Everything about your comic files in one place: the drive they're on and its Recycle Bin, what's
  // being added, deleted or moved (and what was today), books whose files have gone, and every change
  // made to the files, with Undo. Opened from the Files chip, the activity panel, or Settings.
  import { api, type DriveStatus, type FileLogEntry, type MissingBook, type RecycleBin } from "$lib/api";
  import { bytes, files } from "$lib/files.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import JobList from "$lib/components/JobList.svelte";
  import { lib } from "$lib/state.svelte";

  let root = $state("");
  let drive = $state<DriveStatus | null>(null);
  let bin = $state<RecycleBin | null>(null);
  let missingItems = $state.raw<MissingBook[]>([]);
  let logItems = $state.raw<FileLogEntry[]>([]);
  let logFilter = $state<"all" | FileLogEntry["action"]>("all");
  let logAll = $state(false);
  let error = $state("");

  $effect(() => {
    void lib.version;
    void files.jobs.length;
    api.settings().then((s) => (root = s.libraryRoot ?? "")).catch(() => {});
    api.driveStatus().then((d) => (drive = d)).catch(() => {});
    api.recycleBin().then((b) => (bin = b)).catch(() => {});
    api.missingList().then((v) => (missingItems = v)).catch(() => {});
    api.fileLog().then((v) => (logItems = v)).catch(() => {});
  });

  const when = (t: number) => new Date(t * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
  const binRoom = $derived(bin?.capacity != null ? Math.max(0, bin.capacity - bin.used) : null);

  // ---- missing books
  function rescan() {
    lib.scanning = true;
    lib.notice = "";
    api.rescan();
  }
  async function forgetMissing(m: MissingBook) {
    missingItems = missingItems.filter((x) => x !== m);
    await api.missingForget([m.id]);
  }
  async function restoreMissing(m: MissingBook) {
    try {
      await api.missingRestore([m.id]);
    } catch (e) {
      error = String(e);
    }
  }

  // ---- the file log
  const logShown = $derived(logItems.filter((e) => logFilter === "all" || e.action === logFilter));
  const logDays = $derived.by(() => {
    const days: { day: string; items: FileLogEntry[] }[] = [];
    const today = new Date().toDateString();
    const yesterday = new Date(Date.now() - 86_400_000).toDateString();
    for (const e of logShown.slice(0, logAll ? 300 : 12)) {
      const d = new Date(e.at * 1000).toDateString();
      const day = d === today ? "Today" : d === yesterday ? "Yesterday" : new Date(e.at * 1000).toLocaleDateString(undefined, { month: "long", day: "numeric" });
      const last = days[days.length - 1];
      if (last?.day === day) last.items.push(e);
      else days.push({ day, items: [e] });
    }
    return days;
  });
  const LOG_ICON = { added: "arrived", binned: "bin", moved: "move", restored: "undo" } as const;
  const shortPath = (p: string) => {
    const r = root.replace(/[\\/]+$/, "");
    const rest = r && p.toLowerCase().startsWith(r.toLowerCase()) ? p.slice(r.length + 1) : p;
    return rest.split(/[\\/]/).filter(Boolean).join(" › ");
  };
  const fileOf = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? p;
  /** Where a file is: its place in the comics folder ("DC › Saga"), or the folder it's in elsewhere. */
  function placeOf(p: string): string {
    const r = root.replace(/[\\/]+$/, "");
    const parts = p.split(/[\\/]/).filter(Boolean);
    parts.pop();
    if (r && p.toLowerCase().startsWith(r.toLowerCase())) return shortPath(parts.join("\\")) || "your comics folder";
    return parts.slice(-2).join(" › ");
  }
  function logLine(e: FileLogEntry): string {
    const name = fileOf(e.path);
    if (e.action === "added") return `Added ${name}`;
    if (e.action === "binned") return `${name} to the Recycle Bin`;
    if (e.action === "moved") return `Moved ${name}`;
    return `Put back ${name}`;
  }
  async function undoEntry(e: FileLogEntry) {
    await api.queueUndo({ entry: e.id }, shortPath(e.path).split(" › ").pop() ?? "it");
  }
</script>

<div class="page">
  <div class="top">
    <div class="caption">Your comic files</div>
    <h1>Files</h1>
  </div>

  <div class="body">
  <!-- The drive, its room, and its Recycle Bin's: what adding and deleting are checked against. -->
  <div class="cards">
    <div class="card" class:bad={drive && !drive.answers}>
      <div class="k">Drive</div>
      <div class="v">{drive?.drive ? `${drive.drive.letter} ${drive.drive.label || "Local disk"}` : "Not found"}</div>
      <div class="d">
        {#if !drive}Looking…
        {:else if drive.folderGone}The comics folder isn't on it any more
        {:else if !drive.answers}Not answering: unplugged or asleep
        {:else if drive.sameDrive}Answering · the same drive as last time
        {:else}Answering · not the drive your library was on last time{/if}
      </div>
    </div>
    <div class="card">
      <div class="k">Free space</div>
      <div class="v">{drive?.drive ? bytes(drive.drive.free) : "…"}</div>
      <div class="d">About 2 GB is always left spare when adding</div>
    </div>
    <div class="card" class:bad={!!bin?.missing}>
      <div class="k">Recycle Bin</div>
      {#if bin?.missing === "none"}
        <div class="v">None on this drive</div>
        <div class="d">Deleting there would be for good, so AionComics won't</div>
      {:else if bin?.missing === "off"}
        <div class="v">Turned off</div>
        <div class="d">Deleting there would be for good, so AionComics won't</div>
      {:else if bin && binRoom != null}
        <div class="v">{bytes(binRoom)} of room</div>
        <div class="d">Holds {bytes(bin.capacity ?? 0)}, {bytes(bin.used)} in it now</div>
        <div class="bar"><i style:width="{Math.min(100, (bin.used / Math.max(1, bin.capacity ?? 1)) * 100)}%"></i></div>
      {:else}
        <div class="v">…</div>
      {/if}
    </div>
  </div>

  <div class="cols">
    <section>
      <div class="jobs"><JobList /></div>
      <p class="fine note">One thing at a time, so the drive isn't overworked.</p>
    </section>

    <section>
      <div class="row open">
        <div class="lbl">Missing books<small>Books whose files aren't where they were. Their place, bookmarks and details are kept for 30 days, and they come back by themselves if the files turn up again, even in another folder.</small></div>
        <button class="link" onclick={rescan} disabled={lib.scanning}>Look again</button>
      </div>
      {#if error}<p class="err"><Icon name="alert" size={14} />{error}</p>{/if}
      {#if !missingItems.length}
        <p class="fine quiet">Nothing's missing.</p>
      {:else}
        {#each missingItems.slice(0, 30) as m (m.id)}
          <div class="row book">
            <div class="lbl">
              {m.label}
              <small class="fine">
                {m.series} · {m.reason === "deleted" ? `deleted ${when(m.since)}` : `missing since ${when(m.since)}`} · kept until {new Date(m.until * 1000).toLocaleDateString(undefined, { month: "short", day: "numeric" })}
              </small>
            </div>
            <div class="ctl">
              {#if m.reason === "deleted"}<button class="link" onclick={() => restoreMissing(m)}>Put back</button>{/if}
              <button class="link" onclick={() => forgetMissing(m)}>Forget it</button>
            </div>
          </div>
        {/each}
        {#if missingItems.length > 30}<p class="fine more">and {missingItems.length - 30} more</p>{/if}
      {/if}

      <div class="row open gap">
        <div class="lbl">File changes<small>Every file AionComics added to your comics folder, moved, or put in the Recycle Bin. It never renames or overwrites anything.</small></div>
      </div>
      {#if !logItems.length}
        <p class="fine quiet">Nothing yet. Books you add, move or delete here are listed as it happens.</p>
      {:else}
        <div class="filters" role="radiogroup" aria-label="Show">
          {#each [["all", "All"], ["added", "Added"], ["moved", "Moved"], ["binned", "Recycle Bin"], ["restored", "Put back"]] as [k, label] (k)}
            <button class:on={logFilter === k} role="radio" aria-checked={logFilter === k} onclick={() => (logFilter = k as typeof logFilter)}>{label}</button>
          {/each}
        </div>
        {#each logDays as d (d.day)}
          <p class="day">{d.day}</p>
          {#each d.items as e (e.id)}
            <div class="row book log">
              <span class="lic"><Icon name={LOG_ICON[e.action]} size={15} /></span>
              <div class="lbl">
                {logLine(e)}
                <small class="fine">
                  {new Date(e.at * 1000).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })} · {e.action === "moved" ? "to" : "in"} {placeOf(e.path)}{e.fromPath ? ` · ${e.action === "moved" ? "was in" : "from"} ${placeOf(e.fromPath)}` : ""}{e.size ? ` · ${bytes(e.size)}` : ""}{e.undone ? " · undone" : ""}
                </small>
              </div>
              <div class="ctl">
                {#if (e.action === "binned" || e.action === "moved") && !e.undone}<button class="link" onclick={() => undoEntry(e)}>Undo</button>{/if}
                {#if e.action === "added" || e.action === "restored" || (e.action === "moved" && !e.undone)}<button class="link" onclick={() => api.revealPath(e.path)}>Show</button>{/if}
              </div>
            </div>
          {/each}
        {/each}
        {#if logShown.length > 12}
          <button class="link more" onclick={() => (logAll = !logAll)}>{logAll ? "Show fewer" : `Show all ${logShown.length}`}</button>
        {/if}
      {/if}
    </section>
  </div>
  </div>
</div>

<style>
  .page {
    padding: 0 0 120px;
  }
  /* The heading in a frame, like Settings and library pages. */
  .top {
    position: relative;
    margin: 64px var(--pad) 0;
    padding: 40px 28px 26px;
    border: 4px solid var(--panel-line);
    background: var(--raised);
  }
  .top > .caption {
    position: absolute;
    left: -4px;
    top: -4px;
    max-width: calc(100% + 8px);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  h1 {
    margin: 26px 0 0;
    font: 400 var(--t-page) / 0.92 var(--display);
    letter-spacing: 0.01em;
  }
  .body {
    padding: 0 var(--pad);
  }

  /* The drive, its free space and its Recycle Bin. */
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    gap: 16px;
    margin-top: 32px;
  }
  .card {
    padding: 16px 18px;
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    background: rgb(var(--fg) / 0.04);
  }
  .card.bad {
    border-color: var(--danger-text);
  }
  .k {
    color: var(--text-3);
    font-size: var(--u-fine);
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .v {
    margin-top: 6px;
    color: var(--text);
    font-size: var(--u-sub);
  }
  .card .d {
    margin-top: 4px;
    color: var(--text-2);
    font-size: var(--u-fine);
  }
  .bar {
    height: 6px;
    margin-top: 10px;
    overflow: hidden;
    border-radius: var(--r-sm);
    background: rgb(var(--fg) / 0.1);
  }
  .bar i {
    display: block;
    height: 100%;
    background: var(--text-2);
  }

  .cols {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(400px, 100%), 1fr));
    gap: 0 56px;
    align-items: start;
    margin-top: 36px;
  }
  /* Out to the column's edges, but never past the page's own margin. */
  .jobs {
    margin: -14px calc(-1 * min(18px, var(--pad))) 0;
  }
  .note {
    margin: 10px 0 0;
    padding-top: 10px;
    border-top: 1px solid var(--line);
    color: var(--text-3);
    font-size: 12px;
  }

  /* Missing books and the file log, as Settings had them. */
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    width: 100%;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
    text-align: left;
  }
  .row.open {
    border-bottom: 0;
  }
  .row.open:first-child {
    padding-top: 0;
  }
  .row.gap {
    margin-top: 28px;
  }
  .row.book {
    justify-content: flex-start;
    gap: 14px;
    padding: 8px 0;
  }
  .row.book .lbl {
    flex: 1;
  }
  .lbl {
    min-width: 0;
    color: var(--text);
    font-size: 14px;
  }
  .lbl small {
    display: block;
    margin-top: 4px;
    color: var(--text-3);
    font-size: 12px;
  }
  .ctl {
    display: flex;
    flex: none;
    gap: 14px;
  }
  .ctl .link,
  .more,
  .row.open .link {
    font-size: var(--u-fine);
    white-space: nowrap;
  }
  .more {
    margin: 6px 0 4px;
  }
  .quiet {
    margin: 2px 0 14px;
    color: var(--text-3);
    font-size: var(--u-body);
  }
  .err {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--danger-text);
    font-size: var(--u-body);
  }
  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin: 0 0 4px;
  }
  .filters button {
    padding: 5px 12px;
    border: 1px solid var(--line);
    border-radius: var(--r-full);
    color: var(--text-2);
    font-size: 12px;
  }
  .filters button.on {
    border-color: var(--text);
    background: var(--text);
    color: var(--bg);
  }
  .day {
    margin: 14px 0 0;
    color: var(--text-3);
    font-size: var(--u-fine);
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .lic {
    display: grid;
    flex: none;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    background: rgb(var(--fg) / 0.06);
    color: var(--text-2);
  }
</style>
