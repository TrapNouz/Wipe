import type { InstalledApp } from "../../lib/ipc";

export type SortKey = "name" | "size" | "date";
export type FilterKey = "desktop" | "store" | "portable" | "large" | "recent";

/** Apps at or above this size count as large. */
export const LARGE_BYTES = 1024 ** 3;
/** Apps installed within this many days count as recent. */
export const RECENT_DAYS = 30;

export interface ListOptions {
  query: string;
  filters: ReadonlySet<FilterKey>;
  showSystem: boolean;
  sort: SortKey;
}

const sourceFilters: FilterKey[] = ["desktop", "store", "portable"];

/**
 * Source filters (Desktop / Store / Portable) widen each other; Large and Recent narrow.
 * The search matches name and publisher.
 */
export function filterAndSort(
  apps: readonly InstalledApp[],
  o: ListOptions,
  now = Date.now() / 1000,
): InstalledApp[] {
  const q = o.query.trim().toLowerCase();
  const sources = sourceFilters.filter((f) => o.filters.has(f));
  const recentSince = now - RECENT_DAYS * 86_400;

  const result = apps.filter((a) => {
    if (!o.showSystem && a.isSystem) return false;
    if (sources.length > 0 && !sources.includes(a.source)) return false;
    if (o.filters.has("large") && (a.sizeBytes ?? 0) < LARGE_BYTES) return false;
    if (o.filters.has("recent") && (a.installDate ?? 0) < recentSince) return false;
    if (q && !a.name.toLowerCase().includes(q) && !(a.publisher ?? "").toLowerCase().includes(q)) return false;
    return true;
  });

  const byName = (a: InstalledApp, b: InstalledApp) =>
    a.name.localeCompare(b.name, undefined, { sensitivity: "base" });
  switch (o.sort) {
    case "name":
      return result.sort(byName);
    case "size":
      return result.sort((a, b) => (b.sizeBytes ?? -1) - (a.sizeBytes ?? -1) || byName(a, b));
    case "date":
      return result.sort((a, b) => (b.installDate ?? -1) - (a.installDate ?? -1) || byName(a, b));
  }
}
