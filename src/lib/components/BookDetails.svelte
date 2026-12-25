<script lang="ts">
  // A book's details, in a bar along the bottom of the window on the series page, so the covers
  // stay where they are: its number and title, the blurb, who made it, your rating and Read. "More"
  // grows the bar upward for the rest: the whole blurb, its people, cast, chapters and covers.
  import { cubicOut } from "svelte/easing";
  import { fly } from "svelte/transition";
  import { untrack } from "svelte";
  import { STAR_WORDS, api, arcName, calmCaps, chapterList, otherSize, plainText, storyTitle, type ComicCard, type ComicMeta, type CvCover, type CvFace, type MetaField } from "$lib/api";
  import { motionMs } from "$lib/look.svelte";
  import { beta, lib, nav } from "$lib/state.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Stars from "$lib/components/Stars.svelte";

  let {
    book,
    seriesName,
    cast,
    covers,
    coversAre,
    firsts,
    open = $bindable(false),
    onread,
    onmenu,
    onrate,
    onfind,
    onviewcover,
    onretry,
    onback,
    onclose,
  }: {
    book: ComicCard;
    seriesName: string;
    /** How many of the series' books each character or team is in. */
    cast: Map<string, number>;
    /** From Comic Vine: the issue's covers, and the characters who first appear in it. */
    covers: CvCover[];
    coversAre: "looking" | "failed" | "done";
    firsts: CvFace[];
    /** Whether "More" is open. */
    open?: boolean;
    onread: () => void;
    onmenu: (e: MouseEvent) => void;
    onrate: (n: number) => void;
    onfind: () => void;
    onviewcover: (at: number) => void;
    onretry: () => void;
    /** Shift+Tab out of the bar: back to the cover it's about. */
    onback: () => void;
    onclose: () => void;
  } = $props();

  let meta = $state<ComicMeta | null>(null);
  $effect(() => {
    void lib.version;
    const bid = book.id;
    api.comicMeta(bid).then((m) => bid === book.id && (meta = m));
  });
  // Only this book's details: until they arrive, the previous book's aren't shown under its name.
  const f = $derived(meta && meta.id === book.id ? meta.fields : null);

  const lines = (v: string | null | undefined) =>
    (v ?? "")
      .split("\n")
      .map((x) => x.trim())
      .filter(Boolean);
  // The chapters a manga volume holds, or what a comic collects, listed after its blurb.
  const chapters = $derived(chapterList(f?.synopsis ?? null));
  const numbered = $derived(chapters.some((c) => c.n));
  const title = $derived(storyTitle(book));
  // Who made it, each person once with everything they did: "Jack Kirby  pencils, cover".
  const ROLES: [MetaField, string][] = [
    ["writer", "writer"],
    ["penciller", "pencils"],
    ["inker", "inks"],
    ["colorist", "colors"],
    ["letterer", "letters"],
    ["cover_artist", "cover"],
  ];
  const credits = $derived.by(() => {
    if (!f) return [];
    const people = new Map<string, string[]>();
    for (const [field, role] of ROLES) for (const name of lines(f[field])) people.set(name, [...(people.get(name) ?? []), role]);
    return [...people].map(([name, roles]) => ({ name, roles: roles.join(", ") }));
  });
  // Shouted openings set in sentence case, keeping the names of the series, its people and its cast.
  const synopsis = $derived(
    calmCaps(plainText(f?.synopsis ?? null), [seriesName, ...cast.keys(), ...lines(f?.teams), ...lines(f?.characters), ...credits.map((c) => c.name)]),
  );
  // Comic Vine lists who's in a book alphabetically, so a big collection's first names are usually
  // walk-ons. The regulars come first instead: whoever turns up in the most books of the series
  // (and a team the series is named after before anyone).
  const characters = $derived.by(() => {
    const name = seriesName.toLowerCase();
    return [...lines(f?.teams), ...lines(f?.characters)]
      .map((n, i) => ({ n, i, score: (name.includes(n.toLowerCase()) ? 1e6 : 0) + (cast.get(n) ?? 0) }))
      .sort((a, b) => b.score - a.score || a.i - b.i)
      .map((x) => x.n);
  });
  const arc = $derived.by(() => {
    if (!beta.storyArcs || !f?.story_arc) return "";
    const part = f.arc_number && f.arc_count ? `, part ${f.arc_number} of ${f.arc_count}` : "";
    return `${arcName(f.story_arc)}${part}`;
  });
  const facts = $derived.by(() => {
    const year = f?.date?.slice(0, 4) ?? book.year;
    const pages = book.numPages ? `${book.numPages.toLocaleString()} pages` : "";
    return [year, pages].filter(Boolean).join(" · ");
  });
  const reading = $derived(!book.read && book.currentPage > 0);
  const action = $derived(reading ? "Resume" : book.read ? "Read again" : "Read");

  const progress = $derived(book.read ? 100 : reading && book.numPages ? ((book.currentPage + 1) / book.numPages) * 100 : 0);
  let bar = $state<HTMLElement>();
  let width = $state(1200);
  // Too narrow for the names beside the blurb: they're under "More".
  const narrow = $derived(width < 900);
  const phone = $derived(width < 620);
  // The bar is one height for every book, so a long title gets smaller letters.
  const size = $derived.by(() => {
    const n = (title ?? book.label).length;
    if (narrow) return title ? (n > 22 ? 19 : 26) : n > 12 ? 26 : 40;
    if (title) return n > 40 ? 20 : n > 22 ? 22 : n > 16 ? 32 : 36;
    return n > 30 ? 26 : n > 8 ? 34 : 48;
  });

  // Shown before a "+N": a big collection credits dozens of people and a hundred characters.
  const PEOPLE = 6;
  const CHAPTERS = 8;
  const CHIPS = $derived(narrow ? 8 : 14);
  const COVERS = $derived(narrow ? 4 : 7);
  const beside = $derived(credits.length > 4 ? 3 : 4);
  let allChapters = $state(false);
  let allChips = $state(false);
  let allPeople = $state(false);
  let preview = $state<number | null>(null);

  let synEl = $state<HTMLParagraphElement>();
  let clamped = $state(false);
  // Only offer "More" when there is more.
  $effect(() => {
    void synopsis;
    void width;
    if (synEl && !open) clamped = synEl.scrollHeight > synEl.clientHeight + 2;
  });
  const more = $derived(
    (!!synopsis && clamped) || credits.length > (narrow ? 0 : 4) || characters.length > 0 || chapters.length > 0 || firsts.length > 0 || covers.length > 0,
  );
  const bare = $derived(!!f && !synopsis && !more && !credits.length);

  // A new book starts with the bar folded.
  let about = -1;
  $effect.pre(() => {
    if (book.id === about) return;
    if (about !== -1) open = false;
    about = book.id;
    allChapters = false;
    allChips = false;
    allPeople = false;
  });
  // How much of the window's bottom the bar takes (see --below in app.css).
  $effect(() => {
    void [book.id, open, width, synopsis, covers, coversAre, firsts, allChapters, allChips, allPeople];
    if (bar) document.documentElement.style.setProperty("--below", `${bar.offsetHeight}px`);
  });
  $effect(() => () => document.documentElement.style.removeProperty("--below"));

  // Unfolding, the bar grows to its new height, its bottom edge staying put.
  let from = 0;
  $effect.pre(() => {
    void open;
    from = untrack(() => bar?.offsetHeight ?? 0);
  });
  $effect(() => {
    void open;
    const to = untrack(() => bar?.offsetHeight ?? 0);
    const duration = motionMs(200, 320);
    if (duration && from && from !== to) untrack(() => bar)?.animate([{ height: `${from}px` }, { height: `${to}px` }], { duration, easing: "cubic-bezier(0.2, 0.7, 0, 1)" });
  });

  // The bar is moved out of the page: when the side panel slides, the page glides over as a whole,
  // and would take along anything fixed to the window's bottom.
  function outside(node: HTMLElement) {
    node.closest(".shell")?.append(node);
    return () => node.remove();
  }
  function onkey(e: KeyboardEvent) {
    if (e.key === "Tab" && e.shiftKey && e.target === bar?.querySelector("button")) {
      e.preventDefault();
      onback();
    }
  }
