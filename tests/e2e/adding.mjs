// The comics in-and-out overhaul, end to end in a built test copy, on a scratch comics folder.
import { connect, wait } from "./cdp.mjs";
import { copyFileSync, existsSync, readdirSync, renameSync, statSync } from "node:fs";
import { execSync, spawn } from "node:child_process";
import { WORK as S, HOME, mine, PORT } from "./env.mjs";
const ROOT = S + "io-comics";
const DL = S + "io-downloads";
const EXE = process.argv[2];
const win = (p) => p.replaceAll("/", "\\");
let c = await connect(S + "shots/ioshots2/");
await c.size(1400, 900);
const log = (...a) => console.log(...a);
let fails = 0;
const ok = (what, cond, extra = "") => {
  if (!cond) fails++;
  log(cond ? "  ok  " : "  FAIL", what, extra);
};
const inv = (cmd, args = {}) => c.ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`);
const q = (js) => c.ev(js);
async function until(fn, ms = 30000, step = 400) {
  const t = Date.now();
  while (Date.now() - t < ms) {
    const v = await fn();
    if (v) return v;
    await wait(step);
  }
  return null;
}
const job = async (id) => (await inv("jobs_list")).find((j) => j.id === id);
const settled = (id, states = ["done", "failed", "cancelled"]) => until(async () => {
  const j = await job(id);
  return j && states.includes(j.state) ? j : null;
}, 60000);
const away = () => c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 895 });

// Never hang: give up after a while and say where.
setTimeout(() => { console.log("TIMEOUT at", step); process.exit(2); }, 12 * 60e3).unref();
let step = "setup";
const ready = () => until(() => q(`!!(window.__TAURI_INTERNALS__ && document.querySelector("main, header, .welcome, h1"))`), 30000);
// ---- Setup: the scratch comics folder as the library.
await ready();
log("set root:", await inv("set_library_root", { path: win(ROOT) }));
await until(async () => (await inv("get_settings")).lastScan?.comics === 8, 30000);
const nav = await inv("nav");
const dc = nav.collections.find((x) => x.name === "DC").id;
const manga = nav.collections.find((x) => x.name === "Manga").id;
const dcView = await inv("collection", { id: dc });
const sid = (name, view = dcView) => view.series.find((s) => s.name === name)?.id;
ok("library scanned", !!sid("Saga") && !!sid("Batman"));
await c.reload();
await until(() => q(`!!window.__aionFiles && !!window.__aionRemoving`), 10000);

step = 'A';
// ---- A: the review before adding, every kind of trouble.
const batch = readdirSync(DL + "/batch").map((f) => win(`${DL}/batch/${f}`));
await q(`window.__aionFiles.review = { paths: ${JSON.stringify(batch)}, target: { series: null, collection: ${dc}, title: "DC" } }; 1`);
await until(() => q(`!!document.querySelector('[aria-label="Adding comics"] .group')`), 15000);
await wait(2500);
await away();
await c.check("A1 review before adding");
const text = await q(`document.querySelector('[aria-label="Adding comics"]').innerText`);
ok("name taken is asked about", /Saga 001\.cbz[\s\S]*A different file/.test(text));
ok("Windows name is caught", /CON v01\.cbz[\s\S]*CON v01 \(book\)\.cbz/.test(text));
ok("already there is left out", /Already there, left out · 1/.test(text));
ok("new series tagged", /Paper Girls[\s\S]*New series/i.test(text));
// Keep both for Saga 001, take CON's fixed name, put the originals in the Recycle Bin after.
await c.clickText('[aria-label="Adding comics"] .seg button', "^Keep both");
await c.clickText('[aria-label="Adding comics"] button', "Add it like that");
await c.clickText('[aria-label="Adding comics"] .check', "Move the originals");
await wait(500);
await c.check("A2 review with choices");
const addLabel = await q(`[...document.querySelectorAll('[aria-label="Adding comics"] .pill')].pop().innerText`);
ok("Add counts the choices", /Add 6/.test(addLabel), addLabel);
await c.clickText('[aria-label="Adding comics"] .pill', "^Add");
const addJob = await until(async () => (await inv("jobs_list")).find((j) => j.kind === "add"));
const added = await settled(addJob.id);
log("add job:", JSON.stringify({ state: added.state, o: { a: added.outcome.added, f: added.outcome.failed.map((f) => f.name + ": " + f.why), s: added.outcome.skipped.length, ob: added.outcome.originalsBinned } }));
ok("5 added, the damaged one failed", added.outcome.added === 5 && added.outcome.failed.length === 1 && /damaged/.test(added.outcome.failed[0].why));
ok("Saga 003 in", existsSync(`${ROOT}/DC/Saga/Saga 003.cbz`));
ok("kept both: Saga 001 (2)", existsSync(`${ROOT}/DC/Saga/Saga 001 (2).cbz`) && statSync(`${ROOT}/DC/Saga/Saga 001.cbz`).size === 787);
ok("CON under a name Windows takes", existsSync(`${ROOT}/DC/CON (series)/CON v01 (book).cbz`));
ok("folder of pages packed", existsSync(`${ROOT}/DC/Paper Girls/Paper Girls 01.cbz`));
ok("no unfinished files left", !readdirSync(`${ROOT}/DC/Saga`).some((f) => f.includes("aion-")));
ok("damaged one not copied, no empty folder left", !existsSync(`${ROOT}/DC/Broken`));
ok("originals in the Recycle Bin", !existsSync(`${DL}/batch/Saga 003.cbz`) && existsSync(`${DL}/batch/Broken 001.cbz`) && existsSync(`${DL}/batch/Saga 002.cbz`));
await wait(1500);
await c.clickText("header button", "Files:");
await wait(800);
await away();
await c.check("A3 activity panel after adding");
// Each series the books went into is a row that opens it in the app.
const openLabel = await q(`[...document.querySelectorAll(".activity .dests .dn")].map((b) => b.innerText).join(" | ")`);
ok("done job offers to open where they went", /Saga/.test(openLabel), openLabel);
await q(`document.querySelector(".activity .dests .dn").click(); 1`);
await wait(2500);
await away();
await c.check("A3b opened from the panel");
const pageText = await q(`document.body.innerText.slice(0, 600)`);
ok("panel closed and a series page is open", !(await q(`!!document.querySelector(".activity")`)) && /CON|Paper Girls|Saga/i.test(pageText), pageText.replace(/\s+/g, " ").slice(0, 120));
// Undo puts the originals back where they were.
const undoA = await inv("queue_undo", { job: addJob.id, entry: null, title: "the originals" });
const ua = await settled(undoA);
ok("originals back from the Recycle Bin", ua.outcome.restored === 5 && existsSync(`${DL}/batch/Saga 003.cbz`), JSON.stringify(ua.outcome.failed));
await until(async () => !(await inv("get_settings")).scanning, 20000);

// ---- A2: archives. A bundle of books, a zip of page folders, and a bundle inside a bundle.
const bundles = readdirSync(DL + "/bundles").map((f) => win(`${DL}/bundles/${f}`));
await q(`window.__aionFiles.review = { paths: ${JSON.stringify(bundles)}, target: { series: null, collection: ${dc}, title: "DC" } }; 1`);
await until(() => q(`document.querySelectorAll('[aria-label="Adding comics"] .group').length >= 3`), 20000);
await until(() => q(`[...document.querySelectorAll('[aria-label="Adding comics"] .cov img')].filter((i) => i.complete && i.naturalWidth > 0).length >= 6`), 30000);
await wait(800);
await away();
await c.check("A4 review of archives");
const btext = await q(`document.querySelector('[aria-label="Adding comics"]').innerText`);
ok("three series from three archives", /Hellboy[\s\S]*Kaiju[\s\S]*Monstress/.test(btext), btext.replace(/\s+/g, " ").slice(0, 200));
const covers = await q(`[...document.querySelectorAll('[aria-label="Adding comics"] .cov img')].filter((i) => i.naturalWidth > 0).length`);
ok("covers made from inside the archives", covers === 6, String(covers));
await c.clickText('[aria-label="Adding comics"] .check', "Move the originals");
await c.clickText('[aria-label="Adding comics"] .pill', "^Add");
const bJob = await until(async () => (await inv("jobs_list")).find((j) => j.kind === "add" && j.id !== addJob.id && j.title.startsWith("6 ")));
const bdone = await settled(bJob.id);
ok("6 books out of 3 archives", bdone.outcome.added === 6 && bdone.outcome.originalsBinned === 3, JSON.stringify(bdone.outcome.failed));
ok("bundle unpacked", existsSync(`${ROOT}/DC/Hellboy/Hellboy 002.cbz`));
ok("page folders packed", existsSync(`${ROOT}/DC/Kaiju/Kaiju 01.cbz`) && existsSync(`${ROOT}/DC/Kaiju/Kaiju 02.cbz`));
ok("bundle inside a bundle unpacked", existsSync(`${ROOT}/DC/Monstress/Monstress 001.cbz`) && existsSync(`${ROOT}/DC/Monstress/Monstress 002.cbz`));
const scratch = HOME + "/cache/bundles";
ok("scratch tidied", !existsSync(scratch) || readdirSync(scratch).length === 0, existsSync(scratch) ? readdirSync(scratch).join(", ") : "");
await until(async () => !(await inv("get_settings")).scanning, 20000);
const kaiju = await until(async () => (await inv("collection", { id: dc })).series.find((s) => s.name === "Kaiju"), 10000);
const kjv = kaiju && (await inv("series", { id: kaiju.id }));
ok("packed books are in the library with their pages", kjv?.sections.flatMap((s) => s.comics).length === 2);
const opened = kjv && (await inv("open_comic", { id: kjv.sections[0].comics[0].id, screen: 900 }));
ok("a packed book opens with 3 pages", opened?.pageCount === 3 || opened?.pages?.length === 3 || JSON.stringify(opened).includes('"pageCount":3'), JSON.stringify(opened)?.slice(0, 160));
const ub2 = await settled(await inv("queue_undo", { job: bJob.id, entry: null, title: "the archives" }));
ok("archives back from the Recycle Bin", ub2.outcome.restored === 3 && existsSync(`${DL}/bundles/Nested.zip`), JSON.stringify(ub2.outcome.failed));
await until(async () => !(await inv("get_settings")).scanning, 20000);

// ---- A5: Change with the picker: one book to a series in another library, a group to a new series.
// Into Manga this time (the archives' books are in DC already).
await q(`window.__aionFiles.review = { paths: ${JSON.stringify(bundles)}, target: { series: null, collection: ${manga}, title: "Manga" } }; 1`);
await until(() => q(`document.querySelectorAll('[aria-label="Adding comics"] .group').length >= 3`), 20000);
await wait(600);
const R = '[aria-label="Adding comics"]';
const P1 = '[aria-label="Send Hellboy 002.cbz"]';
// Open Hellboy's books and send the second one to Saga, in DC.
await q(`[...document.querySelectorAll('${R} .group')].find((g) => /Hellboy/.test(g.innerText)).querySelector('.n').click(); 1`);
await wait(400);
await q(`[...document.querySelectorAll('${R} .book')].find((b) => /Hellboy 002/.test(b.innerText)).querySelector('.link').click(); 1`);
await until(() => q(`!!document.querySelector('${P1}')`), 5000);
await c.clickText(`${P1} .libs button`, "^DC");
await until(() => q(`[...document.querySelectorAll('${P1} .opt')].some((o) => o.innerText.trim().startsWith("Saga"))`), 8000);
await c.clickText(`${P1} .opt`, "^Saga");
await wait(300);
await away();
await c.check("A5 change one book");
await c.clickText(`${P1} .pill`, "Send to Saga");
await until(() => q(`[...document.querySelectorAll('${R} .group .name')].some((n) => n.innerText.trim().startsWith("Saga"))`), 8000);
const g1 = await q(`[...document.querySelectorAll('${R} .group')].map((g) => g.querySelector('.name').innerText + " | " + g.querySelector('.where').innerText + " | " + g.querySelector('.n').innerText).join(" ;; ")`);
ok("one book sent to another library's series", /Saga \| DC · \d+ books? there now \| 1 book/.test(g1) && /Hellboy[^;]*\| 1 book/.test(g1), g1);
// Send the Kaiju group to a new series in DC.
const P2 = '[aria-label="Send 2 books"]';
await q(`[...document.querySelectorAll('${R} .group')].find((g) => /Kaiju/.test(g.innerText)).querySelector('.right .change').click(); 1`);
await until(() => q(`!!document.querySelector('${P2}')`), 5000);
await c.clickText(`${P2} .libs button`, "^DC");
await wait(500);
await q(`(() => { const i = document.querySelector('${P2} .search input'); i.value = "Kaiju No. 8"; i.dispatchEvent(new Event("input", { bubbles: true })); return 1; })()`);
await wait(300);
await c.clickText(`${P2} .opt`, "New series called");
await wait(300);
await c.check("A6 change a group to a new series");
await c.clickText(`${P2} .pill`, "Send to");
await until(() => q(`[...document.querySelectorAll('${R} .group .name')].some((n) => n.innerText.includes("Kaiju No. 8"))`), 8000);
const g2 = await q(`[...document.querySelectorAll('${R} .group')].map((g) => g.querySelector('.name').innerText + " | " + g.querySelector('.where').innerText).join(" ;; ")`);
ok("group sent to a new series in another library", g2.includes("A new folder: DC › Kaiju No. 8"), g2);
await wait(400);
await c.check("A7 review after changes");
// Added as changed.
await c.clickText(`${R} .pill`, "^Add");
const cJob = await until(async () => (await inv("jobs_list")).find((j) => j.kind === "add" && ![addJob.id, bJob.id].includes(j.id)));
const cdone = cJob && (await settled(cJob.id));
// Sent to series in two libraries with Change: named for that, not for the library it was dropped on.
ok("a job sent to several libraries is named for them", cJob?.title === "6 books", cJob?.title);
ok(
  "added where they were sent",
  cdone?.outcome.added === 6 && existsSync(`${ROOT}/DC/Saga/Hellboy 002.cbz`) && existsSync(`${ROOT}/DC/Kaiju No. 8/Kaiju 01.cbz`) && existsSync(`${ROOT}/Manga/Hellboy/Hellboy 001.cbz`),
  JSON.stringify(cdone?.outcome.failed),
);
await until(async () => !(await inv("get_settings")).scanning, 20000);

step = 'B';
// ---- B: deleting a series, checked, typed, and put back whole.
const bat = (await inv("collection", { id: dc })).series.find((s) => s.name === "Batman");
const batView = await inv("series", { id: bat.id });
const bookIds = batView.sections.flatMap((s) => s.comics.map((b) => b.id));
await inv("save_progress", { id: bookIds[0], page: 2, pageCount: 3 });
await inv("toggle_bookmark", { id: bookIds[0], page: 1 });
await q(`window.__aionRemoving.target = { series: ${bat.id}, title: "Batman", detail: "2 books", what: "its files" }; 1`);
await wait(600);
await c.clickText(".way", "Delete it");
await until(() => q(`!!document.querySelector('[aria-label="Delete Batman"] .type')`), 10000);
await wait(400);
await c.check("B1 delete with checks");
const delText = await q(`document.querySelector('[aria-label="Delete Batman"]').innerText`);
ok("says what stays", /notes\.txt/.test(delText));
ok("Delete waits for the name", await q(`document.querySelector('[aria-label="Delete Batman"] .pill').disabled`));
await q(`(() => { const i = document.querySelector('[aria-label="Delete Batman"] .type input'); i.value = "Batman"; i.dispatchEvent(new Event("input", { bubbles: true })); return 1; })()`);
await wait(300);
await c.clickText('[aria-label="Delete Batman"] .pill', "Delete 2");
const delJob = await until(async () => (await inv("jobs_list")).find((j) => j.kind === "delete"));
const del = await settled(delJob.id);
ok("2 to the Recycle Bin", del.outcome.binned === 2, del.state + " " + del.note);
ok("book files gone, notes and folder stay", !existsSync(`${ROOT}/DC/Batman/Batman 001.cbz`) && existsSync(`${ROOT}/DC/Batman/notes.txt`));
await wait(1500);
await c.check("B2 undo bar after deleting");
const missing = await inv("missing_list");
ok("kept as missing", missing.filter((m) => m.reason === "deleted").length === 2);
// The Files page, from Settings: the drive, missing books and the file log.
await c.clickText("header button", "^Settings");
await wait(1500);
await c.check("B3 settings");
ok("Settings shows one section, with Files as a page of its own", (await q(`[...document.querySelectorAll("section")].filter((s) => s.offsetParent !== null).length`)) === 1);
await c.clickText("nav.list button", "Files");
await until(() => q(`/Missing books/.test(document.querySelector("main")?.innerText ?? "")`), 10000);
await wait(800);
await away();
await c.check("B4 files page");
const filesText = await q(`document.querySelector("main").innerText`);
ok("the Files page shows the drive, the Recycle Bin, the missing books and the changes", /Drive/i.test(filesText) && /Recycle Bin/i.test(filesText) && /Batman/.test(filesText) && /to the Recycle Bin/.test(filesText), filesText.slice(0, 400));
const undoB = await inv("queue_undo", { job: delJob.id, entry: null, title: "Batman" });
const ub = await settled(undoB);
ok("put back from the Recycle Bin", ub.outcome.restored === 2, JSON.stringify(ub.outcome.failed));
await until(async () => (await inv("missing_list")).length === 0, 20000);
const back = await inv("series", { id: bat.id }).catch((e) => String(e));
const backIds = back.sections?.flatMap((s) => s.comics.map((b) => b.id)) ?? [];
ok("same series and book numbers", JSON.stringify(backIds.sort()) === JSON.stringify([...bookIds].sort()), JSON.stringify(backIds));
const b0 = back.sections?.flatMap((s) => s.comics).find((b) => b.id === bookIds[0]);
ok("place kept", b0?.currentPage === 2, JSON.stringify(b0?.currentPage));

step = 'C';
// ---- C: move a book into another series, and back.
const mv = await inv("collection", { id: manga });
const kingdom = mv.series.find((s) => s.name === "Kingdom");
const vagabond = mv.series.find((s) => s.name === "Vagabond");
const kv = await inv("series", { id: kingdom.id });
const v3 = kv.sections.flatMap((s) => s.comics).find((b) => /v03|3/.test(b.label) && b.fileName?.includes?.("v03") !== false);
const v3id = kv.sections.flatMap((s) => s.comics).find((b) => b.label.trim().endsWith("3")).id;
await inv("save_progress", { id: v3id, page: 1, pageCount: 3 });
await q(`window.__aionFiles.move = { books: [${v3id}], title: "Kingdom v03", library: ${manga}, seriesId: ${kingdom.id} }; 1`);
await until(() => q(`[...document.querySelectorAll('[aria-label^="Move"] .opt')].length > 1`), 10000);
await c.clickText('[aria-label^="Move"] .opt', "Vagabond");
await wait(400);
await away();
await c.check("C1 move to");
await c.clickText('[aria-label^="Move"] .pill', "Move to Vagabond");
const mvJob = await until(async () => (await inv("jobs_list")).find((j) => j.kind === "move"));
const moved = await settled(mvJob.id);
ok("moved", moved.outcome.moved === 1 && existsSync(`${ROOT}/Manga/Vagabond/Kingdom v03.cbz`), moved.note ?? "");
await until(async () => !(await inv("get_settings")).scanning, 20000);
await until(async () => (await inv("series", { id: vagabond.id })).sections?.flatMap((s) => s.comics).some((b) => b.id === v3id), 10000);
const vv = await inv("series", { id: vagabond.id });
const there = vv.sections.flatMap((s) => s.comics).find((b) => b.id === v3id);
ok("same number, place kept, in Vagabond", there?.currentPage === 1);
const undoC = await inv("queue_undo", { job: mvJob.id, entry: null, title: "Kingdom v03" });
await settled(undoC);
ok("moved back", existsSync(`${ROOT}/Manga/Kingdom/Kingdom v03.cbz`) && !existsSync(`${ROOT}/Manga/Vagabond/Kingdom v03.cbz`));

step = 'D';
// ---- D: a whole series into another library.
const dJob = await inv("queue_move", { books: null, series: vagabond.id, toSeries: null, name: null, library: dc, title: "Vagabond to DC" });
const dm = await settled(dJob);
await until(async () => !(await inv("get_settings")).scanning, 20000);
await until(async () => (await inv("collection", { id: dc })).series.some((s) => s.id === vagabond.id), 10000);
const dcNow = await inv("collection", { id: dc });
ok("series folder moved, same number", existsSync(`${ROOT}/DC/Vagabond/Vagabond v01.cbz`) && dcNow.series.some((s) => s.id === vagabond.id), dm.state);
await settled(await inv("queue_undo", { job: dJob, entry: null, title: "Vagabond" }));
ok("series moved back", existsSync(`${ROOT}/Manga/Vagabond/Vagabond v01.cbz`));
await until(async () => !(await inv("get_settings")).scanning, 20000);
await until(async () => (await inv("collection", { id: manga })).series.some((s) => s.id === vagabond.id), 10000);
const mangaNow = await inv("collection", { id: manga });
ok("same series number after moving back", mangaNow.series.some((s) => s.id === vagabond.id), JSON.stringify(mangaNow.series.map((s) => [s.name, s.id])));
// A series with nothing else in its folder: the folder goes with it, and Undo makes it again.
const vDel = await settled(await inv("queue_delete", { books: null, series: vagabond.id, library: null, title: "Vagabond" }));
ok("series folder gone with its books", vDel.outcome.binned === 1 && !existsSync(`${ROOT}/Manga/Vagabond`), vDel.state + " " + vDel.note);
const vUndo = await settled(await inv("queue_undo", { job: vDel.id, entry: null, title: "Vagabond" }));
ok("Undo puts it back in a folder made again", vUndo.outcome.restored === 1 && existsSync(`${ROOT}/Manga/Vagabond/Vagabond v01.cbz`), JSON.stringify(vUndo.outcome.failed));
await until(async () => (await inv("missing_list")).length === 0, 20000);
await until(async () => !(await inv("get_settings")).scanning, 20000);
const mangaBack = await inv("collection", { id: manga });
ok("and the series keeps its number", mangaBack.series.some((s) => s.id === vagabond.id));
// Undo pressed while a delete is going: it stops partway, and all of it comes back (before, Undo saw
// nothing to put back yet and the delete went ahead). 15 books, so it can't finish first.
for (const f of readdirSync(`${DL}/more`)) copyFileSync(`${DL}/more/${f}`, `${ROOT}/Manga/Kingdom/${f}`);
await inv("rescan");
const inKingdom = async () => (await inv("series", { id: kingdom.id })).sections.flatMap((s) => s.comics).length;
await until(async () => (await inKingdom()) === 15, 20000);
const kFiles = readdirSync(`${ROOT}/Manga/Kingdom`).filter((f) => f.endsWith(".cbz"));
const kDelId = await inv("queue_delete", { books: null, series: kingdom.id, library: null, title: "Kingdom" });
await until(() => kFiles.some((f) => !existsSync(`${ROOT}/Manga/Kingdom/${f}`)), 20000, 10);
const kUndoId = await inv("queue_undo", { job: kDelId, entry: null, title: "Kingdom" }).catch((e) => String(e));
ok("Undo is taken at once", typeof kUndoId === "number", String(kUndoId));
const kDel = await settled(kDelId);
await settled(kUndoId);
await until(async () => (await inv("missing_list")).length === 0, 20000);
await until(async () => !(await inv("get_settings")).scanning, 20000);
const kBack = kFiles.length === 15 && kFiles.every((f) => existsSync(`${ROOT}/Manga/Kingdom/${f}`));
const kSeries = (await inv("collection", { id: manga })).series.find((s) => s.id === kingdom.id);
ok("every book still there or put back, same series", kBack && !!kSeries, `${kDel.state} binned ${kDel.outcome.binned}`);
ok("the delete was stopped partway", kDel.state === "cancelled" && kDel.outcome.binned > 0 && kDel.outcome.binned < 15, `${kDel.state} binned ${kDel.outcome.binned}`);
{
  // A delete stopped partway is still listed, saying how far it got.
  await c.clickText("header button", "Files:");
  await wait(800);
  await away();
  await c.check("D2 stopped delete in the panel");
  const panel = await q(`document.querySelector('.activity')?.innerText ?? ""`);
  ok("the stopped delete is listed with how far it got", /Stopped: \d+ of 15 went to the Recycle Bin/.test(panel), panel.slice(0, 300));
  await c.clickText("header button", "Files:");
}

step = 'E';
// ---- E: too big for the Recycle Bin (the check's answer made up; the real one needs a huge library).
await c.intercept(async (cmd) =>
  cmd === "delete_check"
    ? { ok: true, body: { books: 3883, bytes: 926e9, read: 412, others: [], othersCount: 0, bin: { letter: "H:", capacity: 97431 * 1048576, used: 0, missing: null }, fits: false, typed: true, library: true, answers: true } }
    : null,
);
await q(`window.__aionRemoving.target = { library: ${manga}, title: "Manga", detail: "189 series, 3,883 books", what: "everything in it" }; 1`);
await wait(500);
await c.clickText(".way", "Delete it");
await wait(1200);
await away();
await c.check("E1 too big for the Recycle Bin");
ok("refused, Hide offered", /AionComics won't do that[\s\S]*Hide Manga/.test(await q(`document.querySelector('[aria-label="Delete Manga"]').innerText`)));
await c.key("Escape", "Escape", 27);
await c.key("Escape", "Escape", 27);
await c.send("Fetch.disable");

step = 'F';
// ---- F: the drive stops answering mid-job, then comes back.
const plan = await inv("plan_add", { paths: [win(`${DL}/extra/Saga 005.cbz`)], seriesId: sid("Saga"), collectionId: null, name: null, plan: null, regroup: null });
execSync(`cmd /c rmdir "${win(ROOT)}"`);
const fJob = await inv("queue_add", { plan: plan.id, choices: { clashes: {}, fixes: [], moveOriginals: false }, title: "1 to Saga" });
const paused = await settled(fJob, ["paused"]);
ok("paused for the drive", paused?.note === "drive");
await wait(1500);
await c.clickText("header button", "Files:");
await wait(800);
await c.check("F1 drive not answering");
await c.clickText("header button", "Files:");
execSync(`cmd /c mklink /J "${win(ROOT)}" "${win(ROOT)}-real"`);
const fdone = await settled(fJob);
ok("carried on by itself when it came back", fdone?.state === "done" && fdone.outcome.added === 1 && existsSync(`${ROOT}/DC/Saga/Saga 005.cbz`), JSON.stringify(fdone?.outcome));

step = 'G';
// ---- G: closed in the middle of copying a big book; the next start cleans up and asks.
const big = await inv("plan_add", { paths: [win(`${DL}/big/Saga 010.cbz`)], seriesId: sid("Saga"), collectionId: null, name: null, plan: null, regroup: null });
// Found beforehand: starting PowerShell can take longer than the copy.
const pids = execSync(`powershell -NoProfile -Command "Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq '${win(EXE)}' } | ForEach-Object { $_.Id }"`).toString().trim().split(/\s+/).map(Number).filter(Boolean);
const gJob = await inv("queue_add", { plan: big.id, choices: { clashes: {}, fixes: [], moveOriginals: false }, title: "1 to Saga" });
await until(() => existsSync(`${ROOT}/DC/Saga/Saga 010.cbz.aion-part`), 20000, 20);
for (const pid of pids) process.kill(pid);
await until(() => pids.every((pid) => { try { process.kill(pid, 0); return false; } catch { return true; } }), 10000, 50);
ok("killed with a half-copied file", existsSync(`${ROOT}/DC/Saga/Saga 010.cbz.aion-part`) && !existsSync(`${ROOT}/DC/Saga/Saga 010.cbz`));
c.ws.close();
// Its web view too: left running, it keeps the debug port, and the next connect would find its
// last page instead of the new window's.
execSync(`powershell -NoProfile -Command "Get-CimInstance Win32_Process -Filter \\"Name='msedgewebview2.exe'\\" | Where-Object { $_.CommandLine -and $_.CommandLine.Contains('${win(HOME)}') } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }"`);
for (let i = 0; i < 60; i++) { try { await fetch(`http://127.0.0.1:${PORT}/json`); } catch { break; } await wait(250); }
spawn(EXE, [], { detached: true, stdio: "ignore" }).unref();
c = await connect(S + "shots/ioshots2/");
await c.size(1400, 900);
await ready();
await until(() => q(`!!document.querySelector('[aria-label$="stopped"]')`), 20000);
await wait(800);
await away();
await c.check("G1 after closing mid-copy");
ok("half-copied file cleaned up", !existsSync(`${ROOT}/DC/Saga/Saga 010.cbz.aion-part`));
await c.clickText('[aria-label$="stopped"] .pill', "Do the other|Finish");
const gdone = await settled(gJob);
ok("finished after carrying on", gdone?.state === "done" && existsSync(`${ROOT}/DC/Saga/Saga 010.cbz`) && statSync(`${ROOT}/DC/Saga/Saga 010.cbz`).size === statSync(`${DL}/big/Saga 010.cbz`).size);

log(fails ? `${fails} FAILED` : "all passed", "· errors:", c.errors.length, c.errors.slice(0, 3));
await c.send("Emulation.clearDeviceMetricsOverride");
c.ws.close();
// The copy started again in G isn't the one the runner started: stop it too.
execSync(`powershell -NoProfile -Command "Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq '${win(EXE)}' } | Stop-Process -Force"`);
