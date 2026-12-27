<script lang="ts" module>
  // Solid icons on a 24px grid, drawn for AionComics so the reader's toolbar reads as one family:
  // each closed shape (a page, the bookmark, the play button) is filled, everything else is a
  // heavy line.
  const PATHS = {
    back: "M19 12H5M11 18l-6-6 6-6",
    strip: "M3 6h4v12H3zM10 6h4v12h-4zM17 6h4v12h-4z",
    goto: "M4 9h16M4 15h16M10 3 8 21M16 3l-2 18",
    fitHeight: "M12 3v18M9 6l3-3 3 3M9 18l3 3 3-3",
    fitWidth: "M3 12h18M6 9l-3 3 3 3M18 9l3 3-3 3",
    fitPage: "M7 3h10v18H7z",
    scroll: "M6 2h12v8H6zM6 14h12v8H6z",
    double: "M3 5h7.5v14H3zM13.5 5H21v14h-7.5z",
    doubleRtl: "M3 5h7.5v14H3zM13.5 5H21v14h-7.5zM8 10l-2 2 2 2",
    rotateLeft: "M3 12a9 9 0 1 0 2.6-6.4L3 8M3 3v5h5",
    rotateRight: "M21 12a9 9 0 1 1-2.6-6.4L21 8M21 3v5h-5",
    zoomIn: "M10.5 17.5a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4.5-4.5M7.5 10.5h6M10.5 7.5v6",
    zoomOut: "M10.5 17.5a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4.5-4.5M7.5 10.5h6",
    magnifier: "M10.5 17.5a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4.5-4.5M8 10.5a2.5 2.5 0 0 1 2.5-2.5",
    bookmark: "M6 3h12v18l-6-4.5L6 21z",
    bookmarkOutline: "M6 3h12v18l-6-4.5L6 21z",
    bookmarks: "M5 3h10v16l-5-3.8L5 19zM19 6v15",
    guided: "M3 8V3h5M16 3h5v5M21 16v5h-5M8 21H3v-5M9 9h6v6H9z",
    editPanels: "M3 3h18v18H3zM3 11h18M12 11v10",
    cutPanel: "M4 5.5h16v13H4zM14.5 2l-5 20",
    mergePanels: "M4 5.5h16v13H4zM12 9v.01M12 12v.01M12 15v.01",
    more: "M5 12h.01M12 12h.01M19 12h.01",
    fullscreen: "M8 3H3v5M16 3h5v5M21 16v5h-5M8 21H3v-5",
    exitFullscreen: "M3 8h5V3M21 8h-5V3M16 21v-5h5M3 16h5v5",
    minimize: "M5 12h14",
    maximize: "M5.5 5.5h13v13h-13z",
    restore: "M8.5 8.5h10v10h-10zM5.5 15.5v-10h10",
    close: "M6 6l12 12M18 6 6 18",
    // A gear with eight teeth and a hole through the middle.
    options: "M19.01 10.37L21.37 10.44L21.37 13.56L19.01 13.63L18.11 15.81L19.73 17.52L17.52 19.73L15.81 18.11L13.63 19.01L13.56 21.37L10.44 21.37L10.37 19.01L8.19 18.11L6.48 19.73L4.27 17.52L5.89 15.81L4.99 13.63L2.63 13.56L2.63 10.44L4.99 10.37L5.89 8.19L4.27 6.48L6.48 4.27L8.19 5.89L10.37 4.99L10.44 2.63L13.56 2.63L13.63 4.99L15.81 5.89L17.52 4.27L19.73 6.48L18.11 8.19zM15 12a3 3 0 1 0-6 0a3 3 0 1 0 6 0",
    search: "M10.5 17.5a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4.5-4.5",
    rescan: "M20 12a8 8 0 1 1-2.34-5.66M20 4v5h-5",
    folder: "M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2h8.5A1.5 1.5 0 0 1 21 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z",
    alert: "M12 3.5 2.5 20h19zM12 10v4.5M12 17.2v.01",
    key: "M8 20a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9zM11.2 12.3 20 3.5M16 7.5l3 3M13.5 10l2 2",
    check: "M5 12.5l4.5 4.5L19 7.5",
    edit: "M4 20h4L19 9l-4-4L4 16zM13.5 6.5l4 4",
    undo: "M9 14 4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 0 11H11",
    select: "M5 4h14a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1ZM8.5 12.5l2.5 2.5 4.5-5.5",
    files: "M5.5 17.5V3.5h9M8.5 6.5h7l4 4v10h-11z",
    update: "M20 12a8 8 0 1 1-2.6-5.9M20 3.5V8h-4.5M12 8.5v7M9 12.5l3 3 3-3",
    bin: "M4 7h16M9.5 7V4h5v3M6 7l1 13.5h10L18 7M10 11v6M14 11v6",
    arc: "M4 18c1.4-7.4 4.6-11 8-11s6.6 3.6 8 11M4 18h.01M12 7h.01M20 18h.01",
    move: "M4 12h14M13 6.5l5.5 5.5-5.5 5.5",
    pause: "M8.5 5v14M15.5 5v14",
    drive: "M3 14.5h18v5H3zM5 14.5 7 5h10l2 9.5M16.5 17h.01",
    lock: "M6 11h12v9.5H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
    fetch: "M7 17.5a4.5 4.5 0 0 1-.6-8.96A6 6 0 0 1 17.8 8 4 4 0 0 1 18 16M12 11v9M9 17l3 3 3-3",
    clock: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2",
    plus: "M12 5v14M5 12h14",
    unread: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z",
    reading: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7.5v9M15.5 9v6",
    arrived: "M12 4v10M7.5 9.5l4.5 4.5 4.5-4.5M4 15v5h16v-5",
    play: "M7 4.5v15l12-7.5z",
    arrowRight: "M5 12h14M13 6l6 6-6 6",
    star: "M12 3.6l2.55 5.2 5.75.84-4.16 4.05.98 5.72L12 16.7l-5.12 2.7.98-5.72L3.7 9.64l5.75-.84z",
    starPlus: "M10.5 5.2l2.1 4.3 4.75.7-3.44 3.35.81 4.73-4.22-2.22-4.25 2.22.81-4.73L3.6 10.2l4.75-.7zM19.5 2.5v5M17 5h5",
    external: "M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5",
    arrowLeft: "M19 12H5M11 6l-6 6 6 6",
    chevronLeft: "M15 6l-6 6 6 6",
    // A line climbing to an arrow: how your reading is going.
    stats: "M3.5 20.5h17M4 16l5-5 4 3.5 7-7.5M15.5 7H20v4.5",
    chevronRight: "M9 6l6 6-6 6",
    readLtr: "M12 6.5l5.5 5.5-5.5 5.5M5.5 6.5 11 12l-5.5 5.5",
    readDown: "M6.5 12l5.5 5.5 5.5-5.5M6.5 5.5 12 11l5.5-5.5",
    readRtl: "M12 6.5 6.5 12l5.5 5.5M18.5 6.5 13 12l5.5 5.5",
    prevBook: "M6 5v14M18 5.5v13L8.5 12z",
    nextBook: "M18 5v14M6 5.5v13l9.5-6.5z",
    shiftPairs: "M4 12h12M12 8l4 4-4 4M20 5v14",
    order: "M10 6h10M10 12h10M10 18h10M4 4.5l1.5-1v5M4 13.5a1.5 1.5 0 1 1 2.6 1L4 17.5h3",
    sidebar: "M4 4.5h16v15H4zM9.5 4.5v15",
    fullSize: "M4 4h16v16H4zM9 9h6v6H9z",
    theme: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 3v18",
    keyboard: "M3 6h18v12H3zM7 10h.01M11 10h.01M15 10h.01M8 14h8",
    phone: "M7 2.5h10v19H7zM11 18.5h2",
    // Reports: kinds of problem, ways to show one, and the marking-up tools.
    bug: "M8 9h8v6a4 4 0 0 1-8 0zM9.5 9V8a2.5 2.5 0 0 1 5 0v1M4 13h4M16 13h4M5 8l3 2M19 8l-3 2M5 19l3-2M19 19l-3-2M12 11v8",
    crashed: "M3 4h18v13H3zM9 21h6M12 17v4M9.5 8l5 5M14.5 8l-5 5",
    tag: "M3 12V4h8l9 9-8 8zM7.5 8h.01",
    layout: "M3 4h18v16H3zM3 9h18M9 9v11",
    // A cup with a heart on it: the Ko-fi page.
    cup: "M4 8h13v7a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4zM17 9.5h1.5a2.75 2.75 0 0 1 0 5.5H17M10.5 16c-1.9-1.3-2.7-2.1-2.7-3.2 0-1.5 2-1.8 2.7-.5.7-1.3 2.7-1 2.7.5 0 1.1-.8 1.9-2.7 3.2z",
    frown: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM8.5 16.5a4.5 4.5 0 0 1 7 0M9 10h.01M15 10h.01",
    idea: "M9 18h6M10 21h4M12 3a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2.1h5c0-.9.4-1.6 1-2.1A6 6 0 0 0 12 3z",
    camera: "M3 8h4l2-3h6l2 3h4v11H3zM12 16.5a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7z",
    pointer: "M5 3l14 7-6.2 1.8L11 18z",
    steps: "M10 6h10M10 12h10M10 18h10M4.5 6h.01M4.5 12h.01M4.5 18h.01",
    film: "M3 6h12v12H3zM15 10l6-3.5v11L15 14",
    clip: "M20 11.5l-8.2 8.2a5 5 0 0 1-7-7L13 4.5a3.3 3.3 0 0 1 4.7 4.7l-8.2 8.2a1.7 1.7 0 0 1-2.4-2.4L14.5 7.6",
    drawArrow: "M5 19L19 5M10 5h9v9",
    drawBox: "M4 6h16v12H4z",
    drawCircle: "M12 20a8 8 0 1 0 0-16 8 8 0 0 0 0 16z",
    pen: "M3 18c3-1 4-7 7.5-7S12 17 15 16.5 18.5 9 21 8",
    drawText: "M5 7V4h14v3M12 4v16M9 20h6",
    drawNumber: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM10.5 9l2-1.5V16",
    highlight: "M4 20h8M14.5 4.5l5 5L11 18H6v-5z",
    hide: "M4 4h5v5H4zM15 4h5v5h-5zM9.5 9.5h5v5h-5zM4 15h5v5H4zM15 15h5v5h-5z",
    crop: "M6 2v16h16M2 6h16v16",
    redo: "M15 14l5-5-5-5M20 9H9a5 5 0 0 0 0 10h3",
    send: "M21 3L3 10.5l7.5 3L14 21zM21 3l-10.5 10.5",
    download: "M12 4v11M7 10l5 5 5-5M5 20h14",
    help: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .9-1 1.6v.6M12 17h.01",
    eye: "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12zM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z",
    grip: "M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01",
    stop: "M7 7h10v10H7z",
    image: "M3 5h18v14H3zM3 16l5-5 4 4 3-3 6 6M15.5 9.5h.01",
  } as const;
  export type IconName = keyof typeof PATHS;

  // Shapes with lines drawn inside them (a panel divider, the "!" of a warning, a window frame)
  // stay outlines: filled, the inside would vanish.
  const OUTLINE = new Set<string>(["bookmarkOutline", "options", "sidebar", "editPanels", "cutPanel", "mergePanels", "alert", "maximize", "doubleRtl", "fullSize", "keyboard", "phone", "crashed", "tag", "layout", "camera", "drawBox", "image", "eye"]);

  // Each icon's pieces, and which are closed shapes to fill (curved ones, like a lens, stay lines).
  const PIECES = Object.fromEntries(
    Object.entries(PATHS).map(([name, d]) => [
      name,
      (d.match(/[Mm][^Mm]*/g) ?? []).map((p) => ({ d: p, fill: !OUTLINE.has(name) && /z\s*$/i.test(p.trim()) && !/a/i.test(p) })),
    ]),
  ) as Record<IconName, { d: string; fill: boolean }[]>;
</script>

<script lang="ts">
  // `stroke` is the line weight the icon was drawn at; solid icons carry half as much again.
  let { name, size = 18, stroke = 1.5 }: { name: IconName; size?: number; stroke?: number } = $props();
  const weight = $derived(name === "more" ? Math.max(2.6, stroke * 1.5 + 1.2) : stroke * 1.5);
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width={weight}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  {#each PIECES[name] as p, i (i)}
    {#if p.fill}
      <path d={p.d} fill="currentColor" stroke-width={weight * 0.6} />
    {:else}
      <path d={p.d} />
    {/if}
  {/each}
</svg>
