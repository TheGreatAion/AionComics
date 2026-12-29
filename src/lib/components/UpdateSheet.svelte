<script lang="ts">
  // What's new: the change log of a version waiting to install (with the way to install it), or of
  // the one just installed, shown once on its first start.
  import Icon from "./Icon.svelte";
  import { PC } from "$lib/os";
  import Sheet from "./Sheet.svelte";
  import { api } from "$lib/api";
  import { install, loadNotesFor, noteSections, notesFor, shortVersion, updates } from "$lib/updates.svelte";

  const after = $derived(updates.sheet === "after");
  $effect(() => {
    if (after && updates.current) loadNotesFor(updates.current);
  });
  const sections = $derived(noteSections(after ? notesFor(updates.current) : (updates.next?.notes ?? "")));
  const when = $derived.by(() => {
    // However the date comes, its day is "2026-11-20" somewhere in it.
    const day = /\d{4}-\d{2}-\d{2}/.exec(updates.next?.date ?? "")?.[0];
    const d = day ? new Date(`${day}T12:00:00`) : null;
    return d && !isNaN(+d) ? d.toLocaleDateString(undefined, { year: "numeric", month: "long", day: "numeric" }) : null;
  });

  const close = () => (updates.sheet = null);
  function onkey(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    e.stopPropagation();
    close();
  }
</script>

<svelte:window onkeydowncapture={onkey} />

<Sheet
  label="What's new"
  caption={after ? "Updated" : "What's new"}
  title={after ? `You're on ${shortVersion(updates.current)}` : updates.next ? `AionComics ${shortVersion(updates.next.version)}` : ""}
  sub={after ? "Here's what changed. Your library, progress and settings are as you left them." : updates.next ? `${when ? `Out ${when} · ` : ""}you have ${updates.current}` : ""}
  onclose={close}
>
  <div class="body">
    {#each sections as s (s.title)}
      <h3>{s.title}</h3>
      <ul>
        {#each s.items as it, i (i)}
          <li class:text={it.kind !== "bullet"}>
            {#if it.url}
              <button type="button" class="url" title="Open in your browser" onclick={() => api.openProjectPage(it.url!)}>{it.rest}</button>
            {:else}{#if it.lead}<b>{it.lead}</b>{" "}{/if}{it.rest}{/if}
          </li>
        {/each}
      </ul>
    {:else}
      <p class="fine">No notes came with this version.</p>
    {/each}
  </div>
  {#snippet foot()}
    {#if after}
      <span class="grow"></span>
      <button class="pill" onclick={close}><Icon name="check" size={15} />Got it</button>
    {:else if updates.portable}
      <span class="fine">This copy runs without installing, so it can't update itself. Download the new one and use it instead.</span>
      <span class="grow"></span>
      <button class="link" onclick={close}>Later</button>
      <button class="pill" onclick={install}><Icon name="arrived" size={15} />Download</button>
    {:else if updates.phase === "downloading"}
      <div class="bar">
        <span>Downloading</span>
        <span class="track"><i style:transform="scaleX({updates.progress})"></i></span>
        <span>{Math.round(updates.progress * 100)}%</span>
      </div>
      <button class="link" onclick={close}>Hide</button>
    {:else if updates.phase === "installing"}
      <span class="fine">Installing. {updates.elsewhere ? "Your installed AionComics opens" : "AionComics opens again"} in a moment.</span>
    {:else if updates.phase === "error"}
      <span class="fine err"><Icon name="alert" size={14} />{updates.error || "The update didn't download."}</span>
      <span class="grow"></span>
      <button class="pill" onclick={install}><Icon name="rescan" size={15} />Try again</button>
    {:else}
      <span class="fine">
        {updates.elsewhere
          ? `Takes a few seconds. This copy isn't installed, so the AionComics installed on this ${PC} is updated and opens afterward.`
          : "Takes a few seconds. AionComics opens again afterward."}
      </span>
      <span class="grow"></span>
      <button class="link" onclick={close}>Later</button>
      <button class="pill" onclick={install}><Icon name="rescan" size={15} />Restart and update</button>
    {/if}
  {/snippet}
</Sheet>

<style>
  /* A comic panel: inked frame, its caption box on the corner. */
  .body {
    overflow: auto;
    padding: 4px 34px 10px;
    border-top: 1px solid var(--line);
  }
  h3 {
    margin: 22px 0 8px;
    color: var(--text-3);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    position: relative;
    padding: 0 0 10px 16px;
    color: var(--text-2);
    font-size: 14px;
    line-height: 1.55;
  }
  li::before {
    content: "";
    position: absolute;
    left: 0;
    top: 0.72em;
    width: 5px;
    height: 5px;
    background: var(--text-3);
  }
  li.text {
    padding-left: 0;
  }
  li.text::before {
    content: none;
  }
  .url {
    padding: 0;
    color: var(--text);
    font: inherit;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  li b {
    color: var(--text);
    font-weight: 500;
  }
  .err {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .bar {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 14px;
    color: var(--text-2);
    font-size: var(--u-fine);
  }
  .track {
    flex: 1;
    height: 3px;
    position: relative;
    background: rgb(var(--fg) / 0.1);
  }
  .track i {
    position: absolute;
    inset: 0;
    background: var(--text);
    transform-origin: left;
    transition: transform var(--normal) linear;
  }
</style>
