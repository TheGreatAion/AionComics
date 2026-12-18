import { confirm, open, save } from "@tauri-apps/plugin-dialog";
import { api } from "./api";

const filters = [{ name: "AionComics backup", extensions: ["db"] }];

export async function restoreFromFile() {
  const path = await open({ title: "Choose an AionComics backup", filters });
  if (!path) return;
  const yes = await confirm(
    `Restore from this file?\n\n${path}\n\nOnly use a backup you trust. AionComics will save your current library, replace the database and restart. Comic files stay where they are.`,
    { title: "Restore library", kind: "warning", okLabel: "Restore and restart" },
  );
  if (yes) await api.restoreFile(path);
}

export async function exportBackup(name: string) {
  const path = await save({ title: "Export backup to a new file", defaultPath: name, filters });
  if (!path) return;
  await api.exportBackup(name, path);
  return path;
}
