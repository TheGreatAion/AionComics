# End-to-end tests

These drive a real build of AionComics through adding, deleting, moving and matching comics, the way you would, and check what happens to the files.

Each test starts a **test copy** of the app with its own data folder and a scratch comics folder made for it. Your library and your own AionComics data are never touched, and nothing is sent to Comic Vine.

## Running them

From the project folder, after a release build:

```powershell
.\tests\e2e\run.ps1
```

Some of them, or another build:

```powershell
.\tests\e2e\run.ps1 -Test adding,archives
.\tests\e2e\run.ps1 -Exe path\to\AionComics.exe
```

Four tests run at once, each with its own copy of the app, comics folder and debug port. `notice`, `motion` and `drive` check things at set moments, and `sharing` opens a menu of Windows' own, so they run by themselves at the end. `-Lanes 1` runs everything one at a time, and `-Lanes 2` is easier on a smaller PC.

The tests start the app about 20 times and make a lot of small files, so a slow drive holds them up. `-Work` (or `AION_E2E_DIR`) puts the work folder on a faster one.

While working on a change, `npm run build:trial` and `-Exe src-tauri\target\trial\AionComics.exe` save most of the wait for a release build.

It prints each test's checks as it ends, then a summary, and exits with an error if any failed or stopped before its end. Screenshots of each step go to `aion-e2e\shots` in your temp folder (or the folder in `AION_E2E_DIR`).

Needs Node and Python. The archives and Comic Vine tests also need WinRAR (to make `.rar` test files) and Rust (to build the small tool that makes `.7z` test files); without WinRAR they're skipped.

## The tests

| Test | What it checks |
| --- | --- |
| `welcome` | Setting up for the first time: dropping a folder in, setting which way a library and one series read, going back a step, each setting being kept, a key that's turned down or taken, and a fresh start |
| `folders` | Reading loose pages, previewing and applying a per-folder rule, and filtering by group |
| `adding` | The review before adding (name clashes, names Windows won't take, already there), adding, Change to another series, deleting with Undo, the Files page (drive, missing books, file log) reached from Settings, Move to, the Recycle Bin size check, a drive that stops answering, closing in the middle of a copy |
| `archives` | Adding `.rar`, solid `.rar`, `.7z`, archives of page folders and a single `.cbr`; every book opens with all its pages |
| `two-windows` | Two windows on one library: one waits while the other copies, and both show the result |
| `home-library` | Books for a new series dropped on Home ask which library they go in |
| `back` | Back is on every page but Home, goes one page at a time and always ends at Home |
| `drop` | A second drop while the review is open joins it |
| `comicvine` | After adding: "Add a key" without a Comic Vine key, "Find on Comic Vine" per series with one |
| `matcher` | The matcher's last step, for one book and for a whole series |
| `details` | Comic Vine details arriving: an opened book's credits come first, covers that fail are asked for again and don't wait for first appearances, they stay up while other books' details come in, the bar the details are in (unfolding, Esc, Tab), and a character's page fills in as its answers come |
| `sharing` | Closing the window while another device can read: the note the first time, the icon by the clock and its menu, and staying awake |
| `sharing-quit` | Closing for good: when sharing is off, and from the note |
| `drive` | The comics drive going and coming back (a made-up drive letter): the closed sign on Home and other pages, a book held on its page until the drive returns, and starting without the drive |
| `picking` | Picking books on a series page with the mouse alone (Pick books, clicking covers, the circle on a hovered cover) and the trash button going straight to the Recycle Bin check |
| `a11y` | Every screen in the dark theme: names for buttons, fields and pictures, nothing that needs a mouse, text that stands out, seeing where Tab is, and nothing off the side at 200% |
| `a11y-light` | Text that stands out in the light theme on every screen, and the keyboard in search, boxes, the menu and the reader |
| `motion` | Libraries and series opening from their panel or cover and closing back onto it, covers closing up after a filter, dropping in when added, the check stamped on, the next book stepping forward; nothing left behind after any of them, and none with animations off |
| `versions` | New versions of books you have (another name, the same number): paired on the review, and replacing carries your place, rating, read mark, bookmark and Want to read over to the new file |
| `reading` | Continue reading on Home: the name, who made it, the page and its marks for the book on top, and all of it fitting from a phone to a 1440p window; and books got ready before they are opened |

## How they work

`run.ps1` makes the scratch files with `fixtures/library.py` (and `fixtures/archives.py`), copies the build to `AionComics-e2e.exe` in the work folder, starts it with `AION_TEST_HOME` (its own data folder) and a debug port (`AION_E2E_PORT`), and runs the test script, which talks to it through `cdp.mjs`. A test copy also lets scripts reach a few things directly (`window.__aionFiles`, `window.__aionNav`), so they can open the review or the matcher without a file dialog.

Comic Vine's answers are made up by answering the app's own calls at the network level (`intercept` in `cdp.mjs`). Wrapping `window.__TAURI_INTERNALS__.invoke` in the page does not catch the app's calls, so it can't be used to block anything.
