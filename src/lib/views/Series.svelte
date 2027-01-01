<script lang="ts">
  import { tick, untrack } from "svelte";
  import { addMenu } from "$lib/add.svelte";
  import CvKeyBox from "$lib/components/CvKeyBox.svelte";
  import BookDetails from "$lib/components/BookDetails.svelte";
  import Stars from "$lib/components/Stars.svelte";
  import { viewport } from "$lib/components/SidePanel.svelte";
  import { readAsItems, removing, want, wantItem } from "$lib/manage.svelte";
  import { STAR_WORDS, api, arcName, listText, remote, storyTitle, unitWord, type ComicCard, type CvCover, type CvFace, type CvMissingIssue, type CvSeriesMissing, type CvVolume, type Edition, type EditionKind, type SeriesView } from "$lib/api";
  import CoverViewer from "$lib/components/CoverViewer.svelte";
  import { readyLater } from "$lib/ready";
  import { beta, lib, nav, openReader, reader, search, sheets, showMenu, undoable, undoableWith, type MenuItem } from "$lib/state.svelte";
  import { rep, startReport } from "$lib/report/report.svelte";
  import { boxOpen } from "$lib/modal";
  import { bareEnter, nearest } from "$lib/keynav";
  import { motionMs } from "$lib/look.svelte";
  import Cover from "$lib/components/Cover.svelte";
  import { askAgain } from "$lib/pictures";
  import { printed, splitTitle } from "$lib/titles";
  import LetterHeadline from "$lib/components/LetterHeadline.svelte";
  import InkPrint from "$lib/components/InkPrint.svelte";
  import { away } from "$lib/away.svelte";
  import Dark from "$lib/components/Dark.svelte";
  import ShopSign from "$lib/components/ShopSign.svelte";
  import { hue } from "$lib/color";
  import { look } from "$lib/look.svelte";
  import { carryBack, laidOut, mostlyVisible, setDown, takeCarried, tileOf } from "$lib/flight";
  import { growMs, growOnto, growingInto, shrinkFrom } from "$lib/grow";
  import { Reflow } from "$lib/reflow";
  import { stamp } from "$lib/stamp";
  import Icon from "$lib/components/Icon.svelte";
  import Sheet from "$lib/components/Sheet.svelte";
  import { files } from "$lib/files.svelte";

  let { id, book: startBook }: { id: number; book?: number } = $props();
  let data = $state<SeriesView | null>(null);
  const visit = untrack(() => nav.visit);

  $effect(() => {
    void lib.version;
    const sid = id;
    api.series(sid).then(
      (d) => {
        if (sid !== id) return;
        data = d;
        nav.restore();
      },
      // Back to a series that has been removed since.
      () => !data && !remote && nav.gone(visit),
    );
  });

  const all = $derived(data?.sections.flatMap((s) => s.comics) ?? []);
  const first = $derived(all[0]);
  // Where to start in a list of books: what's in progress, else the first unread, else the first.
  const startOf = (books: ComicCard[]) =>
    books.filter((c) => !c.read && c.currentPage > 0).sort((a, b) => (b.lastReadAt ?? 0) - (a.lastReadAt ?? 0))[0] ??
    books.find((c) => !c.read) ??
    books[0];
  const count = (e: { sections: { comics: ComicCard[] }[] }) => e.sections.reduce((n, s) => n + s.comics.length, 0);
  // The first tab, which you can change by dragging: what this series opens on.
  const front = $derived(data?.editions[0]);
  // The book shown first: where to start that format.
  const target = $derived(startOf(front?.sections.flatMap((s) => s.comics) ?? all));
  // "Makoto Yukimura · Kodansha Comics USA · 2013–2026", with the artist when it isn't the writer.
  // A long run names a dozen artists: the first few, then how many more.
  const few = (v: string | null | undefined, n: number) => {
    const names = listText(v).split(", ").filter(Boolean);
    return names.length > n ? `${names.slice(0, n).join(", ")} +${names.length - n}` : names.join(", ");
  };
  const by = $derived.by(() => {
    if (!data) return "";
    const writer = few(data.writer, 2);
    const artist = few(data.artist, 3);
    const art = artist && artist !== writer ? `art by ${artist}` : "";
    return [writer, art, data.publisher, data.years].filter(Boolean).join(" · ");
  });
  // A name that says who made it ("Daredevil by Frank Miller", "New Mutants by Zeb Wells - The
  // Complete Collection") sets the title in the letters and "by Frank Miller" in a caption box on
  // the panel's corner. Only when the "by" names someone who made the series, where that's known,
  // so "Gotham by Gaslight" and "Step by Bloody Step" stay whole.
  const headline = $derived.by(() => {
    const name = data?.name.trim() ?? "";
    const m = /^(.+?)\s+by\s+(.+?)(\s+[-–—]\s+.+)?$/i.exec(name);
    if (!m) return { title: name, by: "" };
    const made = `${listText(data?.writer)} ${listText(data?.artist)}`.toLowerCase();
    const words = m[2].match(/[a-z][a-z.']{2,}/gi) ?? [];
    if (made.trim() && !words.some((w) => made.includes(w.toLowerCase()))) return { title: name, by: "" };
    return { title: `${m[1]}${m[3] ?? ""}`, by: `by ${m[2]}` };
  });
  // Ratings: the series' own, or the average of its books you rated; each book's under its cover
  // and in its details. Changed here at once, then saved.
  let seriesPreview = $state<number | null>(null);
  function restar() {
    if (!data) return;
    const rated = new Map<number, number>();
    const ids = new Set<number>();
    for (const s of data.sections)
      for (const x of s.comics) {
        ids.add(x.id);
        if (x.rating) rated.set(x.id, x.rating);
      }
    const sum = [...rated.values()].reduce((a, b) => a + b, 0);
    const enough = rated.size > 0 && rated.size >= Math.min(2, ids.size);
    data.stars = { ...data.stars, average: enough ? sum / rated.size : null, rated: rated.size };
  }
  async function rateBook(c: ComicCard, n: number) {
    if (!data) return;
    const was = c.rating;
    const to = was === n ? null : n;
    // The same book is listed in the series and again under its format.
    const put = (v: number | null) => {
      for (const s of [...data!.sections, ...data!.editions.flatMap((e) => e.sections)]) for (const x of s.comics) if (x.id === c.id) x.rating = v;
      restar();
    };
    put(to);
    try {
      await api.rateBook(c.id, to);
    } catch {
      put(was);
    }
  }
  async function rateSeries(n: number) {
    if (!data) return;
    const id = data.id;
    const stars = await api.rateSeries(id, data.stars.own === n ? null : n);
    if (data?.id === id) data.stars = stars;
  }
  const seriesStarsTitle = $derived(
    !data
      ? ""
      : data.stars.own
        ? `Your rating of the series: ${STAR_WORDS[data.stars.own - 1]}`
        : data.stars.average != null
          ? `The average of the ${data.stars.rated} books you rated. Click to rate the series itself.`
          : "Rate the series",
  );
  const findOnCv = () => data && (sheets.matching = { seriesId: data.id, isManga: data.isManga, name: data.name });

  // A series without details yet: whether Comic Vine has it, looked up quietly a moment after the
  // page opens (kept a day, so coming back costs nothing). Only a close match is offered, beside
  // the Comic Vine button, so the offer means there really is something to add. With no key to
  // look with, "Add details?" opens a box that takes one, for the whole library.
  let offer = $state<CvVolume | null>(null);
  let noKey = $state(false);
  let keyBox = $state(false);
  let keyAdded = $state(0);
  $effect(() => {
    const id = data?.id;
    const matched = !!data?.cvVolumeId;
    void keyAdded;
    offer = null;
    if (!id || matched || remote) return;
    const t = setTimeout(async () => {
      try {
        noKey = !(await api.cvStatus()).hasKey;
        if (noKey) return;
        const top = (await api.cvSearch(id)).volumes[0];
        if (top && top.score >= 0.95 && data?.id === id && !data.cvVolumeId) offer = top;
      } catch {
        // No offer; the button still searches.
      }
    }, 1200);
    return () => clearTimeout(t);
  });
  // The name is set as on collection pages: its letters cut from the covers of the format in view,
  // picked at random each visit, over one more cover printed in a single ink of its own color. That one is
  // the first cover whose color will do, preferring one printed already (each series' is, ahead of
  // time), never a teal one; with none, its first cover prints in gray. Only ever a cover, as a page
  // could give the story away. The pick holds until the format changes, even as details and prints arrive.
  const seed = Math.floor(Math.random() * 2 ** 32);
  const shuffled = (n: number) => Math.imul(n ^ seed, 2654435761) >>> 0;
  const inky = (c: ComicCard) => {
    const h = hue(c.coverColor);
    return !!h && h.chroma > 0.12 && !(h.h >= 150 && h.h <= 200);
  };
  const ink = (c: ComicCard) => (inky(c) ? hue(c.coverColor)!.h : null);
  let backdrop = $state<{ id: number; hue: number | null; at: number } | null>(null);
  $effect(() => {
    const books = inView;
    const kept = untrack(() => backdrop);
    const still = kept && books.find((c) => c.id === kept.id);
    if (still) {
      if (ink(still) !== kept.hue) backdrop = { ...kept, hue: ink(still) };
      return;
    }
    const colored = books.filter(inky);
    const c = colored.find((c) => data?.printed.includes(c.id)) ?? colored[0] ?? books[0];
    if (c) backdrop = { id: c.id, hue: ink(c), at: 20 + (shuffled(c.id) % 61) };
  });
  const letterCovers = $derived.by(() => {
    const letters = [...splitTitle(headline.title).main].filter((ch) => ch !== " ").length;
    const others = inView.filter((c) => c.id !== backdrop?.id);
    return [...(others.length ? others : inView)]
      .sort((a, b) => shuffled(a.id) - shuffled(b.id))
      .slice(0, letters)
      .map((c) => c.id);
  });
  const cvLabel = $derived(data?.cvVolumeId ? "Get details again from Comic Vine" : "Find details on Comic Vine");

  /* ---- The chosen book: picked in the strip, or the one you're on. */
  let picked = $state<number | null>(null);
  $effect(() => {
    void id;
    picked = startBook ?? null;
  });
  const book = $derived<ComicCard | undefined>(all.find((c) => c.id === picked) ?? target);

  /* ---- Formats (issues, volumes, omnibus, annuals…), one at a time in the strip. */
  let chosen = $state<Edition["kind"] | null>(null);
  $effect(() => {
    void id;
    chosen = null;
  });
  // Until a format is picked, the strip shows the first tab; or, when you've come here for a particular
  // book, the one that book is in.
  const edition = $derived(data?.editions.find((e) => e.kind === (chosen ?? (startBook == null ? front?.kind : null) ?? book?.edition)) ?? data?.editions[0]);
  // What's out on Comic Vine past the last one here, on the tab of the kind it counts (single
  // issues, or a manga's volumes): "#19 is out", "#19 and #20 are out", "6 new, #19 to #24".
  const newHere = $derived(
    data && data.newIssues.length && (data.editions.length <= 1 || edition?.format === (data.isManga ? "volume" : "issue")) ? data.newIssues : [],
  );
  const newLine = $derived.by(() => {
    const mark = (n: string) => (data?.isManga ? `Vol. ${n}` : `#${n}`);
    const n = newHere.length;
    if (!n) return "";
    if (n === 1) return `${mark(newHere[0])} is out`;
    if (n <= 3) return `${newHere.slice(0, -1).map(mark).join(", ")} and ${mark(newHere[n - 1])} are out`;
    return `${n} new, ${mark(newHere[0])} to ${mark(newHere[n - 1])}`;
  });
  const inView = $derived(edition?.sections.flatMap((s) => s.comics) ?? all);

  /* ---- What isn't here: the issues of the Comic Vine series this one is matched to that are out
     but not in the library, each greyed in its place among yours, on the tab of the format it
     counts (single issues, or a manga's volumes). A switch hides them. */
  let cvMiss = $state<CvSeriesMissing | null>(null);
  let cvMissFor = $state<number | null>(null);
  // Asked again when the series itself has been fetched again, which every library change does.
  $effect(() => {
    const [sid, vol] = [id, data?.cvVolumeId];
    if (untrack(() => cvMissFor) !== sid) cvMiss = null;
    if (!vol || data?.id !== sid) return;
    api
      .cvMissing(sid)
      .then((m) => {
        if (sid !== id) return;
        cvMiss = m;
        cvMissFor = sid;
      })
      .catch(() => {});
  });
  let showMissing = $state(
    (() => {
      try {
        return localStorage.getItem("aion.showMissing") !== "0";
      } catch {
        return true;
      }
    })(),
  );
  function toggleMissing() {
    showMissing = !showMissing;
    try {
      localStorage.setItem("aion.showMissing", showMissing ? "1" : "0");
    } catch {}
  }
  const cvHere = $derived(cvMiss && cvMiss.total && edition?.format === cvMiss.kind ? cvMiss : null);
  // Comic Vine's list says more than the gaps between the numbers here, so it takes their place.
  const gaps = $derived(cvHere ? [] : (edition?.missing ?? []));
  const ghosts = $derived(cvHere && showMissing ? cvHere.missing : []);
  type Slot = { id: number | string; c?: ComicCard; g?: CvMissingIssue; h?: ArcRun };
  const numOf = (t: string | null | undefined) => {
    const m = t?.match(/#\s*(\d+(?:\.\d+)?)/) ?? t?.match(/(\d+(?:\.\d+)?)/);
    return m ? parseFloat(m[1]) : NaN;
  };
  // A section's covers with the missing issues among them, each before the first one numbered past it.
  function slots(cards: ComicCard[], gs: CvMissingIssue[]): Slot[] {
    const out: Slot[] = [];
    const left = gs.filter((g) => !isNaN(numOf(g.number))).sort((a, b) => numOf(a.number) - numOf(b.number));
    let li = 0;
    for (const c of cards) {
      const n = numOf(c.label);
      while (!isNaN(n) && li < left.length && numOf(left[li].number) < n) {
        const g = left[li++];
        out.push({ id: `g${g.issueId}`, g });
      }
      out.push({ id: c.id, c });
    }
    for (let i = li; i < left.length; i++) out.push({ id: `g${left[i].issueId}`, g: left[i] });
    for (const g of gs) if (isNaN(numOf(g.number))) out.push({ id: `g${g.issueId}`, g });
    return out;
  }
  // The "only what's still unread" filter is gone; one left on from before would hide books with
  // no way to show them.
  try {
    localStorage.removeItem("aion.unreadOnly");
  } catch {}
  const showing = $derived((edition?.sections ?? data?.sections ?? []).filter((s) => s.comics.length));
  const onShow = $derived(showing.flatMap((s) => s.comics));
  // The ghosts go in the series' own run: its unnamed section, else its first.
  const ghostAt = $derived(Math.max(0, showing.findIndex((s) => !s.name)));

  /* ---- Story arcs: which one each book is in (from Comic Vine or its own file), shown as a row of
     cards under the series' name and as headings that split its covers. */
  let arcRows = $state<Map<number, string>>(new Map());
  $effect(() => {
    void lib.version;
    const sid = id;
    if (!beta.storyArcs) {
      arcRows = new Map();
      return;
    }
    api
      .seriesArcs(sid)
      .then((rows) => {
        if (sid === id) arcRows = new Map(rows);
      })
      .catch(() => {});
  });
  // Comic Vine files some arcs under the series they start in ('"One Piece" Alabasta Arc').
  // A book with no arc between two books of the same arc is in it too: Comic Vine leaves some
  // volumes out of an arc they're in the middle of.
  const arcOf = $derived.by(() => {
    const m = new Map<number, string>();
    if (!arcRows.size) return m;
    for (const sec of data?.sections ?? []) {
      const cs = sec.comics;
      const own = cs.map((c) => arcRows.get(c.id));
      const after: (string | undefined)[] = [];
      let next: string | undefined;
      for (let i = cs.length - 1; i >= 0; i--) {
        after[i] = next;
        if (own[i]) next = own[i];
      }
      let before: string | undefined;
      cs.forEach((c, i) => {
        const a = own[i] ?? (before && before === after[i] ? before : undefined);
        if (a) m.set(c.id, a);
        if (own[i]) before = own[i];
      });
    }
    return m;
  });
  type ArcRun = { arc: string | null; books: ComicCard[] };
  // The series' arcs, in the order they start, with the books here in each.
  const seriesArcs = $derived.by(() => {
    const by = new Map<string, ComicCard[]>();
    for (const c of all) {
      const a = arcOf.get(c.id);
      if (!a) continue;
      const list = by.get(a);
      if (list) list.push(c);
      else by.set(a, [c]);
    }
    return [...by].map(([arc, books]): ArcRun => ({ arc, books }));
  });
  // "Vol. 13 to 24", "#1 to #6".
  function span(books: ComicCard[]) {
    const a = books[0].label;
    const b = books[books.length - 1].label;
    if (books.length === 1) return a;
    const m = a.match(/^(.*?)(\d[\d.]*)$/);
    const n = b.match(/^(.*?)(\d[\d.]*)$/);
    return m && n && m[1] === n[1] && m[1] !== "#" ? `${a} to ${n[2]}` : `${a} to ${b}`;
  }
  const readOf = (books: ComicCard[]) => books.filter((b) => b.read).length;
  const openArc = (arc: string) => nav.go({ name: "people", kind: "arc", value: arc });
  // A section's covers with a heading where each arc starts. An arc of one book here doesn't split
  // them, and neither does a section with no arc in it.
  function withHeads(items: Slot[]): Slot[] {
    if (!arcOf.size) return items;
    const runs: ArcRun[] = [];
    for (const it of items) {
      if (!it.c) continue;
      const a = arcOf.get(it.c.id) ?? null;
      const last = runs[runs.length - 1];
      if (last && last.arc === a) last.books.push(it.c);
      else runs.push({ arc: a, books: [it.c] });
    }
    for (const r of runs) if (r.arc && r.books.length < 2) r.arc = null;
    const merged: ArcRun[] = [];
    for (const r of runs) {
      const last = merged[merged.length - 1];
      if (last && !last.arc && !r.arc) last.books.push(...r.books);
      else merged.push(r);
    }
    if (!merged.some((r) => r.arc)) return items;
    const firstOf = new Map(merged.map((r) => [r.books[0].id, r]));
    const out: Slot[] = [];
    for (const it of items) {
      const h = it.c && firstOf.get(it.c.id);
      if (h) out.push({ id: `h${it.c!.id}`, h });
      out.push(it);
    }
    return out;
  }
  /* ---- A tab's name: its folder's, or one you give it (the folder isn't renamed). */
  let renaming = $state<string | null>(null);
  let tabName = $state("");
  function tabMenu(ev: MouseEvent, e: Edition) {
    if (!e.kind.startsWith("folder:")) return;
    ev.preventDefault();
    showMenu(ev, [
      { label: "Rename…", icon: "edit", action: () => ((tabName = e.name), (renaming = e.kind)) },
      ...(e.folderName ? [{ label: `Use the folder's name, ${e.folderName}`, icon: "undo" as const, action: () => renameTab(e.kind, null) }] : []),
    ]);
  }
  async function renameTab(kind: string, name: string | null) {
    renaming = null;
    if (!data) return;
    const was = data.editions.find((x) => x.kind === kind);
    if (name != null && (!name.trim() || name.trim() === was?.name)) return;
    await act(() => api.renameTab(data!.id, kind, name));
  }
  function choose(kind: Edition["kind"]) {
    const e = data?.editions.find((x) => x.kind === kind);
    if (!e) return;
    chosen = kind;
    endPicks();
    const start = startOf(e.sections.flatMap((s) => s.comics));
    if (start) pick(start);
  }
  /* ---- Dragging a format along the tabs. They stay where they are in the page while they slide over
     with transforms, and take their new places only on the drop, so nothing is laid out again midway. */
  const DRAG_START = 5;
  let drag = $state<{ kind: string; at: Record<string, number>; landing: boolean } | null>(null);
  let tabsEl = $state<HTMLElement>();
  let justDragged = false;
  function grab(e: PointerEvent, kind: string) {
    if (e.button !== 0 || !tabsEl || !data || drag) return;
    const tab = e.currentTarget as HTMLElement;
    const kinds = data.editions.map((x) => x.kind as string);
    const box = Object.fromEntries(kinds.map((k, i) => [k, tabsEl!.children[i].getBoundingClientRect()]));
    const gap = box[kinds[1]].left - box[kinds[0]].right;
    const base = box[kinds[0]].left;
    const far = box[kinds[kinds.length - 1]].right - box[kind].width;
    // Where each tab sits with the tabs in this order.
    const lefts = (order: string[]) => {
      const out: Record<string, number> = {};
      let x = base;
      for (const k of order) {
        out[k] = x;
        x += box[k].width + gap;
      }
      return out;
    };
    const offsets = (left: Record<string, number>) => Object.fromEntries(kinds.map((k) => [k, left[k] - box[k].left]));
    const startX = e.clientX;
    let started = false;
    let order = kinds;
    const move = (ev: PointerEvent) => {
      const dx = ev.clientX - startX;
      if (!started) {
        if (Math.abs(dx) < DRAG_START) return;
        started = true;
        tab.setPointerCapture(ev.pointerId);
      }
      const wanted = Math.max(base, Math.min(far, box[kind].left + dx));
      // The order that puts this tab's slot closest to where it's being held.
      const others = kinds.filter((k) => k !== kind);
      let best = Infinity;
      for (let i = 0; i <= others.length; i++) {
        const trial = [...others.slice(0, i), kind, ...others.slice(i)];
        const d = Math.abs(lefts(trial)[kind] - wanted);
        if (d < best) [best, order] = [d, trial];
      }
      drag = { kind, at: offsets({ ...lefts(order), [kind]: wanted }), landing: false };
    };
    const finish = (drop: boolean) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("keydown", esc, true);
      if (!started) return;
      // The click that ends a drag isn't a click on the tab.
      justDragged = true;
      setTimeout(() => (justDragged = false));
      const final = drop ? order : kinds;
      drag = { kind, at: offsets(lefts(final)), landing: true };
      setTimeout(() => {
        drag = null;
        if (final.join() !== kinds.join()) reorder(final);
      }, motionMs(130, 200));
    };
    const up = () => finish(true);
    const cancel = () => finish(false);
    const esc = (ev: KeyboardEvent) => {
      if (ev.key !== "Escape") return;
      ev.preventDefault();
      ev.stopPropagation();
      finish(false);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("keydown", esc, true);
  }
  function reorder(order: string[]) {
    if (!data) return;
    const sid = data.id;
    const moved = order[0] !== data.editions[0].kind;
    const editions = order.map((k) => data!.editions.find((x) => x.kind === k)!);
    data.editions = editions;
    data.formatOrder = order;
    undoableWith(
      moved ? `${printed(data.name)} now opens on ${editions[0].name}` : "Formats reordered",
      () => api.setFormatOrder(sid, order),
      async (before) => void (await api.setFormatOrder(sid, before)),
      () => {
        chosen = null;
        picked = null;
      },
    );
    if (moved) choose(editions[0].kind);
  }
  // The count by the series name is the format in view.
  const mainRead = $derived(inView.filter((c) => c.read).length);
  const mainCount = $derived(inView.length);

  /* ---- Read next: the page's one solid button, for the book to go on with in the format in view
     (the one you're partway through, else the first unread, else the first, to read again). */
  const next = $derived(startOf(inView));
  const allRead = $derived(inView.length > 0 && inView.every((c) => c.read));
  const seriesAllRead = $derived(all.every((b) => b.read));
  const nextWord = $derived(!next ? "" : allRead ? "Read again" : next.currentPage > 0 ? `Continue ${next.label}` : `Read ${next.label}`);
  const nextSub = $derived.by(() => {
    if (!next) return "";
    if (!allRead && next.currentPage > 0 && next.numPages) return `Page ${next.currentPage + 1} of ${next.numPages}`;
    const title = storyTitle(next);
    return allRead ? [next.label, title].filter(Boolean).join(" · ") : (title ?? "");
  });
  function readNext() {
    if (next) openReader(next.id, gallery?.querySelector<HTMLImageElement>(`[data-book="${next.id}"] img`) ?? null);
  }

  /* ---- The run at a glance: a block for each book in the format in view (filled once read, partly
     while you're in it, the next one ringed), its story arcs bracketed under it. A click on a block
     shows that book's details. Long runs pack their blocks closer, then touching. */
  let mapW = $state(0);
  const mapGap = $derived(inView.length <= 60 ? 3 : inView.length <= 150 ? 1 : 0);
  const block = $derived(inView.length ? (mapW - mapGap * (inView.length - 1)) / inView.length : 0);
  const arcState = (books: ComicCard[]) => {
    const r = readOf(books);
    const n = books.length;
    return r === n ? "read" : r ? `${r} of ${n} read` : `${n} ${unitWord(data?.isManga ?? false, n)}`;
  };
  // Each arc's bracket, in the first of up to three rows where it and its name fit; with no room
  // for the name, the bracket alone (the name in its tooltip).
  const LANE = 34;
  const brackets = $derived.by(() => {
    if (!mapW || !arcOf.size) return [];
    const runs: { arc: string; from: number; books: ComicCard[] }[] = [];
    inView.forEach((c, i) => {
      const a = arcOf.get(c.id);
      const last = runs[runs.length - 1];
      if (a && last && last.arc === a && last.from + last.books.length === i) last.books.push(c);
      else if (a) runs.push({ arc: a, from: i, books: [c] });
    });
    const ends: number[] = [];
    return runs
      .filter((r) => r.books.length > 1)
      .map((r) => {
        const x = r.from * (block + mapGap);
        const w = r.books.length * block + (r.books.length - 1) * mapGap;
        const state = arcState(r.books);
        const text = 7 * (arcName(r.arc).length + state.length) + 14;
        let lane = ends.findIndex((e) => e + 14 <= x);
        if (lane < 0 && ends.length < 3) lane = ends.length;
        const named = lane >= 0;
        if (!named) lane = ends.reduce((best, e, i) => (e < ends[best] ? i : best), 0);
        const span = named ? Math.min(Math.max(w, text), mapW - x) : w;
        ends[lane] = Math.max(ends[lane] ?? 0, x + span);
        return { ...r, x, w, span, lane, named, state };
      });
  });
  const lanes = $derived(brackets.reduce((n, b) => Math.max(n, b.lane + 1), 0));
  function mapClick(e: MouseEvent) {
    // The strip is slim, so a click just over or under a block counts as on it.
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const near = Math.floor(((e.clientX - box.left) / box.width) * inView.length);
    const c = inView[Number((e.target as HTMLElement).dataset?.i ?? near)];
    if (!c) return;
    endPicks();
    shut = false;
    pick(c);
  }
  const lines = (v: string | null | undefined) =>
    (v ?? "")
      .split("\n")
      .map((x) => x.trim())
      .filter(Boolean);
  // How many of the series' books each character or team is in, so a book's details list the
  // regulars before the walk-ons.
  let cast = $state(new Map<string, number>());
  $effect(() => {
    const sid = id;
    const ids = all.slice(0, 200).map((c) => c.id);
    if (!ids.length) return;
    api.casts(ids).then((list) => {
      if (sid !== id) return;
      const seen = new Map<string, number>();
      for (const [teams, characters] of list)
        for (const n of new Set([...lines(teams), ...lines(characters)])) seen.set(n, (seen.get(n) ?? 0) + 1);
      cast = seen;
    }, () => {});
  });

  /* ---- Naming a story arc by hand, for books Comic Vine has none for (or the wrong one). */
  let naming = $state<{ books: ComicCard[]; who: string } | null>(null);
  let arcText = $state("");
  let arcBusy = $state(false);
  let arcError = $state("");
  function askArc(books: ComicCard[], who: string) {
    // In the series' order, whatever order they were picked in: that's the order of the parts.
    const order = new Map(all.map((c, i) => [c.id, i]));
    const sorted = [...books].sort((a, b) => (order.get(a.id) ?? 0) - (order.get(b.id) ?? 0));
    const now = sorted.map((b) => arcRows.get(b.id) ?? "");
    arcText = now.every((a) => a === now[0]) ? now[0] : "";
    arcError = "";
    naming = { books: sorted, who };
  }
  async function saveArc(arc: string | null) {
    if (!naming || arcBusy) return;
    arcBusy = true;
    try {
      await act(() => api.nameArc(naming!.books.map((b) => b.id), arc));
      endPicks();
      naming = null;
    } catch (e) {
      arcError = String(e);
    } finally {
      arcBusy = false;
    }
  }

  async function act(fn: () => Promise<void>) {
    await fn();
    lib.version++;
  }

  function open() {
    if (!book) return;
    openReader(book.id, gallery?.querySelector<HTMLImageElement>(`[data-book="${book.id}"] img`) ?? null);
  }

  function seriesMenu(e: MouseEvent) {
    if (!data) return;
    const sid = data.id;
    const name = data.name.trim();
    const allBooks = data.sections.reduce((n, sec) => n + sec.comics.length, 0);
    showMenu(e, [
      ...(all.some((b) => !b.read) || data.wanted ? [{ ...wantItem({ series: sid }, data.wanted, name), quick: true, short: data.wanted ? "Take off" : "Want" }, "separator" as const] : []),
      { label: "Mark series as read", icon: "check", quick: true, short: "Mark read", action: () => undoable(`${name} marked as read`, () => api.setSeriesRead(sid, true)) },
      { label: "Mark series as unread", icon: "unread", action: () => undoable(`${name} marked as unread`, () => api.setSeriesRead(sid, false)) },
      "separator",
      { label: "Reading direction", icon: "readRtl", items: readAsItems(data.reading, (r) => api.setSeriesReading(sid, r)) },
      "separator",
      { label: data.cvVolumeId ? "Match again on Comic Vine…" : "Find on Comic Vine…", icon: "fetch", quick: true, short: "Details", action: findOnCv },
      // Annuals, specials and trades: Comic Vine series of their own, which matching the series can't reach.
      { label: "Find books in other Comic Vine series…", icon: "search", action: () => data && (sheets.matching = { seriesId: data.id, isManga: data.isManga, name: data.name, others: true }) },
      { label: "Show in Explorer", icon: "folder", action: () => first && api.reveal(first.id) },
      "separator",
      { label: "Move to another library…", icon: "move", quick: true, short: "Move", action: () => (files.move = { series: sid, title: name, library: data!.collectionId }) },
      {
        label: "Remove…",
        icon: "bin",
        quick: true,
        short: "Remove",
        action: () =>
          (removing.target = {
            series: sid,
            title: name,
            detail: `${allBooks} ${unitWord(data!.isManga, allBooks)}`,
            what: "its files",
            leaves: true,
          }),
      },
    ]);
  }

  function bookMenu(e: MouseEvent, c: ComicCard) {
    // Right-click on one of several picked books: the menu is for all of them. On any other book,
    // the picks go and it's for that one.
    if (many.includes(c.id) && many.length > 1) return manyMenu(e);
    endPicks();
    const name = `${printed(c.seriesName)} ${c.label}`;
    showMenu(e, [
      { label: c.read ? "Read again" : c.currentPage > 0 ? "Resume" : "Read", icon: "play", quick: true, short: c.read ? "Read again" : c.currentPage > 0 ? "Resume" : "Read", action: () => openReader(c.id) },
      "separator",
      c.read
        ? { label: "Mark as unread", icon: "unread", quick: true, short: "Unread", action: () => undoable(`${name} marked as unread`, () => api.setRead(c.id, false)) }
        : { label: "Mark as read", icon: "check", quick: true, short: "Mark read", action: () => undoable(`${name} marked as read`, () => api.setRead(c.id, true)) },
      { label: "Mark earlier ones as read", icon: "order", action: () => undoable(`Books before ${c.label} marked as read`, () => api.markReadBefore(c.id)) },
      ...(!c.read && c.currentPage > 0 ? [{ label: "Remove from Continue reading", icon: "close" as const, action: () => undoable(`${name} taken off`, () => api.hideFromReading(c.id)) }] : []),
      ...(c.read ? [] : ["separator" as const, data?.wantedBooks.includes(c.id) ? wantItem({ book: c.id }, true, name) : { label: "Want to read this book", icon: "bookmarkOutline" as const, action: () => want({ book: c.id }, true, name) }]),
      "separator",
      { label: "Edit details…", icon: "edit", quick: true, short: "Edit", action: () => (sheets.editing = c.id) },
      ...(beta.storyArcs ? [{ label: "Story arc…", icon: "arc" as const, action: () => askArc([c], name) }] : []),
      { label: "Find on Comic Vine…", icon: "fetch", action: () => findOne(c) },
      { label: "Show in Explorer", icon: "folder", action: () => api.reveal(c.id) },
      { label: "Move to…", icon: "move", quick: true, short: "Move", action: () => askMove([c], name) },
      { label: "Remove…", icon: "bin", quick: true, short: "Remove", action: () => askRemove([c], name) },
      "separator",
      // Its format, when its name gave the wrong idea. Kept in AionComics; the file isn't touched.
      formatMenu([c], name),
      "separator",
      { label: "Report a bug with this book…", icon: "alert", action: () => reportBook(c, name) },
    ]);
  }

  function findOne(c: ComicCard) {
    if (!data) return;
    const count = data.editions.find((x) => x.kind === c.edition)?.sections.reduce((n, s) => n + s.comics.length, 0);
    sheets.matching = { seriesId: data.id, isManga: data.isManga, name: data.name, comicId: c.id, label: c.label, count };
  }

  /** A report about this book: it's what the report is about, and its name goes with it if you like. */
  function reportBook(c: ComicCard, name: string) {
    startReport("bug");
    if (!rep.report) return;
    rep.report.context.book = { id: c.id, name, page: c.currentPage + 1, pages: c.numPages ?? 0, external: false };
    rep.report.about = [{ id: "book", icon: "fitPage", label: name }];
    rep.report.steps = [`Open ${name}`];
  }

  // The format list, for one book or several: "Format › Volume, Issue, … Sort automatically".
  function formatMenu(books: ComicCard[], who: string): MenuItem {
    const ids = books.map((b) => b.id);
    const now = books.every((b) => b.format === books[0].format) ? books[0].format : undefined;
    const set = (kind: EditionKind | null) => {
      endPicks();
      undoableWith(kind ? `${who} set to ${KIND_NAME[kind]}` : `${who} sorted automatically`, () => api.setEditions(ids, kind), api.restoreEditions);
    };
    return {
      label: "Format",
      icon: "strip",
      hint: now ? KIND_NAME[now] : books.length > 1 ? "Mixed" : undefined,
      items: [...KINDS.map((k) => ({ label: KIND_NAME[k], checked: now === k, action: () => set(k) })), "separator", { label: "Sort automatically", action: () => set(null) }],
    };
  }

  /* ---- Several books picked in the strip (Ctrl+click, Shift+click), changed together. */
  let many = $state<number[]>([]);
  let anchor: number | null = null;
  // Picking with the mouse alone: "Pick books" (or a cover's corner circle) starts it, and then a
  // click on a cover picks or unpicks it.
  let picking = $state(false);
  const choosing = $derived(picking || many.length > 0);
  function endPicks() {
    many = [];
    picking = false;
  }
  function togglePick(c: ComicCard) {
    many = many.includes(c.id) ? many.filter((x) => x !== c.id) : [...many, c.id];
    anchor = c.id;
  }
  // The buttons on the bar, for the books picked.
  const pickedBooks = () => all.filter((b) => manySet.has(b.id));
  const pickedWho = () => `${many.length} ${many.length === 1 ? "book" : "books"}`;
  $effect(() => {
    void id;
    endPicks();
    anchor = null;
  });
  const manySet = $derived(new Set(many));
  function manyMenu(e: MouseEvent) {
    const books = all.filter((b) => manySet.has(b.id));
    const who = `${books.length} books`;
    const batch = (list: ComicCard[], fn: (ids: number[]) => ReturnType<typeof api.hideManyFromReading>) => async () => {
      endPicks();
      return fn(list.map((b) => b.id));
    };
    const unread = books.filter((b) => !b.read);
    const read = books.filter((b) => b.read);
    const going = books.filter((b) => !b.read && b.currentPage > 0);
    showMenu(e, [
      ...(unread.length ? [{ label: "Mark as read", icon: "check" as const, quick: true, short: "Mark read", action: () => undoable(`${who} marked as read`, batch(unread, (ids) => api.setReadMany(ids, true))) }] : []),
      ...(read.length ? [{ label: "Mark as unread", icon: "unread" as const, quick: !unread.length, short: "Unread", action: () => undoable(`${who} marked as unread`, batch(read, (ids) => api.setReadMany(ids, false))) }] : []),
      ...(going.length ? [{ label: "Remove from Continue reading", icon: "close" as const, action: () => undoable(`${going.length} books taken off`, batch(going, api.hideManyFromReading)) }] : []),
      "separator",
      // Details for just these books; the rest of the series stays as it is.
      { label: "Find on Comic Vine…", icon: "fetch", quick: true, short: "Details", action: () => findSome(books) },
      ...(beta.storyArcs ? [{ label: "Story arc…", icon: "arc" as const, quick: true, short: "Arc", action: () => askArc(books, who) }] : []),
      { label: "Move to…", icon: "move", quick: true, short: "Move", action: () => askMove(books, who) },
      { label: "Remove…", icon: "bin", quick: true, short: "Remove", action: () => askRemove(books, who) },
      "separator",
      formatMenu(books, who),
    ]);
  }
  // The matcher for just these books.
  function findSome(books: ComicCard[]) {
    if (!data) return;
    endPicks();
    const kind = books.every((b) => b.edition === books[0].edition) ? books[0].edition : undefined;
    sheets.matching = {
      seriesId: data.id,
      isManga: data.isManga,
      name: data.name,
      comicIds: books.map((b) => b.id),
      // How many of that format the series has: for picking the Comic Vine series of the same length.
      count: kind ? data.editions.find((x) => x.kind === kind)?.sections.reduce((n, s) => n + s.comics.length, 0) : undefined,
    };
  }
  // Move to, for these books: into another series or a new one.
  function askMove(books: ComicCard[], title: string) {
    if (!data) return;
    endPicks();
    files.move = { books: books.map((b) => b.id), title, library: data.collectionId, seriesId: data.id };
  }
  // The Remove box for these books. Taking every book there is takes the page with it.
  function markPickedRead() {
    const books = pickedBooks().filter((b) => !b.read);
    const who = pickedWho();
    endPicks();
    if (books.length) undoable(`${who} marked as read`, () => api.setReadMany(books.map((b) => b.id), true));
  }
  function askRemove(books: ComicCard[], title: string, deleteNow = false) {
    if (!data) return;
    const all = data.sections.reduce((n, sec) => n + sec.comics.length, 0);
    const one = books.length === 1;
    endPicks();
    removing.target = {
      books: books.map((b) => b.id),
      title,
      detail: `${books.length} ${unitWord(data.isManga, books.length)}`,
      what: one ? "the file" : "the files",
      leaves: books.length >= all,
      deleteNow,
    };
  }
  function clickPick(e: MouseEvent, c: ComicCard) {
    if (e.ctrlKey || e.metaKey) {
      // Starting from the book on show, as Explorer starts from the one selected.
      const base = many.length ? many : book ? [book.id] : [];
      many = base.includes(c.id) ? base.filter((x) => x !== c.id) : [...base, c.id];
      anchor = c.id;
    } else if (e.shiftKey) {
      const ids = onShow.map((x) => x.id);
      const from = ids.indexOf(anchor ?? book?.id ?? c.id);
      const to = ids.indexOf(c.id);
      many = from < 0 ? [c.id] : ids.slice(Math.min(from, to), Math.max(from, to) + 1);
    } else if (choosing) {
      togglePick(c);
    } else {
      endPicks();
      // The book whose details are open closes them; any other opens its own.
      if (c.id === book?.id && !shut) shut = true;
      else {
        shut = false;
        pick(c);
      }
    }
  }
  const KINDS: EditionKind[] = ["volume", "issue", "chapter", "collection", "deluxe", "omnibus", "annual", "special"];
  const PLURAL: Record<string, string> = {
    order: "In order",
    volume: "Volumes",
    issue: "Issues",
    chapter: "Chapters",
    collection: "Collections",
    deluxe: "Deluxe editions",
    omnibus: "Omnibus",
    annual: "Annuals",
    special: "Specials",
  };
  const KIND_NAME: Record<string, string> = {
    order: "In order",
    volume: "Volume",
    issue: "Issue",
    chapter: "Chapter",
    collection: "Collection",
    deluxe: "Deluxe edition",
    omnibus: "Omnibus",
    annual: "Annual",
    special: "Special",
  };

  /* ---- Every book as a big cover, a row at a time; the chosen one's details are in a bar along
     the window's bottom. */
  let gallery = $state<HTMLElement>();
  let shut = $state(false);
  $effect(() => {
    void id;
    shut = false;
  });
  const drawer = $derived(!!book && !shut);
  // The book on show, or else the next one to read, is ready to open before you ask for it.
  const likely = $derived(reader.id !== null ? 0 : ((drawer ? book?.id : next?.id) ?? 0));
  $effect(() => {
    if (likely) return readyLater([likely]);
  });
  /** How tall the details' bar is, folded. */
  const BAR = 152;

  /** "More" in the details. */
  let unfolded = $state(false);

  // From Comic Vine, for a book matched to an issue: its other covers, and its characters' and
  // teams' pictures. Asked for once the details have been open a moment. A book just matched may
  // still be waiting for its credits and characters: those come first, ahead of the other books'.
  // Then the covers and the people go their own ways, so neither waits for the other, and what doesn't come is asked for
  // again by itself, a few times. Credits still missing after the covers are filled in from Metron,
  // with a key for it.
  const AGAIN = [3000, 12_000, 45_000];
  let covers = $state.raw<CvCover[]>([]);
  let coversAre = $state<"looking" | "failed" | "done">("done");
  let people = $state.raw<CvFace[]>([]);
  let teams = $state.raw<CvFace[]>([]);
  // The characters last, so one that shares a team's name keeps its own picture.
  const faces = $derived([...teams, ...people]);
  let extrasFor = -1;
  let retried = $state(0);
  let viewing = $state<number | null>(null);
  const openId = $derived(drawer ? (book?.id ?? null) : null);
  // How often each has failed for this book, and when it may be asked for next: kept while other
  // books' details come in, which looks at all this again.
  const unasked = () => ({ covers: { n: 0, at: 0 }, people: { n: 0, at: 0 }, teams: { n: 0, at: 0 } });
  let missed = unasked();
  function retryCovers() {
    coversAre = "looking";
    missed = unasked();
    retried++;
  }
  $effect(() => {
    // Looked at again when something changes (it may have been matched since), but what's here for
    // this book stays up meanwhile.
    void lib.version;
    void retried;
    const id = openId;
    if (extrasFor !== (id ?? -1)) {
      covers = [];
      people = [];
      teams = [];
      viewing = null;
      coversAre = id ? "looking" : "done";
      missed = unasked();
    }
    extrasFor = id ?? -1;
    if (!id) return;
    let left = false;
    const timers = new Set<number>();
    const later = (f: () => void, ms: number) => {
      const t = window.setTimeout(() => (timers.delete(t), f()), ms);
      timers.add(t);
    };
    function get<T>(how: { n: number; at: number }, ask: () => Promise<T>, got: (v: T) => void, gaveUp = () => {}) {
      const go = async () => {
        const answer = await ask().then((v) => ({ v }), () => null);
        if (left) return;
        if (answer) {
          how.n = how.at = 0;
          return got(answer.v);
        }
        const ms = AGAIN[Math.min(how.n, AGAIN.length - 1)];
        how.at = performance.now() + ms;
        if (how.n++ < AGAIN.length) later(go, ms);
        else gaveUp();
      };
      later(go, Math.max(0, how.at - performance.now()));
    }
    const fill = async () => {
      // This runs again, with the credits in.
      if (!remote && (await api.metronFill(id).catch(() => false))) lib.version++;
    };
    later(async () => {
      if (!remote && (await api.cvDetailsNow(id).catch(() => false))) {
        // As above: this runs again with the new details.
        lib.version++;
        return;
      }
      if (left) return;
      get(missed.covers, () => api.cvBookCovers(id), (v) => ((covers = v), (coversAre = "done"), fill()), () => {
        coversAre = covers.length ? "done" : "failed";
        fill();
      });
      // The teams once the characters have answered, or failed to: with the teams' pictures alone,
      // everyone else would be a letter for a moment.
      let asked = false;
      const then = () => {
        if (asked || left) return;
        asked = true;
        get(missed.teams, () => api.cvBookTeams(id), (v) => (teams = v));
      };
      get(missed.people, () => api.cvBookFaces(id).finally(then), (v) => (people = v));
    }, 300);
    return () => {
      left = true;
      timers.forEach(clearTimeout);
    };
  });
  async function pick(c: ComicCard) {
    picked = c.id;
    anchor = c.id;
    await tick();
    cardOf(c)?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }
  const cardOf = (c: ComicCard) => gallery?.querySelector<HTMLElement>(`[data-book="${c.id}"]`);

  // How big the covers are: Ctrl + the mouse wheel, remembered.
  const SIZE_KEY = "aion.cover-size";
  // A phone fits three covers across, closer together.
  const GAP = $derived(viewport.phone ? 14 : 26);
  let size = $state(Number((() => { try { return localStorage.getItem(SIZE_KEY); } catch { return null; } })()) || 190);
  let galleryW = $state(0);
  const cols = $derived(Math.max(1, Math.floor((galleryW + GAP) / ((viewport.phone ? 100 : size) + GAP))));
  const trackW = $derived((galleryW - GAP * (cols - 1)) / cols);
  function onwheel(e: WheelEvent) {
    if (!e.ctrlKey || reader.id !== null) return;
    e.preventDefault();
    size = Math.max(130, Math.min(340, size - Math.sign(e.deltaY) * 20));
    try {
      localStorage.setItem(SIZE_KEY, String(size));
    } catch {}
  }
  // Only attach a non-passive wheel listener while Ctrl is held so regular scrolling stays on the GPU compositor thread.
  $effect(() => {
    let listening = false;
    const attach = () => {
      if (listening) return;
      listening = true;
      window.addEventListener("wheel", onwheel, { passive: false });
    };
    const detach = () => {
      if (!listening) return;
      listening = false;
      window.removeEventListener("wheel", onwheel);
    };
    const down = (e: KeyboardEvent) => e.key === "Control" && attach();
    const up = (e: KeyboardEvent) => e.key === "Control" && detach();
    window.addEventListener("keydown", down);
    window.addEventListener("keyup", up);
    window.addEventListener("blur", detach);
    return () => {
      detach();
      window.removeEventListener("keydown", down);
      window.removeEventListener("keyup", up);
      window.removeEventListener("blur", detach);
    };
  });
  // The wheel scrolls a row of tabs too long to fit sideways, while the pointer is over it.
  $effect(() => {
    const el = tabsEl;
    if (!el) return;
    const sideways = (e: WheelEvent) => {
      if (e.ctrlKey || el.scrollWidth <= el.clientWidth || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
      e.preventDefault();
      el.scrollLeft += e.deltaY;
    };
    // Faded at the edge while more tabs are off to the right.
    const edge = () => (tabsMore = el.scrollLeft + el.clientWidth < el.scrollWidth - 2);
    const seen = new ResizeObserver(edge);
    seen.observe(el);
    edge();
    el.addEventListener("wheel", sideways, { passive: false });
    el.addEventListener("scroll", edge);
    return () => {
      seen.disconnect();
      el.removeEventListener("wheel", sideways);
      el.removeEventListener("scroll", edge);
    };
  });
  let tabsMore = $state(false);

  // A book's place in a list. By id: a format's lists and the whole series' are separate copies.
  const at = (books: { id: number | string }[], c: ComicCard | undefined) => (c ? books.findIndex((b) => b.id === c.id) : -1);

  // Precompute story titles and per-section slot lists once per view change instead of inside template loops.
  const subById = $derived.by(() => {
    const map = new Map<number, string | null>();
    for (const c of inView) map.set(c.id, storyTitle(c));
    return map;
  });
  // Covers scanned a few pixels apart share the section's usual shape, so their tops line up. One
  // that's really another shape keeps its own.
  const usualShape = (books: ComicCard[]) => {
    const r = books.flatMap((b) => (b.coverRatio ? [b.coverRatio] : [])).sort((a, b) => a - b);
    return r.length ? r[r.length >> 1] : null;
  };
  const shapeOf = (ratio: number | null, usual: number | null) =>
    ratio && usual && Math.abs(ratio / usual - 1) < 0.06 ? usual : ratio;
  const sectionViews = $derived.by(() =>
    showing.map((s, si) => {
      const list = withHeads(si === ghostAt && ghosts.length ? slots(s.comics, ghosts) : s.comics.map((c): Slot => ({ id: c.id, c })));
      const titled = s.comics.some((c) => !!subById.get(c.id));
      return { s, list, titled, usual: usualShape(s.comics) };
    }),
  );

  // A fresh visit (not Back) to a long series scrolls the book you're on into view.
  let landed = $state<number | null>(null);
  $effect(() => {
    if (!data || !book || landed === id || !gallery) return;
    landed = id;
    // With the drive away it stays at the top, where the closed sign hangs, unless a book was asked for.
    const fresh = !nav.stack[nav.stack.length - 1].scroll && !(untrack(() => away.now) && startBook === undefined);
    const show = (behavior: ScrollBehavior) => {
      const card = gallery?.querySelector<HTMLElement>(`[data-book="${book!.id}"]`);
      if (fresh && card && card.getBoundingClientRect().bottom > window.innerHeight - BAR) card.scrollIntoView({ block: "center", behavior });
    };
    if (untrack(() => opening)) goDown = () => show("smooth");
    else tick().then(() => show("auto"));
  });

  // Opened from its cover, or its panel on Home: that grows into the frame round the name (see
  // grow.ts), and the letters run through the series' covers. The book you're on is scrolled to once
  // they've stopped, unless you've done something in the meantime.
  let top = $state<HTMLElement>();
  let opening = $state(untrack(() => growingInto(`s${id}`)));
  const grown = untrack(() => opening);
  const runs = $derived.by(() => {
    const ids = grown ? (front?.sections.flatMap((s) => s.comics) ?? all).slice(0, 14).map((c) => c.id) : [];
    return ids.length > 1 ? Array.from({ length: Math.max(4, ids.length) }, (_, i) => ids[i % ids.length]) : [];
  });
  let settled = $state(false);
  let goDown: (() => void) | null = null;
  $effect(() => {
    if (opening || !settled || !goDown) return;
    const t = setTimeout(() => (goDown?.(), (goDown = null)), 120);
    return () => clearTimeout(t);
  });
  $effect(() => {
    if (!grown) return;
    const stay = () => (goDown = null);
    const what = ["wheel", "pointerdown", "keydown", "touchstart"] as const;
    what.forEach((w) => window.addEventListener(w, stay, { capture: true, passive: true }));
    return () => what.forEach((w) => window.removeEventListener(w, stay, { capture: true }));
  });
  let stopGrowing: (() => void) | undefined;
  $effect(() => () => stopGrowing?.());
  $effect(() => {
    if (!top || !gallery || !grown || stopGrowing) return;
    const frame = top;
    stopGrowing = () => {};
    laidOut().then(() => {
      stopGrowing = growOnto(frame, (cover) => gallery?.querySelector<HTMLElement>(`[data-book="${cover}"] .cover`) ?? null, () => (opening = false));
    });
  });

  // The cover clicked in the library flies to its place here, or to the book you're on when its own
  // is out of view; Back takes it home again.
  const coverOf = (book: number) => gallery?.querySelector<HTMLImageElement>(`[data-book="${book}"] img`);
  $effect(() => {
    if (!data || !book || !gallery) return;
    const trip = takeCarried(id);
    if (!trip) return;
    laidOut().then(() => {
      const own = trip.cover != null ? coverOf(trip.cover) : null;
      setDown(trip.held, own && mostlyVisible(own.getBoundingClientRect()) ? own : book && coverOf(book.id));
    });
  });
  $effect(() => {
    const leaving = (to: { name: string }) => {
      if (to.name === "collection" || to.name === "wanted") shrinkFrom(top, tileOf(id), carryBack(id, coverOf, [book?.id]));
      else if (to.name === "home") shrinkFrom(top, `s${id}`);
    };
    nav.leaving = leaving;
    return () => {
      if (nav.leaving === leaving) nav.leaving = null;
    };
  });

  // Books hidden, deleted or moved away: the rest close up. Ones just added drop into place.
  const shelf = new Reflow(() => gallery, () => [...(gallery?.querySelectorAll<HTMLElement>(".card, .arc-head") ?? [])]);
  $effect(() => () => shelf.stop());
  let known: Set<string> | null = null;
  $effect.pre(() => {
    void data;
    untrack(() => shelf.before());
  });
  $effect(() => {
    void data;
    untrack(() => {
      const had = known;
      known = data && new Set(all.map((c) => String(c.id)));
      shelf.after((el) => !!had && !!el.dataset.book && !had.has(el.dataset.book));
    });
  });

  // ← → step through the books, ↑ ↓ a row, Enter opens the one picked, Esc closes its details.
  function onkey(e: KeyboardEvent) {
    if (reader.id !== null || search.open || boxOpen() || e.defaultPrevented) return;
    if (naming && e.key === "Escape") {
      e.preventDefault();
      naming = null;
      return;
    }
    if (e.key === "Escape" && (choosing || drawer)) {
      e.preventDefault();
      if (choosing) endPicks();
      else if (unfolded) unfolded = false;
      else shut = true;
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    // Tab from the book on show goes on to its details.
    if (e.key === "Tab" && drawer && book && e.target === cardOf(book)) {
      e.preventDefault();
      document.querySelector<HTMLElement>(".bookbar button")?.focus();
      return;
    }
    if ((e.target as HTMLElement)?.closest?.("input, textarea, select, [contenteditable]")) return;
    // Enter with nothing picked, or on a cover (after clicking it), reads the book on show.
    if (book && (bareEnter(e) || (e.key === "Enter" && (e.target as HTMLElement)?.closest?.(".card")))) {
      e.preventDefault();
      return open();
    }
    if (!book) return;
    let to: ComicCard | undefined;
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") to = onShow[at(onShow, book) + (e.key === "ArrowRight" ? 1 : -1)];
    else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      const cards = [...(gallery?.querySelectorAll<HTMLElement>("[data-book]") ?? [])];
      const from = cards.find((el) => el.dataset.book === String(book!.id));
      const el = from && nearest(cards, from, e.key === "ArrowDown" ? "down" : "up");
      to = el ? all.find((c) => String(c.id) === el.dataset.book) : undefined;
    } else return;
    e.preventDefault();
    if (to) pick(to);
  }
</script>

<svelte:window onkeydown={onkey} />

{#if data}
  <div class="screen" class:opening style:--grow="{growMs()}ms">
    <!-- The name as a comic panel, as on collection pages: inked frame, how many and how far in a
         caption box on its corner, a cover printed behind the letters. -->
    <div class="top" class:inked={look.backdrop && backdrop} bind:this={top}>
      <div class="caption count">
        {mainCount.toLocaleString()} {!edition ? unitWord(data.isManga, mainCount) : mainCount === 1 ? KIND_NAME[edition.format] : PLURAL[edition.format]} · {mainRead === mainCount && mainCount ? "all read" : `${mainRead.toLocaleString()} read`}
      </div>
      {#if look.backdrop && backdrop}
        <InkPrint id={backdrop.id} hue={backdrop.hue} at={backdrop.at} />
      {/if}
      <LetterHeadline text={headline.title} covers={letterCovers} series flick={runs} wait={grown ? growMs() * 0.9 : 0} onsettle={() => (settled = true)} />
      {#if headline.by}<div class="caption byline">{headline.by}</div>{/if}
      <Dark deep={0.66} />
      <ShopSign small />
    </div>
    <!-- Where it lives and who made it; fetching its details, and more. -->
    <header class="series">
      <div class="names">
        <button class="crumb link" onclick={() => nav.go({ name: "collection", id: data!.collectionId })}>{data.collectionName}</button>
        {#if by}<span class="by">· {by}</span>{/if}
        <span class="series-stars" title={seriesStarsTitle}>
          <Stars value={data.stars.own ?? data.stars.average} size={14} gap={2} onrate={rateSeries} bind:preview={seriesPreview} label="Rate {data.name}" />
          {#if seriesPreview}
            <span class="fine">{STAR_WORDS[seriesPreview - 1]}</span>
          {:else if data.stars.own == null && data.stars.average != null}
            <span class="fine">{data.stars.average.toFixed(1)}</span>
          {/if}
        </span>
      </div>
      <div class="tools">
        {#if next}
          <button class="btn next" title={allRead ? `Read ${next.label} again` : `${nextWord} (Enter)`} onclick={readNext}>
            <span class="nc"><Cover id={next.id} ratio={next.coverRatio} width={26} /></span>
            <span class="nt"><span class="nw">{nextWord}</span>{#if nextSub}<span class="ns">{nextSub}</span>{/if}</span>
          </button>
        {/if}
        <!-- On your Want to read list, or not: filled in when it is. -->
        <button
          class="ico named"
          class:on={data.wanted}
          title={data.wanted ? "On your Want to read list. Press to take it off" : seriesAllRead ? "You've read it all" : "Want to read"}
          aria-label="Want to read"
          aria-pressed={data.wanted}
          disabled={!data.wanted && seriesAllRead}
          onclick={() => want({ series: data!.id }, !data!.wanted, data!.name.trim())}
        >
          <Icon name={data.wanted ? "bookmark" : "bookmarkOutline"} size={18} /><span class="name">Want</span>
        </button>
        <button class="ico named" class:on={choosing} title="Pick books, to change or delete several at once" aria-label="Pick books" aria-pressed={choosing} onclick={() => (choosing ? endPicks() : (picking = true))}>
          <Icon name="select" size={18} /><span class="name">Pick</span>
        </button>
        <button
          class="ico named pc-only"
          title="Add {unitWord(data.isManga, 2)}"
          aria-label="Add {unitWord(data.isManga, 2)}"
          onclick={(e) => addMenu(e, { series: data!.id, title: data!.name })}
        >
          <Icon name="plus" size={18} /><span class="name">Add</span>
        </button>
        <!-- Always here, so a series can fetch its details again (a new issue, a wrong match). -->
        <span class="cvspot">
        {#if noKey && !data.cvVolumeId}
          <!-- No Comic Vine key yet: Details opens the box that takes one. -->
          <button
            class="ico named nudge cvkey-toggle pc-only"
            class:on={keyBox}
            title="Comic Vine can fill in this series' details"
            aria-label="Add details from Comic Vine"
            aria-expanded={keyBox}
            onclick={() => (keyBox = !keyBox)}
          >
            <Icon name="fetch" size={18} /><span class="name">Details</span>
          </button>
        {:else}
          <button
            class="ico named pc-only"
            class:nudge={!!offer}
            title={offer ? `Comic Vine has ${offer.name}${offer.startYear ? ` (${offer.startYear}${offer.publisher ? `, ${offer.publisher}` : ""})` : ""}: add its details` : cvLabel}
            aria-label={cvLabel}
            onclick={findOnCv}
          >
            <Icon name="fetch" size={18} /><span class="name">Details</span>
          </button>
        {/if}
        {#if keyBox}
          <CvKeyBox
            name={data.name}
            cover={inView[0]?.id ?? all[0]?.id}
            onclose={() => {
              keyBox = false;
              keyAdded++;
            }}
            onfind={() => {
              keyBox = false;
              keyAdded++;
              findOnCv();
            }}
          />
        {/if}
        </span>
        <button class="ico named pc-only" title="More" aria-label="More" onclick={seriesMenu} oncontextmenu={seriesMenu}><Icon name="more" size={18} /><span class="name">More</span></button>
      </div>
    </header>

    <!-- The run at a glance, its story arcs bracketed under it, each opening its reading order. -->
    {#if inView.length > 1}
      <div class="runmap" bind:clientWidth={mapW}>
        <!-- A mouse shortcut: the covers below are the way in by keyboard. -->
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
        <div
          class="blocks"
          class:dense={mapGap < 3}
          style:gap="{mapGap}px"
          role="img"
          aria-label="{mainRead} of {inView.length} read{next && !allRead ? `, next ${next.label}` : ''}"
          onclick={mapClick}
        >
          {#each inView as c, i (c.id)}
            {@const sub = subById.get(c.id)}
            <i
              class:r={c.read}
              class:p={!c.read && c.currentPage > 0}
              class:n={c.id === next?.id && !allRead}
              style:--w="{!c.read && c.currentPage > 0 && c.numPages ? ((c.currentPage + 1) / c.numPages) * 100 : 0}%"
              title="{c.label}{sub ? ` · ${sub}` : ''}{c.read ? ' · read' : ''}"
              data-i={i}
            ></i>
          {/each}
        </div>
        <div class="ends"><span>{inView[0].label}</span><span>{inView[inView.length - 1].label}</span></div>
        {#if brackets.length}
          <div class="brackets" style:height="{lanes * LANE}px">
            {#each brackets as b (b.from)}
              <button
                class="bracket"
                style:left="{b.x}px"
                style:top="{b.lane * LANE}px"
                style:width="{b.span}px"
                title="{arcName(b.arc)}, {span(b.books)} · {b.state}: its reading order"
                onclick={() => openArc(b.arc)}
              >
                <span class="bk" style:width="{b.w}px"></span>
                {#if b.named}<span class="bl">{arcName(b.arc)} <span class="bs">{b.state}</span></span>{/if}
              </button>
            {/each}
          </div>
        {:else if seriesArcs.length}
          <!-- Arcs in another format of this series. -->
          <p class="arc-links">
            Story {seriesArcs.length === 1 ? "arc" : "arcs"}
            {#each seriesArcs as a (a.arc)}
              <button class="link" title="{span(a.books)} · {arcState(a.books)}: its reading order" onclick={() => openArc(a.arc!)}>{arcName(a.arc!)}</button>
            {/each}
          </p>
        {/if}
      </div>
    {/if}


    {#if data.backfill}
      {@const b = data.backfill}
      <p class="backfill pc-only" title="You're on {b.beforeLabel}">
        {b.count} earlier {unitWord(data.isManga, b.count)} read?
        <button class="ico" title="Mark them read" aria-label="Mark them read" onclick={() => undoable(`${b.count} earlier ${unitWord(data!.isManga, b.count)} marked as read`, () => api.markReadBefore(b.beforeId))}>
          <Icon name="check" size={16} />
        </button>
        <button class="ico" title="Not now" aria-label="Not now" onclick={() => act(() => api.dismissBackfill(data!.id))}>
          <Icon name="close" size={15} />
        </button>
      </p>
    {/if}

    <!-- One format at a time; what's picked with Ctrl or Shift; what's missing. -->
    {#if data.editions.length > 1 || choosing || gaps.length || newHere.length}
      <div class="bar">
        {#if data.editions.length > 1}
          <div class="tabs" class:more={tabsMore} class:dragging={drag && !drag.landing} class:landing={drag?.landing} role="tablist" aria-label="Formats" bind:this={tabsEl}>
            {#each data.editions as e (e.kind)}
              <button
                class="tab"
                class:on={e.kind === edition?.kind}
                class:held={drag?.kind === e.kind}
                role="tab"
                aria-selected={e.kind === edition?.kind}
                title={e.kind.startsWith("folder:") ? `Drag to reorder; right-click to rename. This series opens on the first one.${e.folderName ? ` The folder: ${e.folderName}` : ""}` : "Drag to reorder. This series opens on the first one."}
                style:transform={drag ? `translateX(${drag.at[e.kind]}px)` : undefined}
                onpointerdown={(ev) => renaming !== e.kind && grab(ev, e.kind)}
                onclick={() => !justDragged && renaming !== e.kind && choose(e.kind)}
                oncontextmenu={(ev) => tabMenu(ev, e)}
                ondblclick={() => e.kind.startsWith("folder:") && ((tabName = e.name), (renaming = e.kind))}
              >
                {#if renaming === e.kind}
                  <!-- svelte-ignore a11y_autofocus -->
                  <input
                    class="tab-name"
                    bind:value={tabName}
                    aria-label="The tab's name"
                    size={Math.max(4, tabName.length)}
                    autofocus
                    onclick={(ev) => ev.stopPropagation()}
                    onkeydown={(ev) => {
                      ev.stopPropagation();
                      if (ev.key === "Enter") renameTab(e.kind, tabName);
                      if (ev.key === "Escape") renaming = null;
                    }}
                    onblur={() => renaming === e.kind && renameTab(e.kind, tabName)}
                  />
                {:else}
                  <span class="tn">{e.name}</span>
                {/if}<span class="n fine">{count(e)}</span>
              </button>
            {/each}
          </div>
        {/if}
        {#if choosing}
          <span class="picked" role="toolbar" aria-label="Picked books">
            <span class="fine" role="status">{many.length ? `${many.length} picked` : "Click books to pick them"}</span>
            <button class="link" onclick={() => (many = onShow.map((b) => b.id))}>Pick all</button>
            {#if many.length}
              <span class="tools">
                <button class="tool" title="Mark the picked books as read" aria-label="Mark as read" onclick={markPickedRead}><Icon name="check" size={16} /><span>Read</span></button>
                <button class="tool" title="Get details from Comic Vine for the picked books" aria-label="Find on Comic Vine" onclick={() => findSome(pickedBooks())}><Icon name="fetch" size={16} /><span>Details</span></button>
                {#if beta.storyArcs}<button class="tool" title="Name the story arc they're in" aria-label="Story arc" onclick={() => askArc(pickedBooks(), pickedWho())}><Icon name="arc" size={16} /><span>Arc</span></button>{/if}
                <button class="tool" title="Move to another series" aria-label="Move to" onclick={() => askMove(pickedBooks(), pickedWho())}><Icon name="move" size={16} /><span>Move</span></button>
                <button class="tool" title="To the Recycle Bin, if it has room" aria-label="Delete" onclick={() => askRemove(pickedBooks(), pickedWho(), true)}><Icon name="bin" size={16} /><span>Delete</span></button>
              </span>
            {/if}
            <button class="tool" title="Stop picking (Esc)" aria-label="Stop picking" onclick={endPicks}><Icon name="close" size={16} /><span>Done</span></button>
          </span>
        {:else if gaps.length || newHere.length}
          <span class="missing fine">
            {#if newHere.length}<span class="new" title="On Comic Vine, after the last one you have">{newLine}</span>{/if}
            {#if newHere.length && gaps.length}<span class="sep">·</span>{/if}
            {#if gaps.length}<span title="Not in your library">{gaps.map((n) => `#${n}`).join(", ")} missing</span>{/if}
          </span>
        {/if}
      </div>
    {/if}

    <!-- Every book as a cover. Click one for its details under its row (again to close them),
         double-click to read; Ctrl and Shift pick several. -->
    <nav class="gallery" class:multi={many.length > 0} class:choosing bind:this={gallery} bind:clientWidth={galleryW} aria-label="Books in this series">
      {#if cvHere}
        {@const unit = cvHere.kind === "volume" ? "volumes" : "issues"}
        <div class="cvbar">
          {#if cvHere.missing.length}
            <span><b>{cvHere.have.toLocaleString()} of {cvHere.total.toLocaleString()}</b> {unit} · {cvHere.missing.length.toLocaleString()} not in your library, from Comic Vine</span>
            <button class="sw" role="switch" aria-checked={showMissing} onclick={toggleMissing}>Show missing<i class:on={showMissing}></i></button>
          {:else}
            <span>All {cvHere.total.toLocaleString()} {unit} out so far are here, from Comic Vine</span>
          {/if}
        </div>
      {/if}
      {#each sectionViews as { s, list, titled, usual }, si (si)}
        {#if s.name}<div class="gname">{s.name}</div>{/if}
        <div class="grid" class:tight={trackW < 150} style:grid-template-columns="repeat({cols}, minmax(0, 1fr))" style:column-gap="{GAP}px">
          {#each list as it, j (it.id)}
            {#if it.h}
              {@const h = it.h}
              {@const r = readOf(h.books)}
              {@const n = h.books.length}
              <div class="arc-head" class:plain={!h.arc}>
                {#if h.arc}
                  {@const arc = h.arc}
                  <button class="ah-name" title="{arcName(arc)}: its reading order" onclick={() => openArc(arc)}>{arcName(arc)}</button>
                  <span class="ah-sub">{span(h.books)} · {r === n ? "read" : r ? `${r} of ${n} read` : `${n} ${unitWord(data.isManga, n)}`}</span>
                  {#if r && r < n}<span class="ah-bar"><i style:width="{(r / n) * 100}%"></i></span>{/if}
                  <button class="ah-go link" onclick={() => openArc(arc)}>Reading order ›</button>
                {:else}
                  <span class="ah-name">{span(h.books)}</span>
                  <span class="ah-sub">No story arc listed</span>
                {/if}
              </div>
            {:else if it.g}
              {@const g = it.g}
              {@const mark = cvHere?.kind === "volume" ? `Vol. ${g.number ?? "?"}` : `#${g.number ?? "?"}`}
              <div class="card ghost" title="{mark}{g.name ? ` · ${g.name}` : ''}: not in your library (from Comic Vine)">
                <span class="art"><span class="blank">{#if g.image}<img src={g.image} alt="" loading="lazy" decoding="async" onerror={(e) => askAgain(e, g.image!)} />{/if}</span></span>
                <span class="cap"><span class="no">{mark}</span>{#if g.date}<span class="holds">{g.date.slice(0, 4)}</span>{/if}<span class="state">Missing</span></span>
                {#if titled}<span class="name">{g.name ?? ""}</span>{/if}
              </div>
            {:else if it.c}
            {@const c = it.c}
            {@const sub = subById.get(c.id)}
            {@const picked = manySet.has(c.id)}
            <button
              class="card"
              class:on={c.id === book?.id}
              class:open={c.id === book?.id && drawer}
              class:done={c.read}
              class:sel={picked}
              data-book={c.id}
              data-ready={c.id}
              title="{c.label}{sub ? ` · ${sub}` : ''}"
              aria-pressed={choosing ? picked : undefined}
              aria-expanded={c.id === book?.id ? drawer : undefined}
              onclick={(e) => clickPick(e, c)}
              ondblclick={() => openReader(c.id, gallery?.querySelector<HTMLImageElement>(`[data-book="${c.id}"] img`) ?? null)}
              oncontextmenu={(e) => bookMenu(e, c)}
            >
              <span class="art">
                <Cover id={c.id} ratio={shapeOf(c.coverRatio, usual)} />
                {#if picked}<span class="mark"><Icon name="check" size={12} stroke={2.5} /></span>
                {:else}
                  <!-- Hovered, or while picking: a circle to pick it with a click. -->
                  <span class="pickme" role="presentation" title="Pick" onclick={(e) => (e.stopPropagation(), togglePick(c))} ondblclick={(e) => e.stopPropagation()}></span>
                {/if}
                {#if !c.read && c.currentPage > 0 && c.numPages}
                  <span class="line"><i style:width="{((c.currentPage + 1) / c.numPages) * 100}%"></i></span>
                {/if}
              </span>
              <span class="cap">
                <span class="no" class:long={c.label.length > 12}>{c.label}</span>
                {#if c.rating}<span class="rated" title="Your rating"><svg width="11" height="11" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3.6l2.55 5.2 5.75.84-4.16 4.05.98 5.72L12 16.7l-5.12 2.7.98-5.72L3.7 9.64l5.75-.84z" /></svg>{c.rating}</span>{/if}
                {#if c.collects}<span class="holds">{c.collects}</span>{:else if c.after}<span class="holds" title="Comes after {c.after} in the story">after {c.after}</span>{/if}
                {#if c.read}<span class="state tick" title="Read" in:stamp><Icon name="check" size={12} stroke={2.5} /><span class="word">Read</span></span>
                {:else if c.currentPage > 0 && c.numPages}<span class="state now">Page {c.currentPage + 1} of {c.numPages}</span>{/if}
              </span>
              <!-- Where any book in a section has a title, each keeps two lines for one, so covers stay in line. -->
              {#if titled}<span class="name">{sub ?? ""}</span>{/if}
            </button>
            {/if}
          {/each}
        </div>
      {/each}
    </nav>
  </div>
{/if}


{#if naming && beta.storyArcs}
  {@const n = naming.books.length}
  <Sheet label="Story arc" caption="Story arc" title={n === 1 ? naming.books[0].label : `${n} books`} sub={n === 1 ? naming.who : `${printed(naming.books[0].seriesName)} ${span(naming.books)}`} onclose={() => (naming = null)}>
    <form class="as-body" onsubmit={(e) => (e.preventDefault(), arcText.trim() && saveArc(arcText))}>
      <!-- svelte-ignore a11y_autofocus -->
      <input class="as-input field" bind:value={arcText} placeholder="The arc's name, like Agent of the Shinigami" aria-label="The arc's name" autofocus />
      {#if seriesArcs.length}
        <div class="as-known">
          <span class="fine">In this series</span>
          {#each seriesArcs as a (a.arc)}<button type="button" class="as-chip" class:on={arcText === a.arc} onclick={() => (arcText = a.arc!)}>{arcName(a.arc!)}</button>{/each}
        </div>
      {/if}
      {#if arcError}<p class="as-err"><Icon name="alert" size={14} />{arcError}</p>{/if}
    </form>
    {#snippet foot()}
      <span class="fine">{n === 1 ? "Your name for it shows instead of Comic Vine's." : `They become parts 1 to ${n}, in this order. Your name shows instead of Comic Vine's.`}</span>
      <span class="grow"></span>
      <button class="link" title="Take off the arc you named, so Comic Vine's (or none) shows again" disabled={arcBusy} onclick={() => saveArc(null)}>Use Comic Vine's</button>
      <button class="pill" disabled={arcBusy || !arcText.trim()} onclick={() => saveArc(arcText)}><Icon name="arc" size={15} />Name it</button>
    {/snippet}
  </Sheet>
{/if}

{#if drawer && book && data}
  <BookDetails
    {book}
    seriesName={data.name}
    {cast}
    {covers}
    {coversAre}
    {faces}
    bind:open={unfolded}
    onread={open}
    onmenu={(e) => bookMenu(e, book!)}
    onrate={(n) => rateBook(book!, n)}
    onfind={() => findOne(book!)}
    onviewcover={(at) => (viewing = at)}
    onretry={retryCovers}
    onback={() => cardOf(book!)?.focus()}
    onclose={() => (shut = true)}
  />
{/if}

{#if viewing !== null && covers.length && book && data}
  <CoverViewer {covers} at={viewing} title="{printed(data.name)} {book.label}" onclose={() => (viewing = null)} />
{/if}

<style>
  .screen {
    position: relative;
    isolation: isolate;
    min-height: 100vh;
    padding-bottom: calc(80px + var(--below));
  }
  /* The headline's panel (see LetterHeadline and InkPrint), as on collection pages. It grows with a
     name on several lines, and keeps a height of its own for a short one. The room at the top keeps
     the letters clear of the count box. */
  .top {
    position: relative;
    margin: 64px var(--pad) 0;
    padding: 66px 24px 36px;
    min-height: 300px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    border: 4px solid var(--panel-line);
    background: var(--raised);
  }
  /* Its frame is still on its way here; the rest shows as it gets there. */
  .opening > .top {
    visibility: hidden;
  }
  .opening > :global(:not(.top)) {
    animation: arrive calc(var(--grow) * 0.6) calc(var(--grow) * 0.4) backwards;
  }
  @keyframes arrive {
    from {
      opacity: 0;
    }
  }
  .top:has(> .byline) {
    padding-bottom: 58px;
  }
  .top > :global(.headline) {
    position: relative;
    z-index: 1;
  }
  .caption.count {
    position: absolute;
    left: -4px;
    top: -4px;
    z-index: 2;
  }
  /* Who made it, from the series' name, on the opposite corner. */
  .caption.byline {
    position: absolute;
    right: -4px;
    bottom: -4px;
    z-index: 2;
  }
  .series {
    margin-top: 18px;
    padding: 0 var(--pad);
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 32px;
  }
  .names {
    min-width: 0;
    font-size: 14px;
  }
  .crumb {
    font-size: 14px;
  }
  .by {
    color: var(--text-2);
  }
  .tools {
    flex: none;
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .cvspot {
    position: relative;
    display: flex;
    align-items: center;
    gap: 2px;
  }
  /* Comic Vine has something for this series, or a key would let it: a dot on Details. */
  .nudge::after {
    content: "";
    position: absolute;
    top: 5px;
    right: calc(50% - 14px);
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--text);
    box-shadow: 0 0 0 2px var(--bg);
  }
  @keyframes offer-in {
    from {
      opacity: 0;
    }
  }
  .tools .ico.on {
    background: rgb(var(--fg) / 0.09);
    color: var(--text);
  }
  .backfill {
    margin: 16px var(--pad) 0;
    color: var(--text-2);
    font-size: var(--u-fine);
    display: flex;
    align-items: center;
    gap: 6px;
  }

  /* Tabs for the formats ("Volumes 12  Omnibus 4"), and what's picked or missing on the right. */
  .bar {
    margin: 26px var(--pad) 0;
    display: flex;
    align-items: center;
    gap: 16px;
    min-height: 34px;
  }
  /* Many tabs (a folder each) scroll sideways rather than squeezing; a long name ends in "…". */
  .tabs {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .tab {
    flex: none;
    display: inline-flex;
    align-items: baseline;
    gap: 8px;
    max-width: 240px;
    white-space: nowrap;
    padding: 6px 14px;
    border-radius: var(--r-sm);
    color: var(--text-2);
    font-size: var(--u-body);
    transition:
      background var(--quick),
      color var(--quick);
  }
  .tab:hover {
    color: var(--text);
  }
  /* While one's being dragged, the others slide aside for it, and it settles into its slot when let go. */
  .tabs.dragging,
  .tabs.dragging .tab {
    cursor: grabbing;
  }
  .tabs.dragging .tab:not(.held),
  .tabs.landing .tab {
    transition:
      transform var(--quick) var(--ease),
      background var(--quick),
      color var(--quick);
  }
  .tab.held {
    position: relative;
    z-index: 1;
    background: rgb(var(--fg) / 0.14);
    color: var(--text);
  }
  .tab.on {
    background: rgb(var(--fg) / 0.09);
    color: var(--text);
  }
  .tab .n {
    font-size: 12px;
    color: var(--text-3);
  }
  .tab-name {
    padding: 0;
    border: none;
    border-bottom: 1px solid var(--text-2);
    background: none;
    color: var(--text);
    font: inherit;
    outline: none;
  }
  .tabs.more {
    mask-image: linear-gradient(to right, #000 calc(100% - 48px), transparent);
  }
  .tn {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tab.on .n {
    color: var(--text-2);
  }
  .missing,
  .picked {
    margin-left: auto;
    font-size: 12px;
    color: var(--text-2);
  }
  .missing .new {
    color: var(--text);
  }
  .missing .sep {
    margin: 0 8px;
    color: var(--text-3);
  }
  .picked {
    display: inline-flex;
    align-items: center;
    gap: 12px;
  }
  .picked .link {
    font-size: var(--u-fine);
  }
  .picked .tools {
    display: inline-flex;
    gap: 2px;
    padding-left: 10px;
    border-left: 1px solid var(--line);
  }
  /* Each button says what it does under its icon. */
  .picked .tool {
    display: inline-flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    min-width: 48px;
    padding: 5px 6px 4px;
    border-radius: var(--r-md);
    color: var(--text);
  }
  .picked .tool span {
    color: var(--text-2);
    font-size: 12px;
    line-height: 1;
  }
  .picked .tool:hover {
    background: rgb(var(--fg) / 0.08);
  }
  .picked .tool:hover span {
    color: var(--text);
  }

  .gallery {
    display: block;
    margin: 26px var(--pad) 0;
  }
  .gname {
    margin: 22px 0 14px;
    font-size: var(--u-fine);
    color: var(--text-2);
  }
  .gname:first-child {
    margin-top: 0;
  }
  .grid {
    display: grid;
    row-gap: 34px;
    align-items: end;
  }
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    min-width: 0;
    text-align: left;
    content-visibility: auto;
    contain-intrinsic-size: auto 310px;
    overflow-clip-margin: 48px;
    /* Clear of the top bar and of the details along the bottom, which may still be on their way in. */
    scroll-margin: 84px 0 calc(max(var(--below), 152px) + 20px);
  }
  .art {
    position: relative;
    display: block;
    transition: transform var(--slow) var(--ease);
  }
  /* The cover is only the art: everything about the book is written under it. */
  .art :global(.cover) {
    border-radius: 0;
    transition: box-shadow var(--normal);
  }
  .card:hover .art {
    transform: translateY(-4px);
  }
  /* The book on show (or picked with Ctrl or Shift) is ringed, and stays in line with the rest. While
     some are picked, the one on show has only a thin line round it. */
  .card.on .art {
    transform: none;
  }
  .card.on .art :global(.cover),
  .card.sel .art :global(.cover) {
    box-shadow: 0 0 0 3px var(--text);
  }
  .gallery.multi .card.on:not(.sel) .art :global(.cover) {
    box-shadow: 0 0 0 1px var(--text-2);
  }
  .mark {
    position: absolute;
    top: -9px;
    right: -9px;
    width: 22px;
    height: 22px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: var(--text);
    color: var(--bg);
  }
  /* The circle a cover is picked with: shown on hover, and on every cover while picking. */
  .pickme {
    position: absolute;
    top: -9px;
    right: -9px;
    width: 22px;
    height: 22px;
    border: 2px solid rgb(var(--fg) / 0.85);
    border-radius: 50%;
    background: rgba(0, 0, 0, 0.45);
    opacity: 0;
    cursor: pointer;
    transition: opacity var(--quick) var(--ease);
  }
  .card:hover .pickme,
  .gallery.choosing .pickme {
    opacity: 1;
  }
  .pickme:hover {
    background: rgb(var(--fg) / 0.35);
  }
  /* How far into it you are: a line just under the cover, clear of the ring. */
  .line {
    position: absolute;
    left: 0;
    right: 0;
    bottom: -6px;
    height: 3px;
    background: var(--track);
  }
  .card.on .line,
  .card.sel .line {
    bottom: -9px;
  }
  .line i {
    position: absolute;
    inset: 0 auto 0 0;
    background: var(--text);
  }
  /* Its number, then what's worth knowing about it, and at the far end whether you've read it. A read
     book's number steps back, so the ones left to read stand out. */
  .cap {
    margin-top: 12px;
    display: flex;
    gap: 8px;
    align-items: baseline;
    font-size: 12px;
    color: var(--text-3);
    white-space: nowrap;
  }
  .no {
    flex: none;
    font: 400 23px/1 var(--display);
    letter-spacing: 0.03em;
    color: var(--text);
  }
  /* A book with no number goes by its title: smaller, on two lines at most. */
  .no.long {
    flex: 0 1 auto;
    min-width: 0;
    font-size: 18px;
    line-height: 1.05;
    white-space: normal;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .card.done .no {
    color: var(--text-3);
  }
  .card.on .no,
  .card.sel .no {
    color: var(--text);
  }
  .rated {
    flex: none;
    display: inline-flex;
    align-items: baseline;
    gap: 3px;
  }
  .rated svg {
    align-self: center;
    fill: currentColor;
  }
  .state {
    flex: none;
    margin-left: auto;
  }
  .state.now {
    flex: 0 999 auto;
    color: var(--text);
  }
  .tick {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  /* Small covers (a phone's): the check alone. */
  .tight .word {
    display: none;
  }
  /* The book's own title, under its number: two lines at most. */
  .name {
    margin-top: 3px;
    font-size: 13px;
    line-height: 1.3;
    min-height: 2.6em;
    color: var(--text-2);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  .card.done .name {
    color: var(--text-3);
  }
  .card.on .name {
    color: var(--text);
  }
  /* What a collection holds: "#13–18". */
  .holds {
    flex: 1 1 0;
  }
  /* Shown whole or not at all: without room for it, the words wrap below the one line that shows. */
  .holds,
  .state.now {
    display: flex;
    flex-wrap: wrap;
    align-content: flex-start;
    min-width: 0;
    height: 1lh;
    overflow: hidden;
  }
  .holds::before,
  .state.now::before {
    content: "\200b";
  }
  /* Naming a story arc by hand. */
  .as-body {
    padding: 14px 34px 22px;
  }
  .as-input {
    padding: 12px 14px;
    font-size: var(--u-body);
  }
  .as-known {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 14px;
  }
  .as-known .fine {
    margin-right: 4px;
    color: var(--text-3);
  }
  .as-chip {
    padding: 5px 12px;
    border: 1px solid var(--line);
    border-radius: var(--r-full);
    color: var(--text-2);
    font-size: var(--u-body);
  }
  .as-chip:hover,
  .as-chip.on {
    color: var(--text);
    border-color: var(--text-2);
  }
  .as-err {
    display: flex;
    gap: 8px;
    margin-top: 12px;
    color: var(--danger-text);
    font-size: var(--u-body);
  }

  /* Read next: a small cover and what it opens. */
  .btn.next {
    display: inline-flex;
    align-items: center;
    gap: 12px;
    margin-right: 14px;
    padding: 6px 22px 6px 14px;
    text-align: left;
  }
  .nc {
    flex: none;
    width: 26px;
    border-radius: 3px;
    overflow: hidden;
  }
  .nt {
    display: flex;
    flex-direction: column;
    line-height: 1.2;
    min-width: 0;
  }
  .nw {
    font-size: 14px;
    font-weight: 600;
  }
  .btn.next:hover .ns {
    color: inherit;
    opacity: 0.8;
  }
  .ns {
    max-width: 200px;
    font-size: 12px;
    font-weight: 400;
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  /* The run at a glance: a block a book, its arcs bracketed under it. */
  .runmap {
    position: relative;
    margin: 26px var(--pad) 8px;
  }
  .blocks {
    display: flex;
    height: 26px;
    margin: -8px 0;
    padding: 8px 0;
    cursor: pointer;
  }
  .blocks i {
    position: relative;
    flex: 1;
    min-width: 0;
    border: 1px solid var(--field-edge);
    border-radius: 2px;
    overflow: hidden;
    transition: background var(--quick);
  }
  .blocks.dense i {
    border: 0;
    border-radius: 0;
    background: var(--track);
  }
  .blocks i:hover {
    background: rgb(var(--fg) / 0.25);
  }
  .blocks i.r {
    border-color: var(--text);
    background: var(--text);
  }
  .blocks i.p::after {
    content: "";
    position: absolute;
    inset: 0 auto 0 0;
    width: var(--w);
    background: var(--text);
  }
  .blocks i.n {
    overflow: visible;
    border: 2px solid var(--text);
    box-shadow: 0 0 0 2px var(--bg), 0 0 0 3px var(--text);
    z-index: 1;
  }
  .blocks.dense i.n {
    min-width: 4px;
  }
  .ends {
    display: flex;
    justify-content: space-between;
    margin-top: 7px;
    font-size: var(--u-fine);
    color: var(--text-3);
  }
  .brackets {
    position: relative;
    margin-top: 4px;
  }
  .bracket {
    position: absolute;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 5px;
    padding-top: 4px;
    text-align: left;
    white-space: nowrap;
  }
  .bk {
    position: relative;
    height: 7px;
    border: 2px solid var(--text-2);
    border-bottom: 0;
  }
  .bl {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 12px;
    color: var(--text);
  }
  .bs {
    margin-left: 4px;
    color: var(--text-3);
  }
  .bracket:hover .bk {
    border-color: var(--text);
  }
  .bracket:hover .bl {
    text-decoration: underline;
  }
  .arc-links {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 14px;
    margin-top: 6px;
    font-size: var(--u-fine);
    color: var(--text-3);
  }
  .ah-bar {
    align-self: end;
    height: 3px;
    border-radius: var(--r-xs);
    background: rgb(var(--fg) / 0.12);
    overflow: hidden;
  }
  .ah-bar i {
    display: block;
    height: 100%;
    background: var(--text);
  }
  /* Where an arc starts among the covers: its name across the row. */
  .arc-head {
    grid-column: 1 / -1;
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 6px 18px;
    margin: 18px 0 -30px;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--line);
  }
  .arc-head:first-child {
    margin-top: 0;
  }
  .ah-name {
    font: 400 var(--t-mid)/0.95 var(--display);
    letter-spacing: 0.02em;
    color: var(--text);
    text-align: left;
  }
  button.ah-name:hover {
    color: var(--strong);
  }
  .arc-head.plain .ah-name {
    font-size: var(--t-cap);
    letter-spacing: 0.05em;
    color: var(--text-3);
  }
  .ah-sub {
    padding-bottom: 3px;
    font-size: var(--u-fine);
    color: var(--text-3);
  }
  .ah-bar {
    width: 120px;
    margin-bottom: 7px;
  }
  .ah-go {
    margin-left: auto;
    padding-bottom: 3px;
    font-size: var(--u-fine);
  }
  /* An issue that's out but not here: Comic Vine's cover, greyed, in a dashed outline. */
  .ghost {
    cursor: default;
  }
  .ghost .blank {
    display: block;
    aspect-ratio: 2 / 3;
    background: rgb(var(--fg) / 0.05);
    outline: 1px dashed rgb(var(--fg) / 0.3);
    outline-offset: 3px;
  }
  .ghost img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    filter: grayscale(1) brightness(0.5);
    opacity: 0.75;
  }
  .card.ghost:hover .art {
    transform: none;
  }
  .ghost .no {
    color: var(--text-3);
  }
  .ghost .name {
    color: var(--text-3);
  }
  .cvbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 14px;
    margin: 0 0 22px;
    color: var(--text-2);
    font-size: var(--u-body);
  }
  .cvbar b {
    color: var(--text);
    font-weight: 500;
  }
  .sw {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    margin-left: auto;
    color: var(--text);
    font-size: var(--u-body);
  }
  .sw i {
    position: relative;
    width: 34px;
    height: 19px;
    border-radius: var(--r-full);
    background: rgb(var(--fg) / 0.16);
    transition: background var(--normal);
  }
  .sw i::after {
    content: "";
    position: absolute;
    left: 3px;
    top: 3px;
    width: 13px;
    height: 13px;
    border-radius: 50%;
    background: var(--text-2);
    transition:
      transform var(--normal) var(--ease),
      background var(--normal);
  }
  .sw i.on {
    background: var(--text);
  }
  .sw i.on::after {
    transform: translateX(15px);
    background: var(--bg);
  }
  .series-stars {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    margin-left: 12px;
    vertical-align: -2px;
    color: var(--text-2);
  }
</style>
