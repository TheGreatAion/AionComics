<script lang="ts">
  import { arcName, coverUrl, type CvArc, type CvArcPart } from "$lib/api";
  import { askAgain } from "$lib/pictures";
  import { nav, openReader } from "$lib/state.svelte";
  import Icon from "$lib/components/Icon.svelte";

  // A story arc as Comic Vine reads it: every part in order, across every series it runs through,
  // the ones here and the ones that aren't.
  let { arc }: { arc: CvArc } = $props();

  // Comic Vine names some arcs after the event they're part of first ('"Justice League" DC K.O.').
  const title = $derived(arcName(arc.name));
  const parts = $derived(arc.parts);
  const own = $derived(parts.filter((p) => p.book));
  const read = $derived(own.filter((p) => p.book!.read));
  const series = $derived([...new Set(parts.map((p) => p.series).filter(Boolean))]);
  const years = $derived(parts.map((p) => p.date?.slice(0, 4)).filter((y): y is string => !!y).sort());
  const span = $derived(years.length ? (years[0] === years[years.length - 1] ? years[0] : `${years[0]} to ${years[years.length - 1]}`) : "");

  // What to read next: the first part here that isn't read. Parts before it that aren't here are
  // counted, so it's clear the story skips them.
  const next = $derived(own.find((p) => !p.book!.read) ?? null);
  const lastRead = $derived(Math.max(0, ...read.map((p) => p.part)));
  const gap = $derived(next ? parts.filter((p) => p.part > lastRead && p.part < next.part && !p.book).length : 0);

  let show = $state<"all" | "yours" | "missing">("all");
  const shown = $derived(show === "yours" ? own : show === "missing" ? parts.filter((p) => !p.book) : parts);

  const cover = (p: CvArcPart) => (p.book ? coverUrl(p.book.id) : p.image);
  const name = (p: CvArcPart) => `${p.series ?? "Unknown series"}${p.number ? ` #${p.number}` : ""}`;
  const progress = (p: CvArcPart) => (p.book && !p.book.read && p.book.currentPage > 0 && p.book.numPages ? p.book.currentPage / p.book.numPages : 0);
</script>

