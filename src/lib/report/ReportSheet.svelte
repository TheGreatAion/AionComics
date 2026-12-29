<script lang="ts">
  // The report box: what it's about, the details, showing it, and reading it back before it goes.
  import { invoke } from "@tauri-apps/api/core";
  import Sheet from "$lib/components/Sheet.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { keys } from "$lib/os";
  import {
    KINDS,
    addFile,
    addScreenshot,
    answerLabel,
    canShowPanels,
    closeReport,
    editSteps,
    exportReport,
    familyOf,
    items,
    kindOf,
    loadThumb,
    markAgain,
    payload,
    removeAtt,
    rep,
    saveNow,
    saveSoon,
    sendReport,
    startPanels,
    type Att,
    type Item,
    type Kind,
  } from "./report.svelte";
  import AttPic from "./AttPic.svelte";

  // Kept while the box closes, when the report itself has already gone.
  const kept = rep.report!;
  const r = $derived(rep.report ?? kept);
  const family = $derived(familyOf(r.kind));
  const STEPS = ["What", "Details", "Show it", "Send"];
  let saved = $state("");

  $effect(() => {
    r.atts.forEach(loadThumb);
  });

  // ---------- step 2's questions ----------
  type Q = { key: string; label: string; rows?: number };
  const BUG_TEXT: Partial<Record<Kind, [string, string]>> = {
    crash: ["What were you doing when it happened?", "Anything else you noticed?"],
    slow: ["What's slow?", "How long does it take?"],
    pages: ["What looks wrong?", "How should it look?"],
    details: ["What's wrong in the details?", "What it should say"],
  };
  const texts = $derived.by((): Q[] => {
    if (family === "gripe")
      return [
        { key: "trying", label: "What were you trying to do?" },
        { key: "way", label: "What got in the way?", rows: 3 },
        { key: "change", label: "What would you change?" },
      ];
    if (family === "idea")
      return [
        { key: "want", label: "What would you like AionComics to do?", rows: 3 },
        { key: "why", label: "How would it help you?" },
      ];
    const [a, b] = BUG_TEXT[r.kind!] ?? ["What happened", "What you expected"];
    return [
      { key: "happened", label: a, rows: 3 },
      { key: "expected", label: b },
    ];
  });

  const OFTEN = ["Every time", "Sometimes", "Once", "Not sure"];
  const YES_NO = ["Yes", "No", "Not sure"];
  const IMPACT = ["I can't use AionComics", "I can't finish what I was doing", "There's a way around it", "Small annoyance"];
  const GRIPE_OFTEN = ["Every time", "Often", "Now and then"];
  const MATTERS = ["A lot, I'd use the app more", "Somewhat", "Just a thought"];

  function set<K extends keyof typeof r>(k: K, v: (typeof r)[K]) {
    r[k] = v;
    saveSoon();
  }

  // ---------- steps to see it ----------
  let dragging = $state<number | null>(null);
  function moveStep(from: number, to: number) {
    if (from === to) return;
    const list = [...r.steps];
    const [s] = list.splice(from, 1);
    list.splice(to, 0, s);
    set("steps", list);
  }
  function addStep() {
    set("steps", [...r.steps, ""]);
    requestAnimationFrame(() => document.querySelector<HTMLInputElement>(".steps li:last-child input")?.focus());
  }

  // ---------- going between steps ----------
  const canNext = $derived(r.kind !== null && (rep.step !== 2 || !!(r.title.trim() || Object.values(r.answers).some((v) => v.trim()))));
  function go(n: number) {
    rep.step = Math.max(1, Math.min(4, n));
    rep.trouble = "";
    saveSoon();
  }

  async function later() {
    await saveNow();
    closeReport();
  }

  async function saveFile() {
    const path = await exportReport();
    if (path) saved = path;
  }

  // ---------- show it ----------
  let editing = $state<string | null>(null);
  let editText = $state("");
  function editAtt(a: Att) {
    if (a.kind === "screenshot") return markAgain(a);
    if (a.kind === "steps") {
      editing = a.name;
      editText = (a.steps ?? []).join("\n");
    }
  }
  function doneEditing(a: Att) {
    const steps = editText.split("\n").map((s) => s.trim()).filter(Boolean);
    editing = null;
    if (steps.length) editSteps(a, steps);
    else removeAtt(a);
  }

  // ---------- ready to send ----------
  const list = $derived(items(r, rep.diag));
  type Payload = ReturnType<typeof payload>;
  const sent = $derived(payload(r, rep.diag));
  let reviewed = $state.raw<{ original: Payload; preview: Payload } | null>(null);
  $effect(() => {
    if (rep.step !== 4) return;
    const original = $state.snapshot(sent) as Payload;
    let current = true;
    reviewed = null;
    invoke<Payload>("report_preview", { payload: original }).then((preview) => {
      if (current) reviewed = { original, preview };
    }).catch(() => { if (current) rep.trouble = "Couldn't prepare the report preview."; });
    return () => { current = false; };
  });
  let peeking = $state<Item | null>(null);
  const peekValue = $derived(peeking ? peeking.peek() : null);
  function flip(i: Item) {
    r.include = { ...r.include, [i.key]: !i.on };
    saveSoon();
  }
  const canSend = $derived(!!rep.diag?.canSend);

  function onkey(e: KeyboardEvent) {
    if (rep.hidden || rep.markup || peeking) return;
    if (e.key === "Escape") {
      e.preventDefault();
      later();
    } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === "s") {
      e.preventDefault();
      addScreenshot();
    }
  }
