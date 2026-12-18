<script lang="ts">
  import { untrack } from "svelte";
  import { addMenu } from "$lib/add.svelte";
  import { libraryMenu, noteLibrary, seriesMenu } from "$lib/manage.svelte";
  import { api, listText, plainText, unitWord, type CollectionView, type SeriesSummary, type SeriesView } from "$lib/api";
  import { lib, nav, openReader } from "$lib/state.svelte";
  import {
    computeHeaderPick,
    getCachedCollection,
    isCollectionFresh,
    loadCollection,
    prepareNextHeader,
    takeHeaderPick,
    type BackdropPick,
  } from "$lib/preload";
  import Cover from "$lib/components/Cover.svelte";
  import SeriesTile from "$lib/components/SeriesTile.svelte";
  import LetterHeadline from "$lib/components/LetterHeadline.svelte";
  import InkPrint from "$lib/components/InkPrint.svelte";
  import { look } from "$lib/look.svelte";
  import Icon, { type IconName } from "$lib/components/Icon.svelte";

  type Sort = "name" | "read" | "added" | "rating";
  // Each sort is a symbol; its name is the tooltip.
  const SORTS: { key: Sort; title: string; icon: IconName | null }[] = [
    { key: "name", title: "A to Z", icon: null },
    { key: "read", title: "Recently read", icon: "clock" },
    { key: "added", title: "Recently added", icon: "arrived" },
    { key: "rating", title: "Your best rated", icon: "star" },
  ];

  // Which series to show, besides all of them. Pressing the one that's on goes back to all.
  type Show = "unread" | "reading" | "liked";
  const SHOWS: { key: Show; title: string; icon: IconName }[] = [
    { key: "unread", title: "Only ones with books still unread", icon: "unread" },
    { key: "reading", title: "Only ones you've started and not finished", icon: "reading" },
    { key: "liked", title: "Only ones you rated 4 stars and up", icon: "starPlus" },
  ];
  const stored = (() => {
    try {
      return localStorage.getItem("aion.collectionShow");
    } catch {
      return null;
    }
  })();

  let { id }: { id: number } = $props();
  // Seed synchronously from the in-memory collection cache + pre-warmed header pick so switching
  // publisher tabs paints the headline, letter covers, and inked backdrop on frame 0.
  const initialData = untrack(() => getCachedCollection(id));
  const initialPick = initialData ? takeHeaderPick(initialData) : null;
  let data = $state.raw<CollectionView | null>(initialData);
  let letterCovers = $state.raw<number[]>(initialPick?.letterCovers ?? []);
  let backdrop = $state.raw<BackdropPick | null>(initialPick?.backdrop ?? null);
  let filter = $state("");
  let pickedGroup = $state("");
  const groups = $derived.by(() => {
    const names = new Set<string>();
    for (const s of data?.series ?? []) {
      let path = s.group ?? "";
      while (path) {
        names.add(path);
        path = path.slice(0, Math.max(0, path.lastIndexOf("/")));
      }
    }
    return [...names].sort((a, b) => a.localeCompare(b));
  });
  const group = $derived(groups.includes(pickedGroup) ? pickedGroup : "");
  let sort = $state<Sort>((localStorage.getItem("aion.collectionSort") as Sort | null) ?? "name");
  let showing = $state<Show | null>(stored === "unread" || stored === "reading" || stored === "liked" ? stored : null);

  // A big library is put on screen a screenful first, the rest once the header and first screenful
  // have settled: dumping hundreds of covers on frame 2 competed with header decoding and paint.
  const FIRST = 40;
  let whole = $state(!!nav.stack[nav.stack.length - 1]?.scroll);
  $effect(() => {
    const ver = lib.version;
    const cid = id;
    let wholeTimer: ReturnType<typeof setTimeout> | undefined;
    let nextTimer: ReturnType<typeof setTimeout> | undefined;

    const settle = (d: CollectionView) => {
      noteLibrary(cid, d.series.map((s) => s.id));
      if (nav.stack[nav.stack.length - 1].scroll) whole = true;
      nav.restore();
      if (!whole) {
        wholeTimer = setTimeout(() => {
          whole = true;
        }, 120);
      }
      // Quietly pre-pick and decode a fresh header for the next visit to this publisher.
      nextTimer = setTimeout(() => prepareNextHeader(d, "low"), 500);
    };

    if (data && data.id === cid && isCollectionFresh(cid, ver)) {
      settle(data);
    } else {
      loadCollection(cid, ver).then((d) => {
        if (cid !== id) return;
        if (!letterCovers.length && !backdrop) {
          const pick = takeHeaderPick(d);
          letterCovers = pick.letterCovers;
          backdrop = pick.backdrop;
        } else {
          const kept = computeHeaderPick(d, backdrop, letterCovers);
          letterCovers = kept.letterCovers;
          backdrop = kept.backdrop;
        }
        data = d;
        settle(d);
      });
    }
    return () => {
      clearTimeout(wholeTimer);
      clearTimeout(nextTimer);
    };
  });
  $effect(() => {
    try {
      localStorage.setItem("aion.collectionSort", sort);
      if (showing) localStorage.setItem("aion.collectionShow", showing);
      else localStorage.removeItem("aion.collectionShow");
    } catch {}
  });

  const unfinished = (s: SeriesSummary) => s.readCount < s.count;
  const started = (s: SeriesSummary) => unfinished(s) && (s.inProgress || s.readCount > 0);
  // Sort once per (data, sort) so typing in the filter box only filters without re-sorting.
  const ordered = $derived.by(() => {
    const base = data?.series ?? [];
    if (sort === "read") return [...base].sort((a, b) => (b.lastReadAt ?? 0) - (a.lastReadAt ?? 0));
    if (sort === "added") return [...base].sort((a, b) => (b.lastAddedAt ?? 0) - (a.lastAddedAt ?? 0));
    // Rated first, best first; the rest after, A to Z.
    if (sort === "rating") return [...base].sort((a, b) => (b.stars ?? 0) - (a.stars ?? 0));
    return base;
  });
  const shown = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    if (!q && !showing && !group) return ordered;
    return ordered.filter((s) => {
      if (group && s.group !== group && !s.group?.startsWith(group + "/")) return false;
      if (q && !s.name.toLowerCase().includes(q)) return false;
      if (showing === "unread") return unfinished(s);
      if (showing === "reading") return started(s);
      if (showing === "liked") return (s.stars ?? 0) >= 4;
      return true;
    });
  });
  const drawn = $derived(whole ? shown : shown.slice(0, FIRST));
  const total = $derived(data?.series.reduce((n, s) => n + s.count, 0) ?? 0);

  function status(s: SeriesSummary) {
    if (s.readCount === s.count) return "Read";
    if (s.inProgress) return "Reading";
    return `${s.count} ${unitWord(s.isManga, s.count)}`;
  }

  function open(e: MouseEvent, s: SeriesSummary) {
    nav.go({ name: "series", id: s.id });
  }

  // The grid's caption box: what's shown, in what order.
  const section = $derived.by(() => {
    if (filter.trim()) return `Matching “${filter.trim()}”`;
    const order = { name: "A to Z", read: "recently read", added: "recently added", rating: "best rated first" }[sort];
    if (showing) return `${{ unread: "Still unread", reading: "Started", liked: "Rated 4 stars and up" }[showing]}, ${order}`;
    return { name: "Every series, A to Z", read: "Recently read", added: "Recently added", rating: "Your best rated" }[sort];
  });

  // With only one or two series there's room to tell each one properly instead of a grid.
  const few = $derived(!!data && data.series.length > 0 && data.series.length <= 2 && !filter.trim() && !showing && !group);
  let features = $state<SeriesView[]>([]);
  $effect(() => {
    const ss = few ? (data?.series ?? []) : [];
    Promise.all(ss.map((s) => api.series(s.id))).then((vs) => (features = vs));
  });
  let beside = $state(false);

  function credits(v: SeriesView) {
    const people = listText(v.writer).split(", ").filter(Boolean);
    const who = people.length > 2 ? `${people[0]} and ${people.length - 1} others` : people.join(" and ");
    return [who, v.years].filter(Boolean).join(" · ");
  }
  // The book to open from a feature: the one being read, else the first not yet read, in its first tab's format.
  function nextBook(v: SeriesView) {
    const books = (v.editions[0]?.sections ?? v.sections).flatMap((x) => x.comics);
    const going = books.filter((b) => b.currentPage > 0 && !b.read).sort((a, b) => (b.lastReadAt ?? 0) - (a.lastReadAt ?? 0))[0];
    return { book: going ?? books.find((b) => !b.read) ?? books[0], going: !!going };
  }
  function blurb(v: SeriesView, length: number) {
    const t = plainText(v.synopsis);
    return t.length > length ? `${t.slice(0, length).replace(/\s+\S*$/, "")}…` : t;
  }
