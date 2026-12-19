import { api, remote } from "./api";

const keys = ["aion.theme", "aion.motion", "aion.backdrop", "aion.reader", "aion.keys", "aion.fit"];
let pending = Promise.resolve();

let timer: ReturnType<typeof setTimeout> | undefined;
export function scheduleBackupPreferences() {
  if (remote) return;
  clearTimeout(timer);
  timer = setTimeout(() => void saveBackupPreferences(), 200);
}

export function saveBackupPreferences() {
  clearTimeout(timer);
  if (remote || typeof window === "undefined") return;
  const values: Record<string, string> = {};
  for (const key of keys) {
    const value = localStorage.getItem(key);
    if (value !== null) values[key] = value;
  }
  pending = pending.catch(() => {}).then(() => api.saveBackupPreferences(values));
  return pending;
}
