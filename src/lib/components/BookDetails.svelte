<script lang="ts">
  // A book's details, in a bar along the bottom of the window on the series page, so the covers
  // stay where they are: its number and title, the blurb, who made it, your rating and Read. "More"
  // grows the bar upward for the rest: the title on one line, then the whole blurb, its people and
  // its cast side by side, then its chapters and covers.
  import { cubicIn, quartOut } from "svelte/easing";
  import { untrack } from "svelte";
  import { STAR_WORDS, api, arcName, calmCaps, chapterList, plainText, storyTitle, type ComicCard, type ComicMeta, type CvCover, type CvFace, type MetaField } from "$lib/api";
  import { motionMs } from "$lib/look.svelte";
  import { askAgain } from "$lib/pictures";
  import { Regroup } from "$lib/regroup";
  import { beta, lib, nav } from "$lib/state.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { beneath } from "$lib/components/SidePanel.svelte";
  import Stars from "$lib/components/Stars.svelte";

  let {
    book,
    seriesName,
    cast,
    covers,
    coversAre,
    faces,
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
    /** The issue's covers (Comic Vine's, or Metron's), and its characters' pictures from Comic Vine. */
    covers: CvCover[];
    coversAre: "looking" | "failed" | "done";
    faces: CvFace[];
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
  // Who made it: each person once with everything they did ("Jack Kirby  pencils, cover") while
  // folded, and by job in "More", where jobs done by the same people share a line.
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
  const jobs = $derived.by(() => {
    if (!f) return [];
    const by = new Map<string, { roles: string[]; names: string[] }>();
    for (const [field, role] of ROLES) {
      const names = [...new Set(lines(f[field]))];
      if (!names.length) continue;
      const same = by.get(names.join("\n"));
      if (same) same.roles.push(role);
      else by.set(names.join("\n"), { roles: [role], names });
    }
    return [...by.values()].map((j) => ({ role: j.roles.join(", "), names: j.names }));
  });
  // Shouted openings set in sentence case, keeping the names of the series, its people and its cast.
  const synopsis = $derived(
    calmCaps(plainText(f?.synopsis ?? null), [seriesName, ...cast.keys(), ...lines(f?.teams), ...lines(f?.characters), ...credits.map((c) => c.name)]),
  );
  // Portraits that wouldn't load: a letter stands in for them.
  let lost = $state.raw(new Set<string>());
  // Comic Vine lists who's in a book alphabetically, so a big collection's first names are usually
  // walk-ons. The regulars come first instead: whoever turns up in the most books of the series
  // (and before them whoever first appears here, then a team the series is named after).
  const characters = $derived.by(() => {
    const name = seriesName.toLowerCase();
    const known = new Map(faces.map((x) => [x.name.toLowerCase(), x]));
    const debuts = faces.filter((x) => x.debut).map((x) => x.name);
    return [...new Set([...debuts, ...lines(f?.teams), ...lines(f?.characters)])]
      .map((n, i) => {
        const face = known.get(n.toLowerCase());
        const score = (face?.debut ? 2e6 : 0) + (name.includes(n.toLowerCase()) ? 1e6 : 0) + (cast.get(n) ?? 0);
        return { n, i, score, image: face?.image && !lost.has(face.image) ? face.image : null, debut: !!face?.debut };
      })
      .sort((a, b) => b.score - a.score || a.i - b.i);
  });
  // Portraits once Comic Vine has some for this book, otherwise the names alone.
  const portraits = $derived(characters.some((x) => x.image));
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
  let body = $state<HTMLElement>();
  let width = $state(1200);
  // Too narrow for the names beside the blurb: they're under "More".
  const narrow = $derived(width < 900);
  const phone = $derived(width < 620);
  // The bar is one height for every book, so a long title gets smaller letters.
  const size = $derived.by(() => {
    const n = (title ?? book.label).length;
    if (open) return phone || n > 46 ? 24 : narrow || n > 30 ? 32 : 44;
    if (narrow) return title ? (n > 22 ? 19 : 26) : n > 12 ? 26 : 40;
    if (title) return n > 40 ? 20 : n > 22 ? 22 : n > 16 ? 32 : 36;
    return n > 30 ? 26 : n > 8 ? 34 : 48;
  });

  // Shown before a "+N": a big collection credits dozens of people and a hundred characters.
  const NAMES = 2;
  const CHAPTERS = 12;
  // Two rows of portraits, the last place kept for the "+N".
  const CHIPS = $derived(portraits ? Math.max(3, Math.floor((phone ? width - 24 : narrow ? width / 2 - 46 : (width - 216) * 0.375) / 74)) * 2 - 1 : narrow ? 8 : 12);
  const COVERS = $derived(phone ? 3 : Math.max(4, Math.floor((width - 170) / 80)));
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
    (!!synopsis && clamped) || credits.length > (narrow ? 0 : 4) || characters.length > 0 || chapters.length > 0 || covers.length > 0,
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
    lost = new Set();
  });
  // Its height once it's done growing, line along the top included.
  const full = () => (body?.offsetHeight ?? 0) + 1;
  // How much of the window's bottom the bar takes (see --below in app.css).
  let below = 0;
  $effect(() => {
    void [shape, width];
    if (body && below !== full()) document.documentElement.style.setProperty("--below", `${(below = full())}px`);
  });
  $effect(() => () => document.documentElement.style.removeProperty("--below"));

  // Its shadow falls under the side panel.
  $effect(() => {
    untrack(() => beneath.count++);
    return () => void beneath.count--;
  });

  // Unfolding, another book, and covers and portraits as they come are each one movement (see
  // regroup.ts). Resizing the window isn't.
  const regroup = new Regroup();
  const shape = $derived([book.id, open, f, synopsis, more, covers, coversAre, faces, allChapters, allChips, allPeople]);
  $effect.pre(() => {
    void shape;
    untrack(() => bar && body && regroup.note(bar, body));
  });
  $effect(() => {
    void shape;
    untrack(() => bar && body && regroup.play(bar, body, full(), motionMs(360, 480)));
  });
  // Coming up from under the window's edge and going back down, solid all the way.
  function rise(node: HTMLElement) {
    // The page's own fade is for a bar that's there from the start.
    node.style.animation = "none";
    return (o?: { direction: "in" | "out" }) => ({
      duration: o?.direction === "in" ? motionMs(360, 480) : motionMs(280, 380),
      easing: o?.direction === "in" ? quartOut : cubicIn,
      css: (_: number, u: number) => `transform: translateY(calc(${u} * (100% + 50px)))`,
    });
  }

  // The wheel over the bar: down unfolds it and then scrolls through it, up from its top folds it again.
  let pushed = 0;
  let pushedAt = 0;
  let turnedAt = 0;
  function onwheel(e: WheelEvent) {
    // Ctrl + the wheel sizes the covers.
    if (e.ctrlKey || !e.deltaY || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
    const now = performance.now();
    // The rest of the flick that folded or unfolded it moves nothing else.
    if (now - turnedAt < 350) return e.preventDefault();
    const inner = bar?.querySelector<HTMLElement>(".in");
    if (!inner || (!open && (!more || e.deltaY < 0))) return;
    if (open && (inner.scrollTop > 0 || e.deltaY > 0)) {
      // The page behind stays put when there's nothing to scroll here.
      if (inner.scrollHeight <= inner.clientHeight + 1) e.preventDefault();
      // Scrolling back up stops at the top: folding takes another turn of the wheel.
      pushed = 0;
      pushedAt = now;
      return;
    }
    e.preventDefault();
    if (now - pushedAt < 250 && !pushed && open) {
      pushedAt = now;
      return;
    }
    // A touchpad sends many small turns, a mouse one of about 100.
    pushed = now - pushedAt < 400 ? pushed + Math.abs(e.deltaY) : Math.abs(e.deltaY);
    pushedAt = now;
    if (pushed < 60) return;
    pushed = 0;
    turnedAt = now;
    open = !open;
  }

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

<div class="hold">
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <section
    class="bookbar"
    class:open
    aria-label="Details of {book.label}"
    bind:this={bar}
    bind:clientWidth={width}
    {@attach outside}
    onkeydown={onkey}
    {onwheel}
    transition:rise
  >
    <div class="done" class:none={!progress} style:--read="{progress}%" aria-hidden="true"><b></b><i></i></div>
    <div class="body" class:open class:narrow class:phone bind:this={body}>
      <div class="in">
        <div class="who" data-band>
          <!-- A book with its own title (from Comic Vine or its ComicInfo.xml) is headed by it, its number above. -->
          {#if title}<div class="label" data-part="label {book.id}">{book.label}</div>{/if}
          <h2 class="title" data-part="title {book.id} {open}" class:long={size < 30} style:font-size="{size}px" title={title ?? book.label}>{title ?? book.label}</h2>
          <div class="facts" data-part="facts {book.id} {open}">
            <span>{facts}</span>{#if arc}<button class="arc" title="{arc}: the whole story arc, in reading order" onclick={() => f?.story_arc && nav.go({ name: "people", kind: "arc", value: f.story_arc })}>{arc}</button>{/if}
          </div>
          <div class="rate" data-part="rate {book.id} {open}">
            <Stars value={book.rating} size={19} gap={6} {onrate} bind:preview label="Rate {book.label}" />
            {#if preview}<span class="fine">{STAR_WORDS[preview - 1]}</span>{/if}
          </div>
        </div>
        <div class="mid">
          <div class="cols">
            {#if synopsis || bare}
              <div class="story" data-part="story {book.id} {open}">
                {#if synopsis}<p class="syn" bind:this={synEl}>{synopsis}</p>{/if}
                {#if bare}
                  <p class="none">No details for this book yet.</p>
                  <button class="find pc-only" onclick={onfind}>Find on Comic Vine</button>
                {/if}
              </div>
            {/if}
            {#if open && jobs.length}
              <div class="made" data-part="made {book.id}">
                <h3>Made by</h3>
                <dl>
                  {#each jobs as job (job.role)}
                    <dt>{job.role}</dt>
                    <dd>
                      {#each allPeople ? job.names : job.names.slice(0, NAMES) as name (name)}<button class="name" title="Everything by {name}" onclick={() => nav.go({ name: "people", kind: "creator", value: name })}>{name}</button>{/each}
                      {#if job.names.length > NAMES && !allPeople}<button class="link" title="Everyone who made it" onclick={() => (allPeople = true)}>+{job.names.length - NAMES}</button>{/if}
                    </dd>
                  {/each}
                </dl>
              </div>
            {/if}
            {#if open && characters.length}
              <div class="with" data-part="with {book.id} {portraits}">
                <h3>With</h3>
                <div class={portraits ? "faces" : "chips"}>
                  {#each allChips || characters.length <= CHIPS + 1 ? characters : characters.slice(0, CHIPS) as ch (ch.n)}
                    {@const go = () => nav.go({ name: "people", kind: "character", value: ch.n })}
                    {#if portraits}
                      <button class="face" class:debut={ch.debut} title={ch.debut ? `${ch.n} first appears in this book` : `Everything with ${ch.n}`} onclick={go}>
                        <span class="pic">{#if ch.image}<img src={ch.image} alt="" loading="lazy" onerror={(e) => askAgain(e, ch.image!, ch.image!.replace("/scale_small/", "/scale_medium/"), () => (lost = new Set([...lost, ch.image!])))} />{:else}{ch.n.replace(/^the /i, "").slice(0, 1)}{/if}</span>
                        {#if ch.debut}<span class="tag">Debut</span>{/if}
                        <span class="nm">{ch.n}</span>
                      </button>
                    {:else}
                      <button class="chip" title="Everything with {ch.n}" onclick={go}>{ch.n}</button>
                    {/if}
                  {/each}
                  {#if characters.length > CHIPS + 1 && !allChips}
                    {#if portraits}<button class="face" title="Everyone in it" onclick={() => (allChips = true)}><span class="pic rest">+{characters.length - CHIPS}</span></button>
                    {:else}<button class="chip" onclick={() => (allChips = true)}>+{characters.length - CHIPS}</button>{/if}
                  {/if}
                </div>
              </div>
            {/if}
          </div>
          {#if open}
            {#if chapters.length}
              <h3 data-part="chapters {book.id}">Chapters</h3>
              <ol class="chapters" data-part="list {book.id}">
                {#each allChapters || chapters.length <= CHAPTERS + 2 ? chapters : chapters.slice(0, CHAPTERS) as ch, k (k)}
                  <li>{#if numbered}<span class="n">{ch.n ?? ""}</span>{/if}<span class="t" title={ch.title}>{ch.title}</span></li>
                {/each}
              </ol>
              {#if chapters.length > CHAPTERS + 2 && !allChapters}<button class="link more-chapters" data-part="rest {book.id}" onclick={() => (allChapters = true)}>+{chapters.length - CHAPTERS}</button>{/if}
            {/if}
            {#if covers.length}
              <h3 data-part="covers {book.id}">Covers</h3>
              <div class="covers" data-part="art {book.id}">
                {#each covers.slice(0, COVERS) as c, i (c.small)}
                  <button title={c.name ?? `Cover ${i + 1} of ${covers.length}`} aria-label="Cover {i + 1} of {covers.length}{c.name ? `: ${c.name}` : ''}" onclick={() => onviewcover(i)}><img src={c.small} alt="" onerror={(e) => askAgain(e, c.small, c.large)} /></button>
                {/each}
                {#if covers.length > COVERS}<button class="link" onclick={() => onviewcover(COVERS)}>+{covers.length - COVERS}</button>{/if}
              </div>
            {:else if coversAre !== "done"}
              <h3 data-part="covers {book.id}">Covers</h3>
              <p class="none" role="status" data-part="looking {book.id}">
                {#if coversAre === "looking"}Looking for covers…{:else}The covers didn't load. <button class="find" onclick={onretry}>Try again</button>{/if}
              </p>
            {/if}
          {/if}
          {#if more || open}
            <button class="more" data-part="more {book.id} {open}" aria-expanded={open} onclick={() => (open = !open)}>
              {open ? "Less" : "More"}<svg class:down={open} width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true"><path d="M1.5 6.8L5 3.3l3.5 3.5" /></svg>
            </button>
          {/if}
        </div>
        {#if !open && !narrow}
          <div class="beside" data-part="beside {book.id} {!!f}">
            {#each credits.slice(0, beside) as p (p.name)}{@render person(p)}{/each}
            {#if credits.length > beside}<button class="link" title="Everyone who made it" onclick={() => (open = !open)}>+{credits.length - beside}</button>{/if}
          </div>
        {/if}
        <div class="acts" data-band>
          <button class="btn play" data-part="play" onclick={onread}><Icon name="play" size={14} />{action}</button>
          <button class="ico pc-only" data-part="menu" title="More" aria-label="More for this book" onclick={onmenu}><Icon name="more" size={18} /></button>
          <button class="ico" data-part="close" title="Close (Esc)" aria-label="Close the details" onclick={onclose}><Icon name="close" size={16} /></button>
          {#if reading && book.numPages}<span class="where" data-part="where {book.id}">Page {(book.currentPage + 1).toLocaleString()} of {book.numPages.toLocaleString()}</span>
          {:else if book.read}<span class="where" data-part="where {book.id}"><Icon name="check" size={12} stroke={2.5} />Read</span>{/if}
        </div>
      </div>
    </div>
  </section>
</div>

<style>
  .hold {
    display: contents;
  }
  .bookbar {
    /* The title line and empty portraits, a step up from the bar; caption boxes and the Read button. */
    --top: #18191b;
    --menu: #111214;
    --rest-line: rgb(255 255 255 / 0.17);
    --read-line: #fff;
    --box: var(--paper);
    --box-ink: var(--paper-ink);
    position: fixed;
    /* Under the top bar and the side panel. */
    z-index: calc(var(--z-bar) - 1);
    left: var(--side-now);
    right: 0;
    bottom: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    padding-top: 1px;
    border-radius: 34px 34px 0 0;
    background: var(--menu);
    box-shadow: 0 -14px 34px rgb(0 0 0 / 0.34);
    /* With the page it belongs to (see main in +page.svelte). */
    animation: fade var(--page-fade) var(--ease) both;
    transition: left var(--slow) var(--ease);
  }
  :global(:root[data-theme="light"]) .bookbar {
    --top: #e7e0d2;
    --menu: #f4f0e8;
    --rest-line: rgb(26 24 21 / 0.22);
    --read-line: var(--ink);
    --box: var(--text);
    --box-ink: var(--menu);
    box-shadow: 0 -10px 26px rgb(26 24 21 / 0.16);
  }
  /* How far you are, along the top edge: the part you've read is lit, the rest a faint line. */
  .done,
  .done::after,
  .done b,
  .done i {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    pointer-events: none;
  }
  .done {
    z-index: 5;
    transition: --read var(--normal) var(--ease);
  }
  .done::after {
    content: "";
    padding: 1px;
    background: var(--rest-line);
    mask:
      linear-gradient(#000 10px, transparent 58px),
      linear-gradient(#000 0 0) content-box,
      linear-gradient(#000 0 0);
    mask-composite: intersect, exclude, add;
  }
  /* The light falling into the bar, and the lit line itself: a border, so it thins out round the corners. */
  .done b {
    box-shadow:
      inset 0 0 3px rgb(255 255 255 / 0.5),
      inset 0 0 10px rgb(255 255 255 / 0.24),
      inset 0 0 26px rgb(255 255 255 / 0.13);
    mask:
      linear-gradient(#000 10px, transparent 58px),
      linear-gradient(90deg, #000 calc(var(--read) - 26px), transparent calc(var(--read) + 10px));
    mask-composite: intersect;
  }
  .done i {
    z-index: 1;
    border-top: 2px solid var(--read-line);
    clip-path: inset(0 calc(100% - var(--read)) 0 0);
  }
  .done.none b,
  .done.none i,
  :global(:root[data-theme="light"]) .done b {
    display: none;
  }
  /* It keeps its full height while the bar round it is still growing. */
  .body {
    position: relative;
    z-index: 1;
    flex: none;
  }
  /* What was there before, fading out under what's there now (see regroup.ts). */
  .body:global(.leaving) {
    position: absolute;
    z-index: 0;
    top: 1px;
    left: 0;
    right: 0;
    pointer-events: none;
  }
  .in {
    display: grid;
    grid-template-columns: 240px minmax(0, 1fr) 190px auto;
    column-gap: 36px;
    height: 148px;
    padding: 20px 24px 0 var(--pad);
  }
  /* Open: the title on one line with the buttons, over everything else, and staying there as the rest
     scrolls. */
  .body.open .in {
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: 0;
    height: auto;
    max-height: 66vh;
    padding: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .body.open .who,
  .body.open .acts {
    position: sticky;
    top: 0;
    z-index: 1;
    background: var(--top);
  }
  .body.open .who {
    display: flex;
    align-items: center;
    gap: 10px 22px;
    padding: 12px 24px 14px var(--pad);
  }
  .body.narrow .in {
    grid-template-columns: 180px minmax(0, 1fr) auto;
    column-gap: 24px;
    padding: 18px 16px 0 28px;
  }
  .body.narrow.open .in {
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: 0;
    padding: 0;
  }
  .body.narrow.open .who {
    flex-wrap: wrap;
    padding: 14px 16px 14px 28px;
  }

  .who {
    min-width: 0;
  }
  /* The number, in a caption box. */
  .label {
    width: fit-content;
    max-width: 100%;
    margin-bottom: 6px;
    padding: 3px 8px 1px;
    background: var(--box);
    color: var(--box-ink);
    font: 400 var(--t-cap) / 1 var(--display);
    letter-spacing: 0.015em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .label:has(+ .long) {
    margin-bottom: 4px;
    padding: 2px 7px 0;
    font-size: 18px;
  }
  .long ~ :is(.facts, .rate) {
    margin-top: 5px;
  }
  .body.open .label {
    flex: none;
    margin: 0;
    padding: 6px 12px 3px;
    font-size: 32px;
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
  .body.open .title {
    flex: 0 1 auto;
    min-width: 0;
    padding-top: 4px;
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
  .body.narrow .facts,
  .body.narrow .rate {
    margin-top: 5px;
  }
  .body.open .facts,
  .body.open .rate {
    flex: none;
    margin: 0;
  }

  h3 {
    margin: 0 0 12px;
    font: 400 26px / 1 var(--display);
    letter-spacing: 0.015em;
  }
  .mid {
    min-width: 0;
  }
  .body.open .mid {
    grid-row: 2;
    grid-column: 1 / -1;
    padding: 20px var(--pad) 14px;
  }
  .body.narrow.open .mid {
    padding: 18px 28px 16px;
  }
  .mid > h3 {
    margin-top: 20px;
  }
  /* The story, who made it and who's in it, side by side; each only when there is any. */
  .body.open .cols {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: minmax(0, 1fr);
    gap: 24px 52px;
  }
  .body.open:not(.narrow) .cols:has(.story) {
    grid-template-columns: minmax(0, 1.8fr);
  }
  .body.open:not(.narrow) .cols:has(.story):has(.with) {
    grid-template-columns: minmax(0, 1fr);
  }
  .body.open:not(.narrow) .cols:has(.story):has(.made):has(.with) {
    grid-template-columns: 1.15fr 0.85fr 1.2fr;
  }
  .body.narrow.open .cols {
    grid-auto-flow: row;
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .body.narrow.open .cols > :is(.story, :only-child) {
    grid-column: 1 / -1;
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
  .body.open .syn {
    display: block;
    font-size: 15px;
    line-height: 24px;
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
  .body.open .more {
    display: flex;
    margin-top: 14px;
  }
  .more .down {
    rotate: 180deg;
  }
  .link {
    font-size: var(--u-fine);
  }

  /* Who made it: with what they did while folded, by job in "More". */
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
  .person b,
  .name {
    font-weight: 500;
  }
  .person span {
    margin-left: 6px;
    font-size: var(--u-fine);
    color: var(--text-3);
  }
  .person:hover b,
  .name:hover {
    text-decoration: underline;
    text-decoration-color: var(--text-3);
    text-underline-offset: 4px;
  }
  .made dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 7px 18px;
    margin: 0;
    line-height: 22px;
  }
  .made dt {
    color: var(--text-3);
  }
  .made dt::first-letter {
    text-transform: uppercase;
  }
  .made dd {
    display: flex;
    flex-wrap: wrap;
    column-gap: 0.4em;
    margin: 0;
  }
  .name {
    text-align: left;
  }
  .name:has(+ .name)::after {
    content: ",";
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    padding: 3px 11px;
    border: 1px solid rgb(var(--fg) / 0.24);
    border-radius: var(--r-full);
    color: var(--text-2);
    font-size: var(--u-fine);
  }
  .chip:hover {
    color: var(--text);
    border-color: rgb(var(--fg) / 0.4);
  }
  /* Who's in it, in portraits; a letter where there's no picture. */
  .faces {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(66px, 1fr));
    gap: 12px 8px;
    margin: 0 -4px;
  }
  .face {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 7px;
    min-width: 0;
    color: var(--text-2);
    font-size: var(--u-fine);
    line-height: 15px;
    text-align: center;
  }
  .face:hover {
    color: var(--text);
  }
  .pic {
    flex: none;
    display: grid;
    place-items: center;
    width: 58px;
    height: 58px;
    border-radius: 50%;
    overflow: hidden;
    background: var(--top);
    box-shadow: 0 0 0 2px rgb(var(--fg) / 0.16);
    font: 400 26px / 1 var(--display);
    color: var(--text-2);
    transition: box-shadow var(--quick);
  }
  .pic.rest {
    font-size: 20px;
  }
  .face:hover .pic,
  .face.debut .pic {
    box-shadow: 0 0 0 2px var(--box);
  }
  .pic img {
    width: 58px;
    height: 58px;
    object-fit: cover;
    object-position: top;
  }
  .nm {
    max-width: 100%;
    overflow-wrap: break-word;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  /* On the lower edge of the portrait. */
  .tag {
    position: relative;
    margin: -17px 0 -5px;
    padding: 2px 6px 0;
    background: var(--box);
    color: var(--box-ink);
    font: 400 14px / 1 var(--display);
    letter-spacing: 0.03em;
  }
  /* A volume's chapters: number, then title, in columns. */
  .chapters {
    margin: 0;
    padding: 0;
    list-style: none;
    columns: 4 220px;
    column-gap: 32px;
    user-select: text;
  }
  .chapters li {
    display: flex;
    align-items: baseline;
    gap: 12px;
    padding: 4px 0;
    break-inside: avoid;
    min-width: 0;
  }
  .chapters .n {
    flex: none;
    min-width: 2ch;
    text-align: right;
    font: 400 20px / 1.1 var(--display);
    color: var(--text);
  }
  .chapters .t {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .more-chapters {
    margin-top: 4px;
  }
  .covers {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  /* Their place is kept while they load. A wraparound cover is cropped to a cover's width here; the
     viewer shows it whole. */
  .covers img {
    width: 70px;
    height: 107px;
    object-fit: cover;
    border-radius: var(--r-xs);
    display: block;
    background: var(--top);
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
  .body.open .acts {
    grid-row: 1;
    grid-column: 2;
    align-self: stretch;
    align-content: center;
    padding: 0 24px 0 0;
  }
  .body.open .where {
    display: none;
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
    background: var(--box);
    border-color: var(--box);
    color: var(--box-ink);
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
  .body.phone .in,
  .body.phone.open .in {
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 10px 12px;
    height: auto;
    padding: 14px var(--pad) 14px;
  }
  .body.phone.open .in {
    gap: 0;
    padding: 0;
  }
  .body.phone .mid {
    grid-row: 2;
    grid-column: 1 / -1;
  }
  .body.phone.open .mid {
    padding: 16px var(--pad) 14px;
  }
  .body.phone.open .who {
    padding: 14px 12px 14px var(--pad);
  }
  .body.phone.open .cols {
    grid-template-columns: minmax(0, 1fr);
    gap: 20px;
  }
  .body.phone .syn {
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  .body.phone .play {
    width: 112px;
  }
</style>
