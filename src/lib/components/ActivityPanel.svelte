<script lang="ts">
  // What's happening to your files, opened from the chip in the top bar (the same list as the Files
  // page). Also here: the notice when the comics drive stops answering, and when another AionComics
  // window is busy.
  import { api } from "$lib/api";
  import { checkDrive, files } from "$lib/files.svelte";
  import { nav } from "$lib/state.svelte";
  import Icon from "./Icon.svelte";
  import JobList from "./JobList.svelte";

  const driveJob = $derived(files.jobs.find((j) => j.state === "paused" && j.note === "drive"));
  const otherWindow = $derived(files.jobs.some((j) => j.state === "waiting" && j.note === "other-window"));
  let known = $state<{ letter: string; label: string } | null>(null);
  $effect(() => {
    if (files.drive?.drive) known = files.drive.drive;
  });
  const drive = $derived(files.drive?.drive ?? known);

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

{#if files.panel}
  <div class="activity" role="dialog" aria-label="Files">
    <JobList active={files.panel} />
    <div class="foot">
      <span>One at a time, so the drive isn't overworked</span>
      <button class="link" onclick={() => ((files.panel = false), nav.root({ name: "files" }))}>Open Files</button>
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
    <button class="link" onclick={() => (checkDrive(), api.jobAction(driveJob.id, "resume"))}>Look again</button>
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
    z-index: var(--z-panel);
    top: 58px;
    right: 18px;
    width: 440px;
    max-height: calc(100vh - 90px);
    overflow: auto;
    border-radius: var(--r-md);
    background: var(--menu);
    box-shadow: 0 0 0 1px var(--line), var(--shadow-pop);
    animation: drop-in var(--normal) var(--ease);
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
    z-index: calc(var(--z-panel) - 1);
    top: 58px;
    left: calc(var(--side-now, 0px) + 40px);
    display: flex;
    align-items: center;
    gap: 14px;
    width: min(600px, calc(100vw - var(--side-now, 0px) - 520px));
    min-width: 380px;
    padding: 10px 14px 10px 16px;
    border: 3px solid var(--ink);
    background: var(--paper);
    color: var(--paper-ink);
    box-shadow: var(--shadow-pop);
    font-size: 14px;
    animation: drop-in var(--normal) var(--ease);
  }
  .banner > div {
    flex: 1;
  }
  .banner .d {
    color: var(--paper-gray);
  }
  .banner .link {
    color: var(--paper-ink);
    font-size: var(--u-fine);
    white-space: nowrap;
  }
  .toast {
    position: fixed;
    z-index: calc(var(--z-panel) - 1);
    left: 50%;
    bottom: calc(28px + var(--below));
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 18px;
    border-radius: var(--r-full);
    background: var(--menu);
    box-shadow: 0 0 0 1px var(--line), var(--shadow-pop);
    color: var(--text);
    font-size: 14px;
    white-space: nowrap;
    animation: fade var(--normal) var(--ease);
  }
  .toast .d {
    margin: 0;
    color: var(--text-3);
    font-size: 12px;
  }
</style>
