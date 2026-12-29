<script lang="ts">
  // Settings › Help & feedback: starting a report, the Ko-fi page, your reports and their replies, and what's kept.
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import { PC, mac } from "$lib/os";
  import Icon from "$lib/components/Icon.svelte";
  import { crashOffer, deleteAll, deleteReport, loadList, newReplies, openDraft, openThread, rep, setCrashOffer, startReport, statusOf, kindOf, type Report } from "./report.svelte";

  onMount(() => {
    loadList();
  });
  // A report closed or sent elsewhere shows here as it is now.
  $effect(() => {
    if (!rep.report && !rep.thread) loadList();
  });

  let sure = $state(false);
  const ago = (ms: number) => {
    const d = new Date(ms);
    const days = Math.floor((Date.now() - ms) / 86400_000);
    if (days < 1 && d.getDate() === new Date().getDate()) return "Today";
    if (days < 2) return "Yesterday";
    return d.toLocaleDateString([], { month: "short", day: "numeric" });
  };
  const open = (r: Report) => (r.status === "draft" ? openDraft(r) : openThread(r));
  async function wipe() {
    sure = false;
    await deleteAll();
  }
</script>

<h2 class="section-title">Help &amp; feedback</h2>
<div class="starts">
  <button class="start" onclick={() => startReport("bug")}>
    <Icon name="bug" size={26} />
    <span><b>Report a bug</b>Something broke, crashed, got slow or shows the wrong thing</span>
  </button>
  <button class="start" onclick={() => startReport("gripe")}>
    <Icon name="frown" size={26} />
    <span><b>Report what bugs you</b>Annoyances, things you'd change, ideas</span>
  </button>
