<script lang="ts">
  // Before anything is copied: where each book goes, what was checked, and anything that needs
  // your say (a name that's taken by a different file, a name Windows won't take). Nothing is
  // written until you press Add; then it's a job, done one book at a time (see the activity panel).
  import { api, coverUrl, planCoverUrl, type AddChoices, type AddPlan, type Placement, type SeriesSummary } from "$lib/api";
  import { addTitle, bytes, files } from "$lib/files.svelte";
  import { lib, nav } from "$lib/state.svelte";
  import Icon from "./Icon.svelte";
  import Sheet from "./Sheet.svelte";
  import SeriesPicker from "./SeriesPicker.svelte";

  const review = $derived(files.review);
  let plan = $state<AddPlan | null>(null);
  let error = $state("");
  let busy = $state(false);
  let clashes = $state<AddChoices["clashes"]>({});
  let fixes = $state<number[]>([]);
  let moveOriginals = $state(false);
  // Books chosen to take the place of the older version the series has.
  let replaceOld = $state<number[]>([]);

  let asked = 0;
  $effect(() => {
    const r = files.review;
    const n = ++asked;
    plan = r?.plan ?? null;
    clashes = {};
    fixes = [];
    moveOriginals = false;
    replaceOld = [];
    error = "";
    changing = null;
    picking = null;
    have = {};
    asking.clear();
    if (!r || r.plan) return;
    api
      .planAdd(r.paths, r.target.series, r.target.collection)
      .then((p) => n === asked && (plan = p))
      .catch((e) => n === asked && (error = String(e)));
  });

  const places = $derived(plan?.places ?? []);
  const counted = (s: Placement["status"]) => places.filter((p) => p.status === s);
  const taken = $derived(counted("name-taken"));
  // Books the library has already, each once, with the ones that can be put in place of it.
  const here = $derived.by(() => {
    const seen = new Set<string>();
    return counted("exists").filter((p) => {
      const k = `${p.folder}/${p.fileName}`.toLowerCase();
      return !seen.has(k) && !!seen.add(k);
    });
  });
  const swappable = $derived(here.filter((p) => p.there?.canReplace));
  const swapping = $derived(swappable.filter((p) => clashes[p.index] === "replace"));
  const named = $derived(places.filter((p) => p.problem && p.fixedName && ["add", "new-series", "name-taken"].includes(p.status)));
  const refused = $derived(counted("refused"));
  // New series dropped where no library was picked (on Home): they wait for one.
  const homeless = $derived(counted("no-place").filter((p) => !p.problem));
  // New versions of books the series has under other names, by series.
  const newer = $derived.by(() => {
    const by = new Map<string, Placement[]>();
    for (const p of places) {
      if (!p.replaces || p.status !== "add" || !p.folder || (p.problem && !fixes.includes(p.index))) continue;
      const s = seriesOf({ folder: p.folder, section: p.section });
      by.set(s, [...(by.get(s) ?? []), p]);
    }
    return [...by.entries()].map(([series, books]) => ({ series, books }));
  });
  let allPairs = $state<string[]>([]);
  const PAIRS_SHOWN = 4;
  const setAll = (books: Placement[], on: boolean) => {
    const ids = books.map((b) => b.index);
    replaceOld = on ? [...new Set([...replaceOld, ...ids])] : replaceOld.filter((i) => !ids.includes(i));
  };
  const calls = $derived(taken.length + named.length + refused.length + newer.length + (homeless.length && lib.collections.length ? 1 : 0));
  // What goes in, as things stand.
  const going = $derived(
    places.filter((p) => {
      if (p.problem && !fixes.includes(p.index)) return false;
      if (p.status === "add" || p.status === "new-series") return true;
      if (p.status === "exists") return !!p.there?.canReplace && clashes[p.index] === "replace";
      return p.status === "name-taken" && (clashes[p.index] === "both" || clashes[p.index] === "replace");
    }),
  );
  const needed = $derived(going.reduce((n, p) => n + p.size, 0));
  const drive = $derived(plan?.checks.drive ?? null);
  const roomy = $derived(!drive || drive.free - needed >= (plan?.checks.spare ?? 0));
  const ready = $derived(!!plan && going.length > 0 && roomy && plan.checks.answers && !busy);

  // Every book picked is one the library has: that's said instead, with the way to them.
  const allHere = $derived(here.length > 0 && !calls && places.every((p) => p.status === "exists" || p.status === "not-comic"));
  const one = $derived(here.length === 1);
  const hereIn = $derived([...new Set(here.map((p) => seriesOf({ folder: p.folder!, section: p.section })))]);
  const hereLine = $derived.by(() => {
    if (!here.some((p) => p.there?.canReplace)) return `Nothing to add. ${one ? "This file is" : "These files are"} already in your comics folder.`;
    // A folder of pages is known by its name alone.
    const same = here.some((p) => p.how === "pack") ? (one ? "the same name" : "the same names") : one ? "the same name and size" : "the same names and sizes";
    return `Nothing to add. ${one ? "It's" : "They're"} in ${hereIn.length === 1 ? where(hereIn[0]) : `${hereIn.length} of your series`}, with ${same}.`;
  });
  let hereSeries = $state<number | null>(null);
  $effect(() => {
    const folder = allHere && hereIn.length === 1 ? hereIn[0] : null;
    hereSeries = null;
    if (!folder) return;
    let live = true;
    api
      .seriesAt(folder)
      .then((id) => live && (hereSeries = id))
      .catch(() => {});
    return () => (live = false);
  });
  function goThere() {
    const id = hereSeries;
    close();
    if (id !== null) nav.go({ name: "series", id });
  }

  // "Replace them anyway": which of the books already there the new files take the place of.
  let picking = $state<number[] | null>(null);
  const pickingAll = $derived(!!picking && picking.length === swappable.length);
  const pickedSize = $derived(swappable.reduce((n, p) => n + (picking?.includes(p.index) ? p.size : 0), 0));
  // With the rest of what's going in, when there is more.
  const pickRoom = $derived(!drive || drive.free - pickedSize - going.reduce((n, p) => n + (p.status === "exists" ? 0 : p.size), 0) >= (plan?.checks.spare ?? 0));
  const startPicking = () => (picking = swappable.length === 1 ? [swappable[0].index] : swapping.map((p) => p.index));
  const pick = (i: number) => (picking = picking!.includes(i) ? picking!.filter((x) => x !== i) : [...picking!, i]);
  async function usePicked() {
    if (!picking) return;
    const chosen = picking;
    const next = { ...clashes };
    for (const p of swappable) {
      if (chosen.includes(p.index)) next[p.index] = "replace";
      else delete next[p.index];
    }
    clashes = next;
    if (allHere) await add();
    // Stays open to say what went wrong.
    if (!error) picking = null;
  }

  // One line per destination folder, with covers made from the files themselves.
  const groups = $derived.by(() => {
    const by = new Map<string, { folder: string; books: Placement[]; isNew: boolean; section: string | null }>();
    for (const p of places) {
      if (!p.folder || !["add", "new-series"].includes(p.status)) continue;
      const g = by.get(p.folder) ?? { folder: p.folder, books: [], isNew: p.status === "new-series", section: p.section };
      g.books.push(p);
      by.set(p.folder, g);
    }
    return [...by.values()];
  });
  // Each group is shown as its shelf: the last few books the series has already, then the new ones.
  const OLD = 4;
  const NEW_SHOWN = 6;
  // The format a subfolder is named for (see editions::named_folder).
  const FOLDER_KINDS: Record<string, string> = {
    chapters: "chapter",
    issues: "issue",
    volumes: "volume",
    tpb: "volume",
    tpbs: "volume",
    trades: "volume",
    omnibus: "omnibus",
    omnibuses: "omnibus",
    annuals: "annual",
    specials: "special",
    "one-shots": "special",
    "one shots": "special",
  };
  let have = $state<Record<string, { count: number; ids: number[]; library: string }>>({});
  const asking = new Set<string>();
  $effect(() => {
    for (const g of groups) {
      if (g.isNew || asking.has(g.folder)) continue;
      const folder = g.folder;
      const section = g.section?.toLowerCase();
      asking.add(folder);
      api
        .seriesAt(folder)
        .then((id) => (id ? api.series(id) : null))
        .then((v) => {
          if (!v) return;
          // Going into its Issues (say): the issues it has, not every book.
          const kind = section ? FOLDER_KINDS[section] : undefined;
          const tab = section ? (v.editions.find((e) => e.kind === `folder:${section}`) ?? v.editions.find((e) => e.format === kind)) : undefined;
          const kept = tab?.sections.flatMap((x) => x.comics);
          const books = kept?.length ? kept : v.sections.flatMap((x) => x.comics);
          have[folder] = { count: books.length, ids: books.slice(-OLD).map((b) => b.id), library: v.collectionName };
        })
        .catch(() => {});
    }
  });
  const total = $derived(places.filter((p) => !["not-comic", "refused"].includes(p.status)).length);
  const from = $derived.by(() => {
    const o = review?.paths[0] ?? "";
    const parts = o.split(/[\\/]/).filter(Boolean);
    return review && review.paths.length > 1 ? `${parts.slice(-2, -1)[0] ?? ""}` : parts.slice(-2).join(" › ");
  });
  const nameOf = (folder: string) => folder.split("/").pop() ?? folder;
  // The series a group goes into, without the subfolder ("Indie/Saga" for "Indie/Saga/Issues").
  const seriesOf = (g: { folder: string; section: string | null }) => (g.section ? g.folder.slice(0, -(g.section.length + 1)) : g.folder);
  const where = (folder: string) => folder.split("/").join(" › ");

  function close() {
    files.review = null;
  }
  async function add() {
    if (!plan || !review || !ready) return;
    busy = true;
    error = "";
    try {
      // Named for where they really go: the review's target can be a series some of them left.
      await api.queueAdd(plan.id, { clashes, fixes, moveOriginals, replaceOld }, addTitle(going.length, going.map((p) => p.folder ?? "")));
      close();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  // "Change": send a group's books, or one book, to another series or a new one, in any library.
  let changing = $state<{ indices: number[]; title: string; folder: string } | null>(null);
  let pickLibrary = $state<number | null>(null);
  let pickSeries = $state<SeriesSummary | null>(null);
  let pickName = $state<string | null>(null);
  let opened = $state<string[]>([]);
  function startChange(indices: number[], title: string, folder: string) {
    const top = folder.split("/")[0];
    pickLibrary = lib.collections.find((c) => c.name === top)?.id ?? review?.target.collection ?? lib.collections[0]?.id ?? null;
    pickSeries = null;
    pickName = null;
    changing = { indices, title, folder };
  }
  const pickTarget = $derived(pickSeries?.name ?? pickName ?? "");
  async function applyChange() {
    if (!plan || !review || !changing || !pickTarget) return;
    try {
      plan = await api.planAdd(review.paths, review.target.series, pickLibrary, null, plan.id, {
        indices: changing.indices,
        series: pickSeries?.id ?? null,
        name: pickSeries ? null : pickName,
      });
      changing = null;
    } catch (e) {
      error = String(e);
    }
  }

  // Each of them into the library picked, in the series its name suggests (made if it isn't there).
  async function placeHomeless(library: number) {
    if (!plan || !review) return;
    try {
      plan = await api.planAdd(review.paths, review.target.series, library, null, plan.id, {
        indices: homeless.map((p) => p.index),
        series: null,
        name: null,
      });
    } catch (e) {
      error = String(e);
    }
  }

  function onkey(e: KeyboardEvent) {
    if (!review) return;
    if (e.key === "Escape") {
      e.stopPropagation();
      if (changing) changing = null;
      else if (picking) picking = null;
      else close();
    }
  }
</script>

<svelte:window onkeydowncapture={onkey} />

{#snippet shelf(books: Placement[], choose: boolean)}
  <div class="shelf">
    {#each books as p (p.index)}
      {@const on = !!picking?.includes(p.index)}
      {@const name = p.there?.label ?? p.fileName}
      {#snippet art()}
        <span class="art">
          <img
            src={p.there?.id ? coverUrl(p.there.id) : planCoverUrl(plan!.id, p.index)}
            alt=""
            loading="lazy"
            onerror={(e) => ((e.currentTarget as HTMLElement).style.visibility = "hidden")}
          />
        </span>
      {/snippet}
      {#if choose}
        <button class="bk check" class:on role="checkbox" aria-checked={on} aria-label={name} title={p.fileName} onclick={() => pick(p.index)}>
          {@render art()}
          <span class="lb"><i>{#if on}<Icon name="check" size={12} />{/if}</i><span>{name}</span></span>
        </button>
      {:else}
        <div class="bk" title={p.fileName}>
          {@render art()}
          <span class="lb"><Icon name="check" size={12} /><span>{name}</span></span>
        </div>
      {/if}
    {/each}
  </div>
{/snippet}

{#if review && plan && allHere}
  <Sheet label="Adding comics" caption="Adding" title={one ? "You already have this book" : `You already have these ${here.length} books`} sub={hereLine} onclose={close}>
    <div class="body">
      {@render shelf(here, false)}
      {#if counted("not-comic").length}
        <div class="quiet"><span>Not comics, left out · {counted("not-comic").length}</span><span>{counted("not-comic")[0].fileName}</span></div>
      {/if}
    </div>
    {#snippet foot()}
      {#if swappable.length}<button class="link" onclick={startPicking}>{one ? "Replace it anyway" : "Replace them anyway"}</button>{/if}
      <span class="grow"></span>
      {#if hereSeries !== null}
        <button class="link" onclick={close}>Close</button>
        <button class="pill" onclick={goThere}>Go to {nameOf(hereIn[0])}</button>
      {:else}
        <button class="pill" onclick={close}>Close</button>
      {/if}
    {/snippet}
  </Sheet>
{:else if review}
  <Sheet label="Adding comics" caption="Adding" title={plan ? `${total} ${total === 1 ? "book" : "books"}` : "Looking…"} sub="{from ? `From ${from} · ` : ""}into {review.target.title}" size="large" onclose={close}>
    <div class="body">
      {#if !plan}
        <p class="fine">{error || "Looking through what you picked…"}</p>
      {:else}
        {#if drive && roomy && plan.checks.answers && plan.checks.sameDrive && !named.length}
          <div class="ok" aria-label="Checked">
            <span><Icon name="check" size={12} />Room on {drive.letter} (needs {bytes(needed)}, {bytes(drive.free)} free)</span>
            <span><Icon name="check" size={12} />{drive.letter} is answering</span>
            <span><Icon name="check" size={12} />Same drive as last time</span>
          </div>
        {:else}
        <h4>Checked</h4>
        <div class="checks">
          {#if drive}
            <div class="ck" class:no={!roomy}>
              <span class="i"><Icon name={roomy ? "check" : "alert"} size={13} /></span>
              <div>
                {roomy ? `Room on ${drive.letter}` : `Not enough room on ${drive.letter}`}
                <div class="d">Needs {bytes(needed)}, and {bytes(drive.free)} is free. {bytes(plan.checks.spare)} is always left spare.</div>
              </div>
            </div>
          {/if}
          <div class="ck" class:no={!plan.checks.answers}>
            <span class="i"><Icon name={plan.checks.answers ? "check" : "alert"} size={13} /></span>
            <div>
              {plan.checks.answers ? `${drive?.letter ?? "The drive"} is answering` : "The drive with your comics isn't answering"}
              <div class="d">
                {#if !plan.checks.answers}Plug it in or wake it, then try again.
                {:else if plan.checks.sameDrive}{drive?.label || "Your drive"}, the same drive your library was on last time.
                {:else}This isn't the drive your library was on last time. Check your comics folder in Settings.{/if}
              </div>
            </div>
          </div>
          {#if named.length}
            <div class="ck no">
              <span class="i"><Icon name="alert" size={13} /></span>
              <div>
                {named.length} {named.length === 1 ? "name" : "names"} Windows won't take
                <div class="d">Fix {named.length === 1 ? "it" : "them"} below, or {named.length === 1 ? "that book is" : "those books are"} left out.</div>
              </div>
            </div>
          {/if}
        </div>
        {/if}

        {#if calls}
          <h4><Icon name="alert" size={14} />Needs your call · {calls}</h4>
          {#if homeless.length && lib.collections.length}
            <div class="call" aria-label="Pick a library for the new series">
              <div class="t">{homeless.length} {homeless.length === 1 ? "book starts a new series" : "books start new series"}</div>
              <div class="d">
                {#if homeless.length === 1}
                  Pick the library it goes in. It gets a folder named after its series, or joins a series of that name if the library has one.
                {:else}
                  Pick the library they go in. Each gets a folder named after its series, or joins a series of that name if the library has one.
                {/if}
                Use Change after to pick something else.
              </div>
              <div class="libs">
                {#each lib.collections as c (c.id)}
                  <button onclick={() => placeHomeless(c.id)}>{c.name}</button>
                {/each}
              </div>
            </div>
          {/if}
          {#each refused as p (p.index)}
            <div class="call">
              <div class="t">{p.fileName}</div>
              <div class="d">{p.problem}</div>
            </div>
          {/each}
          {#each newer as g (g.series)}
            {@const on = g.books.filter((b) => replaceOld.includes(b.index)).length}
            <div class="call" aria-label="New versions in {nameOf(g.series)}">
              <div class="t">
                {g.books.length === 1 ? `A new version of a book in ${nameOf(g.series)}` : `${g.books.length} new versions of books in ${nameOf(g.series)}`}
              </div>
              <div class="d">
                {g.books.length === 1 ? "It has the same number as a book you have under another name." : "They have the same numbers as books you have under other names."}
                Replace and the old {g.books.length === 1 ? "file goes" : "files go"} to the Recycle Bin, and where you are, read marks, ratings and details move to the new {g.books.length === 1 ? "one" : "ones"}.
              </div>
              <div class="pairs">
                {#each allPairs.includes(g.series) ? g.books : g.books.slice(0, PAIRS_SHOWN) as b (b.index)}
                  {@const r = replaceOld.includes(b.index)}
                  <button class="pair check" class:on={r} role="checkbox" aria-checked={r} onclick={() => setAll([b], !r)}>
                    <i>{#if r}<Icon name="check" size={12} />{/if}</i>
                    <span class="was" class:gone={r} title={b.replaces!.fileName}>{b.replaces!.fileName}</span>
                    <Icon name="arrowRight" size={12} />
                    <span class="now" title={b.fileName}>{b.fileName}</span>
                  </button>
                {/each}
                {#if g.books.length > PAIRS_SHOWN && !allPairs.includes(g.series)}
                  <button class="link more-pairs" onclick={() => (allPairs = [...allPairs, g.series])}>Show all {g.books.length}</button>
                {/if}
              </div>
              <div class="seg" role="radiogroup" aria-label="Replace the older versions in {nameOf(g.series)}">
                <button class:on={on === 0} role="radio" aria-checked={on === 0} title="The new ones come in beside the ones you have" onclick={() => setAll(g.books, false)}>Keep both</button>
                <button class:on={on === g.books.length} role="radio" aria-checked={on === g.books.length} onclick={() => setAll(g.books, true)}>
                  {g.books.length === 1 ? "Replace the old one" : "Replace the old ones"}
                </button>
              </div>
            </div>
          {/each}
          {#each taken as p (p.index)}
            <div class="call">
              <div class="t">{p.fileName}</div>
              <div class="d">
                A different file with this name is already in {where(p.folder ?? "")}{p.thereSize ? ` (${bytes(p.thereSize)} there, ${bytes(p.size)} here)` : ""}.
              </div>
              <div class="seg" role="radiogroup" aria-label="What to do with {p.fileName}">
                {#each [["skip", "Skip it"], ["both", "Keep both"], ["replace", "Replace mine"]] as [k, label] (k)}
                  <button
                    class:on={(clashes[p.index] ?? "skip") === k}
                    role="radio"
                    aria-checked={(clashes[p.index] ?? "skip") === k}
                    title={k === "replace" ? "Yours goes to the Recycle Bin, once the new one is in and checked" : k === "both" ? "The new one comes in under a new name; yours stays as it is" : ""}
                    onclick={() => (clashes[p.index] = k as "skip")}>{label}</button
                  >
                {/each}
              </div>
            </div>
          {/each}
          {#each named as p (p.index)}
            <div class="call row">
              <div>
                <div class="t">{p.fileName}</div>
                <div class="d">Its name {p.problem}. The copy can be added as <b>{p.fixedName}</b>; the original keeps its name.</div>
              </div>
              <button class="link" onclick={() => (fixes = fixes.includes(p.index) ? fixes.filter((x) => x !== p.index) : [...fixes, p.index])}>
                {fixes.includes(p.index) ? "Leave it out" : "Add it like that"}
              </button>
            </div>
          {/each}
        {/if}

        {#each groups as g (g.folder)}
          {@const h = have[g.folder]}
          <div class="group">
            <div class="top">
              <span class="name">{nameOf(seriesOf(g))}</span>
              {#if g.isNew}<span class="tag">New series</span>{/if}
              <span class="where">
                {#if g.isNew}A new folder: {where(g.folder)}
                {:else if h}{h.library} · {#if g.section}<b class="sec" title="Its {g.section.toLowerCase()} are kept in this folder">{g.section}</b>{" · "}{/if}{h.count} {h.count === 1 ? "book" : "books"} there now
                {:else}{where(g.folder)}{/if}
              </span>
              <span class="right">
                <button
                  class="n"
                  aria-expanded={opened.includes(g.folder)}
                  title="Show each book, to send one somewhere else"
                  onclick={() => (opened = opened.includes(g.folder) ? opened.filter((f) => f !== g.folder) : [...opened, g.folder])}
                >
                  {g.books.length} {g.books.length === 1 ? "book" : "books"}<span class="chev" class:up={opened.includes(g.folder)}>▾</span>
                </button>
                <button class="change" title="Send {g.books.length === 1 ? 'it' : 'them'} to another series or library" onclick={() => startChange(g.books.map((b) => b.index), `${g.books.length} ${g.books.length === 1 ? "book" : "books"}`, g.folder)}><Icon name="move" size={13} />Change</button>
              </span>
            </div>
            <div class="line" title={g.isNew ? "" : "The books you have, then the new ones"}>
              {#if g.isNew}
                <span class="slots" aria-hidden="true"><i></i><i></i></span>
              {:else if h}
                {#if h.count > h.ids.length}<span class="more">{h.count - h.ids.length} more</span>{/if}
                <span class="old" aria-hidden="true">
                  {#each h.ids as id (id)}<img src={coverUrl(id)} alt="" loading="lazy" />{/each}
                </span>
              {/if}
              <span class="new">
                {#each g.books.slice(0, NEW_SHOWN) as b (b.index)}
                  {@const swap = replaceOld.includes(b.index)}
                  <span class="cov" title={swap ? `${b.fileName}, in place of ${b.replaces?.fileName}` : b.fileName}>
                    <img src={planCoverUrl(plan.id, b.index)} alt="" onerror={(e) => ((e.currentTarget as HTMLElement).style.visibility = "hidden")} />
                    <i aria-hidden="true" class:swap>{#if swap}<Icon name="undo" size={10} />{:else}+{/if}</i>
                  </span>
                {/each}
                {#if g.books.length > NEW_SHOWN}<span class="more">+{g.books.length - NEW_SHOWN} more</span>{/if}
              </span>
            </div>
            {#if opened.includes(g.folder)}
              <div class="books">
                {#each g.books as b (b.index)}
                  <div class="book">
                    <span class="cov small"><img src={planCoverUrl(plan.id, b.index)} alt="" onerror={(e) => ((e.currentTarget as HTMLElement).style.visibility = "hidden")} /></span>
                    <span class="bn">{b.fileName}</span>
                    <span class="bs">{bytes(b.size)}</span>
                    <button class="link change-one" title="Send this one to another series or library" onclick={() => startChange([b.index], b.fileName, g.folder)}><Icon name="move" size={12} />Change</button>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        {/each}

        {#if counted("exists").length}
          <div class="quiet">
            <span>
              {#if swapping.length}Already there · {counted("exists").length}, {swapping.length} to be replaced{:else}Already there, left out · {counted("exists").length}{/if}
              {#if swappable.length}<button class="link again" onclick={startPicking}>{swapping.length ? "Change" : swappable.length === 1 ? "Replace it anyway" : "Replace them anyway"}</button>{/if}
            </span>
            <span>{counted("exists")[0].fileName}{counted("exists").length > 1 ? "…" : ""}</span>
          </div>
        {/if}
        {#if counted("not-comic").length}
          <div class="quiet"><span>Not comics, left out · {counted("not-comic").length}</span><span>{counted("not-comic")[0].fileName}</span></div>
        {/if}
        {#if counted("no-place").length > (lib.collections.length ? homeless.length : 0)}
          <div class="quiet"><span>No folder could be made for these, left out · {counted("no-place").length - (lib.collections.length ? homeless.length : 0)}</span></div>
        {/if}
      {/if}
      {#if error && plan}<p class="err"><Icon name="alert" size={14} />{error}</p>{/if}
    </div>
    {#snippet foot()}
      <button class="check" class:on={moveOriginals} role="checkbox" aria-checked={moveOriginals} onclick={() => (moveOriginals = !moveOriginals)}>
        <i>{#if moveOriginals}<Icon name="check" size={12} />{/if}</i>Move the originals to the Recycle Bin after
      </button>
      <span class="grow"></span>
      <button class="link" onclick={close}>Cancel</button>
      <button class="pill" disabled={!ready} onclick={add}><Icon name="plus" size={15} />Add{going.length ? ` ${going.length}` : ""}</button>
    {/snippet}
  </Sheet>
  {#if changing}
    <Sheet label="Send {changing.title}" caption="Send to" title={changing.title} long sub="Now going to {where(changing.folder)}. Pick another series, or type a name for a new one." closeTitle="Back" onclose={() => (changing = null)}>
      <SeriesPicker bind:libraryId={pickLibrary} bind:picked={pickSeries} bind:newName={pickName} home={lib.collections.find((c) => c.name === changing!.folder.split("/")[0])?.id ?? null} />
      {#snippet foot()}
        <span class="grow"></span>
        <button class="link" onclick={() => (changing = null)}>Cancel</button>
        <button class="pill" disabled={!pickTarget} onclick={applyChange}><Icon name="move" size={15} />{pickTarget ? `Send to ${pickTarget}` : "Send"}</button>
      {/snippet}
    </Sheet>
  {/if}
{/if}
{#if review && plan && picking}
  {@const single = swappable.length === 1}
  <Sheet
    label="Replace books"
    caption="Replacing"
    title={single ? "Replace this book?" : "Replace which ones?"}
    sub="Your old {single ? 'file goes' : 'files go'} to the Recycle Bin once the new {single ? 'one is' : 'ones are'} in and checked. Your place, ratings and details stay."
    closeTitle="Back"
    onclose={() => (picking = null)}
  >
    <div class="body">
      {@render shelf(swappable, !single)}
      {#if !pickRoom}<p class="err"><Icon name="alert" size={14} />Not enough room on {drive?.letter} for {picking.length === 1 ? "it" : "these"}.</p>{/if}
      {#if !plan.checks.answers}<p class="err"><Icon name="alert" size={14} />The drive with your comics isn't answering.</p>{/if}
      {#if error}<p class="err"><Icon name="alert" size={14} />{error}</p>{/if}
    </div>
    {#snippet foot()}
      {#if !single}<button class="link" onclick={() => (picking = pickingAll ? [] : swappable.map((p) => p.index))}>{pickingAll ? "Pick none" : "Pick all"}</button>{/if}
      <span class="grow"></span>
      <button class="link" onclick={() => (picking = null)}>Back</button>
      <button class="pill" disabled={busy || !pickRoom || !plan?.checks.answers || (!picking?.length && !swapping.length)} onclick={usePicked}>
        {picking?.length || !swapping.length ? `Replace${single || !picking?.length ? "" : ` ${picking.length}`}` : "Replace none"}
      </button>
    {/snippet}
  </Sheet>
{/if}

<style>
  .body {
    overflow: auto;
    padding: 6px 34px 14px;
    border-top: 1px solid var(--line);
  }
  h4 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 20px 0 10px;
    color: var(--text-3);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .checks {
    display: grid;
    gap: 8px;
  }
  .ck {
    display: grid;
    grid-template-columns: 22px 1fr;
    gap: 10px;
    align-items: start;
    color: var(--text);
    font-size: 14px;
  }
  .ck .i {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: rgb(var(--fg) / 0.08);
  }
  .ck.no .i {
    background: var(--print);
    color: var(--ink);
  }
  .d {
    margin-top: 2px;
    color: var(--text-3);
    font-size: 12px;
    line-height: 1.5;
  }
  .d b {
    color: var(--text-2);
    font-weight: 500;
  }
  .call {
    margin-top: 8px;
    padding: 12px 14px;
    border-left: 3px solid var(--print);
    background: rgb(var(--fg) / 0.04);
  }
  .call.row {
    display: flex;
    align-items: start;
    justify-content: space-between;
    gap: 14px;
  }
  .call .t {
    color: var(--text);
    font-size: 14px;
  }
  .pairs {
    display: grid;
    gap: 2px;
    margin-top: 10px;
  }
  .pair {
    min-width: 0;
    padding: 3px 0;
    text-align: left;
  }
  .pair .was,
  .pair .now {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 44%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pair .was {
    color: var(--text-3);
  }
  .pair .was.gone {
    text-decoration: line-through;
  }
  .pair .now {
    color: var(--text);
  }
  .more-pairs {
    justify-self: start;
    margin-top: 4px;
    font-size: var(--u-fine);
  }
  .seg {
    display: inline-flex;
    margin-top: 10px;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: var(--r-full);
  }
  .seg button {
    padding: 6px 14px;
    color: var(--text-2);
    font-size: var(--u-body);
  }
  .seg button + button {
    border-left: 1px solid var(--line);
  }
  .libs {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 10px;
  }
  .libs button {
    padding: 6px 14px;
    border: 1px solid rgb(var(--fg) / 0.22);
    border-radius: var(--r-full);
    color: var(--text);
    font-size: var(--u-body);
  }
  .libs button:hover {
    border-color: var(--text);
    background: rgb(var(--fg) / 0.06);
    color: var(--text);
  }
  .seg button.on {
    background: var(--text);
    color: var(--bg);
  }
  /* Everything checked and fine: one quiet line, not a section. */
  .ok {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 20px;
    padding: 14px 0 2px;
    color: var(--text-3);
    font-size: var(--u-fine);
  }
  .ok span {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  /* A shelf per series: its name, the last books it has (faded), a line, then the new ones. */
  .group {
    padding: 20px 0 18px;
    border-bottom: 1px solid var(--line);
  }
  .group:last-of-type {
    border-bottom: 0;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 14px;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    color: var(--text);
    font: 400 var(--t-sec)/1 var(--display);
    letter-spacing: 0.03em;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .where {
    flex: none;
    color: var(--text-3);
    font-size: var(--u-fine);
    white-space: nowrap;
  }
  .sec {
    color: var(--text-2);
    font-weight: 500;
  }
  .right {
    display: flex;
    flex: none;
    align-items: center;
    gap: 14px;
    margin-left: auto;
  }
  .n {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text-2);
    font-size: var(--u-fine);
  }
  .n:hover {
    color: var(--text);
  }
  .chev {
    display: inline-block;
    font-size: 12px;
    transition: transform var(--quick) var(--ease);
  }
  .chev.up {
    transform: rotate(180deg);
  }
  .line {
    display: flex;
    align-items: flex-end;
    gap: 10px;
    overflow: hidden;
  }
  .old {
    display: flex;
    align-items: flex-end;
    gap: 8px;
    opacity: 0.34;
    filter: grayscale(0.6);
  }
  .old img,
  .slots i {
    display: block;
    width: 58px;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    background: var(--track);
  }
  .slots {
    display: flex;
    gap: 8px;
  }
  .slots i {
    border: 1.5px dashed rgb(var(--fg) / 0.22);
    background: none;
  }
  .new {
    display: flex;
    align-items: flex-end;
    gap: 10px;
    margin-left: 4px;
    padding-left: 14px;
    border-left: 2px solid var(--print);
  }
  .cov {
    position: relative;
    display: block;
    flex: none;
    width: 78px;
    aspect-ratio: 2 / 3;
    overflow: hidden;
    background: var(--track);
    box-shadow: var(--shadow-small);
  }
  .cov img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    animation: cover-in var(--normal) var(--ease);
  }
  .cov i {
    position: absolute;
    top: 4px;
    right: 4px;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border: 2px solid var(--ink);
    border-radius: 50%;
    background: var(--print);
    color: var(--ink);
    font-size: 12px;
    font-style: normal;
    font-weight: 600;
    line-height: 1;
  }
  .more {
    align-self: center;
    color: var(--text-3);
    font-size: 12px;
    white-space: nowrap;
  }
  .tag {
    flex: none;
    padding: 1px 7px;
    background: var(--print);
    color: var(--ink);
    font-size: var(--u-fine);
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  /* Where a group goes can be changed: a quiet outline, so it reads as a button. */
  .change {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 12px;
    border: 1px solid rgb(var(--fg) / 0.22);
    border-radius: var(--r-full);
    color: var(--text);
    font-size: var(--u-fine);
    transition: border-color var(--normal), background var(--normal);
  }
  .change:hover {
    border-color: var(--text);
    background: rgb(var(--fg) / 0.06);
  }
  .change-one {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .books {
    display: grid;
    margin-top: 12px;
  }
  .book {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 5px 0;
    font-size: var(--u-body);
  }
  .book + .book {
    border-top: 1px solid var(--line);
  }
  .cov.small {
    width: 22px;
    box-shadow: none;
  }
  .bn {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text-2);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .bs {
    color: var(--text-3);
    font-size: 12px;
  }
  .quiet {
    display: flex;
    justify-content: space-between;
    gap: 14px;
    padding: 10px 0 0;
    color: var(--text-3);
    font-size: var(--u-fine);
  }
  .again {
    margin-left: 10px;
    color: var(--text);
  }
  /* The books you have already, six across. */
  .shelf {
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: 18px 14px;
    padding: 14px 0 6px;
  }
  .bk,
  .bk.check {
    display: block;
    min-width: 0;
    text-align: left;
  }
  .art {
    display: block;
    aspect-ratio: 2 / 3;
    overflow: hidden;
    background: var(--track);
    box-shadow: var(--shadow-small);
  }
  .art img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    transition: opacity var(--quick);
  }
  .bk.check:not(.on) img {
    opacity: 0.4;
  }
  .bk.check:not(.on):hover img {
    opacity: 0.7;
  }
  .lb {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 8px;
    color: var(--text-2);
    font-size: var(--u-fine);
  }
  .lb > :global(:first-child) {
    flex: none;
  }
  .lb span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .on .lb {
    color: var(--text);
  }
  .err {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 14px 0 0;
    color: var(--text-2);
    font-size: var(--u-body);
  }
  .check {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--text-2);
    font-size: var(--u-body);
  }
  .check i {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border: 1.5px solid var(--text-3);
    border-radius: var(--r-sm);
  }
  .check.on i {
    border-color: var(--text);
    background: var(--text);
    color: var(--bg);
  }
</style>
