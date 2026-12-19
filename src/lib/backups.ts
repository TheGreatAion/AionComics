import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "./api";

const filters = [{ name: "AionComics backup", extensions: ["db"] }];

export function chooseBackup() {
  return open({ title: "Choose an AionComics backup", filters: [{ name: "AionComics backups", extensions: ["db", "aionbackup"] }] });
}

export async function exportBackup(name: string) {
  const path = await save({ title: "Export backup to a new file", defaultPath: name, filters });
  if (!path) return;
  await api.exportBackup(name, path);
  return path;
}
