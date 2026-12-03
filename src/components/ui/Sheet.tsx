import { useEffect, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { motion } from "framer-motion";
import { spring } from "../../lib/motion";

/** Where the last click or tap was, so a sheet can grow out of the button that opened it. */
let lastPointer: { x: number; y: number; at: number } | null = null;
if (typeof window !== "undefined") {
  window.addEventListener(
    "pointerdown",
    (e) => {
      lastPointer = { x: e.clientX, y: e.clientY, at: performance.now() };
    },
    { capture: true, passive: true },
  );
}

/** A sheet opened within this long of a click came from that click (not the keyboard). */
const TRIGGER_WINDOW_MS = 1500;

/** Offset from the window's centre to the click that opened the sheet, if any. */
function triggerOffset(): { x: number; y: number } {
  if (!lastPointer || performance.now() - lastPointer.at > TRIGGER_WINDOW_MS) return { x: 0, y: 12 };
  return { x: lastPointer.x - window.innerWidth / 2, y: lastPointer.y - window.innerHeight / 2 };
}

/**
 * Centered modal sheet over a dimmed, blurred window. It springs out of the button that
 * opened it, and back toward the centre when it closes. Wrap it in <AnimatePresence> so
 * it can spring out. `onDismiss` (Escape or a click outside) is omitted while work is
 * running.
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
  // Read once: where this sheet came from.
  const [from] = useState(triggerOffset);
  useEffect(() => {
    if (!onDismiss) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onDismiss();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onDismiss]);

  return createPortal(
    <div className="fixed inset-0 z-50 flex items-center justify-center p-6">
      <motion.div
        className="absolute inset-0 bg-black/20 backdrop-blur-[6px] dark:bg-black/45"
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
        // Starts small at the click point (moved most of the way there) and springs to centre.
        initial={{ opacity: 0, scale: 0.55, x: from.x * 0.85, y: from.y * 0.85, width }}
        animate={{ opacity: 1, scale: 1, x: 0, y: 0, width, transition: spring.gentle }}
        exit={{ opacity: 0, scale: 0.96, y: 6, transition: spring.snappy }}
        className="relative max-h-full max-w-full overflow-y-auto rounded-(--radius-sheet) bg-card p-6 shadow-(--shadow-raised)"
      >
        {children}
      </motion.div>
    </div>,
    document.body,
  );
}
