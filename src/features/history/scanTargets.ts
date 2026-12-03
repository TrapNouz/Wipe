import type { HistoryEntry } from "../../lib/ipc";

/** History entries Wipe can look for leftovers of: the app was really removed. */
export const scannable = (e: HistoryEntry) =>
  !e.undoneAt && !e.dryRun && ["removed", "entryLeftBehind", "uninstallerMissing", "notInstalled"].includes(e.uninstaller.status);

/** The newest scannable entry of each app, for "Scan all". Entries come newest first. */
export function scanTargets(entries: HistoryEntry[]): HistoryEntry[] {
  const seen = new Set<string>();
  return entries.filter((e) => {
    const key = e.appName.trim().toLowerCase();
    if (!scannable(e) || seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}
