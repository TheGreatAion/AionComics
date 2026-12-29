<script lang="ts">
  // The first thing anyone sees: setting up in a few short steps. Where their comics are (or a fresh
  // start), what was found there and how the folders were read, then the handful of settings worth
  // choosing on day one. Only the first step is needed, and all of it is in Settings later.
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount, tick } from "svelte";
  import { api, type CollectionSummary, type Options } from "$lib/api";
  import { SYSTEM, mac } from "$lib/os";
  import { chooseBackup } from "$lib/backups";
  import Cover from "$lib/components/Cover.svelte";
  import DirectionPick from "$lib/components/DirectionPick.svelte";
  import DirectionSheet from "$lib/components/DirectionSheet.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import RestoreDialog from "$lib/components/RestoreDialog.svelte";
  import { DIRECTIONS, type Direction } from "$lib/manage.svelte";
  import { look, setMotion } from "$lib/look.svelte";
  import { prefs, savePrefs } from "$lib/reader/prefs.svelte";
  import { lib, sheets } from "$lib/state.svelte";
  import { setTheme, theme } from "$lib/theme.svelte";
  import { setAuto, updates } from "$lib/updates.svelte";

  type Step = "comics" | "shelves" | "look" | "details" | "extras";
  const STEPS: { id: Step; name: string; about: string }[] = [
    { id: "comics", name: "Your comics", about: "Where they are" },
    { id: "shelves", name: "Your shelves", about: "What was found" },
    { id: "look", name: "Look and reading", about: "How you like it" },
    { id: "details", name: "Book details", about: "Stories, creators, characters" },
    { id: "extras", name: "Updates and backups", about: "Set once, then forget" },
  ];

  let step = $state<Step>("comics");
  let visited = $state<Step[]>(["comics"]);
  let error = $state("");
  let heading = $state<HTMLHeadingElement>();

  // ---------- your comics ----------
  let root = $state("");
  let fresh = $state(false);
  let dragging = $state(false);
  let backupFile = $state<string | null>(null);
  let restoring = $state(false);

  // ---------- your shelves ----------
  /** The folder's been read, and what was in it. */
  let found = $state(false);
  /** They've seen what was found. */
  let checked = $state(false);
  let books = $state(0);
  let series = $state(0);
  let libraries = $state.raw<CollectionSummary[]>([]);
  let layout = $state<"auto" | "libraries" | "series">("auto");
  let suggestions = $state(0);

  // A fresh start has no shelves to look over.
  const steps = $derived(STEPS.filter((s) => s.id !== "shelves" || !fresh || books > 0));
  const at = $derived(steps.findIndex((s) => s.id === step));
  const last = $derived(steps[steps.length - 1].id);
  /** The folder was still being read when they went on, and is waiting to be looked over. */
  const waiting = $derived(found && books > 0 && !checked && step !== "shelves");

  const many = (n: number, one: string, more: string) => `${n.toLocaleString()} ${n === 1 ? one : more}`;

  async function go(to: Step) {
    error = "";
    step = to;
    if (!visited.includes(to)) visited = [...visited, to];
    if (to === "shelves" && found) checked = true;
    await tick();
    heading?.focus();
  }
  function finish() {
    lib.welcoming = false;
    lib.version++;
  }
  async function next() {
    // A key that's typed but not saved yet is saved on the way.
    if (step === "details") {
      for (const [box, save] of [[cvBox, saveCv], [metronBox, saveMetron]] as const) {
        if (!box.typed.trim()) continue;
        await save(box.typed);
        if (box.error) return;
      }
    }
    if (step === "shelves" && visited.includes(last)) return finish();
    if (step === last) return waiting ? go("shelves") : finish();
    go(steps[at + 1].id);
  }

  async function begin(from: () => Promise<unknown>, isFresh: boolean) {
    if (lib.scanning) return;
    error = "";
    lib.notice = "";
    lib.welcoming = true;
    lib.scanning = true;
    try {
      const made = await from();
      root = String(made ?? "");
      lib.hasRoot = true;
      fresh = isFresh;
      found = checked = false;
      books = 0;
      go(isFresh ? "look" : "shelves");
    } catch (e) {
      if (!root) lib.welcoming = false;
      lib.scanning = false;
      error = String(e);
    }
  }
  const use = (dir: string) => begin(async () => (await api.setLibraryRoot(dir), dir), false);
  async function pick() {
    error = "";
    const dir = await open({ directory: true, title: "Choose your comics folder" });
    if (typeof dir === "string") use(dir);
  }
  async function restore() {
    restoring = true;
    error = "";
    try {
      backupFile = await chooseBackup();
    } catch (e) {
      error = String(e);
    } finally {
      restoring = false;
    }
  }

  // The folder's been read: gather what's there.
  $effect(() => {
    if (root && !found && !lib.scanning) show();
  });
  async function show() {
    if (lib.notice) {
      // It couldn't be read: back to choosing one.
      const why = lib.notice;
      lib.notice = "";
      root = "";
      await go("comics");
      error = why;
      return;
    }
    const [s, n] = await Promise.all([api.settings(), api.nav()]);
    lib.collections = libraries = n.collections;
    books = s.lastScan?.comics ?? 0;
    series = s.lastScan?.series ?? 0;
    layout = s.layout;
    suggestions = s.lastScan?.suggestions ?? 0;
    found = true;
    if (step === "shelves") checked = true;
  }
  /** Which way a library reads: as they've said, or else as was worked out. */
  const reads = (c: CollectionSummary): Direction => c.reading ?? (c.isManga ? "manga" : "comic");
  const workedOut = new Map<number, Direction>();
  /** The library whose series are being set one by one. */
  let bySeries = $state.raw<CollectionSummary | null>(null);
  /** Back to what was worked out clears what was said, so its long strips are still spotted. */
  async function setDirection(c: CollectionSummary, d: Direction) {
    if (c.reading === null) workedOut.set(c.id, reads(c));
    await api.setLibraryReading(c.id, d === workedOut.get(c.id) ? null : d).catch((e) => (error = String(e)));
    lib.collections = libraries = (await api.nav()).collections;
  }

  // A folder dropped anywhere on the first step.
  onMount(() => {
    const off = getCurrentWebview().onDragDropEvent((e) => {
      const ev = e.payload;
      if (step !== "comics" || lib.scanning || backupFile) return void (dragging = false);
      if (ev.type === "enter") dragging = true;
      else if (ev.type === "leave") dragging = false;
      else if (ev.type === "drop") {
        dragging = false;
        if (ev.paths.length !== 1 || /\.(cb[zr7]|zip|rar|7z|pdf|epub)$/i.test(ev.paths[0])) error = "Drop one folder: the one your comics are in.";
        else use(ev.paths[0]);
      }
    });
    return () => void off.then((un) => un());
  });

  // ---------- look and reading ----------
  const guided = $derived(prefs.guidedComics && prefs.guidedManga);
  function setGuided(on: boolean) {
    prefs.guidedComics = prefs.guidedManga = on;
    savePrefs();
  }
  function setDouble(on: boolean) {
    prefs.double = on;
    savePrefs();
  }

  // ---------- book details ----------
  type KeyBox = { typed: string; busy: boolean; error: string; saved: boolean };
  const cvBox = $state<KeyBox>({ typed: "", busy: false, error: "", saved: false });
  const metronBox = $state<KeyBox>({ typed: "", busy: false, error: "", saved: false });
  let options = $state<Options | null>(null);
  async function keep(box: KeyBox, set: () => Promise<unknown>) {
    if (box.busy) return;
    box.busy = true;
    box.error = "";
    try {
      await set();
      box.typed = "";
      box.saved = true;
    } catch (e) {
      box.error = String(e);
    } finally {
      box.busy = false;
    }
  }
  const saveCv = (key: string) => keep(cvBox, () => api.cvSetKey(key));
  const saveMetron = (key: string) => keep(metronBox, () => api.metronSetKey(key));
  async function setOption(name: "readFileDetails" | "watchFolder", on: boolean) {
    if (!options) return;
    options[name] = on;
    await api.setOptions(options).catch((e) => (error = String(e)));
  }

  // ---------- updates and backups ----------
  let copyTo = $state("");
  let copying = $state(false);
  async function chooseCopy() {
    const dir = await open({ directory: true, title: "Choose a folder on another drive for a copy of each backup" });
    if (typeof dir !== "string") return;
    copying = true;
    error = "";
    try {
      await api.setBackupDestination(dir);
      copyTo = dir;
    } catch (e) {
      error = String(e);
    } finally {
      copying = false;
    }
  }

  onMount(() => {
    api.cvStatus().then((v) => (cvBox.saved = v.hasKey)).catch(() => {});
    api.metronStatus().then((v) => (metronBox.saved = v.hasKey)).catch(() => {});
    api.backupDestination().then((v) => (copyTo = v?.folder ?? "")).catch(() => {});
    api.settings().then((s) => (options = s.options)).catch(() => {});
  });
