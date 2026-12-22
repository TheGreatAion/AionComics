<p align="center">
  <a href="https://thegreataion.github.io/AionComics/"><img src="docs/images/aioncomics.webp" width="100%" alt="AionComics, its letters cut from old comic covers, over a night scene with a car and a figure at the roadside"></a>
</p>

<p align="center">
  A comic and manga library for Windows that can read a page panel by panel,<br>
  and knows how your books fit together.
</p>

<p align="center">
  <b><a href="https://github.com/TheGreatAion/AionComics/releases/latest">Download for Windows</a></b> &nbsp;·&nbsp; <b><a href="https://thegreataion.github.io/AionComics/">Website</a></b> &nbsp;·&nbsp; <b><a href="#the-guide">Guide</a></b>
</p>

## It finds the panels itself

AionComics looks at the page, works out where each panel is and what order they go in, then takes you through them one at a time. It works on the files you already have, no special edition needed. If it gets one wrong, press **E** and fix the boxes on the page.

<img src="docs/images/guided-view.webp" width="100%" alt="A comic page with its six panels numbered, then the camera moving from one panel to the next">

## Every library makes its own title

The letters are cut from the covers of the books inside, so yours won't look like anyone else's.

<img src="docs/images/library.webp" width="100%" alt="A library called Horror, its name cut from comic covers, above a grid of series">

<p>
  <img src="docs/images/home.webp" width="49.6%" alt="Home, open on the page where you stopped, with the libraries below">
  <img src="docs/images/paper-theme.webp" width="49.6%" alt="A Science Fiction library in the light theme, called Paper">
</p>

Home opens on the page you left, with the others you're reading piled behind it. There's a dark theme and a light one.

## It knows how your books fit together

- **Collections and issues.** Finish a collection and the issues inside it are marked read too. Finish every issue and the collection is done.
- **What's missing.** Match a series with Comic Vine and the issues you don't have show up in their place among your covers.
- **Who made it.** Click a writer, an artist or a character to see everything of theirs you own.
- **What to read next.** Give books stars, and Home picks out series you own and haven't started by the people you rated highest.

<img src="docs/images/missing-issues.webp" width="100%" alt="A series with issues 5 and 6, and empty spaces marked Missing for 7 and 8">

## Your files, your call

Add a folder, or a ZIP full of books, and see where each one will go before anything is copied. If two files have the same name, you choose. If a file disappears, your place, rating and details are kept for 30 days and come back with it.

<p align="center">
  <img src="docs/images/adding.webp" width="76%" alt="The box shown before adding four books: where each one goes, and a question about a name that's already taken">
</p>

## The guide

Everything the app does, one topic at a time. Click to open.

<details>
<summary><b>First launch</b></summary>

On first launch, choose your comics folder, or start fresh with a new one. AionComics shows what it found there and how it read your folders, so you can correct that before you start.

AionComics **only reads that folder**, with exceptions you start yourself: comics and libraries you add are put there (under their own names; nothing is ever renamed, overwritten or moved; see *Adding comics*), and what you choose to delete goes to the Recycle Bin (see *Removing comics*). Its database (`library.db`), backups and cover thumbnails live in the app data and cache folders (`%APPDATA%\com.aion.comics`, `%LOCALAPPDATA%\com.aion.comics`).

</details>

<details>
<summary><b>File types</b></summary>

.cbz, .cbr and .cb7 comics (and .zip, .rar and .7z holding pages), .pdf, drawn by Windows' built-in reader, and .epub, read as its pictures in the order its contents give, so an EPUB novel shows only its illustrations. Archives are recognized by what's inside them, not their extension, so a mislabeled CBZ or CBR still opens. A .zip, .rar or .7z holding several comics is unpacked when added.

</details>

<details>
<summary><b>How your folders are read</b></summary>

New libraries use automatic folder detection. If you already have a library, open **Settings › Library › Review folders** to preview the changes. Your current layout stays in use until you choose **Apply**. AionComics saves a database backup before applying and leaves your files in place.

