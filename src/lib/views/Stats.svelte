<script lang="ts">
  import { api, duration, type ReadingPeriod, type ReadingStats } from "$lib/api";
  import { lib, nav, openReader } from "$lib/state.svelte";
  import PageStrip from "$lib/components/PageStrip.svelte";
  import Cover from "$lib/components/Cover.svelte";
  import Stars from "$lib/components/Stars.svelte";
  import { countUp } from "$lib/countUp";
  import { printed } from "$lib/titles";

  // What your reading adds up to: recorded from the first sitting on, never guessed before that.
  let data = $state<ReadingStats | null>(null);

  $effect(() => {
    void lib.version;
    api.readingStats().then((d) => {
      data = d;
      nav.restore();
    });
  });

  const PERIODS: [keyof Pick<ReadingStats, "week" | "month" | "year" | "all">, string][] = [
    ["week", "This week"],
    ["month", "This month"],
    ["year", "This year"],
    ["all", "All time"],
  ];
  // "All time" only once it says something this year doesn't.
  const periods = $derived.by(() => {
    if (!data) return [];
    const { year, all } = data;
    const same = year.pages === all.pages && year.seconds === all.seconds && year.finished === all.finished;
    return same ? PERIODS.filter(([key]) => key !== "all") : PERIODS;
  });
  const finishedLine = (p: ReadingPeriod) => (p.finished ? `${p.finished} finished` : "");
  const peak = $derived(Math.max(1, ...(data?.weeks.map(([, n]) => n) ?? [1])));
  // A week's Monday as a short date: "Oct 26".
  const monday = (days: number) =>
    new Date(days * 86_400_000).toLocaleDateString(undefined, { month: "short", day: "numeric", timeZone: "UTC" });
  const since = $derived(
    data?.since ? new Date(data.since * 1000).toLocaleDateString(undefined, { dateStyle: "long" }) : null,
  );
  const top = (list: { pages: number }[]) => Math.max(1, ...list.map((x) => x.pages));
</script>