</script>

{#if backupFile}<RestoreDialog source={{ path: backupFile }} onclose={() => (backupFile = null)} />{/if}

{#if bySeries}<DirectionSheet id={bySeries.id} name={bySeries.name} library={reads(bySeries)} onclose={() => (bySeries = null)} />{/if}

{#snippet toggle(on: boolean, flip: () => void, label: string)}
  <button class="tog" class:on role="switch" aria-checked={on} aria-label={label} onclick={flip}><i></i></button>
{/snippet}

{#snippet source(name: string, tag: string, adds: string, site: string, visit: () => void, box: KeyBox, save: (key: string) => void, then: string, license?: () => void)}
  {#snippet terms()}{#if license}{box.saved ? "" : " · "}Data <button type="button" class="site" title="Read the license" onclick={license}>CC BY-SA 4.0</button>, adapted{/if}{/snippet}
  <form class="pan source" onsubmit={(e) => (e.preventDefault(), box.typed.trim() && save(box.typed))}>
    <div class="about">
      <h3 class="big">{name}<span class="tag">{tag}</span></h3>
      <p>{adds}</p>
      {#if box.error}
        <p class="err" role="alert"><Icon name="alert" size={14} />{box.error}</p>
      {:else if box.saved && then}
        <p class="then" role="status"><Icon name="check" size={14} />{then}</p>
      {:else if !box.saved}
        <p class="get">Get a free key at <button type="button" class="site" title="Open in your browser" onclick={visit}>{site}</button>{@render terms()}</p>
      {:else}
        <p class="get">{@render terms()}</p>
      {/if}
    </div>
    <div class="key">
      <Icon name="key" size={17} />
      <input
        class="code"
        type="password"
        bind:value={box.typed}
        placeholder={box.saved ? "••••••••  saved" : "Paste your key"}
        aria-label="{name} key"
        autocomplete="off"
        spellcheck="false"
        disabled={box.busy}
      />
      {#if box.busy}
        <span class="spin"><Icon name="rescan" size={17} /></span>
      {:else if box.typed.trim()}
        <button class="ico" title="Check and save" aria-label="Save {name} key"><Icon name="check" size={17} /></button>
      {:else if box.saved}
        <span class="ok"><Icon name="check" size={17} /></span>
      {/if}
    </div>
  </form>
{/snippet}

<div class="welcome">
  <aside>
    <h1>AionComics</h1>
    <ol aria-label="Setting up">
      {#each steps as s, i (s.id)}
        {@const done = visited.includes(s.id) && s.id !== step && (s.id !== "shelves" || checked)}
        {@const busy = s.id === "shelves" && !!root && !found}
        <li>
          <button class:now={s.id === step} class:done disabled={!visited.includes(s.id)} aria-current={s.id === step ? "step" : undefined} onclick={() => s.id !== step && go(s.id)}>
            <i>{#if busy && s.id !== step}<span class="spin"><Icon name="rescan" size={15} /></span>{:else if done}<Icon name="check" size={16} />{:else}{i + 1}{/if}</i>
            <span class="words">{s.name}<small>{s.id !== "shelves" || s.id === step ? s.about : busy ? "Still looking…" : waiting ? "Ready to check" : s.about}</small></span>
          </button>
        </li>
      {/each}
    </ol>
    <p>You can change all of this later in Settings.</p>
  </aside>

  <section aria-labelledby="step-name">
    {#key step}
      <div class="step">
        {#if step === "comics"}
          <h2 id="step-name" tabindex="-1" bind:this={heading}>Where are your comics?</h2>
          <div class="two">
            <div class="pan choice" class:drop={dragging}>
              <svg class="art" viewBox="0 0 400 210" aria-hidden="true">
                {#each [{ x: 126, y: 26, r: -9 }, { x: 204, y: 26, r: 9 }, { x: 164, y: 14, r: 0 }] as b (b.x)}
                  <g transform="rotate({b.r} {b.x + 35} {b.y + 53})">
                    <rect class="book" x={b.x} y={b.y} width="70" height="106" />
                    <rect class="name" x={b.x + 9} y={b.y + 10} width="52" height="11" />
                    <rect class="pic" x={b.x + 9} y={b.y + 29} width="52" height="67" />
                  </g>
                {/each}
                <path class="folder" d="M92 84h70l18 20h128v88H92z" />
              </svg>
              <h3 class="big">{dragging ? "Drop it here" : "I have comics"}</h3>
              <p>Choose the folder they're in, or drop it here. Folders inside it are fine.</p>
              <button class="pill" disabled={restoring || lib.scanning} onclick={pick}><Icon name="folder" size={17} />Choose folder</button>
            </div>
            <div class="pan choice">
              <svg class="art" viewBox="0 0 400 210" aria-hidden="true">
                <path class="folder empty" d="M92 84h70l18 20h128v88H92z" />
                <path class="plus" d="M200 126v44M178 148h44" />
              </svg>
              <h3 class="big">I'm starting fresh</h3>
              <p>Makes a Comics folder in your Documents, ready to fill.</p>
              <button class="pill ghost" disabled={restoring || lib.scanning} onclick={() => begin(() => api.startFresh(), true)}><Icon name="plus" size={17} />Make my folder</button>
            </div>
          </div>
          <div class="pan slim">
            <Icon name="undo" size={17} /><b>Moving from another {mac ? "computer" : "PC"}?</b>
            <button class="link" disabled={restoring || lib.scanning} onclick={restore}>{restoring ? "Checking backup…" : "Restore from a backup"}</button>
          </div>
          <p class="note">Opens CBZ, CBR, CB7, PDF and EPUB. Your files keep their names, and nothing is moved or deleted unless you ask.</p>
          {#if root}<p class="note">Your comics folder is <span class="code">{root}</span></p>{/if}
        {:else if step === "shelves"}
          {#if !found}
            <h2 id="step-name" tabindex="-1" bind:this={heading}>Looking through your comics</h2>
            <p class="sub" role="status"><span class="spin"><Icon name="rescan" size={17} /></span>A big library can take a while. You can keep going and come back.</p>
          {:else if !books}
            <h2 id="step-name" tabindex="-1" bind:this={heading}>No comics in there yet</h2>
            <p class="sub">Choose another folder, or keep this one and add comics to it later.</p>
            <p class="note code">{root}</p>
          {:else}
            <h2 id="step-name" tabindex="-1" bind:this={heading}>Does this look right?</h2>
            <p class="sub">{many(series, "series", "series")} and {many(books, "book", "books")}</p>
            <div class="shelves">
              {#each libraries as c (c.id)}
                <div class="shelf">
                  <div class="cap"><b title={c.name}>{c.name}</b><span>{many(c.seriesCount, "series", "series")} · {c.comicCount.toLocaleString()}</span></div>
                  <div class="fan">{#each c.covers.slice(0, Math.min(3, c.seriesCount)) as id (id)}<Cover {id} width={74} pages={null} />{/each}</div>
                  <div class="reads">
                    <span>{DIRECTIONS.find((d) => d.key === reads(c))?.name}{#if c.seriesCount > 1}<button class="link" onclick={() => (bySeries = c)}>Set each series</button>{/if}</span>
                    <DirectionPick value={reads(c)} of={c.name} onpick={(d) => setDirection(c, d)} />
                  </div>
                </div>
              {/each}
            </div>
            <p class="note">The arrows set which way each library reads. Long strips, like most webtoons, scroll top to bottom by themselves.</p>
            {#if suggestions}
              <p class="note">{many(suggestions, "folder could", "folders could")} be one series or several. Review folders to choose.</p>
            {/if}
          {/if}
        {:else if step === "look"}
          <h2 id="step-name" tabindex="-1" bind:this={heading}>How do you like it?</h2>
          <div class="picks">
            <div role="radiogroup" aria-labelledby="look-name">
              <h3 id="look-name">Look</h3>
              <div class="pair">
                <button class="pick" class:on={theme.current === "dark"} role="radio" aria-checked={theme.current === "dark"} onclick={() => setTheme("dark")}>
                  <span class="sw dark"><i></i><i></i><i></i></span>Dark
                </button>
                <button class="pick" class:on={theme.current === "light"} role="radio" aria-checked={theme.current === "light"} onclick={() => setTheme("light")}>
                  <span class="sw light"><i></i><i></i><i></i></span>Light
                </button>
              </div>
            </div>
            <div role="radiogroup" aria-labelledby="start-name">
              <h3 id="start-name">Start books</h3>
              <div class="pair">
                <button class="pick" class:on={!guided} role="radio" aria-checked={!guided} onclick={() => setGuided(false)}>
                  <span class="sw page"><i></i><i></i><i></i><i></i></span>Whole pages
                </button>
                <button class="pick" class:on={guided} role="radio" aria-checked={guided} onclick={() => setGuided(true)}>
                  <span class="sw page one"><i></i><i></i><i></i><i></i></span>Panel by panel
                </button>
              </div>
            </div>
          </div>
          <div class="rows">
            <div class="row">
              <div>Double page<small>Two pages at a time, like an open book</small></div>
              {@render toggle(prefs.double, () => setDouble(!prefs.double), "Double page")}
            </div>
            <div class="row">
              <div>Animations<small>How screens and covers move</small></div>
              <div class="seg" role="radiogroup" aria-label="Animations">
                {#each [["full", "Full"], ["quick", "Quick"], ["off", "Off"]] as const as [key, name] (key)}
                  <button class:on={look.motion === key} role="radio" aria-checked={look.motion === key} onclick={() => setMotion(key)}>{name}</button>
                {/each}
              </div>
            </div>
            <div class="row">
              <div>Match {SYSTEM}<small>Dark or light, whichever {SYSTEM} is set to</small></div>
              {@render toggle(theme.choice === "system", () => setTheme(theme.choice === "system" ? theme.current : "system"), `Match ${SYSTEM}`)}
            </div>
          </div>
        {:else if step === "details"}
          <h2 id="step-name" tabindex="-1" bind:this={heading}>Fill in the details</h2>
          <p class="sub">These free sites add what your files don't say. You can do this any time.</p>
          <div class="sources">
            {@render source("Comic Vine", "Start here", "Stories, creators, characters and covers, for comics and manga.", "comicvine.gamespot.com/api", () => api.cvOpenSite(), cvBox, saveCv, "To add details, open a series and choose Find on Comic Vine.")}
            {@render source("Metron", "Optional", "Missing credits and alternate covers, for comics found on Comic Vine.", "metron.cloud", () => api.metronOpenSite(), metronBox, saveMetron, "", () => api.metronOpenLicense())}
          </div>
          <div class="rows">
            <div class="row">
              <div>Read details inside your files<small>Writers, artists and dates saved in each comic</small></div>
              {@render toggle(!!options?.readFileDetails, () => setOption("readFileDetails", !options?.readFileDetails), "Read details inside your files")}
            </div>
          </div>
        {:else}
          <h2 id="step-name" tabindex="-1" bind:this={heading}>Last bits</h2>
          <div class="rows roomy">
            <div class="row">
              <div>Auto update<small>{updates.portable ? "Tells you when a new version is out, for you to download" : "New versions download by themselves and install when you restart"}</small></div>
              {@render toggle(updates.auto, () => setAuto(!updates.auto), "Auto update")}
            </div>
            <div class="row">
              <div>Auto add comics<small>Put a comic in your comics folder and it shows up here</small></div>
              {@render toggle(!!options?.watchFolder, () => setOption("watchFolder", !options?.watchFolder), "Auto add comics")}
            </div>
            <div class="row">
              <div>
                Backup<small>Your library is backed up every day. {copyTo ? "A copy goes here too:" : "Choose another drive to keep a copy there too"}</small>
                {#if copyTo}<small class="code">{copyTo}</small>{/if}
              </div>
              <button class="pill ghost" disabled={copying} onclick={chooseCopy}>
                {#if copying}<span class="spin"><Icon name="rescan" size={17} /></span>{:else}<Icon name="folder" size={17} />{/if}{copyTo ? "Change" : "Choose folder"}
              </button>
            </div>
          </div>
        {/if}
        {#if error}<p class="err" role="alert"><Icon name="alert" size={14} />{error}</p>{/if}
      </div>
    {/key}

    {#if step !== "comics" || root}
      <footer>
        {#if step === "shelves" && found && !books}
          <button class="link" onclick={next}>Keep this one</button>
          <button class="pill" onclick={pick}><Icon name="folder" size={17} />Choose another</button>
        {:else}
          {#if step === "shelves" && found}
            <button class="link" onclick={() => (sheets.folders = { initial: layout, onapplied: show })}>Review folders</button>
          {:else if step === "look" || step === "details"}
            <button class="link" onclick={() => go(steps[at + 1].id)}>Skip</button>
          {/if}
          <button class="pill" disabled={cvBox.busy || metronBox.busy} onclick={next}>
            {step === "shelves" && !found
              ? "Keep going"
              : step === "shelves" && visited.includes(last)
                ? "Start reading"
                : step === "shelves"
                  ? "Looks right"
                  : step === last
                    ? waiting
                      ? "Check your shelves"
                      : "Start reading"
                    : "Next"}<Icon name="arrowRight" size={17} />
          </button>
        {/if}
      </footer>
    {/if}
  </section>
</div>

<style>
  .welcome {
    position: fixed;
    inset: 0;
    display: grid;
    grid-template-columns: 330px minmax(0, 1fr);
    background: var(--bg);
  }
  h1,
  h2,
  .big,
  .cap b {
    font-family: var(--display);
    font-weight: 400;
    line-height: 0.95;
    letter-spacing: 0.01em;
  }
  .pan {
    border: 4px solid var(--panel-line);
    background: var(--raised);
  }
  .pill.ghost {
    background: none;
    color: var(--text);
    box-shadow: inset 0 0 0 1px var(--field-edge);
  }
  .pill.ghost:hover:not(:disabled) {
    background: rgb(var(--fg) / 0.07);
  }
  small {
    display: block;
    margin-top: 4px;
    color: var(--text-2);
    font-size: 13px;
    font-weight: 400;
  }

  /* The steps, down the side. */
  aside {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 64px 36px 44px 40px;
    overflow-y: auto;
    border-right: 1px solid var(--line);
    background: var(--side-bg);
  }
  h1 {
    font-size: 46px;
  }
  ol {
    display: grid;
    gap: 22px;
    margin: 50px 0 32px;
    padding: 0;
    list-style: none;
  }
  li button {
    display: flex;
    align-items: center;
    gap: 16px;
    width: 100%;
    color: var(--text-2);
    font-size: 16px;
    font-weight: 500;
    text-align: left;
  }
  li button:not(:disabled):hover,
  li .now {
    color: var(--text);
  }
  li i {
    flex: none;
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border: 2px solid var(--field-edge);
    font: 400 21px/1 var(--display);
  }
  li .done i {
    border-color: var(--panel-line);
  }
  li .now i {
    border-color: var(--panel-line);
    background: var(--panel-line);
    color: var(--bg);
  }
  aside p {
    margin-top: auto;
    color: var(--text-3);
    font-size: 13px;
    line-height: 1.5;
  }

  section {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .step {
    flex: 1;
    min-height: 0;
    padding: 104px 76px 24px;
    overflow-y: auto;
    animation: arrive var(--page-fade) var(--ease);
  }
  .step > * {
    max-width: 1060px;
  }
  @keyframes arrive {
    from {
      opacity: 0;
    }
  }
  h2 {
    font-size: 60px;
    outline: none;
  }
  .sub {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 12px;
    color: var(--text-2);
    font-size: 17px;
  }
  .note {
    margin-top: 22px;
    color: var(--text-3);
    font-size: 13px;
    line-height: 1.6;
    overflow-wrap: anywhere;
  }
  .err {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 20px;
    color: var(--danger-text);
    font-size: var(--u-body);
  }
  footer {
    flex: none;
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 24px;
    max-width: calc(1060px + 152px);
    padding: 16px 76px 40px;
    font-size: var(--u-body);
  }
  .spin {
    display: grid;
  }
  .slim .link,
  .reads .link {
    text-decoration: underline;
    text-decoration-color: var(--field-edge);
    text-underline-offset: 3px;
  }
  .then :global(svg),
  .err :global(svg) {
    flex: none;
  }

  /* Your comics */
  .two {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px;
    margin-top: 32px;
  }
  .choice {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    padding: 0 24px 22px;
  }
  .art {
    width: calc(100% + 48px);
    height: 176px;
    margin: 0 -24px 18px;
    padding: 12px 0;
    border-bottom: 4px solid var(--panel-line);
    background: var(--bg);
  }
  .art * {
    stroke: var(--panel-line);
    stroke-width: 3;
  }
  .book {
    fill: var(--raised);
  }
  .name {
    fill: var(--panel-line);
    stroke: none;
  }
  .pic {
    fill: rgb(var(--fg) / 0.16);
    stroke: none;
  }
  .folder {
    fill: var(--raised);
    stroke-width: 4;
  }
  .folder.empty {
    fill: none;
    stroke-dasharray: 11 9;
  }
  .plus {
    stroke-width: 5;
  }
  .drop .art {
    background: rgb(var(--fg) / 0.12);
  }
  .choice .big {
    font-size: 32px;
  }
  .choice p {
    flex: 1;
    margin: 8px 0 20px;
    color: var(--text-2);
    font-size: 15px;
    line-height: 1.5;
  }
  .slim {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 16px;
    padding: 14px 22px;
    font-size: var(--u-body);
  }
  .slim b {
    font-weight: 600;
  }

  /* Your shelves: the panels Home shows, each with its reading direction. */
  .shelves {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(290px, 1fr));
    gap: 16px;
    margin-top: 28px;
  }
  .shelf {
    min-width: 0;
    border: 4px solid var(--panel-line);
    background: var(--raised);
  }
  .cap {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 12px;
    padding: 10px 14px 7px;
    border-bottom: 4px solid var(--panel-line);
    background: var(--caption-bg);
    color: var(--caption-ink);
  }
  .cap b {
    min-width: 0;
    overflow: hidden;
    font-size: 26px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .cap span {
    flex: none;
    color: var(--caption-gray);
    font-size: 12px;
  }
  .fan {
    position: relative;
    height: 122px;
    margin: 16px 0 14px;
    overflow: hidden;
  }
  .fan :global(.cover) {
    position: absolute;
    bottom: 4px;
    left: 50%;
    transform-origin: bottom center;
    box-shadow: var(--shadow-cover-up);
  }
  .fan :global(.cover:nth-child(1)) {
    z-index: 1;
    transform: translateX(-50%);
  }
  .fan :global(.cover:nth-child(2)) {
    transform: translateX(-98%) rotate(-6deg) scale(0.92);
  }
  .fan :global(.cover:nth-child(3)) {
    transform: translateX(-2%) rotate(6deg) scale(0.92);
  }
  .reads {
    display: flex;
    justify-content: space-between;
    align-items: center;
    min-height: 60px;
    padding: 9px 14px 10px;
    border-top: 1px solid var(--line);
    font-size: var(--u-body);
    font-weight: 500;
  }
  .reads .link {
    display: block;
    margin-top: 3px;
    font-size: 12px;
  }

  /* Look and reading */
  h3 {
    font-size: 15px;
    font-weight: 600;
  }
  .picks {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 34px;
    margin-top: 28px;
  }
  .pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px;
    margin-top: 12px;
  }
  .pick {
    display: grid;
    gap: 10px;
    color: var(--text-2);
    font-size: var(--u-body);
    text-align: left;
  }
  .pick.on {
    color: var(--text);
    font-weight: 600;
  }
  .sw {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    height: 128px;
    border: 4px solid var(--line);
    transition: border-color var(--quick);
  }
  .pick:hover .sw {
    border-color: var(--field-edge);
  }
  .pick.on .sw {
    border-color: var(--panel-line);
  }
  .sw i {
    width: 38px;
    height: 60px;
  }
  /* Each theme in its own colors, whichever is on. */
  .sw.dark {
    background: #1a1b1d;
  }
  .sw.dark i {
    background: #3a3d42;
  }
  .sw.light {
    background: #ebe5da;
  }
  .sw.light i {
    background: #c5bba8;
  }
  .sw.page {
    display: grid;
    grid-template: 46px 46px / 46px 46px;
    align-content: center;
    align-items: stretch;
    gap: 5px;
    background: var(--raised);
  }
  .sw.page i {
    width: auto;
    height: auto;
    background: rgb(var(--fg) / 0.3);
  }
  .sw.one i {
    background: rgb(var(--fg) / 0.1);
  }
  .sw.one i:nth-child(2) {
    background: var(--panel-line);
  }

  .rows {
    margin-top: 28px;
    border-top: 1px solid var(--line);
  }
  .row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 30px;
    padding: 16px 0;
    border-bottom: 1px solid var(--line);
    font-size: 15px;
    font-weight: 500;
  }
  .roomy .row {
    padding: 23px 0;
  }
  .row .code {
    overflow-wrap: anywhere;
  }
  .tog {
    flex: none;
    position: relative;
    width: 36px;
    height: 24px;
  }
  .tog::before {
    content: "";
    position: absolute;
    inset: 2px 0;
    border-radius: var(--r-full);
    background: var(--track);
    box-shadow: inset 0 0 0 1px var(--field-edge);
    transition: background var(--quick);
  }
  .tog i {
    position: absolute;
    top: 5px;
    left: 3px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--text-2);
    transition:
      transform var(--normal) var(--ease),
      background var(--quick);
  }
  .tog.on::before {
    background: var(--text);
    box-shadow: none;
  }
  .tog.on i {
    transform: translateX(16px);
    background: var(--bg);
  }
  .seg {
    display: flex;
    gap: 6px;
  }
  .seg button {
    padding: 6px 8px;
    border-bottom: 2px solid transparent;
    color: var(--text-2);
    font-size: var(--u-body);
  }
  .seg .on {
    border-color: var(--text);
    color: var(--text);
  }

  /* Book details */
  .sources {
    display: grid;
    gap: 16px;
    margin-top: 28px;
  }
  .source {
    display: flex;
    align-items: center;
    gap: 40px;
    padding: 20px 26px;
  }
  .about {
    flex: 1;
    min-width: 0;
  }
  .source .big {
    display: flex;
    align-items: center;
    gap: 14px;
    font-size: 32px;
  }
  .tag {
    padding: 3px 10px;
    border: 1px solid var(--field-edge);
    border-radius: var(--r-full);
    color: var(--text-2);
    font: 500 12px/1.4 var(--font);
    letter-spacing: 0;
  }
  .source p {
    margin-top: 8px;
    color: var(--text-2);
    font-size: var(--u-body);
  }
  .source .get {
    font-size: 13px;
  }
  .source .then {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text);
  }
  .source .err {
    color: var(--danger-text);
  }
  .site {
    color: var(--text);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .key {
    flex: none;
    display: flex;
    align-items: center;
    gap: 12px;
    width: 270px;
    min-height: 36px;
    border-bottom: 1px solid var(--field-edge);
    color: var(--text-2);
  }
  .key:focus-within {
    border-color: var(--text);
  }
  .key input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: none;
    color: var(--text);
    outline: none;
  }
  .key .ok {
    color: var(--text);
  }

  /* A narrow or short window. */
  @media (max-width: 1100px) {
    .welcome {
      grid-template-columns: 250px minmax(0, 1fr);
    }
    aside {
      padding-inline: 24px 14px;
    }
    li button {
      gap: 12px;
      font-size: 15px;
    }
    li small {
      font-size: 12px;
    }
    .step {
      padding-inline: 40px;
    }
    footer {
      padding-inline: 40px;
    }
    h2 {
      font-size: 48px;
    }
    .source {
      flex-wrap: wrap;
      gap: 16px;
    }
    .picks {
      gap: 20px;
    }
    .sw {
      height: 104px;
    }
    .sw i {
      width: 26px;
      height: 42px;
    }
    .sw.page {
      grid-template: 36px 36px / 36px 36px;
    }
  }
  @media (max-width: 760px) {
    .welcome {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: auto minmax(0, 1fr);
    }
    aside {
      padding: 20px 24px 14px;
      border-right: 0;
      border-bottom: 1px solid var(--line);
    }
    aside p,
    .words {
      display: none;
    }
    h1 {
      font-size: 32px;
    }
    ol {
      display: flex;
      gap: 12px;
      margin: 14px 0 0;
    }
    .step {
      padding: 26px 24px 20px;
    }
    footer {
      padding: 12px 24px 24px;
    }
    .two,
    .picks {
      grid-template-columns: minmax(0, 1fr);
    }
    .key {
      width: 100%;
    }
  }
  @media (max-height: 760px) {
    aside {
      padding-block: 40px 24px;
    }
    ol {
      gap: 16px;
      margin: 32px 0 20px;
    }
    .step {
      padding-top: 72px;
    }
    .art {
      height: 120px;
    }
    footer {
      padding-block: 12px 24px;
    }
  }
</style>
