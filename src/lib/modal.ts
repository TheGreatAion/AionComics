// Keeps the keyboard inside a box set over the page: the box takes the focus when it opens (its
// first field, or the box itself), Tab and Shift+Tab go round its own buttons and fields only, and
// when it closes the focus goes back to whatever had it before. With boxes over boxes, the one on
// top has the keyboard.

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

const open: HTMLElement[] = [];

function stops(box: HTMLElement): HTMLElement[] {
  return [...box.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((e) => e.getClientRects().length > 0 && !e.closest("[inert]"));
}

function onkey(e: KeyboardEvent) {
  const box = open[open.length - 1];
  if (!box || e.key !== "Tab" || e.defaultPrevented) return;
  const list = stops(box);
  const at = list.indexOf(document.activeElement as HTMLElement);
  e.preventDefault();
  if (!list.length) return box.focus();
  const next = e.shiftKey ? (at <= 0 ? list.length - 1 : at - 1) : at === -1 || at === list.length - 1 ? 0 : at + 1;
  list[next].focus();
}

/** A box is open over the page: the page's own keys stand down. */
export const boxOpen = () => open.length > 0;

export function modal(box: HTMLElement) {
  const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  if (!box.hasAttribute("tabindex")) box.tabIndex = -1;
  open.push(box);
  if (open.length === 1) document.addEventListener("keydown", onkey, true);
  // After the box has drawn (and any field that asks for the focus has taken it).
  requestAnimationFrame(() => {
    if (box.contains(document.activeElement) || open[open.length - 1] !== box) return;
    const field = box.querySelector<HTMLElement>("[autofocus]") ?? stops(box).find((e) => e.matches("input, textarea, select"));
    (field ?? box).focus({ preventScroll: true });
  });
  return {
    destroy() {
      open.splice(open.indexOf(box), 1);
      if (!open.length) document.removeEventListener("keydown", onkey, true);
      const inside = !document.activeElement || document.activeElement === document.body || box.contains(document.activeElement);
      if (inside && before?.isConnected && !before.closest("[inert]")) before.focus({ preventScroll: true });
    },
  };
}
