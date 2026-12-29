<script lang="ts">
  // Marking up a screenshot: arrows, boxes, circles, a pen, words, numbers, highlighting, hiding
  // (blurred for good in the picture that's sent) and cropping. Marks are kept with the report, so it
  // can be marked again later from the picture as it was taken.
  import { untrack } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import Sheet from "$lib/components/Sheet.svelte";
  import { keys } from "$lib/os";
  import Icon, { type IconName } from "$lib/components/Icon.svelte";
  import { addScreenshot, finishMarkup, rep, type Att, type Mark } from "./report.svelte";

  const att = untrack(() => $state.snapshot(rep.markup!)) as Att;
  let marks = $state<Mark[]>(att.marks ?? []);
  let undone: Mark[] = [];
  let note = $state(att.note);
  type Tool = "arrow" | "box" | "circle" | "pen" | "text" | "number" | "highlight" | "hide" | "crop";
  let tool = $state<Tool>("box");
  const COLORS = ["#f2c230", "#ffffff", "#e0483a"];
  let color = $state(COLORS[0]);
  const TOOLS: { id: Tool; icon: IconName; name: string; key: string }[] = [
    { id: "arrow", icon: "drawArrow", name: "Arrow", key: "a" },
    { id: "box", icon: "drawBox", name: "Box", key: "b" },
    { id: "circle", icon: "drawCircle", name: "Circle", key: "o" },
    { id: "pen", icon: "pen", name: "Pen", key: "p" },
    { id: "text", icon: "drawText", name: "Words", key: "t" },
    { id: "number", icon: "drawNumber", name: "Number", key: "n" },
    { id: "highlight", icon: "highlight", name: "Highlight", key: "h" },
    { id: "hide", icon: "hide", name: "Hide (blurred for good)", key: "x" },
  ];

  let img = $state<HTMLImageElement | null>(null);
  let W = $state(0);
  let H = $state(0);
  let canvas = $state<HTMLCanvasElement>();
  let area = $state<HTMLDivElement>();
  let aw = $state(0);
  let ah = $state(0);
  const fit = $derived.by(() => {
    if (!W || !aw || !ah) return { w: 0, h: 0, s: 1 };
    const s = Math.min(aw / W, ah / H);
    return { w: Math.round(W * s), h: Math.round(H * s), s };
  });

  const src = rep.thumbs[att.raw ?? att.name];
  {
    const el = new Image();
    el.onload = () => {
      W = el.naturalWidth;
      H = el.naturalHeight;
      img = el;
    };
    el.src = src;
  }

  const line = $derived(Math.max(3, Math.round(W / 420)));
  const nextNumber = $derived(marks.filter((m) => m.t === "number").length + 1);
  const crop = $derived(marks.findLast((m) => m.t === "crop") as Extract<Mark, { t: "crop" }> | undefined);

  // ---------- drawing ----------
  function pixelate(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number) {
    if (!img || w < 2 || h < 2) return;
    const block = Math.max(8, Math.round(Math.min(W, H) / 70));
    const t = document.createElement("canvas");
    t.width = Math.max(1, Math.round(w / block));
    t.height = Math.max(1, Math.round(h / block));
    t.getContext("2d")!.drawImage(img, x, y, w, h, 0, 0, t.width, t.height);
    ctx.save();
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(t, 0, 0, t.width, t.height, x, y, w, h);
    ctx.restore();
  }

  function norm(m: { x: number; y: number; w: number; h: number }) {
    return { x: Math.min(m.x, m.x + m.w), y: Math.min(m.y, m.y + m.h), w: Math.abs(m.w), h: Math.abs(m.h) };
  }

  function paint(ctx: CanvasRenderingContext2D, list: Mark[], live: boolean) {
    ctx.drawImage(img!, 0, 0);
    // Hidden parts first, so nothing drawn over them gives them away.
    for (const m of list) if (m.t === "hide") {
      const r = norm(m);
      pixelate(ctx, r.x, r.y, r.w, r.h);
      if (live) {
        ctx.save();
        ctx.setLineDash([line * 2, line * 1.5]);
        ctx.strokeStyle = "rgba(255,255,255,.7)";
        ctx.lineWidth = Math.max(1, line / 2);
        ctx.strokeRect(r.x, r.y, r.w, r.h);
        ctx.restore();
      }
    }
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    for (const m of list) {
      ctx.strokeStyle = ctx.fillStyle = m.c;
      ctx.lineWidth = line;
      if (m.t === "box") {
        const r = norm(m);
        ctx.strokeRect(r.x, r.y, r.w, r.h);
      } else if (m.t === "circle") {
        const r = norm(m);
        ctx.beginPath();
        ctx.ellipse(r.x + r.w / 2, r.y + r.h / 2, r.w / 2, r.h / 2, 0, 0, Math.PI * 2);
        ctx.stroke();
      } else if (m.t === "highlight") {
        const r = norm(m);
        ctx.save();
        ctx.globalAlpha = 0.35;
        ctx.fillRect(r.x, r.y, r.w, r.h);
        ctx.restore();
      } else if (m.t === "arrow") {
        const [x1, y1, x2, y2] = [m.x, m.y, m.x + m.w, m.y + m.h];
        const a = Math.atan2(y2 - y1, x2 - x1);
        const head = line * 5;
        ctx.beginPath();
        ctx.moveTo(x1, y1);
        ctx.lineTo(x2, y2);
        ctx.moveTo(x2 - head * Math.cos(a - 0.5), y2 - head * Math.sin(a - 0.5));
        ctx.lineTo(x2, y2);
        ctx.lineTo(x2 - head * Math.cos(a + 0.5), y2 - head * Math.sin(a + 0.5));
        ctx.stroke();
      } else if (m.t === "pen" && m.pts.length) {
        ctx.beginPath();
        ctx.moveTo(m.pts[0][0], m.pts[0][1]);
        for (const [x, y] of m.pts.slice(1)) ctx.lineTo(x, y);
        ctx.stroke();
      } else if (m.t === "text") {
        const size = Math.max(16, line * 6);
        ctx.font = `600 ${size}px "Geist Variable", sans-serif`;
        const w = ctx.measureText(m.text).width;
        const pad = size * 0.45;
        ctx.fillRect(m.x, m.y, w + pad * 2, size + pad * 1.4);
        ctx.fillStyle = m.c === "#ffffff" || m.c === "#f2c230" ? "#111" : "#fff";
        ctx.textBaseline = "top";
        ctx.fillText(m.text, m.x + pad, m.y + pad * 0.75);
      } else if (m.t === "number") {
        const r = Math.max(12, line * 4);
        ctx.beginPath();
        ctx.arc(m.x, m.y, r, 0, Math.PI * 2);
        ctx.fill();
        ctx.lineWidth = Math.max(2, line / 1.5);
        ctx.strokeStyle = "#111";
        ctx.stroke();
        ctx.fillStyle = m.c === "#e0483a" ? "#fff" : "#111";
        ctx.font = `700 ${r * 1.1}px "Geist Variable", sans-serif`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(String(m.n), m.x, m.y + r * 0.06);
        ctx.textAlign = "start";
      } else if (m.t === "crop" && live) {
        // Outside the crop is dimmed while marking; the picture sent leaves it out.
        const r = norm(m);
        ctx.save();
        ctx.fillStyle = "rgba(0,0,0,.6)";
        ctx.beginPath();
        ctx.rect(0, 0, W, H);
        ctx.rect(r.x, r.y, r.w, r.h);
        ctx.fill("evenodd");
        ctx.setLineDash([line * 3, line * 2]);
        ctx.strokeStyle = "#fff";
        ctx.lineWidth = Math.max(1, line / 2);
        ctx.strokeRect(r.x, r.y, r.w, r.h);
        ctx.restore();
      }
    }
  }

  let drawing = $state<Mark | null>(null);
  $effect(() => {
    if (!canvas || !img || !fit.w) return;
    const dpr = devicePixelRatio || 1;
    canvas.width = Math.round(fit.w * dpr);
    canvas.height = Math.round(fit.h * dpr);
    const ctx = canvas.getContext("2d")!;
    ctx.setTransform(fit.s * dpr, 0, 0, fit.s * dpr, 0, 0);
    paint(ctx, drawing ? [...marks, drawing] : marks, true);
  });

  function at(e: PointerEvent): [number, number] {
    const r = canvas!.getBoundingClientRect();
    return [Math.max(0, Math.min(W, ((e.clientX - r.left) / r.width) * W)), Math.max(0, Math.min(H, ((e.clientY - r.top) / r.height) * H))];
  }

  function add(m: Mark) {
    marks = tool === "crop" ? [...marks.filter((x) => x.t !== "crop"), m] : [...marks, m];
    undone = [];
  }

  let typing = $state<{ x: number; y: number; text: string } | null>(null);

  function down(e: PointerEvent) {
    if (e.button !== 0 || !img) return;
    const [x, y] = at(e);
    if (typing) commitText();
    if (tool === "text") {
      typing = { x, y, text: "" };
      requestAnimationFrame(() => document.querySelector<HTMLInputElement>(".mk-type")?.focus());
      return;
    }
    if (tool === "number") return add({ t: "number", c: color, x, y, n: nextNumber });
    canvas!.setPointerCapture(e.pointerId);
    drawing = tool === "pen" ? { t: "pen", c: color, pts: [[x, y]] } : { t: tool, c: color, x, y, w: 0, h: 0 };
  }
  function move(e: PointerEvent) {
    if (!drawing) return;
    const [x, y] = at(e);
    if (drawing.t === "pen") drawing = { ...drawing, pts: [...drawing.pts, [x, y]] };
    else if ("w" in drawing) drawing = { ...drawing, w: x - drawing.x, h: y - drawing.y };
  }
  function up() {
    const m = drawing;
    drawing = null;
    if (!m) return;
    const big = m.t === "pen" ? m.pts.length > 2 : "w" in m && (Math.abs(m.w) > 6 || Math.abs(m.h) > 6);
    if (big) add(m);
  }
  function commitText() {
    const t = typing;
    typing = null;
    if (t?.text.trim()) add({ t: "text", c: color, x: t.x, y: t.y, text: t.text.trim() });
  }

  function undo() {
    const m = marks.at(-1);
    if (!m) return;
    marks = marks.slice(0, -1);
    undone.push(m);
  }
  function redo() {
    const m = undone.pop();
    if (m) marks = [...marks, m];
  }

  /** The picture that's sent: marks drawn in, hidden parts blurred, cropped. */
  function flatten(): string {
    const full = document.createElement("canvas");
    full.width = W;
    full.height = H;
    paint(full.getContext("2d")!, marks, false);
    if (!crop) return full.toDataURL("image/png");
    const r = norm(crop);
    const out = document.createElement("canvas");
    out.width = Math.max(1, Math.round(r.w));
    out.height = Math.max(1, Math.round(r.h));
    out.getContext("2d")!.drawImage(full, r.x, r.y, r.w, r.h, 0, 0, out.width, out.height);
    return out.toDataURL("image/png");
  }

  async function done() {
    if (typing) commitText();
    await finishMarkup({ ...att, marks: $state.snapshot(marks) as Mark[], note: note.trim() || (marks.length ? "Marked up" : "As it was on screen") }, flatten());
  }

  async function cancel() {
    rep.markup = null;
    // A new picture not added after all is let go.
    const r = rep.report;
    if (r && att.raw && !r.atts.some((a) => a.name === att.name)) await invoke("report_remove_file", { id: r.id, name: att.raw }).catch(() => {});
  }

  async function again() {
    await cancel();
    addScreenshot();
  }

  function onkey(e: KeyboardEvent) {
    if (typing) {
      if (e.key === "Enter") (e.preventDefault(), commitText());
      else if (e.key === "Escape") (e.preventDefault(), (typing = null));
      return;
    }
    if ((e.target as HTMLElement)?.closest?.("input, textarea")) return;
    const k = e.key.toLowerCase();
    if ((e.ctrlKey || e.metaKey) && k === "z") (e.preventDefault(), e.shiftKey ? redo() : undo());
    else if ((e.ctrlKey || e.metaKey) && k === "y") (e.preventDefault(), redo());
    else if (e.key === "Escape") (e.preventDefault(), cancel());
    else if (e.ctrlKey || e.metaKey || e.altKey) return;
    else if (k === "c") tool = "crop";
    else {
      const t = TOOLS.find((x) => x.key === k);
      if (t) tool = t.id;
    }
  }
