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

[How Advanced Guided View finds panels and how it compares with five public models](docs/advanced-guided-view.md)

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
- **What to read next.** Home picks out series you own and haven't started, going by what you've read and rated.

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

AionComics **only reads that folder**, unless you ask for more: it copies in the comics you add, moves the books you tell it to move, and puts what you delete in the Recycle Bin. A file is never overwritten. (Sending your reading to YACReader is the one other thing it can write there, and that's off until you turn it on.) Its database (`library.db`), backups and cover thumbnails live in the app data and cache folders (`%APPDATA%\com.aion.comics`, `%LOCALAPPDATA%\com.aion.comics`).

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

While the drive with your comics is unplugged, Home turns its lights out and hangs up a closed sign, and opening a book shows the page you stopped on. Plug the drive back in and everything returns by itself.

A scan never empties the library: if the comics folder is missing or holds no comics, it changes nothing; if more than a third of the books vanish at once, they're kept until you reconnect and rescan.

</details>

<details>
<summary><b>How each series reads</b></summary>

A series reads left to right (most comics), right to left (manga) or top to bottom, scrolling (manhwa and webtoons). Set it from the series' ⋯ menu under *Reading direction*. On *Automatic*, long, narrow pages scroll top to bottom, and otherwise a library folder called Manga reads right to left. A library's ⋯ menu sets all of its series at once, and any added later; one series can still be told otherwise.

</details>

<details>
<summary><b>Getting around</b></summary>

- **The side panel** (Ctrl+B shows and hides it) is the way around the app: Home, the books you're partway through, the series added lately, Want to read, and every library opening into its series, with a filter over all of them. While it's hidden, the top bar has a Want to read button too. The top bar keeps back, search, your reading and Settings.
- **Home** fits the window, and only scrolls if you have more libraries than one row holds. It opens on the page you stopped on, over that book's cover printed in its own color, with who made it, the page you're on and how long the rest should take at your pace. Point at the names to see everyone. The other books you're reading are piled behind it: flip through them with the arrows under the book, ← and →, or the mouse wheel, and Enter resumes the one on top. Below are your libraries, each a fan of covers with its counts. If nothing was read in the last month, the books you most recently put down take the top spot.
- **Library pages** are one grid of series covers, each with a bar showing how much you've read. Filter by name, sort by A to Z, last read, added or your rating, and show only series with books still unread, only ones you've started and not finished, or only your top rated. The headline is spelled out in letters cut from the library's own covers.
- **Series pages** are a gallery of every volume or issue as a big cover (finished ones ticked). Click one and its details (story, credits, characters, Read or Resume) open in a bar along the bottom of the window; scroll over the bar or press More to see all of them. Click the book again or press Esc to close it. Double-click a cover to read it. Ctrl + the mouse wheel makes the covers bigger or smaller. A series split into formats (issues, collections, omnibus…) has a tab for each; drag the tabs to reorder them, and the series opens on the one in front. With details from Comic Vine, *Show missing* puts the issues you don't have in their place among your covers.
- **Creators, characters and teams** each have a page: click a name in a book's details to see everything in your library by that creator or with that character, one row per series.
- **Search** (Ctrl+K) covers series, books (by title or file name), creators, characters and teams, closest matches first, with the closest series shown large and where you are in it. Every result can be reached by scrolling; the arrow keys move around them and Enter opens one.
- **The keyboard** works everywhere: the arrow keys move between covers and Enter opens the one picked; on a series page ↑ ↓ go a row up or down. Alt+← or the mouse back button goes back.
- **Story arcs** are a beta feature, off until you turn them on in *Settings › Beta*. Each arc then gets a page with its books in reading order, across every series it runs through.
- Opening a book grows its cover (or the page on Home) into the reader, and closing shrinks it back. The window comes back the size and place you left it, or maximized, unless that screen has gone.

Right-click a book for read or unread, *Mark earlier ones as read*, Want to read, its format, *Edit details…*, *Find on Comic Vine…*, Show in Explorer, *Move to…* and *Remove…*. On a series page, *Pick* (or Ctrl+click or Shift+click) picks several books, to mark, match, move or remove together. Marking things read, or taking a book off Continue reading or Want to read, can be undone for a few seconds (the Undo bar, or Ctrl+Z). Books taken off Continue reading are listed under *Settings › Reading*, to put back.

</details>

<details>
<summary><b>Want to read</b></summary>

Put a series on your list with the bookmark button on its page, or from its ⋯ or right-click menu. A single book (an omnibus, an annual, one volume of a long series) goes on from its right-click menu with *Want to read this book*. The list has its own page, first under Library in the side panel, laid out like a library: sort it by when things went on or A to Z, and use + there to find and add series and books without leaving the page. Covers on library pages wear a ribbon while they're on the list.

Something stays on the list until you start it (a page read or a book marked read after you put it on) or until it's all read. Then it moves to Continue reading.

</details>

<details>
<summary><b>Your reading</b></summary>

The rising-line button in the top bar shows what your reading adds up to: pages read, your streak, pages per week, the series you've read most, your favorite creators and the books you've finished. It's recorded from the first sitting on; nothing is guessed for the time before.

</details>

<details>
<summary><b>Ratings</b></summary>

Give a book one to five stars on the card at the end of it, or press 1 to 5 while reading. The same number again takes the rating away. A series page shows the average of its books, and you can rate the series itself too.

Home's *From your shelves* suggests series you own and haven't started, by the people or about the characters in what you've read and rated, and says why. Put one on Want to read with +, or press × to stop suggesting it.

</details>

<details>
<summary><b>How formats fit together</b></summary>

Finishing a book, by reading to its last page or marking it read, also marks what it holds: the issues a collection says it collects, the chapters a manga volume lists, a smaller collection inside a bigger one. Finishing everything in a collection marks the collection. It goes by the book's description, and only when that's about this series ("Collects Superman #1-5" in Action Comics counts for nothing), so a book that doesn't say links to nothing. Marking a book unread changes only that book, and Undo takes back everything a mark changed. Books read before this came in stay as they were until one of them is finished again.

When the story runs across formats, a series gets an *In order* tab: its collections and then the issues or chapters that carry on past them, with annuals and specials placed by the date they came out (each is labeled "after #12"). At the end of a book in that order, the next one in it is offered. Annuals with no date stay at the end. A series named as a reading order ("019 Siege - Storming Asgard") is already in order and is left alone.

</details>

<details>
<summary><b>Adding comics</b></summary>

- **Drop comics on the window**, or on a series or library in the side panel. A box shows where each book will go, next to the ones that series already has, and nothing is copied until you press Add. New books dropped right on their series skip the box and go straight in.
- **Or use a + button.** There's one on series pages, library pages, beside each library on Home and beside an opened library in the side panel. The + beside "Library" in the side panel makes a new library.
- **Change where a book goes.** *Change* sends one book, or a whole group, to another series, a new series or another library.
- **Two files with the same name.** Skip the new one, keep both, or replace yours. Keeping both gives the new one another name. Replacing puts your old file in the Recycle Bin, and your place, rating and details move to the new one.
- **Books you already have.** AionComics says so instead of adding them again. If your copy is damaged, you can replace it with the new one, and your old file goes to the Recycle Bin.
- **Folders and bundles work too.** A folder brings every comic inside it, at any depth, and a folder of loose pages becomes one .cbz. A .zip, .rar or .7z holding several comics is unpacked, and each book is placed on its own.
- **Your originals stay where they were**, unless you tick *Move the originals to the Recycle Bin after*.
- **Or copy them in yourself.** AionComics watches the comics folder and adds new books a few seconds after files stop changing. *Settings › Library › Auto add comics* turns this off.
- **Open a comic from Explorer**: AionComics opens a comic it's started with (Open with → AionComics), in the window that's already open if it's running. The installer registers .cbz, .cbr and .cb7.

</details>

<details>
<summary><b>Moving and removing comics</b></summary>

*Move to…* on a book, or *Move to another library…* on a series, moves its files to another place in your comics folder. Your place and details go along, and it can be undone.

*Remove…* is on the same menus, and on a library's. **Hide it** leaves the files alone and keeps them out of the app until you put them back from *Settings › Library*. **Delete it** puts the book files in the Recycle Bin, with Undo. AionComics checks the bin first: if they don't fit without pushing out what's already there, or the drive has no Recycle Bin, it won't delete them. Other files in the folder stay.

*Settings › Library › Duplicates* lists books that may be in your library twice. Nothing there is deleted for you: each copy can be shown in Explorer, and a group that isn't really duplicates can be hidden.

</details>

<details>
<summary><b>The Files page</b></summary>

Files, at the bottom of the list in Settings, shows the drive your comics are on, its free space and its Recycle Bin, and what's being copied, moved or deleted right now. Work can be paused, canceled and undone, and if the app closes or the drive is unplugged partway, you can pick up where it stopped.

- **Missing books.** When a book's file disappears, its place, bookmarks and details are kept for 30 days. If the file turns up again, even in another folder, the book comes back with them.
- **File changes.** A list of every file AionComics added, moved or put in the Recycle Bin, with Undo for moves and deletes.

</details>

<details>
<summary><b>Details</b></summary>

A book's name and number come from its file and folders to start with. More details come from three places, and the later ones win:

1. **The file's own `ComicInfo.xml`** (written by ComicRack, ComicTagger, Mylar and most digital releases), read once per file in the background after each scan, and again only if the file changes. It fills in what the file and folder names don't say. *Settings › Book details* can turn this off.
2. **Comic Vine**, fetched by AionComics. On a series page, *Find on Comic Vine…* in the ⋯ menu searches for the series (best guess first, ranked by name, start year, issue count and publisher), proposes an issue for each book by number and year, and lets you correct any pair before saving. A single book can be matched on its own from its right-click menu. Credits, characters, teams and locations then fill in by themselves in the background. Comic Vine asks apps to stay under about 200 requests an hour per kind of request, so this is throttled (one request a second at most), cached on disk, and picks up again after a restart. Add your own free API key in *Settings › Book details*.
3. **Your own edits**: right-click any book → *Edit details…*. Edits always win; ↺ next to an edited field brings back the value underneath.

**Metron** fills only what's still blank on a comic matched on Comic Vine: missing credits, and alternate covers when Comic Vine lists none. Add your own free key in *Settings › Book details*.

All of this lives in AionComics' database, never in your files, and is reapplied after every scan.

</details>

<details>
<summary><b>YACReader</b></summary>

AionComics doesn't need YACReader and takes nothing from it. If you use both, it can keep YACReader up to date with your reading.

**Send my reading to YACReader** is in *Settings › Library* when your comics folder has a YACReader library in it, and is off until you turn it on. The page you're on and the books you finish or mark read or unread are then saved into YACReader's library too. Only those reading fields change, never YACReader's book details or folders. Changes wait while YACReader is open and go once it's closed. A book you opened in YACReader after changing it in AionComics is left alone. Before the first change, a copy of YACReader's database is saved to `yacreader-backup` in the AionComics data folder.

</details>

<details>
<summary><b>Reader</b></summary>

The toolbar fades away while you read. It has the page strip, fit, two pages, Guided View, bookmark and options, plus **More** for every tool (or right-click the page), each with its shortcut. Type a page number in the box at the bottom and press Enter to go there. **?** or **F1** shows every shortcut, and **Edit** there changes any of them (so does *Settings › Keyboard*).

| Key | Action |
|---|---|
| ← / → | Turn left / right (next is ← in manga) |
| Space, PgDn / PgUp, Backspace | Next / previous (Space scrolls a tall page first) |
| Home / End, G | First / last page, go to a page |
| Ctrl+← / Ctrl+→ | Previous / next book in the series |
| [ / ] | Previous / next chapter, in books that mark them |
| S | Page strip (thumbnails) |
| H / F / P / W | Fit height / width / page / full size |
| Shift+C | Continuous scroll (webtoons) |
| D / J | Double page / double page right to left (cover and wide pages stay single) |
| Shift+D | Shift the pairs by one page |
| L / R | Rotate left / right |
| Z | Magnifying glass (mouse wheel changes its strength) |
| + / − / Ctrl+0 | Zoom in / out / reset (Ctrl+wheel too; drag to pan) |
| Ctrl+M / M | Bookmark this page / show bookmarks |
| V | Guided View (the mouse wheel steps through the panels) |
| E | Edit the panels on this page |
| 1 to 5 | Rate the book |
| I | Keep the page number and clock showing |
| F11, Alt+Enter | Full screen |
| C | Options (brightness and contrast, background, page fit, Guided View speed and what shows around the panel) |
| O / Ctrl+O | Open a file / a folder of images from anywhere |
| Ctrl+S / Ctrl+E | Save this page / extract a range of pages (never into the comics folder) |
| Ctrl+Shift+F | Report a bug |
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

When a page comes out wrong, press **E** to fix it: drag boxes to move or resize them, drag on the art to add one, cut a panel in two (S), merge the picked ones (M), right-click or Delete to remove one, and use *Set reading order* to renumber. Your fixes are saved per page and always win over what was found; *Start over* goes back to the panels AionComics found.

With **Advanced Guided View** on, [Kilo 89](docs/advanced-guided-view.md) finds the panels on your PC. The Windows installer includes it. You can turn it on in *Settings › Guided View*. The [model terms](KILO89-LICENSE.txt) allow use within AionComics only.

Standard Guided View looks for panels in three passes.

1. **Gutters.** The gutter color is flood-filled in from the page edge, and each enclosed region is a panel. A splitting pass then cuts regions that are really several panels along straight or slanted gutters (ones with paper running between ruled borders, so hair or speed lines don't count). Slanted panels also get their real outline, and Guided View dims everything outside it, so a neighbor sharing a diagonal gutter stays dark.
2. **Lines.** When the art runs off the page's edges (no gutter around the panels to flood from), the page is cut along straight light or dark lines instead: white gutters, dark gutters, and the black rules modern pages butt panels against.
3. **Drawn frames.** When neither finds anything, panels are found by the borders drawn around them, which catches panels laid over each other and framed panels set over art that fills the page.

Panels are then put in reading order with an XY-cut: rows top to bottom, and left to right (right to left for manga) within each row. Results are cached per page in the database; bump `PANELS_VERSION` in `lib.rs` when the method changes.

</details>

<details>
<summary><b>Settings</b></summary>

- **Look**: dark, light or matching Windows; how much screens and covers move; the printed cover behind library names.
- **Reading**: page brightness and contrast, fit, double page (manga pairs right to left), scrolling, what's behind the page, the page number and clock, and books taken off Continue reading.
- **Guided View**: the key that turns it on, how it moves from panel to panel, what shows around the panel, tall panels, and Advanced Guided View, which replaces the old rule set with a model that finds the panels. It runs on your PC, and comes with the installer but not the portable copy.
- **Keyboard**: every reader shortcut, changeable.
- **Library**: the comics folder and how its folders are read, hidden books, watching for new comics, sending your reading to YACReader, duplicates, and *Library check*, which finds books that won't open.
- **Comic Vine**: your key, and reading the details stored in the files.
- **Updates**: your version, and whether new ones download by themselves. They install when you restart from there or the top bar. The portable copy tells you when one is out, and you download it.
- **Beta**: story arcs.
- **Help & feedback**: report a bug or something that bugs you, and read the replies.
- **Backups**: a copy of your library database, saved every 24 hours while AionComics runs. It includes reading progress, bookmarks, panel fixes, Comic Vine matches and your edits. Back up your comic files separately.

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
npm run build:trial    # the app alone, for trying a change: src-tauri/target/trial/AionComics.exe
npm run tauri build    # the app, and an installer at src-tauri/target/release/bundle/nsis
```

The trial build skips the slowest optimizing steps and only rebuilds what changed. It runs a little slower than the installed app, so don't use it to measure speed.

Builds from this repository use Standard Guided View. The Advanced Guided View model and the code that opens it are excluded from the repository.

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
  scan.rs       folder walk, issue and volume labels
  commands/     what the interface can ask for: library, reading, Comic Vine, file work, settings
  intake.rs     watching the comics folder, and copying in added comics
  files.rs      the one place that changes files in the comics folder
  jobs.rs       adding, moving and deleting, one job at a time
  missing.rs    books whose files have gone
  away.rs       noticing the comics drive going and coming back
  removal.rs    hiding and deleting books
  health.rs     the library check
  archive.rs    CBZ/CBR/CB7/EPUB page access, RAR extraction cache, thumbnails
  rarindex.rs   reading any page of a RAR directly
  pdf.rs        PDF pages, from Windows' own reader
  comicinfo.rs  details stored inside comic files
  cv.rs         Comic Vine search, matching and background fill-in
  cvextra.rs    Comic Vine extras, fetched when you look
  ratings.rs    stars, and suggestions from them
  chapters.rs   where each chapter of a book starts
  editions.rs   a book's format, what it holds, and the story order
  panels.rs     Guided View panel detection (gutters and lines)
  frames.rs     Guided View panel detection (drawn frames)
  panelmodel.rs Advanced Guided View: running the helper in src-tauri/panels-worker
  warm.rs       preparing pages and panels ahead of the reader
  stats.rs      reading sessions and what they add up to
  backup.rs     daily database backups and restoring them
  reports.rs    bug reports
  yacsync.rs    sending your reading back to YACReader (when turned on)
  window.rs     the window's size and place, for next time
src/lib/
  views/        Home, library, series, Want to read, people, stats, files, duplicates, library check, settings, welcome
  components/   side panel, top bar, search, covers, menus, Comic Vine matcher, details editor
  reader/       the reader: actions.ts (every tool and key), ctl.svelte.ts (state), page/scroll/guided views, overlays, panel editor
  flight.ts     cover-to-page transitions
```

</details>

## License

Copyright (C) 2026 TheGreatAion

The code is under the [GNU General Public License v3.0](LICENSE). You can use, change and share it. If you share a version of your own, its source code has to be available under the same license.

- **Name and logo.** The license doesn't cover them. A version of your own needs a different name and icon: see [Trademarks](TRADEMARKS.md).
- **Kilo 89.** The model and its weights have [separate terms](KILO89-LICENSE.txt). They and the code that opens the model come with the Windows installer and aren't under the GPL.
- **UnRAR and DirectML.** As an additional permission under section 7 of the GPL v3, you may combine AionComics with the UnRAR library and Microsoft DirectML, and share the result. Each keeps its own license.
- **Metron.** [Metron](https://metron.cloud) data is [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), adapted.

<br>

<a href="https://thegreataion.github.io/AionComics/"><img src="docs/images/the-end.webp" width="100%" alt="The end: a wide open eye with the hitch-hiker reflected in it"></a>

<sub>The page and the eye are from The Phantom Hitch-Hiker in Eerie no. 9 (Avon). Every comic shown here is in the public domain, from Wikimedia Commons.</sub>
