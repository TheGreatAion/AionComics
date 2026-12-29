#!/bin/bash
# Starts a built AionComics.app on a Mac with a folder of its own for its data, hands it a comic and
# a PDF the way Finder does, and checks that it stays open. Pictures of the screen are kept.
#   bash scripts/smoke-macos.sh <AionComics.app> <work folder>
set -euo pipefail
app=$(cd "$1" && pwd)
mkdir -p "$2"
work=$(cd "$2" && pwd)
export AION_TEST_HOME="$work/home"
mkdir -p "$work/comics" "$work/pages" "$AION_TEST_HOME"

# A small comic and a small PDF, drawn from a picture every Mac has.
picture="/System/Library/CoreServices/DefaultDesktop.heic"
[ -e "$picture" ] || picture=$(find /System/Library/CoreServices -name '*.icns' | head -1)
for n in 1 2 3; do sips -s format jpeg -Z 1200 "$picture" --out "$work/pages/page$n.jpg" >/dev/null; done
(cd "$work/pages" && zip -q "$work/comics/Test 001.cbz" ./*.jpg)
sips -s format pdf "$work/pages/page1.jpg" --out "$work/comics/Test 002.pdf" >/dev/null

"$app/Contents/MacOS/AionComics" "$work/comics/Test 001.cbz" >"$work/output.txt" 2>&1 &
pid=$!
trap 'kill $pid 2>/dev/null || true' EXIT

alive() { kill -0 "$pid" 2>/dev/null || { echo "AionComics closed: $1"; cat "$work/output.txt"; exit 1; }; }
picture() { screencapture -x "$work/$1.png" || echo "No picture of the screen could be taken"; }

# Its windows, as macOS lists them: size, place, and whether they're on the screen.
cat >"$work/windows.swift" <<'SWIFT'
import CoreGraphics
let pid = Int(CommandLine.arguments[1])!
let all = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as! [[String: Any]]
for w in all where w[kCGWindowOwnerPID as String] as? Int == pid {
    let b = w[kCGWindowBounds as String] as! [String: Any]
    print("onscreen=\(w[kCGWindowIsOnscreen as String] as? Bool ?? false) layer=\(w[kCGWindowLayer as String]!) alpha=\(w[kCGWindowAlpha as String]!) x=\(b["X"]!) y=\(b["Y"]!) width=\(b["Width"]!) height=\(b["Height"]!)")
}
SWIFT

sleep 20
alive "at the start"
picture 1-comic
swift "$work/windows.swift" "$pid" | tee "$work/windows.txt"
sample "$pid" 2 -file "$work/sample.txt" >/dev/null 2>&1 || true
# Another app's window, to tell a missing window from a picture that can't show any.
open -a Calculator; sleep 5; picture 1b-calculator; killall Calculator || true
open -a "$app" "$work/comics/Test 002.pdf"
sleep 10
alive "after opening a PDF"
picture 2-pdf

[ -s "$AION_TEST_HOME/data/library.db" ] || { echo "No library was made"; cat "$work/output.txt"; exit 1; }
if [ -e "$AION_TEST_HOME/data/crash.log" ]; then cat "$AION_TEST_HOME/data/crash.log"; exit 1; fi
grep -q "onscreen=true layer=0" "$work/windows.txt" || { echo "Its window isn't on the screen"; exit 1; }
echo "It started, showed its window, stayed open and made its library."
