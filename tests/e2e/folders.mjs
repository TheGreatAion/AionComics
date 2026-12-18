// A scratch library of loose pages. Exercise the same preview and apply
// commands as a desktop user, then reopen the book through the reader.
import assert from "node:assert/strict";
import { mkdirSync, writeFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { connect, wait } from "./cdp.mjs";
import { HOME, WORK, mine } from "./env.mjs";

const c = await connect(WORK + "shots/folders/", Number(process.env.AION_FOLDER_TEST_PORT) || 9333);
const inv = (name, args = {}) => c.ev("window.__TAURI_INTERNALS__.invoke(" + JSON.stringify(name) + "," + JSON.stringify(args) + ")");
async function until(test) {
  for (let i = 0; i < 150; ++i) {
    if (await test() === true) return;
    await wait(200);
  }
  throw Error("Timed out waiting for " + test + "\n" + await c.ev("document.body.innerText.slice(-900)"));
}
await until(() => c.ev("!!(window.__TAURI_INTERNALS__ && document.querySelector('main, .welcome'))"));
await until(async () => mine((await inv("get_settings")).dataDir) === true);
const root = join(HOME, "Comics");
const page = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=", "base64");
for (const book of ["Completed/Berserk/Chapter 001", "Ongoing/One Piece/Chapter 010", "Ongoing/Bleach/Chapter 002"]) {
  const dir = join(root, "Manga", book);
  mkdirSync(dir, { recursive: true });
  for (const n of [1, 2, 10]) writeFileSync(join(dir, n + ".png"), page);
}
await inv("set_library_root", { path: root });
await until(async () => (await inv("get_settings")).lastScan?.comics === 3);
const manga = (await inv("nav")).collections.find((l) => l.name === "Manga");
const library = () => inv("collection", { id: manga.id });
assert.equal((await library()).series.length, 3);
const path = join(root, "Manga/Completed/Berserk/Chapter 001");
const id = await inv("open_path", { path });
assert(id > 0);
const info = await inv("open_comic", { id });
assert.equal(info.pageCount, 3);
assert.equal(info.external, false);
assert.equal(info.rtl, true);
console.log("  ok   page folders are library books");
await c.ev("location.reload()");
await wait(1200);
await until(() => c.ev("!!window.__aionNav"));
await c.ev("window.__aionNav.nav.go({name:'settings'}); 1");
await until(() => c.ev("!!document.querySelector('nav[aria-label=Settings]')"));
await c.clickText("nav button", "^Library$");
await c.clickText("section.shown button", "^Review folders$");
await until(() => c.ev("!!document.querySelector('.branch select')"));
await c.check("Folder preview");
assert(await c.ev("(() => {const b = document.querySelector('[role=dialog]').getBoundingClientRect(); return !!document.elementFromPoint(b.x+12, b.y+24)?.closest('[role=dialog]')})()") === true);
const change = "document.querySelector('[aria-label=\"Read Manga/Ongoing as\"]')";
await c.ev("const folder = " + change + "; folder.value='series'; folder.dispatchEvent(new Event('change', { bubbles: true })); 1");
await until(() => c.ev("!!document.querySelector('.summary details') && !document.querySelector('[role=dialog] .foot .btn').disabled"));
assert.equal((await library()).series.length, 3);
await c.clickText("[role=dialog] button", "^Apply$");
await until(async () => (await library()).series.length === 2);
await until(() => c.ev("!document.querySelector('.branch')"));
assert.equal((await inv("preview_folders", { layout: "auto" })).rules["Manga/Ongoing"], "series");
assert.equal(await inv("open_path", { path }), id);
assert.deepEqual(readdirSync(path).sort(), ["1.png", "10.png", "2.png"]);
console.log("  ok   preview leaves the library alone, applying saves the rule and keeps the book");
await c.ev("window.__aionNav.nav.go({name:'collection',id:" + manga.id + "}); 1");
await until(() => c.ev("!!document.querySelector('.group-filter select')"));
await c.ev("const group = document.querySelector('.group-filter select'); group.value='Completed'; group.dispatchEvent(new Event('change', { bubbles: true })); 1");
await until(() => c.ev("document.querySelector('.group-filter').innerText.includes('1 series')"));
console.log("  ok   filter a library by group");
console.log("all passed");
process.exit(0);