</script>

{#snippet feature(v: SeriesView, s: SeriesSummary, width: number)}
  {@const next = nextBook(v)}
  <div class="feature" role="group" oncontextmenu={(e) => seriesMenu(e, s, false)}>
    <button class="fcover" data-nav onclick={(e) => open(e, s)} aria-label={s.name}>
      <Cover id={s.coverId} ratio={s.coverRatio} {width} />
    </button>
    <div class="fbody">
      <button class="fname" onclick={(e) => open(e, s)}>{s.name}</button>
      <div class="fmeta">{credits(v)}{credits(v) ? " · " : ""}{s.count} {unitWord(s.isManga, s.count)}</div>
      {#if blurb(v, 260)}<p class="fsyn">{blurb(v, width > 200 ? 300 : 190)}</p>{/if}
      {#if next.book}
        <button class="btn play" onclick={(e) => openReader(next.book.id, (e.currentTarget as HTMLElement).closest(".feature")?.querySelector("img") ?? null)}>
          <Icon name="play" size={14} />{next.going ? "Continue" : "Read"}
          {next.book.label}
        </button>
      {/if}
    </div>
  </div>
{/snippet}

{#if data}
  <div class="page collection">
  <!-- The headline as a comic panel: inked frame, the collection's counts in a caption box on its
       corner, and a cover printed behind the letters. -->
  <div class="top" class:inked={look.backdrop && backdrop}>
  <div class="caption count">
    {#if data.series.length}
      {data.series.length.toLocaleString()} series · {total.toLocaleString()}
      {data.isManga ? unitWord(true, total) : total === 1 ? "book" : "books"}
    {:else}
      Nothing here yet
    {/if}
  </div>
  {#if look.backdrop && backdrop}
    <InkPrint id={backdrop.id} hue={backdrop.hue} at={backdrop.at} />
  {/if}
    {#if data.series.length === 1 && features[0]}
      <LetterHeadline text={data.name} covers={letterCovers} bind:beside>
        {#snippet aside()}{@render feature(features[0], data!.series[0], 160)}{/snippet}
      </LetterHeadline>
    {:else}
      <LetterHeadline text={data.name} covers={letterCovers} />
    {/if}
  </div>
  <div class="head">
    <div class="tools" class:gone={!data.series.length}>
      <label class="filter findbar" title="Filter">
        <Icon name="search" size={15} />
        <input placeholder="" bind:value={filter} spellcheck="false" aria-label="Filter" />
      </label>
      <div class="sorts">
        {#each SHOWS as s (s.key)}
          <button class="ico" class:on={showing === s.key} title={s.title} aria-label={s.title} aria-pressed={showing === s.key} onclick={() => (showing = showing === s.key ? null : s.key)}>
            <Icon name={s.icon} size={16} />
          </button>
        {/each}
      </div>
      <div class="sorts">
        {#each SORTS as s (s.key)}
          <button class="ico" class:on={sort === s.key} title={s.title} aria-label={s.title} onclick={() => (sort = s.key)}>
            {#if s.icon}<Icon name={s.icon} size={16} />{:else}<span class="az fine">A–Z</span>{/if}
          </button>
        {/each}
      </div>
    </div>
    <button class="ico add pc-only" title="Add a series" aria-label="Add a series" onclick={(e) => addMenu(e, { collection: data!.id, title: data!.name })}>
      <Icon name="plus" size={18} />
    </button>
    <button
      class="ico add"
      title="More"
      aria-label="More"
      onclick={(e) => libraryMenu(e, { id: data!.id, name: data!.name, seriesCount: data!.series.length, comicCount: total, reading: lib.collections.find((c) => c.id === data!.id)?.reading }, true)}
    >
      <Icon name="more" size={18} />
    </button>
  </div>

  {#if groups.length}
    <label class="group-filter">Group
      <select aria-label="Filter by group" value={group} onchange={(e) => (pickedGroup = e.currentTarget.value)}>
        <option value="">All groups</option>
        {#each groups as path}<option value={path}>{path.replaceAll("/", " › ")}</option>{/each}
      </select>
      {#if group}<span class="fine">{shown.length.toLocaleString()} series</span>{/if}
    </label>
  {/if}
  {#if !data.series.length}
    <p class="empty">Press + to add a series, or drag comics anywhere in this window. Their covers will fill these letters.</p>
  {:else if few && !beside}
    <div class="features" class:pair={features.length === 2}>
      {#each features as v, i (v.id)}{@render feature(v, data.series[i], features.length === 1 ? 230 : 170)}{/each}
    </div>
  {:else if few}
    <!-- The one series is beside the headline already. -->
  {:else if shown.length}
    <div class="caption section">{section}</div>
    <div class="grid">
      {#each drawn as s (s.id)}
        <SeriesTile
          coverId={s.coverId}
          ratio={s.coverRatio}
          books={s.count}
          read={s.readCount}
          name={s.name}
          detail={status(s)}
          stars={s.stars}
          ribbon={s.wanted}
          onclick={(e) => open(e, s)}
          oncontextmenu={(e) => seriesMenu(e, s, false)}
        />
      {/each}
    </div>
  {:else if filter.trim()}
    <p class="empty">Nothing matches “{filter}”.</p>
  {:else}
    <p class="empty">
      {showing === "unread" ? "You've finished everything here." : "Nothing here is started and unfinished."}
      <button class="link" onclick={() => (showing = null)}>Show all</button>
    </p>
  {/if}
  <div class="foot"></div>
  </div>
{/if}

<style>
  /* The headline's panel: the name, huge, its letters cut from the collection's covers (see
     LetterHeadline), over a cover printed in one ink (see InkPrint). */
  .top {
    position: relative;
    margin: 64px var(--pad) 0;
    padding: 44px 24px 40px;
    border: 4px solid var(--panel-line);
    background: var(--raised);
  }
  .top > :global(.headline) {
    position: relative;
    z-index: 1;
  }
  .caption.count {
    position: absolute;
    left: -4px;
    top: -4px;
    z-index: 2;
  }
  .caption.section {
    margin: 40px var(--pad) 0;
  }
  .head {
    padding: 18px var(--pad) 0;
    display: flex;
    align-items: center;
    gap: 40px;
  }

  /* One or two series: each told properly, cover beside its details. */
  .features {
    padding: 56px var(--pad) 0;
    display: grid;
    gap: 48px;
    max-width: 1000px;
  }
  .features.pair {
    grid-template-columns: 1fr 1fr;
    max-width: none;
  }
  .feature {
    display: flex;
    align-items: flex-start;
    gap: 28px;
  }
  .fcover {
    flex: none;
  }
  .fbody {
    min-width: 0;
  }
  .fname {
    font-size: var(--u-sub);
    font-weight: 600;
    letter-spacing: -0.01em;
    line-height: 1.2;
    text-align: left;
  }
  .fmeta {
    margin-top: 6px;
    color: var(--text-2);
    font-size: var(--u-fine);
  }
  .fsyn {
    margin: 14px 0 0;
    max-width: 68ch;
    color: var(--text-2);
    font-size: var(--u-read);
    line-height: 1.55;
  }
  .feature .play {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    margin-top: 20px;
  }
  .group-filter {
    display: flex;
    gap: 12px;
    align-items: center;
    margin: 0 var(--pad) 18px;
    font-size: var(--u-fine);
    color: var(--text-2);
  }
  .group-filter select {
    max-width: 60%;
    padding: 6px 10px;
    color: var(--text);
    background: var(--raised);
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
  }
  .tools {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 28px;
    padding-bottom: 10px;
  }
  .tools.gone {
    visibility: hidden;
  }
  /* Beside the filter and sorts, and still here on a collection with nothing in it. */
  .add {
    flex: none;
    margin: 0 0 10px -32px;
  }
  .sorts {
    display: flex;
    gap: 2px;
  }
  .sorts .ico {
    color: var(--text-3);
  }
  .sorts .ico.on {
    color: var(--text);
    background: rgb(var(--fg) / 0.08);
  }
  .az {
    font-size: 12px;
  }
  .filter input {
    width: 150px;
    padding: 6px 0;
  }

  .grid {
    padding: 36px var(--pad) 0;
  }
  /* Covers arrive in reading order when the page opens, the first dozen a little apart. Only the
     first screenful moves: animating every cover of a big library at once made opening it stutter. */
  .grid > :global(:nth-child(-n + 16)) {
    animation: cover-in var(--slow) var(--ease) 0.06s both;
  }
  .grid > :global(:nth-child(1)) {
    animation-delay: 0ms;
  }
  .grid > :global(:nth-child(2)) {
    animation-delay: 25ms;
  }
  .grid > :global(:nth-child(3)) {
    animation-delay: 50ms;
  }
  .grid > :global(:nth-child(4)) {
    animation-delay: 75ms;
  }
  .grid > :global(:nth-child(5)) {
    animation-delay: 100ms;
  }
  .grid > :global(:nth-child(6)) {
    animation-delay: 125ms;
  }
  .grid > :global(:nth-child(7)) {
    animation-delay: 150ms;
  }
  .grid > :global(:nth-child(8)) {
    animation-delay: 175ms;
  }
  .grid > :global(:nth-child(9)) {
    animation-delay: 200ms;
  }
  .grid > :global(:nth-child(10)) {
    animation-delay: 225ms;
  }
  .grid > :global(:nth-child(11)) {
    animation-delay: 250ms;
  }
  .grid > :global(:nth-child(12)) {
    animation-delay: 275ms;
  }
  .page {
    position: relative;
    isolation: isolate;
  }
  .empty {
    padding: 72px var(--pad);
  }
  .foot {
    height: 140px;
  }
  /* A phone: one series to a row, and the filter and sorts close in. */
  @media (max-width: 700px) {
    .head {
      gap: 14px;
    }
    .tools {
      gap: 10px;
    }
    .features,
    .features.pair {
      grid-template-columns: 1fr;
      padding-top: 36px;
      gap: 36px;
    }
    .feature {
      gap: 16px;
    }
  }
</style>
