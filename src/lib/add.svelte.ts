import { open } from "@tauri-apps/plugin-dialog";
import { COMIC_FILES } from "./api";
import { files } from "./files.svelte";
import { showMenu, type MenuItem } from "./state.svelte";

/** What a + button adds to: a series, a new series in a collection, or with neither, a first series. */
export type AddTarget = { series?: number; collection?: number; title: string };

export const adding = $state({
  /** The new library box is open (see DropZone). */
  newLibrary: false,
});

async function choose(target: AddTarget, folder: boolean) {
  const picked = folder
    ? await open({ directory: true, title: `Add to ${target.title}` })
    : await open({
        multiple: true,
        title: `Add to ${target.title}`,
        filters: COMIC_FILES,
      });
  const paths = [picked ?? []].flat();
  if (paths.length) files.review = { paths, target: { series: target.series ?? null, collection: target.collection ?? null, title: target.title } };
}

/** The choices for adding: comic files, or a folder of them. */
export const addItems = (target: AddTarget): MenuItem[] => [
  { label: "Choose comics…", icon: "files", action: () => choose(target, false) },
  { label: "Choose a folder…", icon: "folder", action: () => choose(target, true) },
];

/** The + buttons' menu. */
export function addMenu(e: MouseEvent, target: AddTarget) {
  showMenu(e, addItems(target));
}
