<script lang="ts">
  import { menu, type MenuItem } from "$lib/state.svelte";
  import { tick } from "svelte";
  import Icon from "./Icon.svelte";

  let el = $state<HTMLDivElement>();
  let subEl = $state<HTMLDivElement>();
  let pos = $state({ x: 0, y: 0 });
  // The list open beside an item: which one, and where.
  let sub = $state<{ at: number; items: MenuItem[]; row: DOMRect; x: number; y: number } | null>(null);
  // What had the focus before the menu opened: it gets it back when the menu closes.
  let opener: HTMLElement | null = null;
  const close = () => {
    if (!menu.open) return;
    menu.open = false;
    if (opener?.isConnected && (!document.activeElement || document.activeElement === document.body || el?.contains(document.activeElement) || subEl?.contains(document.activeElement)))
      opener.focus({ preventScroll: true });
    opener = null;
  };
  const ticked = (items: MenuItem[]) => items.some((i) => i !== "separator" && i.checked !== undefined);
  const iconed = (items: MenuItem[]) => items.some((i) => i !== "separator" && !!i.icon);
  type Row = Exclude<MenuItem, "separator">;
  // The menu's most-used actions: a row of icons with words along its top.
  const quick = $derived(menu.items.filter((x): x is Row => x !== "separator" && !!x.quick));
  // The rest listed under it, with a separator only between two groups. Each keeps its place in
  // the menu, which is how the list beside an item is told apart.
  const listed = $derived.by(() => {
    const out: { item: MenuItem; i: number }[] = [];
    menu.items.forEach((item, i) => {
      if (item !== "separator" && item.quick) return;
      if (item === "separator" && (!out.length || out[out.length - 1].item === "separator")) return;
      out.push({ item, i });
    });
    while (out.length && out[out.length - 1].item === "separator") out.pop();
    return out;
  });

  // Keep the menu on screen near the window edges.
  $effect(() => {
    if (!menu.open || !el) return;
    const r = el.getBoundingClientRect();
    pos = {
      x: Math.max(8, Math.min(menu.x, window.innerWidth - r.width - 8)),
      y: Math.max(8, Math.min(menu.y, window.innerHeight - r.height - 8)),
    };
  });
  $effect(() => {
    if (!menu.open) sub = null;
  });

  // The keyboard goes into the menu as it opens, on its first item.
  $effect(() => {
    if (!menu.open || !el) return;
    if (!el.contains(document.activeElement)) {
      opener = document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : null;
      items(el)[0]?.focus({ preventScroll: true });
    }
  });

  const items = (m: HTMLElement | undefined) => (m ? [...m.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)')] : []);
  /** The item a list beside another opened from, to step back to it. */
  let parentRow: HTMLElement | null = null;

  // Beside the menu on the right, or on the left when there's no room; lined up with its item.
  $effect(() => {
    if (!sub || !subEl || !el) return;
    const m = el.getBoundingClientRect();
    const s = subEl.getBoundingClientRect();
    const x = m.right + s.width + 2 <= window.innerWidth - 8 ? m.right + 2 : m.left - s.width - 2;
    const y = Math.max(8, Math.min(sub.row.top - 6, window.innerHeight - s.height - 8));
    if (x !== sub.x || y !== sub.y) sub = { ...sub, x, y };
  });

  function openSub(at: number, list: MenuItem[], row: HTMLElement) {
    parentRow = row;
    if (sub?.at !== at) sub = { at, items: list, row: row.getBoundingClientRect(), x: -9999, y: 0 };
  }

  async function intoSub() {
    await tick();
    items(subEl)[0]?.focus({ preventScroll: true });
  }

  function onkey(e: KeyboardEvent) {
    if (!menu.open) return;
    const at = document.activeElement as HTMLElement | null;
    const inSub = !!subEl && !!at && subEl.contains(at);
    const list = items(inSub ? subEl : el);
    const i = at ? list.indexOf(at as HTMLButtonElement) : -1;
    const go = (n: number) => list[(n + list.length) % list.length]?.focus({ preventScroll: true });
    const done = () => (e.preventDefault(), e.stopImmediatePropagation());
    if (e.key === "Escape" || (e.key === "ArrowLeft" && inSub)) {
      done();
      if (sub) {
        sub = null;
        if (inSub) parentRow?.focus({ preventScroll: true });
      } else if (e.key === "Escape") close();
    } else if (e.key === "ArrowDown") (done(), go(i + 1));
    else if (e.key === "ArrowUp") (done(), go(i < 0 ? -1 : i - 1));
    else if (e.key === "Home") (done(), go(0));
    else if (e.key === "End") (done(), go(-1));
    else if (e.key === "ArrowRight" && at?.getAttribute("aria-haspopup")) {
      done();
      at.click();
      void intoSub();
    } else if (e.key === "Tab") (done(), close());
  }
</script>

<svelte:window onclick={close} onblur={close} onkeydowncapture={onkey} onresize={close} />

{#snippet row(item: Exclude<MenuItem, "separator">, ticks: boolean, at: number | null, icons: boolean)}
  <button
    role="menuitem"
    class:open={at !== null && sub?.at === at}
    disabled={item.disabled}
    aria-haspopup={item.items ? "menu" : undefined}
    aria-expanded={item.items ? sub?.at === at : undefined}
    onpointerenter={(e) => {
      if (at === null) return;
      if (item.items) openSub(at, item.items, e.currentTarget);
      else sub = null;
    }}
    onclick={(e) => {
      if (item.items) {
        e.stopPropagation();
        if (at !== null) openSub(at, item.items, e.currentTarget);
        // Opened with Enter or Space: the keyboard goes into the list.
        if (e.detail === 0) void intoSub();
        return;
      }
      close();
      item.action?.();
    }}
  >
    {#if icons}<span class="ic">{#if item.icon}<Icon name={item.icon} size={16} />{/if}</span>{/if}
    {#if ticks}<span class="tick">{item.checked ? "✓" : ""}</span>{/if}
    <span class="label">{item.label}</span>
    {#if item.hint}<span class="hint" class:val={!!item.items}>{item.hint}</span>{/if}
    {#if item.items}<span class="more"><Icon name="chevronRight" size={13} stroke={2} /></span>{/if}
  </button>
{/snippet}

{#if menu.open}
  <div class="menu" bind:this={el} style:left="{pos.x || menu.x}px" style:top="{pos.y || menu.y}px" role="menu">
    {#if quick.length}
      <div class="quick" style:grid-template-columns="repeat({quick.length}, minmax(0, 1fr))">
        {#each quick as q (q.label)}
          <button
            role="menuitem"
            title={q.label}
            disabled={q.disabled}
            onpointerenter={() => (sub = null)}
            onclick={() => {
              close();
              q.action?.();
            }}
          >
            {#if q.icon}<Icon name={q.icon} size={20} />{/if}
            <span>{q.short ?? q.label}</span>
          </button>
        {/each}
      </div>
    {/if}
    {#each listed as { item, i } (i)}
      {#if item === "separator"}
        <div class="sep"></div>
      {:else}
        {@render row(item, ticked(menu.items), i, iconed(menu.items))}
      {/if}
    {/each}
  </div>
  {#if sub}
    <div class="menu sub" bind:this={subEl} style:left="{sub.x}px" style:top="{sub.y}px" role="menu">
      {#each sub.items as item}
        {#if item === "separator"}
          <div class="sep"></div>
        {:else}
          {@render row(item, ticked(sub.items), null, iconed(sub.items))}
        {/if}
      {/each}
    </div>
  {/if}
{/if}

<style>
  .menu {
    position: fixed;
    z-index: var(--z-menu);
    min-width: 220px;
    max-height: calc(100vh - 16px);
    overflow-y: auto;
    padding: 6px;
    border-radius: var(--r-lg);
    background: var(--menu);
    box-shadow:
      0 0 0 1px var(--line),
      var(--shadow-pop);
    animation: open var(--quick) var(--ease);
  }
  .menu.sub {
    z-index: calc(var(--z-menu) + 1);
    min-width: 180px;
    animation: none;
  }
  .menu::-webkit-scrollbar-thumb {
    border-color: var(--menu);
  }
  @keyframes open {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
  button {
    display: flex;
    align-items: baseline;
    gap: 10px;
    width: 100%;
    text-align: left;
    padding: 6px 10px;
    border-radius: var(--r-sm);
    font-size: var(--u-body);
    color: var(--cap);
  }
  button:hover:not(:disabled),
  button:focus-visible,
  button.open {
    background: rgb(var(--fg) / 0.08);
    color: var(--text);
  }
  /* Inside the row, so the menu's edge doesn't cut it off. */
  button:focus-visible {
    outline-offset: -2px;
  }
  button:disabled {
    color: var(--text-3);
    cursor: default;
  }
  .tick {
    width: 12px;
    flex: none;
    font-size: 12px;
  }
  .label {
    flex: 1;
    white-space: nowrap;
  }
  .hint {
    margin-left: 24px;
    font-family: var(--mono);
    font-size: 12px;
    color: var(--text-3);
    white-space: nowrap;
  }
  .hint.val {
    margin-left: 16px;
    font-family: inherit;
    font-size: 12px;
  }
  .more {
    align-self: center;
    display: flex;
    margin-right: -4px;
    color: var(--text-3);
  }
  /* An icon beside an item, quiet until it's pointed at. */
  .ic {
    align-self: center;
    display: flex;
    width: 16px;
    flex: none;
    color: var(--text-3);
  }
  button:hover:not(:disabled) .ic {
    color: var(--text);
  }
  /* The most-used actions along the top: an icon each, its word under it. */
  .quick {
    display: grid;
    gap: 2px;
    padding: 0 0 6px;
    margin-bottom: 5px;
    border-bottom: 1px solid var(--line);
  }
  .quick:last-child {
    margin-bottom: 0;
    padding-bottom: 0;
    border-bottom: none;
  }
  .quick button {
    flex-direction: column;
    align-items: center;
    gap: 6px;
    min-width: 58px;
    padding: 9px 4px 7px;
    color: var(--text-2);
    font-size: 12px;
    line-height: 1.15;
    text-align: center;
    white-space: nowrap;
  }
  .quick button :global(svg) {
    color: var(--text);
  }
  .sep {
    height: 1px;
    margin: 5px 6px;
    background: var(--line);
  }
</style>
