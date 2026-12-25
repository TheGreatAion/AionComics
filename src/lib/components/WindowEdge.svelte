<script module lang="ts">
  /** Whether the window fills the screen. */
  export const frame = $state({ maximized: false });
</script>

<script lang="ts">
  // The light on the window's edge while it fills the screen. Otherwise the app draws it around the
  // page instead (src-tauri/src/edge.rs, where these strengths come from). There's no room outside
  // here, so it's only the line and the light falling inward, and none over an open book.
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import { fade } from "svelte/transition";
  import { motionMs } from "$lib/look.svelte";
  import { reader } from "$lib/state.svelte";

  const win = getCurrentWindow();

  onMount(() => {
    const sync = () => win.isMaximized().then((m) => (frame.maximized = m));
    sync();
    const off = win.onResized(sync);
    return () => void off.then((un) => un());
  });
</script>

{#if frame.maximized && reader.id === null}
  <div class="window-edge" transition:fade={{ duration: motionMs(150, 250) }} aria-hidden="true">
    <i class="top"></i><i class="bottom"></i><i class="left"></i><i class="right"></i>
  </div>
{/if}

<style>
  .window-edge {
    --w: 1.6px;
    --top: rgb(255 255 255 / 0.46), rgb(255 255 255 / 0.62), rgb(255 255 255 / 0.46);
    --bottom: rgb(255 255 255 / 0.38), rgb(255 255 255 / 0.5), rgb(255 255 255 / 0.38);
    --dim: rgb(0 0 0 / 0.28);
    --light:
      rgb(255 255 255 / 0.176) 0, rgb(255 255 255 / 0.114) 1px, rgb(255 255 255 / 0.074) 2px, rgb(255 255 255 / 0.041) 4px,
      rgb(255 255 255 / 0.023) 7px, rgb(255 255 255 / 0.01) 12px, rgb(255 255 255 / 0.004) 20px, transparent 30px;
    --shade: transparent, transparent;
    position: fixed;
    inset: 0;
    /* Over everything, boxes too, as it is around a smaller window. */
    z-index: calc(var(--z-top) + 5);
    pointer-events: none;
  }
  /* White light hardly shows on cream, so it's stronger there, and the page beside it a little darker. */
  :global(:root[data-theme="light"]) .window-edge {
    --w: 2.6px;
    --top: #fff, #fff;
    --bottom: #fff, #fff;
    --dim: rgb(0 0 0 / 0.8);
    --light:
      rgb(255 255 255 / 0.755) 0, rgb(255 255 255 / 0.534) 2px, rgb(255 255 255 / 0.344) 4px, rgb(255 255 255 / 0.213) 6px,
      rgb(255 255 255 / 0.103) 9px, rgb(255 255 255 / 0.041) 13px, rgb(255 255 255 / 0.009) 20px, rgb(255 255 255 / 0) 30px;
    --shade:
      rgb(24 24 24 / 0.17) 0, rgb(24 24 24 / 0.12) 10px, rgb(24 24 24 / 0.078) 20px, rgb(24 24 24 / 0.047) 30px,
      rgb(24 24 24 / 0.028) 40px, rgb(24 24 24 / 0.016) 50px, rgb(24 24 24 / 0) 60px;
  }
  /* Four thin strips rather than one box over the whole page, which would be drawn again with every
     step of a scroll. They meet at a slant in the corners. */
  i {
    position: absolute;
  }
  .top,
  .bottom {
    left: 0;
    right: 0;
    height: 60px;
  }
  .top {
    top: 0;
    background:
      linear-gradient(90deg, var(--top)) top / 100% var(--w) no-repeat,
      linear-gradient(var(--light)),
      linear-gradient(var(--shade));
    clip-path: polygon(0 0, 100% 0, calc(100% - 60px) 100%, 60px 100%);
  }
  .bottom {
    bottom: 0;
    background:
      linear-gradient(90deg, var(--bottom)) bottom / 100% var(--w) no-repeat,
      linear-gradient(0deg, var(--light)),
      linear-gradient(0deg, var(--shade));
    clip-path: polygon(60px 0, calc(100% - 60px) 0, 100% 100%, 0 100%);
  }
  .left,
  .right {
    top: 0;
    bottom: 0;
    width: 60px;
    /* Most of the light is along the top and bottom. */
    mask: linear-gradient(#000 10px, var(--dim) 58px, var(--dim) calc(100% - 58px), #000 calc(100% - 10px));
  }
  .left {
    left: 0;
    background:
      linear-gradient(var(--top)) left / var(--w) 100% no-repeat,
      linear-gradient(90deg, var(--light)),
      linear-gradient(90deg, var(--shade));
    clip-path: polygon(0 0, 100% 60px, 100% calc(100% - 60px), 0 100%);
  }
  .right {
    right: 0;
    background:
      linear-gradient(var(--top)) right / var(--w) 100% no-repeat,
      linear-gradient(270deg, var(--light)),
      linear-gradient(270deg, var(--shade));
    clip-path: polygon(0 60px, 100% 0, 100% 100%, 0 calc(100% - 60px));
  }
</style>
