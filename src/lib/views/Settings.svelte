<script lang="ts">
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { listen } from "@tauri-apps/api/event";
  import RestoreDialog from "$lib/components/RestoreDialog.svelte";
  import { saveBackupPreferences } from "$lib/backupPreferences";
  import { exportBackup, chooseBackup } from "$lib/backups";
  import type { BackupDestination } from "$lib/api";
  import { api, type Backup, type ComicCard, type CvStatus, type Options, type PanelModelStatus, type RemoteStatus, type Settings } from "$lib/api";
  import { forget as forgetPanels } from "$lib/reader/panelCache";
  import { files } from "$lib/files.svelte";
  import Cover from "$lib/components/Cover.svelte";
  import PageStrip from "$lib/components/PageStrip.svelte";
  import Icon, { type IconName } from "$lib/components/Icon.svelte";
  import { look, setBackdrop, setMotion, type Motion } from "$lib/look.svelte";
  import { ACTIONS, keysFor, type Action } from "$lib/reader/actions";
  import { chord, loadOverrides, pretty, saveOverrides } from "$lib/reader/keys";
  import { FIT_LABEL } from "$lib/reader/ctl.svelte";
  import { prefs, savePrefs, type Prefs } from "$lib/reader/prefs.svelte";
  import { beta, lib, nav, sheets } from "$lib/state.svelte";
  import { setTheme, theme, type ThemeChoice } from "$lib/theme.svelte";
  import { install, look as lookForUpdate, setAuto, shortVersion, updates } from "$lib/updates.svelte";
  import HelpSection from "$lib/report/HelpSection.svelte";
  import { help, unreadReplies } from "$lib/report/report.svelte";
  import { printed } from "$lib/titles";

  let s = $state<Settings | null>(null);
  let cv = $state<CvStatus | null>(null);
  let cvKey = $state("");
  let cvBusy = $state(false);
  let cvError = $state("");
  let error = $state<string | null>(null);
  let backups = $state<Backup[]>([]);
  let backupBusy = $state(false);
  let backupError = $state("");
  let backupMessage = $state("");
  let destination = $state<BackupDestination | null>(null);
  let previewSource = $state<{ name?: string; path?: string } | null>(null);
  let editing = $state("");
  let label = $state("");
  let portable = $state(false);
  let artwork = $state(false);
  let password = $state("");
  let repeat = $state("");
  let showAll = $state(false);
  let version = $state("");
  // Books taken off Continue reading, to put back.
  let taken = $state<ComicCard[]>([]);
  // Optional local panel detection model (Kilo 89).
  let pm = $state<PanelModelStatus | null>(null);
  let pmBusy = $state(false);
  let pmError = $state("");

  $effect(() => {
    if (shown !== "guided") return;
    api.panelModelStatus().then((v) => (pm = v)).catch(() => {});
    const sub = listen<PanelModelStatus>("panel-model-changed", (e) => {
      pm = e.payload;
      // Just installed, maybe: pages are looked at again.
      if (!pm.downloading) forgetPanels();
    });
    return () => { void sub.then((off) => off()); };
  });

  async function togglePanelModel(on: boolean) {
    if (pmBusy) return;
    pmBusy = true;
    pmError = "";
    try {
      pm = await api.setPanelModelEnabled(on);
      forgetPanels();
    } catch (e) {
      pmError = String(e);
    } finally {
      pmBusy = false;
    }
  }

  async function downloadPanelModel() {
    if (pmBusy) return;
    pmError = "";
    try {
      pm = await api.downloadPanelModel();
    } catch (e) {
      pmError = String(e);
    }
  }

  async function installPanelModelFile() {
    if (pmBusy) return;
    const picked = await open({
      title: "Choose the Advanced Guided View pack",
      filters: [{ name: "Advanced Guided View pack", extensions: ["zip"] }],
    });
    if (!picked || typeof picked !== "string") return;
    pmBusy = true;
    pmError = "";
    try {
      pm = await api.installPanelModel(picked);
      forgetPanels();
    } catch (e) {
      pmError = String(e);
    } finally {
      pmBusy = false;
    }
  }

  async function removePanelModel() {
    if (pmBusy) return;
    pmBusy = true;
    pmError = "";
    try {
      pm = await api.removePanelModel();
      forgetPanels();
    } catch (e) {
      pmError = String(e);
    } finally {
      pmBusy = false;
    }
  }

  const pmLine = $derived.by(() => {
    if (!pm) return "";
    if (pm.downloading) return `Downloading, ${Math.round(pm.progress * 100)}%`;
    if (!pm.installed) return "Finds panels standard Guided View misses. A 41 MB download, and your pages never leave this PC.";
    const how = !pm.provider ? "" : pm.provider === "directml" ? "Runs on your graphics card" : "Runs on your processor";
    const ahead = pm.worksAhead ? ", a few pages ahead of you" : "";
    const line = pm.enabled && !pm.error && how ? how + ahead : "Finds panels standard Guided View misses";
    return `${line} (${bytes(pm.sizeBytes)})`;
  });

  $effect(() => {
    void lib.version;
    void lib.scanning;
    api.settings().then((v) => (s = v));
  });
  $effect(() => {
    if (shown !== "details") return;
    void lib.version;
    void lib.scanning;
    api.cvStatus().then((v) => (cv = v));
  });
  $effect(() => {
    if (shown !== "backups") return;
    void lib.version;
    refreshBackups();
  });
  $effect(() => {
    if (shown !== "backups") return;
    const sub = listen("backups-changed", refreshBackups);
    return () => { void sub.then((off) => off()); };
  });
  $effect(() => {
    if (shown !== "reading") return;
    void lib.version;
    api.takenOffReading().then((v) => (taken = v));
  });

  // While reading waits to reach YACReader, keep its line up to date.
  $effect(() => {
    if (!s?.options.yacreaderSync || !s.yacreader?.pending) return;
    const t = setInterval(() => api.settings().then((v) => (s = v)), 5000);
    return () => clearInterval(t);
  });
  const yacLine = $derived.by(() => {
    const y = s?.yacreader;
    if (!y || !s?.options.yacreaderSync) return "Your page and finished books, saved into YACReader's library too";
    const books = (n: number) => `${n.toLocaleString()} ${n === 1 ? "book" : "books"}`;
    if (y.waiting) return `${books(y.pending)} waiting for YACReader to close`;
    if (y.pending) return `Sending ${books(y.pending)}…`;
    if (y.lastSent) return `Up to date · last sent ${when(y.lastSent.at)}`;
    return "Up to date";
  });
  async function setYacreaderSync(on: boolean) {
    await setOption("yacreaderSync", on);
    s = await api.settings();
  }

  // What you've hidden from the app, with the way back.
  let hiddenItems = $state<{ label: string; at: number }[]>([]);
  $effect(() => {
    if (shown !== "library") return;
    void lib.version;
    api.hiddenList().then((v) => (hiddenItems = v));
  });
  async function unhide(h: { label: string; at: number }) {
    hiddenItems = hiddenItems.filter((x) => x !== h);
    lib.scanning = true;
    await api.putBack(h.label, h.at);
  }

  async function putBack(c: ComicCard) {
    await api.unhideFromReading(c.id);
    lib.version++;
  }
  // ---------- other devices ----------
  let remoteSt = $state<RemoteStatus | null>(null);
  let selectedAddress = $state("");
  let remoteBusy = $state(false);
  let remoteError = $state("");
  $effect(() => {
    if (shown !== "remote") return;
    let disposed = false;
    const refresh = async () => {
      if (remoteBusy) return;
      const status = await api.remoteStatus().catch(() => null);
      if (disposed || !status || remoteBusy) return;
      remoteSt = status;
      if (status.address || !status.addresses.includes(selectedAddress))
        selectedAddress = status.address ?? status.addresses[0] ?? "";
    };
    void refresh();
    const timer = setInterval(refresh, 5000);
    return () => { disposed = true; clearInterval(timer); };
  });
  async function remoteDo(change: () => Promise<RemoteStatus>) {
    if (remoteBusy) return;
    remoteBusy = true;
    remoteError = "";
    try {
      remoteSt = await change();
    } catch (e) {
      remoteError = String(e);
    } finally {
      remoteBusy = false;
    }
  }
  const deviceCount = (n: number) => (n === 0 ? "No devices in yet" : n === 1 ? "1 device in" : `${n} devices in`);

  onMount(() => {
    getVersion().then((v) => (version = v));
  });
  $effect(() => {
    // Here to add a Comic Vine key: that section. From the top bar's warning: Library, where it's
    // written out. From the gear's dot: the update.
    if (files.toDetails) {
      files.toDetails = false;
      shown = "details";
    } else if (lib.toLibrary) {
      lib.toLibrary = false;
      shown = "library";
    } else if (updates.next) shown = "updates";
  });
  $effect(() => {
    if (help.open) {
      help.open = false;
      shown = "help";
    }
  });

  // ---------- the list of sections: one shows at a time ----------
  const SECTIONS: { id: string; icon: IconName; name: string }[] = [
    { id: "look", icon: "theme", name: "Look" },
    { id: "reading", icon: "fitPage", name: "Reading" },
    { id: "guided", icon: "guided", name: "Guided View" },
    { id: "keys", icon: "keyboard", name: "Keyboard" },
    { id: "library", icon: "folder", name: "Library" },
    { id: "details", icon: "fetch", name: "Comic Vine" },
    { id: "updates", icon: "update", name: "Updates" },
    { id: "remote", icon: "phone", name: "Other devices" },
    { id: "backups", icon: "undo", name: "Backups" },
    { id: "beta", icon: "idea", name: "Beta" },
    { id: "help", icon: "help", name: "Help & feedback" },
  ];
  let shown = $state("look");

  // ---------- look ----------
  const THEMES: { key: ThemeChoice; label: string }[] = [
    { key: "dark", label: "Dark" },
    { key: "light", label: "Light" },
    { key: "system", label: "Match Windows" },
  ];
  const MOTIONS: { key: Motion; label: string }[] = [
    { key: "full", label: "Full" },
    { key: "quick", label: "Quick" },
    { key: "off", label: "Off" },
  ];
  // The little app in each theme's picture: its page, side panel, a line of text and four covers.
  const PAINT = {
    dark: { bg: "#1a1b1d", side: "#121315", text: "#ececec" },
    light: { bg: "#ebe5da", side: "#e0d9cb", text: "#1a1815" },
  };
  const COVERS = ["#8a3b2e", "#c9a23a", "#3d5a8c", "#6c7a3a"];

  // ---------- reading ----------
  function set<K extends keyof Prefs>(k: K, v: Prefs[K]) {
    prefs[k] = v;
    savePrefs();
  }
  const FITS: { key: Prefs["fit"]; icon: IconName }[] = [
    { key: "height", icon: "fitHeight" },
    { key: "width", icon: "fitWidth" },
    { key: "page", icon: "fitPage" },
    { key: "full", icon: "fullSize" },
  ];
  // The reader's two backgrounds, as Reader.svelte paints them.
  const BACKS: { key: Prefs["background"]; label: string; bg: string }[] = [
    { key: "black", label: "Black", bg: "#000" },
    { key: "gray", label: "Gray", bg: "#1b1b1b" },
  ];
  const DIMS: { key: Prefs["guidedDim"]; label: string; alpha: number }[] = [
    { key: "light", label: "Dimmed", alpha: 0.25 },
    { key: "strong", label: "Dark", alpha: 0.06 },
    { key: "hidden", label: "Hidden", alpha: 0 },
  ];

  // ---------- keyboard ----------
  let overrides = $state(loadOverrides());
  let listening = $state<string | null>(null);
  let keyNotice = $state("");
  let keyQuery = $state("");
  let allKeys = $state(false);
  // The ones reached for most, shown before "more".
  const COMMON = ["next", "prev", "goto", "guided", "double", "fitPage", "fitWidth", "fitHeight", "flow", "magnifier", "bookmark", "fullscreen", "nextComic", "prevComic", "close"];
  const keyLabel = (a: Action) =>
    a.id === "left" ? "Turn left (next page in manga)" : a.id === "right" ? "Turn right (previous page in manga)" : a.label.replace(/…$/, "");
  const shownKeys = $derived.by(() => {
    const q = keyQuery.trim().toLowerCase();
    if (q) return ACTIONS.filter((a) => keyLabel(a).toLowerCase().includes(q) || keysFor(a, overrides).some((k) => pretty(k).toLowerCase() === q));
    if (allKeys) return [...COMMON.map((id) => ACTIONS.find((a) => a.id === id)!), ...ACTIONS.filter((a) => !COMMON.includes(a.id))];
    return COMMON.map((id) => ACTIONS.find((a) => a.id === id)!);
  });
  // While listening, the next key press becomes the shortcut. Capture phase, so nothing else sees it.
  function capture(e: KeyboardEvent) {
    if (!listening) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.key === "Escape") return void (listening = null);
    if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
    const k = chord(e);
    const next = { ...overrides };
    // A key does one thing: take it away from whatever had it.
    const taken = ACTIONS.find((a) => a.id !== listening && keysFor(a, next).includes(k));
    if (taken) {
      next[taken.id] = keysFor(taken, next).filter((x) => x !== k);
      keyNotice = `${pretty(k)} was ${keyLabel(taken).toLowerCase()}; that now has ${next[taken.id].length ? pretty(next[taken.id][0]) : "no key"}.`;
    } else keyNotice = "";
    next[listening] = [k];
    overrides = next;
    saveOverrides(next);
    listening = null;
  }
  function resetKeys() {
    overrides = {};
    saveOverrides({});
    listening = null;
    keyNotice = "Every shortcut is back to its default.";
  }

  // ---------- engine options ----------
  async function setOption<K extends keyof Options>(k: K, v: Options[K]) {
    if (!s) return;
    s.options[k] = v;
    await api.setOptions(s.options);
    if (k === "storyArcs") {
      beta.storyArcs = !!v;
      lib.version++;
    }
  }

  // ---------- library ----------
  async function choose() {
    error = null;
    const dir = await open({ directory: true, title: "Choose your comics folder" });
    if (typeof dir !== "string") return;
    try {
      await api.setLibraryRoot(dir);
      lib.hasRoot = true;
      lib.scanning = true;
    } catch (e) {
      error = String(e);
    }
  }
  function rescan() {
    lib.scanning = true;
    lib.notice = "";
    api.rescan();
  }

  // ---------- details ----------
  async function saveKey(key: string) {
    cvBusy = true;
    cvError = "";
    try {
      await api.cvSetKey(key);
      cvKey = "";
      cv = await api.cvStatus();
    } catch (e) {
      cvError = String(e);
    } finally {
      cvBusy = false;
    }
  }

  // ---------- backups ----------
  $effect(() => {
    if (shown !== "backups") {
      password = repeat = "";
      portable = false;
    }
  });
  async function refreshBackups() {
    try {
      backups = await api.backups();
      destination = await api.backupDestination();
    } catch (e) {
      backupError = String(e);
    }
  }
  async function backupAction(action: () => Promise<unknown>) {
    if (backupBusy) return;
    backupBusy = true;
    backupError = "";
    backupMessage = "";
    try {
      await action();
    } catch (e) {
      backupError = String(e);
    } finally {
      await refreshBackups();
      backupBusy = false;
      editing = "";
    }
  }
  async function browseBackups() {
    const path = await chooseBackup();
    if (path) previewSource = { path };
  }
  async function exportPortable() {
    if (password && password !== repeat) throw new Error("Passwords don't match.");
    const passphrase = password;
    const includeArt = artwork;
    const path = await save({
      title: "Save portable backup",
      defaultPath: `AionComics-${new Date().toISOString().slice(0,10)}.aionbackup`,
      filters: [{ name: "Portable backup", extensions: ["aionbackup"] }],
    });
    if (!path) return;
    await saveBackupPreferences();
    await api.exportPortable(path, includeArt, passphrase);
    password = repeat = "";
    portable = false;
    backupMessage = `Portable backup saved to ${path}`;
  }
  async function chooseDestination() {
    const folder = await open({ directory: true, title: "Choose a folder for a second copy of each new backup" });
    if (folder) await api.setBackupDestination(folder);
  }
  async function saveBackup(name: string) {
    const path = await exportBackup(name);
    if (path) backupMessage = `Backup saved to ${path}`;
  }

  const bytes = (n: number) =>
    n >= 1 << 30 ? `${(n / (1 << 30)).toFixed(1)} GB` : n >= 1 << 20 ? `${Math.round(n / (1 << 20))} MB` : `${Math.max(1, Math.round(n / 1024))} KB`;
  const when = (t: number) =>
    new Date(t * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
</script>

<svelte:window onkeydowncapture={capture} />
{#if previewSource}<RestoreDialog source={previewSource} onclose={() => { previewSource = null; void refreshBackups(); }} />{/if}

{#snippet toggle(on: boolean, flip: () => void, label: string)}
  <button class="tog" class:on role="switch" aria-checked={on} aria-label={label} onclick={flip}><i></i></button>
{/snippet}

{#snippet choice(opts: readonly { key: string | number; label: string }[], value: string | number, pick: (v: any) => void, label: string)}
  <div class="seg" role="radiogroup" aria-label={label}>
    {#each opts as o (o.key)}
      <button class:on={value === o.key} role="radio" aria-checked={value === o.key} onclick={() => pick(o.key)}>{o.label}</button>
    {/each}
  </div>
{/snippet}

{#snippet mini(paint: { bg: string; side: string; text: string })}
  <span class="app" style:background={paint.bg}>
    <b style:background={paint.side}></b>
    <u style:background={paint.text}></u>
    {#each COVERS as c, i (i)}<em style:left="{34 + i * 22}px" style:background={c}></em>{/each}
  </span>
{/snippet}

<div class="page">
    <PageStrip title="Settings" note={version ? `AionComics ${version}` : ""} />

    {#if s}
      <div class="split">
      <nav class="list" aria-label="Settings">
        {#each SECTIONS as sec (sec.id)}
          <button class:on={shown === sec.id} aria-current={shown === sec.id ? "page" : undefined} onclick={() => (shown = sec.id)}><Icon name={sec.icon} size={18} /><span>{sec.name}</span>{#if sec.id === "help" && unreadReplies()}<b class="count" title="Reports with a reply">{unreadReplies()}</b>{/if}</button>
        {/each}
        <hr />
        <!-- Your files have a page of their own. -->
        <button class="go" onclick={() => nav.root({ name: "files" })}><Icon name="files" size={18} /><span>Files</span><Icon name="arrowRight" size={13} /></button>
      </nav>
      <div class="pane">
      <div class="cols">
        <div>
          <section class:shown={shown === "look"}>
            <h2 class="section-title">Look</h2>
            <div class="pics wide-row" role="radiogroup" aria-label="Theme">
              {#each THEMES as t (t.key)}
                <button class="pic" class:on={theme.choice === t.key} role="radio" aria-checked={theme.choice === t.key} onclick={() => setTheme(t.key)}>
                  <span class="frame">
                    {#if t.key === "system"}
                      {@render mini(PAINT.dark)}<span class="half">{@render mini(PAINT.light)}</span>
                    {:else}
                      {@render mini(PAINT[t.key])}
                    {/if}
                  </span>
                  <span>{t.label}</span>
                </button>
              {/each}
            </div>
            <div class="row">
              <div class="lbl">Animations<small>How screens and covers move</small></div>
              {@render choice(MOTIONS, look.motion, setMotion, "Animations")}
            </div>
            <div class="row">
              <div class="lbl">Cover behind collection names<small>A cover from the collection, printed in one ink</small></div>
              {@render toggle(look.backdrop, () => setBackdrop(!look.backdrop), "Cover behind collection names")}
            </div>
          </section>

          <section class:shown={shown === "guided"}>
            <h2 class="section-title">Guided View</h2>
            <div class="row">
              <div class="lbl">Start books in Guided View<small>Press V in a book to switch</small></div>
              <div class="chips">
                <button class="chip" class:on={prefs.guidedManga} aria-pressed={prefs.guidedManga} onclick={() => set("guidedManga", !prefs.guidedManga)}>
                  {#if prefs.guidedManga}<Icon name="check" size={14} />{/if}Manga
                </button>
                <button class="chip" class:on={prefs.guidedComics} aria-pressed={prefs.guidedComics} onclick={() => set("guidedComics", !prefs.guidedComics)}>
                  {#if prefs.guidedComics}<Icon name="check" size={14} />{/if}Comics
                </button>
              </div>
            </div>
            <div class="row">
              <div class="lbl">Speed<small>Moving from panel to panel</small></div>
              {@render choice(
                [
                  { key: "slow", label: "Slow" },
                  { key: "normal", label: "Normal" },
                  { key: "fast", label: "Fast" },
                ] as const,
                prefs.guidedSpeed,
                (v) => set("guidedSpeed", v),
                "Speed",
              )}
            </div>
            <div class="row">
              <div class="lbl">Around the panel</div>
              <div class="pics" role="radiogroup" aria-label="Around the panel">
                {#each DIMS as d (d.key)}
                  <button class="pic small" class:on={prefs.guidedDim === d.key} role="radio" aria-checked={prefs.guidedDim === d.key} onclick={() => set("guidedDim", d.key)}>
                    <span class="frame panels">{#each [0, 1, 2, 3] as i (i)}<em style:opacity={i === 1 ? 1 : d.alpha}></em>{/each}</span>
                    <span>{d.label}</span>
                  </button>
                {/each}
              </div>
            </div>
            <div class="row">
              <div class="lbl">Show each page whole first<small>Then zoom into its first panel</small></div>
              {@render toggle(prefs.guidedOverview, () => set("guidedOverview", !prefs.guidedOverview), "Show each page whole first")}
            </div>
            <div class="row">
              <div class="lbl">Read tall panels in parts<small>Top to bottom, closer up</small></div>
              {@render toggle(prefs.guidedParts, () => set("guidedParts", !prefs.guidedParts), "Read tall panels in parts")}
            </div>
            {#if pm?.workerPresent}
              <div class="row">
                <div class="lbl">
                  Advanced Guided View
                  <small>{pmLine}</small>
                </div>
                {#if pm.downloading}
                  <button class="link" onclick={() => api.cancelPanelModelDownload()}>Cancel</button>
                {:else if pm.installed}
                  <div class="pm-ctl">
                    <button class="link" disabled={pmBusy} onclick={removePanelModel}>Remove</button>
                    {@render toggle(pm.enabled, () => togglePanelModel(!pm!.enabled), "Advanced Guided View")}
                  </div>
                {:else}
                  <div class="pm-ctl">
                    <button class="link" disabled={pmBusy} onclick={installPanelModelFile}>From file…</button>
                    <button disabled={pmBusy} onclick={downloadPanelModel}>Download</button>
                  </div>
                {/if}
              </div>
              {#if pm.downloading}
                <div class="meter">
                  <div class="bar"><i style:width="{Math.round(pm.progress * 100)}%"></i></div>
                </div>
              {/if}
              {#if pmError || pm.error}
                <p class="err"><Icon name="alert" size={14} />{pmError || pm.error}</p>
              {/if}
            {/if}
          </section>
        </div>

        <div>
          <section class:shown={shown === "reading"}>
            <h2 class="section-title">Reading</h2>
            <div class="row">
              <div class="lbl">Page brightness<small>For dim or faded scans · {prefs.brightness}%</small></div>
              <input class="range" type="range" min="50" max="150" step="5" value={prefs.brightness} aria-label="Page brightness" oninput={(e) => set("brightness", +e.currentTarget.value)} />
            </div>
            <div class="row">
              <div class="lbl">Page contrast<small>For washed-out scans · {prefs.contrast}%</small></div>
              <input class="range" type="range" min="50" max="150" step="5" value={prefs.contrast} aria-label="Page contrast" oninput={(e) => set("contrast", +e.currentTarget.value)} />
            </div>
            <div class="row">
              <div class="lbl">Page fit<small>{FIT_LABEL[prefs.fit]} · changing it in a book changes it here too</small></div>
              <div class="seg" role="radiogroup" aria-label="Page fit">
                {#each FITS as f (f.key)}
                  <button class:on={prefs.fit === f.key} role="radio" aria-checked={prefs.fit === f.key} title={FIT_LABEL[f.key]} aria-label={FIT_LABEL[f.key]} onclick={() => set("fit", f.key)}>
                    <Icon name={f.icon} size={17} />
                  </button>
                {/each}
              </div>
            </div>
            <div class="row">
              <div class="lbl">Two pages side by side<small>Manga pairs right to left</small></div>
              {@render toggle(prefs.double, () => set("double", !prefs.double), "Two pages side by side")}
            </div>
            <div class="row">
              <div class="lbl">Scroll down through pages<small>For webtoons and long strips</small></div>
              {@render toggle(prefs.scroll, () => set("scroll", !prefs.scroll), "Scroll down through pages")}
            </div>
            <div class="row">
              <div class="lbl">Behind the page</div>
              <div class="pics" role="radiogroup" aria-label="Behind the page">
                {#each BACKS as b (b.key)}
                  <button class="pic small" class:on={prefs.background === b.key} role="radio" aria-checked={prefs.background === b.key} onclick={() => set("background", b.key)}>
                    <span class="frame sheet" style:background={b.bg}><em></em></span>
                    <span>{b.label}</span>
                  </button>
                {/each}
              </div>
            </div>
            <div class="row">
              <div class="lbl">Page number and clock<small>Kept in the corner while you read</small></div>
              {@render toggle(prefs.info, () => set("info", !prefs.info), "Page number and clock")}
            </div>
            <div class="row" class:open={taken.length}>
              <div class="lbl">
                Taken off Continue reading
                <small>{taken.length ? "Put one back and it's on Home again, at the page you were on" : "Nothing right now"}</small>
              </div>
            </div>
            {#each taken as c (c.id)}
              <div class="row book">
                <span class="thumb"><Cover id={c.id} ratio={c.coverRatio} width={30} /></span>
                <div class="lbl">
                  {printed(c.seriesName)} {c.label}
                  {#if c.numPages}<small class="fine">{c.currentPage + 1} / {c.numPages}</small>{/if}
                </div>
                <button class="ico" title="Put back on Continue reading" aria-label="Put back on Continue reading" onclick={() => putBack(c)}>
                  <Icon name="undo" size={17} />
                </button>
              </div>
            {/each}
          </section>

          <section class:shown={shown === "library"}>
            <h2 class="section-title">Library</h2>
            <div class="row">
              <div class="lbl">
                <span
                  class="code path"
                  title={s.options.yacreaderSync && s.yacreader
                    ? "Only read, except to add comics and libraries you ask for and to send your reading to YACReader. Nothing there is moved or deleted unless you ask."
                    : "Only read, except to add comics and libraries you ask for. Nothing there is moved, changed or deleted unless you ask."}>{s.libraryRoot ?? "Not set"}</span>
                {#if s.lastScan}
                  <small class="fine">{s.lastScan.comics.toLocaleString()} books · {s.lastScan.series.toLocaleString()} series · scanned {when(s.lastScan.finishedAt)}</small>
                {/if}
              </div>
              <div class="ctl">
                <button class="ico" title="Change folder" aria-label="Change folder" onclick={choose}><Icon name="folder" size={17} /></button>
                <button class="ico" title="Rescan" aria-label="Rescan" disabled={lib.scanning} onclick={rescan}>
                  <span class:spin={lib.scanning}><Icon name="rescan" size={17} /></span>
                </button>
              </div>
            </div>
            {#if error}<p class="err"><Icon name="alert" size={14} />{error}</p>{/if}
            {#if lib.notice}<p class="err"><Icon name="alert" size={14} />{lib.notice}</p>{/if}
            <div class="row">
              <div class="lbl">Folder organization<small>{s.organized ? "Choose how individual folders appear in your library." : "Preview nested series, groups and folders of pages before switching."} Nothing is moved.</small></div>
              <button class="btn" disabled={!s.libraryRoot || lib.scanning} onclick={() => (sheets.folders = { initial: s!.layout })}>Review folders</button>
            </div>
            {#if hiddenItems.length}
              <div class="row open">
                <div class="lbl">Hidden from AionComics<small>Put one back and it's in your library again, at the page you were on</small></div>
              </div>
              {#each hiddenItems as h (`${h.label}-${h.at}`)}
                <div class="row book">
                  <div class="lbl">{h.label}<small class="fine">hidden {when(h.at)}</small></div>
                  <button class="ico" title="Put back" aria-label="Put {h.label} back" onclick={() => unhide(h)}><Icon name="undo" size={17} /></button>
                </div>
              {/each}
            {/if}
            <div class="row">
              <div class="lbl">Watch for new comics<small>Adds books as soon as they land in the folder</small></div>
              {@render toggle(s.options.watchFolder, () => setOption("watchFolder", !s!.options.watchFolder), "Watch for new comics")}
            </div>
            {#if s.yacreader}
              <div class="row">
                <div class="lbl">Send my reading to YACReader<small>{yacLine}</small></div>
                {@render toggle(s.options.yacreaderSync, () => setYacreaderSync(!s!.options.yacreaderSync), "Send my reading to YACReader")}
              </div>
            {/if}
            <button class="row go" onclick={() => nav.go({ name: "duplicates" })}>
              <div class="lbl">Duplicates<small>Books that may be in your library twice</small></div>
              <span class="ico"><Icon name="chevronRight" size={17} /></span>
            </button>
            <button class="row go" onclick={() => nav.go({ name: "health" })}>
              <div class="lbl">Library check<small>Find books that won't open: missing, damaged or empty files, and covers that won't load</small></div>
              <span class="ico"><Icon name="chevronRight" size={17} /></span>
            </button>
          </section>
        </div>
      </div>


      <div class="cols">
        <section class="wide" class:shown={shown === "keys"}>
          <h2 class="section-title">Keyboard</h2>
          <div class="keybar">
            <label class="find findbar">
              <Icon name="search" size={15} />
              <input bind:value={keyQuery} placeholder="Find a shortcut" spellcheck="false" autocomplete="off" />
            </label>
            <span class="note">{listening ? "Press the new key · Esc cancels" : keyNotice || "Click a key to change it"}</span>
            <button class="ico" title="Put every shortcut back" aria-label="Put every shortcut back" onclick={resetKeys}><Icon name="undo" size={17} /></button>
          </div>
          <div class="keys">
            {#each shownKeys as a (a.id)}
              {@const keys = keysFor(a, overrides)}
              <button class="k" class:listening={listening === a.id} onclick={() => ((listening = listening === a.id ? null : a.id), (keyNotice = ""))}>
                <span>{keyLabel(a)}</span>
                <span class="cap">
                  {#if listening === a.id}
                    <kbd class="wait">…</kbd>
                  {:else if keys.length}
                    {#each pretty(keys[0]).split(/\+(?=.)/) as part, i (i)}{#if i}<span class="plus">+</span>{/if}<kbd>{part}</kbd>{/each}
                  {:else}
                    <span class="none">none</span>
                  {/if}
                </span>
              </button>
            {/each}
          </div>
          {#if !keyQuery.trim() && !allKeys}
            <button class="link more" onclick={() => (allKeys = true)}>{ACTIONS.length - COMMON.length} more</button>
          {/if}
        </section>
      </div>

      <div class="cols">
        <div>
          <section class:shown={shown === "updates"}>
            <h2 class="section-title">Updates</h2>
            <div class="row">
              <div class="lbl">
                Version {updates.current || version}
                <small class="fine">
                  {#if updates.phase === "checking"}
                    Looking for a new version…
                  {:else if updates.phase === "downloading" && updates.next}
                    Downloading {shortVersion(updates.next.version)} · {Math.round(updates.progress * 100)}%
                  {:else if updates.phase === "error"}
                    {updates.error || "Couldn't look for a new version."}
                  {:else if updates.next}
                    {shortVersion(updates.next.version)} is {updates.phase === "ready" ? "ready" : "out"} ·
                    <button class="link inline" onclick={() => (updates.sheet = "next")}>What's new</button>
                  {:else if updates.phase === "none"}
                    You have the newest version ·
                    <button class="link inline" onclick={() => (updates.sheet = "after")}>What's new in it</button>
                  {:else}
                    <button class="link inline" onclick={() => (updates.sheet = "after")}>What's new in this version</button>
                  {/if}
                </small>
              </div>
              <div class="ctl">
                {#if updates.next && updates.portable}
                  <button class="btn icon-btn" onclick={install}><Icon name="arrived" size={15} />Download</button>
                {:else if updates.next && updates.phase !== "downloading"}
                  <button class="btn icon-btn" onclick={install}><Icon name="rescan" size={15} />Restart and update</button>
                {:else if !updates.next}
                  <button class="link" disabled={updates.phase === "checking"} onclick={() => lookForUpdate()}>Check now</button>
                {/if}
              </div>
            </div>
            <div class="row">
              <div class="lbl">
                Get updates by themselves
                <small>
                  {updates.portable
                    ? "This copy runs without installing: it tells you when a new version is out, and you download it"
                    : updates.elsewhere
                      ? "New versions download in the background. This copy isn't installed, so restarting from here or the top bar updates the AionComics installed on this PC and opens it"
                      : "New versions download in the background. They install when you restart from here or the top bar"}
                </small>
              </div>
              {@render toggle(updates.auto, () => setAuto(!updates.auto), "Get updates by themselves")}
            </div>
          </section>

          <section class:shown={shown === "details"}>
            <h2 class="section-title">Comic Vine</h2>
            <form class="row" onsubmit={(e) => (e.preventDefault(), cvKey.trim() && saveKey(cvKey))}>
              <div class="lbl">
                Your key
                <small class="fine">free key at <button type="button" class="url" title="Open in your browser" onclick={() => api.cvOpenSite()}>comicvine.gamespot.com/api</button></small>
              </div>
              <div class="ctl">
                <span class="keyfield findbar" class:on={cv?.hasKey}>
                  <Icon name="key" size={16} />
                  <input
                    class="code"
                    type="password"
                    bind:value={cvKey}
                    placeholder={cv?.hasKey ? "••••••••  saved" : "API key"}
                    autocomplete="off"
                    spellcheck="false"
                  />
                </span>
                {#if cvKey.trim()}
                  <button class="ico" title="Check and save" aria-label="Save key" disabled={cvBusy}>
                    <span class:spin={cvBusy}><Icon name={cvBusy ? "rescan" : "check"} size={17} /></span>
                  </button>
                {:else if cv?.hasKey}
                  <button type="button" class="ico" title="Remove key" aria-label="Remove key" disabled={cvBusy} onclick={() => saveKey("")}>
                    <Icon name="close" size={16} />
                  </button>
                {/if}
              </div>
            </form>
            {#if cvError}<p class="err"><Icon name="alert" size={14} />{cvError}</p>{/if}
            {#if cv?.books}
              <div class="meter">
                <div class="bar"><i style:width="{(cv.matched / cv.books) * 100}%"></i></div>
                <span class="fine">
                  {cv.matched.toLocaleString()} of {cv.books.toLocaleString()} books matched{#if cv.queued} · <span class="spin inline"><Icon name="rescan" size={11} /></span> {cv.queued.toLocaleString()} on the way{/if}
                </span>
                {#if cv.lastError}<span class="fine" title="Last problem"><Icon name="alert" size={11} /> {cv.lastError}</span>{/if}
              </div>
            {/if}
            <div class="row">
              <div class="lbl">Read details stored in the files<small>Writers, artists and dates inside each comic</small></div>
              {@render toggle(s.options.readFileDetails, () => setOption("readFileDetails", !s!.options.readFileDetails), "Read details stored in the files")}
            </div>
          </section>

          <!-- Reading progress, bookmarks, panel edits and metadata, copied once a day. -->
          <section class:shown={shown === "backups"}>
            <h2 class="section-title">Backups</h2>
            <div class="row">
              <div class="lbl">
                Last local backup
                <small class="fine">{backups.length ? `${when(backups[0].madeAt)} · one a day` : "None yet"}</small>
              </div>
              <button class="ico" title="Back up now" aria-label="Back up now" disabled={backupBusy} onclick={() => backupAction(async () => { await saveBackupPreferences(); await api.backupNow(); })}>
                <span class:spin={backupBusy}><Icon name={backupBusy ? "rescan" : "plus"} size={17} /></span>
              </button>
            </div>
            {#if backupError}<p class="err" role="alert"><Icon name="alert" size={14} />{backupError}</p>{/if}
            {#if backupMessage}<p class="backup-path fine" role="status">{backupMessage}</p>{/if}
            {#if backups.length}
              <ul class="backups">
                {#each showAll ? backups : backups.slice(0, 3) as b (b.name)}
                  <li>
                    <div class="snapshot">
                      {#if editing === b.name}
                        <form onsubmit={(e) => { e.preventDefault(); void backupAction(() => api.editBackup(b.name, label, b.pinned)); }}>
                          <input bind:value={label} maxlength="100" aria-label="Backup name" placeholder={b.reason || "Backup name"} />
                          <button disabled={backupBusy}>Save</button>
                          <button type="button" class="link" onclick={() => editing = ""}>Cancel</button>
                        </form>
                      {:else}
                        <strong>{b.label || b.reason || "Library backup"}{b.pinned ? " · Pinned" : ""}</strong>
                      {/if}
                      <small>{when(b.madeAt)} · {bytes(b.size)}{b.label && b.reason ? ` · ${b.reason}` : ""}</small>
                      <small title={b.verifiedAt ? when(b.verifiedAt) : undefined}>
                        {#if b.failed}<span class="failed">Verification failed</span>{:else}{b.verifiedAt ? "Verified" : "Check on preview"}{/if}
                        {#if b.counts} · {b.counts.books.toLocaleString()} comics · {b.counts.read.toLocaleString()} read · {b.counts.bookmarks.toLocaleString()} bookmarks{/if}
                      </small>
                    </div>
                    <div class="backup-actions">
                      <button class="link" disabled={backupBusy} onclick={() => { editing = b.name; label = b.label; }}>Rename</button>
                      <button class="link" disabled={backupBusy} onclick={() => backupAction(() => api.editBackup(b.name,b.label,!b.pinned))}>{b.pinned ? "Unpin" : "Pin"}</button>
                      <button class="link" title="Save an unencrypted .db copy" disabled={backupBusy} onclick={() => backupAction(() => saveBackup(b.name))}>Export</button>
                      <button disabled={backupBusy} onclick={() => previewSource = { name: b.name }}>Review</button>
                    </div>
                  </li>
                {/each}
              </ul>
              {#if backups.length > 3 && !showAll}<button class="link more" onclick={() => (showAll = true)}>{backups.length - 3} more</button>{/if}
            {/if}
            <div class="row">
              <div class="lbl">Keep<small>{s.options.backupsKeep === 0 ? "7 daily, 4 weekly and 6 monthly, plus recent changes." : "Older backups are removed from both locations."} Pins and exports are kept.</small></div>
              {@render choice(
                [
                  { key: 0, label: "Smart" },
                  { key: 7, label: "7" },
                  { key: 10, label: "10" },
                  { key: 30, label: "30" },
                ],
                s.options.backupsKeep,
                (v) => setOption("backupsKeep", v),
                "Backups to keep",
              )}
            </div>
            <div class="row">
              <div class="lbl">Second copy
                {#if destination?.folder}
                  <small class="backup-path">{destination.folder}</small>
                  <small>{destination.latest ? `Last copied backup · ${when(destination.latest)}` : "Waiting for the first copy"}</small>
                {:else}
                  <small>Save new backups to another drive too. Choose a private folder. Copies are unencrypted.</small>
                {/if}
              </div>
              <div class="backup-actions">
                <button class="link" disabled={backupBusy} onclick={() => backupAction(chooseDestination)}>{destination?.folder ? "Change" : "Choose folder"}</button>
                {#if destination?.folder}
                  <button class="link" title="Leave existing copies in place" disabled={backupBusy} onclick={() => backupAction(() => api.setBackupDestination(null))}>Turn off</button>
                {/if}
              </div>
            </div>
            {#if destination?.error}<p class="err" role="alert">Second copy failed. {destination.error} Retrying hourly.</p>{/if}
            <div class="row">
              <div class="lbl">Portable backup<small>Save your current library, folder rules, reader preferences and shortcuts. Comic files are separate.</small></div>
              <button class="link backup-actions" disabled={backupBusy} onclick={() => { portable = !portable; password = repeat = ""; }}>{portable ? "Cancel" : "Export library"}</button>
            </div>
            {#if portable}
              <form class="portable" onsubmit={(e) => { e.preventDefault(); void backupAction(exportPortable); }}>
                <label><input type="checkbox" bind:checked={artwork} /> Include cached covers and prints</label>
                <label>Password (optional)<input type="password" autocomplete="new-password" bind:value={password} /></label>
                {#if password}
                  <label>Confirm password<input required type="password" autocomplete="new-password" bind:value={repeat} /></label>
                  <small>Keep your password safe. It can't be recovered.</small>
                {:else}
                  <small>Leave the password blank to save an unencrypted file.</small>
                {/if}
                <button class="btn" disabled={backupBusy || (!!password && password !== repeat)}>{backupBusy ? "Saving…" : "Save portable backup"}</button>
              </form>
            {/if}
            <div class="row">
              <div class="lbl">Restore from a file<small>Restores library data and reading progress. Comic files are separate.</small></div>
              <button class="link backup-actions" disabled={backupBusy} onclick={() => backupAction(browseBackups)}>Choose backup</button>
            </div>
          </section>
        </div>

        <div>
          <!-- Reading from a phone, tablet or another computer, in its web browser (see remote.rs). -->
          <section class:shown={shown === "remote"}>
            <h2 class="section-title">Other devices</h2>
            <div class="row">
              <div class="lbl">Network address<small>Choose the one network to share with. Tailscale works away from home.</small></div>
              <select aria-label="Network address" class="network" bind:value={selectedAddress} disabled={remoteBusy || !!remoteSt?.on}>
                {#each remoteSt?.addresses ?? [] as ip}
                  <option value={ip}>{ip.startsWith("100.") ? "Tailscale" : "Local"} · {ip}</option>
                {:else}
                  <option value="">No network available</option>
                {/each}
              </select>
            </div>
            <div class="row">
              <div class="lbl">Read on another device<small>Share your library until you turn this off or close AionComics.</small></div>
              {@render toggle(!!remoteSt?.on, () => remoteDo(() => api.setRemote(!remoteSt?.on, selectedAddress)), "Read on another device")}
            </div>
            {#if remoteError || remoteSt?.problem}<p class="err"><Icon name="alert" size={14} />{remoteError || remoteSt?.problem}</p>{/if}
            {#if remoteSt?.on}
              <div class="row addr">
                <div class="qr">{@html remoteSt.qr ?? ""}</div>
                <div class="lbl">Open on your device<small>Scan with your camera or enter this address.</small><span class="addr-url">{remoteSt.url}</span></div>
              </div>
              <p class="hint">This PC uses its own certificate. Before entering the code, compare the browser’s SHA-256 certificate fingerprint with the one below. If you can’t verify it, stop.</p>
              <div class="addr-url fingerprint">{remoteSt.fingerprint}</div>
              <div class="row">
                <div class="lbl">One-time code<small>{deviceCount(remoteSt.devices)} · code expires in 10 minutes. Devices stay signed in for up to 24 hours.</small></div>
                <div class="ctl">
                  <span class="pin">{remoteSt.code}</span>
                  <button class="ico" title="Sign out all devices and get a new code" aria-label="Sign out all devices and get a new code" disabled={remoteBusy} onclick={() => remoteDo(api.newRemoteCode)}>
                    <Icon name="rescan" size={16} />
                  </button>
                </div>
              </div>
            {/if}
          </section>

          <!-- Features still being worked on, off until turned on here. -->
          <section class:shown={shown === "beta"}>
            <h2 class="section-title">Beta</h2>
            <p class="hint">Features still being worked on. They may change or go away.</p>
            <div class="row">
              <div class="lbl">Story arcs<small>Each book's story arc and its reading order from Comic Vine, on series pages, book details and search</small></div>
              {@render toggle(s.options.storyArcs, () => setOption("storyArcs", !s!.options.storyArcs), "Story arcs")}
            </div>
          </section>
        </div>
      </div>

      <div class="cols">
        <section class="wide" class:shown={shown === "help"}><HelpSection /></section>
      </div>

      </div>
      </div>

      <div class="about fine">
        AionComics {version} · Your data is kept in {s.dataDir}
        <button class="ico" title="Open this folder" aria-label="Open this folder" onclick={() => api.openDataFolder()}><Icon name="folder" size={14} /></button>
      </div>
    {/if}
  </div>

<style>
  .page {
    padding: 0 0 120px;
  }

  /* The sections down the left; the one picked fills the right. */
  .split {
    display: grid;
    grid-template-columns: 220px minmax(0, 760px);
    gap: 56px;
    align-items: start;
    margin: 36px var(--pad) 0;
  }
  .list {
    position: sticky;
    top: 84px;
    display: grid;
    gap: 2px;
  }
  .list button {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 14px;
    border-radius: var(--r-lg);
    color: var(--text-2);
    font-size: 14px;
    text-align: left;
    transition:
      color var(--quick),
      background var(--quick);
  }
  .list button:hover {
    color: var(--text);
    background: rgb(var(--fg) / 0.05);
  }
  .list button.on {
    color: var(--text);
    background: rgb(var(--fg) / 0.09);
  }
  .list button :global(svg) {
    flex: none;
  }
  /* Reports with a reply not read yet. */
  .list .count {
    margin-left: auto;
    min-width: 20px;
    padding: 1px 6px;
    border-radius: var(--r-full);
    background: var(--text);
    color: var(--bg);
    font-size: 12px;
    font-weight: 600;
    text-align: center;
  }
  .list .go :global(svg:last-child) {
    margin-left: auto;
    opacity: 0.6;
  }
  .list hr {
    margin: 10px 14px;
    border: 0;
    border-top: 1px solid var(--line);
  }
  .pane section:not(.shown) {
    display: none;
  }
  .pane .cols,
  .pane .cols > div {
    display: contents;
  }
  .pane section {
    margin-top: 0;
  }
  /* A narrow window: the list runs across the top. */
  @media (max-width: 900px) {
    .split {
      grid-template-columns: minmax(0, 1fr);
      gap: 24px;
    }
    .list {
      position: static;
      display: flex;
      flex-wrap: wrap;
    }
    .list hr {
      display: none;
    }
  }

  /* Two columns, each a stack, so a short section leaves no hole beside a long one. */
  .cols {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(420px, 100%), 1fr));
    gap: 0 56px;
    margin: 0 var(--pad);
  }
  .wide {
    grid-column: 1 / -1;
  }
  section {
    margin-top: 44px;
    scroll-margin-top: 84px;
  }
  section > .section-title {
    margin: 6px 0 14px;
  }
  .range {
    flex: none;
    width: 160px;
    accent-color: var(--text);
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    width: 100%;
    min-height: 62px;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
    text-align: left;
  }
  .row.open {
    border-bottom: 0;
  }
  .row.book {
    justify-content: flex-start;
    gap: 14px;
    min-height: 0;
    padding: 8px 0;
  }
  .row.book .lbl {
    flex: 1;
  }
  .more {
    font-size: var(--u-fine);
  }
  .more {
    margin: 6px 0 4px;
  }
  .thumb {
    flex: none;
    width: 30px;
  }
  .row.go:hover .ico {
    color: var(--text);
    background: rgb(var(--fg) / 0.07);
  }
  .lbl {
    font-size: 14px;
    color: var(--text);
    min-width: 0;
  }
  .lbl small {
    display: block;
    margin-top: 4px;
    font-size: 12px;
    color: var(--text-3);
  }
  .lbl small.fine {
    font-size: 12px;
  }
  .icon-btn {
    display: inline-flex;
    align-items: center;
    gap: 9px;
  }
  .pm-ctl {
    display: inline-flex;
    align-items: center;
    gap: 14px;
    flex: none;
  }
  .link.inline {
    font-size: 12px;
    color: var(--text-2);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .path {
    font-size: 14px;
    user-select: text;
  }
  .ctl {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }

  /* One of a few: a strip of buttons, the chosen one inked. */
  .seg {
    display: flex;
    flex: none;
    border: 1px solid var(--line);
    border-radius: var(--r-sm);
    overflow: hidden;
  }
  .seg button {
    height: 34px;
    min-width: 44px;
    padding: 0 13px;
    display: grid;
    place-items: center;
    color: var(--text-2);
    font-size: var(--u-body);
    transition:
      color var(--quick),
      background var(--quick);
  }
  .seg button + button {
    border-left: 1px solid var(--line);
  }
  .seg button:hover:not(.on) {
    color: var(--text);
  }
  .seg button.on {
    background: var(--text);
    color: var(--bg);
  }

  .tog {
    flex: none;
    width: 34px;
    height: 19px;
    border-radius: var(--r-full);
    background: rgb(var(--fg) / 0.16);
    position: relative;
    transition: background var(--normal);
  }
  .tog i {
    position: absolute;
    left: 3px;
    top: 3px;
    width: 13px;
    height: 13px;
    border-radius: 50%;
    background: var(--text-2);
    transition:
      transform var(--normal) var(--ease),
      background var(--normal);
  }
  .tog.on {
    background: var(--text);
  }
  .tog.on i {
    transform: translateX(15px);
    background: var(--bg);
  }

  .chips {
    display: flex;
    gap: 8px;
  }
  .chip {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: var(--r-full);
    color: var(--text-2);
    font-size: var(--u-body);
  }
  .chip:hover:not(.on) {
    color: var(--text);
  }
  .chip.on {
    background: var(--text);
    color: var(--bg);
    border-color: var(--text);
    padding-left: 10px;
  }

  /* Choices shown as small pictures of what they do. */
  .pics {
    display: flex;
    gap: 10px;
  }
  .pics.wide-row {
    gap: 14px;
    padding: 6px 0 16px;
    border-bottom: 1px solid var(--line);
  }
  .pic {
    display: grid;
    gap: 8px;
    justify-items: center;
    color: var(--text-2);
    font-size: 12px;
  }
  .pic:hover,
  .pic.on {
    color: var(--text);
  }
  .frame {
    display: block;
    position: relative;
    width: 132px;
    height: 82px;
    border-radius: var(--r-sm);
    overflow: hidden;
    box-shadow: 0 0 0 1px rgb(var(--fg) / 0.15);
    transition: box-shadow var(--quick);
  }
  .pic.small .frame {
    width: 84px;
    height: 56px;
  }
  .pic.on .frame {
    box-shadow: 0 0 0 2px var(--text);
  }
  .app {
    position: absolute;
    inset: 0;
  }
  .app b {
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: 24px;
  }
  .app u {
    position: absolute;
    left: 34px;
    top: 14px;
    width: 40px;
    height: 6px;
    border-radius: var(--r-xs);
  }
  .app em {
    position: absolute;
    top: 30px;
    width: 17px;
    height: 25px;
    border-radius: var(--r-xs);
  }
  /* Match Windows: the light half over the dark. */
  .half {
    position: absolute;
    inset: 0;
    clip-path: inset(0 0 0 50%);
  }
  .sheet em {
    position: absolute;
    left: 30px;
    top: 7px;
    width: 24px;
    height: 42px;
    background: #d8d2c6;
  }
  .panels {
    background: #000;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 3px;
    padding: 5px 16px;
  }
  .panels em {
    background: #d8d2c6;
  }

  /* Keyboard: every reader shortcut as a key cap. */
  .keybar {
    display: flex;
    align-items: center;
    gap: 24px;
    padding: 4px 0 10px;
    border-bottom: 1px solid var(--line);
  }
  .find {
    width: 320px;
    padding: 6px 0;
  }
  .find input {
    font-size: var(--u-body);
  }
  .note {
    flex: 1;
    font-size: 12px;
    color: var(--text-3);
  }
  .keys {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(300px, 100%), 1fr));
    gap: 0 40px;
  }
  .k {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    height: 46px;
    border-bottom: 1px solid var(--line);
    font-size: var(--u-body);
    color: var(--text);
    text-align: left;
  }
  .k:hover kbd,
  .k.listening kbd {
    border-color: var(--text-2);
  }
  .cap {
    display: flex;
    align-items: center;
    flex: none;
  }
  kbd {
    display: inline-grid;
    place-items: center;
    min-width: 26px;
    height: 24px;
    padding: 0 7px;
    font: 400 12px var(--mono);
    color: var(--text);
    background: rgb(var(--fg) / 0.07);
    border: 1px solid var(--line);
    border-bottom-width: 3px;
    border-radius: var(--r-sm);
    transition: border-color var(--quick);
  }
  kbd.wait {
    min-width: 44px;
  }
  .plus {
    margin: 0 4px;
    color: var(--text-3);
    font-size: 12px;
  }
  .none {
    font-size: 12px;
    color: var(--text-3);
  }
  .more {
    margin-top: 12px;
    font-size: var(--u-fine);
  }

  /* Bar: Comic Vine's matching progress. */
  .meter {
    display: grid;
    gap: 10px;
    padding: 16px 0;
    border-bottom: 1px solid var(--line);
  }
  .meter > span {
    font-size: 12px;
    color: var(--text-3);
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .bar {
    height: 8px;
    border-radius: var(--r-sm);
    background: rgb(var(--fg) / 0.1);
    overflow: hidden;
    display: flex;
  }
  .bar i {
    display: block;
    height: 100%;
    background: var(--text);
  }

  .keyfield {
    width: 200px;
    padding: 6px 0;
  }
  .keyfield.on {
    color: var(--text-2);
  }
  .keyfield input {
    font-size: 12px;
  }
  .url {
    color: var(--text-2);
    font: inherit;
    font-family: var(--mono);
    text-decoration: underline;
    text-decoration-color: var(--line);
    text-underline-offset: 3px;
    cursor: pointer;
    transition:
      color var(--normal),
      text-decoration-color var(--normal);
  }
  .url:hover {
    color: var(--text);
    text-decoration-color: currentColor;
  }

  .backup-path {
    overflow-wrap: anywhere;
    user-select: text;
  }
  .backup-actions {
    flex: none;
    display: flex;
    gap: 16px;
    font-size: var(--u-body);
  }
  .backups {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .backups li {
    display: flex;
    align-items: center;
    gap: 16px;
    min-height: 40px;
    flex-wrap: wrap;
    font-size: 12px;
    border-bottom: 1px solid var(--line);
  }
  .backups li { padding: 14px 0; }
  .snapshot { flex: 1 1 260px; min-width: 0; overflow-wrap: anywhere; }
  .snapshot strong { font-size: 14px; font-weight: 500; }
  .snapshot .failed { color: var(--danger-text); }
  .snapshot small, .portable small { display: block; margin-top: 4px; color: var(--text-3); font-size: 12px; }
  .snapshot form, .portable label { display: flex; align-items: center; gap: 10px; }
  .snapshot input, .portable input[type="password"] { flex: 1; min-width: 0; padding: 8px; border: 1px solid var(--line); border-radius: var(--r-sm); background: rgb(var(--fg) / .04); }
  .portable { display: grid; gap: 12px; padding: 16px 0; font-size: var(--u-body); border-bottom: 1px solid var(--line); }
  .portable .btn { justify-self: start; }
  .about {
    margin: 56px var(--pad) 0;
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-3);
    user-select: text;
  }
  .spin.inline {
    display: inline-grid;
  }
  .spin {
    display: grid;
  }
  .err {
    margin-top: 12px;
    color: var(--danger-text);
    font-size: var(--u-body);
    display: flex;
    align-items: center;
    gap: 8px;
  }
  /* Other devices: the square code for a phone's camera beside the address it opens. */
  .row.addr {
    justify-content: flex-start;
    gap: 18px;
    padding: 14px 0;
  }
  .qr {
    flex: none;
    width: 112px;
    height: 112px;
    padding: 6px;
    background: #fff;
    border-radius: var(--r-sm);
  }
  .qr :global(svg) {
    display: block;
    width: 100%;
    height: 100%;
  }
  .network {
    background: var(--bg);
    color: inherit;
    font: inherit;
    padding: 6px;
    max-width: 55%;
  }
  .fingerprint { overflow-wrap: anywhere; }
  .addr-url {
    display: block;
    margin-top: 10px;
    font: 400 14px/1.3 var(--mono);
    user-select: text;
  }
  .pin {
    font: 400 20px/1 var(--mono);
    letter-spacing: 0.12em;
    user-select: text;
  }
  .hint {
    margin-top: 12px;
    font-size: 12px;
    color: var(--text-3);
  }
</style>
