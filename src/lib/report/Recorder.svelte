<script lang="ts">
  // Doing it again while AionComics watches: either writing down the clicks and keys as steps (never
  // what's typed), or a short clip of the window, 30 seconds at most, no sound.
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, untrack } from "svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { nav, reader } from "$lib/state.svelte";
  import { live } from "$lib/reader/live.svelte";
  import { pretty, chord } from "$lib/reader/keys";
  import { addClip, addSteps, placeName, rep } from "./report.svelte";
  import { describe } from "./describe";

  const mode = untrack(() => rep.tool) as "steps" | "clip";
  const MOST = 30;

  // ---------- steps ----------
  let steps = $state<string[]>([]);
  let typingIn: Element | null = null;
  function note(s: string) {
    // The same thing twice in a row (holding an arrow, say) is written once, with a count.
    const last = steps.at(-1);
    const m = last?.match(/^(.*) \((\d+) times\)$/);
    if (last === s) steps[steps.length - 1] = `${s} (2 times)`;
    else if (m && m[1] === s) steps[steps.length - 1] = `${s} (${Number(m[2]) + 1} times)`;
    else steps.push(s);
    if (steps.length > 200) steps.shift();
  }

  function onclick(e: MouseEvent, how = "Clicked") {
    const el = e.target as Element;
    if (!el?.closest || el.closest(".rp-rec")) return;
    const field = el.closest("input, textarea, [contenteditable]");
    if (field && !(field instanceof HTMLInputElement && ["checkbox", "radio", "range", "button"].includes(field.type))) return;
    const hit = el.closest("button, a, [role], input, select, label, img, li, h1, h2, h3") ?? el;
    const [where, name] = (() => {
      const d = describe(hit);
      return d.length > 1 ? [d[0], d[1]] : ["", d[0]];
    })();
    note(`${how} "${name}"${where ? ` in ${where}` : ""}`);
  }
  const oncontext = (e: MouseEvent) => onclick(e, "Right-clicked");

  function onkey(e: KeyboardEvent) {
    if (["Control", "Shift", "Alt", "Meta"].includes(e.key) || (e.target as Element)?.closest?.(".rp-rec")) return;
    const field = (e.target as Element)?.closest?.("input, textarea, select, [contenteditable]");
    if (field) {
      // Typing is written down as having typed, never what.
      if (typingIn !== field && e.key.length === 1) {
        typingIn = field;
        note(`Typed in "${describe(field).at(-1)}"`);
      }
      if (e.key === "Enter") note("Pressed Enter");
      return;
    }
    typingIn = null;
    note(`Pressed ${pretty(chord(e))}`);
  }

  // Where you went and what page you're on, as they change.
  let lastPlace = untrack(placeName);
  let lastBook = untrack(() => reader.id);
  let lastPage = untrack(() => live.c?.page ?? -1);
  $effect(() => {
    if (mode !== "steps") return;
    void nav.current;
    const place = placeName();
    const book = reader.id;
    const c = live.c;
    const page = c?.page ?? -1;
    untrack(() => {
      if (book !== lastBook && book !== null && c?.info) note(`Opened ${c.info.comic.seriesName} ${c.info.comic.label}`.trim());
      else if (place !== lastPlace) note(`Went to ${place}`);
      else if (book !== null && page !== lastPage && page >= 0) note(`Went to page ${page + 1}`);
      lastPlace = place;
      lastBook = book;
      lastPage = page;
    });
  });

  // ---------- clip ----------
  let seconds = $state(0);
  let trouble = $state("");
  let recorder = $state.raw<MediaRecorder | null>(null);
  let stream: MediaStream | null = null;
  let chunks: Blob[] = [];
  let started = 0;
  let timer: ReturnType<typeof setInterval> | undefined;

  let disposed = false;
  let frameTimer: ReturnType<typeof setTimeout> | undefined;
  async function startClip() {
    // Only the page itself is captured. Never ask for a desktop or another app.
    const canvas = document.createElement("canvas");
    const ctx = canvas.getContext("2d")!;
    const frame = async () => {
      const img = new Image();
      img.src = await invoke<string>("report_screenshot");
      await img.decode();
      if (disposed) return;
      if (!stream) {
        const scale = Math.min(1, 1600 / img.width, 1200 / img.height);
        canvas.width = Math.round(img.width * scale);
        canvas.height = Math.round(img.height * scale);
        stream = canvas.captureStream(10);
      }
      ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
      frameTimer = setTimeout(() => frame().catch(stop), 85);
    };
    try {
      await frame();
      if (disposed || !stream) return;
    } catch (e) {
      trouble = (e as Error)?.name === "NotAllowedError" ? "No clip was started." : `A clip can't be recorded here (${(e as Error)?.message || e}). Use Record my steps, or add a clip you made yourself.`;
      return;
    }
    const type = ["video/webm;codecs=vp9", "video/webm;codecs=vp8", "video/webm", "video/mp4"].find((t) => MediaRecorder.isTypeSupported(t));
    recorder = new MediaRecorder(stream, { mimeType: type, videoBitsPerSecond: 2_500_000 });
    recorder.ondataavailable = (e) => e.data.size && chunks.push(e.data);
    recorder.onstop = () => {
      stream?.getTracks().forEach((t) => t.stop());
      const took = (Date.now() - started) / 1000;
      addClip(new Blob(chunks, { type: type?.split(";")[0] ?? "video/webm" }), took);
    };

    recorder.start(1000);
    started = Date.now();
    timer = setInterval(() => {
      seconds = Math.floor((Date.now() - started) / 1000);
      if (seconds >= MOST) stop();
    }, 250);
  }

  function stop() {
    clearInterval(timer);
    disposed = true;
    clearTimeout(frameTimer);
    if (mode === "steps") return addSteps($state.snapshot(steps));
    if (recorder && recorder.state !== "inactive") recorder.stop();
    else cancel();
  }

  function cancel() {
    clearInterval(timer);
    disposed = true;
    clearTimeout(frameTimer);
    if (recorder) {
      recorder.onstop = null;
      if (recorder.state !== "inactive") recorder.stop();
    }
    stream?.getTracks().forEach((t) => t.stop());
    rep.tool = null;
    rep.hidden = false;
  }

  onMount(() => {
    if (mode === "clip") startClip();
    else {
      addEventListener("click", onclick, true);
      addEventListener("contextmenu", oncontext, true);
      addEventListener("keydown", onkey, true);
    }
    return () => {
      removeEventListener("click", onclick, true);
      removeEventListener("contextmenu", oncontext, true);
      removeEventListener("keydown", onkey, true);
      clearInterval(timer);
      disposed = true;
      clearTimeout(frameTimer);
      stream?.getTracks().forEach((t) => t.stop());
    };
  });

  const clock = (s: number) => `0:${String(s).padStart(2, "0")}`;