- `Marvel / Spider-Man / 001.cbz` puts Spider-Man in the Marvel library. `Spider-Man / 001.cbz` and loose books such as `Spider-Man 001.cbz` can also sit directly in your comics folder.
- `DC / Batman / Batman (2011) / Issues / 001.cbz` keeps the 2011 and 2016 runs separate. Choose **Batman** in the group filter on the DC page to see both.
- `Manga / Completed / Berserk / Vol 01 / Chapter 001.cbz` puts Berserk in Manga, under the Completed group. Volume folders keep chapters in order.
- `Saga / Issues` and `Saga / Annuals` appear as sections of one series.
- `One Piece / Chapter 001 / 001.jpg` opens as a book directly from its folder. Pages are sorted by number. A folder with no subfolders or comic files qualifies if it has a numbered image or at least three images. JPG, PNG, WebP and GIF are supported. A cover beside your books stays out of the library.
- An empty top-level folder is a library waiting for its first series.

**Review folders** is also available during setup. Search for a folder or review suggestions. A library appears in the side panel, a group lets you filter a library, a series holds books, and a section divides a series. Choose **Ignore** to leave a branch out of the library, or **Automatic** to remove a choice. AionComics remembers these choices for future scans. Returning an ignored book at the same path restores its reading position. The preview flags series splits and merges. Check series ratings and settings after either change.

Moving or renaming a book or folder in Explorer keeps its place and details, when there's exactly one book it could be: the same name and size, or for a big file the same size and date.

A scan never empties the library: if the comics folder is missing (a disconnected drive) or holds no comics, it changes nothing and says so in the top bar; if more than a third of the books vanish at once, they're kept until you reconnect and rescan.

</details>

<details>
<summary><b>How each series reads</b></summary>

A series is a Comic (left to right), a Manga (right to left) or a Webtoon (scrolling top to bottom), set from its page's ⋯ menu under *Read as*. Left to *Work it out*: YACReader's mark for a book counts first, then long, narrow pages make it a webtoon, then a library folder called Manga makes it manga. A library's ⋯ menu sets all of its series at once, and any added later; one series can still be told otherwise.

</details>

<details>
<summary><b>Getting around</b></summary>

- **The side panel** (Ctrl+B shows and hides it) is the way around the app: Home, the books you're partway through, the series added lately, Want to read, and every library opening into its series, with a filter over all of them. While it's hidden, the top bar has a Want to read button too. The top bar keeps back, search, your reading and Settings.
- **Home** fits the window, and only scrolls if you have more libraries than one row holds. It opens on the page you stopped on, over that book's cover printed in its own color, with the writer, the page you're on, how far through you are and how long the rest should take at your pace. The other books you're reading are piled behind it: flip through them with the arrows under the book, ← and →, or the mouse wheel, and Enter resumes the one on top. Below are your libraries, each a fan of covers with its counts. If nothing was read in the last month, the books you most recently put down take the top spot.
- **Library pages** are one grid of series covers, each with a bar showing how much you've read. Filter by name, sort by A to Z, recently read or recently added, and show only series with books still unread, or only ones you've started and not finished. The headline is spelled out in letters cut from the library's own covers.
- **Series pages** are a gallery of every volume or issue as a big cover (finished ones ticked). Click one and its details (story, credits, characters, Read or Resume) open under its row; click it again or press Esc to close them. Double-click a cover to read it. Ctrl + the mouse wheel makes the covers bigger or smaller. A series split into formats (issues, collections, omnibus…) has a tab for each; drag the tabs to reorder them, and the series opens on the one in front. A round button shows only what's still unread.
- **Creators, characters, teams and story arcs** each have a page: click a name in a book's details to see everything in your library by that creator or with that character, one row per series.
- **Search** (Ctrl+K) covers series, books (by title or file name), creators, characters and teams, and story arcs, closest matches first, with the closest series shown large and where you are in it. Every result can be reached by scrolling; the arrow keys move around them and Enter opens one.
- **The keyboard** works everywhere: the arrow keys move between covers and Enter opens the one picked; on a series page ↑ ↓ go a row up or down. Alt+← or the mouse back button goes back.
- Opening a book grows its cover (or the page on Home) into the reader, and closing shrinks it back. The window comes back the size and place you left it, or maximized, unless that screen has gone.

Right-click a book for read or unread, *Mark earlier ones as read*, Want to read, its format, *Edit details…*, *Find on Comic Vine…*, Show in Explorer and *Remove…*. On a series page, Ctrl+click or Shift+click picks several books, and right-clicking one of them changes them all. Marking things read, or taking a book off Continue reading or Want to read, can be undone for a few seconds (the Undo bar, or Ctrl+Z). Books taken off Continue reading are listed under *Settings › Reading*, to put back.

