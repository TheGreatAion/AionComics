<script lang="ts">
  import { remote, door } from "$lib/api";
  import { away } from "$lib/away.svelte";
  import { lib, nav, search } from "$lib/state.svelte";
  import { warmCollection } from "$lib/preload";
  import Icon from "./Icon.svelte";
  import { shortVersion, updates } from "$lib/updates.svelte";
  import { chipText, files, fraction, headline } from "$lib/files.svelte";
  import { viewport, side, toggleSide } from "./SidePanel.svelte";
  import WindowControls from "./WindowControls.svelte";
  import { reportShell } from "$lib/report/boot.svelte";

  const replies = $derived(remote ? 0 : reportShell.unread);

  let scrolled = $state(false);
  const route = $derived(nav.current);
  const active = (id: number) => route.name === "collection" && route.id === id;
  const job = $derived(headline());
  const ringR = 7;
  const ringC = 2 * Math.PI * ringR;

  function openNotice() {
    lib.toLibrary = true;
    nav.root({ name: "settings" });
  }
</script>

<svelte:window onscroll={() => (scrolled = window.scrollY > 24)} />

<!-- The window has no OS title bar: this bar is where you drag it from. -->
<!-- With the side panel open, the panel holds the app's name and the way around; the bar starts
     beside it and keeps back, search, stats and settings. -->
