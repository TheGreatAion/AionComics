<script module lang="ts">
  const FACE = '100px "Bebas Neue"';
  let ctx: CanvasRenderingContext2D | null = null;
  /** How wide a line is in the title's letters at `size`, spaced 0.03 of it apart. */
  const width = (text: string, size: number) => {
    ctx ??= document.createElement("canvas").getContext("2d")!;
    ctx.font = `${FACE}, "Geist Variable", system-ui, sans-serif`;
    return (ctx.measureText(text).width / 100 + text.length * 0.03) * size;
  };
</script>

<script lang="ts">
  import { fade } from "svelte/transition";
  import { motionMs } from "$lib/look.svelte";

  // Who did one part of a book, on one line: as many names as fit, then how many more there are.
  // Pointing at them, or pressing them, lists everyone. `line` is how wide the line is with its label.
  let { role, names, size, line }: { role: string; names: string[]; size: number; line: number } = $props();

  const here = document.fonts.check(FACE);
  let ready = $state(here);
  if (!here) document.fonts.load(FACE).then(() => (ready = true));

  const GAP = 0.35; // before the "+13", in parts of the size
  let room = $state(0);
  const fits = $derived.by(() => {
    void ready; // measured again once the letters are here
    if (!room) return names.length;
    let n = names.length;
    for (; n > 1; n--) {
      const more = names.length - n;
      const all = width(names.slice(0, n).join(", "), size) + (more ? width(`+${more}`, size) + GAP * size : 0);
      if (all <= room - 2) break;
    }
    return n;
  });
  const more = $derived(names.length - fits);

  let open = $state(false);
  let timer: number | undefined;
  let mouse = false;
  function enter(e: PointerEvent) {
    mouse = e.pointerType === "mouse";
    clearTimeout(timer);
    // Not when it only passes over them.
    if (mouse) timer = window.setTimeout(() => (open = true), 120);
  }
  function leave() {
    clearTimeout(timer);
    if (mouse) open = false;
  }
  function press(e: MouseEvent) {
    clearTimeout(timer);
    // A click is on its way to what pointing has opened; a key or a finger opens and closes it.
    open = mouse && e.detail > 0 ? true : !open;
  }
  function key(e: KeyboardEvent) {
    if (e.key !== "Escape" || !open) return;
    e.stopPropagation();
    open = false;
  }
  $effect(() => () => clearTimeout(timer));
</script>

<dd bind:clientWidth={room} style:font-size="{size}px">
  {#if more}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div onpointerenter={enter} onpointerleave={leave} onfocusout={() => (open = false)} onkeydown={key}>
      <button aria-expanded={open} aria-label="{role} by {names.slice(0, fits).join(', ')} and {more} more" onclick={press}>
        <span class="some">{names.slice(0, fits).join(", ")}</span><span class="more" style:margin-left="{GAP}em">+{more}</span>
      </button>
      {#if open}
        <div class="all" style:width="{line}px" style:left="{room - line}px" transition:fade={{ duration: motionMs(80, 140) }}>
          <section>
            <h2>{role} by</h2>
            <ul>
              {#each names as n}<li>{n}</li>{/each}
            </ul>
          </section>
        </div>
      {/if}
    </div>
  {:else}
    <span class="some" title={names.join(", ")}>{names.join(", ")}</span>
  {/if}
</dd>

<style>
  dd {
    position: relative;
    min-width: 0;
    margin: 0;
    font-family: var(--display);
    line-height: 1;
    letter-spacing: 0.03em;
    white-space: nowrap;
  }
  dd > div {
    width: fit-content;
    max-width: 100%;
  }
  button {
    display: flex;
    max-width: 100%;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    letter-spacing: inherit;
    cursor: default;
  }
  .some {
    display: block;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .more {
    flex: none;
    color: var(--text-2);
  }
  /* Everyone: a small panel under the line, over the pile of books too. The space above it belongs to it, so the pointer can
     cross to it. */
  .all {
    position: absolute;
    top: 100%;
    z-index: 26;
    padding-top: 10px;
  }
  section {
    padding: 16px 18px 14px;
    border: 3px solid var(--panel-line);
    background: var(--raised);
    box-shadow: var(--shadow-pop);
    color: var(--text);
  }
  h2 {
    margin: 0 0 10px;
    font: 400 20px/1 var(--display);
    letter-spacing: 0.04em;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
    columns: 3 120px;
    column-gap: 20px;
    font: 400 14px/24px var(--font);
    letter-spacing: 0;
  }
  li {
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
