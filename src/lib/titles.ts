// A series' name, as it's set on the series' own page and written in the side panel.

/** The name, and what follows its first dash or colon: "Batman - Arkham Asylum" is "Batman" and
 *  "Arkham Asylum". Later dashes in the rest become dots. */
export function splitTitle(name: string): { main: string; sub: string } {
  const m = /^(.+?)(?:\s+[-–—]\s+|:\s+)(.+)$/.exec(name.trim());
  return m ? { main: m[1], sub: m[2].replace(/\s+[-–—]\s+/g, " · ") } : { main: name.trim(), sub: "" };
}

/** A folder's " - " as a title would print it: a colon the first time, a dash after that. */
export function printed(name: string): string {
  let colon = /:\s/.test(name);
  return name.trim().replace(/\s+[-–—]\s+/g, () => {
    if (colon) return " – ";
    colon = true;
    return ": ";
  });
}

// A line may end on these only when nothing better fits ("The / Boy Wonder", "H.P. / Lovecraft").
const CLINGS = /^(THE|A|AN|OF|AND|&|OR|TO|IN|ON|FOR|AT|BY|FROM|WITH|VS\.?|([A-Z]\.)+)$/;
// And never on these.
const NEVER_LAST = /^(A|AN|&|AND)$/;
const last = (row: string) => row.slice(row.lastIndexOf(" ") + 1);

// Every way to break the words into `n` lines, each as a list of lines.
function breaks(words: string[], n: number): string[][] {
  if (n === 1) return [[words.join(" ")]];
  const out: string[][] = [];
  for (let a = 1; a <= words.length - n + 1; a++)
    for (const rest of breaks(words.slice(a), n - 1)) out.push([words.slice(0, a).join(" "), ...rest]);
  return out;
}

/** Space between lines, as a share of the letters' height. */
export const LEAD = 0.17;
const MAX_LINES = 4;
/** How tall the letters may stand on one line, and all the lines together when there are more. */
const ONE_LINE = 250;
const ALL_LINES = 400;
/** Bebas capitals' height, as a share of the font size. */
const CAP = 0.7;

/** Breaks the name into the fewest lines that keep its letters big enough to show a cover inside
 *  them (115px tall, less in a narrow window); when no number of lines does, the one that sets them
 *  biggest. `at100` measures text at 100px; `box` is the letters' full height, accents included, as
 *  a share of the font size. */
export function setName(name: string, width: number, at100: (text: string) => number, box: number): { rows: string[]; fs: number } {
  const words = name.split(/\s+/).filter(Boolean);
  const enough = Math.min(115, width * 0.106);
  type Try = { rows: string[]; fs: number; score: number };
  let biggest: Try | null = null;
  for (let n = 1; n <= Math.min(MAX_LINES, words.length); n++) {
    let best: Try | null = null;
    for (const rows of breaks(words, n)) {
      const ends = rows.slice(0, -1).map(last);
      if (ends.some((w) => NEVER_LAST.test(w))) continue;
      const widths = rows.map(at100);
      const widest = Math.max(...widths);
      const even = Math.min(...widths) / widest;
      // No line much shorter than the longest, so no word is left on its own.
      if (even < 0.42) continue;
      const fs = Math.min((width / widest) * 100, (n === 1 ? ONE_LINE : ALL_LINES / (n + LEAD * (n - 1))) / box);
      const cap = fs * CAP;
      // Past a point bigger letters gain nothing, and even lines and clean breaks count for more.
      const clings = ends.filter((w) => CLINGS.test(w)).length;
      const score = Math.min(cap, 185) * (1 + 0.12 * even - 0.14 * clings);
      if (!biggest || fs > biggest.fs * 1.01 || (fs > biggest.fs * 0.99 && score > biggest.score)) biggest = { rows, fs, score };
      if (cap >= enough && (!best || score > best.score)) best = { rows, fs, score };
    }
    if (best) return best;
  }
  return biggest!;
}

/** The rest of the name under it: one line, or two when one would set it small. */
export function setSub(sub: string, width: number, at100: (text: string) => number): { rows: string[]; fs: number } {
  const one = Math.min(60, (width / at100(sub)) * 100);
  const words = sub.split(/\s+/);
  if (one >= 40 || words.length < 2) return { rows: [sub], fs: one };
  let best = { rows: [sub], fs: one, uneven: Infinity };
  for (const rows of breaks(words, 2)) {
    const [a, b] = rows.map(at100);
    const fs = Math.min(52, (width / Math.max(a, b)) * 100);
    const uneven = Math.abs(a - b);
    if (fs > best.fs + 0.1 || (Math.abs(fs - best.fs) <= 0.1 && uneven < best.uneven)) best = { rows, fs, uneven };
  }
  return best;
}

/** Space between a block's lines, as a share of the widest line's letters. */
const BLOCK_LEAD = 0.13;

/** A name set as a block: each line as wide as the block, so a short line stands taller than a long
 *  one. Of all the ways to break it, the one whose letters cover the most within `height`, with the
 *  name itself leading and "by" someone, or what follows a colon, starting a line. `at100` measures
 *  text at 100px; `box` is the letters' full height as a share of the font size. */
export function setBlock(name: string, width: number, height: number, at100: (text: string) => number, box: number): { rows: { text: string; fs: number }[]; gap: number } {
  const words = name.split(/\s+/).filter(Boolean);
  const tallest = (height * 0.6) / box;
  let best: { rows: { text: string; fs: number }[]; gap: number; score: number } | null = null;
  for (let n = 1; n <= Math.min(MAX_LINES, words.length); n++) {
    for (const lines of breaks(words, n)) {
      const ends = lines.slice(0, -1).map(last);
      if (ends.some((w) => NEVER_LAST.test(w.toUpperCase()))) continue;
      const wide = lines.map(at100);
      const full = wide.map((w) => Math.min(tallest, (width / w) * 100));
      const lead = n > 1 ? Math.max(...full) * box * BLOCK_LEAD : 0;
      const tall = full.reduce((sum, fs) => sum + fs * box, 0) + lead * (n - 1);
      const k = Math.min(1, height / tall);
      const fs = full.map((f) => f * k);
      const clings = ends.filter((w) => CLINGS.test(w.toUpperCase())).length;
      const clean = lines.slice(1).filter((l, i) => /^by\s/i.test(l) || /[:–]$/.test(lines[i])).length;
      const split = lines.filter((l, i) => /\sby\s/i.test(l) || (/^by\s/i.test(l) && i < n - 1 && !/[:–]$/.test(l))).length;
      const shouts = Math.max(0, Math.max(...fs) / fs[0] - 1.1);
      const uneven = Math.max(0, Math.max(...fs) / Math.min(...fs) - 1.7);
      const suits = 1 + 0.15 * clean - 0.14 * clings - 0.35 * split - 0.5 * shouts - 0.3 * uneven;
      const score = fs.reduce((sum, f, i) => sum + f * box * ((wide[i] * f) / 100), 0) * Math.max(0.05, suits);
      if (!best || score > best.score) best = { rows: lines.map((text, i) => ({ text, fs: fs[i] })), gap: lead * k, score };
    }
  }
  return best ?? { rows: [], gap: 0 };
}
