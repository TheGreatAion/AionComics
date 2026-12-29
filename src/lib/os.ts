// What things are called on this system. AionComics' own window is on Windows or a Mac; another
// device reading over the network gets the Windows words, as it never shows any that differ.

import { remote } from "./api";

export const mac = !remote && typeof navigator !== "undefined" && navigator.userAgent.includes("Macintosh");

export const BIN = mac ? "Trash" : "Recycle Bin";
export const FILES = mac ? "Finder" : "Explorer";
export const SYSTEM = mac ? "macOS" : "Windows";
export const PC = mac ? "Mac" : "PC";

/** A shortcut as this system writes it: "Ctrl+Shift+S", or "⇧⌘S" on a Mac. */
export function keys(k: string): string {
  if (!mac) return k;
  const parts = k.replace(/\+\+$/, "+Plus").split("+");
  const key = parts.pop()!;
  // Command and M minimizes a window on a Mac, so that one stays with Control.
  const signs: [string, string][] = [["Ctrl", key === "M" ? "⌃" : "⌘"], ["Alt", "⌥"], ["Shift", "⇧"]];
  const mods = signs.filter(([m]) => parts.includes(m)).map(([, s]) => s);
  return mods.sort((a, b) => "⌃⌥⇧⌘".indexOf(a) - "⌃⌥⇧⌘".indexOf(b)).join("") + (key === "Plus" ? "+" : key);
}

/** The key held for shortcuts, and to size things with the wheel. */
export const held = (e: MouseEvent | KeyboardEvent) => e.ctrlKey || (mac && e.metaKey);