</script>

<div class="rp-rec rp-glass rp-hide-shot" role="status">
  {#if mode === "steps" && steps.length}
    <ol>
      {#each steps.slice(-6) as s, i (steps.length - 6 + i)}<li><span class="n">{Math.max(0, steps.length - 6) + i + 1}</span>{s}</li>{/each}
    </ol>
  {/if}
  <div class="bar">
    {#if trouble}
      <Icon name="alert" size={18} />
      <div class="grow"><small>{trouble}</small></div>
      <button class="pill small" onclick={cancel}>Close</button>
    {:else}
      <span class="live"></span>
      <div class="grow">
        {#if mode === "steps"}
          <b>Writing down your steps</b><br /><small>Clicks and keys in AionComics only, never what you type</small>
        {:else if recorder}
          <b>Recording the window</b><br /><small>{clock(seconds)} of {clock(MOST)} · no sound</small>
        {:else}
          <b>Starting a clip</b><br /><small>Only the AionComics window is recorded</small>
        {/if}
      </div>
      <button class="ico" title="Throw it away" aria-label="Throw it away" onclick={cancel}><Icon name="close" size={15} /></button>
      <button class="pill small" onclick={stop}><Icon name="stop" size={14} />Stop</button>
    {/if}
  </div>
</div>

<style>
  .rp-rec {
    position: fixed;
    right: 24px;
    bottom: 52px;
    z-index: calc(var(--z-top) + 10);
    width: 400px;
    border-radius: 14px;
    overflow: hidden;
    font-size: 14px;
    background: rgb(20 20 20 / 0.94);
    backdrop-filter: blur(20px);
    box-shadow:
      0 0 0 1px rgb(255 255 255 / 0.1),
      0 20px 50px rgb(0 0 0 / 0.6);
  }
  ol {
    margin: 0;
    list-style: none;
    padding: 12px 18px 10px 18px;
    font-size: var(--u-body);
    line-height: 1.85;
    color: var(--text-2);
    border-bottom: 1px solid var(--line);
  }
  ol li {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  ol li:last-child {
    color: var(--text);
    font-weight: 500;
  }
  .n {
    display: inline-block;
    min-width: 24px;
    color: var(--text-3);
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 12px 12px 18px;
  }
  .grow {
    flex: 1;
    min-width: 0;
    line-height: 1.35;
  }
  b {
    font-weight: 600;
  }
  small {
    color: var(--text-3);
    font-size: 12px;
  }
  .live {
    flex: none;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 0 0 4px rgb(255 255 255 / 0.18);
    animation: pulse 1.6s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.4;
    }
  }
  .pill {
    background: #ececec;
    color: #111;
  }
  .ico {
    color: var(--text-2);
  }
</style>
