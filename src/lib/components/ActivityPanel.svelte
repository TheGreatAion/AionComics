<script lang="ts">
  // What's happening to your files: the job under way, what's next, and what's been done today,
  // with Pause, Cancel, Undo and the like. Opened from the chip in the top bar. Also here: the
  // notice when the comics drive stops answering, and when another AionComics window is busy.
  import { api, type CvAfterAdding, type Job } from "$lib/api";
  import { bytes, checkDrive, clock, doneOf, files, fraction, isOpen, placeName } from "$lib/files.svelte";
  import { nav, sheets } from "$lib/state.svelte";
  import Icon from "./Icon.svelte";

  const now = $derived(files.jobs.filter((j) => j.state === "running" || (j.state === "paused" && !j.finished)));
  const next = $derived(files.jobs.filter((j) => (j.state === "queued" || j.state === "waiting") && !now.includes(j)).reverse());
  const stopped = $derived(files.jobs.filter((j) => j.state === "stopped"));
  // A cancelled job is shown when it did something before it stopped (to undo it).
  const did = (j: Job) => j.outcome.added + j.outcome.binned + j.outcome.moved + j.outcome.restored > 0;
  const done = $derived(files.jobs.filter((j) => j.finished && (j.state !== "cancelled" || did(j))));
  const driveJob = $derived(files.jobs.find((j) => j.state === "paused" && j.note === "drive"));
  const otherWindow = $derived(files.jobs.some((j) => j.state === "waiting" && j.note === "other-window"));
  let known = $state<{ letter: string; label: string } | null>(null);
  $effect(() => {
    if (files.drive?.drive) known = files.drive.drive;
  });
  const drive = $derived(files.drive?.drive ?? known);

  const ICON: Record<Job["kind"], "arrived" | "bin" | "move" | "undo"> = { add: "arrived", delete: "bin", move: "move", undo: "undo" };

  /** The line that says what a job is or did. */
  function title(j: Job): string {
    const t = j.title;
    const o = j.outcome;
    const ended = !!j.finished;
    if (j.state === "cancelled") {
      const n = `${{ add: o.added, delete: o.binned, move: o.moved, undo: o.restored + o.moved }[j.kind]} of ${j.total}`;
      return { add: `Stopped: added ${n}`, delete: `Stopped: ${n} went to the Recycle Bin`, move: `Stopped: moved ${n}`, undo: `Stopped: put back ${n}` }[j.kind];
    }
    switch (j.kind) {
      case "add": {
        if (!ended) return `Adding ${t}`;
        const n = o.added < j.total ? `${o.added} of ${j.total}` : `${o.added}`;
        // One series: named. Several: listed under it.
        const one = o.folders?.length && new Set(o.folders.map(placeName)).size === 1;
        return one ? `Added ${n} to ${placeName(o.folders[0])}` : `Added ${n} ${o.added === 1 ? "book" : "books"}`;
      }
      case "delete":
        return ended ? `Moved ${t} to the Recycle Bin` : `${t} to the Recycle Bin`;
      case "move":
        return ended ? `Moved ${t}` : `Moving ${t}`;
      case "undo":
        return ended ? `Put back ${t}` : `Putting back ${t}`;
    }
  }

  /** The smaller line under it. */
  function detail(j: Job): string {
    const o = j.outcome;
    if (j.state === "running") {
      const p = files.progress?.id === j.id ? files.progress : null;
      const parts = [p?.current, j.total > 1 ? `${Math.min(doneOf(j) + 1, j.total)} of ${j.total}` : null];
      if (j.totalBytes > 50e6) parts.push(`${bytes((j.totalBytes * fraction(j)) | 0)} of ${bytes(j.totalBytes)}`);
      return parts.filter(Boolean).join(" · ");
    }
    if (j.state === "paused") {
      if (j.note === "drive") return `Stopped at ${j.done} of ${j.total} when the drive stopped answering. What's done is safe. Carries on by itself when it's back.`;
      if (j.note === "space") return `Stopped at ${j.done} of ${j.total}: the drive is nearly full. Make some room and try again.`;
      return `Paused at ${j.done} of ${j.total}.`;
    }
    if (j.state === "waiting") return "Your other AionComics window is working on files first";
    if (j.state === "queued") return "Waits for the one before to finish";
    if (j.state === "stopped") return `AionComics closed partway, at ${j.done} of ${j.total}. Anything half done was cleaned up.`;
    if (j.state === "failed") {
      if (j.note === "too-big") return "It didn't fit in the Recycle Bin by the time it started, so nothing was deleted.";
      return j.note ?? "It didn't work.";
    }
    const bits: string[] = [];
    if (o.replaced) bits.push(`in place of ${o.replaced === 1 ? "an older version" : `${o.replaced} older versions`}, now in the Recycle Bin`);
    if (o.originalsBinned) bits.push(`${o.originalsBinned === 1 ? "the original" : `${o.originalsBinned} originals`} to the Recycle Bin`);
    if (o.skipped.length) bits.push(`${o.skipped.length} left out: ${o.skipped[0].why.toLowerCase()}`);
    if (o.failed.length) bits.push(`${o.failed[0].name}: ${o.failed[0].why}${o.failed.length > 1 ? `, and ${o.failed.length - 1} more` : ""}`);
    if (j.kind === "delete" && !bits.length) return "Its details are kept for 30 days, in case it comes back";
    return bits.join(" · ");
  }

  const act = (j: Job, a: "pause" | "resume" | "cancel" | "dismiss") => api.jobAction(j.id, a);
  async function retry(j: Job) {
    await api.jobRetry(j.id);
  }
  /** Open where books went: the series in that folder, or its library. */
  async function goTo(folder: string) {
    files.panel = false;
    const id = await api.seriesAt(folder).catch(() => null);
    if (id != null) return nav.go({ name: "series", id });
    const lib = folder.split("/")[0];
    const c = (await api.nav()).collections.find((x) => x.name === lib);
    if (c) nav.root({ name: "collection", id: c.id });
  }
  // Comic Vine for what was added: asked each time the panel opens, since matching a series
  // changes it.
  let cv = $state<Record<number, CvAfterAdding>>({});
  $effect(() => {
    if (!files.panel) return;
    for (const j of done) {
      if (j.kind !== "add" || j.state !== "done" || !j.outcome.folders?.length) continue;
      api
        .cvAfterAdding(j.outcome.folders)
        .then((c) => (cv[j.id] = c))
        .catch(() => {});
    }
  });
  function findOnCv(s: CvAfterAdding["series"][number]) {
    files.panel = false;
    sheets.matching = { seriesId: s.seriesId, isManga: s.isManga, name: s.name };
  }
  function addKey() {
    files.panel = false;
    files.toDetails = true;
    nav.root({ name: "settings" });
  }

  async function undoJob(j: Job) {
    await api.queueUndo({ job: j.id }, j.title);
  }
  function onkey(e: KeyboardEvent) {
    if (files.panel && e.key === "Escape") {
      e.stopPropagation();
      files.panel = false;
    }
  }
  function outside(e: MouseEvent) {
    const t = e.target as HTMLElement;
    if (files.panel && !t.closest(".activity") && !t.closest(".job-chip")) files.panel = false;
  }
