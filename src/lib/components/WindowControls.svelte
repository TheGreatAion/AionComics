<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";

  // The window has no OS title bar, so the app draws minimize, maximize and close itself.
  const win = getCurrentWindow();
  let maximized = $state(false);

  onMount(() => {
    const sync = () => win.isMaximized().then((m) => (maximized = m));
    sync();
    const off = win.onResized(sync);
    return () => void off.then((un) => un());
  });
</script>

<div class="controls">
  <button onclick={() => win.minimize()} title="Minimize" aria-label="Minimize"><Icon name="minimize" size={14} stroke={1.2} /></button>
  <button onclick={() => win.toggleMaximize()} title={maximized ? "Restore" : "Maximize"} aria-label={maximized ? "Restore" : "Maximize"}>
    <Icon name={maximized ? "restore" : "maximize"} size={14} stroke={1.2} />
  </button>
  <button class="close" onclick={() => win.close()} title="Close" aria-label="Close"><Icon name="close" size={14} stroke={1.2} /></button>
</div>

<style>
  .controls {
    display: flex;
    align-self: stretch;
  }
  /* As tall as the bar they're in, to its very edges, so the screen's corner still closes a
     maximized window. What shows is a circle, set in from the window's round corner. */
  button {
    --in: 0px;
    position: relative;
    isolation: isolate;
    width: calc(40px + var(--in));
    padding-right: var(--in);
    display: grid;
    place-items: center;
    color: var(--text-2);
    transition: color var(--quick);
  }
  .close {
    --in: 12px;
  }
  button::before {
    content: "";
    position: absolute;
    z-index: -1;
    top: 50%;
    left: 3px;
    width: 34px;
    height: 34px;
    translate: 0 -50%;
    border-radius: 50%;
    transition: background var(--quick);
  }
  button:focus-visible {
    outline: none;
  }
  button:focus-visible::before {
    outline: 2px solid var(--text);
    outline-offset: -2px;
  }
  button:hover {
    color: var(--text);
  }
  button:hover::before {
    background: rgb(var(--fg) / 0.08);
  }
  .close:hover::before {
    background: rgb(var(--fg) / 0.16);
  }
</style>
