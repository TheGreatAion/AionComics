<script lang="ts">
  // The next start after AionComics closed by itself: a note offering a report, nothing sent.
  import Icon from "$lib/components/Icon.svelte";
  import { crashLater, rep, reportCrash, when } from "./report.svelte";

  const at = $derived(rep.crash?.at ?? 0);
</script>

<div class="note" role="alertdialog" aria-label="AionComics closed by itself">
  <div class="caption">Last time</div>
  <button class="ico x" title="Not now" aria-label="Not now" onclick={crashLater}><Icon name="close" size={16} /></button>
  <h3>AionComics closed by itself</h3>
  <p>It happened {when(at * 1000)}. A report is ready with what AionComics knows. Add what you were doing and send it if you like.</p>
  <div class="row">
    <button class="pill small" onclick={reportCrash}><Icon name="eye" size={15} />Look at the report</button>
    <button class="link" onclick={crashLater}>Not now</button>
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
  }
  .x {
    position: absolute;
    top: 10px;
    right: 10px;
  }
  h3 {
    margin: 0 0 8px;
    font: 400 34px/0.95 var(--display);
    letter-spacing: 0.02em;
  }
  p {
    margin: 0;
    font-size: 14px;
    line-height: 1.5;
    color: var(--text-2);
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
