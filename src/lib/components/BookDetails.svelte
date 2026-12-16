<script lang="ts">
  // A book's details, under its row on the series page: its number and title, the blurb, the
  // chapters it holds, who made it, who's in it, Comic Vine's extras, your rating and Read.
  import { STAR_WORDS, api, arcName, calmCaps, chapterList, plainText, storyTitle, type ComicCard, type ComicMeta, type CvBookExtras, type MetaField } from "$lib/api";
  import { beta, lib, nav } from "$lib/state.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Stars from "$lib/components/Stars.svelte";

  let {
    book,
    seriesName,
    cast,
    extras,
    onread,
    onmenu,
    onrate,
    onviewcover,
  }: {
    book: ComicCard;
    seriesName: string;
    /** How many of the series' books each character or team is in. */
    cast: Map<string, number>;
    extras: CvBookExtras | null;
    onread: () => void;
    onmenu: (e: MouseEvent) => void;
    onrate: (n: number) => void;
    onviewcover: (at: number) => void;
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
  const CHAPTERS = 8;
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
  // Shown before a "+N": a big collection credits dozens of people and a hundred characters.
  const PEOPLE = 6;
  const CHIPS = 8;
  const COVERS = 9;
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

  let synEl = $state<HTMLParagraphElement>();
  let expanded = $state(false);
  let clamped = $state(false);
  let allChapters = $state(false);
  let allChips = $state(false);
  let allPeople = $state(false);
  let preview = $state<number | null>(null);
  // A new book starts with its blurb folded and its cast cut short.
  $effect(() => {
    void book.id;
    expanded = false;
    allChapters = false;
    allChips = false;
    allPeople = false;
  });
  // Only offer "More" when the blurb is actually cut off.
  $effect(() => {
    void synopsis;
    if (synEl && !expanded) clamped = synEl.scrollHeight > synEl.clientHeight + 2;
  });
</script>

<div class="about" class:dim={!f}>
  <!-- A book with its own title (from Comic Vine or its ComicInfo.xml) is headed by it, its number above. -->
  {#if title}
    <div class="label small">{book.label}</div>
    <h2 class="title" class:long={title.length > 40}>{title}</h2>
  {:else}
    <h2 class="label">{book.label}</h2>
  {/if}
  <div class="facts fine">
    {facts}{#if arc}<button class="arc" title="The whole story arc, in reading order" onclick={() => f?.story_arc && nav.go({ name: "people", kind: "arc", value: f.story_arc })}>{arc}</button>{/if}
  </div>
  {#if synopsis}
    <p class="syn" class:open={expanded} bind:this={synEl}>{synopsis}</p>
    {#if clamped || expanded}
      <button class="more link" onclick={() => (expanded = !expanded)}>{expanded ? "Less" : "More"}</button>
    {/if}
  {/if}
  {#if chapters.length}
    <ol class="chapters">
      {#each allChapters || chapters.length <= CHAPTERS + 2 ? chapters : chapters.slice(0, CHAPTERS) as ch, k (k)}
        <li>{#if numbered}<span class="n fine">{ch.n ?? ""}</span>{/if}<span class="t">{ch.title}</span></li>
      {/each}
    </ol>
    {#if chapters.length > CHAPTERS + 2 && !allChapters}
      <button class="link more" onclick={() => (allChapters = true)}>+{chapters.length - CHAPTERS}</button>
    {/if}
  {/if}
  {#if credits.length}
    <div class="credits">
      {#each allPeople ? credits : credits.slice(0, PEOPLE) as p (p.name)}
        <button class="person" title="Everything by {p.name}" onclick={() => nav.go({ name: "people", kind: "creator", value: p.name })}>
          {p.name} <em>{p.roles}</em>
        </button>
      {/each}
      {#if credits.length > PEOPLE && !allPeople}
        <button class="link more-people" onclick={() => (allPeople = true)}>+{credits.length - PEOPLE}</button>
      {/if}
    </div>
  {/if}
  {#if characters.length}
    <div class="chips">
      {#each allChips ? characters : characters.slice(0, CHIPS) as ch (ch)}
        <button class="chip" title="Everything with {ch}" onclick={() => nav.go({ name: "people", kind: "character", value: ch })}>{ch}</button>
      {/each}
      {#if characters.length > CHIPS && !allChips}
        <button class="chip more-chips" onclick={() => (allChips = true)}>+{characters.length - CHIPS}</button>
      {/if}
    </div>
  {/if}
  {#if extras?.firsts.length}
    <div class="extra">
      <div class="xlabel fine">First appearance of</div>
      <div class="faces">
        {#each extras.firsts as who (who.name)}
          <button class="face" title="Everything with {who.name}" onclick={() => nav.go({ name: "people", kind: "character", value: who.name })}>
            {#if who.image}<img src={who.image} alt="" loading="lazy" />{:else}<span class="noface"></span>{/if}
            <span>{who.name}</span>
          </button>
        {/each}
      </div>
    </div>
  {/if}
  {#if extras?.covers.length}
    <div class="extra">
      <div class="xlabel fine">Covers <span>{extras.covers.length}</span></div>
      <div class="covers">
        {#each extras.covers.slice(0, COVERS) as c, i (c.small)}
          <button title="Cover {i + 1}" onclick={() => onviewcover(i)}><img src={c.small} alt="" loading="lazy" /></button>
        {/each}
        {#if extras.covers.length > COVERS}
          <button class="link more-covers" onclick={() => onviewcover(COVERS)}>+{extras.covers.length - COVERS}</button>
        {/if}
      </div>
    </div>
  {/if}
  <div class="rate-row">
    <span class="fine rlabel">Your rating</span>
    <Stars value={book.rating} size={20} gap={6} {onrate} bind:preview label="Rate {book.label}" />
    <span class="fine rword">{preview ? STAR_WORDS[preview - 1] : book.rating ? STAR_WORDS[book.rating - 1] : ""}</span>
  </div>
  <div class="actions">
    <button class="btn play" onclick={onread}><Icon name="play" size={14} />{action}</button>
    {#if reading && book.numPages}
      <span class="where fine">
        <span class="prog"><i style:width="{((book.currentPage + 1) / book.numPages) * 100}%"></i></span>
        {book.currentPage + 1} / {book.numPages}
      </span>
    {:else if book.read}
      <span class="where fine"><Icon name="check" size={13} />Read</span>
    {/if}
    <button class="ico pc-only" title="More" aria-label="More for this book" onclick={onmenu}><Icon name="more" size={18} /></button>
  </div>
</div>

<style>
  .about {
    min-width: 0;
    max-width: 80ch;
    transition: opacity var(--normal);
  }
  .about.dim {
    opacity: 0.6;
  }
  .label {
    font-family: var(--display);
    font-weight: 400;
    font-size: var(--t-big);
    line-height: 0.94;
    letter-spacing: 0.015em;
    /* A file name with no spaces would otherwise run off the page. */
    overflow-wrap: anywhere;
  }
  /* Over a title, the number is a quiet line in the text face. */
  .label.small {
    font-family: var(--font);
    font-weight: 400;
    font-size: var(--u-sub);
    line-height: 1;
    letter-spacing: -0.01em;
    color: var(--text-2);
  }
  .title {
    margin-top: 8px;
    font-family: var(--display);
    font-weight: 400;
    font-size: var(--t-big);
    line-height: 0.94;
    letter-spacing: 0.015em;
    color: var(--text);
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .title.long {
    font-size: var(--t-mid);
    line-height: 0.95;
    letter-spacing: 0.02em;
  }
  .facts {
    margin-top: 12px;
    color: var(--text-2);
    display: flex;
    flex-wrap: wrap;
    gap: 4px 18px;
  }
  /* The story arc: opens its page, Comic Vine's reading order across series. */
  .arc {
    color: var(--text-2);
    font: inherit;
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
  .syn {
    max-width: 68ch;
    margin-top: 16px;
    color: var(--text-2);
    font-size: var(--u-read);
    line-height: 1.6;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    user-select: text;
  }
  .syn.open {
    display: block;
  }
  .more {
    margin-top: 6px;
    font-size: var(--u-fine);
  }
  /* A volume's chapters: number, then title, in two columns. */
  .chapters {
    margin: 16px 0 0;
    padding: 0;
    list-style: none;
    columns: 2;
    column-gap: 32px;
    font-size: 14px;
    user-select: text;
  }
  .chapters li {
    display: flex;
    gap: 12px;
    padding: 3px 0;
    break-inside: avoid;
    min-width: 0;
  }
  .chapters .n {
    flex: none;
    min-width: 3ch;
    text-align: right;
    color: var(--text-3);
    font-size: 12px;
    padding-top: 2px;
  }
  .chapters .t {
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .credits {
    margin-top: 16px;
    display: flex;
    flex-wrap: wrap;
    gap: 6px 22px;
    font-size: 14px;
    color: var(--text);
  }
  .more-people {
    font-size: var(--u-fine);
  }
  .person {
    color: inherit;
    font: inherit;
    transition: color var(--quick);
  }
  .person:hover {
    color: var(--strong);
    text-decoration: underline;
    text-underline-offset: 4px;
    text-decoration-color: var(--text-3);
  }
  .credits em {
    font-style: normal;
    color: var(--text-3);
    margin-left: 4px;
  }
  /* From Comic Vine: who first appears here, and the issue's covers. */
  .extra {
    margin-top: 18px;
  }
  .xlabel {
    margin-bottom: 8px;
    color: var(--text-3);
  }
  .xlabel span {
    margin-left: 6px;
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
    font-size: 12px;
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
    background: var(--menu);
  }
  .covers {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .covers img {
    height: 96px;
    width: auto;
    /* A wraparound cover is cropped to a cover's width here; the viewer shows it whole. */
    max-width: 66px;
    object-fit: cover;
    border-radius: var(--r-xs);
    display: block;
    box-shadow: 0 0 0 1px var(--line);
    transition: transform var(--quick) var(--ease);
  }
  .covers button:hover img {
    transform: translateY(-2px);
  }
  .more-covers {
    font-size: var(--u-fine);
    padding: 0 6px;
  }
  .chips {
    margin-top: 12px;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    padding: 3px 11px;
    border: 1px solid rgb(var(--fg) / 0.14);
    border-radius: var(--r-full);
    color: var(--text-2);
    font-size: 12px;
  }
  .chip:hover,
  .more-chips:hover {
    color: var(--text);
    border-color: rgb(var(--fg) / 0.32);
  }
  .actions {
    margin-top: 22px;
    display: flex;
    align-items: center;
    gap: 22px;
  }
  .play {
    display: inline-flex;
    align-items: center;
    gap: 9px;
  }
  .where {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    color: var(--text-2);
  }
  .where .prog {
    width: 120px;
  }
  .rate-row {
    display: flex;
    align-items: center;
    gap: 16px;
    margin-top: 18px;
  }
  .rlabel,
  .rword {
    color: var(--text-3);
  }
</style>
