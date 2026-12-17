// Minimal startup bridge for bug reports so the full report UI, CSS, and dialog plugin stay off
// the initial boot bundle until needed.

export const reportShell = $state({
  hostNeeded: false,
  unread: 0,
});

export const earlyErrors: { at: number; text: string }[] = [];

/** Remembers a problem the window ran into, for "Recent errors". */
export function noteErrorEarly(what: unknown) {
  const text = what instanceof Error ? `${what.message}${what.stack ? ` | ${what.stack.split("\n").slice(0, 4).join(" | ")}` : ""}` : String(what);
  if (!text.trim()) return;
  earlyErrors.push({ at: Date.now(), text: text.slice(0, 600) });
  if (earlyErrors.length > 30) earlyErrors.shift();
}

export function openBugReport() {
  import("./report.svelte").then((m) => m.startReport("bug")).catch(() => {});
}
