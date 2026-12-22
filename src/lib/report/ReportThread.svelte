<script lang="ts">
  // A sent report: where it stands, what was said back, and answering.
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import Sheet from "$lib/components/Sheet.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { answerLabel, answersInOrder, grabWindow, kindOf, reply, rep, statusOf, type Att } from "./report.svelte";

  const kept = rep.thread!;
  const r = $derived(rep.thread ?? kept);
  let text = $state("");
  let atts = $state<Att[]>([]);
  let busy = $state(false);
  let trouble = $state("");

  const STOPS = [
    { id: "sent", label: "Sent" },
    { id: "looking", label: "Looking into it" },
    { id: "fixed", label: "Fixed" },
    { id: "released", label: "In an update" },
  ];
  const status = $derived(r.server?.status ?? "new");
  const at = $derived(
    status === "released" ? 3 : status === "fixed" || status === "closed" || status === "wontfix" ? 2 : ["looking", "waiting", "thinking", "planned"].includes(status) ? 1 : 0,
  );
  const middle = $derived(status === "waiting" ? "Waiting on you" : status === "thinking" ? "Thinking about it" : status === "planned" ? "Planned" : "Looking into it");
  const third = $derived(status === "closed" ? "Closed" : status === "wontfix" ? "Won't change" : "Fixed");
  const first = $derived(
    [r.title, ...answersInOrder((r as unknown as { payload?: { answers?: Record<string, string> } }).payload?.answers ?? r.answers).map(([k, v]) => `${answerLabel(k)}: ${v}`)].join("\n\n"),
  );
  const time = (ms: number) => new Date(ms).toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });

  async function addShot() {
    try {
      const shot = await grabWindow();
      const name = `reply-${Date.now().toString(36)}.png`;
      await invoke("report_add_file", { id: r.id, name, data: shot });
      atts = [...atts, { name, kind: "screenshot", label: "Screenshot", note: "", send: true }];
    } catch (e) {
      trouble = String(e);
    }
  }
  async function addFile() {
    const path = await open({ multiple: false, filters: [{ name: "Pictures, clips and text", extensions: ["png", "jpg", "jpeg", "gif", "webp", "bmp", "mp4", "webm", "mkv", "mov", "txt", "log", "json"] }] });
    if (typeof path !== "string") return;
    try {
      const got = await invoke<{ name: string; size: number }>("report_copy_file", { id: r.id, path });
      atts = [...atts, { name: got.name, kind: "file", label: got.name.replace(/^file-\d+-/, ""), note: "", send: true, size: got.size }];
    } catch (e) {
      trouble = String(e);
    }
  }

  async function send() {
    if (!text.trim() || busy) return;
    busy = true;
    trouble = "";
    try {
      await reply(r, text.trim(), atts);
      text = "";
      atts = [];
    } catch (e) {
      trouble = String(e);
    } finally {
      busy = false;
    }
  }

  const close = () => (rep.thread = null);
  const number = $derived(r.remote?.id ? `Report #${r.remote.id}` : "Report");
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && (e.preventDefault(), close())} />

<Sheet label={number} caption={number} title={r.title || kindOf(r.kind)?.label || "Report"} sub="Sent {r.sentAt ? time(r.sentAt) : ''} · {kindOf(r.kind)?.label ?? ''}" onclose={close}>
  <div class="body">
    {#if r.status === "queued"}
      <p class="fine">Waiting to send: {r.queued ?? "AionComics will try again in a little while."}</p>
    {:else}
      <div class="track" aria-label="Where it stands: {statusOf(r).label}">
        {#each STOPS as s, i (s.id)}
          {#if i}<b class:done={i <= at}></b>{/if}
          <span class:done={i < at} class:now={i === at}><i></i>{i === 1 ? middle : i === 2 ? third : s.label}</span>
        {/each}
      </div>
    {/if}

    <div class="thread">
      <div class="msg">
        <div class="who"><b>You</b> · {r.sentAt ? time(r.sentAt) : ""}</div>
        <p>{first}</p>
      </div>
      {#each r.server?.messages ?? [] as m, i (i)}
        <div class="msg" class:them={m.from === "team"}>
          <div class="who"><b>{m.from === "team" ? "AionComics" : "You"}</b> · {time(m.at)}</div>
          <p>{m.text}</p>
          {#if m.attachments?.length}<div class="files">{#each m.attachments as a (a)}<span><Icon name="clip" size={13} />{a}</span>{/each}</div>{/if}
        </div>
      {/each}
    </div>

    {#if r.status === "sent" && !["closed", "wontfix"].includes(status)}
      <div>
        <label class="rp-lbl" for="rp-reply">Your reply</label>
        <textarea id="rp-reply" class="field rp-ta" rows="3" bind:value={text}></textarea>
        <div class="chips">
          <button class="rp-chip" onclick={addShot}><Icon name="camera" size={14} />Screenshot</button>
          <button class="rp-chip" onclick={addFile}><Icon name="clip" size={14} />File</button>
          {#each atts as a (a.name)}
            <span class="rp-chip on">{a.label}<button aria-label="Remove {a.label}" onclick={() => (atts = atts.filter((x) => x !== a))}><Icon name="close" size={12} /></button></span>
          {/each}
        </div>
      </div>
    {/if}
  </div>

  {#snippet foot()}
    <button class="link" onclick={close}>Close</button>
    <span class="grow fine">{trouble}</span>
    {#if r.status === "sent" && !["closed", "wontfix"].includes(status)}
      <button class="pill" disabled={!text.trim() || busy} onclick={send}><Icon name="send" size={16} />{busy ? "Sending…" : "Reply"}</button>
    {/if}
  {/snippet}
</Sheet>

<style>
  .body {
    display: flex;
    flex-direction: column;
    gap: 20px;
    padding: 4px 34px 22px;
  }
  .track {
    display: flex;
    align-items: flex-start;
    font-size: 12px;
    color: var(--text-3);
  }
  .track span {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 7px;
    width: 96px;
    flex: none;
    text-align: center;
  }
  .track i {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 2px solid var(--field-edge);
    background: var(--raised);
  }
  .track .done i {
    background: var(--text-2);
    border-color: var(--text-2);
  }
  .track .now {
    color: var(--text);
    font-weight: 600;
  }
  .track .now i {
    background: var(--text);
    border-color: var(--text);
    box-shadow: 0 0 0 4px rgb(var(--fg) / 0.15);
  }
  .track b {
    flex: 1;
    height: 2px;
    background: var(--field-edge);
    margin: 6px -41px 0;
    min-width: 20px;
  }
  .track b.done {
    background: var(--text-2);
  }
  .thread {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .msg {
    padding: 14px 16px;
    border-radius: var(--r-lg);
    background: var(--bg);
    border: 1px solid var(--line);
    font-size: 14px;
    line-height: 1.5;
    color: var(--text-2);
  }
  .msg p {
    margin: 0;
    white-space: pre-wrap;
  }
  .msg.them {
    background: rgb(var(--fg) / 0.07);
    border-color: transparent;
  }
  .who {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--text-3);
    margin-bottom: 6px;
  }
  .who b {
    font-size: var(--u-body);
    color: var(--text);
    font-weight: 600;
  }
  .files {
    display: flex;
    gap: 14px;
    margin-top: 10px;
    font-size: 12px;
    color: var(--text-3);
  }
  .files span {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 10px;
  }
</style>
