# A book whose pages look like comic pages (panels in ink on paper), for pictures of the reader.
# Usage: python look.py <folder>  -> <folder>/Look 001.cbz, 6 pages.
import os, struct, sys, zipfile, zlib

W, H = 900, 1380
PAPER = (244, 240, 232)
INK = (18, 18, 18)
FILLS = [(205, 92, 70), (70, 120, 170), (232, 190, 80), (90, 150, 110), (150, 100, 160), (220, 140, 90)]
LAYOUTS = [
    [(0, 0, 1, 0.34), (0, 0.34, 0.5, 0.67), (0.5, 0.34, 1, 0.67), (0, 0.67, 1, 1)],
    [(0, 0, 0.6, 0.5), (0.6, 0, 1, 0.5), (0, 0.5, 0.4, 1), (0.4, 0.5, 1, 1)],
    [(0, 0, 1, 1)],
    [(0, 0, 0.5, 0.33), (0.5, 0, 1, 0.33), (0, 0.33, 1, 0.66), (0, 0.66, 0.33, 1), (0.33, 0.66, 1, 1)],
    [(0, 0, 1, 0.5), (0, 0.5, 1, 1)],
    [(0, 0, 0.5, 1), (0.5, 0, 1, 1)],
]


def page(n):
    px = [list(PAPER) * W for _ in range(H)]
    m, gut, line = 50, 14, 6
    for i, (x0, y0, x1, y1) in enumerate(LAYOUTS[n % len(LAYOUTS)]):
        L = int(m + x0 * (W - 2 * m) + (gut / 2 if x0 > 0 else 0))
        R = int(m + x1 * (W - 2 * m) - (gut / 2 if x1 < 1 else 0))
        T = int(m + y0 * (H - 2 * m) + (gut / 2 if y0 > 0 else 0))
        B = int(m + y1 * (H - 2 * m) - (gut / 2 if y1 < 1 else 0))
        f = FILLS[(n + i) % len(FILLS)]
        for y in range(T, B):
            row = px[y]
            for x in range(L, R):
                c = INK if (x - L < line or R - x <= line or y - T < line or B - y <= line) else f
                row[3 * x : 3 * x + 3] = c
    raw = b"".join(b"\0" + bytes(r) for r in px)

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)

    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 6)) + chunk(b"IEND", b"")


out = sys.argv[1]
os.makedirs(out, exist_ok=True)
with zipfile.ZipFile(os.path.join(out, "Look 001.cbz"), "w", zipfile.ZIP_STORED) as z:
    for n in range(6):
        z.writestr(f"{n + 1:03}.png", page(n))
