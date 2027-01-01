<script lang="ts">
  import { api, paragraphs, shortDate, unitWord, type CvIssue, type CvOtherBook, type CvProposal, type CvVolume } from "$lib/api";
  import { askAgain } from "$lib/pictures";
  import { beta, lib, nav, sheets } from "$lib/state.svelte";
  import { flushSync, untrack } from "svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import Sheet from "./Sheet.svelte";

  // Match a series to Comic Vine in two steps: pick the series (best guess preselected), then check
  // which issue each book is. Confident pairs are filled in; only the uncertain ones need a look.
  // With `comicId`, just that one book: pick its Comic Vine series, then its issue from the list.
  // With `comicIds`, just those books (picked on the series page); the rest are left as they are.
  // With `others`, straight to the series' other books: annuals, specials and trades.
  let {
    seriesId,
    isManga,
    name,
    comicId,
    comicIds,
    label,
    count,
    others = false,
  }: { seriesId: number; isManga: boolean; name: string; comicId?: number; comicIds?: number[]; label?: string; count?: number; others?: boolean } = $props();
  const single = untrack(() => comicId != null);
  const some = untrack(() => (!single && comicIds?.length ? comicIds : null));

  const onlyOthers = untrack(() => others && !single && !some);
  let step = $state<"search" | "review" | "done" | "others">(untrack(() => (onlyOthers ? "others" : "search")));
  // Start from the folder name without scene tags like "(2015) (Digital)".
  let query = $state(untrack(() => name.replace(/\s*[([][^)\]]*[)\]]/g, "").trim()));
  let volumes = $state<CvVolume[]>([]);
  let chosen = $state<CvVolume | null>(null);
  let issues = $state<CvIssue[]>([]);
  let rows = $state<CvProposal[]>([]);
  let busy = $state("");
  let error = $state("");
  let saved = $state(0);

  const unit = (n: number) => unitWord(isManga, n);

  async function run<T>(label: string, fn: () => Promise<T>): Promise<T | undefined> {
    busy = label;
    error = "";
    try {
      return await fn();
    } catch (e) {
      error = String(e);
    } finally {
      busy = "";
    }
  }

  async function search(q?: string) {
    const r = await run("Searching",() => api.cvSearch(seriesId, q));
    if (!r) return;
    query = r.query;
    volumes = r.volumes;
    chosen = r.volumes[0] ?? null;
    // One book: of the series named like the best match, the one about as long as this book's
    // format is here. A trade among 12 volumes is in the 12-issue "Saga", not the 72-issue one.
    if ((single || some) && count && chosen) {
      const name = chosen.name.toLowerCase();
      const same = r.volumes.filter((v) => v.name.toLowerCase() === name && v.count);
      chosen = same.reduce((a, v) => (Math.abs(v.count! - count) < Math.abs(a.count! - count) ? v : a), same[0] ?? chosen);
    }
  }
  // Search straight away with the starting name: for one book, its own (an annual's "Titans Annual").
  if (!onlyOthers) {
    const book = untrack(() => comicId);
    if (single && book != null) {
      api
        .cvBookQuery(book)
        .then((q) => ((query = q), search(q)))
        .catch(() => search(untrack(() => query)));
    } else search(untrack(() => query));
  }

  async function next() {
    if (!chosen) return;
    const v = chosen;
    const r = await run("Loading",() => api.cvPlan(seriesId, v.id));
    if (!r) return;
    issues = r.issues;
    rows = single ? r.proposals.filter((p) => p.comicId === comicId) : some ? r.proposals.filter((p) => some.includes(p.comicId)) : r.proposals;
    // Books picked by hand whose folder kept them from being paired: offer the issue with their number.
    for (const one of single || some ? rows : []) {
      if (one.issueId) continue;
      const n = ((single ? label : null) ?? one.label).match(/\d+(?:\.\d+)?/)?.[0];
      const hit = n ? issues.find((i) => i.number && Number(i.number) === Number(n)) : undefined;
      if (hit) {
        one.issueId = hit.id;
        one.confidence = "check";
      }
    }
    step = "review";
  }

  async function save() {
    if (!chosen) return;
    const v = chosen;
    const pairs = rows.map((r) => ({ comicId: r.comicId, issueId: r.issueId }));
    const n = await run("Saving", () =>
      single && comicId != null
        ? api.cvApplyBook(comicId, v.id, rows[0]?.issueId ?? null)
        : some
          ? api.cvApplyBooks(v.id, pairs)
          : api.cvApply(seriesId, v.id, pairs),
    );
    if (n === undefined) return;
    saved = n;
    step = "done";
    lib.version++;
  }

  // While the matches are checked, their details are fetched, so they're there on saving.
  const paired = $derived(step === "review" ? rows.flatMap((r) => r.issueId ?? []).join() : "");
  $effect(() => {
    if (!paired) return;
    const ids = paired.split(",");
    const t = setTimeout(() => api.cvAhead(ids).catch(() => {}), 300);
    return () => {
      clearTimeout(t);
      api.cvAhead([]).catch(() => {});
    };
  });

  const byId = $derived(new Map(issues.map((i) => [i.id, i])));
  const matched = $derived(rows.filter((r) => r.issueId).length);
  const unsure = $derived(rows.filter((r) => r.issueId && r.confidence === "check").length);
  const issueLabel = (i: CvIssue) =>
    [i.number ? (isManga ? `Vol. ${i.number}` : `#${i.number}`) : null, i.name, i.coverDate?.slice(0, 4)]
      .filter(Boolean)
      .join(" · ");

  function pick(row: CvProposal, id: string) {
    row.issueId = id || null;
    row.confidence = id ? "sure" : "none";
  }

  // ---- the picked series, described beside the list ----

  // Each series' issues, asked for once it's been picked for a moment (the same listing matching
  // uses, so picking it after costs nothing).
  let looked = $state<Record<string, CvIssue[] | "wait" | "none">>({});
  $effect(() => {
    const v = chosen;
    if (!v || step !== "search" || looked[v.id]) return;
    const id = v.id;
    const t = setTimeout(() => {
      looked[id] = "wait";
      api.cvVolumeIssues(id).then((l) => (looked[id] = l)).catch(() => (looked[id] = "none"));
    }, 350);
    return () => clearTimeout(t);
  });
  const shown = $derived(chosen ? looked[chosen.id] : undefined);
  const chosenIssues = $derived(Array.isArray(shown) ? shown : []);

  // Narrowing what came back, by name, year or publisher, without asking Comic Vine again.
  let narrow = $state("");
  const kept = $derived.by(() => {
    const words = narrow.toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length) return volumes;
    return volumes.filter((v) => {
      const hay = [v.name, v.startYear, v.publisher, v.language].filter(Boolean).join(" ").toLowerCase();
      return words.every((w) => hay.includes(w));
    });
  });
  // English editions first; the same series from other countries after them, set apart.
  const home = $derived(kept.filter((v) => !v.language));
  const away = $derived(kept.filter((v) => v.language));

  /** "Spanish publication." says no more than the tag: not a summary. */
  const said = (t: string) => /^\s*[a-z]+\s+(language\s+)?(publication|edition|translation|reprint|version)\.?\s*$/i.test(t);
  const summaryCache = new Map<string, string>();
  /** A line or two about a series for the list: its one-line summary, else its description's first paragraph. */
  function summary(v: CvVolume) {
    const cached = summaryCache.get(v.id);
    if (cached !== undefined) return cached;
    let out = "";
    if (v.deck?.trim()) {
      out = v.deck.trim();
    } else {
      const p = paragraphs(v.description, 1)[0];
      out = p && !said(p) ? p : "";
    }
    summaryCache.set(v.id, out);
    return out;
  }
  /** Populate full `<option>` list only for the single `<select>` actively opened/focused. */
  let openPick = $state<number | null>(null);
  function expandPick(comicId: number) {
    if (openPick !== comicId) flushSync(() => (openPick = comicId));
  }
  /** Comic Vine's bigger picture of the same cover. */
  const bigger = (url: string | null) => url?.replace(/\/uploads\/[a-z_]+\//, "/uploads/scale_medium/") ?? null;
  const mark = (n: string) => (isManga ? `Vol. ${n}` : `#${n}`);
  /** "1 · Episode One" as a number and a title. */
  const split = (line: string | null) => {
    if (!line) return null;
    const [n, ...rest] = line.split(" · ");
    return { n: mark(n), title: rest.join(" · ") };
  };
  const about = $derived(chosen ? paragraphs(chosen.description, 3).filter((p) => !said(p)) : []);
  const sale = $derived.by(() => {
    const dates = chosenIssues.map((i) => i.storeDate ?? i.coverDate).filter((d): d is string => !!d).sort();
    if (!dates.length) return "";
    const [a, b] = [dates[0], dates[dates.length - 1]];
    return a === b ? `On sale ${shortDate(a)}` : `On sale ${shortDate(a)} to ${shortDate(b)}`;
  });
  const fromFirst = $derived(chosenIssues.length && !about.length ? paragraphs(chosenIssues[0].description, 1)[0] ?? "" : "");

  // ---- one book: the issue looked at, described beside the list ----
  let lookAt = $state<string | null>(null);
  const seen = $derived(byId.get(lookAt ?? rows[0]?.issueId ?? "") ?? null);

  // ---- the other books: annuals, specials and trades, each in a Comic Vine series of its own ----
  type OtherRow = CvOtherBook & { use: boolean; open: boolean; q: string; found: CvVolume[] | null; list: CvIssue[] | null };
  const KIND: Record<string, string> = { annual: "Annual", special: "Special", volume: "Trade", collection: "Collection", deluxe: "Deluxe", omnibus: "Omnibus", issue: "Issue" };
  let otherRows = $state<OtherRow[]>([]);
  let otherCount = $state(0);
  let othersSaved = $state<number | null>(null);
  let lookedForOthers = $state(false);
  // Once a series is matched: whether it has books its match left out, to offer them.
  $effect(() => {
    if (step === "done" && !single && !some && othersSaved === null) api.cvOtherCount(seriesId).then((n) => (otherCount = n)).catch(() => {});
  });
  async function findOthers() {
    step = "others";
    othersSaved = null;
    const r = await run("Looking them up", () => api.cvFindOthers(seriesId));
    lookedForOthers = true;
    if (!r) return;
    otherRows = r.map((o) => ({ ...o, use: o.confidence !== "none" && !!o.issue, open: false, q: o.query, found: null, list: null }));
  }
  async function openOther(o: OtherRow) {
    o.open = !o.open;
    if (o.open && o.volume && !o.list) o.list = (await run("Loading", () => api.cvVolumeIssues(o.volume!.id))) ?? null;
  }
  async function searchOther(o: OtherRow) {
    const r = await run("Searching", () => api.cvSearch(seriesId, o.q));
    if (r) o.found = r.volumes.filter((v) => !v.language).slice(0, 8);
  }
  async function pickOther(o: OtherRow, v: CvVolume) {
    const list = await run("Loading", () => api.cvVolumeIssues(v.id));
    if (!list) return;
    const n = o.label.match(/\d+(?:\.\d+)?/)?.[0];
    o.volume = v;
    o.list = list;
    o.issue = (n ? list.find((i) => i.number && Number(i.number) === Number(n)) : undefined) ?? list[0] ?? null;
    o.confidence = "check";
    o.use = !!o.issue;
    o.found = null;
  }
  const otherReady = $derived(otherRows.filter((o) => o.use && o.volume && o.issue));
  async function saveOthers() {
    const pairs = otherReady.map((o) => ({ comicId: o.comicId, volumeId: o.volume!.id, issueId: o.issue!.id }));
    const n = await run("Saving", () => api.cvApplyOthers(pairs));
    if (n === undefined) return;
    othersSaved = n;
    step = "done";
    lib.version++;
  }
  if (onlyOthers) findOthers();

  const close = () => (sheets.matching = null);

  function onkey(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopImmediatePropagation();
    close();
  }
</script>

<svelte:window onkeydowncapture={onkey} />

{#snippet title()}
  <h2>
    {#if step === "done" && othersSaved !== null}{othersSaved ? "Matched" : "Not matched"}
    {:else if step === "others"}Other books in {name}
    {:else if step === "done"}{saved ? "Matched" : "Not matched"}
    {:else}{step === "review" && chosen ? chosen.name : single ? `Find ${label ?? "this book"} on Comic Vine` : some ? `Find ${some.length} ${unit(some.length)} on Comic Vine` : "Find on Comic Vine"}{/if}
  </h2>
  {#if step === "review" && !single}
    <p class="sub fine">
      <span title="Matched"><Icon name="check" size={13} />{matched} / {rows.length}</span>
      {#if unsure}<span title="Worth a check"><Icon name="alert" size={13} />{unsure}</span>{/if}
    </p>
  {/if}
{/snippet}

<Sheet
  label="Find on Comic Vine"
  caption="Comic Vine"
  head={title}
  size={step === "done" ? "medium" : step === "search" || step === "others" || (step === "review" && single) ? "wide" : "large"}
  tall={step !== "done"}
  onclose={close}
>
  <div class="steps">
    {#if step === "search"}
      <form class="search" onsubmit={(e) => (e.preventDefault(), search(query))}>
        <input bind:value={query} placeholder="Series name" aria-label="Series name to look up" spellcheck="false" />
        <button class="ico" title="Search" aria-label="Search" disabled={!!busy}><Icon name="search" size={18} /></button>
      </form>
      {#snippet volume(v: CvVolume)}
        {@const line = summary(v)}
        <button class="volume" class:on={chosen?.id === v.id} class:away={!!v.language} onclick={() => (chosen = v)} ondblclick={next}>
          {#if v.image}<img src={v.image} onerror={(e) => askAgain(e, v.image!)} alt="" loading="lazy" />{:else}<span class="noimg"></span>{/if}
          <span class="info">
            <span class="vname">{v.name}</span>
            <span class="meta fine">
              {[v.startYear, v.publisher, v.count ? `${v.count} ${unit(v.count)}` : null].filter(Boolean).join(" · ")}
              {#if v.language}<span class="lang">{v.language}</span>{/if}
            </span>
            {#if line}<span class="deck">{line}</span>{/if}
          </span>
        </button>
      {/snippet}
      <div class="split">
        <div class="results">
          {#if volumes.length > 6}
            <input class="narrow" bind:value={narrow} placeholder="Filter by name, year or publisher" spellcheck="false" />
          {/if}
          {#each home as v (v.id)}{@render volume(v)}{/each}
          {#if away.length}
            <div class="group fine">Other countries · {away.length}</div>
            {#each away as v (v.id)}{@render volume(v)}{/each}
          {/if}
          {#if volumes.length && !kept.length}<p class="empty">None of these match “{narrow}”.</p>{/if}
          {#if !volumes.length}
            {#if busy}
              <div class="wait" title={busy}><span class="spin"><Icon name="rescan" size={22} stroke={1.2} /></span></div>
            {:else if !error}<p class="empty">Nothing found. Try a shorter name.</p>{/if}
          {/if}
        </div>
        <!-- Everything about the series picked. -->
        <div class="detail">
          {#if chosen}
            {@const first = split(chosen.firstIssue)}
            {@const last = split(chosen.lastIssue)}
            {#if chosen.image}<img class="big" src={bigger(chosen.image)} onerror={(e) => askAgain(e, bigger(chosen!.image)!, chosen!.image)} alt="" />{/if}
            <h3>{chosen.name}</h3>
            <div class="meta">
              {[chosen.startYear, chosen.publisher, chosen.count ? `${chosen.count} ${unit(chosen.count)}` : null].filter(Boolean).join(" · ")}
              {#if chosen.language}<span class="lang">{chosen.language}</span>{/if}
            </div>
            {#if first || sale}
              <div class="runs">
                {#if first}<div><b>{first.n}</b> {first.title}</div>{/if}
                {#if last && chosen.lastIssue !== chosen.firstIssue}<div><b>{last.n}</b> {last.title}</div>{/if}
                {#if sale}<div>{sale}</div>{/if}
              </div>
            {/if}
            {#each about as p, k (k)}<p>{p}</p>{/each}
            {#if fromFirst}
              <div class="lbl fine">From {mark(chosenIssues[0].number ?? "1")}</div>
              <p class="from">{fromFirst}</p>
            {/if}
            {#if chosenIssues.length > 1}
              <div class="lbl fine">First {unit(2)}</div>
              <div class="strip">
                {#each chosenIssues.slice(0, 6) as i (i.id)}
                  {#if i.image}<img src={i.image} onerror={(e) => askAgain(e, i.image!)} alt="" title={i.number ? mark(i.number) : ""} loading="lazy" />{/if}
                {/each}
              </div>
            {/if}
          {/if}
        </div>
      </div>
    {:else if step === "others"}
      <!-- The books matching the series can't reach, each with the Comic Vine series and issue found for it. -->
      <p class="intro fine">Annuals, specials, many trades and sometimes the single issues are series of their own on Comic Vine, so matching {name} can't reach them. Here's what was found for each.</p>
      {#if busy && !otherRows.length}
        <div class="wait" title={busy}><span class="spin"><Icon name="rescan" size={22} stroke={1.2} /></span></div>
        <p class="empty">Looking them up on Comic Vine, about a second each…</p>
      {:else if lookedForOthers && !otherRows.length && !error}
        <p class="empty">Nothing else in this series needs details.</p>
      {/if}
      <div class="pairs others">
        {#each otherRows as o (o.comicId)}
          {@const pic = o.issue?.image ?? o.volume?.image}
          <div class="other" class:none={!o.volume} class:check={o.confidence === "check"}>
            <input type="checkbox" bind:checked={o.use} disabled={!o.issue} aria-label="Use this for {o.label}" />
            <Cover id={o.comicId} width={40} />
            <span class="local">{o.label}<span class="section">{KIND[o.kind] ?? o.kind}</span></span>
            <span class="arrow">→</span>
            {#if pic}<img src={pic} onerror={(e) => askAgain(e, pic)} alt="" loading="lazy" />{:else}<span class="noimg small"></span>{/if}
            <span class="cvname">
              {#if o.volume}
                {o.volume.name}
                <span class="fine dim">{[o.volume.startYear, o.issue?.number ? `#${o.issue.number}` : null, o.issue?.name].filter(Boolean).join(" · ")}</span>
              {:else}
                <span class="fine dim">Not found on Comic Vine</span>
              {/if}
            </span>
            <button class="link" onclick={() => openOther(o)}>{o.open ? "Close" : "Change"}</button>
          </div>
          {#if o.open}
            <div class="change">
              {#if o.list && o.list.length > 1}
                <select class="field" value={o.issue?.id ?? ""} aria-label="Issue for {o.label}" onchange={(e) => ((o.issue = o.list?.find((i) => i.id === (e.currentTarget as HTMLSelectElement).value) ?? null), (o.use = !!o.issue))}>
                  {#each o.list as i (i.id)}<option value={i.id}>{issueLabel(i)}</option>{/each}
                </select>
              {/if}
              <form class="search small" onsubmit={(e) => (e.preventDefault(), searchOther(o))}>
                <input bind:value={o.q} placeholder="Search Comic Vine" spellcheck="false" />
                <button class="ico" title="Search" aria-label="Search" disabled={!!busy}><Icon name="search" size={16} /></button>
              </form>
              {#each o.found ?? [] as v (v.id)}
                <button class="hit" onclick={() => pickOther(o, v)}>
                  {#if v.image}<img src={v.image} onerror={(e) => askAgain(e, v.image!)} alt="" loading="lazy" />{:else}<span class="noimg small"></span>{/if}
                  <span>{v.name}<span class="fine dim">{[v.startYear, v.publisher, v.count ? `${v.count} ${v.count === 1 ? "issue" : "issues"}` : null].filter(Boolean).join(" · ")}</span></span>
                </button>
              {/each}
            </div>
          {/if}
        {/each}
      </div>
    {:else if step === "review" && single}
      {@const row = rows[0]}
      <!-- The one book, and the issues of the chosen series to say which it is. -->
      <div class="split">
        <div class="issues">
          <div class="book">
            {#if row}<Cover id={row.comicId} width={40} />{/if}
            <span class="local">{label ?? row?.label}{#if row?.section}<span class="section">{row.section}</span>{/if}<span class="fine dim">Your book</span></span>
          </div>
          {#each issues as i (i.id)}
            <button
              class="issue"
              class:on={row?.issueId === i.id}
              onclick={() => {
                lookAt = i.id;
                if (row) pick(row, row.issueId === i.id ? "" : i.id);
              }}
              onmouseenter={() => (lookAt = i.id)}
            >
              {#if i.image}<img src={i.image} onerror={(e) => askAgain(e, i.image!)} alt="" loading="lazy" />{:else}<span class="noimg small"></span>{/if}
              <span class="iname">
                <span>{[i.number ? mark(i.number) : null, i.name].filter(Boolean).join(" ")}</span>
                {#if i.storeDate || i.coverDate}<span class="fine dim">{i.storeDate ? `On sale ${shortDate(i.storeDate)}` : shortDate(i.coverDate)}</span>{/if}
              </span>
              {#if row?.issueId === i.id}<Icon name="check" size={14} />{/if}
            </button>
          {:else}
            <p class="empty">This series has no issues on Comic Vine.</p>
          {/each}
        </div>
        <div class="detail">
          {#if seen}
            {#if seen.image}<img class="big" src={bigger(seen.image)} onerror={(e) => askAgain(e, bigger(seen!.image)!, seen!.image)} alt="" />{/if}
            <h3>{[seen.number ? mark(seen.number) : null, seen.name].filter(Boolean).join(" ")}</h3>
            <div class="meta">
              {[seen.storeDate ? `On sale ${shortDate(seen.storeDate)}` : null, seen.coverDate ? `cover date ${new Date(seen.coverDate.slice(0, 10) + "T12:00").toLocaleDateString([], { month: "long", year: "numeric" })}` : null].filter(Boolean).join(" · ")}
            </div>
            {#each paragraphs(seen.description, 4) as p, k (k)}<p>{p}</p>{/each}
          {/if}
        </div>
      </div>
    {:else if step === "review"}
      <div class="pairs">
        {#each rows as r (r.comicId)}
          {@const issue = r.issueId ? byId.get(r.issueId) : null}
          <div class="pair" class:check={r.confidence === "check"} class:none={!r.issueId}>
            <Cover id={r.comicId} width={44} />
            <span class="local">
              {r.label}{#if r.section}<span class="section">{r.section}</span>{/if}
            </span>
            <span class="arrow">→</span>
            {#if issue?.image}<img src={issue.image} onerror={(e) => askAgain(e, issue.image!)} alt="" loading="lazy" decoding="async" />{:else}<span class="noimg small"></span>{/if}
            <select
              class="field"
              value={r.issueId ?? ""}
              onpointerdown={() => expandPick(r.comicId)}
              onfocus={() => expandPick(r.comicId)}
              onblur={() => openPick === r.comicId && (openPick = null)}
              onchange={(e) => pick(r, (e.currentTarget as HTMLSelectElement).value)}
            >
              <option value="">—</option>
              {#if openPick === r.comicId}
                {#each issues as i (i.id)}<option value={i.id}>{issueLabel(i)}</option>{/each}
              {:else if issue}
                <option value={issue.id}>{issueLabel(issue)}</option>
              {/if}
            </select>
            <span class="state" title={r.confidence === "sure" ? "Number and year agree" : r.confidence === "check" ? "Worth a check" : "Not matched"}>
              {#if r.confidence === "sure"}<Icon name="check" size={14} />{:else if r.confidence === "check"}<Icon name="alert" size={14} />{/if}
            </span>
          </div>
        {/each}
      </div>
    {:else}
      <!-- What was matched: your book beside its Comic Vine issue, or the series' matched books. -->
      {@const paired = rows.filter((r) => r.issueId)}
      {@const series = chosen ? [chosen.name, chosen.startYear, chosen.publisher].filter(Boolean).join(" · ") : ""}
      <div class="result">
        {#if othersSaved !== null}
          {@const got = otherReady}
          <h3 class="what">{othersSaved} other {othersSaved === 1 ? "book" : "books"} matched</h3>
          <div class="meta">Each to its own series on Comic Vine</div>
          <div class="strip done-strip">
            {#each got.slice(0, 9) as o (o.comicId)}<Cover id={o.comicId} width={62} />{/each}
            {#if got.length > 9}<span class="more">+{got.length - 9}</span>{/if}
          </div>
        {:else if single}
          {@const row = rows[0]}
          {@const issue = row?.issueId ? byId.get(row.issueId) : null}
          <div class="both">
            {#if row}<figure><Cover id={row.comicId} width={132} /><figcaption>Your book</figcaption></figure>{/if}
            {#if issue}
              <span class="to"><Icon name="arrowRight" size={22} /></span>
              <figure>
                {#if issue.image}<img class="cv" src={bigger(issue.image)} onerror={(e) => askAgain(e, bigger(issue.image)!, issue.image)} alt="" />{:else}<span class="noimg cv"></span>{/if}
                <figcaption>Comic Vine</figcaption>
              </figure>
            {/if}
          </div>
          {#if issue}
            <h3 class="what">{[issue.number ? mark(issue.number) : null, issue.name].filter(Boolean).join(" · ") || label}</h3>
            <div class="meta">
              {[series, issue.storeDate ? `On sale ${shortDate(issue.storeDate)}` : issue.coverDate ? shortDate(issue.coverDate) : null].filter(Boolean).join(" · ")}
            </div>
          {:else}
            <h3 class="what">{label ?? "This book"} isn't paired with Comic Vine</h3>
          {/if}
        {:else if paired.length}
          <h3 class="what">{paired.length} of {rows.length} {unit(rows.length)} matched</h3>
          <div class="meta">{series}{rows.length > paired.length ? ` · ${rows.length - paired.length} left unmatched` : ""}</div>
          <div class="strip done-strip">
            {#each paired.slice(0, 9) as r (r.comicId)}<Cover id={r.comicId} width={62} />{/each}
            {#if paired.length > 9}<span class="more">+{paired.length - 9}</span>{/if}
          </div>
        {:else}
          <h3 class="what">Its {unit(2)} aren't paired with Comic Vine</h3>
          <div class="meta">{series}</div>
        {/if}
        {#if saved || othersSaved}
          <p class="next"><Icon name="fetch" size={14} />Credits, characters{beta.storyArcs ? " and story arcs" : ""} fill in by themselves over the next few minutes.</p>
        {/if}
        {#if othersSaved === null && !single && !some && otherCount}
          <button class="btn ghost others-btn" onclick={findOthers}>Find the other {otherCount} {otherCount === 1 ? "book" : "books"}, in Comic Vine series of their own</button>
        {/if}
      </div>
    {/if}
  </div>
  {#snippet foot()}
      {#if busy && (step !== "search" || volumes.length)}<span class="busy" title={busy}><span class="spin"><Icon name="rescan" size={15} /></span></span>{/if}
      {#if error}
        <span class="err"><Icon name="alert" size={14} />{error}</span>
        {#if error.includes("API key")}
          <button class="ico" title="Add key in Settings" aria-label="Open Settings" onclick={() => (close(), nav.root({ name: "settings" }))}>
            <Icon name="key" size={16} />
          </button>
        {/if}
      {/if}
      <span class="grow"></span>
      {#if step === "search"}
        <button class="pill" title="Match {unit(2)}" disabled={!chosen || !!busy} onclick={next}><Icon name="arrowRight" size={15} />Next</button>
      {:else if step === "review"}
        <button class="ico" title="Back" aria-label="Back" onclick={() => (step = "search")}><Icon name="back" size={17} /></button>
        {#if single}
          <button class="pill" disabled={!matched || !!busy} onclick={save}><Icon name="check" size={15} />Save</button>
        {:else}
          <!-- Saving with nothing paired is how a wrong match is undone. -->
          <button class="pill" disabled={!rows.length || !!busy} onclick={save}><Icon name="check" size={15} />Save {matched}</button>
        {/if}
      {:else if step === "others"}
        <button class="pill" disabled={!otherReady.length || !!busy} onclick={saveOthers}><Icon name="check" size={15} />Save {otherReady.length}</button>
      {:else}
        <button class="pill" onclick={close}><Icon name="check" size={15} />Done</button>
      {/if}
  {/snippet}
</Sheet>

<style>
  /* The other books: a row each, and a search under it to change what was found. */
  .intro {
    margin: 4px 0 0;
    color: var(--text-3);
    font-size: var(--u-fine);
  }
  .other {
    display: grid;
    grid-template-columns: 18px 40px minmax(110px, 190px) 18px 30px minmax(0, 1fr) auto;
    gap: 14px;
    align-items: center;
    padding: 8px 0;
    border-bottom: 1px solid var(--line);
  }
  .other.none {
    opacity: 0.75;
  }
  .other img,
  .hit img {
    width: 30px;
    aspect-ratio: 2 / 3;
    object-fit: cover;
  }
  .other.check .cvname {
    color: var(--text-2);
  }
  .cvname {
    display: grid;
    gap: 3px;
    min-width: 0;
    color: var(--text);
    font-size: var(--u-body);
  }
  .cvname .dim {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .other .link {
    font-size: var(--u-fine);
  }
  .change {
    display: grid;
    gap: 6px;
    margin: 0 0 10px 186px;
    padding: 10px 12px;
    border-radius: var(--r-md);
    background: rgb(var(--fg) / 0.04);
  }
  .change select {
    max-width: 100%;
  }
  .search.small input {
    font-size: var(--u-body);
  }
  .hit {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 4px 6px;
    border-radius: var(--r-sm);
    color: var(--text);
    font-size: var(--u-body);
    text-align: left;
  }
  .hit span {
    display: grid;
    gap: 2px;
  }
  .hit:hover {
    background: rgb(var(--fg) / 0.06);
  }
  .others-btn {
    margin-top: 18px;
  }
  .issues {
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .issue {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 10px;
    border-radius: var(--r-sm);
    text-align: left;
    color: var(--text-2);
    font-size: var(--u-body);
  }
  .issue:hover {
    background: rgb(var(--fg) / 0.05);
    color: var(--text);
  }
  .issue.on {
    background: rgb(var(--fg) / 0.1);
    color: var(--text);
  }
  .issue img,
  .issue .noimg {
    width: 30px;
    height: 45px;
    object-fit: cover;
    border-radius: var(--r-xs);
    flex: none;
  }
  .iname {
    flex: 1;
  }
  /* The list, and what's picked in it described beside it. */
  .split {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 440px) minmax(0, 1fr);
    gap: 30px;
    margin-top: 16px;
  }
  .split .results,
  .split .issues {
    margin: 0 -10px 0 -10px;
    overflow-y: auto;
  }
  .narrow {
    width: calc(100% - 20px);
    margin: 0 10px 8px;
    background: none;
    border: 0;
    border-bottom: 1px solid var(--line);
    padding: 6px 0;
    font: inherit;
    font-size: var(--u-body);
    color: var(--text);
    outline: none;
    user-select: text;
  }
  .detail {
    overflow-y: auto;
    padding-right: 8px;
    min-width: 0;
  }
  .detail .big {
    width: 140px;
    border-radius: var(--r-sm);
    display: block;
    box-shadow: 0 0 0 1px var(--line);
  }
  .detail h3 {
    margin: 14px 0 4px;
    font-size: var(--u-sub);
    font-weight: 600;
    color: var(--text);
  }
  .detail .meta {
    color: var(--text-2);
    font-size: var(--u-fine);
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .runs {
    margin-top: 10px;
    color: var(--text-2);
    font-size: var(--u-body);
    line-height: 1.55;
  }
  .runs b {
    color: var(--text);
    font-weight: 500;
  }
  .detail p {
    margin-top: 12px;
    color: var(--text-2);
    font-size: 14px;
    line-height: 1.55;
    user-select: text;
  }
  .detail p.from {
    margin-top: 4px;
  }
  .lbl {
    margin-top: 16px;
    color: var(--text-3);
  }
  .strip {
    display: flex;
    gap: 6px;
    margin-top: 8px;
  }
  .strip img {
    width: 52px;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    border-radius: var(--r-xs);
    flex: none;
  }
  /* An edition in another language: tagged, set apart at the end, and quieter. */
  .lang {
    display: inline-block;
    margin-left: 6px;
    padding: 0 8px;
    border: 1px solid rgb(var(--fg) / 0.22);
    border-radius: var(--r-full);
    color: var(--text-2);
    font-size: 12px;
    line-height: 18px;
  }
  .detail .meta .lang {
    margin-left: 0;
  }
  .group {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 16px 10px 6px;
    color: var(--text-3);
  }
  .group::after {
    content: "";
    flex: 1;
    height: 1px;
    background: var(--line);
  }
  .volume.away .vname,
  .volume.away img {
    opacity: 0.6;
  }
  .split .book {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 4px 10px 12px;
    margin-bottom: 6px;
    border-bottom: 1px solid var(--line);
  }
  .iname {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .dim {
    color: var(--text-3);
  }
  /* Each step fills the panel between its title and its buttons. */
  .steps {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    padding: 0 34px 16px;
  }
  .sub {
    color: var(--text-2);
    white-space: nowrap;
    display: flex;
    gap: 14px;
  }
  .sub > span,
  .err {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .search {
    margin-top: 18px;
    display: flex;
    gap: 18px;
    align-items: center;
  }
  .search input {
    flex: 1;
    background: none;
    border: 0;
    border-bottom: 1px solid var(--line);
    font-weight: 400;
    font-size: var(--u-sub);
    padding: 6px 0;
    outline: none;
    user-select: text;
  }
  .results,
  .pairs {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    margin: 16px -10px 0;
    padding: 0 10px;
  }
  .volume {
    width: 100%;
    display: flex;
    gap: 16px;
    padding: 10px;
    border-radius: var(--r-lg);
    text-align: left;
    transition: background var(--quick);
  }
  .volume:hover {
    background: var(--raised);
  }
  .volume.on {
    background: var(--line);
  }
  .volume img,
  .noimg {
    width: 54px;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    border-radius: var(--r-xs);
    background: var(--menu);
    flex: none;
  }
  .info {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  .vname {
    font-size: var(--u-body);
  }
  .meta {
    color: var(--text-2);
    font-size: 12px;
  }
  .deck {
    color: var(--text-3);
    font-size: 12px;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .pair {
    display: grid;
    grid-template-columns: 44px minmax(90px, 160px) 18px 30px 1fr 44px;
    gap: 14px;
    align-items: center;
    padding: 8px 0;
    border-bottom: 1px solid var(--line);
  }
  .local {
    font-size: var(--u-body);
    display: flex;
    flex-direction: column;
  }
  .section {
    color: var(--text-3);
    font-size: 12px;
  }
  .arrow {
    color: var(--text-3);
  }
  .pair img,
  .noimg.small {
    width: 30px;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    border-radius: var(--r-xs);
    background: var(--menu);
  }
  .pair.none img,
  .pair.none .noimg {
    opacity: 0.3;
  }
  select {
    padding: 6px 8px;
  }
  .pair.check select {
    border-color: var(--text-3);
  }
  .state {
    color: var(--text-3);
    display: grid;
    justify-items: end;
  }
  .pair.check .state {
    color: var(--text);
  }
  /* Done: as tall as what it shows, not the full sheet. */
  .result {
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 26px 0 8px;
    text-align: center;
  }
  .both {
    display: flex;
    align-items: center;
    gap: 22px;
  }
  .both figure {
    margin: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }
  .both figcaption {
    color: var(--text-3);
    font-size: 12px;
  }
  .both .cv {
    display: block;
    width: 132px;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    border-radius: var(--r-xs);
    background: var(--track);
    box-shadow: var(--shadow-small);
  }
  .both .to {
    color: var(--text-3);
    margin-bottom: 22px;
  }
  .what {
    margin: 22px 0 0;
    font-size: var(--u-sub);
    font-weight: 500;
  }
  .result .meta {
    margin-top: 6px;
    color: var(--text-3);
    font-size: var(--u-fine);
  }
  .done-strip {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    margin-top: 18px;
  }
  .done-strip .more {
    align-self: center;
    color: var(--text-3);
    font-size: 12px;
  }
  .next {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    margin: 22px 0 0;
    color: var(--text-2);
    font-size: var(--u-body);
  }
  .empty {
    color: var(--text-2);
    padding: 20px 10px;
  }
  .wait {
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--text-3);
  }
  .wait .spin {
    display: grid;
  }
  .busy {
    color: var(--text-2);
    display: grid;
  }
  .busy .spin {
    display: grid;
  }
  .err {
    color: var(--text);
    font-size: var(--u-body);
  }
  .btn:disabled {
    opacity: 0.4;
  }
</style>
