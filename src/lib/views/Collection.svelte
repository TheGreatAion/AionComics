<script lang="ts">
  import { untrack } from "svelte";
  import { addMenu } from "$lib/add.svelte";
  import { libraryMenu, noteLibrary, seriesMenu } from "$lib/manage.svelte";
  import { api, howFar, listText, plainText, remote, unitWord, type CollectionView, type SeriesSummary, type SeriesView } from "$lib/api";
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
  import Dark from "$lib/components/Dark.svelte";
  import ShopSign from "$lib/components/ShopSign.svelte";
  import { look } from "$lib/look.svelte";
  import { CLOSE_EASE, carryIn, carrying, closeMs, laidOut, setDown, takeCarried } from "$lib/flight";
  import { growFrom, growMs, growOnto, growingInto, shrinkFrom, shrinkOnto, shrinking } from "$lib/grow";
  import { Reflow } from "$lib/reflow";
  import Icon, { type IconName } from "$lib/components/Icon.svelte";
  import { printed } from "$lib/titles";

  type Sort = "name" | "read" | "added" | "rating";
  const SORTS: { key: Sort; name: string; title: string; icon: IconName | null }[] = [
    { key: "name", name: "A to Z", title: "In order of name", icon: null },
    { key: "read", name: "Last read", title: "Recently read first", icon: "clock" },
    { key: "added", name: "Added", title: "Recently added first", icon: "arrived" },
    { key: "rating", name: "My rating", title: "Your best rated first", icon: "star" },
  ];

  // Which series to show, besides all of them. Pressing the one that's on goes back to all.
  type Show = "unread" | "reading" | "liked";
  const SHOWS: { key: Show; name: string; title: string; icon: IconName }[] = [
    { key: "unread", name: "Unread", title: "Only ones with books still unread", icon: "unread" },
    { key: "reading", name: "Reading", title: "Only ones you've started and not finished", icon: "reading" },
    { key: "liked", name: "Top rated", title: "Only ones you rated 4 stars and up", icon: "starPlus" },
  ];
  const stored = (() => {
    try {
      return localStorage.getItem("aion.collectionShow");
    } catch {
      return null;
    }
  })();

  let { id }: { id: number } = $props();
  const visit = untrack(() => nav.visit);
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
  // The first covers rise into place as the page opens (see .grid.arriving), but not when one is
  // flying back here from its series' page: that's a page you've just seen.
  const ARRIVE_MS = 1200;
  const returning = carrying() || shrinking();
  let arriving = $state(!returning);
  // Opened from its panel on Home: the panel grows into the frame round the name (see grow.ts).
  let opening = $state(untrack(() => growingInto(`c${id}`)));
  const headerWait = untrack(() => (opening ? growMs() * 0.9 : 0));
  // The grid waits for the rest of Home to clear it.
  const gridWait = untrack(() => (opening ? Math.round(growMs() * 0.7) : 0));
  let stopGrowing: (() => void) | undefined;
  $effect(() => () => stopGrowing?.());
  // The covers the name's letters run through as the page opens: the first ones in the grid, but not
  // on the way back from a series.
  const flick = returning ? [] : undefined;
  const runs = $derived(flick ?? (data?.series ?? []).filter((s) => s.coverReady && s.coverId !== null).slice(0, 14).map((s) => s.coverId!));
  let arriveTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(arriveTimer));
  let page = $state<HTMLElement>();
  let grid = $state<HTMLElement>();
  $effect(() => {
    const ver = lib.version;
    const cid = id;
    let wholeTimer: ReturnType<typeof setTimeout> | undefined;
    let nextTimer: ReturnType<typeof setTimeout> | undefined;

    const settle = (d: CollectionView) => {
      arriveTimer ??= setTimeout(() => (arriving = false), ARRIVE_MS);
      noteLibrary(cid, d.series.map((s) => s.id));
      if (nav.stack[nav.stack.length - 1].scroll) whole = true;
      nav.restore();
      const back = takeCarried();
      if (back) laidOut().then(() => setDown(back.held, page?.querySelector<HTMLImageElement>(`[data-tile="${back.tile}"] img`), { ms: closeMs(), easing: CLOSE_EASE }));
      if (shrinking()) laidOut().then(() => page && (stopGrowing = shrinkOnto(page)));
      if (opening && !stopGrowing) {
        stopGrowing = () => {};
        laidOut().then(() => {
          const top = page?.querySelector<HTMLElement>(".top");
          if (!top) return void (opening = false);
          const art = (cover: number) => {
            const s = d.series.find((x) => x.coverId === cover);
            return (s && page?.querySelector<HTMLElement>(`[data-tile="s${s.id}"] :is(.art, .cover)`)) || null;
          };
          stopGrowing = growOnto(top, art, () => (opening = false));
        });
      }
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
      // Back to a library that has been removed since.
      }, () => !data && !remote && nav.gone(visit));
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
      if (q && !`${s.name} ${printed(s.name)}`.toLowerCase().includes(q)) return false;
      if (showing === "unread") return unfinished(s);
      if (showing === "reading") return started(s);
      if (showing === "liked") return (s.stars ?? 0) >= 4;
      return true;
    });
  });
  const drawn = $derived(whole ? shown : shown.slice(0, FIRST));
  const total = $derived(data?.series.reduce((n, s) => n + s.count, 0) ?? 0);

  // A filter, a sort, a series taken away or added: the covers move to their new places, and new
  // ones drop into theirs.
  const shelf = new Reflow(() => grid, () => [...(grid?.children ?? [])] as HTMLElement[]);
  $effect(() => () => shelf.stop());
  let known: Set<string> | null = null;
  $effect.pre(() => {
    void shown;
    untrack(() => shelf.before());
  });
  $effect(() => {
    void shown;
    untrack(() => {
      const had = known;
      known = data && new Set(data.series.map((s) => `s${s.id}`));
      shelf.after((el) => !!had && !had.has(el.dataset.tile ?? ""));
    });
  });

  // Going Home, the page closes back onto its panel there.
  $effect(() => {
    const leaving = (to: { name: string }) => to.name === "home" && shrinkFrom(page?.querySelector<HTMLElement>(":scope > .top"), `c${id}`);
    nav.leaving = leaving;
    return () => {
      if (nav.leaving === leaving) nav.leaving = null;
    };
  });

  function open(e: MouseEvent, s: SeriesSummary) {
    const from = (e.currentTarget as HTMLElement | null)?.closest("[data-tile]");
    growFrom(from?.querySelector<HTMLElement>(".art, .fcover"), `s${s.id}`);
    carryIn({ tile: `s${s.id}`, series: s.id, cover: s.coverId }, from?.querySelector("img"));
    nav.go({ name: "series", id: s.id });
  }

  // The grid's title: what's shown, in what order.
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
  <div class="feature" data-tile="s{s.id}" role="group" oncontextmenu={(e) => seriesMenu(e, s, false)}>
    <button class="fcover" data-nav onclick={(e) => open(e, s)} aria-label={s.name}>
      <Cover id={s.coverId} ratio={s.coverRatio} {width} />
    </button>
    <div class="fbody">
      <button class="fname" onclick={(e) => open(e, s)}>{printed(s.name)}</button>
      <div class="fmeta">{credits(v)}{credits(v) ? " · " : ""}{s.count} {unitWord(s.isManga, s.count)}</div>
      {#if blurb(v, 260)}<p class="fsyn">{blurb(v, width > 200 ? 300 : 190)}</p>{/if}
      {#if next.book}
        <button class="btn play" data-ready={next.book.id} onclick={(e) => openReader(next.book.id, (e.currentTarget as HTMLElement).closest(".feature")?.querySelector("img") ?? null)}>
          <Icon name="play" size={14} />{next.going ? "Continue" : "Read"}
          {next.book.label}
        </button>
      {/if}
    </div>
  </div>
{/snippet}

{#if data}
  <div class="page collection" class:opening bind:this={page}>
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
      <LetterHeadline text={data.name} covers={letterCovers} flick={runs} wait={headerWait} />
    {/if}
    <Dark deep={0.66} />
    <ShopSign small />
  </div>
  <div class="toolbar">
    {#if data.series.length && !few}<h2 class="section-title">{section}</h2>{/if}
    <div class="tools">
      {#if data.series.length}
        <label class="findbar" title="Filter">
          <Icon name="search" size={15} />
          <input placeholder="Filter" bind:value={filter} spellcheck="false" aria-label="Filter" />
        </label>
        <div class="group" role="group" aria-label="Show only">
          {#each SHOWS as s (s.key)}
            <button class="ico named" class:on={showing === s.key} title={s.title} aria-pressed={showing === s.key} onclick={() => (showing = showing === s.key ? null : s.key)}>
              <Icon name={s.icon} size={16} /><span class="name">{s.name}</span>
            </button>
          {/each}
        </div>
        <div class="group" role="group" aria-label="Sort by">
          {#each SORTS as s (s.key)}
            <button class="ico named" class:on={sort === s.key} title={s.title} aria-pressed={sort === s.key} onclick={() => (sort = s.key)}>
              {#if s.icon}<Icon name={s.icon} size={16} />{:else}<span class="az" aria-hidden="true">AZ</span>{/if}<span class="name">{s.name}</span>
            </button>
          {/each}
        </div>
      {/if}
      <div class="group">
        <button class="ico named pc-only" title="Add a series" onclick={(e) => addMenu(e, { collection: data!.id, title: data!.name })}>
          <Icon name="plus" size={16} /><span class="name">Add</span>
        </button>
        <button
          class="ico named"
          title="More"
          onclick={(e) => libraryMenu(e, { id: data!.id, name: data!.name, seriesCount: data!.series.length, comicCount: total, reading: lib.collections.find((c) => c.id === data!.id)?.reading }, true)}
        >
          <Icon name="more" size={16} /><span class="name">More</span>
        </button>
      </div>
    </div>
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
    <p class="empty">Press Add to add a series, or drag comics anywhere in this window. Their covers will fill these letters.</p>
  {:else if few && !beside}
    <div class="features" class:pair={features.length === 2}>
      {#each features as v, i (v.id)}{@render feature(v, data.series[i], features.length === 1 ? 230 : 170)}{/each}
    </div>
  {:else if few}
    <!-- The one series is beside the headline already. -->
  {:else if shown.length}
    <div class="grid" class:arriving style:--hold="{gridWait}ms" bind:this={grid}>
      {#each drawn as s (s.id)}
        <SeriesTile
          tile="s{s.id}"
          coverId={s.coverId}
          ratio={s.coverRatio}
          books={s.count}
          read={s.readCount}
          name={printed(s.name)}
          detail={howFar(s)}
          stars={s.stars}
          ribbon={s.wanted}
          series={s.id}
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
  /* Its frame is still on its way here. */
  .opening .top {
    visibility: hidden;
  }
  .toolbar {
    transition: opacity var(--normal);
  }
  .opening .toolbar {
    opacity: 0;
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
    margin: 18px var(--pad) 0;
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
  .grid {
    padding: 40px var(--pad) 0;
  }
  /* Covers arrive in reading order when the page opens, the first dozen a little apart. Only the
     first screenful moves: animating every cover of a big library at once made opening it stutter. */
  .grid.arriving > :global(:nth-child(-n + 16)) {
    animation: cover-in var(--slow) var(--ease) calc(var(--hold, 0ms) + 60ms) both;
  }
  .grid.arriving > :global(:nth-child(1)) {
    animation-delay: calc(var(--hold, 0ms) + 0ms);
  }
  .grid.arriving > :global(:nth-child(2)) {
    animation-delay: calc(var(--hold, 0ms) + 25ms);
  }
  .grid.arriving > :global(:nth-child(3)) {
    animation-delay: calc(var(--hold, 0ms) + 50ms);
  }
  .grid.arriving > :global(:nth-child(4)) {
    animation-delay: calc(var(--hold, 0ms) + 75ms);
  }
  .grid.arriving > :global(:nth-child(5)) {
    animation-delay: calc(var(--hold, 0ms) + 100ms);
  }
  .grid.arriving > :global(:nth-child(6)) {
    animation-delay: calc(var(--hold, 0ms) + 125ms);
  }
  .grid.arriving > :global(:nth-child(7)) {
    animation-delay: calc(var(--hold, 0ms) + 150ms);
  }
  .grid.arriving > :global(:nth-child(8)) {
    animation-delay: calc(var(--hold, 0ms) + 175ms);
  }
  .grid.arriving > :global(:nth-child(9)) {
    animation-delay: calc(var(--hold, 0ms) + 200ms);
  }
  .grid.arriving > :global(:nth-child(10)) {
    animation-delay: calc(var(--hold, 0ms) + 225ms);
  }
  .grid.arriving > :global(:nth-child(11)) {
    animation-delay: calc(var(--hold, 0ms) + 250ms);
  }
  .grid.arriving > :global(:nth-child(12)) {
    animation-delay: calc(var(--hold, 0ms) + 275ms);
  }
  .page {
    position: relative;
    isolation: isolate;
  }
  .empty {
    padding: 28px var(--pad) 72px;
  }
  .foot {
    height: 140px;
  }
  /* A phone: one series to a row, and with less room round it. */
  @media (max-width: 700px) {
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