</script>

<svelte:window onkeydown={onkey} />

{#snippet seg(opts: string[], value: string | undefined, pick: (v: string) => void, label: string)}
  <div class="rp-seg" role="radiogroup" aria-label={label}>
    {#each opts as o (o)}
      <button class:on={value === o} role="radio" aria-checked={value === o} onclick={() => pick(value === o ? "" : o)}>{o}</button>
    {/each}
  </div>
{/snippet}

{#snippet opts(list: string[], value: string | undefined, pick: (v: string) => void, label: string)}
  <div class="rp-opts" role="radiogroup" aria-label={label}>
    {#each list as o (o)}
      <button class="rp-opt" class:on={value === o} role="radio" aria-checked={value === o} onclick={() => pick(value === o ? "" : o)}><i></i>{o}</button>
    {/each}
  </div>
{/snippet}

{#snippet stepsBar()}
  <div class="rp-steps" aria-label="Step {rep.step} of 4">
    {#each STEPS as s, i (s)}
      {#if i}<b></b>{/if}
      <span class:done={i + 1 < rep.step} class:now={i + 1 === rep.step}>
        <i>{#if i + 1 < rep.step}<Icon name="check" size={12} />{:else}{i + 1}{/if}</i>{s}
      </span>
    {/each}
  </div>
{/snippet}

<Sheet label="Report" caption={family === "bug" ? "Report" : "Feedback"} size="large" tall onclose={later} closeTitle="Close and keep it as a draft">
  {#snippet head()}
    <div class="head">
      <div class="grow">
        {#if rep.step === 1}
          <h2>{family === "gripe" ? "What bugs you?" : family === "idea" ? "What's your idea?" : "What's wrong?"}</h2>
        {:else if rep.step === 3}
          <h2>Show it</h2>
          <p class="fine">All optional. Pictures help the most.</p>
        {:else if rep.step === 4}
          <h2>Ready to send</h2>
        {:else}
          <h2 class:long={r.title.length > 42}>{r.title.trim() || kindOf(r.kind)?.label}</h2>
          <p class="fine">{[kindOf(r.kind)?.label, ...r.about.map((a) => a.label)].join(" · ")}</p>
        {/if}
      </div>
      {@render stepsBar()}
    </div>
  {/snippet}

  <div class="body">
    {#if rep.step === 1}
      <div class="kinds" role="radiogroup" aria-label="What kind">
        {#each KINDS as k (k.id)}
          <button class="kind" class:on={r.kind === k.id} role="radio" aria-checked={r.kind === k.id} onclick={() => set("kind", k.id)}>
            <Icon name={k.icon} size={26} /><span>{k.label}</span>
          </button>
        {/each}
      </div>
      <div>
        <label class="rp-lbl" for="rp-title">In a line</label>
        <input
          id="rp-title"
          class="field big"
          maxlength="120"
          placeholder={family === "idea" ? "A reading list I can share" : family === "gripe" ? "Continue opens the wrong issue" : "Guided View skips a panel on some pages"}
          value={r.title}
          oninput={(e) => set("title", e.currentTarget.value)}
          onkeydown={(e) => e.key === "Enter" && canNext && go(2)}
        />
      </div>
      {#if r.about.length}
        <div>
          <span class="rp-lbl">About <span class="fine">Picked up from where you were. Remove it if it's not related.</span></span>
          <div class="chips">
            {#each r.about as a (a.id)}
              <span class="rp-chip">
                <Icon name={a.icon} size={14} />{a.label}
                <button title="Remove" aria-label="Remove {a.label}" onclick={() => set("about", r.about.filter((x) => x.id !== a.id))}><Icon name="close" size={12} /></button>
              </span>
            {/each}
          </div>
        </div>
      {/if}
    {:else if rep.step === 2}
      <div class="cols">
        <div class="col">
          {#each texts as q (q.key)}
            <div>
              <label class="rp-lbl" for="rp-{q.key}">{q.label}</label>
              <textarea
                id="rp-{q.key}"
                class="field rp-ta"
                rows={q.rows ?? 2}
                value={r.answers[q.key] ?? ""}
                oninput={(e) => set("answers", { ...r.answers, [q.key]: e.currentTarget.value })}
              ></textarea>
            </div>
          {/each}
          {#if family === "bug"}
            <div>
              <span class="rp-lbl">Steps to see it <span class="fine">Drag to reorder</span></span>
              <ol class="steps">
                {#each r.steps as s, i (i)}
                  <li
                    class:drop={dragging !== null && dragging !== i}
                    ondragover={(e) => dragging !== null && e.preventDefault()}
                    ondrop={(e) => (e.preventDefault(), dragging !== null && moveStep(dragging, i), (dragging = null))}
                  >
                    <span
                      class="grip"
                      draggable="true"
                      role="button"
                      tabindex="-1"
                      aria-label="Drag to move"
                      ondragstart={(e) => ((dragging = i), e.dataTransfer?.setData("text/plain", String(i)))}
                      ondragend={() => (dragging = null)}><Icon name="grip" size={16} /></span
                    >
                    <span class="n">{i + 1}</span>
                    <input
                      class="step"
                      value={s}
                      placeholder="What to do next"
                      aria-label="Step {i + 1}"
                      oninput={(e) => set("steps", r.steps.map((x, k) => (k === i ? e.currentTarget.value : x)))}
                      onkeydown={(e) => e.key === "Enter" && (e.preventDefault(), addStep())}
                    />
                    <button class="ico x" title="Remove this step" aria-label="Remove step {i + 1}" onclick={() => set("steps", r.steps.filter((_, k) => k !== i))}><Icon name="close" size={14} /></button>
                  </li>
                {/each}
              </ol>
              <button class="rp-add" onclick={addStep}><Icon name="plus" size={16} />Add a step</button>
            </div>
          {/if}
        </div>
        <div class="col">
          {#if family === "bug"}
            <div><span class="rp-lbl">How often</span>{@render seg(OFTEN, r.often, (v) => set("often", v), "How often")}</div>
            <div><span class="rp-lbl">Since an update?</span>{@render seg(YES_NO, r.sinceUpdate, (v) => set("sinceUpdate", v), "Since an update")}</div>
            <div><span class="rp-lbl">How much does it get in your way?</span>{@render opts(IMPACT, r.impact, (v) => set("impact", v), "How much it gets in the way")}</div>
            <button class="rp-check" class:on={r.lost} role="checkbox" aria-checked={!!r.lost} onclick={() => set("lost", !r.lost)}>
              <i>{#if r.lost}<Icon name="check" size={12} />{/if}</i>
              <span>Something was lost or changed<small>Reading progress, ratings, bookmarks or files</small></span>
            </button>
          {:else}
            <div>
              <span class="rp-lbl">Where is it? <span class="fine">Optional</span></span>
              {#if r.where}
                <div class="picked">
                  <Icon name="pointer" size={16} />
                  <span><b>{r.where}</b><br />Picked on screen</span>
                  <span class="grow"></span>
                  <button class="link" onclick={() => ((rep.tool = "point"), (rep.hidden = true))}>Pick again</button>
                </div>
              {:else}
                <button class="rp-add" onclick={() => ((rep.tool = "point"), (rep.hidden = true))}><Icon name="pointer" size={16} />Point at it on screen</button>
              {/if}
            </div>
            {#if family === "gripe"}
              <div><span class="rp-lbl">How often does it get to you?</span>{@render seg(GRIPE_OFTEN, r.often, (v) => set("often", v), "How often")}</div>
              <div><span class="rp-lbl">Was it better before?</span>{@render seg(YES_NO, r.better, (v) => set("better", v), "Better before")}</div>
            {/if}
            <div><span class="rp-lbl">How much does it matter to you?</span>{@render opts(MATTERS, r.matters, (v) => set("matters", v), "How much it matters")}</div>
          {/if}
        </div>
      </div>
    {:else if rep.step === 3}
      <div class="tools">
        <button class="tool" onclick={addScreenshot}>
          <Icon name="camera" size={22} /><span>Screenshot<small>Of the AionComics window, then mark it up</small></span><kbd>{keys("Ctrl+Shift+S")}</kbd>
        </button>
        <button class="tool" onclick={() => ((rep.tool = "point"), (rep.hidden = true))}>
          <Icon name="pointer" size={22} /><span>Point at it<small>Click the button or part you mean</small></span>
        </button>
        <button class="tool" onclick={() => ((rep.tool = "steps"), (rep.hidden = true))}>
          <Icon name="steps" size={22} /><span>Record my steps<small>Do it again while it writes down your clicks</small></span>
        </button>
        <button class="tool" onclick={() => ((rep.tool = "clip"), (rep.hidden = true))}>
          <Icon name="film" size={22} /><span>Short clip<small>Up to 30 seconds of the window, no sound</small></span>
        </button>
        <button class="tool" onclick={addFile}>
          <Icon name="clip" size={22} /><span>Add a file<small>A picture or clip you already have</small></span>
        </button>
        {#if canShowPanels()}
          <button class="tool" onclick={startPanels}>
            <Icon name="guided" size={22} /><span>Panels on this page<small>Show which panels it got wrong</small></span>
          </button>
        {/if}
      </div>
      {#if r.atts.length}
        <div>
          <span class="rp-lbl">Added <span class="fine">{r.atts.length} {r.atts.length === 1 ? "thing" : "things"}</span></span>
          <div class="atts">
            {#each r.atts as a (a.name)}
              <div class="att">
                {#if editing === a.name}
                  <textarea class="field edit" bind:value={editText} aria-label="Steps, one on each line"></textarea>
                {:else}
                  <div class="pic"><AttPic {a} /></div>
                {/if}
                <div class="meta">
                  <div><b>{a.label}</b><span title={a.note}>{a.note}</span></div>
                  {#if editing === a.name}
                    <button class="link" onclick={() => doneEditing(a)}>Done</button>
                  {:else if a.kind === "screenshot" || a.kind === "steps"}
                    <button class="ico" title={a.kind === "screenshot" ? "Mark it up" : "Edit the steps"} aria-label="Edit" onclick={() => editAtt(a)}><Icon name="edit" size={14} /></button>
                  {/if}
                  <button class="ico" title="Remove" aria-label="Remove {a.label}" onclick={() => removeAtt(a)}><Icon name="close" size={14} /></button>
                </div>
              </div>
            {/each}
          </div>
        </div>
      {/if}
    {:else}
      <div class="review">
        <div class="preview">
          <h3>{sent.title}</h3>
          <div class="meta">
            <span class="rp-status">{kindOf(r.kind)?.label}</span>
            {#each [r.often, r.impact, r.better && `Better before: ${r.better}`, r.matters].filter(Boolean) as m (m)}<span class="rp-status">{m}</span>{/each}
          </div>
          {#each Object.entries(sent.answers) as [k, v] (k)}
            <div><h4>{answerLabel(k)}</h4><p>{v}</p></div>
          {/each}
          {#if sent.steps.length}
            <div><h4>Steps</h4><ol>{#each sent.steps as s, i (i)}<li>{s}</li>{/each}</ol></div>
          {/if}
          {#if sent.where}<div><h4>Where</h4><p>{sent.where}</p></div>{/if}
          {#if sent.book}<div><h4>Book</h4><p>{sent.book}</p></div>{/if}
          {#if sent.attachments.length}
            <div>
              <h4>With it</h4>
              <div class="thumbs">
                {#each r.atts.filter((a) => sent.attachments.some((x) => x.name === a.name)) as a (a.name)}<div><AttPic {a} small /></div>{/each}
              </div>
            </div>
          {/if}
        </div>
        <div class="col sw-list">
          <span class="rp-lbl">Sent with it</span>
          {#if reviewed}
            <button class="link" onclick={() => { const text = JSON.stringify(reviewed?.preview, null, 2); peeking = { key: "preview", label: "Report text and attachment details", sub: "", on: true, peek: () => text }; }}>Review the filtered report</button>
          {/if}
          {#each list as i (i.key)}
            <div class="sw">
              <div>{i.label}<small>{i.sub}</small></div>
              <button class="ico eye" title="Review this item" aria-label="See what's sent for {i.label}" onclick={() => (peeking = i)}><Icon name="eye" size={16} /></button>
              <button class="rp-tog" class:on={i.on} role="switch" aria-checked={i.on} aria-label={i.label} onclick={() => flip(i)}></button>
            </div>
          {/each}
          <div class="sw">
            <div>Your email, for replies<small>Without it, replies show up in Settings › Help &amp; feedback</small></div>
            <button
              class="rp-tog"
              class:on={!!r.include.email}
              role="switch"
              aria-checked={!!r.include.email}
              aria-label="Your email, for replies"
              onclick={() => set("include", { ...r.include, email: !r.include.email })}
            ></button>
          </div>
          {#if r.include.email}
            <input class="field email" type="email" placeholder="you@example.com" value={r.email ?? ""} oninput={(e) => set("email", e.currentTarget.value)} aria-label="Your email" />
          {/if}
          <div class="never">
            <Icon name="lock" size={16} />
            <div>Check files and pictures for personal details. Selected attachments can include visible text, comic pages and metadata. Files are kept for up to a year. Text and replies stay on the service after you delete local copies. Ask for removal in a reply.</div>
          </div>
        </div>
      </div>
    {/if}
  </div>

  {#snippet foot()}
    {#if rep.step > 1}<button class="link" onclick={() => go(rep.step - 1)}>Back</button>{/if}
    {#if rep.step < 4}
      <button class="link" onclick={later}>Save for later</button>
    {:else if canSend}
      <button class="link icon" onclick={saveFile}><Icon name="download" size={16} />Save as a file</button>
    {/if}
    <span class="grow fine trouble" role="status">
      {#if rep.trouble}{rep.trouble}{:else if saved}Saved to {saved}{:else if rep.step === 4 && rep.diag && !canSend}Sending isn't set up in this version yet. Save the report as a file to share it.{/if}
    </span>
    {#if rep.step < 4}
      <button class="pill" disabled={!canNext} onclick={() => go(rep.step + 1)}>Next <Icon name="chevronRight" size={16} /></button>
    {:else if canSend}
      <button class="pill" disabled={rep.busy || !reviewed} onclick={() => reviewed && sendReport(reviewed.original)}><Icon name="send" size={16} />{rep.busy ? "Sending…" : "Send"}</button>
    {:else}
      <button class="pill" onclick={saveFile}><Icon name="download" size={16} />Save as a file</button>
    {/if}
  {/snippet}
</Sheet>

{#if peeking}
  <Sheet label="What's sent" caption="Review" title={peeking.label} size={typeof peekValue === "string" ? "medium" : "large"} top onclose={() => (peeking = null)}>
    <div class="peek">
      {#if typeof peekValue === "string"}
        <pre>{peekValue}</pre>
      {:else if peekValue}
        <div class="peek-pic"><AttPic a={peekValue} full /></div>
      {/if}
    </div>
  </Sheet>
{/if}

<style>
  .head {
    display: flex;
    align-items: flex-end;
    gap: 24px;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .head h2.long {
    font-size: var(--t-mid);
  }
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 22px;
    padding: 6px 34px 22px;
  }
  .field.big {
    font-size: var(--u-body);
    padding: 11px 12px;
    width: 100%;
  }

  .kinds {
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    gap: 10px;
  }
  .kind {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 11px;
    padding: 20px 8px 16px;
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    color: var(--text-2);
    font-size: var(--u-body);
    font-weight: 500;
    text-align: center;
    line-height: 1.25;
    background: rgb(var(--fg) / 0.025);
    transition:
      color var(--quick),
      background var(--quick);
  }
  .kind:hover {
    color: var(--text);
    background: rgb(var(--fg) / 0.05);
  }
  .kind.on {
    border: 2px solid var(--text);
    padding: 19px 7px 15px;
    color: var(--text);
    background: rgb(var(--fg) / 0.07);
  }
  .chips {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
  }

  .cols {
    display: grid;
    grid-template-columns: 1.25fr 1fr;
    gap: 40px;
  }
  .col {
    display: flex;
    flex-direction: column;
    gap: 20px;
    min-width: 0;
  }
  .steps {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .steps li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 4px 6px 0;
    border-bottom: 1px solid var(--line);
    font-size: 14px;
  }
  .steps li.drop {
    border-bottom-style: dashed;
  }
  .grip {
    color: var(--text-3);
    display: grid;
    cursor: grab;
  }
  .n {
    width: 18px;
    text-align: right;
    color: var(--text-3);
    font-size: var(--u-fine);
    font-variant-numeric: tabular-nums;
  }
  .step {
    flex: 1;
    min-width: 0;
    padding: 4px 8px;
    border: 1px solid transparent;
    border-radius: var(--r-sm);
    background: none;
    color: var(--text);
    font: inherit;
  }
  .step:hover {
    border-color: var(--line);
  }
  .step:focus {
    outline: none;
    border-color: var(--text);
  }
  .steps .x {
    width: 26px;
    height: 26px;
  }
  .picked {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    background: rgb(var(--fg) / 0.05);
    border-radius: var(--r-md);
    font-size: var(--u-body);
    color: var(--text-2);
  }
  .picked b {
    color: var(--text);
    font-weight: 600;
  }
  .picked .link {
    font-size: var(--u-body);
  }

  .tools {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(128px, 1fr));
    gap: 10px;
  }
  .tool {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
    padding: 16px 16px 14px;
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    color: var(--text);
    font-size: 14px;
    font-weight: 600;
    text-align: left;
    background: rgb(var(--fg) / 0.025);
    transition: background var(--quick);
  }
  .tool:hover {
    background: rgb(var(--fg) / 0.06);
  }
  .tool small {
    display: block;
    font-size: 12px;
    font-weight: 400;
    color: var(--text-3);
    line-height: 1.35;
    margin-top: 2px;
  }
  .tool kbd {
    font: 12px var(--mono);
    color: var(--text-3);
    margin-top: auto;
  }
  .atts {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 16px;
  }
  .att {
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    overflow: hidden;
    background: var(--bg);
    display: flex;
    flex-direction: column;
  }
  .att .pic {
    height: 160px;
    background: #111;
    display: grid;
    place-items: center;
    overflow: hidden;
  }
  .att .edit {
    height: 160px;
    border-radius: 0;
    border: 0;
    resize: none;
    font-size: var(--u-fine);
    line-height: 1.6;
  }
  .att .meta {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 10px 8px 10px 12px;
    border-top: 1px solid var(--line);
  }
  .att .meta > div {
    flex: 1;
    min-width: 0;
  }
  .att .meta b {
    display: block;
    font-size: var(--u-body);
    font-weight: 600;
  }
  .att .meta span {
    display: block;
    font-size: 12px;
    color: var(--text-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .att .meta .link {
    font-size: var(--u-fine);
  }

  .review {
    display: grid;
    grid-template-columns: 1.1fr 1fr;
    gap: 40px;
    flex: 1;
    min-height: 0;
  }
  .preview {
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: var(--r-lg);
    padding: 24px 26px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .preview h3 {
    margin: 0;
    font: 400 34px/0.95 var(--display);
    letter-spacing: 0.02em;
  }
  .preview .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .preview h4 {
    margin: 0 0 5px;
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--text-3);
  }
  .preview p {
    margin: 0;
    font-size: 14px;
    line-height: 1.5;
    color: var(--text-2);
    white-space: pre-wrap;
  }
  .preview ol {
    margin: 0;
    padding-left: 20px;
    font-size: 14px;
    line-height: 1.6;
    color: var(--text-2);
  }
  .thumbs {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .thumbs > div {
    width: 92px;
    height: 64px;
    border-radius: var(--r-sm);
    overflow: hidden;
    border: 1px solid var(--line);
    background: #111;
    display: grid;
    place-items: center;
  }
  .sw-list {
    gap: 0;
    overflow-y: auto;
  }
  .sw-list .rp-lbl {
    margin-bottom: 2px;
  }
  .sw {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
    font-size: 14px;
  }
  .sw > div {
    flex: 1;
    min-width: 0;
  }
  .sw small {
    display: block;
    font-size: 12px;
    color: var(--text-3);
    margin-top: 2px;
  }
  .sw .eye {
    color: var(--text-3);
    width: 30px;
    height: 30px;
  }
  .email {
    margin-top: 10px;
  }
  .never {
    display: flex;
    gap: 12px;
    margin-top: 16px;
    padding: 14px 16px;
    border-radius: var(--r-md);
    background: rgb(var(--fg) / 0.05);
    font-size: var(--u-fine);
    color: var(--text-2);
    line-height: 1.45;
  }
  .never :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .link.icon {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }
  .trouble {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .peek {
    padding: 0 34px 24px;
  }
  .peek pre {
    margin: 0;
    padding: 16px;
    max-height: 60vh;
    overflow: auto;
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: var(--r-md);
    font: 12px/1.5 var(--mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .peek-pic {
    height: 60vh;
    display: grid;
    place-items: center;
    background: #111;
    border-radius: var(--r-md);
    overflow: hidden;
  }
</style>
