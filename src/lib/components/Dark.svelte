<script lang="ts">
  // The lights out over a panel while the comics drive is away, blinking back on when it returns.
  import { away, justGone } from "$lib/away.svelte";

  let {
    deep = 0.8,
    at = 0.75,
  }: {
    /** How dark it gets. */
    deep?: number;
    /** When this one comes back on, in seconds after the drive does. */
    at?: number;
  } = $props();
</script>

{#if away.now || away.back}
  <div class="dark" class:fresh={justGone()} class:back={!away.now} style:--deep={deep} style:--at="{at}s" aria-hidden="true"></div>
{/if}

<style>
  .dark {
    position: absolute;
    inset: -4px;
    z-index: 4;
    background: #08090a;
    opacity: var(--deep);
    pointer-events: none;
  }
  .dark.fresh {
    animation: out 0.35s ease-out;
  }
  .dark.back {
    opacity: 0;
    animation: on 0.75s linear var(--at) backwards;
  }
  @keyframes out {
    from {
      opacity: 0;
    }
  }
  @keyframes on {
    0% {
      opacity: var(--deep);
    }
    12% {
      opacity: 0.15;
    }
    26% {
      opacity: calc(var(--deep) * 0.88);
    }
    62% {
      opacity: calc(var(--deep) * 0.78);
    }
    100% {
      opacity: 0;
    }
  }
</style>
