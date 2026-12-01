<script lang="ts">
  import { tick, untrack } from "svelte";
  import { slide } from "svelte/transition";
  import { addMenu } from "$lib/add.svelte";
  import CvKeyBox from "$lib/components/CvKeyBox.svelte";
  import Stars from "$lib/components/Stars.svelte";
  import { viewport } from "$lib/components/SidePanel.svelte";
  import { readAsItems, removing, want, wantItem } from "$lib/manage.svelte";
  import { STAR_WORDS, api, chapterList, listText, plainText, remote, storyTitle, unitWord, type ComicCard, type ComicMeta, type CvBookExtras, type MbCandidate, type MbRelated, type MbSeriesAbout, type CvMissingIssue, type CvSeriesMissing, type CvVolume, type Edition, type EditionKind, type MetaField, type SeriesView } from "$lib/api";
  import CoverViewer from "$lib/components/CoverViewer.svelte";
  import { lib, nav, openReader, reader, search, sheets, showMenu, undoable, undoableWith, type MenuItem } from "$lib/state.svelte";
  import { bareEnter, nearest } from "$lib/keynav";
  import { motionMs } from "$lib/look.svelte";
  import Cover from "$lib/components/Cover.svelte";
  import LetterHeadline from "$lib/components/LetterHeadline.svelte";
  import InkPrint from "$lib/components/InkPrint.svelte";
  import { hue } from "$lib/color";
  import { look } from "$lib/look.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { files } from "$lib/files.svelte";

  let { id, book: startBook }: { id: number; book?: number } = $props();
  let data = $state<SeriesView | null>(null);
  let synEl = $state<HTMLParagraphElement>();
  let expanded = $state(false);
  let clamped = $state(false);

  $effect(() => {
    void lib.version;
    const sid = id;
    api.series(sid).then((d) => {
      if (sid !== id) return;
      data = d;
      nav.restore();
    });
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
  let bookPreview = $state<number | null>(null);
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
    const letters = [...headline.title].filter((ch) => ch !== " ").length;
    const others = inView.filter((c) => c.id !== backdrop?.id);
    return [...(others.length ? others : inView)]
      .sort((a, b) => shuffled(a.id) - shuffled(b.id))
      .slice(0, letters)
      .map((c) => c.id);
  });
  const seriesAbout = $derived(plainText(data?.synopsis ?? null));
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
    data && data.newIssues.length && (data.editions.length <= 1 || edition?.kind === (data.isManga ? "volume" : "issue")) ? data.newIssues : [],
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
  $effect(() => {
    void lib.version;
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
  const cvHere = $derived(cvMiss && cvMiss.total && edition?.kind === cvMiss.kind ? cvMiss : null);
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
    for (const c of cards) {
      const n = numOf(c.label);
      while (!isNaN(n) && left.length && numOf(left[0].number) < n) {
        const g = left.shift()!;
        out.push({ id: `g${g.issueId}`, g });
      }
      out.push({ id: c.id, c });
    }
    for (const g of [...left, ...gs.filter((g) => isNaN(numOf(g.number)))]) out.push({ id: `g${g.issueId}`, g });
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
    api
      .seriesArcs(sid)
      .then((rows) => {
        if (sid === id) arcRows = new Map(rows);
      })
      .catch(() => {});
  });
  // Comic Vine files some arcs under the series they start in ('"One Piece" Alabasta Arc').
  const arcName = (a: string) => a.replace(/^"[^"]*"\s*/, "") || a;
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
  const ARC_CARDS = 8;
  let allArcs = $state(false);
  $effect(() => {
    void id;
    allArcs = false;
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
      moved ? `${data.name.trim()} now opens on ${editions[0].name}` : "Formats reordered",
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
  let meta = $state<ComicMeta | null>(null);
  $effect(() => {
    void lib.version;
    const bid = book?.id;
    if (bid == null) return;
    api.comicMeta(bid).then((m) => bid === book?.id && (meta = m));
  });
  // Only this book's details: until they arrive, the previous book's aren't shown under its name.
  const f = $derived(meta && meta.id === book?.id ? meta.fields : null);

  const lines = (v: string | null | undefined) =>
    (v ?? "")
      .split("\n")
      .map((x) => x.trim())
      .filter(Boolean);
  const synopsis = $derived(plainText(f?.synopsis ?? null));
  // The chapters a manga volume holds, or what a comic collects, listed after its blurb.
  const chapters = $derived(chapterList(f?.synopsis ?? null));
  const numbered = $derived(chapters.some((c) => c.n));
  const CHAPTERS = 8;
  let allChapters = $state(false);
  const title = $derived(book ? storyTitle(book) : null);
  // Who made it, each person once with everything they did: "Jack Kirby  pencils, cover".
  const ROLES: [MetaField, string][] = [
    ["writer", "writer"],
    ["penciller", "pencils"],
    ["inker", "inks"],
    ["colorist", "colors"],
    ["letterer", "letters"],
    ["cover_artist", "cover"],
  ];
  const credits = $derived.by(() => {
    if (!f) return [];
    const people = new Map<string, string[]>();
    for (const [field, role] of ROLES) for (const name of lines(f[field])) people.set(name, [...(people.get(name) ?? []), role]);
    return [...people].map(([name, roles]) => ({ name, roles: roles.join(", ") }));
  });
  // Shown before a "+N": a big collection credits dozens of people and a hundred characters.
  const PEOPLE = 6;
  const CHIPS = 8;
  let allChips = $state(false);
  let allPeople = $state(false);
  // Comic Vine lists who's in a book alphabetically, so a big collection's first names are usually
  // walk-ons. The regulars come first instead: whoever turns up in the most books of the series
  // (and a team the series is named after before anyone).
  let cast = $state(new Map<string, number>());
  $effect(() => {
    void lib.version;
    const sid = id;
    const ids = all.slice(0, 200).map((c) => c.id);
    api.casts(ids).then((list) => {
      if (sid !== id) return;
      const seen = new Map<string, number>();
      for (const [teams, characters] of list)
        for (const n of new Set([...lines(teams), ...lines(characters)])) seen.set(n, (seen.get(n) ?? 0) + 1);
      cast = seen;
    }, () => {});
  });
  const characters = $derived.by(() => {
    const name = data?.name.toLowerCase() ?? "";
    return [...lines(f?.teams), ...lines(f?.characters)]
      .map((n, i) => ({ n, i, score: (name.includes(n.toLowerCase()) ? 1e6 : 0) + (cast.get(n) ?? 0) }))
      .sort((a, b) => b.score - a.score || a.i - b.i)
      .map((x) => x.n);
  });
  const arc = $derived.by(() => {
    if (!f?.story_arc) return "";
    const part = f.arc_number && f.arc_count ? `, part ${f.arc_number} of ${f.arc_count}` : "";
    return `${arcName(f.story_arc)}${part}`;
  });
  const facts = $derived.by(() => {
    if (!book) return "";
    const year = f?.date?.slice(0, 4) ?? book.year;
    const pages = book.numPages ? `${book.numPages.toLocaleString()} pages` : "";
    return [year, pages].filter(Boolean).join(" · ");
  });
  const reading = $derived(!!book && !book.read && book.currentPage > 0);
  const action = $derived(!book ? "" : reading ? "Resume" : book.read ? "Read again" : "Read");

  // A new book starts with its blurb folded and its cast cut short.
  $effect(() => {
    void book?.id;
    expanded = false;
    allChapters = false;
    allChips = false;
    allPeople = false;
  });
  // Only offer "More" when the blurb is actually cut off.
  $effect(() => {
    void synopsis;
    if (synEl && !expanded) clamped = synEl.scrollHeight > synEl.clientHeight + 2;
  });

  /* ---- Manga: what MangaBaka says about the series as a whole (a summary, who made it, when it
     ran, how many volumes, related series), looked up by its name the first time its page opens.
     A name that isn't an exact match waits for you to pick the series. */
  const mangaId = $derived(data?.isManga ? data.id : null);
  let mb = $state<MbSeriesAbout | null>(null);
  let mbFor = $state<number | null>(null);
  let mbRelated = $state<MbRelated[]>([]);
  let mbMore = $state(false);
  // Related series stay folded until opened; the choice is remembered.
  let relatedOpen = $state(
    (() => {
      try {
        return localStorage.getItem("aion.relatedOpen") === "1";
      } catch {
        return false;
      }
    })(),
  );
  function toggleRelated() {
    relatedOpen = !relatedOpen;
    try {
      localStorage.setItem("aion.relatedOpen", relatedOpen ? "1" : "0");
    } catch {}
  }
  function showMb(sid: number, a: MbSeriesAbout) {
    mb = a;
    mbFor = sid;
    mbRelated = [];
    if (a.state === "found")
      api
        .mbRelated(sid)
        .then((r) => {
          if (sid === id) mbRelated = r;
        })
        .catch(() => {});
  }
  $effect(() => {
    const sid = mangaId;
    if (untrack(() => mbFor) !== sid) {
      mb = null;
      mbRelated = [];
      mbMore = false;
    }
    if (sid == null) return;
    api
      .mbAbout(sid)
      .then((a) => sid === id && showMb(sid, a))
      .catch(() => {});
  });
  const mbAbout = $derived(mb?.state === "found" && mbFor === id ? mb.about : null);
  // "You have": the single volumes here, not omnibuses or other formats.
  const volumesHere = $derived(
    (data?.editions.find((e) => e.kind === "volume") ?? data?.editions[0])?.sections.reduce((n, x) => n + x.comics.length, 0) ?? all.length,
  );
  const mbFacts = $derived.by(() => {
    const a = mbAbout;
    if (!a) return [] as [string, string][];
    const f: [string, string][] = [];
    if (a.authors.length && a.authors.join() === a.artists.join()) f.push(["Story and art", a.authors.join(", ")]);
    else {
      if (a.authors.length) f.push(["Story", a.authors.join(", ")]);
      if (a.artists.length) f.push(["Art", a.artists.join(", ")]);
    }
    const from = a.start?.slice(0, 4);
    const to = a.end?.slice(0, 4);
    if (from) f.push(["First published", to && to !== from ? `${from} to ${to}` : from]);
    const vols = a.finalVolume ? `${a.finalVolume} ${a.finalVolume === "1" ? "volume" : "volumes"}` : "";
    const status: Record<string, string> = { completed: "Finished", releasing: "Still coming out", hiatus: "On a break", cancelled: "Stopped" };
    if (a.status) f.push(["Status", [status[a.status] ?? a.status[0].toUpperCase() + a.status.slice(1), vols && (a.status === "releasing" ? `${vols} so far` : vols)].filter(Boolean).join(", ")]);
    if (a.publishers.length) f.push(["In English", a.publishers.join(", ")]);
    // A folder of another edition ("Master Edition", "Omnibus", "3-in-1") has its own count of books.
    const edition = /\b(edition|omnibus|box set|\d-in-1)\b/i.test(data?.name ?? "");
    f.push(["You have", a.finalVolume && !edition ? `${volumesHere} of ${a.finalVolume} ${a.finalVolume === "1" ? "volume" : "volumes"}` : `${volumesHere} ${volumesHere === 1 ? "volume" : "volumes"}`]);
    return f;
  });
  const genreName = (g: string) => (g === "sci_fi" || g === "sci-fi" ? "Sci-fi" : g[0].toUpperCase() + g.slice(1).replace(/_/g, " "));
  const RELATION: Record<string, string> = { sequel: "Sequel", prequel: "Prequel", spin_off: "Spin-off", side_story: "Side story", main_story: "Main story" };
  const relationName = (r: string) => RELATION[r] ?? "Related";
  const kindName = (k: string | null) => (k && k !== "manga" ? k[0].toUpperCase() + k.slice(1).replace(/_/g, "-") : "");

  // Picking the series it is: from the closest few, or by searching another name.
  let mbPicking = $state<{ candidates: MbCandidate[] } | null>(null);
  let mbChosen = $state<number | null>(null);
  let mbQuery = $state("");
  let mbBusy = $state(false);
  let mbError = $state("");
  function askMb(candidates: MbCandidate[]) {
    mbQuery = data?.name.trim() ?? "";
    mbChosen = candidates[0]?.id ?? null;
    mbError = "";
    mbPicking = { candidates };
  }
  async function searchMb() {
    if (!mbQuery.trim()) return;
    mbBusy = true;
    mbError = "";
    try {
      const found = await api.mbSearch(mbQuery);
      mbPicking = { candidates: found };
      mbChosen = found[0]?.id ?? null;
      if (!found.length) mbError = "MangaBaka has nothing by that name.";
    } catch (e) {
      mbError = String(e);
    } finally {
      mbBusy = false;
    }
  }
  async function pickMb(mbId: number | null) {
    if (!data || mbBusy) return;
    const sid = data.id;
    mbBusy = true;
    mbError = "";
    try {
      showMb(sid, await api.mbPick(sid, mbId));
      mbPicking = null;
    } catch (e) {
      mbError = String(e);
    } finally {
      mbBusy = false;
    }
  }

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
      ...(all.some((b) => !b.read) || data.wanted ? [wantItem({ series: sid }, data.wanted, name), "separator" as const] : []),
      { label: "Mark series as read", action: () => undoable(`${name} marked as read`, () => api.setSeriesRead(sid, true)) },
      { label: "Mark series as unread", action: () => undoable(`${name} marked as unread`, () => api.setSeriesRead(sid, false)) },
      "separator",
      { label: "Read as", items: readAsItems(data.reading, (r) => api.setSeriesReading(sid, r)) },
      "separator",
      { label: data.cvVolumeId ? "Match again on Comic Vine…" : "Find on Comic Vine…", action: findOnCv },
      // Annuals, specials and trades: Comic Vine series of their own, which matching the series can't reach.
      { label: "Find annuals, specials and trades…", action: () => data && (sheets.matching = { seriesId: data.id, isManga: data.isManga, name: data.name, others: true }) },
      ...(data.isManga ? [{ label: "Match on MangaBaka…", action: () => (askMb(mb?.state === "unsure" ? mb.candidates : []), mb?.state !== "unsure" && searchMb()) }] : []),
      { label: "Show in Explorer", action: () => first && api.reveal(first.id) },
      "separator",
      { label: "Move to another library…", action: () => (files.move = { series: sid, title: name, library: data!.collectionId }) },
      {
        label: "Remove…",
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
    const name = `${c.seriesName.trim()} ${c.label}`;
    showMenu(e, [
      { label: c.read ? "Read again" : c.currentPage > 0 ? "Resume" : "Read", action: () => openReader(c.id) },
      "separator",
      c.read
        ? { label: "Mark as unread", action: () => undoable(`${name} marked as unread`, () => api.setRead(c.id, false)) }
        : { label: "Mark as read", action: () => undoable(`${name} marked as read`, () => api.setRead(c.id, true)) },
      { label: "Mark earlier ones as read", action: () => undoable(`Books before ${c.label} marked as read`, () => api.markReadBefore(c.id)) },
      ...(!c.read && c.currentPage > 0 ? [{ label: "Remove from Continue reading", action: () => undoable(`${name} taken off`, () => api.hideFromReading(c.id)) }] : []),
      ...(c.read ? [] : ["separator" as const, data?.wantedBooks.includes(c.id) ? wantItem({ book: c.id }, true, name) : { label: "Want to read this book", action: () => want({ book: c.id }, true, name) }]),
      "separator",
      { label: "Edit details…", action: () => (sheets.editing = c.id) },
      { label: "Story arc…", action: () => askArc([c], name) },
      { label: "Find on Comic Vine…", action: () => data && (sheets.matching = { seriesId: data.id, isManga: data.isManga, name: data.name, comicId: c.id, label: c.label, count: data.editions.find((x) => x.kind === c.edition)?.sections.reduce((n, s) => n + s.comics.length, 0) }) },
      { label: "Show in Explorer", action: () => api.reveal(c.id) },
      { label: "Move to…", action: () => askMove([c], name) },
      { label: "Remove…", action: () => askRemove([c], name) },
      "separator",
      // Its format, when its name gave the wrong idea. Kept in AionComics; the file isn't touched.
      formatMenu([c], name),
    ]);
  }

  // The format list, for one book or several: "Format › Volume, Issue, … Sort automatically".
  function formatMenu(books: ComicCard[], who: string): MenuItem {
    const ids = books.map((b) => b.id);
    const now = books.every((b) => b.edition === books[0].edition) ? books[0].edition : undefined;
    const set = (kind: EditionKind | null) => {
      endPicks();
      undoableWith(kind ? `${who} set to ${KIND_NAME[kind]}` : `${who} sorted automatically`, () => api.setEditions(ids, kind), api.restoreEditions);
    };
    return {
      label: "Format",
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
  const pickedBooks = () => all.filter((b) => many.includes(b.id));
  const pickedWho = () => `${many.length} ${many.length === 1 ? "book" : "books"}`;
  $effect(() => {
    void id;
    endPicks();
    anchor = null;
  });
  function manyMenu(e: MouseEvent) {
    const books = all.filter((b) => many.includes(b.id));
    const who = `${books.length} books`;
    const each = (list: ComicCard[], fn: (id: number) => ReturnType<typeof api.hideFromReading>) => async () => {
      endPicks();
      return (await Promise.all(list.map((b) => fn(b.id)))).flat();
    };
    const unread = books.filter((b) => !b.read);
    const read = books.filter((b) => b.read);
    const going = books.filter((b) => !b.read && b.currentPage > 0);
    showMenu(e, [
      { label: `${who} picked`, disabled: true },
      "separator",
      ...(unread.length ? [{ label: "Mark as read", action: () => undoable(`${who} marked as read`, each(unread, (id) => api.setRead(id, true))) }] : []),
      ...(read.length ? [{ label: "Mark as unread", action: () => undoable(`${who} marked as unread`, each(read, (id) => api.setRead(id, false))) }] : []),
      ...(going.length ? [{ label: "Remove from Continue reading", action: () => undoable(`${going.length} books taken off`, each(going, api.hideFromReading)) }] : []),
      "separator",
      // Details for just these books; the rest of the series stays as it is.
      { label: "Find on Comic Vine…", action: () => findSome(books) },
      { label: "Story arc…", action: () => askArc(books, who) },
      { label: "Move to…", action: () => askMove(books, who) },
      { label: "Remove…", action: () => askRemove(books, who) },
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
    if (books.length) undoable(`${who} marked as read`, async () => (await Promise.all(books.map((b) => api.setRead(b.id, true)))).flat());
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
  const KIND_NAME: Record<Edition["kind"], string> = {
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

  /* ---- Every book as a big cover, a row at a time; the chosen one's details open under its row. */
  let gallery = $state<HTMLElement>();
  let shut = $state(false);
  $effect(() => {
    void id;
    shut = false;
  });
  const drawer = $derived(!!book && !shut);

  // From Comic Vine, for a book matched to an issue: its other covers, and the characters who
  // first appear in it. Asked for once the details have been open a moment; the first time for a
  // book it can take a few seconds (one question per character), and nothing shows until then.
  let extras = $state<CvBookExtras | null>(null);
  let viewing = $state<number | null>(null);
  $effect(() => {
    const id = drawer ? book?.id : undefined;
    extras = null;
    viewing = null;
    if (!id) return;
    const t = setTimeout(() => {
      api
        .cvBookExtras(id)
        .then((x) => {
          if (book?.id === id) extras = x;
        })
        .catch(() => {});
    }, 300);
    return () => clearTimeout(t);
  });
  const COVERS = 9;
  async function pick(c: ComicCard) {
    picked = c.id;
    anchor = c.id;
    await tick();
    const card = gallery?.querySelector<HTMLElement>(`[data-book="${c.id}"]`);
    card?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }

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
  $effect(() => {
    window.addEventListener("wheel", onwheel, { passive: false });
    return () => window.removeEventListener("wheel", onwheel);
  });

  // A book's place in a list. By id: a format's lists and the whole series' are separate copies.
  const at = (books: { id: number | string }[], c: ComicCard | undefined) => (c ? books.findIndex((b) => b.id === c.id) : -1);
  // Where the details go in a section: after the last cover in the chosen book's row.
  // Where each item sits: an arc's heading takes a row of its own, covers fill rows of `cols`.
  function places(items: Slot[]) {
    let row = 0;
    let col = 0;
    return items.map((it) => {
      if (it.h) {
        if (col) row++;
        col = 0;
        return { row: row++, col: 0 };
      }
      const p = { row, col };
      if (++col === cols) {
        col = 0;
        row++;
      }
      return p;
    });
  }
  const rowEnd = (items: Slot[]) => {
    const i = at(items, book);
    if (i < 0) return -1;
    const ps = places(items);
    let e = i;
    while (e + 1 < items.length && ps[e + 1].row === ps[i].row) e++;
    return e;
  };
  const notch = (items: Slot[]) => (places(items)[Math.max(0, at(items, book))]?.col ?? 0) * (trackW + GAP) + trackW / 2;

  // A fresh visit (not Back) to a long series scrolls the book you're on into view.
  let landed = $state<number | null>(null);
  $effect(() => {
    if (!data || !book || landed === id || !gallery) return;
    landed = id;
    const fresh = !nav.stack[nav.stack.length - 1].scroll;
    tick().then(() => {
      const card = gallery?.querySelector<HTMLElement>(`[data-book="${book!.id}"]`);
      if (fresh && card && card.getBoundingClientRect().bottom > window.innerHeight) card.scrollIntoView({ block: "center" });
    });
  });

  // ← → step through the books, ↑ ↓ a row, Enter opens the one picked, Esc closes its details.
  function onkey(e: KeyboardEvent) {
    if (reader.id !== null || search.open || sheets.editing !== null || sheets.matching || e.defaultPrevented) return;
    if (e.key === "Escape" && (choosing || drawer)) {
      e.preventDefault();
      if (choosing) endPicks();
      else shut = true;
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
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
  <div class="screen">
    <!-- The name as a comic panel, as on collection pages: inked frame, how many and how far in a
         caption box on its corner, a cover printed behind the letters. -->
    <div class="top" class:inked={look.backdrop && backdrop}>
      <div class="caption count">
        {mainCount.toLocaleString()} {!edition ? unitWord(data.isManga, mainCount) : mainCount === 1 ? KIND_NAME[edition.kind] : edition.name} · {mainRead === mainCount && mainCount ? "all read" : `${mainRead.toLocaleString()} read`}
      </div>
      {#if look.backdrop && backdrop}
        <InkPrint id={backdrop.id} hue={backdrop.hue} at={backdrop.at} />
      {/if}
      <LetterHeadline text={headline.title} covers={letterCovers} maxLines={4} />
      {#if headline.by}<div class="caption byline">{headline.by}</div>{/if}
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
        <!-- On your Want to read list, or not: filled in when it is. -->
        <button
          class="ico named"
          class:on={data.wanted}
          title={data.wanted ? "On your Want to read list. Press to take it off" : all.every((b) => b.read) ? "You've read it all" : "Want to read"}
          aria-label="Want to read"
          aria-pressed={data.wanted}
          disabled={!data.wanted && all.every((b) => b.read)}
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

    <!-- Manga: the series as a whole, from MangaBaka. -->
    {#if mbAbout}
      {@const a = mbAbout}
      <section class="mb-about" aria-label="About {data.name.trim()}">
        <h2>About</h2>
        <div class="mb-text">
          {#if a.description}
            <p class="mb-sum" class:open={mbMore}>{a.description}</p>
            {#if a.description.length > 320}<button class="link mb-more" onclick={() => (mbMore = !mbMore)}>{mbMore ? "Less" : "More"}</button>{/if}
          {/if}
        </div>
        <dl class="mb-facts">
          {#each mbFacts as [k, v] (k)}<dt>{k}</dt><dd>{v}</dd>{/each}
        </dl>
        {#if a.genres.length}
          <div class="mb-genres">{#each a.genres as g (g)}<span>{genreName(g)}</span>{/each}</div>
        {/if}
      </section>
      {#if mbRelated.length}
        {@const mine = mbRelated.filter((r) => r.seriesId)}
        <!-- Folded away by default: a line that opens the row, so it doesn't crowd the books. -->
        <section class="mb-related" aria-label="Related series">
          <button class="mb-fold" aria-expanded={relatedOpen} onclick={toggleRelated}>
            <span class="mb-chev" class:open={relatedOpen}><Icon name="chevronRight" size={14} /></span>
            Related series · {mbRelated.length}
            {#if mine.length}<span class="fine">· {mine.length === 1 ? `${mine[0].title} is in your library` : `${mine.length} in your library`}</span>{/if}
          </button>
          {#if relatedOpen}
          <div class="mb-row" transition:slide={{ duration: motionMs(160, 240) }}>
            {#each mbRelated as r (r.id)}
              {@const sub = r.seriesId ? "In your library" : [r.year, kindName(r.kind), "not in your library"].filter(Boolean).join(" · ")}
              {#if r.seriesId}
                {@const to = r.seriesId}
                <button class="mb-it" title="Open {r.title}" onclick={() => nav.go({ name: "series", id: to })}>
                  <span class="mb-art">{#if r.cover}<img src={r.cover} alt="" loading="lazy" />{/if}<span class="mb-kind">{relationName(r.relation)}</span></span>
                  <span class="mb-n">{r.title}</span><span class="mb-s">{sub}</span>
                </button>
              {:else}
                <div class="mb-it not" title="{r.title}: not in your library">
                  <span class="mb-art">{#if r.cover}<img src={r.cover} alt="" loading="lazy" />{/if}<span class="mb-kind">{relationName(r.relation)}</span></span>
                  <span class="mb-n">{r.title}</span><span class="mb-s">{sub}</span>
                </div>
              {/if}
            {/each}
          </div>
          {/if}
        </section>
      {/if}
      <p class="mb-credit fine">
        Series details from <button class="link" title="Open its page on MangaBaka" onclick={() => api.mbOpen(a.id)}>MangaBaka</button>
        · <button class="link" onclick={() => (askMb([]), searchMb())}>Not this series?</button>
      </p>
    {:else if mb?.state === "unsure" && mbFor === id}
      {@const u = mb}
      <p class="mb-ask fine">
        MangaBaka has a few series with names like this one.
        <button class="link" onclick={() => askMb(u.candidates)}>Pick the right one</button>
        · <button class="link" onclick={() => pickMb(null)}>It isn't there</button>
      </p>
    {/if}

    <!-- The story arcs the books here are in, each opening its reading order. -->
    {#if seriesArcs.length}
      {@const inArc = all.filter((c) => arcOf.has(c.id)).length}
      <section class="arcs" aria-label="Story arcs">
        <div class="arcs-h">
          <h2>Story arcs · {seriesArcs.length}</h2>
          <span class="fine">{inArc.toLocaleString()} of {all.length.toLocaleString()} {unitWord(data.isManga, all.length)} are in one. Each opens its reading order.</span>
        </div>
        <div class="arc-cards">
          {#each allArcs ? seriesArcs : seriesArcs.slice(0, ARC_CARDS) as a (a.arc)}
            {@const arc = a.arc!}
            {@const r = readOf(a.books)}
            {@const n = a.books.length}
            <button class="arc-card" class:now={r > 0 && r < n} title="{arcName(arc)}: its reading order" onclick={() => openArc(arc)}>
              <span class="ac-cover"><Cover id={a.books[0].id} ratio={a.books[0].coverRatio} width={56} /></span>
              <span class="ac-name">{arcName(arc)}</span>
              <span class="ac-span">{span(a.books)}</span>
              <span class="ac-bar"><i style:width="{(r / n) * 100}%"></i></span>
              <span class="ac-state">{r === n ? "Read" : r ? `Reading · ${r} of ${n}` : `${n} ${unitWord(data.isManga, n)}`}</span>
            </button>
          {/each}
          {#if seriesArcs.length > ARC_CARDS && !allArcs}
            <button class="link more-arcs" onclick={() => (allArcs = true)}>All {seriesArcs.length}</button>
          {/if}
        </div>
      </section>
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
          <div class="tabs" class:dragging={drag && !drag.landing} class:landing={drag?.landing} role="tablist" aria-label="Formats" bind:this={tabsEl}>
            {#each data.editions as e (e.kind)}
              <button
                class="tab"
                class:on={e.kind === edition?.kind}
                class:held={drag?.kind === e.kind}
                role="tab"
                aria-selected={e.kind === edition?.kind}
                title="Drag to reorder. This series opens on the first one."
                style:transform={drag ? `translateX(${drag.at[e.kind]}px)` : undefined}
                onpointerdown={(ev) => grab(ev, e.kind)}
                onclick={() => !justDragged && choose(e.kind)}
              >
                {e.name}<span class="n fine">{count(e)}</span>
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
                <button class="tool" title="Name the story arc they're in" aria-label="Story arc" onclick={() => askArc(pickedBooks(), pickedWho())}><Icon name="arc" size={16} /><span>Arc</span></button>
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
      {#each showing as s, si (si)}
        {@const list = withHeads(si === ghostAt && ghosts.length ? slots(s.comics, ghosts) : s.comics.map((c): Slot => ({ id: c.id, c })))}
        {@const end = drawer ? rowEnd(list) : -1}
        {@const titled = s.comics.some((c) => storyTitle(c))}
        {#if s.name}<div class="gname">{s.name}</div>{/if}
        <div class="grid" style:grid-template-columns="repeat({cols}, minmax(0, 1fr))" style:column-gap="{GAP}px">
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
                <span class="art"><span class="blank">{#if g.image}<img src={g.image} alt="" loading="lazy" />{/if}</span><span class="gtag">Missing</span></span>
                <span class="cap fine">{mark}{#if g.date}<span class="holds">{g.date.slice(0, 4)}</span>{/if}</span>
                {#if titled}<span class="name">{g.name ?? ""}</span>{/if}
              </div>
            {:else if it.c}
            {@const c = it.c}
            <button
              class="card"
              class:on={c.id === book?.id}
              class:open={c.id === book?.id && drawer}
              class:done={c.read}
              class:sel={many.includes(c.id)}
              data-book={c.id}
              title="{c.label}{storyTitle(c) ? ` · ${storyTitle(c)}` : ''}"
              aria-pressed={choosing ? many.includes(c.id) : undefined}
              aria-expanded={c.id === book?.id ? drawer : undefined}
              onclick={(e) => clickPick(e, c)}
              ondblclick={() => openReader(c.id, gallery?.querySelector<HTMLImageElement>(`[data-book="${c.id}"] img`) ?? null)}
              oncontextmenu={(e) => bookMenu(e, c)}
            >
              <span class="art">
                <Cover id={c.id} ratio={c.coverRatio} />
                {#if c.read}<span class="tick"><Icon name="check" size={12} stroke={2.5} /></span>{/if}
                {#if many.includes(c.id)}<span class="mark"><Icon name="check" size={12} stroke={2.5} /></span>
                {:else}
                  <!-- Hovered, or while picking: a circle to pick it with a click. -->
                  <span class="pickme" role="presentation" title="Pick" onclick={(e) => (e.stopPropagation(), togglePick(c))} ondblclick={(e) => e.stopPropagation()}></span>
                {/if}
                {#if !c.read && c.currentPage > 0 && c.numPages}
                  <span class="line"><i style:width="{((c.currentPage + 1) / c.numPages) * 100}%"></i></span>
                {/if}
              </span>
              <span class="cap fine">{c.label}{#if c.collects}<span class="holds">{c.collects}</span>{:else if c.after}<span class="holds" title="Comes after {c.after} in the story">after {c.after}</span>{/if}{#if c.rating}<span class="rated"><Stars value={c.rating} size={11} gap={1} /></span>{/if}</span>
              <!-- Where any book in a section has a title, each keeps two lines for one, so covers stay in line. -->
              {#if titled}<span class="name">{storyTitle(c) ?? ""}</span>{/if}
            </button>
            {/if}
            {#if j === end && book}
              <section class="drawer" style:--notch="{notch(list)}px" in:slide={{ duration: motionMs(200, 320) }} out:slide={{ duration: motionMs(160, 260) }}>
                <button class="ico close" title="Close (Esc)" aria-label="Close the details" onclick={() => (shut = true)}><Icon name="close" size={16} /></button>
                <div class="about" class:dim={!f}>
                  <!-- A book with its own title (from Comic Vine or its ComicInfo.xml) is headed by it, its number above. -->
                  {#if title}
                    <div class="label small">{book.label}</div>
                    <h2 class="title" class:long={title.length > 40}>{title}</h2>
                  {:else}
                    <h2 class="label">{book.label}</h2>
                  {/if}
                  <div class="facts fine">
                    {facts}{#if arc}<button class="arc" title="The whole story arc, in reading order" onclick={() => f?.story_arc && nav.go({ name: "people", kind: "arc", value: f.story_arc })}>{arc}</button>{/if}
                  </div>
                  {#if synopsis}
                    <p class="syn" class:open={expanded} bind:this={synEl}>{synopsis}</p>
                    {#if clamped || expanded}
                      <button class="more link" onclick={() => (expanded = !expanded)}>{expanded ? "Less" : "More"}</button>
                    {/if}
                  {/if}
                  {#if chapters.length}
                    <ol class="chapters">
                      {#each allChapters || chapters.length <= CHAPTERS + 2 ? chapters : chapters.slice(0, CHAPTERS) as ch, k (k)}
                        <li>{#if numbered}<span class="n fine">{ch.n ?? ""}</span>{/if}<span class="t">{ch.title}</span></li>
                      {/each}
                    </ol>
                    {#if chapters.length > CHAPTERS + 2 && !allChapters}
                      <button class="link more" onclick={() => (allChapters = true)}>+{chapters.length - CHAPTERS}</button>
                    {/if}
                  {/if}
                  {#if credits.length}
                    <div class="credits">
                      {#each allPeople ? credits : credits.slice(0, PEOPLE) as p (p.name)}
                        <button class="person" title="Everything by {p.name}" onclick={() => nav.go({ name: "people", kind: "creator", value: p.name })}>
                          {p.name} <em>{p.roles}</em>
                        </button>
                      {/each}
                      {#if credits.length > PEOPLE && !allPeople}
                        <button class="link more-people" onclick={() => (allPeople = true)}>+{credits.length - PEOPLE}</button>
                      {/if}
                    </div>
                  {/if}
                  {#if characters.length}
                    <div class="chips">
                      {#each allChips ? characters : characters.slice(0, CHIPS) as ch (ch)}
                        <button class="chip" title="Everything with {ch}" onclick={() => nav.go({ name: "people", kind: "character", value: ch })}>{ch}</button>
                      {/each}
                      {#if characters.length > CHIPS && !allChips}
                        <button class="chip more-chips" onclick={() => (allChips = true)}>+{characters.length - CHIPS}</button>
                      {/if}
                    </div>
                  {/if}
                  {#if extras?.firsts.length}
                    <div class="extra">
                      <div class="xlabel fine">First appearance of</div>
                      <div class="faces">
                        {#each extras.firsts as f (f.name)}
                          <button class="face" title="Everything with {f.name}" onclick={() => nav.go({ name: "people", kind: "character", value: f.name })}>
                            {#if f.image}<img src={f.image} alt="" loading="lazy" />{:else}<span class="noface"></span>{/if}
                            <span>{f.name}</span>
                          </button>
                        {/each}
                      </div>
                    </div>
                  {/if}
                  {#if extras?.covers.length}
                    <div class="extra">
                      <div class="xlabel fine">Covers <span>{extras.covers.length}</span></div>
                      <div class="covers">
                        {#each extras.covers.slice(0, COVERS) as c, i (c.small)}
                          <button title="Cover {i + 1}" onclick={() => (viewing = i)}><img src={c.small} alt="" loading="lazy" /></button>
                        {/each}
                        {#if extras.covers.length > COVERS}
                          <button class="link more-covers" onclick={() => (viewing = COVERS)}>+{extras.covers.length - COVERS}</button>
                        {/if}
                      </div>
                    </div>
                  {/if}
                  <div class="rate-row">
                    <span class="fine rlabel">Your rating</span>
                    <Stars value={book.rating} size={20} gap={6} onrate={(n) => rateBook(book!, n)} bind:preview={bookPreview} label="Rate {book.label}" />
                    <span class="fine rword">{bookPreview ? STAR_WORDS[bookPreview - 1] : book.rating ? STAR_WORDS[book.rating - 1] : ""}</span>
                  </div>
                  <div class="actions">
                    <button class="btn play" onclick={open}><Icon name="play" size={14} />{action}</button>
                    {#if reading && book.numPages}
                      <span class="where fine">
                        <span class="prog"><i style:width="{((book.currentPage + 1) / book.numPages) * 100}%"></i></span>
                        {book.currentPage + 1} / {book.numPages}
                      </span>
                    {:else if book.read}
                      <span class="where fine"><Icon name="check" size={13} />Read</span>
                    {/if}
                    <button class="ico pc-only" title="More" aria-label="More for this book" onclick={(e) => bookMenu(e, book!)}><Icon name="more" size={18} /></button>
                  </div>
                </div>
              </section>
            {/if}
          {/each}
        </div>
      {/each}
    </nav>
  </div>
{/if}


{#if mbPicking && data}
  <div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && (mbPicking = null)} onkeydown={(e) => e.key === "Escape" && (mbPicking = null)}>
    <div class="mbsheet" role="dialog" aria-modal="true" aria-label="Match on MangaBaka">
      <div class="caption">MangaBaka</div>
      <button class="ico x" title="Close (Esc)" aria-label="Close" onclick={() => (mbPicking = null)}><Icon name="close" size={16} /></button>
      <div class="as-head">
        <h2>Which series is {data.name.trim()}?</h2>
        <p class="fine">Pick the one it is. Only details about the series come from MangaBaka; your books and their Comic Vine details stay as they are.</p>
      </div>
      <form class="mb-search" onsubmit={(e) => (e.preventDefault(), searchMb())}>
        <input class="as-input" bind:value={mbQuery} placeholder="Another name to look for" aria-label="Name to look for on MangaBaka" />
        <button class="ico" title="Look for it" aria-label="Look for it" disabled={mbBusy}><span class:spin={mbBusy}><Icon name={mbBusy ? "rescan" : "search"} size={17} /></span></button>
      </form>
      {#if mbPicking.candidates.length}
        <div class="mb-list">
          {#each mbPicking.candidates as c, i (c.id)}
            <button class="mb-c" class:on={mbChosen === c.id} onclick={() => (mbChosen = c.id)} ondblclick={() => pickMb(c.id)}>
              <span class="mb-art">{#if c.cover}<img src={c.cover} alt="" loading="lazy" />{/if}</span>
              <span class="mb-n">{c.title}</span>
              <span class="mb-s">{[c.year, c.volumes ? `${c.volumes} ${c.volumes === "1" ? "volume" : "volumes"}` : null, c.authors.join(", ")].filter(Boolean).join(" · ")}</span>
              {#if i === 0}<span class="mb-best">Closest</span>{/if}
            </button>
          {/each}
        </div>
      {/if}
      {#if mbError}<p class="as-err mb-err"><Icon name="alert" size={14} />{mbError}</p>{/if}
      <div class="as-foot">
        <span class="grow"></span>
        <button class="link" disabled={mbBusy} onclick={() => pickMb(null)}>None of these</button>
        <button class="pill" disabled={mbBusy || mbChosen == null} onclick={() => pickMb(mbChosen)}>Use {mbPicking.candidates.find((c) => c.id === mbChosen)?.title ?? "it"}</button>
      </div>
    </div>
  </div>
{/if}

{#if naming}
  {@const n = naming.books.length}
  <div class="scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && (naming = null)} onkeydown={(e) => e.key === "Escape" && (naming = null)}>
    <div class="arcsheet" role="dialog" aria-modal="true" aria-label="Story arc">
      <div class="caption">Story arc</div>
      <button class="ico x" title="Close (Esc)" aria-label="Close" onclick={() => (naming = null)}><Icon name="close" size={16} /></button>
      <div class="as-head">
        <h2>{n === 1 ? naming.books[0].label : `${n} books`}</h2>
        <p class="fine">{n === 1 ? naming.who : `${naming.books[0].seriesName.trim()} ${span(naming.books)}`}</p>
      </div>
      <form class="as-body" onsubmit={(e) => (e.preventDefault(), arcText.trim() && saveArc(arcText))}>
        <!-- svelte-ignore a11y_autofocus -->
        <input class="as-input" bind:value={arcText} placeholder="The arc's name, like Agent of the Shinigami" aria-label="The arc's name" autofocus />
        {#if seriesArcs.length}
          <div class="as-known">
            <span class="fine">In this series</span>
            {#each seriesArcs as a (a.arc)}<button type="button" class="as-chip" class:on={arcText === a.arc} onclick={() => (arcText = a.arc!)}>{arcName(a.arc!)}</button>{/each}
          </div>
        {/if}
        {#if arcError}<p class="as-err"><Icon name="alert" size={14} />{arcError}</p>{/if}
      </form>
      <div class="as-foot">
        <span class="fine">{n === 1 ? "Your name for it shows instead of Comic Vine's." : `They become parts 1 to ${n}, in this order. Your name shows instead of Comic Vine's.`}</span>
        <span class="grow"></span>
        <button class="link" title="Take off the arc you named, so Comic Vine's (or none) shows again" disabled={arcBusy} onclick={() => saveArc(null)}>Use Comic Vine's</button>
        <button class="pill" disabled={arcBusy || !arcText.trim()} onclick={() => saveArc(arcText)}><Icon name="arc" size={15} />Name it</button>
      </div>
    </div>
  </div>
{/if}

{#if viewing !== null && extras?.covers.length && book && data}
  <CoverViewer covers={extras.covers} at={viewing} title="{data.name.trim()} {book.label}" onclose={() => (viewing = null)} />
{/if}

<style>
  .screen {
    position: relative;
    isolation: isolate;
    min-height: 100vh;
    padding-bottom: 80px;
  }
  /* The headline's panel (see LetterHeadline and InkPrint), as on collection pages. A long name
     sets small, so the panel keeps a height of its own and the name sits in the middle of it. */
  .top {
    position: relative;
    margin: 64px var(--pad) 0;
    padding: 44px 24px 40px;
    min-height: 380px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    border: 4px solid var(--ink);
    background: var(--raised);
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
    font-size: 13px;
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
  .tabs {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .tab {
    display: inline-flex;
    align-items: baseline;
    gap: 8px;
    padding: 6px 14px;
    border-radius: 4px;
    color: var(--text-2);
    font-size: 13px;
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
      transform 0.13s var(--ease),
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
    font-size: 13px;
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
    border-radius: 6px;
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
    font-size: 13px;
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
  }
  .art {
    position: relative;
    display: block;
    transition: transform var(--slow) var(--ease);
  }
  .art :global(.cover) {
    box-shadow: 0 18px 40px -18px rgba(0, 0, 0, 0.9);
    transition:
      box-shadow var(--normal),
      filter var(--normal);
  }
  .card.done .art :global(.cover) {
    filter: brightness(0.86);
  }
  .card:hover .art {
    transform: translateY(-4px);
  }
  .card.on .art {
    transform: translateY(-8px);
  }
  /* The book on show (or picked with Ctrl or Shift) is ringed. While some are picked, the one on
     show is only lifted. */
  .card.on .art :global(.cover),
  .card.sel .art :global(.cover) {
    filter: none;
    box-shadow:
      0 0 0 3px var(--text),
      0 24px 50px -18px rgba(0, 0, 0, 0.95);
  }
  .gallery.multi .card.on:not(.sel) .art :global(.cover) {
    box-shadow: 0 24px 50px -18px rgba(0, 0, 0, 0.95);
  }
  /* Read: a tick in the corner, the art only a shade darker. */
  .tick {
    position: absolute;
    right: 8px;
    bottom: 8px;
    width: 22px;
    height: 22px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: rgba(20, 19, 18, 0.85);
    color: #eaeaea;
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
    transition: opacity var(--quick, 120ms) var(--ease, ease);
  }
  .card:hover .pickme,
  .gallery.choosing .pickme {
    opacity: 1;
  }
  .pickme:hover {
    background: rgb(var(--fg) / 0.35);
  }
  .line {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 4px;
    background: rgba(0, 0, 0, 0.55);
  }
  .line i {
    position: absolute;
    inset: 0 auto 0 0;
    background: #eaeaea;
  }
  .cap {
    margin-top: 10px;
    display: flex;
    gap: 10px;
    align-items: baseline;
    font-size: 12px;
    color: var(--text-2);
  }
  .card.on .cap {
    color: var(--text);
  }
  /* The book's own title, under its number: two lines at most. */
  .name {
    margin-top: 4px;
    font-size: 13px;
    line-height: 1.35;
    min-height: 2.7em;
    color: var(--text-2);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  .card.on .name {
    color: var(--text);
  }
  /* What a collection holds: "#13–18". */
  .holds {
    font-size: 12px;
    color: var(--text-3);
  }
  /* Manga: the series as a whole, from MangaBaka. */
  .mb-about {
    margin: 30px var(--pad) 10px;
    display: grid;
    grid-template-columns: minmax(0, 1fr) 300px;
    gap: 18px 48px;
  }
  .mb-about h2 {
    font: 400 26px/1 var(--display);
    letter-spacing: 0.04em;
    color: var(--text);
  }
  .mb-about h2 {
    grid-column: 1 / -1;
  }
  .mb-sum {
    max-width: 70ch;
    color: var(--text);
    font-size: 15px;
    line-height: 1.6;
    white-space: pre-line;
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .mb-sum.open {
    display: block;
  }
  .mb-more {
    margin-top: 6px;
    font-size: 13px;
  }
  .mb-facts {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 9px 18px;
    margin: 0;
    align-content: start;
    font-size: 13px;
  }
  .mb-facts dt {
    color: var(--text-3);
  }
  .mb-facts dd {
    margin: 0;
    color: var(--text);
  }
  .mb-genres {
    grid-column: 1 / -1;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .mb-genres span {
    padding: 4px 11px;
    border: 1px solid rgb(var(--fg) / 0.3);
    border-radius: 999px;
    color: var(--text);
    font-size: 12px;
  }
  .mb-related {
    margin: 22px var(--pad) 0;
  }
  .mb-fold {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: var(--text-2);
    font-size: 14px;
    transition: color var(--quick);
  }
  .mb-fold:hover {
    color: var(--text);
  }
  .mb-fold .fine {
    color: var(--text-3);
  }
  .mb-chev {
    display: inline-flex;
    transition: transform var(--quick);
  }
  .mb-chev.open {
    transform: rotate(90deg);
  }
  .mb-row {
    padding-top: 16px;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(118px, 1fr));
    gap: 20px 18px;
  }
  .mb-it,
  .mb-c {
    display: flex;
    flex-direction: column;
    min-width: 0;
    text-align: left;
  }
  .mb-art {
    position: relative;
    display: block;
    aspect-ratio: 2 / 3;
    background: var(--track);
    overflow: hidden;
  }
  .mb-art img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  button.mb-it:hover .mb-art {
    transform: translateY(-3px);
  }
  .mb-it .mb-art {
    transition: transform 0.3s var(--ease);
  }
  .mb-it.not img {
    filter: grayscale(1) brightness(0.55);
    opacity: 0.75;
  }
  .mb-it.not .mb-art {
    overflow: visible;
    outline: 1px dashed rgb(var(--fg) / 0.25);
    outline-offset: 3px;
  }
  .mb-kind {
    position: absolute;
    left: 6px;
    top: 6px;
    padding: 2px 7px;
    border-radius: 3px;
    background: rgb(0 0 0 / 0.75);
    color: #ddd;
    font-size: 12px;
  }
  .mb-n {
    margin-top: 8px;
    font-size: 13px;
    line-height: 1.3;
    color: var(--text);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .mb-it.not .mb-n {
    color: var(--text-2);
  }
  .mb-s {
    margin-top: 2px;
    font-size: 12px;
    color: var(--text-3);
  }
  .mb-credit,
  .mb-ask {
    margin: 18px var(--pad) 0;
    color: var(--text-3);
  }
  .mb-credit .link,
  .mb-ask .link {
    font-size: inherit;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .mbsheet {
    position: relative;
    width: min(840px, calc(100vw - 48px));
    max-height: calc(100vh - 60px);
    overflow: auto;
    border: 4px solid var(--ink);
    background: var(--raised);
    box-shadow: 0 30px 80px rgba(0, 0, 0, 0.7);
    animation: drop-in var(--normal) var(--ease);
  }
  .mbsheet > .caption {
    position: absolute;
    top: -4px;
    left: -4px;
  }
  .mbsheet .x {
    position: absolute;
    top: 12px;
    right: 12px;
  }
  .mbsheet h2 {
    font-size: 44px;
  }
  .mb-search {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 14px 34px 0;
  }
  .mb-list {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 16px;
    padding: 18px 34px 22px;
  }
  .mb-c {
    padding: 10px;
    border: 1px solid var(--line);
    border-radius: 8px;
  }
  .mb-c.on {
    border-color: var(--text);
    box-shadow: 0 0 0 1px var(--text);
  }
  .mb-best {
    align-self: flex-start;
    margin-top: 6px;
    padding: 1px 7px;
    border-radius: 3px;
    background: var(--text);
    color: var(--bg);
    font-size: 12px;
  }
  .mb-err {
    padding: 0 34px 12px;
  }

  /* Naming a story arc by hand. */
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 160;
    display: grid;
    place-items: center;
    background: rgba(6, 6, 6, 0.72);
    backdrop-filter: blur(18px);
    animation: fade var(--normal) var(--ease);
  }
  .arcsheet {
    position: relative;
    width: min(640px, calc(100vw - 48px));
    border: 4px solid var(--ink);
    background: var(--raised);
    box-shadow: 0 30px 80px rgba(0, 0, 0, 0.7);
    animation: drop-in var(--normal) var(--ease);
  }
  .arcsheet > .caption {
    position: absolute;
    top: -4px;
    left: -4px;
  }
  .arcsheet .x {
    position: absolute;
    top: 12px;
    right: 12px;
  }
  .as-head {
    padding: 54px 34px 6px;
  }
  .as-head h2 {
    font: 400 52px / 0.9 var(--display);
    letter-spacing: 0.02em;
    overflow-wrap: anywhere;
  }
  .as-head .fine {
    margin-top: 10px;
    color: var(--text-3);
  }
  .as-body {
    padding: 14px 34px 22px;
  }
  .as-input {
    width: 100%;
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: rgb(var(--fg) / 0.04);
    color: var(--text);
    font: inherit;
    font-size: 15px;
  }
  .as-input:focus {
    outline: none;
    border-color: var(--text-2);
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
    border-radius: 999px;
    color: var(--text-2);
    font-size: 13px;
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
    font-size: 13px;
  }
  .as-foot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 16px;
    padding: 14px 34px 18px;
    border-top: 1px solid var(--line);
  }
  .as-foot .fine {
    flex-basis: 100%;
    color: var(--text-3);
  }
  .as-foot .grow {
    flex: 1;
  }
  .as-foot .pill {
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
  .as-foot .pill:disabled {
    opacity: 0.35;
    pointer-events: none;
  }

  /* The series' story arcs: a card each under its name. */
  .arcs {
    margin: 30px var(--pad) 8px;
  }
  .arcs-h {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px 16px;
    margin-bottom: 16px;
    color: var(--text-3);
  }
  .arcs-h h2 {
    font: 400 26px/1 var(--display);
    letter-spacing: 0.04em;
    color: var(--text);
  }
  .arc-cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    gap: 14px;
  }
  .arc-card {
    display: grid;
    grid-template-columns: 56px minmax(0, 1fr);
    grid-template-rows: auto auto 1fr auto;
    column-gap: 14px;
    row-gap: 6px;
    padding: 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: rgb(var(--fg) / 0.03);
    text-align: left;
    transition:
      border-color var(--quick),
      background var(--quick);
  }
  .arc-card:hover {
    border-color: var(--text-3);
    background: rgb(var(--fg) / 0.06);
  }
  .arc-card.now {
    border-color: var(--text-2);
  }
  .ac-cover {
    grid-row: 1 / -1;
  }
  .ac-name {
    font-size: 14px;
    line-height: 1.25;
    color: var(--text);
  }
  .ac-span,
  .ac-state {
    font-size: 12px;
    color: var(--text-3);
  }
  .arc-card.now .ac-state {
    color: var(--text-2);
  }
  .ac-bar,
  .ah-bar {
    align-self: end;
    height: 3px;
    border-radius: 2px;
    background: rgb(var(--fg) / 0.12);
    overflow: hidden;
  }
  .ac-bar i,
  .ah-bar i {
    display: block;
    height: 100%;
    background: var(--text);
  }
  .more-arcs {
    align-self: center;
    justify-self: start;
    padding: 0 10px;
    font-size: 13px;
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
    font: 400 40px/0.9 var(--display);
    letter-spacing: 0.02em;
    color: var(--text);
    text-align: left;
  }
  button.ah-name:hover {
    color: var(--strong);
  }
  .arc-head.plain .ah-name {
    font-size: 22px;
    color: var(--text-3);
  }
  .ah-sub {
    padding-bottom: 3px;
    font-size: 13px;
    color: var(--text-3);
  }
  .ah-bar {
    width: 120px;
    margin-bottom: 7px;
  }
  .ah-go {
    margin-left: auto;
    padding-bottom: 3px;
    font-size: 13px;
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
  .gtag {
    position: absolute;
    left: 6px;
    bottom: 6px;
    padding: 2px 7px;
    border-radius: 3px;
    background: rgb(0 0 0 / 0.75);
    color: #ddd;
    font-size: 12px;
  }
  .ghost .cap {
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
    font-size: 13px;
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
    font-size: 13px;
  }
  .sw i {
    position: relative;
    width: 30px;
    height: 17px;
    border-radius: 999px;
    background: rgb(var(--fg) / 0.2);
    transition: background var(--quick);
  }
  .sw i::after {
    content: "";
    position: absolute;
    left: 2px;
    top: 2px;
    width: 13px;
    height: 13px;
    border-radius: 50%;
    background: var(--bg);
    transition: transform var(--quick);
  }
  .sw i.on {
    background: var(--text);
  }
  .sw i.on::after {
    transform: translateX(13px);
  }
  .rated {
    align-self: center;
    line-height: 0;
    --star-on: var(--text-2);
  }
  .series-stars {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    margin-left: 12px;
    vertical-align: -2px;
    color: var(--text-2);
  }
  .rate-row {
    display: flex;
    align-items: center;
    gap: 16px;
    margin-top: 18px;
  }
  .rlabel,
  .rword {
    color: var(--text-3);
  }

  /* The chosen book's details, the width of the page under its row, a notch pointing up at it. */
  .drawer {
    grid-column: 1 / -1;
    position: relative;
    margin-top: -8px;
    padding: 30px 36px 32px;
    background: rgba(0, 0, 0, 0.3);
    border-top: 1px solid rgb(var(--fg) / 0.08);
  }
  .drawer::before {
    content: "";
    position: absolute;
    top: -12px;
    left: calc(var(--notch) - 12px);
    border: 12px solid transparent;
    border-top: 0;
    border-bottom-color: rgba(0, 0, 0, 0.3);
  }
  :global(:root[data-theme="light"]) .drawer {
    background: rgb(var(--fg) / 0.05);
  }
  :global(:root[data-theme="light"]) .drawer::before {
    border-bottom-color: rgb(var(--fg) / 0.05);
  }
  .close {
    position: absolute;
    top: 14px;
    right: 14px;
  }
  .about {
    min-width: 0;
    max-width: 80ch;
    transition: opacity var(--normal);
  }
  .about.dim {
    opacity: 0.6;
  }
  .label {
    font-family: var(--display);
    font-weight: 400;
    font-size: var(--t-big);
    line-height: 0.9;
    letter-spacing: 0.005em;
    /* A file name with no spaces would otherwise run off the page. */
    overflow-wrap: anywhere;
  }
  /* Over a title, the number is a quiet line in the text face. */
  .label.small {
    font-family: var(--font);
    font-weight: 400;
    font-size: 20px;
    line-height: 1;
    letter-spacing: -0.01em;
    color: var(--text-2);
  }
  .title {
    margin-top: 8px;
    font-family: var(--display);
    font-weight: 400;
    font-size: var(--t-big);
    line-height: 0.92;
    letter-spacing: 0.005em;
    color: var(--text);
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .title.long {
    font-size: 40px;
  }
  .facts {
    margin-top: 12px;
    color: var(--text-2);
    display: flex;
    flex-wrap: wrap;
    gap: 4px 18px;
  }
  /* The story arc: opens its page, Comic Vine's reading order across series. */
  .arc {
    color: var(--text-2);
    font: inherit;
    text-align: left;
    text-decoration: underline dotted;
    text-decoration-color: var(--text-3);
    text-underline-offset: 4px;
    transition: color var(--quick);
  }
  .arc:hover {
    color: var(--strong);
    text-decoration-style: solid;
  }
  .syn {
    max-width: 68ch;
    margin-top: 16px;
    color: var(--text-2);
    font-size: 15px;
    line-height: 1.6;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    user-select: text;
  }
  .syn.open {
    display: block;
  }
  .more {
    margin-top: 6px;
    font-size: 13px;
  }
  /* A volume's chapters: number, then title, in two columns. */
  .chapters {
    margin: 16px 0 0;
    padding: 0;
    list-style: none;
    columns: 2;
    column-gap: 32px;
    font-size: 14px;
    user-select: text;
  }
  .chapters li {
    display: flex;
    gap: 12px;
    padding: 3px 0;
    break-inside: avoid;
    min-width: 0;
  }
  .chapters .n {
    flex: none;
    min-width: 3ch;
    text-align: right;
    color: var(--text-3);
    font-size: 12px;
    padding-top: 2px;
  }
  .chapters .t {
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .credits {
    margin-top: 16px;
    display: flex;
    flex-wrap: wrap;
    gap: 6px 22px;
    font-size: 14px;
    color: var(--text);
  }
  .more-people {
    font-size: 13px;
  }
  .person {
    color: inherit;
    font: inherit;
    transition: color var(--quick);
  }
  .person:hover {
    color: var(--strong);
    text-decoration: underline;
    text-underline-offset: 4px;
    text-decoration-color: var(--text-3);
  }
  .credits em {
    font-style: normal;
    color: var(--text-3);
    margin-left: 4px;
  }
  /* From Comic Vine: who first appears here, and the issue's covers. */
  .extra {
    margin-top: 18px;
  }
  .xlabel {
    margin-bottom: 8px;
    color: var(--text-3);
  }
  .xlabel span {
    margin-left: 6px;
  }
  .faces {
    display: flex;
    flex-wrap: wrap;
    gap: 16px;
  }
  .face {
    width: 72px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    color: var(--text-2);
    font-size: 12px;
    text-align: center;
  }
  .face:hover {
    color: var(--text);
  }
  .face img,
  .noface {
    width: 56px;
    height: 56px;
    border-radius: 50%;
    object-fit: cover;
    object-position: top;
    box-shadow: 0 0 0 1px var(--line);
    background: var(--menu);
  }
  .covers {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .covers img {
    height: 96px;
    width: auto;
    /* A wraparound cover is cropped to a cover's width here; the viewer shows it whole. */
    max-width: 66px;
    object-fit: cover;
    border-radius: 2px;
    display: block;
    box-shadow: 0 0 0 1px var(--line);
    transition: transform var(--quick) var(--ease);
  }
  .covers button:hover img {
    transform: translateY(-2px);
  }
  .more-covers {
    font-size: 13px;
    padding: 0 6px;
  }
  .chips {
    margin-top: 12px;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    padding: 3px 11px;
    border: 1px solid rgb(var(--fg) / 0.14);
    border-radius: 999px;
    color: var(--text-2);
    font-size: 12px;
  }
  .chip:hover,
  .more-chips:hover {
    color: var(--text);
    border-color: rgb(var(--fg) / 0.32);
  }
  .actions {
    margin-top: 22px;
    display: flex;
    align-items: center;
    gap: 22px;
  }
  .play {
    display: inline-flex;
    align-items: center;
    gap: 9px;
  }
  .where {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    color: var(--text-2);
  }
  .where .prog {
    width: 120px;
  }
</style>
