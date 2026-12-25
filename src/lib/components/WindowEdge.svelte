<script module lang="ts">
  /** Whether the window fills the screen. */
  export const frame = $state({ maximized: false });
</script>

<script lang="ts">
  // The light on the window's edge while it fills the screen. Otherwise the app draws it around the
  // page instead (src-tauri/src/edge.rs, with the same line). There's no room outside
  // here, so the light only falls inward, a little further than it does there. None over an open book.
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
    --dim: rgb(0 0 0 / 0.35);
    --light:
      rgb(255 255 255 / 0.19) 0, rgb(255 255 255 / 0.151) 1px, rgb(255 255 255 / 0.123) 2px, rgb(255 255 255 / 0.085) 4px,
      rgb(255 255 255 / 0.055) 7px, rgb(255 255 255 / 0.032) 12px, rgb(255 255 255 / 0.015) 20px, rgb(255 255 255 / 0.006) 30px,
      rgb(255 255 255 / 0.002) 40px, rgb(255 255 255 / 0.001) 50px, rgb(255 255 255 / 0) 60px;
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
      rgb(255 255 255 / 0.78) 0, rgb(255 255 255 / 0.641) 1px, rgb(255 255 255 / 0.528) 2px, rgb(255 255 255 / 0.359) 4px,
      rgb(255 255 255 / 0.204) 7px, rgb(255 255 255 / 0.082) 12px, rgb(255 255 255 / 0.02) 20px, rgb(255 255 255 / 0.004) 30px,
      rgb(255 255 255 / 0.001) 40px, rgb(255 255 255 / 0) 50px, rgb(255 255 255 / 0) 60px;
    --shade:
      rgb(24 24 24 / 0.18) 0, rgb(24 24 24 / 0.17) 1px, rgb(24 24 24 / 0.16) 2px, rgb(24 24 24 / 0.142) 4px,
      rgb(24 24 24 / 0.119) 7px, rgb(24 24 24 / 0.087) 12px, rgb(24 24 24 / 0.052) 20px, rgb(24 24 24 / 0.026) 30px,
      rgb(24 24 24 / 0.011) 40px, rgb(24 24 24 / 0.004) 50px, rgb(24 24 24 / 0) 60px;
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
