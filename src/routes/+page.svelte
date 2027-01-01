<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { saveBackupPreferences } from "$lib/backupPreferences";
  import { api, fileReplaced, gate, remote, door, report, type ScanStats } from "$lib/api";
  import { listen } from "$lib/events";
  import { watchReady } from "$lib/ready";
  import { beta, lib, loadBoot, menu, nav, openReader, reader, sayTrouble, search, sheets, takeBack, undo } from "$lib/state.svelte";
  import { boxOpen } from "$lib/modal";
  import { arrowNav } from "$lib/keynav";
  import Lazy, { warmComponent } from "$lib/components/Lazy.svelte";
  import TopBar from "$lib/components/TopBar.svelte";
  import PageScroll from "$lib/components/PageScroll.svelte";
  import SidePanel, { viewport, side, toggleSide } from "$lib/components/SidePanel.svelte";
  import WindowControls from "$lib/components/WindowControls.svelte";
  import WindowEdge from "$lib/components/WindowEdge.svelte";
  import Home from "$lib/views/Home.svelte";
  import { adding } from "$lib/add.svelte";
  import { NOT_FOUND, away, watchDrive, words } from "$lib/away.svelte";
  import { exposeTestHooks, files, startFiles } from "$lib/files.svelte";
  import { removing } from "$lib/manage.svelte";
  import { motionMs } from "$lib/look.svelte";
  import { theme } from "$lib/theme.svelte";
  import { warmCollection } from "$lib/preload";
  import { startUpdates, updates } from "$lib/updates.svelte";
  import { noteErrorEarly, openBugReport, reportShell } from "$lib/report/boot.svelte";

      void saveBackupPreferences();
  const loadDoor = () => import("$lib/components/Door.svelte");
  const loadCollection = () => import("$lib/views/Collection.svelte");
  const loadSearchOverlay = () => import("$lib/components/SearchOverlay.svelte");
  const loadContextMenu = () => import("$lib/components/ContextMenu.svelte");
  const loadRemoveBox = () => import("$lib/components/RemoveBox.svelte");
  const loadUndoBar = () => import("$lib/components/UndoBar.svelte");
  const loadReader = () => import("$lib/reader/Reader.svelte");
  const loadSeries = () => import("$lib/views/Series.svelte");
  const loadPeople = () => import("$lib/views/People.svelte");
  const loadDuplicates = () => import("$lib/views/Duplicates.svelte");
  const loadHealth = () => import("$lib/views/Health.svelte");
  const loadStats = () => import("$lib/views/Stats.svelte");
  const loadSettings = () => import("$lib/views/Settings.svelte");
  const loadWantToRead = () => import("$lib/views/WantToRead.svelte");
  const loadFiles = () => import("$lib/views/Files.svelte");
  const loadWelcome = () => import("$lib/views/Welcome.svelte");
  const loadMetaEditor = () => import("$lib/components/MetaEditor.svelte");
  const loadMatcher = () => import("$lib/components/Matcher.svelte");
  const loadUpdateSheet = () => import("$lib/components/UpdateSheet.svelte");
  const loadDropZone = () => import("$lib/components/DropZone.svelte");
  const loadFolderSheet = () => import("$lib/components/FolderSheet.svelte");
  const loadReviewSheet = () => import("$lib/components/ReviewSheet.svelte");
  const loadMoveSheet = () => import("$lib/components/MoveSheet.svelte");
  const loadActivityPanel = () => import("$lib/components/ActivityPanel.svelte");
  const loadStoppedSheet = () => import("$lib/components/StoppedSheet.svelte");
  const loadSharingSheet = () => import("$lib/components/SharingSheet.svelte");
  const loadReportHost = () => import("$lib/report/ReportHost.svelte");

  const route = $derived(nav.current);
  let refreshTimer: ReturnType<typeof setTimeout> | undefined;
  let refreshedAt = -4000;
  let refreshAt = 0;
  let shellReady = $state(false);
  const showActivity = $derived(
    files.panel || files.jobs.some((j) => (j.state === "paused" && j.note === "drive") || (j.state === "waiting" && j.note === "other-window")),
  );
  const showStopped = $derived(files.jobs.some((j) => j.state === "stopped" && !files.asked.includes(j.id)));

  onMount(() => {
    history.scrollRestoration = "manual";
    if (remote) {
      document.documentElement.classList.add("remote");
      door.check().catch(() => {});
      // No news reaches another device: what's shown is brought up to date when you come back to it.
      const back = () => document.visibilityState === "visible" && reader.id === null && lib.version++;
      document.addEventListener("visibilitychange", back);
      addEventListener("error", (e) => report(e.error ?? e.message));
      addEventListener("unhandledrejection", (e) => report(e.reason));
    }
    if (!remote) {
      // An action that failed with nothing to catch it (its reason comes from AionComics itself, as
      // text) is said in the bar along the bottom instead of nothing happening.
      // Problems are remembered too, for a report's "Recent errors".
      addEventListener("error", (e) => noteErrorEarly(e.error ?? e.message));
      addEventListener("unhandledrejection", (e) => {
        noteErrorEarly(e.reason);
        if (typeof e.reason !== "string" || !e.reason.trim()) return;
        const why = e.reason.trim().replace(/\s+/g, " ");
        sayTrouble(`That didn't work: ${why.length > 140 ? why.slice(0, 137) + "…" : why}`);
      });
    }
    const stopReady = watchReady();
    // A comic opened from Explorer: at launch, or while AionComics is already running.
    const openFile = (path: string) =>
      api.openPath(path).then((id) => openReader(id)).catch((e) => ((lib.notice = String(e)), (lib.noticeLabel = "Couldn't open")));

    // Consume the combined pre-warmed startup payload so boot uses a single IPC and never hits
    // the comics drive before first paint.
    if (!remote) {
      loadBoot().then((b) => {
        if (b) {
          lib.hasRoot = b.hasRoot;
          lib.scanning = b.scanning;
          beta.storyArcs = b.storyArcs;
          exposeTestHooks(b.testHome);
          if (b.openRequest) openFile(b.openRequest);
          return;
        }
        api.settings().then((s) => {
          lib.hasRoot = !!s.libraryRoot;
          lib.scanning = s.scanning;
          beta.storyArcs = !!s.options.storyArcs;
          exposeTestHooks(s.testHome);
        });
        api.takeOpenRequest().then((p) => p && openFile(p));
      });
    } else {
      api.settings().then((s) => {
        lib.hasRoot = !!s.libraryRoot;
        lib.scanning = s.scanning;
        beta.storyArcs = !!s.options.storyArcs;
        exposeTestHooks(s.testHome);
      });
    }

    // Defer non-critical background listeners, file-job polling, update checks, and crash/report
    // polling until after first paint so they never contend with Home rendering.
    const subs: Promise<() => void>[] = [];
    const timers: ReturnType<typeof setTimeout>[] = [];
    let live = true;
    const raf = requestAnimationFrame(() => {
      if (!live) return;
      shellReady = true;
      subs.push(
        listen("scan-started", () => (lib.scanning = true)),
        listen<number>("book-replaced", (e) => fileReplaced(e.payload)),
        listen<ScanStats | null>("library-changed", (e) => {
          const kept = e.payload?.keptMissing ?? 0;
          // Only a scan's own report means it's finished: covers worked out after one also send this,
          // and could otherwise end the wait for the next.
          if (e.payload) {
            lib.scanning = false;
            lib.notice = kept
              ? `${kept.toLocaleString()} books couldn't be found, so they were kept. Reconnect the drive and rescan.`
              : "";
            lib.noticeLabel = kept ? "Some books missing" : "";
          }
          if (!holding()) lib.version++;
        }),
        // Comic Vine details arrive one book at a time, about one a second. The first shows straight
        // away, and so do all of them on a series' page and the last one anywhere; other pages
        // refresh at most every few seconds.
        listen<{ comicId: number; left: number }>("metadata-changed", (e) => {
          if (holding()) return;
          const soon = nav.current.name === "series" || e.payload?.left === 0;
          const at = Math.max(performance.now(), refreshedAt + (soon ? 900 : 4000));
          if (refreshTimer && refreshAt <= at) return;
          clearTimeout(refreshTimer);
          refreshAt = at;
          refreshTimer = setTimeout(() => {
            refreshTimer = undefined;
            refreshedAt = performance.now();
            lib.version++;
          }, at - performance.now());
        }),
        listen("closing-shared", () => (sheets.closing = true)),
        listen<string>("open-file", (e) => openFile(e.payload)),
        listen<string>("scan-failed", (e) => {
          lib.scanning = false;
          lib.notice = e.payload;
          lib.noticeLabel = NOT_FOUND;
        }),
      );
      watchDrive();
      timers.push(setTimeout(() => live && startFiles().catch(() => {}), 300));
      // Opening a book doesn't wait for the reader itself.
      if (!remote) timers.push(setTimeout(() => live && warmComponent(loadReader), 200));
      timers.push(setTimeout(() => live && startUpdates().catch(() => {}), 900));
      if (!remote) {
        timers.push(
          setTimeout(() => {
            if (!live) return;
            import("$lib/report/report.svelte")
              .then((m) => {
                if (!live) return;
                m.checkCrash();
                m.watchReports();
              })
              .catch(() => {});
          }, 1500),
        );
      }
    });
    return () => {
      live = false;
      stopReady();
      cancelAnimationFrame(raf);
      timers.forEach((t) => clearTimeout(t));
      subs.forEach((p) => p.then((un) => un()));
    };
  });

  // Scans and arriving details refresh the library. Under an open book nobody sees it, so it waits
  // for the book to close, which refreshes it anyway: `held` is the version that was out of date, to
  // tell whether that has happened since.
  let held = -1;
  function holding() {
    if (reader.id === null) return false;
    held = lib.version;
    return true;
  }
  $effect(() => {
    if (reader.id !== null) return;
    untrack(() => {
      if (held === lib.version) lib.version++;
      held = -1;
    });
  });

  // The libraries, for Home and the side panel. If they don't come (a phone's Wi-Fi drops a
  // request now and then), ask again a few times rather than leave both without them.
  $effect(() => {
    const version = lib.version;
    let tries = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const apply = (n: { collections: typeof lib.collections; wanted: number; recentlyAdded?: typeof lib.recentlyAdded }) => {
      lib.collections = n.collections;
      lib.wanted = n.wanted;
      lib.recentlyAdded = n.recentlyAdded ?? [];
      lib.collectionsLoaded = true;
    };
    const load = () =>
      api
        .nav()
        .then(apply)
        .catch((e) => {
          if (++tries < 5 && !gate.locked) timer = setTimeout(load, 800 * tries);
          else report(e);
        });
    if (version === 0 && !remote) {
      loadBoot().then((b) => {
        if (lib.version !== version) return;
        if (b) apply(b.nav);
        else load();
      });
    } else {
      load();
    }
    return () => clearTimeout(timer);
  });

  // Gently pre-warm the first few publisher tabs (fitting inside MAX_PINNED) once the window has
  // settled so tabbing between publishers renders headers on frame 0 without evicting earlier picks.
  // While refreshes keep coming, as when details arrive every few seconds, wait for them to stop:
  // each one puts what was warmed out of date. Pointing at a tab still warms it at once.
  $effect(() => {
    if (remote || !lib.collectionsLoaded || !lib.collections.length) return;
    const version = lib.version;
    const ids = lib.collections.slice(0, 5).map((c) => c.id);
    let idx = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const step = () => {
      if (idx === 0) warmComponent(loadCollection);
      if (idx >= ids.length) return;
      if (reader.id !== null) {
        timer = setTimeout(step, 1500);
        return;
      }
      warmCollection(ids[idx++], version, "low");
      timer = setTimeout(step, 140);
    };
    timer = setTimeout(step, version === 0 ? 1600 : 10_000);
    return () => clearTimeout(timer);
  });

  // The library stays mounted under the reader; stop it scrolling meanwhile. Its scrollbar gutter goes
  // too, since nothing can paint over a gutter and the reader should reach the window's edge; padding
  // the same width keeps the covers where they were, for the flight back.
  $effect(() => {
    if (reader.id === null) return;
    const html = document.documentElement;
    const gutter = innerWidth - html.clientWidth;
    html.style.overflow = "hidden";
    html.style.scrollbarGutter = "auto";
    document.body.style.paddingRight = `${gutter}px`;
    return () => {
      html.style.overflow = "";
      html.style.scrollbarGutter = "";
      document.body.style.paddingRight = "";
    };
  });

  // How much of the window's left the side panel takes: pages make room, and the color wash at
  // their top reaches in under it. When the panel slides, the page is laid out once at its new
  // width and glides there as a whole: laying out a page of covers over again on every frame of
  // the slide made it stutter.
  let shown: boolean | null = null;
  $effect(() => {
    // On a phone the panel lies over the page, which keeps its whole width.
    const open = side.open && !!lib.hasRoot && !lib.welcoming && !viewport.narrow;
    document.documentElement.style.setProperty("--side-now", open ? "var(--side)" : "0px");
    const main = document.querySelector("main");
    // As long as the panel's own slide (--slow), so the two arrive together; not at all with animations off.
    if (shown !== null && shown !== open && main && motionMs(1, 1)) {
      const width = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--side")) || 0;
      main.animate([{ transform: `translateX(${open ? -width : width}px)` }, { transform: "none" }], {
        duration: motionMs(450, 650),
        easing: "cubic-bezier(0.2, 0.7, 0, 1)",
      });
    }
    shown = open;
  });

  // The light round the window's edge is drawn outside the page. The reader is dark in either theme.
  $effect(() => {
    const light = theme.current === "light" && reader.id === null;
    if (!remote) api.setEdge(light).catch(() => {});
  });

  // New page starts at the top; views restore the old position on Back once they've loaded.
  $effect(() => {
    void route;
    window.scrollTo(0, 0);
  });

  // On a phone, the panel goes away once you've picked where to go (or a book to read).
  $effect(() => {
    void route;
    void reader.id;
    if (viewport.narrow) side.open = false;
  });

  function onkey(e: KeyboardEvent) {
    // Report a bug: anywhere but over another box (the reader has its own key for it).
    if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === "f" && !remote && reader.id === null && !boxOpen()) {
      e.preventDefault();
      openBugReport();
      return;
    }
    if (reader.id !== null || search.open || boxOpen() || e.defaultPrevented) return;
    const typing = !!(e.target as HTMLElement)?.closest?.("input, textarea, select, [contenteditable]");
    const bare = !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey;
    if (bare && !typing && !menu.open && arrowNav(e, route.name !== "home")) {
      e.preventDefault();
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z" && undo.run && !typing) {
      e.preventDefault();
      takeBack();
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      search.open = true;
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "b") {
      e.preventDefault();
      toggleSide();
    } else if (e.altKey && e.key === "ArrowLeft") nav.back();
  }

  // With the drive away, pressing a cover swings the sign.
  function onpointerdown(e: PointerEvent) {
    if (away.now && (e.target as Element).closest?.("main :is(.cover, [data-nav], .unit, .play, .next)")) away.knocks++;
  }

  function onmouseup(e: MouseEvent) {
    if (e.button === 3 && reader.id === null) nav.back();
  }
