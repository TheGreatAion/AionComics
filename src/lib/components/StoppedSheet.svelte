<script lang="ts">
  // The first start after AionComics closed in the middle of a file job: what made it, what was
  // cleaned up, and what's left, with the way to carry on. Asked once; it stays in the activity
  // panel after that.
  import { api } from "$lib/api";
  import { BIN } from "$lib/os";
  import { files } from "$lib/files.svelte";
  import Icon from "./Icon.svelte";
  import Sheet from "./Sheet.svelte";

  const job = $derived(files.jobs.find((j) => j.state === "stopped" && !files.asked.includes(j.id)) ?? null);
  const verb = $derived(job ? { add: "Adding", delete: "Deleting", move: "Moving", undo: "Putting back" }[job.kind] : "");
  const doneWord = $derived(job ? { add: "made it in", delete: `went to the ${BIN}`, move: "moved", undo: "came back" }[job.kind] : "");
  const left = $derived(job ? job.total - job.done : 0);

  function later() {
    if (job) files.asked = [...files.asked, job.id];
  }
  async function carryOn() {
    if (!job) return;
    const id = job.id;
    later();
    await api.jobAction(id, "resume");
  }
  function onkey(e: KeyboardEvent) {
    if (job && e.key === "Escape") {
      e.stopPropagation();
      later();
    }
  }
  const when = (t: number) => new Date(t * 1000).toLocaleString(undefined, { weekday: "long", hour: "numeric", minute: "2-digit" });
</script>

<svelte:window onkeydowncapture={onkey} />

{#if job}
  <Sheet label="{verb} stopped" caption="Last time" title="{verb} stopped" sub="AionComics closed while {verb.toLowerCase()} {job.title}, {when(job.created)}" closeTitle="Not now" onclose={later}>
    <div class="body">
      {#if job.done > 0}
        <div class="ck">
          <span class="i"><Icon name="check" size={13} /></span>
          <div>{job.done} {job.done === 1 ? "book" : "books"} {doneWord}<div class="d">Each one checked as it went. They're as they should be.</div></div>
        </div>
      {/if}
      <div class="ck">
        <span class="i"><Icon name="check" size={13} /></span>
        <div>Anything half done was cleaned up<div class="d">Only AionComics' own unfinished file was removed. Your originals weren't touched.</div></div>
      </div>
      {#if left > 0}
        <div class="ck no">
          <span class="i"><Icon name="alert" size={13} /></span>
          <div>{left} still to go<div class="d">Each is checked again before it's done, in case anything changed since.</div></div>
        </div>
      {/if}
    </div>
    {#snippet foot()}
      <span class="grow"></span>
      <button class="link" onclick={later}>Not now</button>
      <button class="pill" onclick={carryOn}><Icon name="rescan" size={15} />{left > 0 ? `Do the other ${left}` : "Finish it"}</button>
    {/snippet}
  </Sheet>
{/if}

<style>
  .body {
    display: grid;
    gap: 10px;
    padding: 18px 34px 18px;
    border-top: 1px solid var(--line);
  }
  .ck {
    display: grid;
    grid-template-columns: 22px 1fr;
    gap: 10px;
    align-items: start;
    color: var(--text);
    font-size: 14px;
  }
  .ck .i {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: rgb(var(--fg) / 0.08);
  }
  .ck.no .i {
    background: var(--print);
    color: var(--ink);
  }
  .d {
    margin-top: 2px;
    color: var(--text-3);
    font-size: 12px;
    line-height: 1.5;
  }
</style>
