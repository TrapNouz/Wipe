import { useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { PageHeader } from "../../components/PageHeader";
import { EmptyState } from "../../components/EmptyState";
import { GridIcon, RefreshIcon, SearchIcon } from "../../components/icons";
import { Chip } from "../../components/ui/Chip";
import { SearchField } from "../../components/ui/SearchField";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { SkeletonRows } from "../../components/ui/Skeleton";
import { Switch } from "../../components/ui/Switch";
import { CountUp } from "../../components/ui/CountUp";
import { formatBytes, possessive } from "../../lib/format";
import { Button } from "../../components/ui/Button";
import { FindByNameSheet } from "../history/FindByNameSheet";
import { spring } from "../../lib/motion";
import { useQueryClient } from "@tanstack/react-query";
import { UninstallSheet } from "../uninstall/UninstallSheet";
import { AppDetail } from "./AppDetail";
import { AppList } from "./AppList";
import { filterAndSort, type FilterKey, type SortKey } from "./filters";
import type { InstalledApp } from "../../lib/ipc";
import { useApps } from "./useApps";

export type AppsPreset = "all" | "recent" | "large" | "store";

const presets: Record<AppsPreset, { title: string; filters: FilterKey[]; sort: SortKey; chips: boolean; empty: string }> = {
  all: { title: "All Apps", filters: [], sort: "name", chips: true, empty: "No apps match these filters." },
  recent: { title: "Recently Installed", filters: ["recent"], sort: "date", chips: false, empty: "Nothing installed in the last 30 days." },
  large: { title: "Large Apps", filters: ["large"], sort: "size", chips: false, empty: "No apps larger than 1 GB." },
  store: { title: "Store Apps", filters: ["store"], sort: "name", chips: false, empty: "No Microsoft Store apps found." },
};

const filterChips: { key: FilterKey; label: string }[] = [
  { key: "desktop", label: "Desktop" },
  { key: "store", label: "Store" },
  { key: "portable", label: "Portable" },
  { key: "large", label: "Large" },
  { key: "recent", label: "Recent" },
];

const sortOptions: { value: SortKey; label: string }[] = [
  { value: "name", label: "Name" },
  { value: "size", label: "Size" },
  { value: "date", label: "Date" },
];

export function AppsPage({ preset }: { preset: AppsPreset }) {
  const config = presets[preset];
  const apps = useApps();
  const [query, setQuery] = useState("");
  const deferredQuery = useDeferredValue(query);
  const [sort, setSort] = useState<SortKey>(config.sort);
  const [filters, setFilters] = useState<ReadonlySet<FilterKey>>(() => new Set(config.filters));
  const [showSystem, setShowSystem] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [uninstalling, setUninstalling] = useState<InstalledApp | null>(null);
  /** A name searched for that isn't installed: look for its leftovers. */
  const [finding, setFinding] = useState<string | null>(null);
  const client = useQueryClient();
  const [spins, setSpins] = useState(0);
  const searchRef = useRef<HTMLInputElement>(null);

  const visible = useMemo(
    () => (apps.data ? filterAndSort(apps.data, { query: deferredQuery, filters, showSystem, sort }) : []),
    [apps.data, deferredQuery, filters, showSystem, sort],
  );
  // With no results, is the app installed but hidden by a filter or the system switch?
  const hiddenMatches = useMemo(
    () =>
      apps.data && visible.length === 0 && deferredQuery.trim()
        ? filterAndSort(apps.data, { query: deferredQuery, filters: new Set(), showSystem: true, sort }).length
        : 0,
    [apps.data, visible.length, deferredQuery, sort],
  );
  const selected = selectedId ? apps.data?.find((a) => a.id === selectedId) : undefined;
  const totalBytes = visible.reduce((sum, a) => sum + (a.sizeBytes ?? 0), 0);

  // Ctrl+F focuses search.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        searchRef.current?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const toggleFilter = (key: FilterKey) =>
    setFilters((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });

  const closeDetail = useCallback(() => setSelectedId(null), []);
  const finishUninstall = (changed: boolean) => {
    setUninstalling(null);
    void client.invalidateQueries({ queryKey: ["history"] });
    if (changed) {
      setSelectedId(null);
      void apps.refetch();
    }
  };
  const refresh = () => {
    setSpins((n) => n + 1);
    void apps.refetch();
  };

  // Changing sort or filters restarts the list so rows stagger in again; typing does not.
  const listKey = `${sort}|${[...filters].sort().join(",")}|${showSystem}`;

  return (
    <div className="relative flex h-full flex-col">
      <PageHeader
        title={config.title}
        subtitle={
          apps.data ? (
            // Both count up, and the total keeps ticking as sizes are measured.
            <>
              <CountUp value={visible.length} /> {visible.length === 1 ? "app" : "apps"} ·{" "}
              <CountUp value={totalBytes} format={(n) => formatBytes(Math.round(n))} />
            </>
          ) : apps.isError
              ? "Could not read installed apps"
              : "Looking for apps…"
        }
        actions={
          <motion.button
            type="button"
            aria-label="Refresh"
            title="Refresh"
            onClick={refresh}
            disabled={apps.isFetching}
            whileTap={{ scale: 0.9 }}
            transition={spring.snappy}
            className="flex size-8 items-center justify-center rounded-[9px] text-label-2 hover:bg-fill disabled:opacity-50"
          >
            <motion.span animate={{ rotate: spins * 360 }} transition={spring.gentle} className="flex">
              <RefreshIcon size={16} />
            </motion.span>
          </motion.button>
        }
      />

      <div className="flex flex-wrap items-center gap-2 px-8 pb-3">
        <SearchField value={query} onChange={setQuery} placeholder="Search apps" inputRef={searchRef} />
        <SegmentedControl id={`sort-${preset}`} label="Sort by" value={sort} options={sortOptions} onChange={setSort} />
        {config.chips && (
          <div className="flex flex-wrap items-center gap-1.5">
            {filterChips.map((chip) => (
              <Chip key={chip.key} active={filters.has(chip.key)} onClick={() => toggleFilter(chip.key)}>
                {chip.label}
              </Chip>
            ))}
          </div>
        )}
        <div className="ml-auto">
          <Switch checked={showSystem} onChange={setShowSystem} label="System components" />
        </div>
      </div>

      <div className="relative min-h-0 flex-1">
        {apps.isPending ? (
          <SkeletonRows />
        ) : apps.isError ? (
          <div className="flex h-full">
            <EmptyState icon={GridIcon} title="Could not read installed apps" message={String(apps.error)} />
          </div>
        ) : visible.length === 0 ? (
          <div className="flex h-full">
            <EmptyState
              icon={SearchIcon}
              title={deferredQuery ? `No results for “${deferredQuery}”` : "Nothing here"}
              message={
                hiddenMatches > 0
                  ? `${hiddenMatches === 1 ? "An installed app matches" : `${hiddenMatches} installed apps match`}, but the filters${showSystem ? "" : " or the System components switch"} hide ${hiddenMatches === 1 ? "it" : "them"}.`
                  : deferredQuery
                    ? "Check the spelling or try another name. If the app is already gone, Wipe can still look for what it left behind."
                    : config.empty
              }
              action={
                hiddenMatches === 0 && deferredQuery.trim().length >= 3 ? (
                  <Button onClick={() => setFinding(deferredQuery.trim())}>
                    <SearchIcon size={14} strokeWidth={2} />
                    Look for {possessive(deferredQuery.trim())} leftovers
                  </Button>
                ) : undefined
              }
            />
          </div>
        ) : (
          <AppList key={listKey} apps={visible} selectedId={selectedId} onSelect={setSelectedId} />
        )}

        <AnimatePresence>
          {selected && (
            <AppDetail
              key={selected.id}
              app={selected}
              onClose={closeDetail}
              onUninstall={() => setUninstalling(selected)}
            />
          )}
        </AnimatePresence>
        <AnimatePresence>
          {uninstalling && <UninstallSheet key={uninstalling.id} app={uninstalling} onClose={finishUninstall} />}
          {finding !== null && <FindByNameSheet key="find" initialName={finding} onClose={() => setFinding(null)} />}
        </AnimatePresence>
      </div>
    </div>
  );
}