<div class="arc">
  <div class="band" class:pic={!!arc.image}>
    <div class="caption">Story arc{#if arc.publisher}&ensp;·&ensp;{arc.publisher}{/if}</div>
    <div class="words">
      <h1>{title}</h1>
      {#if arc.deck}<p class="deck">{arc.deck}</p>{/if}
      <div class="facts">
        {parts.length} {parts.length === 1 ? "part" : "parts"}{#if series.length > 1}{` across ${series.length} series`}{/if}{#if span}, {span}{/if}&ensp;·&ensp;reading order from Comic Vine
      </div>
    </div>
    {#if arc.image}<img src={arc.image} alt="" onerror={(e) => askAgain(e, arc.image!, null, (img) => img.remove())} />{/if}
  </div>

  <div class="meter" class:thin={parts.length > 80}>
    {#each parts as p (p.part)}<i class:have={!!p.book} class:read={p.book?.read} title="Part {p.part}: {name(p)}"></i>{/each}
  </div>
  <div class="legend">
    <span><b class="read"></b>Read {read.length}</span>
    <span><b class="have"></b>In your library {own.length - read.length}</span>
    <span><b></b>Not in your library {parts.length - own.length}</span>
  </div>

  {#if next?.book}
    {@const b = next.book}
    <div class="nextup">
      <img src={coverUrl(b.id)} alt="" />
      <div class="what">
        <div class="t">Read next: {name(next)}, part {next.part} of {parts.length}</div>
        <div class="d">
          {#if gap}The {gap === 1 ? "part" : `${gap} parts`} before it {gap === 1 ? "isn't" : "aren't"} in your library.
          {:else if read.length}Straight after the last one you read.
          {:else}Where the story starts in your library.{/if}
        </div>
      </div>
      <button class="btn play" data-ready={b.id} onclick={() => openReader(b.id)}><Icon name="play" size={14} />{b.currentPage > 0 ? "Resume" : "Read"}</button>
    </div>
  {/if}

  <div class="bar">
    <button class:on={show === "all"} onclick={() => (show = "all")}>Reading order · {parts.length}</button>
    <button class:on={show === "yours"} onclick={() => (show = "yours")}>Yours · {own.length}</button>
    <button class:on={show === "missing"} onclick={() => (show = "missing")}>Missing · {parts.length - own.length}</button>
    {#if series.length > 1}<span class="r">{series.length} series</span>{/if}
  </div>

  <div class="order">
    {#each shown as p (p.part)}
      {@const src = cover(p)}
      {@const sub = [p.name, p.date?.slice(0, 7)].filter(Boolean).join(" · ")}
      {#if p.book}
        {@const b = p.book}
        <button
          class="part"
          class:next={next?.part === p.part}
          data-nav
          data-ready={b.id}
          title="{name(p)}: {b.label}"
          onclick={() => nav.go({ name: "series", id: b.seriesId, book: b.id })}
          ondblclick={() => openReader(b.id)}
        >
          <span class="art">
            {#if src}<img {src} alt="" loading="lazy" />{/if}
            <span class="no">Part {p.part}</span>
            {#if b.read}<span class="tick"><Icon name="check" size={12} /></span>{/if}
            {#if progress(p)}<span class="prog" style="width: {progress(p) * 100}%"></span>{/if}
          </span>
          <span class="cap">{name(p)}</span>
          {#if sub}<span class="sub">{sub}</span>{/if}
        </button>
      {:else}
        <div class="part missing" title="{name(p)}: not in your library">
          <span class="art">
            {#if src}<img {src} alt="" loading="lazy" />{/if}
            <span class="no">Part {p.part}</span>
          </span>
          <span class="cap">{name(p)}</span>
          {#if sub}<span class="sub">{sub}</span>{/if}
          <span class="miss">Not in your library</span>
        </div>
      {/if}
    {/each}
  </div>
</div>

<style>
  .arc {
    padding: 0 var(--pad);
  }
  .band {
    position: relative;
    padding: 44px 30px 28px;
    border: 4px solid var(--panel-line);
    background: var(--raised);
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 30px;
    align-items: end;
  }
  .band.pic {
    grid-template-columns: minmax(0, 1fr) 150px;
  }
  .band > .caption {
    position: absolute;
    left: -4px;
    top: -4px;
  }
  h1 {
    margin: 8px 0 0;
    font: 400 var(--t-page) / 0.94 var(--display);
    letter-spacing: 0.01em;
    overflow-wrap: anywhere;
  }
  .deck {
    margin-top: 14px;
    max-width: 68ch;
    color: var(--text-2);
    font-size: var(--u-read);
    line-height: 1.55;
  }
  .facts {
    margin-top: 12px;
    color: var(--text-3);
    font-size: var(--u-fine);
  }
  .band img {
    width: 150px;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    box-shadow: var(--shadow-pop);
  }
  .meter {
    margin-top: 26px;
    display: flex;
    gap: 3px;
  }
  .meter.thin {
    gap: 1px;
  }
  .meter i,
  .legend b {
    border: 1px dashed rgb(var(--fg) / 0.32);
    background: transparent;
  }
  .meter i {
    flex: 1;
    height: 12px;
    border-radius: var(--r-xs);
  }
  .meter i.have,
  .legend b.have {
    border: 1px solid var(--field-edge);
    background: transparent;
  }
  .meter i.read,
  .legend b.read {
    border: 1px solid var(--text);
    background: var(--text);
  }
  .meter.thin i {
    border: 0;
    background: rgb(var(--fg) / 0.1);
  }
  .meter.thin i.have {
    background: rgb(var(--fg) / 0.35);
  }
  .meter.thin i.read {
    background: var(--text);
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 22px;
    margin-top: 10px;
    color: var(--text-2);
    font-size: var(--u-fine);
  }
  .legend b {
    display: inline-block;
    width: 10px;
    height: 10px;
    margin-right: 7px;
    border-radius: var(--r-xs);
    vertical-align: -1px;
  }
  .nextup {
    display: flex;
    align-items: center;
    gap: 18px;
    margin-top: 26px;
    padding: 16px 18px;
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    background: rgb(var(--fg) / 0.03);
  }
  .nextup img {
    width: 54px;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    flex: none;
  }
  .nextup .what {
    min-width: 0;
  }
  .nextup .t {
    font-size: var(--u-body);
    color: var(--text);
  }
  .nextup .d {
    margin-top: 4px;
    font-size: var(--u-fine);
    color: var(--text-3);
  }
  .play {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    margin-left: auto;
    flex: none;
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin: 34px 0 18px;
  }
  .bar button {
    padding: 6px 14px;
    border: 1px solid var(--line);
    border-radius: var(--r-full);
    color: var(--text-2);
    font-size: var(--u-body);
    transition:
      background var(--quick),
      color var(--quick);
  }
  .bar button:hover {
    color: var(--text);
  }
  .bar button.on {
    background: var(--text);
    color: var(--bg);
    border-color: var(--text);
  }
  .bar .r {
    margin-left: auto;
    color: var(--text-3);
    font-size: var(--u-fine);
  }
  .order {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(132px, 1fr));
    gap: 28px 20px;
  }
  .part {
    position: relative;
    display: flex;
    flex-direction: column;
    text-align: left;
    min-width: 0;
  }
  .art {
    position: relative;
    display: block;
    aspect-ratio: 2 / 3;
    background: var(--track);
    transition: transform var(--normal) var(--ease);
  }
  button.part:hover .art {
    transform: translateY(-3px);
  }
  .art img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .missing img {
    filter: grayscale(1) brightness(0.55);
    opacity: 0.7;
  }
  .missing .art {
    outline: 1px dashed rgb(var(--fg) / 0.25);
    outline-offset: 3px;
  }
  .no {
    position: absolute;
    left: 6px;
    top: 6px;
    padding: 2px 7px;
    border-radius: var(--r-sm);
    background: rgb(0 0 0 / 0.72);
    color: #ddd;
    font-size: 12px;
  }
  .tick {
    position: absolute;
    right: -8px;
    top: -8px;
    width: 22px;
    height: 22px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: var(--text);
    color: var(--bg);
  }
  .prog {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 3px;
    background: var(--text);
  }
  .part.next .art {
    box-shadow: 0 0 0 3px var(--text);
  }
  .cap {
    margin-top: 8px;
    font-size: var(--u-body);
    color: var(--text);
    line-height: 1.3;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    margin-top: 2px;
    font-size: 12px;
    color: var(--text-3);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .missing .cap {
    color: var(--text-2);
  }
  .miss {
    margin-top: 4px;
    font-size: 12px;
    color: var(--text-3);
  }
</style>
