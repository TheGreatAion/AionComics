<script lang="ts">
  // The team answered a report you sent, or moved it along: a note in the corner, with the way to it.
  import Icon from "$lib/components/Icon.svelte";
  import { nav } from "$lib/state.svelte";
  import { dismissNews, help, kindOf, openThread, rep } from "./report.svelte";

  const one = $derived(rep.news.length === 1 ? rep.news[0] : null);
  const last = $derived(one ? [...(one.r.server?.messages ?? [])].reverse().find((m) => m.from === "team") : undefined);
  const title = (r: (typeof rep.news)[number]["r"]) => r.title || kindOf(r.kind)?.label || "Your report";

  function read() {
    if (one) openThread(one.r);
    else {
      help.open = true;
      nav.root({ name: "settings" });
    }
    dismissNews();
  }
</script>

<div class="note" role="status" aria-label={one ? one.what : "News about your reports"}>
  <div class="caption">{one ? one.what : "Your reports"}</div>
  <button class="ico x" title="Later" aria-label="Later" onclick={dismissNews}><Icon name="close" size={16} /></button>
  {#if one}
    <h3>{title(one.r)}</h3>
    {#if last && one.what.includes("repl")}
      <p class="said">{last.text}</p>
    {:else}
      <p>Open it to see where it stands.</p>
    {/if}
  {:else}
    <h3>{rep.news.length} reports have news</h3>
    <ul>
      {#each rep.news.slice(0, 3) as n (n.r.id)}<li><b>{title(n.r)}</b> {n.what.replace("your report", "it").replace("Your report", "It")}</li>{/each}
    </ul>
  {/if}
  <div class="row">
    <button class="pill small" onclick={read}><Icon name="send" size={15} />{one ? "Read it" : "See them"}</button>
    <button class="link" onclick={dismissNews}>Later</button>
  </div>
</div>

<style>
  .note {
    position: fixed;
    right: 28px;
    bottom: 28px;
    z-index: calc(var(--z-sheet) - 1);
    width: min(430px, calc(100vw - 56px));
    border: 4px solid var(--panel-line);
    background: var(--raised);
    box-shadow: var(--shadow-sheet);
    padding: 46px 26px 20px;
    animation: drop-in var(--normal) var(--ease) both;
  }
  .caption {
    position: absolute;
    top: -4px;
    left: -4px;
    max-width: calc(100% - 52px);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .x {
    position: absolute;
    top: 10px;
    right: 10px;
  }
  h3 {
    margin: 0 0 10px;
    font: 400 34px/0.95 var(--display);
    letter-spacing: 0.02em;
    overflow-wrap: anywhere;
  }
  p,
  ul {
    margin: 0;
    font-size: 14px;
    line-height: 1.5;
    color: var(--text-2);
  }
  /* Their words, as a caption box: the way the team's replies look in the report. */
  .said {
    padding: 10px 14px;
    background: var(--caption-bg);
    color: var(--caption-ink);
    border: 3px solid var(--caption-edge);
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
    white-space: pre-wrap;
  }
  ul {
    padding-left: 18px;
  }
  li b {
    color: var(--text);
    font-weight: 600;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 18px;
    margin-top: 20px;
  }
  .link {
    font-size: 14px;
  }
</style>
