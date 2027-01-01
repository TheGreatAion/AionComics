# A scratch comics folder and a Downloads folder of test books, all real (openable) CBZs with
# small PNG pages, for testing adding, deleting, moving and putting back. Made in the work folder
# (AION_E2E_DIR, or aion-e2e in the temp folder); nothing outside it is touched.
import io
import os
import shutil
import struct
import subprocess
import sys
import zipfile
import zlib

S = os.environ.get("AION_E2E_DIR") or os.path.join(__import__("tempfile").gettempdir(), "aion-e2e")
ROOT_REAL = os.path.join(S, "io-comics-real")
ROOT = os.path.join(S, "io-comics")
DL = os.path.join(S, "io-downloads")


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


class Holes:
    """A new file whose blocks of zeros are skipped over instead of written, so they take no disk."""
    ZEROS = bytes(4 << 20)

    def __init__(self, path):
        open(path, "wb").close()
        subprocess.run(["fsutil", "sparse", "setflag", path], check=True, capture_output=True)
        self.f = open(path, "r+b")

    def write(self, data):
        if data is not self.ZEROS:
            return self.f.write(data)
        self.f.seek(len(data), 1)
        return len(data)

    def __getattr__(self, name):
        return getattr(self.f, name)


def big_book(path, rgb, size):
    book(path, rgb)
    with open(path, "rb") as f:
        small = zipfile.ZipFile(io.BytesIO(f.read()))
    out = Holes(path)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_STORED) as z:
        for name in small.namelist():
            z.writestr(name, small.read(name))
        with z.open("zz-padding.bin", "w") as pad:
            for _ in range(size // len(Holes.ZEROS)):
                pad.write(Holes.ZEROS)
    out.close()


if os.path.lexists(ROOT):
    subprocess.run(["cmd", "/c", "rmdir", ROOT], check=False)
for d in (ROOT, ROOT_REAL, DL):
    shutil.rmtree(d, ignore_errors=True)
os.makedirs(ROOT_REAL)
subprocess.run(["cmd", "/c", "mklink", "/J", ROOT, ROOT_REAL], check=True, capture_output=True)

# The library.
book(os.path.join(ROOT, "DC", "Saga", "Saga 001.cbz"), (200, 60, 60))
book(os.path.join(ROOT, "DC", "Saga", "Saga 002.cbz"), (60, 200, 60))
book(os.path.join(ROOT, "DC", "Batman", "Batman 001.cbz"), (40, 40, 40))
book(os.path.join(ROOT, "DC", "Batman", "Batman 002.cbz"), (60, 60, 90))
with open(os.path.join(ROOT, "DC", "Batman", "notes.txt"), "w") as f:
    f.write("my notes")
book(os.path.join(ROOT, "Manga", "Kingdom", "Kingdom v01.cbz"), (220, 180, 40))
book(os.path.join(ROOT, "Manga", "Kingdom", "Kingdom v02.cbz"), (180, 140, 40))
book(os.path.join(ROOT, "Manga", "Kingdom", "Kingdom v03.cbz"), (140, 100, 40))
book(os.path.join(ROOT, "Manga", "Vagabond", "Vagabond v01.cbz"), (90, 90, 140))

# What gets added.
book(os.path.join(DL, "batch", "Saga 003.cbz"), (60, 60, 200))
book(os.path.join(DL, "batch", "Saga 004.cbz"), (60, 160, 200))
book(os.path.join(DL, "batch", "Saga 001.cbz"), (250, 250, 50), pages=4)  # a different Saga 001
book(os.path.join(DL, "batch", "Saga 002.cbz"), (60, 200, 60))  # the same as the one there
book(os.path.join(DL, "batch", "CON v01.cbz"), (120, 20, 120))  # a name Windows won't take
with open(os.path.join(DL, "batch", "Broken 001.cbz"), "wb") as f:
    f.write(b"PK\x03\x04 not really a zip at all" * 10)
os.makedirs(os.path.join(DL, "batch", "Paper Girls 01"), exist_ok=True)
for i in range(3):
    with open(os.path.join(DL, "batch", "Paper Girls 01", f"{i + 1}.png"), "wb") as f:
        f.write(png((230, 120, 160 - i * 30)))
book(os.path.join(DL, "extra", "Saga 005.cbz"), (30, 130, 230))
# More of Kingdom, for a delete long enough to stop partway.
for v in range(11, 23):
    book(os.path.join(DL, "more", f"Kingdom v{v}.cbz"), (v * 10, 90, 160))
# Official releases of two Kingdom volumes the library has as fan translations, and one it hasn't.
book(os.path.join(DL, "official", "Kingdom v02 (2026) (Digital).cbz"), (240, 40, 40), pages=5)
book(os.path.join(DL, "official", "Kingdom v03 (2026) (Digital).cbz"), (40, 40, 240), pages=5)
book(os.path.join(DL, "official", "Kingdom v04 (2026) (Digital).cbz"), (40, 240, 40), pages=5)
# The Kingdom volumes the library has, again: v02 with other pages in a file of the same size, as a
# good copy of a damaged one would be.
os.makedirs(os.path.join(DL, "again"), exist_ok=True)
for v in (1, 3):
    shutil.copyfile(os.path.join(ROOT, "Manga", "Kingdom", f"Kingdom v0{v}.cbz"), os.path.join(DL, "again", f"Kingdom v0{v}.cbz"))
same_size = os.path.getsize(os.path.join(ROOT, "Manga", "Kingdom", "Kingdom v02.cbz"))
for g in range(236):
    book(os.path.join(DL, "again", "Kingdom v02.cbz"), (20, g, 210))
    if os.path.getsize(os.path.join(DL, "again", "Kingdom v02.cbz")) == same_size:
        break
else:
    sys.exit("no color gave a book of the same size")

# Archives: a bundle of books, a zip of folders of pages, and a bundle inside a bundle.
os.makedirs(os.path.join(DL, "bundles"), exist_ok=True)


def cbz_bytes(rgb, pages=3):
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w", zipfile.ZIP_STORED) as z:
        for i in range(pages):
            z.writestr(f"{i + 1:03}.png", png([min(255, c + i * 20) for c in rgb]))
    return b.getvalue()


with zipfile.ZipFile(os.path.join(DL, "bundles", "Hellboy bundle.zip"), "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("Hellboy 001.cbz", cbz_bytes((200, 40, 30)))
    z.writestr("Hellboy 002.cbz", cbz_bytes((170, 50, 30)))
with zipfile.ZipFile(os.path.join(DL, "bundles", "Kaiju pages.zip"), "w", zipfile.ZIP_STORED) as z:
    for v, rgb in (("Kaiju 01", (40, 160, 90)), ("Kaiju 02", (40, 120, 160))):
        for i in (1, 2, 10):
            z.writestr(f"{v}/{i}.png", png([min(255, c + i * 8) for c in rgb]))
inner = io.BytesIO()
with zipfile.ZipFile(inner, "w", zipfile.ZIP_STORED) as z:
    z.writestr("Monstress 001.cbz", cbz_bytes((150, 110, 60)))
    z.writestr("Monstress 002.cbz", cbz_bytes((120, 90, 60)))
with zipfile.ZipFile(os.path.join(DL, "bundles", "Nested.zip"), "w", zipfile.ZIP_STORED) as z:
    z.writestr("Inner bundle.zip", inner.getvalue())
# One big book, for stopping in the middle.
if "--big" in sys.argv:
    big_book(os.path.join(DL, "big", "Saga 010.cbz"), (10, 10, 10), 600 << 20)
print("ok", ROOT, DL)