{#if data}
  <div class="page">
    <PageStrip title="Your reading" note={since ? `Recorded since ${since}` : "Nothing recorded yet"} />

    <div class="body">

    {#if !data.since}
      <p class="none">Read something and it shows up here: pages, time, streaks, and who you read most.</p>
    {:else}
      <!-- Pages read, and the time and finished books behind them. -->
      <section class="tilebox">
        <div class="tiles" class:five={periods.length === 4}>
          {#each periods as [key, label] (key)}
            {@const p = data[key]}
            <div class="tile">
              <div class="caption">{label}</div>
              <div class="big" use:countUp={p.pages}>{p.pages.toLocaleString()}</div>
              <div class="unit">pages</div>
              <div class="fine dim">{duration(p.seconds)}{#if finishedLine(p)}&ensp;·&ensp;{finishedLine(p)}{/if}</div>
            </div>
          {/each}
          <div class="tile">
            <div class="caption">Streak</div>
            <div class="big" use:countUp={data.streak}>{data.streak}</div>
            <div class="unit">{data.streak === 1 ? "day" : "days"} in a row</div>
            <div class="fine dim">best {data.bestStreak}</div>
          </div>
        </div>
      </section>

      <section>
        <h2>Pages per week</h2>
        <div class="weeks">
          {#each data.weeks as [day, pages], i (day)}
            <div class="week" title="Week of {monday(day)}: {pages.toLocaleString()} pages">
              <span class="n fine">{pages ? pages.toLocaleString() : ""}</span>
              <i style:height="{(pages / peak) * 100}%" class:now={i === data.weeks.length - 1}></i>
              <span class="d fine">{i % 3 === 0 || i === data.weeks.length - 1 ? monday(day) : ""}</span>
            </div>
          {/each}
        </div>
      </section>

      {#if data.series.length}
        <section>
          <h2>Most read</h2>
          <div class="row">
            {#each data.series as s (s.seriesId)}
              <button class="pick" onclick={() => s.seriesId && nav.go({ name: "series", id: s.seriesId })}>
                <Cover id={s.coverId} width={104} pages={null} />
                <span class="cap">{printed(s.name)}</span>
                <span class="fine dim">{s.pages.toLocaleString()} pages</span>
              </button>
            {/each}
          </div>
        </section>
      {/if}

      <!-- Who you rate highest: from three or more rated books each. -->
      {#if data.favorites.length}
        <section>
          <h2>Favorite creators</h2>
          <ol class="favs">
            {#each data.favorites as p (p.name)}
              <li>
                <button onclick={() => nav.go({ name: "people", kind: "creator", value: p.name })}>
                  <span class="who">{p.name}</span>
                  <span class="avg"><Stars value={p.average} size={13} gap={2} label="Your average" />{p.average.toFixed(1)}</span>
                  <span class="fine dim">{p.rated} rated</span>
                </button>
              </li>
            {/each}
          </ol>
        </section>
      {/if}

      <div class="lists">
        {#each [["Creators", "creator", data.creators], ["Characters", "character", data.characters]] as const as [title, kind, list] (kind)}
          {#if list.length}
            {@const max = top(list)}
            <section>
              <h2>{title}</h2>
              <ol>
                {#each list as p (p.name)}
                  <li>
                    <button onclick={() => nav.go({ name: "people", kind, value: p.name })}>
                      <span class="who">{p.name}</span>
                      <span class="bar"><i style:width="{(p.pages / max) * 100}%"></i></span>
                      <span class="fine dim">{p.pages.toLocaleString()}</span>
                    </button>
                  </li>
                {/each}
              </ol>
            </section>
          {/if}
        {/each}
      </div>

      {#if data.finished.length}
        <section>
          <h2>Finished</h2>
          <div class="row">
            {#each data.finished as c (c.id)}
              <button class="pick" data-ready={c.id} title="{printed(c.seriesName)} {c.label}" onclick={() => nav.go({ name: "series", id: c.seriesId, book: c.id })} ondblclick={() => openReader(c.id)}>
                <Cover id={c.id} ratio={c.coverRatio} width={84} pages={c.numPages} />
                <span class="cap">{printed(c.seriesName)}</span>
                <span class="fine dim">{c.label}</span>
              </button>
            {/each}
          </div>
        </section>
      {/if}
    {/if}
    </div>
  </div>
{/if}

<style>
  .page {
    position: relative;
    isolation: isolate;
    padding: 0 0 140px;
  }
  .body {
    padding: 0 var(--pad);
  }
  .none {
    margin-top: 40px;
    color: var(--text-2);
    max-width: 56ch;
  }
  section {
    margin-top: 44px;
  }
  /* Section titles: the title font, as on Home. */
  h2 {
    font: 400 var(--t-sec)/1 var(--display);
    letter-spacing: 0.03em;
    text-transform: uppercase;
    margin-bottom: 18px;
  }
  .dim {
    color: var(--text-3);
  }
  .tilebox {
    container-type: inline-size;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 20px;
  }
  .tiles.five {
    grid-template-columns: repeat(5, minmax(0, 1fr));
  }
  /* Too narrow for one row, so the words and numbers keep their one line. */
  @container (max-width: 860px) {
    .tiles {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .tiles.five {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }
  /* A comic panel, its caption box along the top, as Home's library panels are. */
  .tile {
    container-type: inline-size;
    padding: 0 18px 16px;
    border: 4px solid var(--panel-line);
    background: var(--raised);
  }
  .tile > .caption {
    width: auto;
    margin: -4px -22px 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .big {
    margin: 18px 0 0 -2px;
    font-family: var(--display);
    /* Shrinks with its panel, so a long number never spills out. */
    font-size: min(76px, 36cqi);
    line-height: 0.94;
    letter-spacing: 0.015em;
  }
  .unit {
    margin: 4px 0 6px;
  }
  .tile .dim {
    color: var(--text-2);
    font-size: var(--u-body);
  }
  .weeks {
    height: 180px;
    display: flex;
    gap: 10px;
    align-items: stretch;
  }
  .week {
    flex: 1;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    align-items: center;
    gap: 6px;
  }
  .week i {
    display: block;
    width: 100%;
    min-height: 2px;
    background: rgb(var(--fg) / 0.5);
  }
  .week i.now {
    background: var(--text);
  }
  .week .n,
  .week .d {
    font-size: 12px;
    color: var(--text-3);
    height: 14px;
  }
  .row {
    display: flex;
    gap: 22px;
    overflow-x: auto;
    padding: 8px 0 6px;
    align-items: flex-start;
  }
  .pick {
    flex: none;
    width: 120px;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    text-align: left;
    gap: 2px;
  }
  .pick :global(.cover) {
    margin-bottom: 8px;
    box-shadow: var(--shadow-cover);
    transition: transform var(--slow) var(--ease);
  }
  .pick:hover :global(.cover) {
    transform: translateY(-5px);
  }
  .cap {
    font-size: var(--u-body);
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 100%;
  }
  .pick .fine {
    font-size: 12px;
  }
  .lists {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0 56px;
  }
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li button {
    width: 100%;
    display: grid;
    grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr) 56px;
    align-items: center;
    gap: 14px;
    height: 34px;
    text-align: left;
  }
  .who {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  li button:hover .who {
    color: var(--strong);
  }
  .bar {
    height: 2px;
    background: rgb(var(--fg) / 0.08);
    position: relative;
  }
  .bar i {
    position: absolute;
    inset: 0 auto 0 0;
    background: rgb(var(--fg) / 0.6);
  }
  li .fine {
    text-align: right;
    font-size: 12px;
  }
  .favs li button {
    grid-template-columns: minmax(0, 1fr) auto 72px;
    gap: 24px;
  }
  .avg {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    font-size: var(--u-fine);
    color: var(--text-2);
  }
</style>
