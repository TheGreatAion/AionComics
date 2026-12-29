<script lang="ts">
  import { fly } from "svelte/transition";
  import { motionMs } from "$lib/look.svelte";
  import { keys } from "$lib/os";
  import { holdUndo, reader, takeBack, undo } from "$lib/state.svelte";
  import Icon from "./Icon.svelte";
</script>

<!-- What just changed, in a caption box along the bottom, with the way to take it back. -->
{#if undo.text && reader.id === null}
  <div
    class="undo"
    role="status"
    transition:fly={{ y: 20, duration: motionMs(180, 320) }}
    onpointerenter={() => holdUndo(true)}
    onpointerleave={() => holdUndo(false)}
  >
    <span class="tag">{undo.run ? "Done" : "Notice"}</span>
    <span class="text">{undo.text}</span>
    {#if undo.run}<button class="take" title="Undo ({keys("Ctrl+Z")})" onclick={takeBack}><Icon name="undo" size={15} stroke={2} />Undo</button>{/if}
  </div>
{/if}

<style>
  .undo {
    position: fixed;
    z-index: var(--z-undo);
    bottom: calc(28px + var(--below));
    left: calc(50% + var(--side-now) / 2);
    translate: -50% 0;
    max-width: min(620px, calc(100vw - var(--side-now) - 48px));
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 8px 8px 8px 12px;
    background: var(--paper);
    color: var(--paper-ink);
    border: 3px solid var(--ink);
    box-shadow: var(--shadow-pop);
  }
  .tag {
    flex: none;
    padding: 4px 8px 2px;
    background: rgb(20 20 20 / 0.1);
    color: var(--paper-ink);
    font: 400 15px/1 var(--display);
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .text {
    flex: 1;
    min-width: 0;
    font-size: var(--u-body);
    font-weight: 500;
    line-height: 1.35;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .take {
    flex: none;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 13px;
    background: var(--paper-ink);
    color: var(--paper);
    font-weight: 500;
    transition: background var(--quick);
  }
  .take:hover {
    background: #000;
  }
</style>