</details>

<details>
<summary><b>Want to read</b></summary>

Put a series on your list with the bookmark button on its page, or from its ⋯ or right-click menu. A single book (an omnibus, an annual, one volume of a long series) goes on from its right-click menu with *Want to read this book*. The list has its own page, first under Library in the side panel, laid out like a library: sort it by when things went on or A to Z, and use + there to find and add series and books without leaving the page. Covers on library pages wear a ribbon while they're on the list.

Something stays on the list until you start it (a page read or a book marked read after you put it on) or until it's all read. Then it moves to Continue reading.

</details>

<details>
<summary><b>Your reading</b></summary>

The rising-line button in the top bar shows what your reading adds up to: pages read, your streak, pages per week, the series you've read most and the books you've finished. It's recorded from the first sitting on; nothing is guessed for the time before.

</details>

<details>
<summary><b>How formats fit together</b></summary>

Finishing a book, by reading to its last page or marking it read, also marks what it holds: the issues a collection says it collects, the chapters a manga volume lists, a smaller collection inside a bigger one. Finishing everything in a collection marks the collection. It goes by the book's description, and only when that's about this series ("Collects Superman #1-5" in Action Comics counts for nothing), so a book that doesn't say links to nothing. Marking a book unread changes only that book, and Undo takes back everything a mark changed. Books read before this came in stay as they were until one of them is finished again.

When the story runs across formats, a series gets an *In order* tab: its collections and then the issues or chapters that carry on past them, with annuals and specials placed by the date they came out (each is labeled "after #12"). At the end of a book in that order, the next one in it is offered. Annuals with no date stay at the end. A series named as a reading order ("019 Siege - Storming Asgard") is already in order and is left alone.

</details>

<details>
<summary><b>Adding comics</b></summary>

- **New library.** The + beside "Library" in the side panel makes a folder at the top of the comics folder.
- **Drop comic files on the window.** On a series page they're copied into that series' folder. On a library page each goes into the series of the same name ("Absolute Batman 018.cbz" → `DC/Absolute Batman`), or a new folder named after it. Elsewhere, files go to a series of the same name, if there is one. While you drag, the window shows where each file will go; nothing is copied until you let go. Files keep their own names: AionComics never renames, overwrites, moves or deletes anything in the folder (what a book is called in the app comes from its details). A file that's already there is skipped, and so is one whose name is taken by a different file.
- **Or drop them on the side panel.** Let go over a series there to add to it, or over a library to sort them into its series as on the library's page. Holding over a folded library opens it.
- **Folders and bundles work too.** A dropped folder brings every comic inside it (at any depth); books named only by number ("v01.cbz") go to the series the folder is named after. A folder of loose pages becomes one .cbz named after the folder. A .zip or .rar holding several comic files is unpacked, and those books are placed as if dropped one by one; a .zip that's a book itself is copied as it is. The originals are left where they were. A note at the bottom shows how far a big copy has got.
- **Or use a + button.** There's one on each series page (add books to it), on each library's page, beside each library on Home and beside an opened library in the side panel (add a series). Choose comic files or a folder; a box then shows where they'll go, and nothing is copied until you press Add. Adding a series asks for its name, and everything chosen goes into that one series. Comics chosen from several places, or that look like several series, can be kept apart.
- **Or copy them in yourself.** AionComics watches the comics folder and adds new books (and drops removed ones) a few seconds after files stop changing. *Settings › Library › Watch for new comics* turns this off.
- **Open a comic from Explorer**: AionComics opens a comic it's started with (Open with → AionComics), in the window that's already open if it's running. The installer registers .cbz, .cbr and .cb7.

</details>

<details>
<summary><b>Removing comics</b></summary>

*Remove…* is on a book's right-click menu, a series' ⋯ menu, and a library's ⋯ or right-click menu. **Hide it** leaves the files alone and keeps them out of the app, until you put them back from *Settings › Library*, reading position included. **Delete it**, after asking again, moves the file or folder to the Recycle Bin and forgets the book's details and bookmarks. Nothing outside the comics folder, nor the folder itself, can be deleted.

