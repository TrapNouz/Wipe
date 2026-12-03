import { useEffect, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { motion } from "framer-motion";
import { spring } from "../../lib/motion";

/**
 * Centered modal sheet over a dimmed window. Wrap it in <AnimatePresence> so it can
 * spring out. `onDismiss` (Escape or a click outside) is omitted while work is running.
 */
export function Sheet({
  label,
  onDismiss,
  width = 400,
  children,
}: {
  label: string;
  onDismiss?: () => void;
  width?: number;
  children: ReactNode;
}) {
  useEffect(() => {
    if (!onDismiss) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onDismiss();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onDismiss]);

  return createPortal(
    <div className="fixed inset-0 z-50 flex items-center justify-center p-6">
      <motion.div
        className="absolute inset-0 bg-black/20 dark:bg-black/45"
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        exit={{ opacity: 0 }}
        transition={spring.smooth}
        onClick={onDismiss}
      />
      <motion.div
        role="dialog"
        aria-modal="true"
        aria-label={label}
        // Width is animated, so a sheet that grows (such as the leftover review) springs open.
        initial={{ opacity: 0, scale: 0.92, y: 12, width }}
        animate={{ opacity: 1, scale: 1, y: 0, width, transition: spring.gentle }}
        exit={{ opacity: 0, scale: 0.96, y: 6, transition: spring.snappy }}
        className="relative max-h-full max-w-full overflow-y-auto rounded-(--radius-sheet) bg-card p-6 shadow-(--shadow-raised)"
      >
        {children}
      </motion.div>
    </div>,
    document.body,
  );
}
