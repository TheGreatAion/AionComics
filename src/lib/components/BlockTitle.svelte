<script module lang="ts">
  const FACE = '100px "Bebas Neue"';
  let ctx: CanvasRenderingContext2D | null = null;
  const measure = (text: string) => {
    ctx ??= document.createElement("canvas").getContext("2d")!;
    ctx.font = `${FACE}, "Geist Variable", system-ui, sans-serif`;
    return ctx.measureText(text);
  };
</script>

<script lang="ts">
  import { setBlock } from "$lib/titles";

  // A book's name as a block of capitals: every line set to the same width, inside `height`.
  let { text, width, height }: { text: string; width: number; height: number } = $props();

  const here = document.fonts.check(FACE);
  let ready = $state(here);
  if (!here) document.fonts.load(FACE).then(() => (ready = true));

  const block = $derived.by(() => {
    if (!width || !height) return null;
    void ready; // measured again once the letters are here
    const ink = measure(text.toUpperCase());
    // Capitals are 0.7 of the size; accents and other scripts stand taller, commas and tails hang lower.
    const up = Math.max(0.7, ink.actualBoundingBoxAscent / 100);
    return { up, ...setBlock(text, width, height, (t) => measure(t.toUpperCase()).width, up) };
  });
</script>

<h1 title={text} style:row-gap="{block?.gap ?? 0}px">
  {#each block?.rows ?? [] as row, i}
    <span style:font-size="{row.fs}px" style:height="{row.fs * block!.up}px"><span>{row.text}{i < block!.rows.length - 1 ? " " : ""}</span></span>
  {/each}
</h1>

<style>
  h1 {
    display: grid;
    font-family: var(--display);
    font-weight: 400;
    text-transform: uppercase;
  }
  /* Each line is exactly as tall as its capitals, standing on its foot. */
  h1 > span {
    display: flex;
    align-items: flex-end;
    line-height: 1;
    white-space: pre;
  }
  /* Bebas' letters stand 0.2 of their size above the line box's foot. */
  h1 > span > span {
    translate: 0 0.2em;
  }
</style>