</div>
<p class="keys">Or press {#if mac}<kbd>⇧</kbd> <kbd>⌘</kbd>{:else}<kbd>Ctrl</kbd> <kbd>Shift</kbd>{/if} <kbd>F</kbd> anywhere. In a book, it remembers the page you're on.</p>

<h2 class="section-title gap">Support the Aion apps</h2>
<button class="start tip" onclick={() => api.openSupportPage()}>
  <Icon name="cup" size={26} />
  <span><b>Leave a tip on Ko-fi</b>Tips help cover app store fees and the time spent making the apps</span>
  <Icon name="external" size={18} />
</button>

<h2 class="section-title gap">Your reports</h2>
{#if rep.list.length}
  <div class="reps">
    {#each rep.list as r (r.id)}
      {@const st = statusOf(r)}
      {@const fresh = newReplies(r)}
      <div class="rep" class:new={fresh > 0}>
        <button class="open" onclick={() => open(r)}>
          <span class="no">{r.status === "draft" ? "Draft" : r.remote?.id ? `#${r.remote.id}` : ""}</span>
          <span class="t">
            {r.title || kindOf(r.kind)?.label || "Untitled report"}
            <small>{r.status === "draft" ? `Saved ${ago(r.updatedAt ?? r.createdAt).toLowerCase()}` : fresh ? `${fresh} new ${fresh === 1 ? "reply" : "replies"}` : kindOf(r.kind)?.label ?? ""}</small>
          </span>
          <span class="rp-status {st.tone ?? ''}">{#if st.tone === "you"}<i class="rp-dot"></i>{/if}{st.label}</span>
          <span class="when">{r.status === "draft" ? "" : ago(r.sentAt ?? r.createdAt)}</span>
          <Icon name="chevronRight" size={16} />
        </button>
        {#if r.status === "draft"}
          <button class="ico del" title="Delete this draft" aria-label="Delete this draft" onclick={() => deleteReport(r.id)}><Icon name="bin" size={15} /></button>
        {/if}
      </div>
    {/each}
  </div>
{:else}
  <p class="empty">Nothing yet. Drafts you save and reports you send show up here, with any replies.</p>
{/if}

<h2 class="section-title gap">After a crash</h2>
<div class="row">
  <div class="lbl">Offer to report it<small>A note the next time AionComics opens. Nothing is sent unless you send it.</small></div>
  <button class="tog" class:on={crashOffer.on} role="switch" aria-checked={crashOffer.on} aria-label="Offer to report a crash" onclick={() => setCrashOffer(!crashOffer.on)}><i></i></button>
</div>
<div class="row">
  <div class="lbl">Reports kept on this {PC}<small>Drafts, sent reports and replies</small></div>
  {#if sure}
    <span class="sure">Delete all of them? <button class="link" onclick={wipe}>Delete</button> <button class="link" onclick={() => (sure = false)}>Keep</button></span>
  {:else}
    <button class="link" disabled={!rep.list.length} onclick={() => (sure = true)}>Delete all</button>
  {/if}
</div>

<style>
  .section-title {
    margin: 6px 0 14px;
  }
  .section-title.gap {
    margin-top: 34px;
  }
  .starts {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
    margin: 6px 0 10px;
  }
  .start {
    display: flex;
    gap: 16px;
    align-items: flex-start;
    text-align: left;
    padding: 20px;
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    background: rgb(var(--fg) / 0.03);
    color: var(--text-3);
    font-size: var(--u-body);
    line-height: 1.4;
    transition: background var(--quick);
  }
  .start:hover {
    background: rgb(var(--fg) / 0.07);
  }
  .start :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--text);
  }
  .tip {
    width: 100%;
  }
  .tip :global(svg:last-child) {
    margin: 0 0 0 auto;
    align-self: center;
  }
  .start b {
    display: block;
    font-size: 16px;
    font-weight: 600;
    margin-bottom: 4px;
    color: var(--text);
  }
  .keys {
    font-size: var(--u-fine);
    color: var(--text-3);
    margin: 4px 0 6px;
  }
  kbd {
    font: 12px var(--mono);
    padding: 2px 6px;
    border: 1px solid var(--field-edge);
    border-radius: var(--r-sm);
    color: var(--text-2);
  }
  .reps {
    display: flex;
    flex-direction: column;
    margin-top: 6px;
  }
  .rep {
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--line);
  }
  .open {
    flex: 1;
    min-width: 0;
    display: grid;
    grid-template-columns: 60px 1fr auto 86px 20px;
    align-items: center;
    gap: 14px;
    padding: 13px 4px;
    font-size: 14px;
    text-align: left;
    color: var(--text);
  }
  .open:hover {
    background: rgb(var(--fg) / 0.04);
  }
  .open :global(svg) {
    color: var(--text-3);
  }
  .no {
    color: var(--text-3);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .t {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .t small {
    display: block;
    font-size: 12px;
    color: var(--text-3);
    margin-top: 2px;
  }
  .rep.new .t {
    font-weight: 600;
  }
  .when {
    color: var(--text-3);
    font-size: 12px;
    text-align: right;
  }
  .del {
    flex: none;
    margin-left: 4px;
    color: var(--text-3);
  }
  .empty {
    font-size: 14px;
    color: var(--text-3);
    margin: 4px 0 0;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    min-height: 62px;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
  }
  .lbl small {
    display: block;
    margin-top: 3px;
    color: var(--text-3);
    font-size: var(--u-fine);
  }
  .link {
    font-size: 14px;
  }
  .link:disabled {
    opacity: 0.4;
  }
  .sure {
    font-size: 14px;
    color: var(--text-2);
    display: flex;
    gap: 12px;
  }
  .tog {
    flex: none;
    width: 34px;
    height: 19px;
    border-radius: var(--r-full);
    background: rgb(var(--fg) / 0.16);
    position: relative;
    transition: background var(--normal);
  }
  .tog i {
    position: absolute;
    left: 3px;
    top: 3px;
    width: 13px;
    height: 13px;
    border-radius: 50%;
    background: var(--text-2);
    transition:
      transform var(--normal) var(--ease),
      background var(--normal);
  }
  .tog.on {
    background: var(--text);
  }
  .tog.on i {
    transform: translateX(15px);
    background: var(--bg);
  }
  @media (max-width: 700px) {
    .starts {
      grid-template-columns: 1fr;
    }
  }
</style>
