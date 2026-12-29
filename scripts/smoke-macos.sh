#!/bin/bash
# Starts a built AionComics.app on a Mac with a folder of its own for its data, hands it a comic and
# a PDF the way Finder does, and checks that its window shows and that it stays open. Pictures of the
# screen and of the window are kept.
#   bash scripts/smoke-macos.sh <AionComics.app> <work folder>
set -euo pipefail
app=$(cd "$1" && pwd)
mkdir -p "$2"
work=$(cd "$2" && pwd)
mkdir -p "$work/comics" "$work/pages"
pid=
trap 'kill $pid 2>/dev/null || true' EXIT

# Books drawn from the icons every Mac has: a different one on each cover, so a picture of the window
# says which book is open.
icons=()
while read -r f; do icons+=("$f"); done < <(find /System/Library/CoreServices/CoreTypes.bundle/Contents/Resources -name '*.icns' -size +200k | sort)
page() { sips -s format jpeg -z 1200 800 "${icons[$1]}" --out "$2" >/dev/null; }
book() {
  local n
  mkdir -p "$work/pages/$1" "$(dirname "$2")"
  for n in 0 1 2; do page $(($1 + n)) "$work/pages/$1/page$n.jpg"; done
  (cd "$work/pages/$1" && zip -q "$2" ./*.jpg)
}
book 0 "$work/comics/Test 001.cbz"
page 5 "$work/pages/pdf.jpg"
sips -s format pdf "$work/pages/pdf.jpg" --out "$work/comics/Test 002.pdf" >/dev/null
for n in 1 2 3; do
  book $((6 + n)) "$work/library/Indie/Harbor/Harbor 00$n.cbz"
  book $((9 + n)) "$work/library/Manga/Lantern/Lantern v0$n.cbz"
done
cp "$work/comics/Test 002.pdf" "$work/library/Indie/Harbor/Harbor 004.pdf"

# Its windows, as macOS lists them.
cat >"$work/windows.swift" <<'SWIFT'
import AppKit
let pid = Int(CommandLine.arguments[1])!
print("screen \(NSScreen.main!.frame), free \(NSScreen.main!.visibleFrame), scale \(NSScreen.main!.backingScaleFactor)")
let all = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as! [[String: Any]]
for w in all where w["kCGWindowOwnerPID"] as? Int == pid {
    let b = w["kCGWindowBounds"] as! [String: Any]
    print("window \(w["kCGWindowNumber"]!) onscreen=\(w["kCGWindowIsOnscreen"] as? Bool ?? false) layer=\(w["kCGWindowLayer"]!) alpha=\(w["kCGWindowAlpha"]!) shared=\(w["kCGWindowSharingState"] ?? "?") memory=\(w["kCGWindowMemoryUsage"] ?? "?") x=\(b["X"]!) y=\(b["Y"]!) width=\(b["Width"]!) height=\(b["Height"]!)")
}
SWIFT
swiftc -o "$work/windows" "$work/windows.swift"

failed=0
no() { echo "NO: $1"; failed=1; }

# start <name> <how: run or finder> <comic, or nothing>
start() {
  name=$1
  export AION_TEST_HOME="$work/home-$name"
  mkdir -p "$AION_TEST_HOME/data"
  [ -z "${place:-}" ] || echo "$place" >"$AION_TEST_HOME/data/window.json"
  echo "== $name"
  if [ "$2" = run ]; then
    "$app/Contents/MacOS/AionComics" ${3:+"$3"} >"$work/$name.txt" 2>&1 &
    pid=$!
  else
    open -n --env "AION_TEST_HOME=$AION_TEST_HOME" --stderr "$work/$name.txt" -a "$app" ${3:+"$3"}
    sleep 3
    pid=$(pgrep -n -x AionComics)
  fi
  sleep 15
  look "$name"
}

look() {
  kill -0 "$pid" 2>/dev/null || { no "AionComics closed"; cat "$work/$name.txt"; return; }
  screencapture -x "$work/$1-screen.png" || true
  "$work/windows" "$pid" | tee "$work/$1-windows.txt"
  id=$(awk '/onscreen=true layer=0/ { print $2; exit }' "$work/$1-windows.txt")
  if [ -z "$id" ]; then no "its window isn't on the screen"; return; fi
  screencapture -x -o -l "$id" "$work/$1-window.png" || no "no picture of its window"
}

finish() {
  [ -s "$AION_TEST_HOME/data/library.db" ] || no "no library was made"
  if [ -e "$AION_TEST_HOME/data/crash.log" ]; then no "it crashed"; cat "$AION_TEST_HOME/data/crash.log"; fi
  kill "$pid" 2>/dev/null || true
  sleep 3
}

start first run
finish
# The same again, once it knows where the comics are.
cp -R "$work/home-first" "$work/home-library"
sqlite3 "$work/home-library/data/library.db" "INSERT OR REPLACE INTO settings (key, value) VALUES ('library_root', '$work/library')"
start library run
finish
found=$(sqlite3 "$work/home-library/data/library.db" "SELECT count(*) FROM comics")
[ "$found" = 7 ] || no "it found $found of 7 books"
start finder finder "$work/comics/Test 001.cbz"
open -a "$app" "$work/comics/Test 002.pdf" || no "a PDF couldn't be handed over"
sleep 8
look finder-pdf
finish
place='{"x":30,"y":60,"width":960,"height":600,"maximized":false}' start placed run "$work/comics/Test 001.cbz"
finish
exit $failed
