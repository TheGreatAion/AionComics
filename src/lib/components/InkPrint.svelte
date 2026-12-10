<script module lang="ts">
  let count = 0;
</script>

<script lang="ts">
  import { coverUrl, printUrl } from "$lib/api";
  import { rgb } from "$lib/color";
  import { motionMs } from "$lib/look.svelte";
  import { isDecoded, markDecoded } from "$lib/preload";
  // A cover blown up to fill its panel and printed in a single ink: the art's shadows to its lights,
  // near-black to a deep shade of `hue`, the same on both themes (its panel takes the dark colors,
  // see .inked in app.css). With no hue (a gray cover, or one the ink would make teal) it prints in
  // plain gray. `at` is how far down the cover (0 to 100) the panel shows. The small cover shows
  // straight away, softly, and the sharp print takes over when it's ready, which may mean opening
  // the comic if it hasn't been made yet.
  let { id, hue, at = 50 }: { id: number; hue: number | null; at?: number } = $props();

  const filterId = `ink-${++count}`;
  const sharpSrc = $derived(printUrl(id));
  // If this print is already decoded in memory (e.g. pre-warmed on tab hover/idle), paint sharp on
  // frame 0 with no blurred placeholder and no fade delay.
  const preDecoded = $derived(isDecoded(sharpSrc));
  // Which cover's sharp print has loaded, and which has finished fading in, after which the soft one
  // under it is only more to paint. Kept by cover rather than reset when it changes: the page handing
  // over fresh details of the same book (as it does after a scan) doesn't load the picture again, so
  // a reset would never be undone and the print would stay hidden.
  let sharpId = $state<number | null>(null);
  let settledId = $state<number | null>(null);
  let instantId = $state<number | null>(null);
  let sharpImg = $state<HTMLImageElement>();
  const sharp = $derived(preDecoded || sharpId === id);
  const settled = $derived(preDecoded || settledId === id);
  const instant = $derived(preDecoded || instantId === id);

  function markLoaded(forId: number, immediate = false) {
    markDecoded(printUrl(forId));
    sharpId = forId;
    if (immediate || motionMs(1, 1) === 0) {
      instantId = forId;
      settledId = forId;
    }
  }
  $effect.pre(() => {
    if (sharpImg?.complete && sharpImg.naturalWidth > 0) markLoaded(id, true);
  });

  const near = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const ink = $derived.by(() => {
    const [from, to] = [near("#12100e"), hue === null ? near("#4a4640") : rgb(hue, 0.46, 0.33)];
    return [0, 1, 2].map((i) => `${from[i].toFixed(3)} ${to[i].toFixed(3)}`);
  });
</script>

<div class="print" aria-hidden="true">
  <svg width="0" height="0">
    <filter id={filterId} color-interpolation-filters="sRGB">
      <feColorMatrix type="matrix" values=".3 .59 .11 0 0 .3 .59 .11 0 0 .3 .59 .11 0 0 0 0 0 1 0" />
      <feComponentTransfer>
        <feFuncR type="table" tableValues={ink[0]} />
        <feFuncG type="table" tableValues={ink[1]} />
        <feFuncB type="table" tableValues={ink[2]} />
      </feComponentTransfer>
    </filter>
  </svg>
  {#key id}
    {#if !settled}
      <img
        class="soon"
        src={coverUrl(id)}
        alt=""
        fetchpriority="high"
        decoding="async"
        style:object-position="50% {at}%"
        style:filter="url(#{filterId}) blur(3px)"
      />
    {/if}
    <img
      bind:this={sharpImg}
      class="sharp"
      class:in={sharp}
      class:instant
      src={sharpSrc}
      alt=""
      fetchpriority="high"
      decoding="async"
      style:object-position="50% {at}%"
      style:filter="url(#{filterId})"
      onload={() => markLoaded(id)}
      ontransitionend={() => (settledId = id)}
    />
  {/key}
</div>

<style>
  .print {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
  }
  svg {
    position: absolute;
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  /* A touch larger, so its soft edge stays outside the panel. */
  .soon {
    transform: scale(1.02);
  }
  .sharp {
    opacity: 0;
    transition: opacity var(--normal);
  }
  .sharp.in {
    opacity: 1;
  }
  .sharp.instant {
    opacity: 1;
    transition: none;
  }
</style>
