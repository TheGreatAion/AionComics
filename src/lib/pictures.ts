// Pictures from Comic Vine and Metron now and then don't come the first time. They're asked for
// again a few times before they're given up on.

const WAITS = [1500, 6000, 20_000];
const failed = new WeakMap<HTMLImageElement, { of: string; n: number }>();

/** For a picture that didn't load: its other size straight away, when it has one, then both in turn
    a little later each time. `gone` is told once none of that helped. */
export function askAgain(e: Event, of: string, other?: string | null, gone?: (img: HTMLImageElement) => void) {
  const img = e.currentTarget as HTMLImageElement;
  let f = failed.get(img);
  if (f?.of !== of) failed.set(img, (f = { of, n: 0 }));
  const urls = other && other !== of ? [of, other] : [of];
  const n = f.n++;
  const next = urls[(n + 1) % urls.length];
  const round = n - (urls.length - 1);
  if (round < 0) {
    img.src = next;
    return;
  }
  if (round >= WAITS.length) return gone?.(img);
  // Left alone if it has become another picture meanwhile.
  const was = img.src;
  setTimeout(() => img.isConnected && img.src === was && (img.src = next), WAITS[round]);
}