*Settings › Library › Duplicates* lists books that may be in your library twice. AionComics deletes nothing there: each copy can be shown in Explorer to deal with yourself, and a group that isn't really duplicates can be hidden.

</details>

<details>
<summary><b>Details</b></summary>

A book's details come in layers, each on top of the one before:

1. **The file's own `ComicInfo.xml`** (written by ComicRack, ComicTagger, Mylar and most digital releases), read once per file in the background after each scan, and again only if the file changes. It fills whatever the YACReader import leaves empty. *Settings › Details* can turn this off.
2. **YACReader's database**, imported read-only on every scan: titles, numbers, dates, writer, artists, letterer, cover artist, publisher, synopsis, characters, teams, locations, story arc, genre.
3. **Comic Vine**, fetched by AionComics. On a series page, *Find on Comic Vine…* in the ⋯ menu searches for the series (best guess first, ranked by name, start year, issue count and publisher), proposes an issue for each book by number and year, and lets you correct any pair before saving. A single book can be matched on its own from its right-click menu. Credits, characters, teams, locations and story arcs then fill in by themselves in the background. Comic Vine asks apps to stay under about 200 requests an hour per kind of request, so this is throttled (one request a second at most), cached on disk, and picks up again after a restart. Add your own free API key in *Settings › Details*.
4. **Your own edits**: right-click any book → *Edit details…*. Edits always win; ↺ next to an edited field brings back the value underneath.

All of this lives in AionComics' database, never in your files, and is reapplied after every scan.

</details>

<details>
<summary><b>YACReader</b></summary>

If `<comics folder>/.yacreaderlibrary/library.ydb` exists, AionComics reads it on every scan. It imports Comic Vine details, page counts, YACReader's cover cache, reading progress whenever YACReader's copy is newer, and how each book reads: a book YACReader marks as left-to-right manga or a webtoon reads left to right, and a webtoon opens scrolling.

**Send my reading to YACReader** (*Settings › Library*, off until you turn it on) works the other way: the page you're on and the books you finish or mark read or unread are saved into YACReader's library too, so the two apps agree. It's the one thing AionComics writes in the comics folder besides comics you add, and it changes only those reading fields, never YACReader's book details or folders. Changes wait while YACReader is open and go once it's closed (and when AionComics closes). A book you opened in YACReader after changing it in AionComics keeps YACReader's reading. Before the first change, a copy of YACReader's database is saved to `yacreader-backup` in the AionComics data folder.

</details>

<details>
<summary><b>Reader</b></summary>

The toolbar fades away while you read. It has the page strip, fit, double page, Guided View, bookmark and options, plus **⋯** for every tool (or right-click the page), each with its shortcut. Type a page number in the box at the bottom and press Enter to go there. **?** or **F1** shows every shortcut, and **Edit** there changes any of them (so does *Settings › Keyboard*).

| Key | Action |
|---|---|
| ← / → | Turn left / right (next is ← in manga) |
| Space, PgDn / PgUp, Backspace | Next / previous (Space scrolls a tall page first) |
| Home / End, G | First / last page, go to a page |
| Ctrl+← / Ctrl+→ | Previous / next book in the series |
| S | Page strip (thumbnails) |
| H / F / P / W | Fit height / width / page / full size |
| Shift+C | Continuous scroll (webtoons) |
| D / J | Double page / double page right to left (cover and wide pages stay single) |
| L / R | Rotate left / right |
| Z | Magnifying glass (mouse wheel changes its strength) |
| + / − / Ctrl+0 | Zoom in / out / reset (Ctrl+wheel too; drag to pan) |
| Ctrl+M / M | Bookmark this page / show bookmarks |
| V | Guided View (the mouse wheel steps through the panels) |
| E | Edit the panels on this page |
| I | Keep the page number and clock showing |
| F11, Alt+Enter | Full screen |
| C | Options (brightness and contrast, background, page fit, Guided View speed and what shows around the panel) |
| O / Ctrl+O | Open a file / a folder of images from anywhere |
| Ctrl+S / Ctrl+E | Save this page / extract a range of pages (never into the comics folder) |
| Esc | Back to library |