</script>

<svelte:window onkeydowncapture={onkey} onmousedown={outside} />

{#snippet row(j: Job)}
  {@const bad = j.state === "failed" || j.outcome.failed.length > 0 || j.state === "paused" || j.state === "stopped"}
  <div class="job" class:bad>
    <span class="ic">
      <Icon name={j.state === "paused" ? "pause" : j.state === "waiting" ? "lock" : bad ? "alert" : j.finished ? "check" : ICON[j.kind]} size={15} />
    </span>
    <div class="body">
      <div class="t">{title(j)}</div>
      {#if detail(j)}<div class="d">{detail(j)}</div>{/if}
      {#if j.state === "done" && (j.kind === "add" || j.kind === "move") && j.outcome.folders?.length}
        <!-- Where they went: a row per series, to open it, with how it stands on Comic Vine. -->
        {@const c = j.kind === "add" ? cv[j.id] : undefined}
        {@const counts = j.outcome.counts}
        <div class="dests">
          {#each j.outcome.folders.slice(0, 6) as f, i (f)}
            {@const s = c?.series.find((x) => x.folder === f)}
            <div class="dest">
              <button class="dn" title="Open it in AionComics" onclick={() => goTo(f)}>{placeName(f)}<Icon name="arrowRight" size={12} /></button>
              {#if counts?.[i]}<span class="dc">{counts[i]} {counts[i] === 1 ? "book" : "books"}</span>{/if}
              {#if c?.hasKey && s}
                {#if s.matched}
                  <span class="cvok" title="Matched on Comic Vine: new books get their details by themselves"><Icon name="check" size={12} />On Comic Vine</span>
                {:else}
                  <button class="cvbtn" title="Pick the right series on Comic Vine, and see how the books pair up" onclick={() => findOnCv(s)}><Icon name="search" size={12} />Find on Comic Vine</button>
                {/if}
              {/if}
            </div>
          {/each}
          {#if j.outcome.folders.length > 6}<div class="dmore">and {j.outcome.folders.length - 6} more</div>{/if}
          {#if c && !c.hasKey}
            <div class="nokey">
              <span>Credits and characters can come from Comic Vine</span>
              <button class="cvbtn" onclick={addKey}><Icon name="key" size={12} />Add a key</button>
            </div>
          {/if}
        </div>
      {/if}
      {#if j.state === "running" || (j.state === "paused" && j.total > 1)}
        <div class="bar"><i style:transform="scaleX({fraction(j)})"></i></div>
      {/if}
      <div class="act">
        {#if j.state === "running"}
          <button class="link" onclick={() => act(j, "pause")}>Pause</button>
          <button class="link" onclick={() => act(j, "cancel")}>Cancel</button>
        {:else if j.state === "paused"}
          <button class="link" onclick={() => (j.note === "drive" ? checkDrive() : null, act(j, "resume"))}>{j.note === "you" ? "Carry on" : "Try now"}</button>
          <button class="link" onclick={() => act(j, "dismiss")}>Cancel the rest</button>
        {:else if j.state === "stopped"}
          <button class="link" onclick={() => act(j, "resume")}>Carry on</button>
          <button class="link" onclick={() => act(j, "dismiss")}>Let it go</button>
        {:else if j.state === "queued" || j.state === "waiting"}
          <button class="link" onclick={() => act(j, "cancel")}>Don't do it</button>
        {:else}
          {#if j.outcome.failed.some((f) => f.item !== null) && j.kind !== "undo"}
            <button class="link" onclick={() => retry(j)}>Try again</button>
          {/if}
          {#if j.outcome.failed[0]?.path}
            <button class="link" onclick={() => api.revealPath(j.outcome.failed[0].path!)}>Show the file</button>
          {/if}
          {#if j.canUndo}<button class="link" onclick={() => undoJob(j)}>Undo</button>{/if}
        {/if}
      </div>
    </div>
    <span class="side">{j.finished ? clock(j.finished) : ""}</span>
  </div>
{/snippet}

{#if files.panel}
  <div class="activity" role="dialog" aria-label="Files">
    {#if now.length}
      <h5>Now</h5>
      {#each now as j (j.id)}{@render row(j)}{/each}
    {/if}
    {#if stopped.length}
      <h5>Unfinished</h5>
      {#each stopped as j (j.id)}{@render row(j)}{/each}
    {/if}
    {#if next.length}
      <h5>Up next</h5>
      {#each next as j (j.id)}{@render row(j)}{/each}
    {/if}
    {#if done.length}
      <h5>Done today</h5>
      {#each done.slice(0, 8) as j (j.id)}{@render row(j)}{/each}
    {/if}
    {#if !files.jobs.some((j) => isOpen(j) || j.finished || j.state === "stopped")}
      <p class="none">Nothing to do with your files right now.</p>
    {/if}
    <div class="foot">
      <span>One at a time, so the drive isn't overworked</span>
      <button class="link" onclick={() => ((files.panel = false), (files.toLog = true), nav.root({ name: "settings" }))}>All file changes</button>
    </div>
  </div>
{/if}

{#if driveJob}
  <div class="banner" role="status">
    <Icon name="drive" size={18} />
    <div>
      <div>
        {#if files.drive?.folderGone}Your comics folder isn't where it was
        {:else}{drive ? (drive.label ? `${drive.letter} (${drive.label})` : drive.letter) : "The drive with your comics"} isn't answering{/if}
      </div>
      <div class="d">
        {#if files.drive?.folderGone}
          The drive is fine, but the folder was moved, renamed or deleted. Nothing is being treated as deleted, and changes wait until it's back.
        {:else if files.drive?.elsewhere}
          It's plugged in as {files.drive.elsewhere.letter} now. Point your comics folder there in Settings to carry on.
        {:else}
          Unplugged or asleep. Nothing is being treated as deleted, and changes wait until it's back.
        {/if}
      </div>
    </div>
    <button class="link" onclick={() => (checkDrive(), act(driveJob, "resume"))}>Look again</button>
  </div>
{/if}

{#if otherWindow}
  <div class="toast" role="status">
    <Icon name="lock" size={16} />
    <span>Your other AionComics window is working on files</span>
    <span class="d">This one waits its turn, so the two don't trip over each other</span>
  </div>
{/if}

<style>
  .activity {
    position: fixed;
    z-index: 140;
    top: 58px;
    right: 18px;
    width: 440px;
    max-height: calc(100vh - 90px);
    overflow: auto;
    border-radius: 6px;
    background: var(--menu);
    box-shadow: 0 0 0 1px var(--line), 0 24px 60px rgba(0, 0, 0, 0.55);
    animation: drop-in var(--normal) var(--ease);
  }
  h5 {
    margin: 0;
    padding: 14px 18px 6px;
    color: var(--text-3);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .job {
    display: grid;
    grid-template-columns: 34px 1fr auto;
    align-items: start;
    gap: 2px 12px;
    padding: 10px 18px 12px;
  }
  .job + .job {
    border-top: 1px solid var(--line);
  }
  .ic {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: rgb(var(--fg) / 0.07);
    color: var(--text-2);
  }
  .bad .ic {
    background: rgb(var(--fg) / 0.1);
    color: var(--print);
  }
  .t {
    color: var(--text);
    font-size: 14px;
    line-height: 1.35;
  }
  .d {
    margin-top: 3px;
    color: var(--text-3);
    font-size: 12px;
    line-height: 1.45;
  }
  .bar {
    position: relative;
    height: 3px;
    margin-top: 9px;
    overflow: hidden;
    background: rgb(var(--fg) / 0.1);
  }
  .bar i {
    position: absolute;
    inset: 0;
    background: var(--text);
    transform-origin: left;
    transition: transform var(--normal) linear;
  }
  /* Where a job's books went: a row per series. */
  .dests {
    display: grid;
    margin-top: 10px;
    border-top: 1px solid var(--line);
  }
  .dest {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    padding: 7px 0;
    border-bottom: 1px solid var(--line);
  }
  .dn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
    color: var(--text);
    font-size: 13px;
    text-align: left;
    white-space: nowrap;
  }
  .dn :global(svg) {
    flex: none;
    opacity: 0;
    transition: opacity var(--quick);
  }
  .dn:hover :global(svg) {
    opacity: 0.7;
  }
  .dc {
    flex: none;
    color: var(--text-3);
    font-size: 12px;
  }
  .cvok {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 5px;
    margin-left: auto;
    color: var(--text-3);
    font-size: 12px;
  }
  .dmore {
    padding: 7px 0 0;
    color: var(--text-3);
    font-size: 12px;
  }
  .nokey {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 0 0;
    color: var(--text-3);
    font-size: 12px;
  }
  .cvbtn {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 6px;
    margin-left: auto;
    padding: 3px 11px;
    border: 1px solid rgb(var(--fg) / 0.22);
    border-radius: 999px;
    color: var(--text);
    font-size: 12px;
    white-space: nowrap;
  }
  .cvbtn:hover {
    border-color: var(--text);
    background: rgb(var(--fg) / 0.06);
  }
  .act {
    display: flex;
    gap: 14px;
    margin-top: 6px;
    font-size: 12px;
  }
  .act:empty {
    display: none;
  }
  .act .link {
    color: var(--text);
    font-size: 12px;
  }
  .side {
    padding-top: 2px;
    color: var(--text-3);
    font-size: 12px;
    white-space: nowrap;
  }
  .none {
    margin: 0;
    padding: 18px;
    color: var(--text-3);
    font-size: 13px;
  }
  .foot {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 18px 12px;
    border-top: 1px solid var(--line);
    color: var(--text-3);
    font-size: 12px;
  }
  .foot .link {
    font-size: 12px;
  }
  .banner {
    position: fixed;
    z-index: 139;
    top: 58px;
    left: calc(var(--side-now, 0px) + 40px);
    display: flex;
    align-items: center;
    gap: 14px;
    width: min(600px, calc(100vw - var(--side-now, 0px) - 520px));
    min-width: 380px;
    padding: 10px 14px 10px 16px;
    border-radius: 6px;
    background: var(--print);
    color: var(--ink);
    box-shadow: 0 18px 40px rgba(0, 0, 0, 0.5);
    font-size: 14px;
    animation: drop-in var(--normal) var(--ease);
  }
  .banner > div {
    flex: 1;
  }
  .banner .d {
    color: var(--ink);
    opacity: 0.75;
  }
  .banner .link {
    color: var(--ink);
    font-size: 13px;
    white-space: nowrap;
  }
  .toast {
    position: fixed;
    z-index: 139;
    left: 50%;
    bottom: 28px;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 18px;
    border-radius: 999px;
    background: var(--menu);
    box-shadow: 0 0 0 1px var(--line), 0 18px 40px rgba(0, 0, 0, 0.5);
    color: var(--text);
    font-size: 14px;
    white-space: nowrap;
    animation: fade var(--normal) var(--ease);
  }
  .toast .d {
    margin: 0;
  }
</style>
