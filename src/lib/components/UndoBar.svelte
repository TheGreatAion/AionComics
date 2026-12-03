<script lang="ts">
  import { fly } from "svelte/transition";
  import { motionMs } from "$lib/look.svelte";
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
    <span class="text">{undo.text}</span>
    {#if undo.run}<button class="take" title="Undo (Ctrl+Z)" onclick={takeBack}><Icon name="undo" size={15} stroke={2} />Undo</button>{/if}
  </div>
{/if}

<style>
  .undo {
    position: fixed;
    z-index: var(--z-undo);
    bottom: 28px;
    left: calc(50% + var(--side-now) / 2);
    translate: -50% 0;
    max-width: calc(100vw - var(--side-now) - 48px);
    display: flex;
    align-items: center;
    gap: 18px;
    padding: 8px 8px 8px 16px;
    background: var(--paper);
    color: var(--paper-ink);
    border: 3px solid var(--ink);
  }
  .text {
    font: 400 var(--t-cap)/1 var(--display);
    letter-spacing: 0.04em;
    text-transform: uppercase;
    padding-top: 3px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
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
