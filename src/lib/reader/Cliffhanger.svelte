<script lang="ts">
  // A book opened while the comics drive is away: the panel it was left on, held like the end of an
  // issue. When the drive returns, the art eases into its place on the page, which opens under it.
  import { coverUrl, heldUrl, api, remote, type Held } from "$lib/api";
  import { away, words } from "$lib/away.svelte";
  import { motionMs } from "$lib/look.svelte";
  import { printed } from "$lib/titles";
  import Icon from "$lib/components/Icon.svelte";
  import WindowControls from "$lib/components/WindowControls.svelte";

  let { id, ready, onclose, ondone }: {
    id: number;
    /** The book is open underneath (or wouldn't open after all). */
    ready: boolean;
    onclose: () => void;
    /** The page has landed. */
    ondone: () => void;
  } = $props();

  /** A book nothing is known about: its cover, if there's one. */
  const NOTHING: Held = { series: "", label: "", pageCount: null, page: 0, shown: null, size: null, panel: null };
  let held = $state.raw<Held | null>(null);
  let vw = $state(0);
  let vh = $state(0);
  /** Its shape, when the picture is the cover (height / width). */
  let cover = $state(1.54);
  let drawn = $state(false);

  $effect(() => {
    const book = id;
    held = null;
    drawn = false;
    api.heldPage(book).catch(() => NOTHING).then((h) => book === id && (held = h));
  });

  // While the drive's out, its words; they stay as it was while the page comes back.
  let last = $state.raw(away.now ?? away.back);
  $effect(() => {
    if (away.now) last = away.now;
  });
  const say = $derived(last && words(last));
  const turned = $derived(!away.now);
  const page = $derived(held ? held.page + 1 : 1);

  const ratio = $derived(held?.size ? held.size[1] / held.size[0] : cover);
  // The part of the picture shown, in shares of it.
  const part = $derived(held?.panel ?? { x: 0, y: 0, w: 1, h: 1 });

  const TOP = 54;
  const CAPTION = 62; // over the art, half of it standing on the frame
  const FOOT = 84;
  /** The art: as large as the window takes, `part` of it filling the frame. */
  const frame = $derived.by(() => {
    if (!vw || !vh) return null;
    const room = { w: Math.min(vw * 0.9, 1500), h: Math.max(160, vh - TOP - CAPTION - FOOT) };
    const shape = (part.h / part.w) * ratio;
    const w = Math.min(room.w, room.h / shape);
    const h = w * shape;
    return { x: (vw - w) / 2, y: TOP + CAPTION + (room.h - h) / 2, w, h };
  });
  /** Where the whole page goes: as the reader shows one page, filling the height. */
  const whole = $derived.by(() => {
    const w = Math.min(vw, vh / ratio);
    return { x: (vw - w) / 2, y: (vh - w * ratio) / 2, w };
  });
  let landing = $state(false);
  const art = $derived.by(() => {
    if (!frame) return null;
    const pw = frame.w / part.w;
    const cut = `inset(${part.y * 100}% ${(1 - part.x - part.w) * 100}% ${(1 - part.y - part.h) * 100}% ${part.x * 100}%)`;
    const k = whole.w / pw;
    return landing
      ? { w: pw, transform: `translate(${whole.x}px, ${whole.y}px) scale(${k})`, cut: "inset(0% 0% 0% 0%)" }
      : { w: pw, transform: `translate(${frame.x - part.x * pw}px, ${frame.y - part.y * pw * ratio}px) scale(1)`, cut };
  });

  // "Then, suddenly..." is read before the page moves, and the page underneath is waited for.
  const READ_MS = 1150;
  const LAND_MS = 1100;
  const MOST_MS = 8000;
  let read = $state(false);
  let late = $state(false);
  $effect(() => {
    if (!turned) return void (read = late = landing = false);
    const timers = [setTimeout(() => (read = true), motionMs(READ_MS, READ_MS)), setTimeout(() => (late = true), MOST_MS)];
    return () => timers.forEach(clearTimeout);
  });
  $effect(() => {
    if (!turned || !read || !(ready || late)) return;
    landing = true;
    const t = setTimeout(() => ondone(), motionMs(LAND_MS, LAND_MS));
    return () => clearTimeout(t);
  });
</script>

