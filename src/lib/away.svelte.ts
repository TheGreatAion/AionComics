// The drive the comics are on, away or there. While it's away the library is a closed shop: lights
// out and a sign on the door (ShopSign, Dark), and a book opens on a cliffhanger (reader/Cliffhanger).
// AionComics notices it going and coming back by itself (see away.rs).
import { api, remote, type Away } from "./api";
import { listen } from "./events";
import { checkDrive } from "./files.svelte";
import { lib } from "./state.svelte";
import { motionMs } from "./look.svelte";

export const away = $state({
  /** What's missing, while it is. */
  now: null as Away | null,
  /** What was missing, while the lights come back on. */
  back: null as Away | null,
  /** Goes up with each press on a cover, which swings the sign. */
  knocks: 0,
});

/** How long the lights, and the sign being taken down, take. */
const LIGHTS_MS = 3300;
/** Home is still being drawn before this (see Home): the lights go out on a finished page. */
const DRAWN_MS = 1800;

let since = 0;
let timer: ReturnType<typeof setTimeout> | undefined;

/** It has only just gone: the sign drops in and the lights go out, rather than being so already. */
export const justGone = () => performance.now() - since < 1500;

function take(next: Away | null) {
  clearTimeout(timer);
  // For the Files page.
  checkDrive().catch(() => {});
  const html = document.documentElement;
  if (next) {
    if (!away.now) since = performance.now();
    away.back = null;
    away.now = next;
    html.dataset.lights = "out";
    return;
  }
  if (!away.now) return;
  away.back = away.now;
  away.now = null;
  html.dataset.lights = "back";
  // The start's scan couldn't find the library; another is on its way.
  if (lib.noticeLabel === NOT_FOUND) lib.notice = lib.noticeLabel = "";
  timer = setTimeout(() => {
    away.back = null;
    delete html.dataset.lights;
  }, motionMs(LIGHTS_MS, LIGHTS_MS));
}

/** The notice a scan leaves when it can't reach the comics folder. */
export const NOT_FOUND = "Library not found";

/** Once, when the app starts. */
export async function watchDrive() {
  if (remote) return;
  let latest: Away | null | undefined;
  const soon = (next: Away | null) => {
    latest = next;
    const wait = DRAWN_MS - performance.now();
    if (wait <= 0) take(next);
    else setTimeout(() => latest === next && take(next), wait);
  };
  await listen<Away | null>("drive-away", (e) => soon(e.payload));
  const first = await api.driveAway(false).catch(() => null);
  if (latest === undefined) soon(first);
}

/** Something on the drive just failed: see whether it's gone. */
export const askDrive = () => void (remote || api.driveAway(true).catch(() => {}));

/** What the sign and the cliffhanger say. */
export function words(a: Away) {
  const drive = a.letter ? `Drive ${a.letter}` : "Your comics drive";
  switch (a.why) {
    case "moved":
      return {
        gone: `Your comics drive is ${a.elsewhere} now.`,
        todo: "Point your comics folder there in Settings.",
        back: "Your comics are back.",
        meanwhile: "Meanwhile, the drive has a new letter...",
        then: "Once your comics folder points there in Settings,",
      };
    case "folder":
      return {
        gone: a.letter ? `Your comics folder isn't on drive ${a.letter}.` : "Your comics folder isn't there.",
        todo: "Put it back, or pick it again in Settings.",
        back: "Your comics folder is back.",
        meanwhile: "Meanwhile, the comics folder is missing...",
        then: "Once the folder is back,",
      };
    case "offline":
      return {
        gone: `${a.letter ? drive : "Your comics folder"} isn't answering.`,
        todo: "Your ratings and your place in every book are kept.",
        back: `${a.letter ? drive : "Your comics folder"} is back.`,
        meanwhile: "Meanwhile, the drive isn't answering...",
        then: "Once it answers,",
      };
    default:
      return {
        gone: `${drive} is unplugged.`,
        todo: "Your ratings and your place in every book are kept.",
        back: `${drive} is back.`,
        meanwhile: "Meanwhile, the drive is unplugged...",
        then: a.letter ? `Plug in drive ${a.letter} and` : "Plug in your comics drive and",
      };
  }
}
