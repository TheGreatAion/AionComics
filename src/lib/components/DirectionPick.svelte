<script lang="ts">
  // Which way something reads: left to right, right to left, or scrolling top to bottom.
  import { DIRECTIONS, type Direction } from "$lib/manage.svelte";
  import Icon from "./Icon.svelte";

  // Each arrow on the side it points to: left, down, right.
  const ORDER = (["manga", "webtoon", "comic"] as const).map((key) => DIRECTIONS.find((d) => d.key === key)!);

  let { value, of, onpick }: { value: Direction; /** What it's for, for screen readers. */ of: string; onpick: (d: Direction) => void } = $props();
</script>

<div class="dirs" role="radiogroup" aria-label="Reading direction of {of}">
  {#each ORDER as d (d.key)}
    <button class:on={value === d.key} role="radio" aria-checked={value === d.key} aria-label={d.name} title="{d.name}: {d.for}" onclick={() => value !== d.key && onpick(d.key)}>
      <Icon name={d.icon} size={17} />
    </button>
  {/each}
</div>

<style>
  .dirs {
    flex: none;
    display: flex;
    border: 1px solid var(--field-edge);
    border-radius: var(--r-sm);
    overflow: hidden;
  }
  button {
    display: grid;
    place-items: center;
    width: 38px;
    height: 32px;
    color: var(--text-2);
    transition:
      color var(--quick),
      background var(--quick);
  }
  button + button {
    border-left: 1px solid var(--field-edge);
  }
  button:hover:not(.on) {
    color: var(--text);
  }
  .on {
    background: var(--text);
    color: var(--bg);
  }
  button:focus-visible {
    outline-offset: -3px;
  }
</style>
