// Names for the parts of the window, in words: what a report says was clicked or pointed at.

const clean = (s: string | null | undefined) => (s ?? "").replace(/\s+/g, " ").trim();
const short = (s: string, n = 48) => (s.length > n ? s.slice(0, n - 1) + "…" : s);

/** What a part of the window is called: its label, or the words on it. */
export function nameOf(el: Element): string {
  const own =
    clean(el.getAttribute("aria-label")) ||
    clean(el.getAttribute("title")) ||
    clean(el.getAttribute("alt")) ||
    clean(el.getAttribute("placeholder"));
  if (own) return short(own.replace(/\s*\([^)]*\)$/, ""));
  const text = clean((el as HTMLElement).innerText ?? el.textContent);
  if (text) return short(text.split(/\n/)[0]);
  if (el.tagName === "IMG") return "a picture";
  return "";
}

/** The section a part is in (its caption box) and the part itself: ["Look", "Dark"]. */
export function describe(el: Element): string[] {
  const out: string[] = [];
  const section = el.closest("section, [role=dialog], nav, header, aside");
  const caption = section?.querySelector(":scope > .caption, .caption");
  const where = caption && caption !== el && !caption.contains(el) ? clean(caption.textContent) : section?.getAttribute("aria-label") ?? "";
  if (where) out.push(short(where, 32));
  const name = nameOf(el);
  out.push(name || kind(el));
  return out;
}

function kind(el: Element): string {
  const role = el.getAttribute("role");
  if (role) return role;
  switch (el.tagName) {
    case "BUTTON":
      return "a button";
    case "INPUT":
    case "TEXTAREA":
      return "a field";
    case "A":
      return "a link";
    default:
      return "this part";
  }
}