</script>

<svelte:window onkeydown={onkey} />

<Sheet label="Mark up the screenshot" caption="Screenshot" size="wide" tall top onclose={cancel} closeTitle="Leave it out">
  {#snippet head()}
    <div class="head">
      <div class="grow">
        <h2>Mark it up</h2>
        <p class="fine">Hidden parts are blurred for good before anything is sent.</p>
      </div>
      <div class="tools" role="toolbar" aria-label="Marks">
        {#each TOOLS as t (t.id)}
          <button class="ico" class:on={tool === t.id} title="{t.name} ({t.key.toUpperCase()})" aria-label={t.name} aria-pressed={tool === t.id} onclick={() => (tool = t.id)}><Icon name={t.icon} size={18} /></button>
        {/each}
        <hr />
        <button class="ico" class:on={tool === "crop"} title="Crop (C)" aria-label="Crop" aria-pressed={tool === "crop"} onclick={() => (tool = "crop")}><Icon name="crop" size={18} /></button>
        <hr />
        {#each COLORS as c (c)}
          <button class="sw" class:on={color === c} style:background={c} title="Color" aria-label="Color {c}" aria-pressed={color === c} onclick={() => (color = c)}></button>
        {/each}
        <hr />
        <button class="ico" title="Undo ({keys("Ctrl+Z")})" aria-label="Undo" disabled={!marks.length} onclick={undo}><Icon name="undo" size={18} /></button>
        <button class="ico" title="Redo ({keys("Ctrl+Y")})" aria-label="Redo" onclick={redo}><Icon name="redo" size={18} /></button>
      </div>
    </div>
  {/snippet}

  <div class="body">
    <div class="area" bind:this={area} bind:clientWidth={aw} bind:clientHeight={ah}>
      <div class="frame" style:width="{fit.w}px" style:height="{fit.h}px">
        <canvas
          bind:this={canvas}
          class={tool}
          style:width="{fit.w}px"
          style:height="{fit.h}px"
          onpointerdown={down}
          onpointermove={move}
          onpointerup={up}
          onpointercancel={up}
        ></canvas>
        {#if typing}
          <input
            class="mk-type"
            style:left="{typing.x * fit.s}px"
            style:top="{typing.y * fit.s}px"
            style:background={color}
            style:color={color === "#e0483a" ? "#fff" : "#111"}
            placeholder="Type, then Enter"
            bind:value={typing.text}
            onblur={commitText}
          />
        {/if}
      </div>
    </div>
    <input class="field" placeholder="What it shows, in a line" bind:value={note} maxlength="200" aria-label="What it shows" />
  </div>

  {#snippet foot()}
    <button class="link icon" onclick={again}><Icon name="camera" size={16} />Take it again</button>
    <span class="grow"></span>
    <span class="fine">Mark it up now, or later from the report</span>
    <button class="pill" onclick={done} disabled={!img}><Icon name="check" size={16} />Add to report</button>
  {/snippet}
</Sheet>

<style>
  .head {
    display: flex;
    align-items: flex-end;
    gap: 24px;
    flex-wrap: wrap;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 5px;
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    background: var(--bg);
  }
  .tools .ico {
    width: 36px;
    height: 36px;
  }
  .tools .ico.on {
    background: var(--text);
    color: var(--bg);
  }
  .tools hr {
    width: 1px;
    height: 24px;
    border: 0;
    background: var(--line);
    margin: 0 6px;
  }
  .sw {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    margin: 0 4px;
    box-shadow:
      0 0 0 2px var(--bg),
      0 0 0 3.5px var(--text-3);
  }
  .sw.on {
    box-shadow:
      0 0 0 2px var(--bg),
      0 0 0 3.5px var(--text);
  }
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 4px 34px 20px;
  }
  .area {
    flex: 1;
    min-height: 0;
    display: grid;
    place-items: center;
    background: #0b0b0b;
    border-radius: var(--r-sm);
    overflow: hidden;
  }
  .frame {
    position: relative;
  }
  canvas {
    display: block;
    cursor: crosshair;
    touch-action: none;
    box-shadow: 0 0 0 1px var(--line);
  }
  canvas.text {
    cursor: text;
  }
  .mk-type {
    position: absolute;
    min-width: 180px;
    padding: 6px 10px;
    border: 0;
    border-radius: 4px;
    font: 600 14px var(--font);
    outline: 2px solid #111;
  }
  .link.icon {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }
</style>
