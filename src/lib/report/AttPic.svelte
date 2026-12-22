<script lang="ts">
  // A picture of something added to a report: the picture itself, a page's panels as boxes, the
  // steps written down, or a sign for a clip or a file.
  import { invoke } from "@tauri-apps/api/core";
  import Icon from "$lib/components/Icon.svelte";
  import { rep, type Att } from "./report.svelte";

  let { a, small = false, full = false }: { a: Att; small?: boolean; full?: boolean } = $props();

  const pic = $derived(rep.thumbs[a.name] ?? "");
  // Panels are drawn on a page 100 high, as wide as the page is.
  const pw = $derived(Math.round(100 * (a.aspect || 0.72)));
  let clip = $state("");
  $effect(() => {
    const r = rep.report ?? rep.thread;
    if (!full || a.kind !== "clip" || !r) return;
    invoke<string>("report_file", { id: r.id, name: a.name }).then((u) => (clip = u)).catch(() => {});
  });
</script>

{#if a.kind === "panels" && a.panels}
  <svg class="boxes" viewBox="0 0 {pw} 100" preserveAspectRatio="xMidYMid meet" aria-label={a.label}>
    <rect x="0" y="0" width={pw} height="100" fill="#1b1b1b" />
    {#each a.panels as p, i (i)}
      {@const added = a.added?.includes(i)}
      <rect
        x={p.x * pw + 0.8}
        y={p.y * 100 + 0.8}
        width={Math.max(0, p.w * pw - 1.6)}
        height={Math.max(0, p.h * 100 - 1.6)}
        fill={added ? "rgba(242,194,48,.14)" : "none"}
        stroke={added ? "#f2c230" : "#ddd"}
        stroke-width="1"
        stroke-dasharray={added ? "2.5 1.5" : undefined}
      />
      {#if !small}<text x={p.x * pw + 3} y={p.y * 100 + 7} font-size="5.5" font-weight="700" fill={added ? "#f2c230" : "#ddd"}>{i + 1}</text>{/if}
    {/each}
  </svg>
{:else if a.kind === "steps" && a.steps}
  {#if small}
    <Icon name="steps" size={22} />
  {:else}
    <ol class="steps" class:full>
      {#each a.steps as s, i (i)}<li>{s}</li>{/each}
    </ol>
  {/if}
{:else if a.kind === "clip"}
  {#if full && clip}
    <!-- svelte-ignore a11y_media_has_caption -->
    <video src={clip} controls autoplay></video>
  {:else}
    <span class="sign"><Icon name="film" size={small ? 22 : 30} />{#if !small}<small>{a.note}</small>{/if}</span>
  {/if}
{:else if pic}
  <img src={pic} alt={a.label} class:cover={small} />
{:else}
  <span class="sign"><Icon name={/\.(png|jpe?g|gif|webp|bmp)$/i.test(a.name) ? "image" : "clip"} size={small ? 22 : 30} /></span>
{/if}

<style>
  img,
  video,
  .boxes {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  img.cover {
    object-fit: cover;
    object-position: top left;
  }
  .steps {
    align-self: stretch;
    justify-self: stretch;
    margin: 0;
    padding: 12px 14px 0 32px;
    font-size: var(--u-fine);
    line-height: 1.7;
    color: var(--text-2);
    background: var(--raised);
    overflow: hidden;
  }
  .steps.full {
    overflow: auto;
    padding: 18px 20px 18px 40px;
    font-size: 14px;
  }
  .steps li::marker {
    color: var(--text-3);
  }
  .sign {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    color: #aaa;
  }
  .sign small {
    font-size: 12px;
  }
</style>