The reader remembers your fit, scrolling and double page: change them in a book and every book opens that way until you change them again (*Settings › Reading* shows and sets the same choices). Guided View is remembered separately for manga and comics. Webtoons always open scrolling, and scrolling one doesn't set other books scrolling. At the end of a book the next one in the series is offered; at the end of a series, the top book of your Continue reading pile.

Clicking the left or right third of the screen turns pages; clicking the middle shows the controls. Pages near the one you're on are prepared in the background, so turning and jumping don't wait. Books opened from outside the library keep no progress, bookmarks or panel edits.

A book that won't open says why in plain words (the drive isn't connected, the file has gone, or it's damaged), and offers the next book, another try, the file in Explorer, or the way back.

</details>

<details>
<summary><b>Guided View</b></summary>

Guided View steps through a page one panel at a time.

- **V** turns it on; arrows, Space and clicks step panel by panel. *Settings › Guided View* (or **C** in the reader) chooses whether each new page starts whole or goes straight to its first panel, whether tall panels are read top to bottom closer up, and whether the art around the panel is dimmed, darkened or hidden.
- **Double-click a panel** to go straight to it (from page view too, which turns Guided View on); double-click it again for the whole page. Because of this, a click to turn waits a fifth of a second to see whether a second click follows; the keyboard doesn't wait.
- **Drag** to pan and **scroll** to zoom when a panel is framed badly; the next step glides back to the panels.
- Covers, title pages and full-page art are shown whole. On a page where no panels were found, the bottom bar says so.

When a page comes out wrong, press **E** to fix it: drag boxes to move or resize them, drag on the art to add one, right-click or Delete to remove one, and use *Reading order* to renumber. Your fixes are saved per page and always win over what was found; *Reset to detected* drops them.

How panels are found (`src-tauri/src/panels.rs`, `frames.rs`), in three passes:

