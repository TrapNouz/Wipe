import { useEffect, useRef, useState } from "react";
import { motion } from "framer-motion";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { InstalledApp } from "../../lib/ipc";
import { AppRow, ROW_HEIGHT } from "./AppRow";

/** How long after mounting rows still stagger in. Remount (change `key`) to stagger again. */
const STAGGER_WINDOW_MS = 700;

/** Virtualized app list: only the visible rows are in the DOM. */
export function AppList({
  apps,
  selectedId,
  onSelect,
}: {
  apps: InstalledApp[];
  selectedId: string | null;
  onSelect: (id: string) => void;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [animateIn, setAnimateIn] = useState(true);
  useEffect(() => {
    const timer = setTimeout(() => setAnimateIn(false), STAGGER_WINDOW_MS);
    return () => clearTimeout(timer);
  }, []);

  // eslint-disable-next-line react-hooks/incompatible-library -- TanStack Virtual is used as documented.
  const virtualizer = useVirtualizer({
    count: apps.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 10,
    getItemKey: (index) => apps[index]?.id ?? index,
  });

  return (
    // layoutScroll lets shared-element animations account for this container's scroll.
    <motion.div ref={scrollRef} layoutScroll className="h-full overflow-y-auto px-5 pb-6">
      <div className="relative w-full" style={{ height: virtualizer.getTotalSize() }}>
        {virtualizer.getVirtualItems().map((item) => {
          const app = apps[item.index];
          if (!app) return null;
          return (
            <div
              key={item.key}
              className="absolute left-0 top-0 w-full"
              style={{ height: item.size, transform: `translateY(${item.start}px)` }}
            >
              <AppRow
                app={app}
                index={item.index}
                animateIn={animateIn}
                iconHidden={app.id === selectedId}
                onSelect={onSelect}
              />
            </div>
          );
        })}
      </div>
    </motion.div>
  );
}
