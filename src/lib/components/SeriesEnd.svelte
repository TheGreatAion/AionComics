<script lang="ts">
  // The end of a series: its books dealt out in a fan, one by one, and "All 5 read" stamped across
  // them. Its last book's end card, only for a series known to be over.
  import type { Snippet } from "svelte";
  import { coverUrl, unitWord, type SeriesEnd } from "$lib/api";
  import { motionMs } from "$lib/look.svelte";
  import { printed } from "$lib/titles";

  let { end, children }: { end: SeriesEnd; children?: Snippet } = $props();

  const MOST = 5;
  // Where each cover is thrown in from: far off to one side, turned.
  const THROWN = [
    [-1100, -200, -50],
    [1100, -100, 50],
    [-900, 500, -60],
    [1000, 500, 60],
    [0, -900, 14],
  ];
  // The first and the last, and what's between them evenly.
  const fan = $derived.by(() => {
    const n = Math.min(MOST, end.books.length);
    return Array.from({ length: n }, (_, i) => end.books[n === 1 ? 0 : Math.round((i * (end.books.length - 1)) / (n - 1))]);
  });
  const n = $derived(end.books.length);
  const landed = $derived(0.15 + fan.length * 0.13);
  const stats = $derived([
    `${n.toLocaleString()} ${unitWord(end.isManga, n)}`,
    ...(end.pages ? [`${end.pages.toLocaleString()} pages`] : []),
    end.days > 1 ? `finished in ${end.days.toLocaleString()} days` : "finished in a day",
  ]);
</script>

<div class="run" style:--t="{motionMs(720, 1000)}ms" style:--stamp="calc(var(--t) * {landed + 0.35})">
  <div class="fan">
    <div class="caption">The end</div>
    {#each fan as id, i (id)}
      {@const [x, y, r] = THROWN[(i + MOST - fan.length) % MOST]}
      <img
        src={coverUrl(id)}
        alt=""
        style:--x="{x}px"
        style:--y="{y}px"
        style:--r="{r}deg"
        style:--to="{(i - (fan.length - 1) / 2) * 11}deg"
        style:animation-delay="calc(var(--t) * {0.15 + i * 0.13})"
      />
    {/each}
    <svg class="hit" width="420" height="260" viewBox="-210 -130 420 260" aria-hidden="true">
      {#each Array.from({ length: 18 }) as _, i}
        {@const a = ((i * 20 + 7) * Math.PI) / 180}
        <line x1={Math.cos(a) * 150} y1={Math.sin(a) * 58} x2={Math.cos(a) * 200} y2={Math.sin(a) * 100} />
      {/each}
    </svg>
    <div class="all">All {n.toLocaleString()} read</div>
  </div>
  <h2>{printed(end.name)}</h2>
  <p class="fine">{stats.join("  ·  ")}</p>
  {@render children?.()}
</div>

<style>
  .run {
    --card: min(250px, calc((100vh - 420px) * 2 / 3));
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    max-width: calc(100vw - 48px);
  }
  .fan {
    position: relative;
    width: var(--card);
    height: calc(var(--card) * 1.5);
    margin: 34px 0 calc(var(--card) * 0.34);
    animation: jolt calc(var(--t) * 0.27) ease-out calc(var(--stamp) + var(--t) * 0.17);
  }
  .fan img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    border: 4px solid var(--ink);
    outline: 2px solid var(--paper);
    box-shadow: var(--shadow-pop);
    transform-origin: 50% 160%;
    transform: rotate(var(--to));
    animation: land calc(var(--t) * 0.34) cubic-bezier(0.2, 0.7, 0, 1) backwards;
  }
  @keyframes land {
    from {
      opacity: 0;
      transform: translate(var(--x), var(--y)) scale(1.35) rotate(var(--r));
    }
    20% {
      opacity: 1;
    }
  }
  .caption {
    position: absolute;
    left: 50%;
    top: -34px;
    z-index: 2;
    translate: -50% 0;
    animation: drop calc(var(--t) * 0.2) cubic-bezier(0.3, 1.35, 0.5, 1) calc(var(--stamp) - var(--t) * 0.2) backwards;
  }
  @keyframes drop {
    from {
      opacity: 0;
      transform: translateY(-30px);
    }
  }
  .all {
    position: absolute;
    left: 50%;
    bottom: 5%;
    z-index: 3;
    padding: 12px 20px 7px;
    white-space: nowrap;
    background: var(--paper);
    color: var(--ink);
    border: 4px solid var(--ink);
    font: 400 48px/1 var(--display);
    text-transform: uppercase;
    translate: -50% 0;
    transform: rotate(-4deg);
    animation: stamp calc(var(--t) * 0.4) linear var(--stamp) backwards;
  }
  @keyframes stamp {
    from {
      opacity: 0;
      transform: rotate(-16deg) scale(2.6);
      animation-timing-function: cubic-bezier(0.6, 0, 1, 0.6);
    }
    15% {
      opacity: 1;
    }
    50% {
      transform: rotate(-4deg) scale(0.93);
      animation-timing-function: ease-out;
    }
  }
  @keyframes jolt {
    20% {
      transform: translateY(8px) scale(0.965);
    }
  }
  /* Short lines round the stamp as it hits. */
  .hit {
    position: absolute;
    left: 50%;
    bottom: calc(5% + 36px);
    z-index: 2;
    translate: -50% 50%;
    overflow: visible;
    opacity: 0;
    animation: burst calc(var(--t) * 0.26) ease-out calc(var(--stamp) + var(--t) * 0.2);
  }
  .hit line {
    stroke: var(--paper);
    stroke-width: 6;
  }
  @keyframes burst {
    from {
      opacity: 1;
      transform: scale(0.85);
    }
    70% {
      opacity: 1;
    }
    to {
      opacity: 0;
      transform: scale(1.45);
    }
  }
  h2 {
    margin: 0;
    color: var(--text);
    font: 400 clamp(40px, 6vw, 84px) / 0.95 var(--display);
    text-transform: uppercase;
    overflow-wrap: anywhere;
    animation: rise calc(var(--t) * 0.4) var(--ease) calc(var(--stamp) + var(--t) * 0.28) backwards;
  }
  p {
    margin: 12px 0 26px;
    white-space: pre-wrap;
    color: var(--text-2);
    animation: rise calc(var(--t) * 0.4) var(--ease) calc(var(--stamp) + var(--t) * 0.45) backwards;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(24px);
    }
  }
  @media (max-width: 700px) {
    .run {
      --card: min(170px, calc((100vh - 420px) * 2 / 3));
    }
    .all {
      font-size: 34px;
    }
  }
</style>
