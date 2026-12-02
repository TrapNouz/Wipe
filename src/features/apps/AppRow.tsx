import { memo } from "react";
import { AnimatePresence, motion } from "framer-motion";
import type { InstalledApp } from "../../lib/ipc";
import { formatBytes, formatDate } from "../../lib/format";
import { spring } from "../../lib/motion";
import { AppIcon } from "./AppIcon";

export const ROW_HEIGHT = 62;

interface AppRowProps {
  app: InstalledApp;
  /** The detail panel holds the shared icon; leave an empty slot here. */
  iconHidden: boolean;
  index: number;
  /** Stagger in on first appearance. */
  animateIn: boolean;
  onSelect: (id: string) => void;
}

export const AppRow = memo(function AppRow({ app, iconHidden, index, animateIn, onSelect }: AppRowProps) {
  return (
    <motion.button
      type="button"
      onClick={() => onSelect(app.id)}
      initial={animateIn ? { opacity: 0, y: 12 } : false}
      animate={{ opacity: 1, y: 0, transition: { ...spring.smooth, delay: animateIn ? Math.min(index, 14) * 0.028 : 0 } }}
      whileHover={{ y: -1 }}
      whileTap={{ scale: 0.985 }}
      transition={spring.snappy}
      className="group relative flex h-[58px] w-full items-center gap-3 rounded-[12px] px-3 text-left outline-none"
    >
      <span className="absolute inset-0 rounded-[12px] bg-fill opacity-0 transition-opacity duration-150 group-hover:opacity-100 group-focus-visible:opacity-100" />
      {iconHidden ? (
        <span className="size-10 shrink-0" />
      ) : (
        <AppIcon app={app} size={40} layoutId={`app-icon-${app.id}`} />
      )}
      <span className="relative min-w-0 flex-1">
        <span className="block truncate text-[13px] font-semibold tracking-[-0.01em]">{app.name}</span>
        <span className="block truncate text-[12px] text-label-2">
          {app.publisher ?? "Unknown publisher"}
          {app.isSystem && <span className="text-label-3"> · System</span>}
        </span>
      </span>
      <span className="relative hidden w-28 truncate text-[12px] text-label-2 xl:block">{app.version ?? ""}</span>
      <span className="relative hidden w-28 text-[12px] text-label-2 lg:block">{formatDate(app.installDate)}</span>
      <span className="relative w-20 text-right text-[12px] tabular-nums text-label-2">
        <AnimatePresence mode="popLayout" initial={false}>
          <motion.span
            key={app.sizeBytes == null ? "none" : "size"}
            initial={{ opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={spring.snappy}
            className="inline-block"
          >
            {formatBytes(app.sizeBytes)}
          </motion.span>
        </AnimatePresence>
      </span>
    </motion.button>
  );
});