<div class="cliff" class:landing bind:clientWidth={vw} bind:clientHeight={vh} role="group" aria-label={held ? `${printed(held.series)} ${held.label}` : "This book"}>
  <div class="bar" data-tauri-drag-region>
    <button class="ico" title="Back to library (Esc)" aria-label="Back to library" onclick={onclose}><Icon name="back" size={18} /></button>
    {#if held}
      <div class="tab">
        <span>{printed(held.series)} <em>{held.label}</em></span>
        {#if held.pageCount}<span class="fine">{page} <em>/ {held.pageCount}</em></span>{/if}
      </div>
    {/if}
    <div class="win">{#if !remote}<WindowControls />{/if}</div>
  </div>

  {#if held && art && frame && say}
    <img
      class:drawn
      src={held.shown === null ? coverUrl(id) : heldUrl(id, held.shown)}
      alt={held.shown === null ? "Its cover" : `Page ${held.shown + 1}`}
      draggable="false"
      style:width="{art.w}px"
      style:height="{art.w * ratio}px"
      style:transform={art.transform}
      style:clip-path={art.cut}
      onload={(e) => {
        const im = e.currentTarget as HTMLImageElement;
        if (im.naturalWidth) cover = im.naturalHeight / im.naturalWidth;
        drawn = true;
      }}
    />
    <div class="frame" style:left="{frame.x}px" style:top="{frame.y}px" style:width="{frame.w}px" style:height="{frame.h}px">
      <div class="box top" role="status">{turned ? "Then, suddenly..." : say.meanwhile}</div>
      <div class="box end">To be continued</div>
    </div>
    <p class="foot">{turned ? say.back : `${say.then} ${held.page > 0 ? `page ${page}` : "this book"} opens by itself.`}</p>
  {/if}
</div>

<style>
  .cliff {
    position: absolute;
    inset: 0;
    z-index: var(--rz-box);
    overflow: hidden;
    background: #000;
    transition: opacity 0.25s;
  }
  .bar {
    position: absolute;
    inset: 0 0 auto;
    z-index: 2;
    height: 54px;
    padding: 0 0 0 14px;
    display: grid;
    grid-template-columns: 1fr minmax(0, auto) 1fr;
    align-items: center;
    gap: 14px;
    transition: opacity 0.25s;
  }
  .bar .ico {
    justify-self: start;
  }
  .win {
    justify-self: end;
    align-self: stretch;
    display: flex;
  }
  .tab {
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 16px;
    font-size: var(--u-body);
    color: var(--r-bright);
    pointer-events: none;
  }
  .tab span:first-child {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tab .fine {
    flex: none;
    color: var(--r-bright);
  }
  .tab em {
    font-style: normal;
    color: var(--r-faint);
  }
  img {
    position: absolute;
    left: 0;
    top: 0;
    max-width: none;
    transform-origin: 0 0;
    opacity: 0;
    transition: opacity 0.3s;
  }
  img.drawn {
    opacity: 1;
  }
  .landing img {
    transition:
      transform 1.1s cubic-bezier(0.5, 0, 0.1, 1),
      clip-path 1.1s cubic-bezier(0.5, 0, 0.1, 1);
  }
  .frame {
    position: absolute;
    /* Outside the art, so none of it is covered. */
    outline: 5px solid var(--paper);
    transition: opacity 0.25s;
  }
  .landing :is(.frame, .foot, .bar) {
    opacity: 0;
  }
  .box {
    position: absolute;
    padding: 0.42em 0.6em 0.26em;
    border: 4px solid var(--paper-ink);
    font: 400 clamp(21px, 3vw, 38px) / 1 var(--display);
    letter-spacing: 0.03em;
    white-space: nowrap;
  }
  /* Narration, on the paper of a caption: over the art, clear of its own balloons. */
  .box.top {
    left: -5px;
    bottom: 100%;
    background: #f3e6b8;
    color: var(--paper-ink);
  }
  .box.end {
    right: -5px;
    bottom: -5px;
    background: var(--paper-ink);
    color: var(--paper);
    border-color: var(--paper);
  }
  .foot {
    position: absolute;
    inset: auto 24px 30px;
    text-align: center;
    font-size: var(--u-read);
    color: var(--text-2);
    transition: opacity 0.25s;
  }
  @media (max-width: 560px) {
    .box {
      font-size: 18px;
      border-width: 3px;
    }
  }
</style>
