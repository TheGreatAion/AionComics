<script lang="ts">
  // The first time the window is closed while another device can read: AionComics stays by the clock
  // (see tray.rs). Asked once; after that, closing hides it straight away.
  import { api } from "$lib/api";
  import { mac } from "$lib/os";
  import { sheets } from "$lib/state.svelte";
  import Sheet from "./Sheet.svelte";

  const close = () => (sheets.closing = false);
  function answer(go: () => Promise<void>) {
    close();
    void go();
  }
  function onkey(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    close();
  }
</script>

<svelte:window onkeydowncapture={onkey} />

<Sheet label="Still sharing" caption="Other devices" title="Still sharing" size="small" top closeTitle="Keep AionComics open" onclose={close}>
  <p>AionComics will keep running so your other devices can read. Find it {mac ? "in the menu bar" : "by the clock"} to open it again or quit.</p>
  {#snippet foot()}
    <span class="grow"></span>
    <button class="link" onclick={() => answer(api.quit)}>Quit instead</button>
    <button class="pill" onclick={() => answer(api.keepSharing)}>Got it</button>
  {/snippet}
</Sheet>

<style>
  p {
    padding: 10px 34px 24px;
    color: var(--text-2);
    font-size: var(--u-read);
    line-height: 1.5;
  }
</style>
