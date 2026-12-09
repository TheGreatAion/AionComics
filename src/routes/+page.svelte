<script lang="ts">
  import { onMount } from "svelte";
  import { api, gate, remote, door, report, type ScanStats } from "$lib/api";
  import { listen } from "$lib/events";
  import Door from "$lib/components/Door.svelte";
  import { lib, menu, nav, openReader, reader, sayTrouble, search, sheets, takeBack, undo } from "$lib/state.svelte";
  import { boxOpen } from "$lib/modal";
  import { arrowNav } from "$lib/keynav";
  import ContextMenu from "$lib/components/ContextMenu.svelte";
  import DropZone from "$lib/components/DropZone.svelte";
  import UndoBar from "$lib/components/UndoBar.svelte";
  import Matcher from "$lib/components/Matcher.svelte";
  import MetaEditor from "$lib/components/MetaEditor.svelte";
  import RemoveBox from "$lib/components/RemoveBox.svelte";
  import SearchOverlay from "$lib/components/SearchOverlay.svelte";
  import TopBar from "$lib/components/TopBar.svelte";
  import SidePanel, { viewport, side, toggleSide } from "$lib/components/SidePanel.svelte";
  import WindowControls from "$lib/components/WindowControls.svelte";
  import Reader from "$lib/reader/Reader.svelte";
  import Collection from "$lib/views/Collection.svelte";
  import Home from "$lib/views/Home.svelte";
  import Series from "$lib/views/Series.svelte";
  import People from "$lib/views/People.svelte";
  import Stats from "$lib/views/Stats.svelte";
  import Duplicates from "$lib/views/Duplicates.svelte";
  import Health from "$lib/views/Health.svelte";
  import Settings from "$lib/views/Settings.svelte";
  import WantToRead from "$lib/views/WantToRead.svelte";
  import Files from "$lib/views/Files.svelte";
  import Welcome from "$lib/views/Welcome.svelte";
  import UpdateSheet from "$lib/components/UpdateSheet.svelte";
  import ActivityPanel from "$lib/components/ActivityPanel.svelte";
  import MoveSheet from "$lib/components/MoveSheet.svelte";
  import ReviewSheet from "$lib/components/ReviewSheet.svelte";
  import StoppedSheet from "$lib/components/StoppedSheet.svelte";
  import { exposeTestHooks, startFiles } from "$lib/files.svelte";
  import { motionMs } from "$lib/look.svelte";
  import { warmCollection } from "$lib/preload";
  import { startUpdates, updates } from "$lib/updates.svelte";

  const route = $derived(nav.current);
  let refreshTimer: ReturnType<typeof setTimeout> | undefined;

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
      addEventListener("unhandledrejection", (e) => {
        if (typeof e.reason !== "string" || !e.reason.trim()) return;
        const why = e.reason.trim().replace(/\s+/g, " ");
        sayTrouble(`That didn't work: ${why.length > 140 ? why.slice(0, 137) + "…" : why}`);
      });
    }
    startUpdates().catch(() => {});
    startFiles().catch(() => {});
    api.settings().then((s) => {
      lib.hasRoot = !!s.libraryRoot;
      lib.scanning = s.scanning;
      exposeTestHooks(s.testHome);
    });
    // A comic opened from Explorer: at launch, or while AionComics is already running.
    const openFile = (path: string) =>
      api.openPath(path).then((id) => openReader(id)).catch((e) => ((lib.notice = String(e)), (lib.noticeLabel = "Couldn't open")));
    api.takeOpenRequest().then((p) => p && openFile(p));
    const subs = [
      listen("scan-started", () => (lib.scanning = true)),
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
        lib.version++;
      }),
      // Comic Vine details arrive one book at a time; refresh the screen at most every few seconds.
      listen("metadata-changed", () => {
        if (refreshTimer) return;
        refreshTimer = setTimeout(() => {
          refreshTimer = undefined;
          lib.version++;
        }, 4000);
      }),
      listen<string>("open-file", (e) => openFile(e.payload)),
      listen<string>("scan-failed", (e) => {
        lib.scanning = false;
        lib.notice = e.payload;
        lib.noticeLabel = "Library not found";
      }),
    ];
    return () => subs.forEach((p) => p.then((un) => un()));
  });

  // The libraries, for Home and the side panel. If they don't come (a phone's Wi-Fi drops a
  // request now and then), ask again a few times rather than leave both without them.
  $effect(() => {
    void lib.version;
    let tries = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const load = () =>
      api
        .nav()
        .then((n) => {
          lib.collections = n.collections;
          lib.wanted = n.wanted;
          lib.recentlyAdded = n.recentlyAdded ?? [];
          lib.collectionsLoaded = true;
        })
        .catch((e) => {
          if (++tries < 5 && !gate.locked) timer = setTimeout(load, 800 * tries);
          else report(e);
        });
    load();
    return () => clearTimeout(timer);
  });

  // Gently pre-warm publisher tabs (data + next visit's letter covers and inked backdrop) once the
  // window has settled so tabbing between publishers renders headers on frame 0 even without hover.
  $effect(() => {
    if (remote || !lib.collectionsLoaded || !lib.collections.length) return;
    const version = lib.version;
    const ids = lib.collections.slice(0, 12).map((c) => c.id);
    let idx = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const step = () => {
      if (idx >= ids.length) return;
      if (reader.id !== null) {
        timer = setTimeout(step, 1500);
        return;
      }
      warmCollection(ids[idx++], version, "low");
      timer = setTimeout(step, 140);
    };
    timer = setTimeout(step, 1600);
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

  function onmouseup(e: MouseEvent) {
    if (e.button === 3 && reader.id === null) nav.back();
  }
</script>

<svelte:window onkeydown={onkey} {onmouseup} />

{#if remote && gate.locked}
  <Door />
{:else if remote && lib.hasRoot === false}
  <Door empty />
{:else if lib.hasRoot === false || lib.welcoming}
  <div class="bare" data-tauri-drag-region><WindowControls /></div>
  <Welcome />
{:else}
  <!-- Out of reach of the keyboard and screen readers while a book is open over it. -->
  <div class="shell" inert={reader.id !== null}>
  <TopBar />
  {#if viewport.narrow && side.open}<button class="scrim" aria-label="Hide the side panel" onclick={toggleSide}></button>{/if}
  <SidePanel />
  {#key nav.stack.length + JSON.stringify(route)}
    <main>
      {#if route.name === "home"}
        <Home />
      {:else if route.name === "collection"}
        <Collection id={route.id} />
      {:else if route.name === "series"}
        <Series id={route.id} book={route.book} />
      {:else if route.name === "people"}
        <People kind={route.kind} value={route.value} />
      {:else if route.name === "duplicates"}
        <Duplicates />
      {:else if route.name === "health"}
        <Health />
      {:else if route.name === "stats"}
        <Stats />
      {:else if route.name === "settings"}
        <Settings />
      {:else if route.name === "wanted"}
        <WantToRead />
      {:else if route.name === "files"}
        <Files />
      {/if}
    </main>
  {/key}
  </div>
{/if}

{#if reader.id !== null}
  <Reader
    id={reader.id}
    onopen={(id) => {
      reader.from = null;
      reader.id = id;
    }}
    onclose={() => {
      reader.id = null;
      reader.from = null;
    }}
  />
{/if}

<SearchOverlay />
{#if sheets.editing !== null}{#key sheets.editing}<MetaEditor id={sheets.editing} />{/key}{/if}
{#if sheets.matching}<Matcher seriesId={sheets.matching.seriesId} isManga={sheets.matching.isManga} name={sheets.matching.name} comicId={sheets.matching.comicId} comicIds={sheets.matching.comicIds} others={sheets.matching.others} label={sheets.matching.label} count={sheets.matching.count} />{/if}
<ContextMenu />
{#if !remote}<DropZone /><ReviewSheet /><MoveSheet /><ActivityPanel /><StoppedSheet />{/if}
<RemoveBox />
<UndoBar />
{#if updates.sheet}<UpdateSheet />{/if}

<style>
  /* Only there to switch the page off under the reader; it adds no box of its own. */
  .shell {
    display: contents;
  }
  /* First run has no top bar, but the window still needs a place to drag from and its buttons. */
  .bare {
    position: fixed;
    inset: 0 0 auto 0;
    height: 40px;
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