</script>

{#snippet person(p: { name: string; roles: string })}
  <button class="person" title="Everything by {p.name}" onclick={() => nav.go({ name: "people", kind: "creator", value: p.name })}><b>{p.name}</b><span>{p.roles}</span></button>
{/snippet}
{#snippet madeBy()}
  {#if credits.length}
    <h3>Made by</h3>
    <div class="people">
      {#each allPeople ? credits : credits.slice(0, PEOPLE) as p (p.name)}{@render person(p)}{/each}
      {#if credits.length > PEOPLE && !allPeople}<button class="link" onclick={() => (allPeople = true)}>+{credits.length - PEOPLE}</button>{/if}
    </div>
  {/if}
{/snippet}

<div class="hold">
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <section
    class="bookbar"
    class:open
    class:narrow
    class:phone
    aria-label="Details of {book.label}"
    bind:this={bar}
    bind:clientWidth={width}
    {@attach outside}
    onkeydown={onkey}
    transition:fly={{ y: 150, duration: motionMs(200, 320), easing: cubicOut }}
  >
    <div class="done" aria-hidden="true"><i style:clip-path="inset(0 {100 - progress}% 0 0)"></i></div>
    <div class="in" class:dim={!f}>
      <div class="who">
        <!-- A book with its own title (from Comic Vine or its ComicInfo.xml) is headed by it, its number above. -->
        {#if title}<div class="label">{book.label}</div>{/if}
        <h2 class="title" class:long={size < 30} style:font-size="{size}px" title={title ?? book.label}>{title ?? book.label}</h2>
        <div class="facts">
          <span>{facts}</span>{#if arc}<button class="arc" title="{arc}: the whole story arc, in reading order" onclick={() => f?.story_arc && nav.go({ name: "people", kind: "arc", value: f.story_arc })}>{arc}</button>{/if}
        </div>
        <div class="rate">
          <Stars value={book.rating} size={19} gap={6} {onrate} bind:preview label="Rate {book.label}" />
          {#if preview}<span class="fine">{STAR_WORDS[preview - 1]}</span>{/if}
        </div>
        {#if open && !phone}{@render madeBy()}{/if}
      </div>
      <div class="mid">
        {#if synopsis}<p class="syn" bind:this={synEl}>{synopsis}</p>{/if}
        {#if bare}
          <p class="none">No details for this book yet.</p>
          <button class="find pc-only" onclick={onfind}>Find on Comic Vine</button>
        {/if}
        {#if open}
          {#if phone}{@render madeBy()}{/if}
          {#if characters.length}
            <h3>With</h3>
            <div class="chips">
              {#each allChips ? characters : characters.slice(0, CHIPS) as ch (ch)}
                <button class="chip" title="Everything with {ch}" onclick={() => nav.go({ name: "people", kind: "character", value: ch })}>{ch}</button>
              {/each}
              {#if characters.length > CHIPS && !allChips}<button class="chip" onclick={() => (allChips = true)}>+{characters.length - CHIPS}</button>{/if}
            </div>
          {/if}
          {#if firsts.length}
            <h3>First appearance of</h3>
            <div class="faces">
              {#each firsts as who (who.name)}
                <button class="face" title="Everything with {who.name}" onclick={() => nav.go({ name: "people", kind: "character", value: who.name })}>
                  {#if who.image}<img src={who.image} alt="" loading="lazy" />{:else}<span class="noface"></span>{/if}
                  <span>{who.name}</span>
                </button>
              {/each}
            </div>
          {/if}
          {#if chapters.length}
            <h3>Chapters</h3>
            <ol class="chapters">
              {#each allChapters || chapters.length <= CHAPTERS + 2 ? chapters : chapters.slice(0, CHAPTERS) as ch, k (k)}
                <li>{#if numbered}<span class="n">{ch.n ?? ""}</span>{/if}<span class="t" title={ch.title}>{ch.title}</span></li>
              {/each}
            </ol>
            {#if chapters.length > CHAPTERS + 2 && !allChapters}<button class="link rest" onclick={() => (allChapters = true)}>+{chapters.length - CHAPTERS}</button>{/if}
          {/if}
          {#if covers.length}
            <h3>Covers</h3>
            <div class="covers">
              {#each covers.slice(0, COVERS) as c, i (c.small)}
                <button title="Cover {i + 1} of {covers.length}" aria-label="Cover {i + 1} of {covers.length}" onclick={() => onviewcover(i)}><img src={c.small} alt="" onerror={(e) => otherSize(e, c.large)} /></button>
              {/each}
              {#if covers.length > COVERS}<button class="link" onclick={() => onviewcover(COVERS)}>+{covers.length - COVERS}</button>{/if}
            </div>
          {:else if coversAre !== "done"}
            <h3>Covers</h3>
            <p class="none" role="status">
              {#if coversAre === "looking"}Looking for covers…{:else}The covers didn't load. <button class="find" onclick={onretry}>Try again</button>{/if}
            </p>
          {/if}
        {/if}
        {#if more || open}
          <button class="more" aria-expanded={open} onclick={() => (open = !open)}>
            {open ? "Less" : "More"}<svg class:down={open} width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true"><path d="M1.5 6.8L5 3.3l3.5 3.5" /></svg>
          </button>
        {/if}
      </div>
      {#if !open && !narrow}
        <div class="beside">
          {#each credits.slice(0, beside) as p (p.name)}{@render person(p)}{/each}
          {#if credits.length > beside}<button class="link" title="Everyone who made it" onclick={() => (open = !open)}>+{credits.length - beside}</button>{/if}
        </div>
      {/if}
      <div class="acts">
        <button class="btn play" onclick={onread}><Icon name="play" size={14} />{action}</button>
        <button class="ico pc-only" title="More" aria-label="More for this book" onclick={onmenu}><Icon name="more" size={18} /></button>
        <button class="ico" title="Close (Esc)" aria-label="Close the details" onclick={onclose}><Icon name="close" size={16} /></button>
        {#if reading && book.numPages}<span class="where">Page {(book.currentPage + 1).toLocaleString()} of {book.numPages.toLocaleString()}</span>
        {:else if book.read}<span class="where"><Icon name="check" size={12} stroke={2.5} />Read</span>{/if}
      </div>
    </div>
  </section>
</div>

<style>
  .hold {
    display: contents;
  }
  .bookbar {
    position: fixed;
    /* Under the top bar and the side panel. */
    z-index: calc(var(--z-bar) - 1);
    left: var(--side-now);
    right: 0;
    bottom: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    padding-top: 4px;
    border-radius: 30px 30px 0 0;
    background: var(--menu);
    box-shadow: 0 -14px 34px rgb(0 0 0 / 0.34);
    /* With the page it belongs to (see main in +page.svelte). */
    animation: fade var(--page-fade) var(--ease) both;
    transition: left var(--slow) var(--ease);
  }
  :global(:root[data-theme="light"]) .bookbar {
    box-shadow: 0 -10px 26px rgb(26 24 21 / 0.16);
  }
  /* How far you are, along the top edge: a border, so it thins out round the corners. */
  .done,
  .done i {
    position: absolute;
    inset: 0;
    border-top: 4px solid var(--track);
    border-radius: inherit;
    pointer-events: none;
  }
  .done i {
    top: -4px;
    border-color: var(--panel-line);
    transition: clip-path var(--normal) var(--ease);
  }
  .in {
    display: grid;
    grid-template-columns: 240px minmax(0, 1fr) 190px auto;
    column-gap: 36px;
    height: 148px;
    padding: 20px 24px 0 var(--pad);
    transition: opacity var(--normal);
  }
  .in.dim {
    opacity: 0.6;
  }
  .open .in {
    grid-template-columns: 240px minmax(0, 1fr) auto;
    height: auto;
    max-height: 62vh;
    padding-bottom: 26px;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .narrow .in {
    grid-template-columns: 180px minmax(0, 1fr) auto;
    column-gap: 24px;
    padding: 18px 16px 0 28px;
  }
  .narrow.open .in {
    padding-bottom: 22px;
  }

  .who {
    min-width: 0;
  }
  .label {
    font: 400 var(--t-cap) / 1 var(--display);
    letter-spacing: 0.015em;
    color: var(--text-2);
    margin-bottom: 3px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-family: var(--display);
    font-weight: 400;
    line-height: 0.95;
    letter-spacing: 0.015em;
    /* A file name with no spaces would otherwise run off the bar. */
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .label + .title:not(.long) {
    -webkit-line-clamp: 1;
    line-clamp: 1;
  }
  .facts {
    display: flex;
    gap: 12px;
    margin-top: 8px;
    line-height: 1.4;
    color: var(--text-2);
    white-space: nowrap;
  }
  /* The story arc: opens its page, Comic Vine's reading order across series. */
  .arc {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-2);
    text-align: left;
    text-decoration: underline dotted;
    text-decoration-color: var(--text-3);
    text-underline-offset: 4px;
    transition: color var(--quick);
  }
  .arc:hover {
    color: var(--strong);
    text-decoration-style: solid;
  }
  .rate {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 8px 0 0 -3px;
    color: var(--text-2);
    white-space: nowrap;
  }
  .narrow .facts,
  .narrow .rate {
    margin-top: 5px;
  }

  h3 {
    margin: 20px 0 12px;
    font: 400 var(--t-cap) / 1 var(--display);
    letter-spacing: 0.015em;
  }
  .mid {
    min-width: 0;
  }
  .syn {
    max-width: 76ch;
    line-height: 22px;
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
    user-select: text;
  }
  .open .syn {
    display: block;
  }
  .none {
    line-height: 22px;
    color: var(--text-3);
  }
  .find {
    color: var(--text);
    text-decoration: underline;
    text-decoration-color: var(--text-3);
    text-underline-offset: 4px;
    line-height: 22px;
  }
  .find:hover {
    text-decoration-color: currentColor;
  }
  .more {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-top: 4px;
    font-size: var(--u-fine);
    line-height: 18px;
    color: var(--text-2);
    transition: color var(--quick);
  }
  .more:hover {
    color: var(--strong);
  }
  .open .more {
    display: flex;
    margin-top: 14px;
  }
  .more .down {
    rotate: 180deg;
  }
  .link {
    font-size: var(--u-fine);
  }

  /* Everyone who made it, with what they did. */
  .beside {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    min-width: 0;
  }
  .person {
    max-width: 100%;
    line-height: 22px;
    text-align: left;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .person b {
    font-weight: 500;
  }
  .person span {
    margin-left: 6px;
    font-size: var(--u-fine);
    color: var(--text-3);
  }
  .person:hover b {
    text-decoration: underline;
    text-decoration-color: var(--text-3);
    text-underline-offset: 4px;
  }
  .people {
    display: grid;
    gap: 5px;
    justify-items: start;
  }
  .people .person {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    width: 100%;
  }
  .people b,
  .people .person span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .people b {
    flex: none;
    max-width: 75%;
  }
  .people .person span {
    margin: 0;
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    padding: 3px 11px;
    border: 1px solid rgb(var(--fg) / 0.18);
    border-radius: var(--r-full);
    color: var(--text-2);
    font-size: var(--u-fine);
  }
  .chip:hover {
    color: var(--text);
    border-color: rgb(var(--fg) / 0.32);
  }
  /* A volume's chapters: number, then title, in two columns. */
  .chapters {
    max-width: 620px;
    margin: 0;
    padding: 0;
    list-style: none;
    columns: 2;
    column-gap: 28px;
    user-select: text;
  }
  .chapters li {
    display: flex;
    gap: 10px;
    padding: 3px 0;
    break-inside: avoid;
    min-width: 0;
  }
  .chapters .n {
    flex: none;
    min-width: 2ch;
    padding-top: 2px;
    text-align: right;
    font-size: var(--u-fine);
    color: var(--text-3);
  }
  .chapters .t {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .rest {
    margin-top: 4px;
  }
  .faces {
    display: flex;
    flex-wrap: wrap;
    gap: 16px;
  }
  .face {
    width: 72px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    color: var(--text-2);
    font-size: var(--u-fine);
    text-align: center;
  }
  .face:hover {
    color: var(--text);
  }
  .face img,
  .noface {
    width: 56px;
    height: 56px;
    border-radius: 50%;
    object-fit: cover;
    object-position: top;
    box-shadow: 0 0 0 1px var(--line);
    background: var(--raised);
  }
  .covers {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  /* Their place is kept while they load. A wraparound cover is cropped to a cover's width here; the
     viewer shows it whole. */
  .covers img {
    width: 68px;
    height: 104px;
    object-fit: cover;
    border-radius: var(--r-xs);
    display: block;
    background: var(--raised);
    box-shadow: 0 0 0 1px var(--line);
    transition: transform var(--quick) var(--ease);
  }
  .covers button:hover img {
    transform: translateY(-2px);
  }
  .covers .link {
    padding: 0 6px;
  }

  .acts {
    display: grid;
    grid-template-columns: repeat(3, auto);
    gap: 8px;
    align-items: center;
    align-content: start;
    justify-items: center;
    align-self: start;
  }
  .open .acts {
    position: sticky;
    top: 0;
  }
  .play {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 9px;
    width: 136px;
    padding-left: 0;
    padding-right: 0;
    white-space: nowrap;
    background: var(--text);
    border-color: var(--text);
    color: var(--bg);
  }
  .play:hover {
    background: var(--strong);
    border-color: var(--strong);
    color: var(--bg);
  }
  .where {
    grid-row: 2;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: var(--u-fine);
    color: var(--text-2);
  }

  /* A phone: title and buttons side by side, the blurb under them. */
  .phone .in,
  .phone.open .in {
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 10px 12px;
    height: auto;
    padding: 14px var(--pad) 14px;
  }
  .phone .mid {
    grid-row: 2;
    grid-column: 1 / -1;
  }
  .phone .syn {
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  .phone .play {
    width: 112px;
  }
</style>
