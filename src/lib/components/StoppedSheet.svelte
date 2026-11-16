<script lang="ts">
  // The first start after AionComics closed in the middle of a file job: what made it, what was
  // cleaned up, and what's left, with the way to carry on. Asked once; it stays in the activity
  // panel after that.
  import { api } from "$lib/api";
  import { files } from "$lib/files.svelte";
  import Icon from "./Icon.svelte";

  const job = $derived(files.jobs.find((j) => j.state === "stopped" && !files.asked.includes(j.id)) ?? null);
  const verb = $derived(job ? { add: "Adding", delete: "Deleting", move: "Moving", undo: "Putting back" }[job.kind] : "");
  const doneWord = $derived(job ? { add: "made it in", delete: "went to the Recycle Bin", move: "moved", undo: "came back" }[job.kind] : "");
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
  <div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && later()}>
    <div class="sheet" role="dialog" aria-modal="true" aria-label="{verb} stopped">
      <div class="caption">Last time</div>
      <button class="ico x" title="Not now (Esc)" aria-label="Not now" onclick={later}><Icon name="close" size={16} /></button>
      <div class="head">
        <h2>{verb} stopped</h2>
        <p class="fine">AionComics closed while {verb.toLowerCase()} {job.title}, {when(job.created)}</p>
      </div>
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
      <div class="foot">
        <span class="grow"></span>
        <button class="link" onclick={later}>Not now</button>
        <button class="pill" onclick={carryOn}><Icon name="rescan" size={15} />{left > 0 ? `Do the other ${left}` : "Finish it"}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 160;
    display: grid;
    place-items: center;
    background: rgba(6, 6, 6, 0.72);
    backdrop-filter: blur(18px);
    animation: fade var(--normal) var(--ease);
  }
  .sheet {
    position: relative;
    display: flex;
    flex-direction: column;
    width: min(720px, calc(100vw - 48px));
    border: 4px solid var(--ink);
    background: var(--raised);
    box-shadow: 0 30px 80px rgba(0, 0, 0, 0.7);
    animation: drop-in var(--normal) var(--ease);
  }
  .sheet > .caption {
    position: absolute;
    top: -4px;
    left: -4px;
  }
  .x {
    position: absolute;
    top: 12px;
    right: 12px;
  }
  .head {
    padding: 54px 34px 16px;
  }
  h2 {
    margin: 0;
    font: 400 58px / 0.9 var(--display);
    letter-spacing: 0.02em;
  }
  .head .fine {
    margin: 10px 0 0;
    color: var(--text-3);
    font-size: 13px;
  }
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
  .foot {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 14px 34px 18px;
    border-top: 1px solid var(--line);
  }
  .grow {
    flex: 1;
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    height: 40px;
    padding: 0 20px;
    border-radius: 999px;
    background: var(--text);
    color: var(--bg);
    font-size: 14px;
    white-space: nowrap;
  }
</style>
