# Test archives for adding (.rar and .7z), in io-downloads/archives. Run after io_fixture.py.
# Books are real CBZs and real PNG pages, so the app can open what it adds. Needs WinRAR's Rar.exe, and
# mk7z (fixtures/mk7z, built by run.ps1).
import os
import shutil
import struct
import subprocess
import zipfile
import zlib

S = os.environ.get("AION_E2E_DIR") or os.path.join(__import__("tempfile").gettempdir(), "aion-e2e")
OUT = os.path.join(S, "io-downloads", "archives")
STAGE = os.path.join(S, "arc-stage")
RAR = r"C:\Program Files\WinRAR\Rar.exe"
MK7Z = os.environ.get("AION_E2E_MK7Z") or os.path.join(S, "mk7z-target", "release", "mk7z.exe")


def png(rgb, w=60, h=90):
    raw = b"".join(b"\x00" + bytes(rgb) * w for _ in range(h))
    def chunk(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def book(path, rgb, pages=3):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_STORED) as z:
        for i in range(pages):
            z.writestr(f"{i + 1:03}.png", png([min(255, c + i * 20) for c in rgb]))


def pages(folder, rgb, n=4):
    os.makedirs(folder, exist_ok=True)
    for i in range(n):
        with open(os.path.join(folder, f"{i + 1:03}.png"), "wb") as f:
            f.write(png([min(255, c + i * 15) for c in rgb]))


def rar(out, cwd, items, solid=False):
    args = [RAR, "a", "-idq", "-r", "-m3"] + (["-s"] if solid else ["-s-"]) + [out] + items
    subprocess.run(args, cwd=cwd, check=True)


shutil.rmtree(STAGE, ignore_errors=True)
shutil.rmtree(OUT, ignore_errors=True)
os.makedirs(OUT)

# A .rar of two books.
d = os.path.join(STAGE, "hellblazer")
book(os.path.join(d, "Hellblazer 001.cbz"), (120, 40, 160))
book(os.path.join(d, "Hellblazer 002.cbz"), (140, 60, 180))
rar(os.path.join(OUT, "Hellblazer bundle.rar"), d, ["Hellblazer 001.cbz", "Hellblazer 002.cbz"])

# A solid .rar of two more issues of a series already in the library (DC/Saga).
d = os.path.join(STAGE, "saga")
book(os.path.join(d, "Saga 006.cbz"), (30, 90, 200))
book(os.path.join(d, "Saga 007.cbz"), (30, 110, 220))
rar(os.path.join(OUT, "Saga solid.rar"), d, ["Saga 006.cbz", "Saga 007.cbz"], solid=True)

# A .rar of page folders: one book each.
d = os.path.join(STAGE, "sandman")
pages(os.path.join(d, "Sandman 01"), (200, 200, 60))
pages(os.path.join(d, "Sandman 02"), (210, 180, 60))
rar(os.path.join(OUT, "Sandman pages.rar"), d, ["Sandman 01", "Sandman 02"])

# A single book that is itself a RAR of pages (.cbr): copied as it is.
d = os.path.join(STAGE, "preacher")
pages(d, (90, 160, 90), 5)
rar(os.path.join(OUT, "Preacher 001.cbr"), d, [f"{i + 1:03}.png" for i in range(5)])

# A .7z of two books.
d = os.path.join(STAGE, "lazarus")
book(os.path.join(d, "Lazarus 001.cbz"), (180, 90, 40))
book(os.path.join(d, "Lazarus 002.cbz"), (200, 110, 40))
subprocess.run([MK7Z, os.path.join(OUT, "Lazarus bundle.7z"), d], check=True)

# A .7z of page folders.
d = os.path.join(STAGE, "invincible")
pages(os.path.join(d, "Invincible 01"), (40, 180, 180))
pages(os.path.join(d, "Invincible 02"), (60, 190, 190))
subprocess.run([MK7Z, os.path.join(OUT, "Invincible pages.7z"), d], check=True)

shutil.rmtree(STAGE, ignore_errors=True)
for f in sorted(os.listdir(OUT)):
    print(f, os.path.getsize(os.path.join(OUT, f)))