1. **Gutters.** The gutter color is flood-filled in from the page edge, and each enclosed region is a panel. A splitting pass then cuts regions that are really several panels along straight or slanted gutters (ones with paper running between ruled borders, so hair or speed lines don't count). Slanted panels also get their real outline, and Guided View dims everything outside it, so a neighbor sharing a diagonal gutter stays dark.
2. **Lines.** When the art runs off the page's edges (no gutter around the panels to flood from), the page is cut along straight light or dark lines instead: white gutters, dark gutters, and the black rules modern pages butt panels against.
3. **Drawn frames.** When neither finds anything, panels are found by the borders drawn around them, which catches panels laid over each other and framed panels set over art that fills the page.

Panels are then put in reading order with an XY-cut: rows top to bottom, and left to right (right to left for manga) within each row. Results are cached per page in the database; bump `PANELS_VERSION` in `lib.rs` when the method changes.

</details>

<details>
<summary><b>Settings</b></summary>

- **Look**: dark, light or matching Windows; how much screens and covers move; the printed cover behind library names.
- **Reading**: page brightness and contrast, fit, two pages side by side, manga pairs right to left, scrolling, what's behind the page, the page number and clock, and books taken off Continue reading.
- **Guided View**: start books in it, how it moves from panel to panel, what shows around the panel, tall panels.
- **Keyboard**: every reader shortcut, changeable.
- **Library**: the comics folder and how its folders are read, hidden books, watching for new comics, sending your reading to YACReader, and duplicates.
- **Details**: your Comic Vine key, and reading the details stored in the files.
- **Storage**: the page previews kept so books open instantly, and whether to keep them for books you haven't opened.
- **Backups** saves a copy of your library database every 24 hours while AionComics runs. It includes reading progress, bookmarks, panel fixes, Comic Vine matches and your edits. Back up your comic files separately.

### Backing up and restoring

In **Settings › Backups**, use **Back up now** to save a copy at any time. The timeline shows when each copy was made and why. You can name a backup or pin it to keep it until you unpin it. Older backups made before this feature may have fewer details.

- **Smart retention** keeps the seven most recent copies, one per day for seven days with backups, then four weekly and six monthly copies. You can also keep a fixed number of copies (7, 10 or 30). Pinned backups are extra.
- **Second copy** creates a folder on another drive and starts with a fresh backup. Local backups continue if the drive is disconnected. AionComics retries hourly and copies retained backups made since you enabled it. Turning this off leaves existing copies in place.
- **Export** next to a date saves a standalone `.db` file outside automatic cleanup. Local backups, second copies and these exports are unencrypted. Keep them in a private folder.
- **Export library** creates a compressed `.aionbackup` file with the current database, folder rules, shortcuts, appearance and reader preferences. You can include cached covers and prints and set a password. Keep the password somewhere safe. It can't be recovered. The archive excludes comics, device credentials, your Comic Vine key and file job history.

Choose **Review** next to a date or **Choose backup** to open a trusted file. AionComics verifies the copy and compares it with your library. Restore everything or choose categories. Selective restore matches books by relative path and checks size when available. Series match by their folder path. Selected categories replace the matching data, so a bookmark missing from the backup will be removed. Unmatched books stay in your library. AionComics saves a safety copy before restarting. Restore that copy to undo the change.

On another PC, copy your comics separately, keeping their folder structure. Choose **Restore from a backup** on the welcome screen and use **Reconnect folder** to point to the new location before restoring the entire library. Enter your Comic Vine key again on the new PC.

If AionComics can't open the database at startup, the recovery screen lets you find the latest verified local backup, review an older copy or choose a file. It saves the damaged database and its journals in a separate folder under the app data folder before replacement.

</details>

<details>
<summary><b>Interface</b></summary>

The art is the interface: monochrome, no accent color, so the covers and pages bring all the color. Text is set in Geist; big titles and caption boxes are in Bebas Neue; Geist Mono is kept for real codes like keys, file paths and web addresses. All three are bundled, so nothing loads from the internet. Covers keep their real proportions.

</details>

## Building it

Built with Tauri 2 (Rust core), SvelteKit 5 and SQLite.

```sh
npm install
npm run tauri dev      # development
npm run tauri build    # the app, and an installer at src-tauri/target/release/bundle/nsis
```

<details>
<summary><b>Tests</b></summary>

```sh
cd src-tauri
cargo test --lib                                   # unit tests
AION_TEST_ROOT='H:\Comics' cargo test --lib -- --ignored --nocapture
```

Before a release, `node scripts/check-libraries.mjs` (from the project folder) checks every outside library the app is built with against OSV's list of known security problems. It fails if one turns up.

The ignored tests run against a real library. They scan it into a temporary database, read CBZ and CBR pages, and write panel-detection overlays to `%TEMP%\aion-panels`. Setting `AION_TEST_HOME` to an empty folder keeps all of the app's data there, for trying a fresh start without touching your own.

</details>

<details>
<summary><b>Layout</b></summary>

```
src-tauri/src/
  lib.rs        commands, aion:// image protocol, app setup
  db.rs         schema and queries
  scan.rs       folder walk, YACReader import, issue and volume labels
  intake.rs     watching the comics folder, and copying in added comics
  removal.rs    hiding and deleting books
  archive.rs    CBZ/CBR/CB7/EPUB page access, RAR extraction cache, thumbnails
  rarindex.rs   reading any page of a RAR directly
  pdf.rs        PDF pages, from Windows' own reader
  comicinfo.rs  details stored inside comic files
  cv.rs         Comic Vine search, matching and background fill-in
  editions.rs   a book's format, what it holds, and the story order
  panels.rs     Guided View panel detection (gutters and lines)
  frames.rs     Guided View panel detection (drawn frames)
  warm.rs       preparing pages and panels ahead of the reader
  stats.rs      reading sessions and what they add up to
  backup.rs     daily database backups and restoring them
  yacsync.rs    sending your reading back to YACReader (when turned on)
  window.rs     the window's size and place, for next time
src/lib/
  views/        Home, library, series, Want to read, people, stats, duplicates, settings, welcome
  components/   side panel, top bar, search, covers, menus, Comic Vine matcher, details editor
  reader/       the reader: actions.ts (every tool and key), ctl.svelte.ts (state), page/scroll/guided views, overlays, panel editor
  flight.ts     cover-to-page transitions
design/         HTML mockups
```

</details>

<br>

<a href="https://thegreataion.github.io/AionComics/"><img src="docs/images/the-end.webp" width="100%" alt="The end: a wide open eye with the hitch-hiker reflected in it"></a>

<sub>The page and the eye are from The Phantom Hitch-Hiker in Eerie no. 9 (Avon). Every comic shown here is in the public domain, from Wikimedia Commons.</sub>