<header class:solid={scrolled} class:beside={side.open && !viewport.narrow} class:remote data-tauri-drag-region>
  {#if !side.open}
    <button class="ico panel" title="Show the side panel (Ctrl+B)" aria-label="Show the side panel" onclick={toggleSide}>
      <Icon name="sidebar" size={17} />
    </button>
  {/if}
  {#if nav.canGoBack}
    <button class="back link" onclick={() => nav.back()} title="Back (Alt+←)" aria-label="Back">&larr;</button>
  {/if}
  {#if !side.open}
    <button class="mark" onclick={() => nav.root({ name: "home" })}>AionComics</button>
    <nav data-tauri-drag-region>
      <button class="link" class:on={route.name === "home"} onclick={() => nav.root({ name: "home" })}>Home</button>
      {#each lib.collections as c (c.id)}
        <button
          class="link"
          class:on={active(c.id)}
          onpointerenter={() => warmCollection(c.id, lib.version, "high")}
          onfocus={() => warmCollection(c.id, lib.version, "high")}
          onclick={() => nav.root({ name: "collection", id: c.id })}
        >
          {c.name}
        </button>
      {/each}
    </nav>
  {/if}
  <div class="right" data-tauri-drag-region>
    {#if lib.scanning}
      <span class="ico" title="Scanning your library"><span class="spin"><Icon name="rescan" size={16} /></span></span>
    {:else if lib.notice && !remote && !away.now}
      <button class="ico on" title={lib.notice} aria-label={lib.noticeLabel} onclick={openNotice}>
        <Icon name="alert" size={17} />
      </button>
    {/if}
    <!-- With the side panel away, the way to Want to read. -->
    {#if !side.open}
      <button class="ico named" class:on={route.name === "wanted"} title="Want to read" aria-label="Want to read" onclick={() => nav.root({ name: "wanted" })}>
        <Icon name="bookmark" size={16} /><span class="name">Want</span>
      </button>
    {/if}
    <!-- A new version: downloading, waiting to install, or (for the portable copy) out. -->
    {#if !remote && updates.next}
      {@const ver = shortVersion(updates.next.version)}
      {@const downloading = updates.phase === "downloading"}
      {@const ready = !updates.portable && updates.phase === "ready"}
      <button
        class="ready"
        title={downloading
          ? `Downloading AionComics ${ver}: see what's new`
          : `AionComics ${ver} is ${ready ? "ready" : "out"}: see what's new`}
        onclick={() => (updates.sheet = "next")}
      >
        {#if downloading}
          <svg class="ring" viewBox="0 0 18 18" aria-hidden="true">
            <circle cx="9" cy="9" r={ringR} fill="none" stroke="rgb(var(--fg) / .18)" stroke-width="2" />
            <circle cx="9" cy="9" r={ringR} fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" transform="rotate(-90 9 9)" stroke-dasharray="{ringC * updates.progress} {ringC}" />
          </svg>
          Downloading {ver}
        {:else}
          <Icon name="arrived" size={15} />{ver} is {ready ? "ready" : "out"}
        {/if}
      </button>
    {/if}
    <!-- Your files being added, deleted or moved: how far it's got, and the panel with the rest. -->
    {#if !remote && job}
      <button class="ready job-chip" class:on={files.panel} title="Files: what's happening and what's been done" onclick={() => (files.panel = !files.panel)}>
        {#if job.state === "running"}
          <svg class="ring" viewBox="0 0 18 18" aria-hidden="true">
            <circle cx="9" cy="9" r={ringR} fill="none" stroke="rgb(var(--fg) / .18)" stroke-width="2" />
            <circle cx="9" cy="9" r={ringR} fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" transform="rotate(-90 9 9)" stroke-dasharray="{ringC * fraction(job)} {ringC}" />
          </svg>
        {:else}
          <Icon name={job.state === "paused" ? "pause" : job.state === "waiting" ? "lock" : job.state === "stopped" || job.outcome.failed.length || job.state === "failed" ? "alert" : job.finished ? "check" : "arrived"} size={15} />
        {/if}
        {chipText(job)}
      </button>
    {/if}
    <button class="ico named" title="Search (Ctrl+K)" aria-label="Search" onclick={() => (search.open = true)}>
      <Icon name="search" size={17} /><span class="name">Search</span>
    </button>
    <button class="ico named" class:on={route.name === "stats"} title="Your reading" aria-label="Your reading" onclick={() => nav.root({ name: "stats" })}>
      <Icon name="stats" size={17} /><span class="name">Stats</span>
    </button>
    {#if remote}<button class="ico named" title="Sign out" aria-label="Sign out" onclick={() => door.logout()}><Icon name="exitFullscreen" size={17} /><span class="name">Sign out</span></button>{:else}<button
      class="ico gear named"
      class:on={route.name === "settings"}
      title={updates.next
        ? `Settings · AionComics ${shortVersion(updates.next.version)} is ${updates.phase === "downloading" ? "downloading" : updates.phase === "ready" ? "ready" : "out"}`
        : replies
          ? `Settings · ${replies === 1 ? "A reply" : `Replies on ${replies} reports`} in Help & feedback`
          : "Settings"}
      aria-label={updates.next ? "Settings, an update is available" : replies ? "Settings, a report has a reply" : "Settings"}
      onclick={() => nav.root({ name: "settings" })}
    >
      <Icon name="options" size={17} /><span class="name">Settings</span>
      {#if updates.next || replies}<span class="badge"></span>{/if}
    </button>{/if}
  </div>
  {#if !remote}<div class="win"><WindowControls /></div>{/if}
</header>

<style>
  .ready {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 12px 0 9px;
    margin-right: 4px;
    border-radius: var(--r-full);
    background: rgb(var(--fg) / 0.08);
    color: var(--text);
    font-size: var(--u-fine);
    white-space: nowrap;
  }
  .ready:hover,
  .ready.on {
    background: rgb(var(--fg) / 0.13);
  }
  .ring {
    width: 17px;
    height: 17px;
  }
  .ring circle:last-child {
    transition: stroke-dasharray var(--normal) linear;
  }
  .gear {
    position: relative;
  }
  /* An update or a reply to a report is waiting: a dot contrasting with the bar in either theme, ringed off from the gear. */
  .badge {
    position: absolute;
    top: 3px;
    right: calc(50% - 14px);
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--text);
    box-shadow: 0 0 0 2px var(--bg);
  }
  header {
    position: fixed;
    inset: 0 0 auto 0;
    z-index: var(--z-bar);
    height: 64px;
    display: flex;
    align-items: center;
    gap: 40px;
    /* Room on the right for the window buttons. */
    padding: 0 calc(var(--pad) + 120px) 0 var(--pad);
    border-bottom: 1px solid transparent;
    transition:
      background var(--slow),
      border-color var(--slow),
      left var(--slow) var(--ease);
  }
  /* Beside the open side panel, gliding with it. */
  header.beside {
    left: var(--side);
  }
  header.solid {
    background: color-mix(in srgb, var(--bg) 86%, transparent);
    backdrop-filter: blur(24px);
    border-color: var(--line);
  }
  .win {
    position: absolute;
    top: 0;
    right: 0;
    height: 100%;
    display: flex;
  }
  /* Tucked in beside the name, closer than the bar's other gaps. */
  .panel {
    margin: 0 -30px 0 -14px;
  }
  /* Wider to click than the arrow looks; the margins keep it where it was. */
  .back {
    min-width: 24px;
    padding: 0 5px;
    margin: 0 -33px 0 -5px;
    font-size: 16px;
  }
  .mark {
    font-weight: 600;
    font-size: var(--u-body);
    letter-spacing: -0.01em;
  }
  nav,
  .right {
    display: flex;
    align-items: center;
    gap: 28px;
  }
  nav {
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }
  nav::-webkit-scrollbar {
    display: none;
  }
  nav > button {
    flex: none;
    white-space: nowrap;
  }
  .right {
    flex: none;
    margin-left: auto;
    gap: 6px;
  }

  /* In a web browser there are no window buttons to make room for. */
  header.remote {
    padding-right: var(--pad);
  }
  /* A phone: the libraries are in the side panel, and everything sits closer. */
  @media (max-width: 700px) {
    header {
      gap: 14px;
      height: 56px;
    }
    nav {
      display: none;
    }
    .panel {
      margin: 0 -6px 0 -8px;
    }
    .back {
      margin: 0;
    }
  }
</style>
