<script module lang="ts">
  import type { WindowShape } from "$lib/api";

  /** Whether the window is maximized, rounded, or square for another reason. */
  export const frame = $state<{ shape: WindowShape }>({ shape: "plain" });
</script>

<script lang="ts">
  // The light on the window's edge, as far as the page draws it. Around a rounded window the app does
  // that (src-tauri/src/edge.rs), but Windows moves only the page as the window is minimized,
  // restored or maximized: a plain line here travels with it, and lies hidden under the app's own
  // line once it has landed. Maximized, there's no room outside, so it's all here: the same line, and
  // the light falling inward a little further than it does there. None then over an open book.
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import { fade } from "svelte/transition";
  import { api } from "$lib/api";
  import { motionMs } from "$lib/look.svelte";
  import { reader } from "$lib/state.svelte";

  const win = getCurrentWindow();

  onMount(() => {
    const sync = () => api.windowShape().then((shape) => (frame.shape = shape));
    sync();
    const off = win.onResized(sync);
    return () => void off.then((un) => un());
  });
</script>

{#if frame.shape === "round"}
  <div class="window-line" class:reading={reader.id !== null} aria-hidden="true">
    <i class="top"></i><i class="bottom"></i><i class="left"></i><i class="right"></i>
  </div>
{:else if frame.shape === "full"}
  <!-- Fades for a book opening or closing, and is simply there for the window changing. -->
  {#if reader.id === null}
    <div class="window-edge" transition:fade={{ duration: motionMs(150, 250) }} aria-hidden="true">
      <i class="top"></i><i class="bottom"></i><i class="left"></i><i class="right"></i>
    </div>
  {/if}
{/if}

<style>
  .window-line {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-top) + 5);
    pointer-events: none;
    --line: inset 0 0 0 1.6px rgb(255 255 255 / 0.42);
  }
  :global(:root[data-theme="light"]) .window-line:not(.reading) {
    --line: inset 0 0 0 2.6px #fff;
  }
  /* In strips, like the light below, each showing its part of the whole line. */
  .window-line i {
    overflow: hidden;
  }
  .window-line i::before {
    content: "";
    position: absolute;
    width: 100vw;
    height: 100vh;
    /* As round and as wide as the app's own line, which covers it. A shadow, as a border can't be a
       fraction of a pixel wide. */
    box-shadow: var(--line);
    border-radius: 34px;
  }
  .window-line :is(.top, .bottom) {
    left: 0;
    right: 0;
    height: 34px;
  }
  .window-line :is(.left, .right) {
    top: 34px;
    bottom: 34px;
    width: 3px;
  }
  .window-line .top {
    top: 0;
  }
  .window-line .bottom {
    bottom: 0;
  }
  .window-line .left {
    left: 0;
  }
  .window-line .right {
    right: 0;
  }
  .window-line .top::before {
    top: 0;
    left: 0;
  }
  .window-line .bottom::before {
    bottom: 0;
    left: 0;
  }
  .window-line .left::before {
    top: -34px;
    left: 0;
  }
  .window-line .right::before {
    top: -34px;
    right: 0;
  }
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
  .window-edge .top,
  .window-edge .bottom {
    left: 0;
    right: 0;
    height: 60px;
  }
  .window-edge .top {
    top: 0;
    background:
      linear-gradient(90deg, var(--top)) top / 100% var(--w) no-repeat,
      linear-gradient(var(--light)),
      linear-gradient(var(--shade));
    clip-path: polygon(0 0, 100% 0, calc(100% - 60px) 100%, 60px 100%);
  }
  .window-edge .bottom {
    bottom: 0;
    background:
      linear-gradient(90deg, var(--bottom)) bottom / 100% var(--w) no-repeat,
      linear-gradient(0deg, var(--light)),
      linear-gradient(0deg, var(--shade));
    clip-path: polygon(60px 0, calc(100% - 60px) 0, 100% 100%, 0 100%);
  }
  .window-edge .left,
  .window-edge .right {
    top: 0;
    bottom: 0;
    width: 60px;
    /* Most of the light is along the top and bottom. */
    mask: linear-gradient(#000 10px, var(--dim) 58px, var(--dim) calc(100% - 58px), #000 calc(100% - 10px));
  }
  .window-edge .left {
    left: 0;
    background:
      linear-gradient(var(--top)) left / var(--w) 100% no-repeat,
      linear-gradient(90deg, var(--light)),
      linear-gradient(90deg, var(--shade));
    clip-path: polygon(0 0, 100% 60px, 100% calc(100% - 60px), 0 100%);
  }
  .window-edge .right {
    right: 0;
    background:
      linear-gradient(var(--top)) right / var(--w) 100% no-repeat,
      linear-gradient(270deg, var(--light)),
      linear-gradient(270deg, var(--shade));
    clip-path: polygon(0 60px, 100% 0, 100% 100%, 0 calc(100% - 60px));
  }
</style>
