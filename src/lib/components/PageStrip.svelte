<script lang="ts">
  // The heading of a page that isn't about your comics (Settings, Stats, Files and the like): its
  // name in a slim frame. The tall panels with covers in their letters are for comics only.
  let { title, note = "" }: { title: string; note?: string } = $props();
</script>

<header class="strip">
  <h1>{title}</h1>
  {#if note}<p>{note}</p>{/if}
</header>

<style>
  .strip {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 2px 24px;
    margin: 64px var(--pad) 0;
    padding: 14px 22px 9px;
    border: 4px solid var(--panel-line);
    background: var(--raised);
  }
  h1 {
    font: 400 var(--t-mid)/1 var(--display);
    letter-spacing: 0.02em;
  }
  p {
    color: var(--text-2);
  }
</style>