</script>

<svelte:window onkeydown={onkey} {onmouseup} {onpointerdown} />

<PageScroll />
{#if !remote}<WindowEdge />{/if}
{#if remote && gate.locked}
  <Lazy load={loadDoor} />
{:else if remote && lib.hasRoot === false}
  <Lazy load={loadDoor} props={{ empty: true }} />
{:else if lib.hasRoot === false || lib.welcoming}
  <div class="bare" data-tauri-drag-region><WindowControls /></div>
  <Lazy load={loadWelcome} />
{:else}
  <!-- Out of reach of the keyboard and screen readers while a book is open over it. -->
  <div class="shell" inert={reader.id !== null}>
  <TopBar />
  {#if viewport.narrow && side.open}<button class="scrim" aria-label="Hide the side panel" onclick={toggleSide}></button>{/if}
  <SidePanel />
  {#key nav.visit}
    <main>
      {#if route.name === "home"}
        <Home />
      {:else if route.name === "collection"}
        <Lazy load={loadCollection} props={{ id: route.id }} />
      {:else if route.name === "series"}
        <Lazy load={loadSeries} props={{ id: route.id, book: route.book }} />
      {:else if route.name === "people"}
        <Lazy load={loadPeople} props={{ kind: route.kind, value: route.value }} />
      {:else if route.name === "duplicates"}
        <Lazy load={loadDuplicates} />
      {:else if route.name === "health"}
        <Lazy load={loadHealth} />
      {:else if route.name === "stats"}
        <Lazy load={loadStats} />
      {:else if route.name === "settings"}
        <Lazy load={loadSettings} />
      {:else if route.name === "wanted"}
        <Lazy load={loadWantToRead} />
      {:else if route.name === "files"}
        <Lazy load={loadFiles} />
      {/if}
    </main>
  {/key}
  </div>
{/if}

<p class="said" role="status">{away.now ? `${words(away.now).gone} ${words(away.now).todo}` : away.back ? words(away.back).back : ""}</p>

{#if reader.id !== null}
  <Lazy
    load={loadReader}
    props={{
      id: reader.id,
      onopen: (id: number) => {
        reader.from = null;
        reader.id = id;
      },
      onclose: () => {
        reader.id = null;
        reader.from = null;
      },
    }}
  />
{/if}

{#if search.open}<Lazy load={loadSearchOverlay} />{/if}
{#if sheets.editing !== null}{#key sheets.editing}<Lazy load={loadMetaEditor} props={{ id: sheets.editing }} />{/key}{/if}
{#if sheets.matching}<Lazy load={loadMatcher} props={{ seriesId: sheets.matching.seriesId, isManga: sheets.matching.isManga, name: sheets.matching.name, comicId: sheets.matching.comicId, comicIds: sheets.matching.comicIds, others: sheets.matching.others, label: sheets.matching.label, count: sheets.matching.count }} />{/if}
{#if menu.open}<Lazy load={loadContextMenu} />{/if}
{#if !remote && (shellReady || adding.newLibrary)}<Lazy load={loadDropZone} />{/if}
{#if !remote && sheets.folders}
  <Lazy load={loadFolderSheet} props={{ ...sheets.folders, onclose: () => (sheets.folders = null) }} />
{/if}
{#if !remote && files.review}<Lazy load={loadReviewSheet} />{/if}
{#if !remote && files.move}<Lazy load={loadMoveSheet} />{/if}
{#if !remote && showActivity}<Lazy load={loadActivityPanel} />{/if}
{#if !remote && showStopped}<Lazy load={loadStoppedSheet} />{/if}
{#if removing.target !== null}<Lazy load={loadRemoveBox} />{/if}
{#if undo.text}<Lazy load={loadUndoBar} />{/if}
{#if updates.sheet}<Lazy load={loadUpdateSheet} />{/if}
{#if sheets.closing}<Lazy load={loadSharingSheet} />{/if}
{#if !remote && reportShell.hostNeeded}<Lazy load={loadReportHost} />{/if}

<style>
  /* Only there to switch the page off under the reader; it adds no box of its own. */
  .shell {
    display: contents;
  }
  /* The closed sign's words, for screen readers only. */
  .said {
    position: fixed;
    top: 0;
    left: 0;
    clip-path: inset(50%);
    pointer-events: none;
    white-space: nowrap;
  }
  /* First run has no top bar, but the window still needs a place to drag from and its buttons. */
  .bare {
    position: fixed;
    inset: 0 0 auto 0;
    height: 64px;
    z-index: var(--z-bar);
    display: flex;
    justify-content: flex-end;
  }
  /* Under the panel on a phone: a tap beside it puts it away. */
  .scrim {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-side) - 1);
    background: rgb(0 0 0 / 0.4);
    cursor: default;
  }
  main {
    min-height: 100vh;
  }
  /* A new screen fades in as what's on it arrives (most wait for their data), not before. Opacity
     only: a moving page would throw off covers flying onto it. */
  main > :global(*) {
    animation: fade var(--page-fade) var(--ease) both;
  }
  /* Room for the side panel (see app.css); the page glides over when it slides (see above). */
  main {
    padding-left: var(--side-now);
  }
</style>
