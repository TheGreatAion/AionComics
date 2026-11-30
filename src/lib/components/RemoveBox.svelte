<script lang="ts">
  // Taking books, a series or a library out, always asked first. Hiding leaves the files alone and
  // can be undone in Settings. Deleting is looked over before you say yes: only the book files go,
  // into the Recycle Bin, and only when it has room for all of them without pushing anything out
  // (a full Recycle Bin quietly deletes its oldest things for good). Anything big needs its name
  // typed. Then it's a job, with Undo.
  import { api, type DeleteCheck } from "$lib/api";
  import { bytes } from "$lib/files.svelte";
  import { removing } from "$lib/manage.svelte";
  import { lib, nav, undoableWith } from "$lib/state.svelte";
  import { untrack } from "svelte";
  import Icon from "./Icon.svelte";

  let step = $state<"choose" | "delete">("choose");
  let check = $state<DeleteCheck | null>(null);
  let typed = $state("");
  let busy = $state(false);
  let error = $state("");
  const t = $derived(removing.target);

  $effect(() => {
    const now = removing.target;
    step = "choose";
    check = null;
    typed = "";
    error = "";
    if (now?.deleteNow) untrack(toDelete);
  });

  function close() {
    removing.target = null;
  }
  async function hide() {
    if (!t || busy) return;
    busy = true;
    error = "";
    try {
      await api.hideBooks(t);
      const leaves = t.leaves;
      close();
      lib.version++;
      if (leaves) nav.root({ name: "home" });
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  async function toDelete() {
    if (!t) return;
    step = "delete";
    error = "";
    try {
      check = await api.deleteCheck(t);
    } catch (e) {
      error = String(e);
    }
  }
  const nameOk = $derived(!check?.typed || typed.trim().toLowerCase() === (t?.title ?? "").trim().toLowerCase());
  const canDelete = $derived(!!check && check.fits && check.answers && nameOk && !busy);
  async function del() {
    if (!t || !check || !canDelete) return;
    busy = true;
    error = "";
    const target = { books: t.books, series: t.series, library: t.library };
    const title = t.title;
    const n = check.books;
    try {
      const leaves = t.leaves;
      await undoableWith(
        `${title}: ${n} ${n === 1 ? "book" : "books"} moved to the Recycle Bin`,
        () => api.queueDelete(target, title),
        (job) => api.queueUndo({ job }, title).then(() => {}),
      );
      close();
      if (leaves) nav.root({ name: "home" });
    } catch (e) {
      error = String(e) === "too-big" ? "It no longer fits in the Recycle Bin, so nothing was deleted." : String(e);
    } finally {
      busy = false;
    }
  }
  function keys(e: KeyboardEvent) {
    if (t && e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      if (step === "delete" && !t.deleteNow) step = "choose";
      else close();
    }
  }
  function focus(el: HTMLElement) {
    el.focus();
  }
  const binSize = $derived(check?.bin.capacity ? bytes(check.bin.capacity) : "");
  const binOn = $derived(check?.bin.letter || "this drive");
  const times = $derived(check?.bin.capacity ? Math.round(check.bytes / check.bin.capacity) : 0);
</script>

<svelte:window onkeydowncapture={keys} />

{#if t}
  <div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && close()}>
    {#if step === "choose"}
      <div class="card" role="dialog" aria-modal="true" aria-label="Remove {t.title}">
        <h2>Remove {t.title}</h2>
        <p class="detail fine">{t.detail}</p>
        <button class="way" disabled={busy} use:focus onclick={hide}>
          <Icon name="close" size={16} />
          <span>Hide it<small>Its files stay where they are. Put it back any time in Settings.</small></span>
        </button>
        <button class="way" disabled={busy} onclick={toDelete}>
          <Icon name="bin" size={16} />
          <span>Delete it<small>Its book files go to the Recycle Bin, if it has room. You'll see what goes first.</small></span>
        </button>
        {#if error}<p class="err"><Icon name="alert" size={14} />{error}</p>{/if}
        <div class="choices"><button class="link" onclick={close}>Cancel</button></div>
      </div>
    {:else}
      <div class="sheet" role="dialog" aria-modal="true" aria-label="Delete {t.title}">
        <div class="caption">Delete</div>
        {#if t.deleteNow}
          <button class="ico x" title="Close (Esc)" aria-label="Close" onclick={close}><Icon name="close" size={16} /></button>
        {:else}
          <button class="ico x" title="Back (Esc)" aria-label="Back" onclick={() => (step = "choose")}><Icon name="close" size={16} /></button>
        {/if}
        <div class="head">
          <h2 class="big">{t.title}</h2>
          <p class="fine">
            {#if check}{check.books.toLocaleString()} {check.books === 1 ? "book" : "books"} · {bytes(check.bytes)}{check.library ? " · the whole library" : ""}{:else}{t.detail}{/if}
          </p>
        </div>
        <div class="body">
          {#if !check}
            <p class="fine">{error || "Looking it over…"}</p>
          {:else if !check.answers}
            <h4><Icon name="alert" size={14} />The drive isn't answering</h4>
            <p class="say">The drive with your comics didn't answer, so nothing can be deleted right now. Plug it in or wake it, then try again.</p>
          {:else if !check.fits}
            <h4><Icon name="alert" size={14} />Can't go in the Recycle Bin</h4>
            {#if check.bin.missing === "none"}
              <p class="say">{binOn} has no Recycle Bin, so deleting from it would be for good. AionComics won't do that.</p>
            {:else if check.bin.missing === "off"}
              <p class="say">The Recycle Bin is turned off for {binOn}, so deleting from it would be for good. AionComics won't do that.</p>
            {:else}
              <p class="say">
                {binOn}'s Recycle Bin holds {binSize}{check.bin.used ? `, and ${bytes(check.bin.used)} is in it already` : ""}. When it's full, Windows
                quietly deletes the oldest things in it for good to make room, so {check.bytes > (check.bin.capacity ?? 0) ? `most of ${t.title}` : "things already in it"} would be gone with no way back. AionComics won't do that.
              </p>
              <div class="meter"><i style:width="{Math.min(100, ((check.bin.capacity ?? 0) / Math.max(1, check.bytes)) * 100)}%"></i></div>
              <div class="legend">
                <span>Recycle Bin on {binOn} · {binSize}</span><span>{t.title} · {bytes(check.bytes)}{times >= 2 ? `, about ${times} times that` : ""}</span>
              </div>
            {/if}
            <h4>What you can do</h4>
            <div class="checks">
              <div class="ck"><span class="i"><Icon name="check" size={13} /></span><div>Hide it<div class="d">Takes it out of the app and leaves every file where it is. Put it back any time from Settings.</div></div></div>
              {#if check.library || (t.series && check.books > 1)}
                <div class="ck"><span class="i"><Icon name="check" size={13} /></span><div>Delete it a {check.library ? "series" : "few books"} at a time<div class="d">Each part checked against the Recycle Bin as it goes, emptying the bin in between.</div></div></div>
              {/if}
              <div class="ck"><span class="i"><Icon name="check" size={13} /></span><div>Delete it yourself in Explorer<div class="d">AionComics notices and keeps the books' details for 30 days in case it was a mistake.</div></div></div>
            </div>
          {:else}
            <h4>Before it goes</h4>
            <div class="checks">
              <div class="ck">
                <span class="i"><Icon name="check" size={13} /></span>
                <div>Fits in the Recycle Bin on {binOn}<div class="d">It holds {binSize} and has room for {bytes(check.bytes)}, so nothing already in it is pushed out.</div></div>
              </div>
              {#if check.read}
                <div class="ck">
                  <span class="i"><Icon name="check" size={13} /></span>
                  <div>You've read or started {check.read} of {check.books === 1 ? "it" : "these"}<div class="d">Your reading history is kept, and if you put {check.books === 1 ? "it" : "them"} back within 30 days, {check.books === 1 ? "it comes" : "they come"} back with {check.books === 1 ? "its" : "their"} place and details.</div></div>
                </div>
              {/if}
            </div>
            {#if check.othersCount}
              <p class="stays">
                <b>Only the {check.books === 1 ? "book file goes" : `${check.books.toLocaleString()} book files go`}.</b>
                {check.othersCount === 1 ? "1 other file" : `${check.othersCount} other files`} in {check.library ? "its folders" : "the folder"}
                {check.othersCount === 1 ? "stays where it is" : "stay where they are"} ({check.others.join(", ")}{check.othersCount > check.others.length ? ", …" : ""}).
              </p>
            {/if}
            {#if check.typed}
              <label class="type">Type <b>{t.title}</b> to delete<input bind:value={typed} use:focus spellcheck="false" onkeydown={(e) => e.key === "Enter" && del()} /></label>
            {/if}
          {/if}
          {#if error && check}<p class="err"><Icon name="alert" size={14} />{error}</p>{/if}
        </div>
        <div class="foot">
          <span class="fine">Hiding it instead keeps the files and takes it out of the app.</span>
          <span class="grow"></span>
          {#if check && check.fits && check.answers}
            <button class="link" onclick={hide}>Hide instead</button>
            <button class="pill" disabled={!canDelete} onclick={del}><Icon name="bin" size={15} />Delete {check.books.toLocaleString()} {check.books === 1 ? "book" : "books"}</button>
          {:else}
            <button class="link" onclick={close}>Cancel</button>
            <button class="pill" disabled={busy} onclick={hide}><Icon name="close" size={15} />Hide {t.title}</button>
          {/if}
        </div>
      </div>
    {/if}
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 300;
    display: grid;
    place-items: center;
    background: rgba(6, 6, 6, 0.72);
    backdrop-filter: blur(18px);
    animation: fade var(--normal) var(--ease);
  }
  .card {
    width: min(460px, calc(100vw - 48px));
    padding: 30px 32px 26px;
    border-radius: 14px;
    box-shadow: 0 0 0 1px var(--line);
    background: var(--raised);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  h2 {
    margin: 0;
    font-size: 19px;
    font-weight: 500;
    letter-spacing: -0.01em;
    overflow-wrap: anywhere;
  }
  .detail {
    margin: 0 0 8px;
    color: var(--text-3);
    font-size: 12px;
  }
  .way {
    display: flex;
    align-items: flex-start;
    gap: 14px;
    padding: 13px 16px;
    border-radius: 10px;
    text-align: left;
    box-shadow: inset 0 0 0 1px var(--line);
    transition: background var(--quick);
  }
  .way :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--text-2);
  }
  .way:hover:not(:disabled) {
    background: rgb(var(--fg) / 0.07);
  }
  .way span {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .way small {
    color: var(--text-3);
    font-size: 13px;
    line-height: 1.4;
  }
  .choices {
    display: flex;
    justify-content: flex-end;
    margin-top: 12px;
  }
  .sheet {
    position: relative;
    display: flex;
    flex-direction: column;
    width: min(760px, calc(100vw - 48px));
    max-height: calc(100vh - 80px);
    border: 4px solid var(--ink);
    background: var(--raised);
    box-shadow: 0 30px 80px rgba(0, 0, 0, 0.7);
    animation: drop-in var(--normal) var(--ease);
  }
  .sheet > .caption {
    position: absolute;
    top: -4px;
    left: -4px;
  }
  .x {
    position: absolute;
    top: 12px;
    right: 12px;
  }
  .head {
    padding: 54px 34px 16px;
  }
  .big {
    font: 400 58px / 0.9 var(--display);
    letter-spacing: 0.02em;
  }
  .head .fine {
    margin: 10px 0 0;
    color: var(--text-3);
    font-size: 13px;
  }
  .body {
    overflow: auto;
    padding: 6px 34px 16px;
    border-top: 1px solid var(--line);
  }
  h4 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 20px 0 10px;
    color: var(--text-3);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .say {
    margin: 0;
    color: var(--text-2);
    font-size: 13px;
    line-height: 1.55;
  }
  .meter {
    position: relative;
    height: 6px;
    margin: 12px 0 6px;
    overflow: hidden;
    border-radius: 3px;
    background: rgb(var(--fg) / 0.1);
  }
  .meter i {
    position: absolute;
    inset: 0 auto 0 0;
    background: var(--text);
  }
  .legend {
    display: flex;
    justify-content: space-between;
    color: var(--text-3);
    font-size: 12px;
  }
  .checks {
    display: grid;
    gap: 8px;
  }
  .ck {
    display: grid;
    grid-template-columns: 22px 1fr;
    gap: 10px;
    align-items: start;
    color: var(--text);
    font-size: 14px;
  }
  .ck .i {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: rgb(var(--fg) / 0.08);
  }
  .d {
    margin-top: 2px;
    color: var(--text-3);
    font-size: 12px;
    line-height: 1.5;
  }
  .stays {
    margin: 12px 0 0;
    padding: 10px 14px;
    background: rgb(var(--fg) / 0.04);
    color: var(--text-3);
    font-size: 13px;
    line-height: 1.55;
  }
  .stays b {
    color: var(--text-2);
    font-weight: 500;
  }
  .type {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 16px 0 4px;
    color: var(--text-2);
    font-size: 13px;
  }
  .type b {
    color: var(--text);
  }
  .type input {
    flex: 1;
    max-width: 260px;
    height: 38px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: rgb(var(--fg) / 0.04);
    color: var(--text);
    font-size: 14px;
  }
  .err {
    display: flex;
    gap: 8px;
    margin: 12px 0 0;
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 14px 34px 18px;
    border-top: 1px solid var(--line);
  }
  .foot .fine {
    color: var(--text-3);
    font-size: 12px;
  }
  .grow {
    flex: 1;
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    height: 40px;
    padding: 0 20px;
    border-radius: 999px;
    background: var(--text);
    color: var(--bg);
    font-size: 14px;
    white-space: nowrap;
  }
  .pill:disabled {
    opacity: 0.35;
    pointer-events: none;
  }
</style>
