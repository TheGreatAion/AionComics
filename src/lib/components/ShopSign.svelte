<script lang="ts">
  // The sign on the shop's door while the comics drive is away: Back soon, turned over to Open and
  // taken down when it returns. Hangs from the top of the panel it's in. Pressing a cover swings it.
  import { away, justGone, words } from "$lib/away.svelte";
  import { motionMs } from "$lib/look.svelte";

  let { small = false }: { small?: boolean } = $props();

  let hang = $state<HTMLElement>();
  const a = $derived(away.now ?? away.back);
  const say = $derived(a && words(a));

  let heard = away.knocks;
  $effect(() => {
    if (away.knocks === heard) return;
    heard = away.knocks;
    if (!motionMs(1, 1) || !away.now) return;
    hang?.animate(
      [0, 9, -7, 4.5, -2.5, 1, 0].map((d) => ({ rotate: `${d}deg` })),
      { duration: 1900, easing: "ease-in-out" },
    );
  });
</script>

{#if say}
  <!-- What it says is announced once for the whole window (see +page.svelte). -->
  <div class="door" class:small class:fresh={justGone()} class:back={!away.now} aria-hidden="true">
    <div class="hang" bind:this={hang}>
      <svg viewBox="0 0 420 200" preserveAspectRatio="none"><path d="M210 0L70 200M210 0L350 200" vector-effect="non-scaling-stroke" /></svg>
      <div class="sign">
        <div class="face">
          {#if small}
            <p>{say.gone.replace(/\.$/, "")}</p>
            <b>Back soon</b>
            <p>Look around all you like.</p>
          {:else}
            <p>Sorry, we're closed</p>
            <b>Back soon</b>
            <p>{say.gone}<br />{say.todo}</p>
          {/if}
        </div>
        <div class="face open">
          <p>Come in, we're</p>
          <b>Open</b>
          <p>{say.back}</p>
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  /* Cuts the sign off at the panel's top edge as it drops in and is taken down. */
  .door {
    --w: min(420px, 84cqw);
    --string: 84px;
    --high: 214px;
    --up: -460px;
    position: absolute;
    inset: 0;
    z-index: 5;
    clip-path: inset(0 -200px -400px);
    pointer-events: none;
  }
  .hang {
    position: absolute;
    left: 50%;
    top: 0;
    width: var(--w);
    margin-left: calc(var(--w) / -2);
    transform-origin: 50% 0;
    perspective: 1100px;
    animation: sway 3.2s ease-out both;
  }
  .fresh .hang {
    animation:
      drop 0.7s cubic-bezier(0.2, 1.2, 0.4, 1) 0.4s both,
      sway 3.2s ease-out 1s both;
  }
  .back .hang {
    translate: 0 var(--up);
    animation: lift 0.8s cubic-bezier(0.6, -0.2, 0.8, 0.5) 2.3s backwards;
  }
  @keyframes drop {
    from {
      translate: 0 var(--up);
    }
  }
  @keyframes lift {
    from {
      translate: 0 0;
    }
  }
  @keyframes sway {
    0%,
    100% {
      rotate: 0deg;
    }
    12% {
      rotate: 3.4deg;
    }
    32% {
      rotate: -2.5deg;
    }
    52% {
      rotate: 1.6deg;
    }
    72% {
      rotate: -0.9deg;
    }
    88% {
      rotate: 0.4deg;
    }
  }
  svg {
    display: block;
    width: 100%;
    height: var(--string);
    stroke: #c9c1b1;
    stroke-width: 3;
    fill: none;
  }
  .sign {
    position: relative;
    height: var(--high);
    transform-style: preserve-3d;
  }
  .back .sign {
    transform: rotateY(180deg);
    animation: turn 0.8s cubic-bezier(0.5, 0, 0.2, 1) 0.15s backwards;
  }
  @keyframes turn {
    from {
      transform: none;
    }
  }
  /* Card with an inked border, in either theme. */
  .face {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 14px;
    backface-visibility: hidden;
    background: #e6dfd1;
    color: #141414;
    border: 6px solid #141414;
    box-shadow:
      0 0 0 5px #e6dfd1,
      0 26px 44px rgb(0 0 0 / 0.65);
    text-align: center;
  }
  .face.open {
    transform: rotateY(180deg);
    background: #141414;
    color: #e6dfd1;
    border-color: #e6dfd1;
    box-shadow:
      0 0 0 5px #141414,
      0 26px 44px rgb(0 0 0 / 0.65);
  }
  b {
    font: 400 clamp(56px, 24cqw, 106px) / 0.88 var(--display);
    white-space: nowrap;
  }
  p {
    font-size: 15px;
    line-height: 1.4;
    padding-top: 8px;
  }
  p:first-child {
    padding: 0 0 6px;
    font-weight: 600;
  }
  /* Beside a page's title: near the panel's right side, clear of most names. */
  .small {
    --w: 270px;
    --string: 52px;
    --high: 150px;
    --up: -260px;
  }
  .small .hang {
    left: 82%;
  }
  .small b {
    font-size: 70px;
  }
  .small p {
    font-size: 13.5px;
    padding: 3px 0;
  }
  @media (max-width: 760px) {
    .small {
      --w: 236px;
    }
    .small .hang {
      left: 50%;
    }
    .small b {
      font-size: 56px;
    }
  }
</style>
