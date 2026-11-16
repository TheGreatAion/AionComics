<script lang="ts">
  // Before anything is copied: where each book goes, what was checked, and anything that needs
  // your say (a name that's taken by a different file, a name Windows won't take). Nothing is
  // written until you press Add; then it's a job, done one book at a time (see the activity panel).
  import { api, planCoverUrl, type AddChoices, type AddPlan, type Placement, type SeriesSummary } from "$lib/api";
  import { bytes, files } from "$lib/files.svelte";
  import { lib } from "$lib/state.svelte";
  import Icon from "./Icon.svelte";

  const review = $derived(files.review);
  let plan = $state<AddPlan | null>(null);
  let error = $state("");
  let busy = $state(false);
  let clashes = $state<AddChoices["clashes"]>({});
  let fixes = $state<number[]>([]);
  let moveOriginals = $state(false);

  let asked = 0;
  $effect(() => {
    const r = files.review;
    const n = ++asked;
    plan = r?.plan ?? null;
    clashes = {};
    fixes = [];
    moveOriginals = false;
    error = "";
    changing = null;
    if (!r || r.plan) return;
    api
      .planAdd(r.paths, r.target.series, r.target.collection)
      .then((p) => n === asked && (plan = p))
      .catch((e) => n === asked && (error = String(e)));
  });

  const places = $derived(plan?.places ?? []);
  const counted = (s: Placement["status"]) => places.filter((p) => p.status === s);
  const taken = $derived(counted("name-taken"));
  const named = $derived(places.filter((p) => p.problem && p.fixedName && ["add", "new-series", "name-taken"].includes(p.status)));
  const refused = $derived(counted("refused"));
  // What goes in, as things stand.
  const going = $derived(
    places.filter((p) => {
      if (p.problem && !fixes.includes(p.index)) return false;
      if (p.status === "add" || p.status === "new-series") return true;
      return p.status === "name-taken" && (clashes[p.index] === "both" || clashes[p.index] === "replace");
    }),
  );
  const needed = $derived(going.reduce((n, p) => n + p.size, 0));
  const drive = $derived(plan?.checks.drive ?? null);
  const roomy = $derived(!drive || drive.free - needed >= (plan?.checks.spare ?? 0));
  const ready = $derived(!!plan && going.length > 0 && roomy && plan.checks.answers && !busy);

  // One line per destination folder, with covers made from the files themselves.
  const groups = $derived.by(() => {
    const by = new Map<string, { folder: string; books: Placement[]; isNew: boolean }>();
    for (const p of places) {
      if (!p.folder || !["add", "new-series"].includes(p.status)) continue;
      const g = by.get(p.folder) ?? { folder: p.folder, books: [], isNew: p.status === "new-series" };
      g.books.push(p);
      by.set(p.folder, g);
    }
    return [...by.values()];
  });
  const total = $derived(places.filter((p) => !["not-comic", "refused"].includes(p.status)).length);
  const from = $derived.by(() => {
    const o = review?.paths[0] ?? "";
    const parts = o.split(/[\\/]/).filter(Boolean);
    return review && review.paths.length > 1 ? `${parts.slice(-2, -1)[0] ?? ""}` : parts.slice(-2).join(" › ");
  });
  const nameOf = (folder: string) => folder.split("/").pop() ?? folder;
  const where = (folder: string) => folder.split("/").join(" › ");

  function close() {
    files.review = null;
  }
  async function add() {
    if (!plan || !review || !ready) return;
    busy = true;
    error = "";
    try {
      await api.queueAdd(plan.id, { clashes, fixes, moveOriginals }, `${going.length} to ${review.target.title}`);
      close();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  // "Change": send a group's books to another series, existing or new.
  let changing = $state<string | null>(null);
  let changeTo = $state("");
  let library = $state<SeriesSummary[]>([]);
  const libraryId = $derived.by(() => {
    if (review?.target.collection) return review.target.collection;
    const top = (changing ?? groups[0]?.folder ?? "").split("/")[0];
    return lib.collections.find((c) => c.name === top)?.id ?? null;
  });
  async function startChange(folder: string) {
    changing = folder;
    changeTo = nameOf(folder);
    library = libraryId ? (await api.collection(libraryId)).series : [];
  }
  const matches = $derived(
    changeTo.trim().length < 1 ? [] : library.filter((s) => s.name.toLowerCase().includes(changeTo.trim().toLowerCase())).slice(0, 6),
  );
  async function changeGroup(series: SeriesSummary | null) {
    if (!plan || !review || !changing) return;
    const indices = groups.find((g) => g.folder === changing)?.books.map((b) => b.index) ?? [];
    try {
      plan = await api.planAdd(review.paths, review.target.series, libraryId, null, plan.id, {
        indices,
        series: series?.id ?? null,
        name: series ? null : changeTo.trim(),
      });
      changing = null;
    } catch (e) {
      error = String(e);
    }
  }

  function onkey(e: KeyboardEvent) {
    if (!review) return;
    if (e.key === "Escape") {
      e.stopPropagation();
      if (changing) changing = null;
      else close();
    }
  }
  function focus(el: HTMLElement) {
    (el as HTMLInputElement).select?.();
    el.focus();
  }
</script>

<svelte:window onkeydowncapture={onkey} />

{#if review}
  <div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && close()}>
    <div class="sheet" role="dialog" aria-modal="true" aria-label="Adding comics">
      <div class="caption">Adding</div>
      <button class="ico x" title="Close (Esc)" aria-label="Close" onclick={close}><Icon name="close" size={16} /></button>
      <div class="head">
        <h2>{plan ? `${total} ${total === 1 ? "book" : "books"}` : "Looking…"}</h2>
        <p class="fine">{from ? `From ${from} · ` : ""}into {review.target.title}</p>
      </div>
      <div class="body">
        {#if !plan}
          <p class="fine">{error || "Looking through what you picked…"}</p>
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

          {#if taken.length || named.length || refused.length}
            <h4><Icon name="alert" size={14} />Needs your call · {taken.length + named.length + refused.length}</h4>
            {#each refused as p (p.index)}
              <div class="call">
                <div class="t">{p.fileName}</div>
                <div class="d">{p.problem}</div>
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

          {#if groups.length}<h4>Where they go</h4>{/if}
          {#each groups as g (g.folder)}
            <div class="group">
              <div>
                <div class="name">{nameOf(g.folder)}{#if g.isNew}<span class="tag">New series</span>{/if}</div>
                <div class="where">{g.isNew ? `A new folder: ${where(g.folder)}` : where(g.folder)}</div>
              </div>
              <div class="right">
                <span class="n">{g.books.length} {g.books.length === 1 ? "book" : "books"}</span>
                {#if changing !== g.folder}<button class="link" onclick={() => startChange(g.folder)}>Change</button>{/if}
              </div>
              {#if changing === g.folder}
                <div class="change">
                  <input bind:value={changeTo} use:focus spellcheck="false" placeholder="A series, or a new name" onkeydown={(e) => e.key === "Enter" && changeGroup(matches.find((m) => m.name.toLowerCase() === changeTo.trim().toLowerCase()) ?? null)} />
                  <div class="opts">
                    {#each matches as s (s.id)}
                      <button class="opt" onclick={() => changeGroup(s)}>{s.name}<span>{s.count} {s.count === 1 ? "book" : "books"}</span></button>
                    {/each}
                    {#if changeTo.trim() && !matches.some((m) => m.name.toLowerCase() === changeTo.trim().toLowerCase())}
                      <button class="opt" onclick={() => changeGroup(null)}><Icon name="plus" size={13} />New series called "{changeTo.trim()}"</button>
                    {/if}
                  </div>
                </div>
              {/if}
              <div class="covers">
                {#each g.books.slice(0, 10) as b (b.index)}
                  <span class="cov" title={b.fileName}>
                    <img src={planCoverUrl(plan.id, b.index)} alt="" onerror={(e) => ((e.currentTarget as HTMLElement).style.visibility = "hidden")} />
                  </span>
                {/each}
                {#if g.books.length > 10}<span class="more">+{g.books.length - 10}</span>{/if}
              </div>
            </div>
          {/each}

          {#if counted("exists").length}
            <div class="quiet"><span>Already there, left out · {counted("exists").length}</span><span>{counted("exists")[0].fileName}{counted("exists").length > 1 ? "…" : ""}</span></div>
          {/if}
          {#if counted("not-comic").length}
            <div class="quiet"><span>Not comics, left out · {counted("not-comic").length}</span><span>{counted("not-comic")[0].fileName}</span></div>
          {/if}
          {#if counted("no-place").length}
            <div class="quiet"><span>Open a library first to add new series · {counted("no-place").length}</span></div>
          {/if}
        {/if}
        {#if error && plan}<p class="err"><Icon name="alert" size={14} />{error}</p>{/if}
      </div>
      <div class="foot">
        <button class="check" class:on={moveOriginals} role="checkbox" aria-checked={moveOriginals} onclick={() => (moveOriginals = !moveOriginals)}>
          <i>{#if moveOriginals}<Icon name="check" size={12} />{/if}</i>Move the originals to the Recycle Bin after
        </button>
        <span class="grow"></span>
        <button class="link" onclick={close}>Cancel</button>
        <button class="pill" disabled={!ready} onclick={add}><Icon name="plus" size={15} />Add{going.length ? ` ${going.length}` : ""}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 160;
    display: grid;
    place-items: center;
    background: rgba(6, 6, 6, 0.72);
    backdrop-filter: blur(18px);
    animation: fade var(--normal) var(--ease);
  }
  .sheet {
    position: relative;
    display: flex;
    flex-direction: column;
    width: min(760px, calc(100vw - 48px));
    max-height: calc(100vh - 80px);
    border: 4px solid var(--ink);
    background: var(--raised);
    box-shadow: 0 30px 80px rgba(0, 0, 0, 0.7);
    animation: drop-in var(--normal) var(--ease);
  }
  .sheet > .caption {
    position: absolute;
    top: -4px;
    left: -4px;
  }
  .x {
    position: absolute;
    top: 12px;
    right: 12px;
  }
  .head {
    padding: 54px 34px 16px;
  }
  h2 {
    margin: 0;
    font: 400 var(--t-hero, 58px) / 0.9 var(--display);
    font-size: 58px;
    letter-spacing: 0.02em;
  }
  .head .fine {
    margin: 10px 0 0;
    color: var(--text-3);
    font-size: 13px;
  }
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
  .seg {
    display: inline-flex;
    margin-top: 10px;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: 999px;
  }
  .seg button {
    padding: 6px 14px;
    color: var(--text-2);
    font-size: 13px;
  }
  .seg button + button {
    border-left: 1px solid var(--line);
  }
  .seg button.on {
    background: var(--text);
    color: var(--bg);
  }
  .group {
    display: grid;
    grid-template-columns: 1fr auto;
    align-items: center;
    gap: 2px 18px;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
  }
  .group:last-of-type {
    border-bottom: 0;
  }
  .name {
    color: var(--text);
    font-size: 15px;
  }
  .where {
    margin-top: 3px;
    color: var(--text-3);
    font-size: 12px;
  }
  .right {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .n {
    color: var(--text-2);
    font-size: 13px;
  }
  .tag {
    margin-left: 8px;
    padding: 1px 7px;
    background: var(--print);
    color: var(--ink);
    font-size: 12px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    vertical-align: 2px;
  }
  .covers {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 8px;
  }
  .cov {
    display: block;
    flex: none;
    width: 38px;
    aspect-ratio: 2 / 3;
    overflow: hidden;
    background: var(--track);
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.4);
  }
  .cov img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    animation: cover-in var(--normal) var(--ease);
  }
  .more {
    color: var(--text-3);
    font-size: 12px;
  }
  .change {
    grid-column: 1 / -1;
    margin-top: 8px;
  }
  .change input {
    width: 100%;
    height: 36px;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: rgb(var(--fg) / 0.04);
    color: var(--text);
    font-size: 14px;
  }
  .opts {
    display: grid;
    margin-top: 4px;
  }
  .opt {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    border-radius: 4px;
    color: var(--text-2);
    font-size: 14px;
    text-align: left;
  }
  .opt:hover {
    background: rgb(var(--fg) / 0.07);
    color: var(--text);
  }
  .opt span {
    margin-left: auto;
    color: var(--text-3);
    font-size: 12px;
  }
  .quiet {
    display: flex;
    justify-content: space-between;
    gap: 14px;
    padding: 10px 0 0;
    color: var(--text-3);
    font-size: 13px;
  }
  .err {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 14px 0 0;
    color: var(--text-2);
    font-size: 13px;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 14px 34px 18px;
    border-top: 1px solid var(--line);
  }
  .grow {
    flex: 1;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--text-2);
    font-size: 13px;
  }
  .check i {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border: 1.5px solid var(--text-3);
    border-radius: 3px;
  }
  .check.on i {
    border-color: var(--text);
    background: var(--text);
    color: var(--bg);
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    height: 40px;
    padding: 0 20px;
    border-radius: 999px;
    background: var(--text);
    color: var(--bg);
    font-size: 14px;
    white-space: nowrap;
  }
  .pill:disabled {
    opacity: 0.35;
    pointer-events: none;
  }
</style>
